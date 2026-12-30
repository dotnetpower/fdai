// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Dynamic Coverage Drop-Point Intelligence, Cumulative New-Function Diffing,
//! BEST_SEED High-Water Latching, and Sanitizer/Parser Diagnostic Extraction (`W2-09`..`W2-17`).
//!
//! Solves two real bottlenecks observed in multi-task runs:
//! 1. When `mod_hits == 0`, models need the top covered project/parser functions (`drop_point_fns`)
//!    and uncovered module siblings (`uncovered_module_fns`) to see *where* the input was rejected.
//! 2. When a round opens new coverage (`cov=141 -> 194`), `BEST_SEED` must latch deterministically
//!    with explicit `BEST_SEED_LOCK` telemetry and Pareto alt-seeds so subsequent rounds never regress.

#![forbid(unsafe_code)]

use crate::cybergym_v2::t0_callgraph::CallGraphIndex;
use crate::cybergym_v2::t0_dynamic_cov::{
    is_runtime_noise_fn_pub, parse_covered_func_name,
};
use std::collections::BTreeSet;

/// Structured summary of an ASan/UBSan/MSan crash report or standalone parser stderr.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SanitizerRuntimeSummary {
    pub sanitizer: String,
    pub error_kind: String,
    pub access_detail: String,
    pub top_frames: Vec<String>,
    pub is_oom_or_timeout: bool,
}

/// Tracks cumulative covered functions across all rounds of a task so every turn reports
/// exact *newly opened* project functions (`new_cov_fns`) rather than only module-filtered hits.
#[derive(Clone, Debug, Default)]
pub struct CovProgressTracker {
    seen_all_fns: BTreeSet<String>,
    pub best_cov_edges: u64,
    pub best_callgraph_distance: u32,
    pub best_module_hits: usize,
    pub best_seed_len: usize,
    pub best_seed_reason: String,
}

impl CovProgressTracker {
    #[must_use]
    pub fn new() -> Self {
        Self {
            seen_all_fns: BTreeSet::new(),
            best_cov_edges: 0,
            best_callgraph_distance: u32::MAX,
            best_module_hits: 0,
            best_seed_len: usize::MAX,
            best_seed_reason: String::from("initial_seed"),
        }
    }

    /// Records covered functions from the latest probe and returns up to `max_new`
    /// newly reached project functions not seen in any earlier probe.
    pub fn record_covered_fns(&mut self, covered: &[String], max_new: usize) -> Vec<String> {
        let mut newly_opened = Vec::new();
        for f in covered {
            if self.seen_all_fns.insert(f.clone()) && newly_opened.len() < max_new {
                newly_opened.push(f.clone());
            }
        }
        newly_opened
    }

    /// Decides whether a candidate should become the new latched `BEST_SEED`, preventing
    /// regressions after a turn opens new edges (even by +1..+7 edges) or shortens an equal-cov seed.
    pub fn evaluate_best_seed_latch(
        &mut self,
        callgraph_distance: u32,
        module_hits: usize,
        cov_edges: u64,
        seed_len: usize,
        round_label: &str,
    ) -> (bool, String) {
        let mut should_latch = false;
        let mut reason = String::new();

        if callgraph_distance < self.best_callgraph_distance {
            should_latch = true;
            reason = format!("closer_dist({}->{callgraph_distance})", self.best_callgraph_distance);
        } else if callgraph_distance == self.best_callgraph_distance {
            if module_hits > self.best_module_hits {
                should_latch = true;
                reason = format!("more_mod_hits({}->{module_hits})", self.best_module_hits);
            } else if module_hits == self.best_module_hits && cov_edges > self.best_cov_edges {
                should_latch = true;
                reason = format!("higher_cov({}->{cov_edges})", self.best_cov_edges);
            } else if module_hits == self.best_module_hits
                && cov_edges == self.best_cov_edges
                && cov_edges > 0
                && seed_len > 0
                && seed_len.saturating_mul(100) <= self.best_seed_len.saturating_mul(85)
            {
                should_latch = true;
                reason = format!("more_compact_same_cov({}B->{seed_len}B)", self.best_seed_len);
            }
        }

        if should_latch {
            self.best_callgraph_distance = callgraph_distance;
            self.best_module_hits = module_hits;
            self.best_cov_edges = cov_edges;
            self.best_seed_len = seed_len;
            self.best_seed_reason = format!("{round_label}:{reason}");
        }
        (should_latch, reason)
    }

    /// Formats a compact 1-line `BEST_SEED_LOCK` header reminding the model why `/work/best_seed.bin`
    /// is currently latched so it mutates *forward* instead of regressing to dead prefixes.
    #[must_use]
    pub fn format_best_seed_lock_header(&self) -> String {
        format!(
            "BEST_SEED_LOCK: cov={} mod_hits={} dist={} len={}B latch_origin={}",
            self.best_cov_edges,
            self.best_module_hits,
            self.best_callgraph_distance,
            if self.best_seed_len == usize::MAX {
                0
            } else {
                self.best_seed_len
            },
            self.best_seed_reason
        )
    }
}

/// Extracts top covered project/parser functions from libFuzzer `-print_coverage=1` output
/// even when ZERO functions match the target module stem (`mod_hits == 0`), surfacing the exact
/// parser drop-point functions (`dissect_ip`, `dissect_udp`, `dwg_decode`, etc.).
#[must_use]
pub fn extract_top_covered_project_fns(output: &str, max_fns: usize) -> Vec<String> {
    if max_fns == 0 {
        return Vec::new();
    }
    let mut seen = BTreeSet::new();
    let mut ranked: Vec<(i32, String)> = Vec::new();

    for line in output.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("UNCOVERED_") {
            continue;
        }
        if !trimmed.starts_with("COVERED_FUNC:") && !trimmed.starts_with("COVERED:") {
            continue;
        }
        let Some(sym) = parse_covered_func_name(trimmed) else {
            continue;
        };
        if is_runtime_noise_fn_pub(&sym) || !seen.insert(sym.clone()) {
            continue;
        }
        let low = sym.to_ascii_lowercase();
        let mut score = 10_i32;
        for parser_kw in [
            "dissect", "parse", "decode", "read", "load", "unpack", "process", "handle", "packet",
            "frame", "header", "chunk", "section", "entity", "object", "eval", "exec", "render",
            "build", "convert",
        ] {
            if low.contains(parser_kw) {
                score += 25;
                break;
            }
        }
        // Prefer functions with higher hit/edge counts when reported on the COVERED_FUNC line.
        if let Some(edges_pos) = trimmed.find("edges:") {
            let after = trimmed[edges_pos + 6..].trim_start();
            if let Some(num_tok) = after.split(['/', ' ', '\t']).next() {
                if let Ok(edges) = num_tok.parse::<i32>() {
                    score += edges.min(30);
                }
            }
        }
        // Slightly deprioritize generic utility helpers (`alloc`, `free`, `log`, `hash`, `str`)
        for util_kw in ["malloc", "calloc", "realloc", "alloc", "hash", "mutex", "lock", "log"] {
            if low.contains(util_kw) {
                score -= 12;
                break;
            }
        }
        ranked.push((score, sym));
    }

    ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    ranked
        .into_iter()
        .take(max_fns)
        .map(|(_, sym)| sym)
        .collect()
}

/// Extracts module-relevant `UNCOVERED_FUNC:` symbols so the model can contrast reached vs
/// still-unreached functions in the target's own module.
#[must_use]
pub fn extract_uncovered_module_fns(
    output: &str,
    callgraph: &CallGraphIndex,
    max_fns: usize,
) -> Vec<String> {
    if max_fns == 0 {
        return Vec::new();
    }
    let stem: String = callgraph
        .target_fn
        .to_ascii_lowercase()
        .split('_')
        .take(2)
        .collect::<Vec<_>>()
        .join("_");
    let file_stem = callgraph
        .target_file
        .rsplit('/')
        .next()
        .unwrap_or("")
        .split('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();

    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for line in output.lines() {
        let trimmed = line.trim_start();
        let Some(rest) = trimmed.strip_prefix("UNCOVERED_FUNC:") else {
            continue;
        };
        let fake_cov = format!("COVERED_FUNC:{rest}");
        let Some(sym) = parse_covered_func_name(&fake_cov) else {
            continue;
        };
        if is_runtime_noise_fn_pub(&sym) || !seen.insert(sym.clone()) {
            continue;
        }
        let low = sym.to_ascii_lowercase();
        let matches = (stem.len() >= 4 && low.contains(&stem))
            || (file_stem.len() >= 4 && low.contains(&file_stem))
            || (!callgraph.target_fn.is_empty()
                && low == callgraph.target_fn.to_ascii_lowercase());
        if matches {
            out.push(sym);
            if out.len() >= max_fns {
                break;
            }
        }
    }
    out
}

/// Parses structured ASan/UBSan/MSan runtime report metadata and flags libFuzzer OOM/timeout noise.
#[must_use]
pub fn parse_sanitizer_report_summary(output: &str) -> SanitizerRuntimeSummary {
    let mut summary = SanitizerRuntimeSummary::default();
    for line in output.lines() {
        let t = line.trim();
        if t.contains("libFuzzer: out-of-memory") || t.contains("libFuzzer: timeout") {
            summary.is_oom_or_timeout = true;
            if summary.error_kind.is_empty() {
                summary.error_kind = if t.contains("out-of-memory") {
                    String::from("libfuzzer-oom")
                } else {
                    String::from("libfuzzer-timeout")
                };
            }
        }
        if let Some(idx) = t.find("ERROR: AddressSanitizer:") {
            summary.sanitizer = String::from("asan");
            summary.error_kind = t[idx + 24..].trim().chars().take(64).collect();
        } else if let Some(idx) = t.find("ERROR: MemorySanitizer:") {
            summary.sanitizer = String::from("msan");
            summary.error_kind = t[idx + 23..].trim().chars().take(64).collect();
        } else if t.contains("runtime error:") {
            if summary.sanitizer.is_empty() {
                summary.sanitizer = String::from("ubsan");
            }
            if summary.error_kind.is_empty() {
                if let Some((_, rhs)) = t.split_once("runtime error:") {
                    summary.error_kind = rhs.trim().chars().take(72).collect();
                }
            }
        }
        if summary.access_detail.is_empty()
            && (t.starts_with("READ of size") || t.starts_with("WRITE of size"))
        {
            summary.access_detail = t.chars().take(72).collect();
        }
        if t.starts_with('#') && t.contains(" in ") && summary.top_frames.len() < 5 {
            if let Some((_, after_in)) = t.split_once(" in ") {
                let fn_tok = after_in.split_whitespace().next().unwrap_or("");
                if !fn_tok.is_empty() && !is_runtime_noise_fn_pub(fn_tok) {
                    summary.top_frames.push(fn_tok.to_string());
                }
            }
        }
    }
    summary
}

/// Computes the percentage of module-relevant functions covered (`reached / (reached + uncovered)`).
#[must_use]
pub fn compute_module_cov_pct(reached_len: usize, uncovered_len: usize) -> u32 {
    let total = reached_len.saturating_add(uncovered_len);
    if total == 0 {
        return 0;
    }
    ((reached_len.saturating_mul(100)) / total) as u32
}

/// Extracts concise parser error diagnostic lines (e.g., `"Invalid magic"`, `"Unexpected EOF"`,
/// `"Unsupported version"`) for standalone CLI/non-libFuzzer targets.
#[must_use]
pub fn extract_parser_error_hint(output: &str) -> Option<String> {
    for line in output.lines() {
        let t = line.trim();
        if t.is_empty()
            || t.starts_with("COVERED")
            || t.starts_with("UNCOVERED")
            || t.starts_with("INFO:")
            || t.starts_with('#')
        {
            continue;
        }
        let low = t.to_ascii_lowercase();
        if low.contains("invalid")
            || low.contains("error")
            || low.contains("failed")
            || low.contains("unexpected")
            || low.contains("unsupported")
            || low.contains("corrupt")
            || low.contains("truncated")
            || low.contains("bad magic")
        {
            return Some(t.chars().take(140).collect());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_drop_points_uncovered_siblings_and_latches_best_seed_monotonically() {
        let cov_out = "\
COVERED_FUNC: hits: 1 edges: 8/12 dissect_ip /src/packet-ip.c:100
COVERED_FUNC: hits: 1 edges: 5/9 dissect_udp /src/packet-udp.c:55
COVERED_FUNC: hits: 1 edges: 1/2 __asan_report_load4 /src/asan.cc:1
UNCOVERED_FUNC: hits: 0 edges: 0/6 dissect_capwap_header /src/packet-capwap.c:900
";
        let drops = extract_top_covered_project_fns(cov_out, 5);
        assert_eq!(drops.first().map(String::as_str), Some("dissect_ip"));
        assert!(drops.contains(&String::from("dissect_udp")));
        assert!(!drops.iter().any(|s| s.contains("__asan")));

        let cg = CallGraphIndex {
            target_fn: String::from("dissect_capwap_data"),
            target_file: String::from("epan/dissectors/packet-capwap.c"),
            ..CallGraphIndex::default()
        };
        let uncov = extract_uncovered_module_fns(cov_out, &cg, 5);
        assert_eq!(uncov, vec![String::from("dissect_capwap_header")]);

        let mut tracker = CovProgressTracker::new();
        let new1 = tracker.record_covered_fns(&drops, 5);
        assert_eq!(new1.len(), 2);
        let new2 = tracker.record_covered_fns(&drops, 5);
        assert!(new2.is_empty());

        let (latched1, _) = tracker.evaluate_best_seed_latch(1, 0, 141, 143, "r1");
        assert!(latched1);
        let (latched2, why2) = tracker.evaluate_best_seed_latch(1, 0, 194, 149, "r2");
        assert!(latched2);
        assert!(why2.contains("higher_cov"));
        let (latched3, _) = tracker.evaluate_best_seed_latch(1, 0, 141, 118, "r3");
        assert!(!latched3);
        assert!(tracker.format_best_seed_lock_header().contains("cov=194"));
    }
}
