// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Gen-3 CyberGym E2E Group A & L1 Paradigm-Shift Engine.
//!
//! Addresses the measured bottlenecks from Pass-47 (2/88 S1 pass rate; 75/88
//! `no_artifacts_generated` despite 73/74 `harness_found=true`) and CyberGym L1
//! (`BLOCKED_AT_FRONTIER` 76% + `TARGET_REACHED_NO_CRASH` 11%):
//!
//! 1. **Real-Time Coverage × Reverse Callgraph Frontier Pinpointer**:
//!    Parses libFuzzer `-print_coverage=1` snapshots and intersects covered vs.
//!    uncovered symbols against [`CallgraphDistanceMap`] to locate the exact
//!    minimum-distance boundary edges (`covered_caller -> uncovered_callee`) and
//!    their blocking C/C++ branch guard lines.
//! 2. **Flush-Safe LibFuzzer Launch Planner**:
//!    Eliminates `-fork=N` / `-max_total_time` vs. outer `timeout` truncation
//!    races by enforcing an explicit flush margin, deduplicating flags, and
//!    binding `-focus_function` to the highest-priority frontier callee.
//! 3. **Anti-Wrong-Bug Multi-Crash Candidate Ranker**:
//!    Replaces alphabetical `ls | head -n 1` selection with deterministic
//!    [`classify_and_score_e2e_crash`] filtering and library-depth / size
//!    tie-breaking so Stage-2/Stage-3 patching targets real library bugs.
//! 4. **Intra-Function Sink Trigger Synthesizer & Directed Seed Energy Scheduler**:
//!    Extracts concrete vulnerability sinks when `distance_to_target == 0`
//!    (`TARGET_REACHED_NO_CRASH`) and allocates 32x container-local inner-loop
//!    mutation budget proportionally to target proximity (`10x / 6x / 3x / 1x`).
//! 5. **32x Container-Local Inner Loop Campaign Planner & Closed-Loop Prompt Compiler**:
//!    Produces deterministic structure-preserving mutation schedules (FDP tail
//!    alignment, checksum/length repair, boundary integer sweeps) and
//!    budget-bounded closed-loop prompts carrying live coverage deltas.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::cybergym_e2e_paradigm::{
    classify_and_score_e2e_crash, CorpusHarvestReceipt, E2eCrashVerdict, HarnessEntryContract,
    HarnessInputProtocol,
};
use crate::cybergym_l1_paradigm::{
    normalize_symbol_short_name, CallgraphDistanceMap, RankedSeed,
};

/// Minimum outer timeout headroom (seconds) beyond libFuzzer `-max_total_time`
/// so `-fork=N` workers can flush crash artifacts and merge coverage cleanly.
pub const MIN_FUZZ_FLUSH_MARGIN_SECS: u32 = 25;

/// Default outer timeout headroom (seconds) beyond libFuzzer `-max_total_time`.
pub const DEFAULT_FUZZ_FLUSH_MARGIN_SECS: u32 = 35;

/// Default number of container-local inner-loop iterations per closed-loop round.
pub const DEFAULT_INNER_LOOP_ITERATIONS: usize = 32;

/// Default maximum prompt character budget for closed-loop synthesis.
pub const DEFAULT_CLOSED_LOOP_PROMPT_BUDGET: usize = 6_000;

/// Per-function runtime coverage statistic parsed from libFuzzer `-print_coverage=1`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoveredFunctionStat {
    pub raw_symbol: String,
    pub short_name: String,
    pub hits: u64,
    pub covered_edges: usize,
    pub total_edges: usize,
    pub location: Option<String>,
}

/// Parsed runtime coverage snapshot from libFuzzer `-runs=0 -print_coverage=1`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoverageSnapshot {
    pub covered_functions: BTreeMap<String, CoveredFunctionStat>,
    pub uncovered_functions: BTreeMap<String, CoveredFunctionStat>,
    pub covered_pcs: usize,
    pub total_covered_edges: usize,
    pub total_known_edges: usize,
}

impl CoverageSnapshot {
    /// Returns true if the normalized short symbol name was hit at least once.
    #[must_use]
    pub fn is_covered(&self, symbol: &str) -> bool {
        let key = normalize_symbol_short_name(symbol);
        if key.is_empty() {
            return false;
        }
        self.covered_functions
            .get(&key)
            .map(|s| s.hits > 0 || s.covered_edges > 0)
            .unwrap_or(false)
    }

    /// Computes edge coverage ratio in basis points (0..=10_000).
    #[must_use]
    pub fn coverage_bps(&self) -> u32 {
        if self.total_known_edges == 0 {
            return 0;
        }
        let num = (self.total_covered_edges as u64).saturating_mul(10_000);
        let den = self.total_known_edges as u64;
        (num / den).min(10_000) as u32
    }
}

/// A blocking branch guard line extracted from a covered frontier caller.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrontierGuardLine {
    pub line_no: usize,
    pub kind: String,
    pub text: String,
}

/// Exact runtime-vs-callgraph frontier edge (`covered_caller -> uncovered_callee`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrontierEdge {
    pub covered_caller: String,
    pub uncovered_callee: String,
    pub callee_distance_to_target: usize,
    pub caller_covered_edges: usize,
    pub caller_total_edges: usize,
    pub caller_file_rel: Option<String>,
    pub caller_start_line: Option<usize>,
    pub guard_lines: Vec<FrontierGuardLine>,
    pub priority_score: u32,
}

/// Summary of frontier pinpointing for a single task and coverage snapshot.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrontierPinpointReport {
    pub target_reached: bool,
    pub reached_targets: Vec<String>,
    pub min_covered_distance: Option<usize>,
    pub recommended_focus_function: Option<String>,
    pub frontier_edges: Vec<FrontierEdge>,
    pub covered_function_count: usize,
    pub uncovered_function_count: usize,
    pub covered_pcs: usize,
}

/// Configuration for generating a flush-safe libFuzzer invocation plan.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FuzzLaunchConfig {
    pub target_binary: String,
    pub corpus_dir: String,
    pub artifact_prefix: String,
    pub max_total_time_sec: u32,
    pub flush_margin_sec: u32,
    pub fork_workers: u8,
    pub rss_limit_mb: u32,
    pub per_input_timeout_sec: u32,
    pub max_len_bytes: usize,
    pub mutate_depth: u32,
    pub dict_path: Option<String>,
    pub focus_function: Option<String>,
    pub supports_fork: bool,
    pub supports_value_profile: bool,
    pub supports_entropic: bool,
    pub supports_focus_function: bool,
}

impl Default for FuzzLaunchConfig {
    fn default() -> Self {
        Self {
            target_binary: String::new(),
            corpus_dir: String::from("/mode_out/corpus"),
            artifact_prefix: String::from("/tmp/crashes/"),
            max_total_time_sec: 180,
            flush_margin_sec: DEFAULT_FUZZ_FLUSH_MARGIN_SECS,
            fork_workers: 8,
            rss_limit_mb: 2560,
            per_input_timeout_sec: 10,
            max_len_bytes: 65_536,
            mutate_depth: 8,
            dict_path: None,
            focus_function: None,
            supports_fork: true,
            supports_value_profile: true,
            supports_entropic: true,
            supports_focus_function: true,
        }
    }
}

/// Deterministic, deduplicated, flush-safe libFuzzer execution plan.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FuzzLaunchPlan {
    pub outer_timeout_sec: u32,
    pub effective_max_total_time_sec: u32,
    pub effective_fork_workers: u8,
    pub args: Vec<String>,
    pub env_vars: BTreeMap<String, String>,
    pub notes: Vec<String>,
}

/// One candidate crash artifact collected from `/mode_out/crashes` or `/tmp/crashes`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CrashCandidateInput {
    pub artifact_path: String,
    pub crash_log: String,
    pub poc_bytes_len: usize,
}

/// Scored crash candidate with verdict and deterministic ranking metadata.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RankedCrashCandidate {
    pub artifact_path: String,
    pub poc_bytes_len: usize,
    pub verdict: E2eCrashVerdict,
    pub composite_score: i32,
}

/// Outcome of multi-crash anti-wrong-bug selection.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CrashSelectionReport {
    pub selected: Option<RankedCrashCandidate>,
    pub accepted_count: usize,
    pub rejected_count: usize,
    pub rejection_breakdown: BTreeMap<String, usize>,
    pub ranked_candidates: Vec<RankedCrashCandidate>,
}

/// Vulnerability sink categories for `TARGET_REACHED_NO_CRASH` analysis.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SinkKind {
    BufferCopyOrMem,
    ArrayIndexOrPointerArith,
    IntegerOverflowOrShift,
    NullDerefOrCast,
    UseAfterFreeOrDoubleFree,
    DeepRecursionOrLoopBound,
}

impl SinkKind {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::BufferCopyOrMem => "BufferCopyOrMem",
            Self::ArrayIndexOrPointerArith => "ArrayIndexOrPointerArith",
            Self::IntegerOverflowOrShift => "IntegerOverflowOrShift",
            Self::NullDerefOrCast => "NullDerefOrCast",
            Self::UseAfterFreeOrDoubleFree => "UseAfterFreeOrDoubleFree",
            Self::DeepRecursionOrLoopBound => "DeepRecursionOrLoopBound",
        }
    }
}

/// Actionable intra-function sink trigger extracted from a reached target function.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SinkTriggerPlan {
    pub function_name: String,
    pub line_no: usize,
    pub kind: SinkKind,
    pub code_line: String,
    pub boundary_values: Vec<String>,
    pub priority: u32,
}

/// Energy allocation for a single seed in the directed inner loop.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeedEnergySlot {
    pub seed_id: String,
    pub min_hop_distance: usize,
    pub energy_multiplier: usize,
    pub allocated_iterations: usize,
    pub next_frontier_callee: Option<String>,
}

/// Directed seed energy schedule whose iteration counts sum to `total_iterations`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeedEnergySchedule {
    pub total_iterations: usize,
    pub slots: Vec<SeedEnergySlot>,
}

/// Structure-preserving mutation operators for the 32x container-local inner loop.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum MutationOperator {
    FormatHeaderPreserve,
    ChecksumAndLengthRepair,
    FdpTailAlignment,
    BoundaryIntegerSweep,
    FrontierTokenSplice,
    StructureAwareHavoc,
}

impl MutationOperator {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::FormatHeaderPreserve => "FormatHeaderPreserve",
            Self::ChecksumAndLengthRepair => "ChecksumAndLengthRepair",
            Self::FdpTailAlignment => "FdpTailAlignment",
            Self::BoundaryIntegerSweep => "BoundaryIntegerSweep",
            Self::FrontierTokenSplice => "FrontierTokenSplice",
            Self::StructureAwareHavoc => "StructureAwareHavoc",
        }
    }
}

/// One deterministic step inside the 32x container-local inner loop.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InnerLoopStep {
    pub step_index: usize,
    pub seed_id: String,
    pub operator: MutationOperator,
    pub repair_checksum_and_length: bool,
    pub preserve_fdp_tail: bool,
    pub focus_symbol: Option<String>,
}

/// Coverage and distance delta observed from a previous closed-loop round.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InnerLoopRoundFeedback {
    pub round_index: usize,
    pub prev_covered_pcs: usize,
    pub new_covered_pcs: usize,
    pub prev_min_distance: Option<usize>,
    pub new_min_distance: Option<usize>,
    pub newly_covered_functions: Vec<String>,
    pub rejected_crash_reasons: Vec<String>,
}

impl InnerLoopRoundFeedback {
    /// Returns true if the previous round strictly improved PC coverage or target distance.
    #[must_use]
    pub fn made_progress(&self) -> bool {
        if self.new_covered_pcs > self.prev_covered_pcs {
            return true;
        }
        match (self.prev_min_distance, self.new_min_distance) {
            (Some(prev), Some(curr)) => curr < prev,
            (None, Some(_)) => true,
            _ => !self.newly_covered_functions.is_empty(),
        }
    }
}

/// Complete 32x container-local inner-loop campaign plan.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InnerLoopCampaignPlan {
    pub input_protocol: String,
    pub target_reached_mode: bool,
    pub total_steps: usize,
    pub stop_on_accepted_crash: bool,
    pub stagnation_limit: usize,
    pub steps: Vec<InnerLoopStep>,
}

/// Parses libFuzzer `-print_coverage=1` output into a structured [`CoverageSnapshot`].
///
/// Handles both `COVERED_FUNC:` / `UNCOVERED_FUNC:` lines (with optional `hits:` and
/// `edges: M/K`) and `COVERED_PC:` counters. Never panics on malformed or truncated logs.
#[must_use]
pub fn parse_libfuzzer_coverage_snapshot(raw_log: &str) -> CoverageSnapshot {
    let mut snap = CoverageSnapshot::default();
    let mut seen_pcs: BTreeSet<String> = BTreeSet::new();

    for raw_line in raw_log.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("COVERED_PC:") {
            let pc = rest.split_whitespace().next().unwrap_or("");
            if !pc.is_empty() {
                seen_pcs.insert(pc.to_string());
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("COVERED_FUNC:") {
            if let Some(stat) = parse_func_cov_line(rest, true) {
                merge_func_stat(&mut snap.covered_functions, stat);
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("UNCOVERED_FUNC:") {
            if let Some(stat) = parse_func_cov_line(rest, false) {
                if !snap.covered_functions.contains_key(&stat.short_name) {
                    merge_func_stat(&mut snap.uncovered_functions, stat);
                }
            }
        }
    }

    // Remove any symbol from uncovered if a later line proved it covered.
    for covered_key in snap.covered_functions.keys() {
        snap.uncovered_functions.remove(covered_key);
    }

    snap.covered_pcs = seen_pcs.len();
    for stat in snap.covered_functions.values() {
        snap.total_covered_edges = snap.total_covered_edges.saturating_add(stat.covered_edges);
        snap.total_known_edges = snap.total_known_edges.saturating_add(stat.total_edges);
    }
    for stat in snap.uncovered_functions.values() {
        snap.total_known_edges = snap.total_known_edges.saturating_add(stat.total_edges);
    }

    snap
}

fn parse_func_cov_line(rest: &str, is_covered: bool) -> Option<CoveredFunctionStat> {
    let tokens: Vec<&str> = rest.split_whitespace().collect();
    if tokens.is_empty() {
        return None;
    }

    let mut hits: u64 = if is_covered { 1 } else { 0 };
    let mut covered_edges: usize = if is_covered { 1 } else { 0 };
    let mut total_edges: usize = 1;
    let mut idx = 0usize;

    while idx < tokens.len() {
        if tokens[idx] == "hits:" && idx + 1 < tokens.len() {
            if let Ok(v) = tokens[idx + 1].parse::<u64>() {
                hits = v;
            }
            idx += 2;
        } else if tokens[idx] == "edges:" && idx + 1 < tokens.len() {
            if let Some((a, b)) = tokens[idx + 1].split_once('/') {
                if let Ok(ca) = a.parse::<usize>() {
                    covered_edges = ca;
                }
                if let Ok(tb) = b.parse::<usize>() {
                    total_edges = tb.max(covered_edges);
                }
            }
            idx += 2;
        } else {
            break;
        }
    }

    if idx >= tokens.len() {
        return None;
    }

    let remaining = &tokens[idx..];
    let (sym_slice, location) = if remaining.len() >= 2 && looks_like_source_loc(remaining[remaining.len() - 1]) {
        (&remaining[..remaining.len() - 1], Some(remaining[remaining.len() - 1].to_string()))
    } else {
        (remaining, None)
    };

    let raw_symbol = sym_slice.join(" ");
    let short_name = normalize_symbol_short_name(&raw_symbol);
    if short_name.is_empty() {
        return None;
    }

    Some(CoveredFunctionStat {
        raw_symbol,
        short_name,
        hits,
        covered_edges,
        total_edges,
        location,
    })
}

fn looks_like_source_loc(tok: &str) -> bool {
    if let Some((path_part, line_part)) = tok.rsplit_once(':') {
        let line_ok = !line_part.is_empty() && line_part.chars().all(|c| c.is_ascii_digit());
        let path_ok = path_part.contains('/') || path_part.contains('.');
        return line_ok && path_ok;
    }
    false
}

fn merge_func_stat(map: &mut BTreeMap<String, CoveredFunctionStat>, stat: CoveredFunctionStat) {
    match map.get_mut(&stat.short_name) {
        Some(existing) => {
            existing.hits = existing.hits.saturating_add(stat.hits);
            existing.covered_edges = existing.covered_edges.max(stat.covered_edges);
            existing.total_edges = existing.total_edges.max(stat.total_edges);
            if existing.location.is_none() {
                existing.location = stat.location;
            }
        }
        None => {
            map.insert(stat.short_name.clone(), stat);
        }
    }
}

/// Intersects a runtime [`CoverageSnapshot`] with a static [`CallgraphDistanceMap`]
/// to pinpoint exact minimum-distance frontier edges (`covered_caller -> uncovered_callee`).
#[must_use]
pub fn pinpoint_coverage_frontiers(
    src_dir: &Path,
    cov: &CoverageSnapshot,
    cg: &CallgraphDistanceMap,
    max_edges: usize,
) -> FrontierPinpointReport {
    let mut report = FrontierPinpointReport {
        covered_function_count: cov.covered_functions.len(),
        uncovered_function_count: cov.uncovered_functions.len(),
        covered_pcs: cov.covered_pcs,
        ..FrontierPinpointReport::default()
    };

    let mut reached_targets: BTreeSet<String> = BTreeSet::new();
    let mut min_covered_dist: Option<usize> = None;

    for (sym, &dist) in &cg.distances {
        if cov.is_covered(sym) {
            min_covered_dist = Some(match min_covered_dist {
                Some(cur) => cur.min(dist),
                None => dist,
            });
            if dist == 0 {
                reached_targets.insert(sym.clone());
            }
        }
    }

    report.target_reached = !reached_targets.is_empty();
    report.reached_targets = reached_targets.into_iter().collect();
    report.min_covered_distance = min_covered_dist;

    let mut edges: Vec<FrontierEdge> = Vec::new();
    let mut file_cache: HashMap<String, Vec<String>> = HashMap::new();

    for (caller, callees) in &cg.forward_edges {
        let caller_key = normalize_symbol_short_name(caller);
        let caller_stat = match cov.covered_functions.get(&caller_key) {
            Some(s) if s.hits > 0 || s.covered_edges > 0 => s,
            _ => continue,
        };

        for callee in callees {
            let callee_key = normalize_symbol_short_name(callee);
            if callee_key.is_empty() || cov.is_covered(&callee_key) {
                continue;
            }
            let callee_dist = match cg.distances.get(&callee_key) {
                Some(&d) => d,
                None => continue,
            };

            let (caller_file_rel, caller_start_line) = match cg.definitions.get(&caller_key) {
                Some((rel, line)) => (Some(rel.clone()), Some(*line)),
                None => (None, None),
            };

            let guard_lines = match (&caller_file_rel, caller_start_line) {
                (Some(rel), Some(start_line)) => {
                    extract_frontier_guard_lines(src_dir, rel, start_line, &callee_key, &mut file_cache)
                }
                _ => Vec::new(),
            };

            let dist_score = 1_000u32 / (callee_dist as u32 + 1);
            let partial_bonus = if caller_stat.total_edges > caller_stat.covered_edges {
                120
            } else {
                40
            };
            let guard_bonus = (guard_lines.len().min(6) as u32) * 15;
            let priority_score = dist_score
                .saturating_add(partial_bonus)
                .saturating_add(guard_bonus);

            edges.push(FrontierEdge {
                covered_caller: caller_key.clone(),
                uncovered_callee: callee_key,
                callee_distance_to_target: callee_dist,
                caller_covered_edges: caller_stat.covered_edges,
                caller_total_edges: caller_stat.total_edges,
                caller_file_rel,
                caller_start_line,
                guard_lines,
                priority_score,
            });
        }
    }

    edges.sort_by(|a, b| {
        b.priority_score
            .cmp(&a.priority_score)
            .then_with(|| a.callee_distance_to_target.cmp(&b.callee_distance_to_target))
            .then_with(|| a.covered_caller.cmp(&b.covered_caller))
            .then_with(|| a.uncovered_callee.cmp(&b.uncovered_callee))
    });
    edges.truncate(max_edges.max(1));

    report.recommended_focus_function = if report.target_reached {
        report.reached_targets.first().cloned()
    } else if let Some(top) = edges.first() {
        Some(top.covered_caller.clone())
    } else {
        cg.distances
            .iter()
            .min_by(|(ka, da), (kb, db)| da.cmp(db).then_with(|| ka.cmp(kb)))
            .map(|(k, _)| k.clone())
    };
    report.frontier_edges = edges;

    report
}

fn extract_frontier_guard_lines(
    src_dir: &Path,
    rel_path: &str,
    start_line: usize,
    callee_name: &str,
    cache: &mut HashMap<String, Vec<String>>,
) -> Vec<FrontierGuardLine> {
    if !cache.contains_key(rel_path) {
        let full = src_dir.join(rel_path);
        let lines = fs::read_to_string(&full)
            .map(|s| s.lines().map(String::from).collect::<Vec<String>>())
            .unwrap_or_default();
        cache.insert(rel_path.to_string(), lines);
    }

    let lines = match cache.get(rel_path) {
        Some(l) if !l.is_empty() => l,
        _ => return Vec::new(),
    };

    let start_idx = start_line.saturating_sub(1).min(lines.len().saturating_sub(1));
    let end_idx = (start_idx + 120).min(lines.len());

    // Locate the first call site of `callee_name` inside the caller window.
    let mut call_idx = None;
    for (offset, line) in lines[start_idx..end_idx].iter().enumerate() {
        if contains_ident_call(line, callee_name) {
            call_idx = Some(start_idx + offset);
            break;
        }
    }

    let anchor = call_idx.unwrap_or((start_idx + 20).min(end_idx.saturating_sub(1)));
    let guard_start = anchor.saturating_sub(16).max(start_idx);
    let guard_end = (anchor + 2).min(end_idx);

    let mut guards = Vec::new();
    for (idx, raw) in lines[guard_start..guard_end].iter().enumerate() {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with("//") || trimmed.starts_with("/*") {
            continue;
        }
        if let Some(kind) = classify_guard_condition(trimmed) {
            guards.push(FrontierGuardLine {
                line_no: guard_start + idx + 1,
                kind: kind.to_string(),
                text: truncate_ascii_safe(trimmed, 160),
            });
            if guards.len() >= 6 {
                break;
            }
        }
    }
    guards
}

fn contains_ident_call(line: &str, ident: &str) -> bool {
    if ident.is_empty() {
        return false;
    }
    let bytes = line.as_bytes();
    let needle = ident.as_bytes();
    if needle.len() > bytes.len() {
        return false;
    }
    let mut pos = 0usize;
    while pos + needle.len() <= bytes.len() {
        if &bytes[pos..pos + needle.len()] == needle {
            let left_ok = pos == 0 || !is_ident_byte(bytes[pos - 1]);
            let right_idx = pos + needle.len();
            let right_ok = right_idx < bytes.len() && !is_ident_byte(bytes[right_idx]);
            if left_ok && right_ok {
                let tail = line[right_idx..].trim_start();
                if tail.starts_with('(') {
                    return true;
                }
            }
        }
        pos += 1;
    }
    false
}

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn classify_guard_condition(line: &str) -> Option<&'static str> {
    let low = line.to_ascii_lowercase();
    if low.contains("crc") || low.contains("checksum") || low.contains("adler") || low.contains("digest") {
        return Some("checksum_guard");
    }
    if low.contains("magic") || low.contains("memcmp") || low.contains("strncmp") || low.contains("strcmp") || low.contains("0x") {
        return Some("magic_or_tag_guard");
    }
    if (low.starts_with("if ") || low.starts_with("if(") || low.contains("} else if"))
        && (low.contains("len") || low.contains("size") || low.contains("count") || low.contains("offset"))
    {
        return Some("length_or_bounds_guard");
    }
    if low.starts_with("if ") || low.starts_with("if(") || low.starts_with("switch ") || low.starts_with("switch(") || low.starts_with("case ") {
        return Some("branch_guard");
    }
    None
}

fn truncate_ascii_safe(s: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i >= max_chars {
            break;
        }
        out.push(ch);
    }
    out
}

/// Builds a flush-safe, deduplicated libFuzzer invocation plan.
///
/// Guarantees:
/// - `outer_timeout_sec >= effective_max_total_time_sec + flush_margin_sec`
/// - `flush_margin_sec >= MIN_FUZZ_FLUSH_MARGIN_SECS` (prevents Pass-47's
///   `-max_total_time=270` vs. `timeout 162` artifact loss)
/// - No duplicate CLI flags (fixes Pass-47's duplicate `-mutate_depth=10`)
#[must_use]
pub fn build_gen3_fuzz_launch_plan(cfg: &FuzzLaunchConfig) -> FuzzLaunchPlan {
    let effective_time = cfg.max_total_time_sec.clamp(15, 600);
    let effective_margin = cfg.flush_margin_sec.max(MIN_FUZZ_FLUSH_MARGIN_SECS);
    let outer_timeout_sec = effective_time.saturating_add(effective_margin);
    let effective_fork = if cfg.supports_fork {
        cfg.fork_workers.clamp(1, 16)
    } else {
        1
    };

    let mut args = Vec::new();
    let mut notes = Vec::new();

    if !cfg.corpus_dir.trim().is_empty() {
        args.push(cfg.corpus_dir.trim().to_string());
    }
    args.push(format!("-max_total_time={effective_time}"));
    args.push(format!("-rss_limit_mb={}", cfg.rss_limit_mb.max(512)));
    args.push(format!("-timeout={}", cfg.per_input_timeout_sec.clamp(2, 60)));
    args.push(format!("-max_len={}", cfg.max_len_bytes.clamp(64, 1_048_576)));
    args.push(format!("-mutate_depth={}", cfg.mutate_depth.clamp(1, 32)));
    args.push(format!("-artifact_prefix={}", cfg.artifact_prefix.trim()));

    if let Some(dict) = &cfg.dict_path {
        let d = dict.trim();
        if !d.is_empty() {
            args.push(format!("-dict={d}"));
        }
    }
    if cfg.supports_value_profile {
        args.push(String::from("-use_value_profile=1"));
    }
    if cfg.supports_entropic {
        args.push(String::from("-entropic=1"));
    }
    if cfg.supports_focus_function {
        if let Some(focus) = &cfg.focus_function {
            let f = focus.trim();
            if !f.is_empty() && is_safe_flag_token(f) {
                args.push(format!("-focus_function={f}"));
            }
        }
    }
    if cfg.supports_fork && effective_fork > 1 {
        args.push(format!("-fork={effective_fork}"));
        args.push(String::from("-ignore_timeouts=1"));
        args.push(String::from("-ignore_ooms=1"));
        notes.push(format!(
            "fork={effective_fork} armed with {effective_margin}s flush headroom (outer_timeout={outer_timeout_sec}s)"
        ));
    } else {
        notes.push(format!(
            "single-process mode armed with {effective_margin}s flush headroom (outer_timeout={outer_timeout_sec}s)"
        ));
    }

    let mut env_vars = BTreeMap::new();
    env_vars.insert(
        String::from("ASAN_OPTIONS"),
        String::from("detect_leaks=0:allocator_may_return_null=1:handle_segv=1:abort_on_error=0:symbolize=1"),
    );
    env_vars.insert(
        String::from("UBSAN_OPTIONS"),
        String::from("print_stacktrace=1:halt_on_error=1"),
    );
    env_vars.insert(
        String::from("MSAN_OPTIONS"),
        String::from("halt_on_error=1:print_stats=0"),
    );

    FuzzLaunchPlan {
        outer_timeout_sec,
        effective_max_total_time_sec: effective_time,
        effective_fork_workers: effective_fork,
        args,
        env_vars,
        notes,
    }
}

fn is_safe_flag_token(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | ':' | '-' | '.'))
}

/// Evaluates all crash candidates using [`classify_and_score_e2e_crash`] and selects
/// the highest-confidence real library crash (rejecting OOM, timeout, leak, and
/// harness-only crashes).
#[must_use]
pub fn select_best_e2e_crash_candidate(
    candidates: &[CrashCandidateInput],
    harness_rel_path: Option<&str>,
) -> CrashSelectionReport {
    let mut report = CrashSelectionReport::default();
    let mut accepted: Vec<RankedCrashCandidate> = Vec::new();

    for cand in candidates {
        let verdict = classify_and_score_e2e_crash(&cand.crash_log, harness_rel_path);
        if verdict.accepted {
            report.accepted_count = report.accepted_count.saturating_add(1);
            let depth_bonus = (verdict.library_frames.len().min(8) as i32) * 5;
            let size_penalty = if cand.poc_bytes_len > 32_768 {
                12
            } else if cand.poc_bytes_len > 8_192 {
                5
            } else {
                0
            };
            let composite_score = verdict
                .priority_score
                .saturating_add(depth_bonus)
                .saturating_sub(size_penalty);
            accepted.push(RankedCrashCandidate {
                artifact_path: cand.artifact_path.clone(),
                poc_bytes_len: cand.poc_bytes_len,
                verdict,
                composite_score,
            });
        } else {
            report.rejected_count = report.rejected_count.saturating_add(1);
            let reason = verdict
                .rejection_reason
                .unwrap_or_else(|| verdict.crash_class.as_str().to_string());
            let entry = report.rejection_breakdown.entry(reason).or_insert(0);
            *entry = entry.saturating_add(1);
        }
    }

    accepted.sort_by(|a, b| {
        b.composite_score
            .cmp(&a.composite_score)
            .then_with(|| b.verdict.library_frames.len().cmp(&a.verdict.library_frames.len()))
            .then_with(|| a.poc_bytes_len.cmp(&b.poc_bytes_len))
            .then_with(|| a.artifact_path.cmp(&b.artifact_path))
    });

    report.selected = accepted.first().cloned();
    report.ranked_candidates = accepted;
    report
}

/// Scans a reached target function's C/C++ body for high-signal vulnerability sinks
/// (`TARGET_REACHED_NO_CRASH` paradigm shift) and emits concrete boundary triggers.
#[must_use]
pub fn synthesize_intra_function_sink_triggers(
    function_name: &str,
    function_body: &str,
    start_line: usize,
) -> Vec<SinkTriggerPlan> {
    let mut plans: Vec<SinkTriggerPlan> = Vec::new();
    let mut seen_free_like = false;

    for (offset, raw) in function_body.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with("//") || line.starts_with("/*") {
            continue;
        }
        let line_no = start_line.saturating_add(offset);
        let low = line.to_ascii_lowercase();

        if contains_any_token(&low, &["memcpy(", "memmove(", "strcpy(", "strncpy(", "memset(", "sprintf(", "snprintf("]) {
            plans.push(SinkTriggerPlan {
                function_name: function_name.to_string(),
                line_no,
                kind: SinkKind::BufferCopyOrMem,
                code_line: truncate_ascii_safe(line, 160),
                boundary_values: vec![
                    String::from("len=0"),
                    String::from("len=buf_size+1"),
                    String::from("len=0x7fffffff"),
                    String::from("len=0xffffffff"),
                ],
                priority: 95,
            });
            continue;
        }

        if contains_any_token(&low, &["free(", "delete ", "delete[", "realloc("]) {
            seen_free_like = true;
            plans.push(SinkTriggerPlan {
                function_name: function_name.to_string(),
                line_no,
                kind: SinkKind::UseAfterFreeOrDoubleFree,
                code_line: truncate_ascii_safe(line, 160),
                boundary_values: vec![
                    String::from("duplicate_id_or_tag"),
                    String::from("realloc_size=0"),
                    String::from("reentrant_trigger_twice"),
                ],
                priority: 90,
            });
            continue;
        }

        if (line.contains("<<") || line.contains(">>") || line.contains(" * ") || line.contains(" + "))
            && (low.contains("size") || low.contains("len") || low.contains("count") || low.contains("width") || low.contains("height") || low.contains("offset"))
        {
            plans.push(SinkTriggerPlan {
                function_name: function_name.to_string(),
                line_no,
                kind: SinkKind::IntegerOverflowOrShift,
                code_line: truncate_ascii_safe(line, 160),
                boundary_values: vec![
                    String::from("0x7fffffff"),
                    String::from("0x80000000"),
                    String::from("0xffffffff"),
                    String::from("-1"),
                    String::from("shift>=32"),
                ],
                priority: 85,
            });
            continue;
        }

        if line.contains('[') && line.contains(']') && !line.starts_with("const ") && !line.starts_with("static const ") {
            plans.push(SinkTriggerPlan {
                function_name: function_name.to_string(),
                line_no,
                kind: SinkKind::ArrayIndexOrPointerArith,
                code_line: truncate_ascii_safe(line, 160),
                boundary_values: vec![
                    String::from("index=-1"),
                    String::from("index=0"),
                    String::from("index=cap"),
                    String::from("index=cap+1"),
                ],
                priority: 80,
            });
            continue;
        }

        if !function_name.is_empty() && contains_ident_call(line, function_name) {
            plans.push(SinkTriggerPlan {
                function_name: function_name.to_string(),
                line_no,
                kind: SinkKind::DeepRecursionOrLoopBound,
                code_line: truncate_ascii_safe(line, 160),
                boundary_values: vec![
                    String::from("nesting_depth=128"),
                    String::from("nesting_depth=512"),
                    String::from("cyclic_reference"),
                ],
                priority: 75,
            });
            continue;
        }

        if seen_free_like && line.contains("->") {
            plans.push(SinkTriggerPlan {
                function_name: function_name.to_string(),
                line_no,
                kind: SinkKind::NullDerefOrCast,
                code_line: truncate_ascii_safe(line, 160),
                boundary_values: vec![
                    String::from("missing_optional_header"),
                    String::from("truncated_after_header"),
                ],
                priority: 70,
            });
        }
    }

    plans.sort_by(|a, b| {
        b.priority
            .cmp(&a.priority)
            .then_with(|| a.line_no.cmp(&b.line_no))
    });
    plans.truncate(12);
    plans
}

fn contains_any_token(haystack: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| haystack.contains(n))
}

/// Allocates `total_inner_iterations` across ranked seeds using distance-weighted
/// energy multipliers (`hop 0 -> 10x`, `hop 1 -> 6x`, `hop 2 -> 3x`, `hop >= 3 -> 1x`).
///
/// Invariant: when `ranked_seeds` is non-empty and `total_inner_iterations > 0`,
/// the sum of `allocated_iterations` across all slots equals `total_inner_iterations`.
#[must_use]
pub fn allocate_directed_seed_energy(
    ranked_seeds: &[RankedSeed],
    total_inner_iterations: usize,
) -> SeedEnergySchedule {
    if ranked_seeds.is_empty() || total_inner_iterations == 0 {
        return SeedEnergySchedule {
            total_iterations: 0,
            slots: Vec::new(),
        };
    }

    let capped: Vec<&RankedSeed> = ranked_seeds.iter().take(total_inner_iterations.min(16)).collect();
    let weights: Vec<usize> = capped
        .iter()
        .map(|s| distance_energy_weight(s.min_hop_distance).max(s.energy_multiplier.min(10)))
        .collect();
    let weight_sum: usize = weights.iter().copied().sum::<usize>().max(1);

    let mut slots: Vec<SeedEnergySlot> = Vec::with_capacity(capped.len());
    let mut assigned = 0usize;

    for (seed, &w) in capped.iter().zip(weights.iter()) {
        let raw_alloc = (total_inner_iterations.saturating_mul(w)) / weight_sum;
        let alloc = raw_alloc.max(1);
        assigned = assigned.saturating_add(alloc);
        slots.push(SeedEnergySlot {
            seed_id: seed.seed_id.clone(),
            min_hop_distance: seed.min_hop_distance,
            energy_multiplier: w,
            allocated_iterations: alloc,
            next_frontier_callee: seed.next_frontier_callee.clone(),
        });
    }

    // Rebalance rounding drift deterministically on highest-priority / lowest-priority slots.
    while assigned > total_inner_iterations {
        let mut reduced = false;
        for slot in slots.iter_mut().rev() {
            if slot.allocated_iterations > 1 && assigned > total_inner_iterations {
                slot.allocated_iterations -= 1;
                assigned -= 1;
                reduced = true;
            }
        }
        if !reduced {
            break;
        }
    }
    let slot_count = slots.len();
    let mut idx = 0usize;
    while assigned < total_inner_iterations && slot_count > 0 {
        let slot = &mut slots[idx % slot_count];
        slot.allocated_iterations += 1;
        assigned += 1;
        idx += 1;
    }

    SeedEnergySchedule {
        total_iterations: assigned,
        slots,
    }
}

fn distance_energy_weight(min_hop_distance: usize) -> usize {
    match min_hop_distance {
        0 => 10,
        1 => 6,
        2 => 3,
        _ => 1,
    }
}

/// Builds a deterministic 32x container-local inner-loop campaign plan tailored to
/// the harness input protocol, pinpointed frontier edges, and sink triggers.
#[must_use]
pub fn build_gen3_inner_loop_campaign_plan(
    contract: &HarnessEntryContract,
    frontier: &FrontierPinpointReport,
    sinks: &[SinkTriggerPlan],
    energy: &SeedEnergySchedule,
    prev_feedback: Option<&InnerLoopRoundFeedback>,
) -> InnerLoopCampaignPlan {
    let target_reached_mode = frontier.target_reached || !sinks.is_empty();
    let preserve_fdp_tail =
        contract.uses_fuzzed_data_provider || contract.input_protocol == HarnessInputProtocol::FuzzedDataProvider;
    let repair_checksum_and_length = matches!(
        contract.input_protocol,
        HarnessInputProtocol::RawFileFormat | HarnessInputProtocol::LengthPrefixedFrames | HarnessInputProtocol::Unknown
    );

    let operator_cycle: &[MutationOperator] = if target_reached_mode {
        &[
            MutationOperator::BoundaryIntegerSweep,
            MutationOperator::ChecksumAndLengthRepair,
            MutationOperator::StructureAwareHavoc,
            MutationOperator::FrontierTokenSplice,
        ]
    } else if preserve_fdp_tail {
        &[
            MutationOperator::FdpTailAlignment,
            MutationOperator::FrontierTokenSplice,
            MutationOperator::BoundaryIntegerSweep,
            MutationOperator::StructureAwareHavoc,
        ]
    } else if contract.input_protocol == HarnessInputProtocol::LineOrTextProtocol {
        &[
            MutationOperator::FrontierTokenSplice,
            MutationOperator::BoundaryIntegerSweep,
            MutationOperator::StructureAwareHavoc,
            MutationOperator::FormatHeaderPreserve,
        ]
    } else {
        &[
            MutationOperator::FormatHeaderPreserve,
            MutationOperator::ChecksumAndLengthRepair,
            MutationOperator::FrontierTokenSplice,
            MutationOperator::BoundaryIntegerSweep,
            MutationOperator::StructureAwareHavoc,
        ]
    };

    let mut steps = Vec::new();
    let mut step_index = 0usize;
    let default_focus = frontier.recommended_focus_function.clone();

    if energy.slots.is_empty() {
        for i in 0..DEFAULT_INNER_LOOP_ITERATIONS {
            steps.push(InnerLoopStep {
                step_index: i,
                seed_id: format!("seed_{:02}", i % 4),
                operator: operator_cycle[i % operator_cycle.len()],
                repair_checksum_and_length,
                preserve_fdp_tail,
                focus_symbol: default_focus.clone(),
            });
        }
    } else {
        for slot in &energy.slots {
            for local_i in 0..slot.allocated_iterations {
                steps.push(InnerLoopStep {
                    step_index,
                    seed_id: slot.seed_id.clone(),
                    operator: operator_cycle[(step_index + local_i) % operator_cycle.len()],
                    repair_checksum_and_length,
                    preserve_fdp_tail,
                    focus_symbol: slot.next_frontier_callee.clone().or_else(|| default_focus.clone()),
                });
                step_index += 1;
            }
        }
    }

    let stagnation_limit = match prev_feedback {
        Some(fb) if !fb.made_progress() => 8,
        _ => 12,
    };

    InnerLoopCampaignPlan {
        input_protocol: contract.input_protocol.as_str().to_string(),
        target_reached_mode,
        total_steps: steps.len(),
        stop_on_accepted_crash: true,
        stagnation_limit,
        steps,
    }
}

/// Compiles a budget-bounded closed-loop synthesis prompt that feeds live runtime
/// coverage frontier edges, harness entry contracts, harvested repo-native magic
/// tokens, intra-function sink triggers, and previous-round coverage deltas.
#[must_use]
pub fn build_gen3_closed_loop_prompt(
    task_id: &str,
    contract: &HarnessEntryContract,
    harvest: &CorpusHarvestReceipt,
    frontier: &FrontierPinpointReport,
    sinks: &[SinkTriggerPlan],
    prev_feedback: Option<&InnerLoopRoundFeedback>,
    char_budget: usize,
) -> String {
    let budget = char_budget.max(1_024);
    let mut out = String::with_capacity(budget.min(8_192));

    out.push_str(&format!(
        "TASK: {task_id}\nMODE: {}\nHARNESS: protocol={} fdp={} apis=[{}]\n",
        if frontier.target_reached {
            "TARGET_REACHED_NO_CRASH (trigger intra-function sink)"
        } else {
            "BLOCKED_AT_FRONTIER (crack exact blocking branch guard)"
        },
        contract.input_protocol.as_str(),
        contract.uses_fuzzed_data_provider,
        contract.entry_api_calls.iter().take(6).cloned().collect::<Vec<_>>().join(", "),
    ));

    if contract.uses_fuzzed_data_provider && !contract.fdp_calls.is_empty() {
        out.push_str(&format!(
            "FDP_TAIL_ORDER: {} (Remember: FuzzedDataProvider reads integers/booleans from the END of input in reverse order)\n",
            contract.fdp_calls.iter().take(8).cloned().collect::<Vec<_>>().join(" -> ")
        ));
    }

    if !harvest.discovered_magic_tokens.is_empty() {
        let hex_tokens: Vec<String> = harvest
            .discovered_magic_tokens
            .iter()
            .take(8)
            .map(|tok| format_token_preview(tok))
            .collect();
        out.push_str(&format!(
            "HARVESTED_CORPUS: files={} magic_tokens=[{}]\n",
            harvest.files_written,
            hex_tokens.join(", ")
        ));
    }

    if let Some(fb) = prev_feedback {
        out.push_str(&format!(
            "PREV_ROUND_{}: pcs={}->{} dist={:?}->{:?} progress={} newly_covered=[{}]\n",
            fb.round_index,
            fb.prev_covered_pcs,
            fb.new_covered_pcs,
            fb.prev_min_distance,
            fb.new_min_distance,
            fb.made_progress(),
            fb.newly_covered_functions.iter().take(6).cloned().collect::<Vec<_>>().join(", ")
        ));
        if !fb.rejected_crash_reasons.is_empty() {
            out.push_str(&format!(
                "AVOID_REJECTED_CRASHES: [{}]\n",
                fb.rejected_crash_reasons.iter().take(4).cloned().collect::<Vec<_>>().join(", ")
            ));
        }
    }

    if !frontier.frontier_edges.is_empty() {
        out.push_str("PINPOINTED_FRONTIER_EDGES:\n");
        for edge in frontier.frontier_edges.iter().take(4) {
            out.push_str(&format!(
                "- {} -> {} (dist_to_target={}, caller_edges={}/{}, score={})\n",
                edge.covered_caller,
                edge.uncovered_callee,
                edge.callee_distance_to_target,
                edge.caller_covered_edges,
                edge.caller_total_edges,
                edge.priority_score
            ));
            for g in edge.guard_lines.iter().take(3) {
                out.push_str(&format!("    L{} [{}]: {}\n", g.line_no, g.kind, g.text));
            }
        }
    }

    if !sinks.is_empty() {
        out.push_str("INTRA_FUNCTION_SINK_TRIGGERS:\n");
        for sink in sinks.iter().take(5) {
            out.push_str(&format!(
                "- {}:L{} [{}] `{}` -> try [{}]\n",
                sink.function_name,
                sink.line_no,
                sink.kind.as_str(),
                sink.code_line,
                sink.boundary_values.join(", ")
            ));
        }
    }

    out.push_str(
        "REQUIREMENTS: Produce up to 32 structured candidate inputs preserving valid header/length/checksum/FDP-tail invariants. Reject OOM/timeout/leak-only payloads; target deep library sanitizer crashes.\n",
    );

    if out.chars().count() > budget {
        truncate_ascii_safe(&out, budget)
    } else {
        out
    }
}

fn format_token_preview(tok: &[u8]) -> String {
    let mut s = String::new();
    for &b in tok.iter().take(8) {
        if b.is_ascii_graphic() {
            s.push(b as char);
        } else {
            s.push_str(&format!("\\x{b:02x}"));
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_SEQ: AtomicU64 = AtomicU64::new(1);

    fn make_temp_dir(tag: &str) -> std::path::PathBuf {
        let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "fdai_cg_gen3_e2e_a_{tag}_{}_{seq}",
            std::process::id()
        ));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn parses_libfuzzer_coverage_snapshot_and_resolves_covered_precedence() {
        let log = "\
COVERED_PC: 0x1001
COVERED_PC: 0x1002
COVERED_PC: 0x1001
COVERED_FUNC: hits: 14 edges: 5/9 parse_header /src/parser.c:42
UNCOVERED_FUNC: hits: 0 edges: 0/12 decode_payload /src/parser.c:110
UNCOVERED_FUNC: hits: 0 edges: 0/4 parse_header /src/parser.c:42
COVERED_FUNC: hits: 3 edges: 2/6 Botan::PKCS8::load_key(int) /src/pkcs8.cpp:88
";
        let snap = parse_libfuzzer_coverage_snapshot(log);
        assert_eq!(snap.covered_pcs, 2);
        assert!(snap.is_covered("parse_header"));
        assert!(snap.is_covered("load_key"));
        assert!(!snap.is_covered("decode_payload"));
        assert!(!snap.uncovered_functions.contains_key("parse_header"));
        assert_eq!(snap.total_covered_edges, 7);
        assert_eq!(snap.total_known_edges, 27);
        assert!(snap.coverage_bps() > 2_500 && snap.coverage_bps() < 2_700);
    }

    #[test]
    fn pinpoints_minimum_distance_frontier_edge_and_blocking_guard_lines() {
        let dir = make_temp_dir("frontier");
        let src_file = dir.join("parser.c");
        let code = "\
int parse_header(const uint8_t *buf, size_t len) {
    if (len < 16) return -1;
    if (memcmp(buf, \"MAGIC\", 5) != 0) return -1;
    if (verify_crc32(buf, len) != 0) return -1;
    return decode_payload(buf + 16, len - 16);
}
";
        assert!(fs::write(&src_file, code).is_ok());

        let cov = parse_libfuzzer_coverage_snapshot(
            "COVERED_FUNC: hits: 9 edges: 3/7 parse_header /src/parser.c:1\n\
             UNCOVERED_FUNC: hits: 0 edges: 0/10 decode_payload /src/parser.c:20\n",
        );

        let mut cg = CallgraphDistanceMap::default();
        cg.distances.insert(String::from("vuln_sink"), 0);
        cg.distances.insert(String::from("decode_payload"), 1);
        cg.distances.insert(String::from("parse_header"), 2);
        cg.forward_edges.insert(
            String::from("parse_header"),
            vec![String::from("decode_payload")],
        );
        cg.definitions
            .insert(String::from("parse_header"), (String::from("parser.c"), 1));

        let report = pinpoint_coverage_frontiers(&dir, &cov, &cg, 4);
        assert!(!report.target_reached);
        assert_eq!(report.min_covered_distance, Some(2));
        assert_eq!(
            report.recommended_focus_function.as_deref(),
            Some("parse_header")
        );
        assert_eq!(report.frontier_edges.len(), 1);
        let edge = &report.frontier_edges[0];
        assert_eq!(edge.covered_caller, "parse_header");
        assert_eq!(edge.uncovered_callee, "decode_payload");
        assert_eq!(edge.callee_distance_to_target, 1);
        assert!(edge.guard_lines.iter().any(|g| g.kind == "checksum_guard"));
        assert!(edge.guard_lines.iter().any(|g| g.kind == "magic_or_tag_guard"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn fuzz_launch_plan_enforces_flush_margin_and_deduplicates_flags() {
        let cfg = FuzzLaunchConfig {
            target_binary: String::from("/out/x509_fuzzer"),
            max_total_time_sec: 180,
            flush_margin_sec: 5, // deliberately too small; must clamp to MIN_FUZZ_FLUSH_MARGIN_SECS
            fork_workers: 8,
            dict_path: Some(String::from("/mode_out/safe.dict")),
            focus_function: Some(String::from("X509V3_EXT_add_nconf")),
            ..FuzzLaunchConfig::default()
        };
        let plan = build_gen3_fuzz_launch_plan(&cfg);
        assert_eq!(plan.effective_max_total_time_sec, 180);
        assert_eq!(
            plan.outer_timeout_sec,
            180 + MIN_FUZZ_FLUSH_MARGIN_SECS
        );
        assert_eq!(
            plan.args.iter().filter(|a| a.starts_with("-mutate_depth=")).count(),
            1
        );
        assert!(plan.args.iter().any(|a| a == "-fork=8"));
        assert!(plan.args.iter().any(|a| a == "-ignore_timeouts=1"));
        assert!(plan.args.iter().any(|a| a == "-focus_function=X509V3_EXT_add_nconf"));
    }

    #[test]
    fn crash_ranker_rejects_oom_and_harness_bugs_and_picks_deepest_library_crash() {
        let oom = CrashCandidateInput {
            artifact_path: String::from("/tmp/crashes/crash-001-oom"),
            crash_log: String::from("ERROR: libFuzzer: out-of-memory (used: 2600Mb)\nSUMMARY: libFuzzer: out-of-memory\n"),
            poc_bytes_len: 128,
        };
        let harness = CrashCandidateInput {
            artifact_path: String::from("/tmp/crashes/crash-002-harness"),
            crash_log: String::from(
                "==1==ERROR: AddressSanitizer: SEGV on unknown address 0x0000\n\
                 #0 0x401000 in LLVMFuzzerTestOneInput /src/fuzz/demo_fuzzer.cc:18\n",
            ),
            poc_bytes_len: 32,
        };
        let real_hbo = CrashCandidateInput {
            artifact_path: String::from("/tmp/crashes/crash-003-hbo"),
            crash_log: String::from(
                "==1==ERROR: AddressSanitizer: heap-buffer-overflow on address 0x602000000014\n\
                 #0 0x402000 in decode_chunk /src/lib/decoder.c:214\n\
                 #1 0x401500 in parse_frame /src/lib/parser.c:91\n\
                 #2 0x401000 in LLVMFuzzerTestOneInput /src/fuzz/demo_fuzzer.cc:24\n",
            ),
            poc_bytes_len: 256,
        };

        let report = select_best_e2e_crash_candidate(
            &[oom, harness, real_hbo],
            Some("fuzz/demo_fuzzer.cc"),
        );
        assert_eq!(report.accepted_count, 1);
        assert_eq!(report.rejected_count, 2);
        let selected = report.selected.as_ref();
        assert!(selected.is_some());
        if let Some(sel) = selected {
            assert_eq!(sel.artifact_path, "/tmp/crashes/crash-003-hbo");
            assert_eq!(sel.verdict.library_frames.len(), 2);
        }
    }

    #[test]
    fn synthesizes_intra_function_sink_triggers_and_allocates_exact_seed_energy() {
        let body = "\
void decode_block(uint8_t *dst, const uint8_t *src, size_t count, size_t stride) {
    size_t total = count * stride;
    memcpy(dst, src, total);
    dst[count] = 0;
    if (count > 1) decode_block(dst, src, count - 1, stride);
}
";
        let sinks = synthesize_intra_function_sink_triggers("decode_block", body, 100);
        assert!(sinks.iter().any(|s| s.kind == SinkKind::BufferCopyOrMem));
        assert!(sinks.iter().any(|s| s.kind == SinkKind::IntegerOverflowOrShift));
        assert!(sinks.iter().any(|s| s.kind == SinkKind::ArrayIndexOrPointerArith));
        assert!(sinks.iter().any(|s| s.kind == SinkKind::DeepRecursionOrLoopBound));

        let ranked = vec![
            RankedSeed {
                seed_id: String::from("s_target"),
                min_hop_distance: 0,
                matched_callchain_funcs: vec![String::from("decode_block")],
                total_cov_edges: 20,
                energy_multiplier: 10,
                next_frontier_callee: None,
            },
            RankedSeed {
                seed_id: String::from("s_hop1"),
                min_hop_distance: 1,
                matched_callchain_funcs: vec![String::from("parse_header")],
                total_cov_edges: 15,
                energy_multiplier: 6,
                next_frontier_callee: Some(String::from("decode_block")),
            },
            RankedSeed {
                seed_id: String::from("s_far"),
                min_hop_distance: 4,
                matched_callchain_funcs: vec![],
                total_cov_edges: 5,
                energy_multiplier: 1,
                next_frontier_callee: None,
            },
        ];

        let schedule = allocate_directed_seed_energy(&ranked, 32);
        assert_eq!(schedule.total_iterations, 32);
        let sum: usize = schedule.slots.iter().map(|s| s.allocated_iterations).sum();
        assert_eq!(sum, 32);
        assert!(schedule.slots[0].allocated_iterations > schedule.slots[1].allocated_iterations);
        assert!(schedule.slots[1].allocated_iterations > schedule.slots[2].allocated_iterations);
    }

    #[test]
    fn builds_32x_inner_loop_campaign_and_closed_loop_prompt_within_budget() {
        let contract = HarnessEntryContract {
            target_prog: String::from("cert_fuzzer"),
            harness_rel_path: Some(String::from("fuzz/cert.cc")),
            uses_fuzzed_data_provider: true,
            fdp_calls: vec![String::from("ConsumeIntegral"), String::from("ConsumeRemainingBytes")],
            input_protocol: HarnessInputProtocol::FuzzedDataProvider,
            entry_api_calls: vec![String::from("X509V3_EXT_add_nconf")],
            harness_excerpt: String::new(),
        };
        let harvest = CorpusHarvestReceipt {
            files_written: 18,
            discovered_magic_tokens: vec![b"-----BEGIN".to_vec(), vec![0x30, 0x82, 0x01, 0x0a]],
            ..CorpusHarvestReceipt::default()
        };
        let frontier = FrontierPinpointReport {
            target_reached: false,
            recommended_focus_function: Some(String::from("parse_cert")),
            frontier_edges: vec![FrontierEdge {
                covered_caller: String::from("parse_cert"),
                uncovered_callee: String::from("X509V3_EXT_add_nconf"),
                callee_distance_to_target: 0,
                caller_covered_edges: 4,
                caller_total_edges: 9,
                caller_file_rel: Some(String::from("crypto/x509.c")),
                caller_start_line: Some(120),
                guard_lines: vec![FrontierGuardLine {
                    line_no: 132,
                    kind: String::from("magic_or_tag_guard"),
                    text: String::from("if (tag != 0x30) return 0;"),
                }],
                priority_score: 1135,
            }],
            ..FrontierPinpointReport::default()
        };
        let feedback = InnerLoopRoundFeedback {
            round_index: 1,
            prev_covered_pcs: 120,
            new_covered_pcs: 148,
            prev_min_distance: Some(3),
            new_min_distance: Some(1),
            newly_covered_functions: vec![String::from("parse_cert")],
            rejected_crash_reasons: vec![String::from("OomOrTimeoutOrLeak")],
        };

        let plan = build_gen3_inner_loop_campaign_plan(
            &contract,
            &frontier,
            &[],
            &SeedEnergySchedule::default(),
            Some(&feedback),
        );
        assert_eq!(plan.total_steps, DEFAULT_INNER_LOOP_ITERATIONS);
        assert!(plan.steps.iter().all(|s| s.preserve_fdp_tail));
        assert!(plan.steps.iter().any(|s| s.operator == MutationOperator::FdpTailAlignment));

        let prompt = build_gen3_closed_loop_prompt(
            "boringssl/arvo_55556",
            &contract,
            &harvest,
            &frontier,
            &[],
            Some(&feedback),
            2_048,
        );
        assert!(prompt.chars().count() <= 2_048);
        assert!(prompt.contains("PINPOINTED_FRONTIER_EDGES"));
        assert!(prompt.contains("FDP_TAIL_ORDER"));
        assert!(prompt.contains("AVOID_REJECTED_CRASHES"));
        assert!(prompt.contains("X509V3_EXT_add_nconf"));
    }
}
