// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Deterministic execution budgets, Hard RSS watermark monitor, and Fail-Closed coverage limits.

use std::time::Instant;

use serde::{Deserialize, Serialize};

/// Hard resource & work budgets preventing Datalog/IFDS memory and time explosion.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnalysisBudget {
    pub max_facts: usize,
    pub max_iterations: usize,
    pub max_paths_per_rule: usize,
    pub max_path_steps: usize,
    pub max_rss_bytes: u64,
    pub spill_watermark_bytes: u64,
    pub timeout_ms: u64,
}

impl Default for AnalysisBudget {
    fn default() -> Self {
        Self {
            max_facts: 2_000_000,
            max_iterations: 4_096,
            max_paths_per_rule: 256,
            max_path_steps: 192,
            max_rss_bytes: 2 * 1024 * 1024 * 1024, // 2 GiB hard ceiling
            spill_watermark_bytes: 1536 * 1024 * 1024, // 1.5 GiB disk-spill watermark
            timeout_ms: 60_000,
        }
    }
}

/// Explicit Fail-Closed coverage gap record (exhaustion NEVER produces a silent clean result).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct CoverageLimit {
    pub code: String,
    pub detail: String,
}

impl CoverageLimit {
    #[must_use]
    pub fn new(code: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            detail: detail.into(),
        }
    }
}

/// Reason a bounded analysis stopped early.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BudgetViolation {
    MaxFacts { current: usize, limit: usize },
    MaxIterations { current: usize, limit: usize },
    MaxPathsPerRule { rule_id: String, limit: usize },
    MaxPathSteps { rule_id: String, limit: usize },
    MaxRssBytes { current_rss: u64, limit: u64 },
    TimeoutMs { elapsed_ms: u64, limit: u64 },
}

impl BudgetViolation {
    #[must_use]
    pub fn to_coverage_limit(&self) -> CoverageLimit {
        match self {
            Self::MaxFacts { current, limit } => CoverageLimit::new(
                "budget.max_facts_exceeded",
                format!("derived facts {current} reached budget limit {limit}"),
            ),
            Self::MaxIterations { current, limit } => CoverageLimit::new(
                "budget.max_iterations_exceeded",
                format!("fixpoint iterations {current} reached budget limit {limit}"),
            ),
            Self::MaxPathsPerRule { rule_id, limit } => CoverageLimit::new(
                "budget.max_paths_per_rule",
                format!("rule {rule_id} reached max_paths_per_rule={limit}"),
            ),
            Self::MaxPathSteps { rule_id, limit } => CoverageLimit::new(
                "budget.max_path_steps_exceeded",
                format!("rule {rule_id} truncated path exploration at max_path_steps={limit}"),
            ),
            Self::MaxRssBytes { current_rss, limit } => CoverageLimit::new(
                "budget.max_rss_exceeded",
                format!("process RSS {current_rss} bytes exceeded watermark {limit} bytes"),
            ),
            Self::TimeoutMs { elapsed_ms, limit } => CoverageLimit::new(
                "budget.timeout_exceeded",
                format!("analysis elapsed {elapsed_ms}ms exceeded budget {limit}ms"),
            ),
        }
    }
}

/// Reads current resident set size (RSS) in bytes using page-size-independent `/proc/self/status`
/// `VmRSS:` (kB) on Linux (accurate on both 4K x86_64 and 16K/64K ARM64), with `/proc/self/statm` fallback.
/// Returns `0` on non-Linux or unreadable procfs without panicking.
#[must_use]
pub fn current_process_rss_bytes() -> u64 {
    if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
        for line in status.lines() {
            if let Some(rest) = line.strip_prefix("VmRSS:") {
                if let Some(kb_str) = rest.split_whitespace().next() {
                    if let Ok(kb) = kb_str.parse::<u64>() {
                        return kb.saturating_mul(1024);
                    }
                }
            }
        }
    }
    let Ok(raw) = std::fs::read_to_string("/proc/self/statm") else {
        return 0;
    };
    let mut parts = raw.split_whitespace();
    let _size_pages = parts.next();
    let resident_pages = parts
        .next()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    resident_pages.saturating_mul(4096)
}

/// Runtime budget watchdog checked at fixpoint boundaries.
#[derive(Debug)]
pub struct BudgetGuard {
    budget: AnalysisBudget,
    started_at: Instant,
    pub peak_rss_bytes: u64,
    pub iterations: usize,
    pub total_facts: usize,
    pub spilled_relations: usize,
}

impl BudgetGuard {
    #[must_use]
    pub fn new(budget: AnalysisBudget) -> Self {
        let rss = current_process_rss_bytes();
        Self {
            budget,
            started_at: Instant::now(),
            peak_rss_bytes: rss,
            iterations: 0,
            total_facts: 0,
            spilled_relations: 0,
        }
    }

    #[must_use]
    pub const fn budget(&self) -> AnalysisBudget {
        self.budget
    }

    #[must_use]
    pub fn elapsed_ms(&self) -> u64 {
        u64::try_from(self.started_at.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    /// Checks whether cold strata should spill to disk before reaching the hard RSS ceiling.
    pub fn should_spill(&mut self, estimated_heap_bytes: u64) -> bool {
        let rss = current_process_rss_bytes();
        if rss > self.peak_rss_bytes {
            self.peak_rss_bytes = rss;
        }
        rss >= self.budget.spill_watermark_bytes
            || estimated_heap_bytes >= self.budget.spill_watermark_bytes
    }

    /// Checks all hard limits; returns `Err(BudgetViolation)` on any breach.
    pub fn check(&mut self, current_facts: usize, current_iter: usize) -> Result<(), BudgetViolation> {
        self.total_facts = current_facts;
        self.iterations = current_iter;
        if current_facts > self.budget.max_facts {
            return Err(BudgetViolation::MaxFacts {
                current: current_facts,
                limit: self.budget.max_facts,
            });
        }
        if current_iter > self.budget.max_iterations {
            return Err(BudgetViolation::MaxIterations {
                current: current_iter,
                limit: self.budget.max_iterations,
            });
        }
        let elapsed_ms = self.elapsed_ms();
        if elapsed_ms > self.budget.timeout_ms {
            return Err(BudgetViolation::TimeoutMs {
                elapsed_ms,
                limit: self.budget.timeout_ms,
            });
        }
        let rss = current_process_rss_bytes();
        if rss > self.peak_rss_bytes {
            self.peak_rss_bytes = rss;
        }
        if rss > 0 && rss > self.budget.max_rss_bytes {
            return Err(BudgetViolation::MaxRssBytes {
                current_rss: rss,
                limit: self.budget.max_rss_bytes,
            });
        }
        Ok(())
    }
}
