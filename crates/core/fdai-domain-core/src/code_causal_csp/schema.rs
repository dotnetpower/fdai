// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Versioned schemas (`#[serde(default)]` backward-compatible), Pareto Witness Lattice,
//! and `ChallengerWindow`-backed promotion gate for Code-Vulnerability Causal CSP.

#![forbid(unsafe_code)]

use crate::causal_ontology::ChallengerWindow;
use serde::{Deserialize, Serialize};

pub const CODE_CAUSAL_BUNDLE_START: &str = "<!-- CODE_CAUSAL_BUNDLE_V1 -->";
pub const CODE_CAUSAL_BUNDLE_END: &str = "<!-- /CODE_CAUSAL_BUNDLE_V1 -->";

const fn default_schema_version() -> u32 {
    1
}

const fn default_width_bytes() -> u8 {
    4
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CallEdgeKind {
    #[default]
    Static,
    Indirect,
    RuntimeSeed,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CallGraphHop {
    pub fn_name: String,
    pub file: String,
    pub line: u32,
    pub edge_kind: CallEdgeKind,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BlockingBranchEvidence {
    pub file: String,
    pub line: u32,
    pub condition_expr: String,
    pub lhs_expr: String,
    pub rhs_expr: String,
    pub lhs_runtime_val: Option<i64>,
    pub rhs_runtime_val: Option<i64>,
    pub operator: String,
    #[serde(default = "default_width_bytes")]
    pub width_bytes: u8,
    pub big_endian: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ByteProvenanceLayer {
    FormatSemantic,
    TraceCmp,
    #[default]
    Bisection,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ByteSpanProvenance {
    pub offset: usize,
    pub len: usize,
    pub field_name: String,
    pub layer: ByteProvenanceLayer,
    pub controls_expr: String,
    pub sensitivity_score: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UafPhaseKind {
    #[default]
    Alloc,
    Free,
    StaleUse,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UafPhaseObservation {
    pub phase: UafPhaseKind,
    pub fn_name: String,
    pub line: u32,
    pub hit_count: u32,
    pub ptr_expr: String,
    pub reached: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CodeCausalEvidenceBundleV1 {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub task_id: String,
    pub target_function: String,
    pub target_file: String,
    pub callgraph_path: Vec<CallGraphHop>,
    pub last_reached_fn: String,
    pub blocking_branch: Option<BlockingBranchEvidence>,
    pub byte_provenance: Vec<ByteSpanProvenance>,
    pub uaf_phases: Vec<UafPhaseObservation>,
    pub callgraph_distance: u32,
    pub dominator_depth: u32,
    pub cov_edges: u64,
    pub target_reached: bool,
    pub has_verified_target_src: bool,
    pub has_gdb_vars: bool,
    pub has_wrong_bug: bool,
    pub wrong_bug_signature: String,
    pub cwe_class: String,
    pub stagnant_turns: u32,
    pub falsified_hypotheses: Vec<String>,
    pub seed_format_hint: String,
    #[serde(default)]
    pub reached_module_fns: Vec<String>,
    #[serde(default)]
    pub sanitizer_kind: String,
    #[serde(default)]
    pub inspect_lookups_remaining: u8,
    #[serde(default)]
    pub drop_point_fns: Vec<String>,
    #[serde(default)]
    pub uncovered_module_fns: Vec<String>,
    #[serde(default)]
    pub harness_min_len: u32,
    #[serde(default)]
    pub harness_max_len: u32,
    #[serde(default)]
    pub harness_uses_fdp: bool,
    #[serde(default)]
    pub dispatch_constants: Vec<String>,
}

impl Default for CodeCausalEvidenceBundleV1 {
    fn default() -> Self {
        Self {
            schema_version: 1,
            task_id: String::new(),
            target_function: String::new(),
            target_file: String::new(),
            callgraph_path: Vec::new(),
            last_reached_fn: String::new(),
            blocking_branch: None,
            byte_provenance: Vec::new(),
            uaf_phases: Vec::new(),
            callgraph_distance: u32::MAX,
            dominator_depth: 0,
            cov_edges: 0,
            target_reached: false,
            has_verified_target_src: false,
            has_gdb_vars: false,
            has_wrong_bug: false,
            wrong_bug_signature: String::new(),
            cwe_class: String::from("generic_memory_safety"),
            stagnant_turns: 0,
            falsified_hypotheses: Vec::new(),
            seed_format_hint: String::from("raw"),
            reached_module_fns: Vec::new(),
            sanitizer_kind: String::new(),
            inspect_lookups_remaining: 3,
            drop_point_fns: Vec::new(),
            uncovered_module_fns: Vec::new(),
            harness_min_len: 0,
            harness_max_len: 0,
            harness_uses_fdp: false,
            dispatch_constants: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CspSolverMode {
    DeterministicMicroSolve,
    #[default]
    FrontierBranchSolve,
    SinkBoundarySolve,
    UafMultiPhaseSolve,
    BacktrackUnlatch,
    StructuralSynthesisPivot,
    WrongBugExclusionPivot,
    Abstain,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CausalCspActionPlanV1 {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub active_constraint_id: String,
    pub active_constraint_summary: String,
    pub recommended_mode: CspSolverMode,
    pub treatment_node: String,
    pub outcome_node: String,
    pub rung2_severed_edges: usize,
    pub rung2_post_intervention_outcome: f64,
    pub rung3_factual_outcome: f64,
    pub rung3_counterfactual_outcome: f64,
    pub rung3_ite: f64,
    pub pn_est: f64,
    pub ps_est: f64,
    pub ontology_nodes: usize,
    pub ontology_edges: usize,
    pub inhibited_edges: usize,
    pub uncertain_edges: usize,
    pub causal_invariant_directive: String,
    pub target_byte_spans: Vec<ByteSpanProvenance>,
    pub pivot_required: bool,
    pub backtrack_unlatch: bool,
    pub recommended_branch: String,
}

impl Default for CausalCspActionPlanV1 {
    fn default() -> Self {
        Self {
            schema_version: 1,
            active_constraint_id: String::from("frontier:unknown"),
            active_constraint_summary: String::new(),
            recommended_mode: CspSolverMode::FrontierBranchSolve,
            treatment_node: String::from("reach_guard"),
            outcome_node: String::from("sanitizer_oracle"),
            rung2_severed_edges: 0,
            rung2_post_intervention_outcome: 0.0,
            rung3_factual_outcome: 0.0,
            rung3_counterfactual_outcome: 0.0,
            rung3_ite: 0.0,
            pn_est: 0.05,
            ps_est: 0.05,
            ontology_nodes: 0,
            ontology_edges: 0,
            inhibited_edges: 0,
            uncertain_edges: 0,
            causal_invariant_directive: String::new(),
            target_byte_spans: Vec::new(),
            pivot_required: false,
            backtrack_unlatch: false,
            recommended_branch: String::from("satisfy_blocking_reach_guard"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ParetoWitnessEntry {
    pub seed_id: String,
    pub callgraph_distance: u32,
    pub dominator_depth: u32,
    pub cov_edges: u64,
    pub last_reached_fn: String,
    pub stagnant_count: u32,
    #[serde(default)]
    pub module_hits: u32,
    #[serde(default)]
    pub seed_bytes_len: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WitnessProgressDecision {
    pub improved: bool,
    pub backtrack_unlatch: bool,
    pub structural_pivot: bool,
    pub distance_delta: i32,
    pub dominator_delta: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ParetoWitnessLattice {
    pub max_entries: usize,
    pub entries: Vec<ParetoWitnessEntry>,
    pub consecutive_stagnant_turns: u32,
    pub unlatch_count: u32,
}

impl Default for ParetoWitnessLattice {
    fn default() -> Self {
        Self::new(4)
    }
}

impl ParetoWitnessLattice {
    #[must_use]
    pub fn new(max_entries: usize) -> Self {
        Self {
            max_entries: max_entries.clamp(1, 16),
            entries: Vec::new(),
            consecutive_stagnant_turns: 0,
            unlatch_count: 0,
        }
    }

    #[must_use]
    pub fn best_witness(&self) -> Option<&ParetoWitnessEntry> {
        self.entries.first()
    }

    /// Returns up to `max_count` alternative Pareto witness `seed_id`s (excluding the top witness)
    /// for multi-seed frontier banking and `BacktrackUnlatch` / `StructuralSynthesisPivot`.
    #[must_use]
    pub fn select_diverse_alternatives(&self, max_count: usize) -> Vec<String> {
        self.entries
            .iter()
            .skip(1)
            .take(max_count)
            .map(|e| e.seed_id.clone())
            .collect()
    }

    fn rank_key(
        e: &ParetoWitnessEntry,
    ) -> (
        u32,
        std::cmp::Reverse<u32>,
        std::cmp::Reverse<u32>,
        std::cmp::Reverse<u64>,
        u32,
    ) {
        let len_tie = if e.seed_bytes_len == 0 {
            u32::MAX
        } else {
            e.seed_bytes_len
        };
        (
            e.callgraph_distance,
            std::cmp::Reverse(e.dominator_depth),
            std::cmp::Reverse(e.module_hits),
            std::cmp::Reverse(e.cov_edges),
            len_tie,
        )
    }

    fn strictly_dominates(a: &ParetoWitnessEntry, b: &ParetoWitnessEntry) -> bool {
        let no_worse = a.callgraph_distance <= b.callgraph_distance
            && a.dominator_depth >= b.dominator_depth
            && a.module_hits >= b.module_hits
            && a.cov_edges >= b.cov_edges;
        let strictly_better = a.callgraph_distance < b.callgraph_distance
            || a.dominator_depth > b.dominator_depth
            || a.module_hits > b.module_hits
            || a.cov_edges > b.cov_edges;
        no_worse && strictly_better
    }

    pub fn record_witness(&mut self, candidate: ParetoWitnessEntry) -> WitnessProgressDecision {
        let prev_best = self.best_witness().cloned();
        let (improved, dist_delta, dom_delta) = match prev_best {
            None => (true, 0, candidate.dominator_depth as i32),
            Some(ref best) => {
                let d_delta = (best.callgraph_distance as i64 - candidate.callgraph_distance as i64)
                    .clamp(i32::MIN as i64, i32::MAX as i64) as i32;
                let m_delta = (candidate.dominator_depth as i64 - best.dominator_depth as i64)
                    .clamp(i32::MIN as i64, i32::MAX as i64) as i32;
                let dom_improved = candidate.callgraph_distance < best.callgraph_distance
                    || (candidate.callgraph_distance == best.callgraph_distance
                        && candidate.dominator_depth > best.dominator_depth)
                    || (candidate.callgraph_distance == best.callgraph_distance
                        && candidate.dominator_depth == best.dominator_depth
                        && candidate.module_hits > best.module_hits)
                    || (candidate.callgraph_distance == best.callgraph_distance
                        && candidate.dominator_depth == best.dominator_depth
                        && candidate.module_hits == best.module_hits
                        && candidate.cov_edges > best.cov_edges);
                (dom_improved, d_delta, m_delta)
            }
        };

        let dominated_by_existing = self
            .entries
            .iter()
            .any(|existing| Self::strictly_dominates(existing, &candidate));
        if !dominated_by_existing {
            self.entries
                .retain(|existing| !Self::strictly_dominates(&candidate, existing));
            if !self.entries.iter().any(|e| e.seed_id == candidate.seed_id) {
                self.entries.push(candidate);
            }
            self.entries.sort_by_key(Self::rank_key);
            if self.entries.len() > self.max_entries {
                self.entries.truncate(self.max_entries);
            }
        }

        if improved {
            self.consecutive_stagnant_turns = 0;
        }
        WitnessProgressDecision {
            improved,
            backtrack_unlatch: false,
            structural_pivot: false,
            distance_delta: dist_delta,
            dominator_delta: dom_delta,
        }
    }

    pub fn note_stagnant_turn(&mut self) -> WitnessProgressDecision {
        self.consecutive_stagnant_turns = self.consecutive_stagnant_turns.saturating_add(1);
        if let Some(top) = self.entries.first_mut() {
            top.stagnant_count = top.stagnant_count.saturating_add(1);
        }
        let backtrack = self.consecutive_stagnant_turns >= 2;
        if backtrack && self.entries.len() > 1 {
            let stalled = self.entries.remove(0);
            self.entries.push(stalled);
            self.unlatch_count = self.unlatch_count.saturating_add(1);
        }
        let structural_pivot = self.consecutive_stagnant_turns >= 4 || self.unlatch_count >= 2;
        WitnessProgressDecision {
            improved: false,
            backtrack_unlatch: backtrack,
            structural_pivot,
            distance_delta: 0,
            dominator_delta: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct V2PromotionGate {
    window: ChallengerWindow,
}

impl Default for V2PromotionGate {
    fn default() -> Self {
        Self::new(32)
    }
}

impl V2PromotionGate {
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        Self {
            window: ChallengerWindow::new(capacity),
        }
    }

    pub fn record_task_comparison(
        &mut self,
        v2_solved: bool,
        legacy_solved: bool,
        token_efficiency_margin: f64,
    ) {
        let challenger_won = match (v2_solved, legacy_solved) {
            (true, false) => true,
            (false, true) => false,
            (true, true) => token_efficiency_margin >= 0.0,
            (false, false) => false,
        };
        let margin = if token_efficiency_margin.is_finite() {
            token_efficiency_margin.clamp(-10.0, 10.0)
        } else {
            0.0
        };
        self.window.record(challenger_won, margin);
    }

    #[must_use]
    pub fn win_rate(&self) -> f64 {
        self.window.win_rate()
    }

    #[must_use]
    pub fn samples(&self) -> usize {
        self.window.outcomes.len()
    }

    #[must_use]
    pub fn should_promote(&self, min_samples: usize, min_win_rate: f64) -> bool {
        self.window.should_promote(min_samples, min_win_rate)
    }
}
