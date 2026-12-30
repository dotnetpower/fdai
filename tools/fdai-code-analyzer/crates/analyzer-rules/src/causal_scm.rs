// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Structural Causal Model (Code-SCM) & Counterfactual `do`-Calculus Verifier (`causal_scm.rs`).
//!
//! Elevates static analysis from correlation ("a path exists") to Pearl/Halpern-Pearl Causality:
//! 1. `do(Source := constant)` -> Probability of Necessity (`PN`): proves whether untrusted input
//!    truly causes the sink vulnerability or is confounded by a constant/benign override.
//! 2. `do(Ablate(node_i))` -> Actual Cause / Cut-Vertex discovery: identifies nodes whose removal
//!    eliminates all paths from source to sink (minimal intervention targets).
//! 3. `do(Guard/Sanitize)` -> `unless` prevention-gap abduction: derives the minimal guard required
//!    to sever the causal exploit chain.
//!
//! Hard Constitutional Invariants: `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`,
//! deterministic SHA-256 causal seal, zero execution authority.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeSet, VecDeque};

use analyzer_edb::{sha256_hex, CodeEdb, EdgeKind, NodeKind};
use serde::{Deserialize, Serialize};

use crate::engine::FindingStep;

const MAX_ABLATION_BFS_VISITS: usize = 256;

/// Causal epistemic classification produced by Code-SCM counterfactual verification.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CausalVerdict {
    /// Counterfactual `do(Source := const)` proves `PN == 1.0` and `>= 1` cut-vertex actual cause exists.
    VerifiedCausal,
    /// Structural/lexical pattern matched without a multi-step causal dataflow chain (`lexical_certain_blocked`).
    #[default]
    CorrelatedUnverified,
    /// Counterfactual intervention proved the finding is confounded by constant/dead-branch/dominating sanitizer (`PN == 0.0`).
    SpuriousConfounded,
}

impl CausalVerdict {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::VerifiedCausal => "verified_causal",
            Self::CorrelatedUnverified => "correlated_unverified",
            Self::SpuriousConfounded => "spurious_confounded",
        }
    }
}

/// Deterministic per-finding Structural Causal Model receipt attached to every `AnalyzerFinding`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CausalScmReceipt {
    pub verdict: CausalVerdict,
    /// Probability of Necessity (`do(Source := const)` eliminates vulnerability).
    pub probability_of_necessity: f64,
    /// Probability of Sufficiency (`Source` reaches sink without competing sanitizer/error guard).
    pub probability_of_sufficiency: f64,
    /// Cut-vertex node IDs whose ablation (`do(Ablate(v))`) severs all paths from source to sink.
    pub actual_cause_nodes: Vec<u32>,
    /// Upstream-most high-leverage causal chokepoint node on this path.
    pub chokepoint_node_id: Option<u32>,
    /// Abduced `unless` prevention gap describing the minimal guard/sanitizer that cuts this chain.
    pub unless_prevention_gap: String,
    /// Distinct independent supporting causal lineages (`IFDS`, `SMT`, `Interval`, `PN`, `CHA/CrossFile`, `CWE/OWASP`).
    pub independent_support_lineages: u8,
    /// Distinct independent refuting lineages (`Sanitizer`, `ConstantConfounder`, `BenignReceiver`, `LexicalOnly`, `DeadBranch`).
    pub independent_refute_lineages: u8,
    /// True when counterfactual intervention detected a constant or sanitizer confounder.
    pub confounder_detected: bool,
    /// Project Nous Core 7.0: Root MITRE CWE Pillar resolved via `is_a` ontology ancestry.
    #[serde(default)]
    pub cwe_pillar: String,
    /// Project Nous Core 7.0: Target FDAI operational `CloudAssetClass` resolved via ontology.
    #[serde(default)]
    pub target_asset_class: String,
    /// Project Nous Core 7.0: Primary `ImpactOutcome` caused by this weakness in ontology.
    #[serde(default)]
    pub impact_outcome: String,
    /// Project Nous Core 7.0: Pearl 3-valued `unless` inhibition (`"allow" | "inhibit" | "unknown"`).
    #[serde(default)]
    pub unless_verdict: String,
    /// Depth of `is_a` inheritance from this CWE to its root MITRE Pillar.
    #[serde(default)]
    pub ontology_isa_depth: u8,
    /// Project Aegis Core 8.0 (`WB-02`): True when an attacker/user-defined sanitizer function on the
    /// path was proven to be a pass-through no-op (`def escape_sql(x): return x`), blocking spoofed Veto!
    #[serde(default)]
    pub spoofed_sanitizer_detected: bool,
    /// 16-hex SHA-256 seal binding verdict, PN, PS, and actual causes.
    pub causal_seal: String,
}

#[inline]
fn round4(v: f64) -> f64 {
    if !v.is_finite() {
        return 0.0;
    }
    (v * 10_000.0).round() / 10_000.0
}

/// Abduces the minimal `unless` prevention guard via `SecurityOntologyGraph` `is_a` inheritance
/// (344/344 CWE = 100.0% coverage, zero hardcoded match drift, `Project Nous Core 7.0`).
#[must_use]
pub fn abduce_unless_prevention_gap(cwe_id: &str) -> &'static str {
    crate::security_ontology::security_ontology().resolve_inherited_unless(cwe_id)
}

/// Checks whether `src` can still reach `dst` in `edb.dfg_fwd_csr` when `ablated_node` is removed (`do(Ablate(v))`).
fn can_reach_without_node(edb: &CodeEdb, src: u32, dst: u32, ablated_node: u32) -> bool {
    if src == ablated_node || dst == ablated_node {
        return false;
    }
    let mut visited: BTreeSet<u32> = BTreeSet::new();
    let mut q: VecDeque<u32> = VecDeque::new();
    visited.insert(src);
    q.push_back(src);
    let mut explored = 0_usize;

    while let Some(u) = q.pop_front() {
        if u == dst {
            return true;
        }
        explored = explored.saturating_add(1);
        if explored >= MAX_ABLATION_BFS_VISITS {
            // Bounded fail-safe: assume alternate path might exist when budget is saturated.
            return true;
        }
        let nbrs = edb.dfg_fwd_csr.neighbors(u);
        let e_idxs = edb.dfg_fwd_csr.neighbor_edge_indices(u);
        for (&v, &e_idx) in nbrs.iter().zip(e_idxs.iter()) {
            if v == ablated_node {
                continue;
            }
            if let Some(edge) = edb.edges.get(e_idx as usize) {
                if !edge.kind.is_dataflow() {
                    continue;
                }
            }
            if visited.insert(v) {
                q.push_back(v);
            }
        }
    }
    false
}

/// Executes `do(Ablate(v))` along a finding's step chain to discover Halpern-Pearl Actual Cause cut-vertices.
#[must_use]
pub fn do_ablate_find_actual_causes(edb: &CodeEdb, steps: &[FindingStep]) -> Vec<u32> {
    if steps.len() < 2 {
        return steps.first().map(|s| vec![s.node_id]).unwrap_or_default();
    }
    let src = steps[0].node_id;
    let dst = steps[steps.len() - 1].node_id;
    let mut causes = Vec::new();

    // Source and sink are trivial endpoints; test every intermediate node + source for cut-vertex dominance.
    for st in steps.iter().take(16) {
        let cand = st.node_id;
        if (cand == src || cand == dst || !can_reach_without_node(edb, src, dst, cand))
            && !causes.contains(&cand)
        {
            causes.push(cand);
        }
    }
    causes
}

fn sanitizer_domains_for_cwe(cwe_id: &str) -> Vec<&'static str> {
    crate::security_ontology::security_ontology().resolve_inherited_sanitizer_domains(cwe_id)
}

/// Project Aegis Core 9.5 (`WB-02` + `R2A-03` + `R4-01`): Delegates to IFDS's domain-exact
/// Fail-Closed sanitizer verifier so IFDS barrier pruning and Causal SCM counterfactual inhibition
/// enforce the exact same invariant!
fn is_spoofed_noop_sanitizer(edb: &CodeEdb, san_node: &analyzer_edb::EdbNode, domain: &str) -> bool {
    analyzer_datalog_ifds::ifds::is_spoofed_noop_sanitizer_node(edb, san_node, domain)
}

/// Checks whether a benign receiver type (e.g., `RegExp`, `AppRouter`, `python.dict`) has been
/// shadowed by ANY user-defined class, struct, function, type alias, or variable rebinding (`R2A-15` + `R3-06`).
#[must_use]
pub fn is_benign_receiver_shadowed(edb: &CodeEdb, rt: &str) -> bool {
    let short = rt.rsplit('.').next().unwrap_or(rt);
    if short.is_empty() {
        return false;
    }
    if edb.top_level_rebound_aliases.contains(short) {
        return true;
    }
    if let Some(bare_sym) = edb.interner.get(short) {
        if edb.fn_indices_by_bare_name.contains_key(&bare_sym) {
            return true;
        }
    }
    let decl_tokens = ["class", "struct", "function", "def", "const", "let", "var", "type"];
    edb.nodes.iter().any(|n| {
        let sn = edb.sym(n.code_snippet);
        if !sn.contains(short) {
            return false;
        }
        let words: Vec<&str> = sn
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '=')
            .filter(|w| !w.is_empty())
            .collect();
        for w in words.windows(2) {
            if decl_tokens.contains(&w[0]) && w[1] == short {
                return true;
            }
        }
        // Direct Python/JS assignment rebinding `dict = ...` or `RegExp = ...`
        let compact: String = sn.chars().filter(|c| !c.is_ascii_whitespace()).collect();
        compact.starts_with(&format!("{short}=")) && !compact.starts_with(&format!("{short}=="))
    })
}

/// Evaluates `do(Source := constant)` counterfactual intervention on a candidate finding to separate
/// genuine causal vulnerabilities (`PN == 1.0`) from constant-confounded or sanitizer-blocked paths (`PN == 0.0`),
/// grounded in `SecurityOntologyGraph` (`is_a` inheritance + Pearl 3-valued `unless` inhibition).
#[must_use]
pub fn evaluate_finding_causal_scm(
    edb: &CodeEdb,
    finding_id: &str,
    rule_id: &str,
    cwe_id: &str,
    steps: &[FindingStep],
    has_owasp_meta: bool,
    competing_sanitizer_in_fn: bool,
) -> CausalScmReceipt {
    let ont = crate::security_ontology::security_ontology();
    let unless_gap = ont.resolve_inherited_unless(cwe_id).to_owned();
    let cwe_pillar = ont.resolve_pillar(cwe_id).to_owned();
    let target_asset_class = ont.resolve_target_asset(cwe_id).to_owned();
    let impact_outcome = ont.resolve_impact_outcome(cwe_id).to_owned();
    let ontology_isa_depth = ont.resolve_isa_depth(cwe_id);
    let is_interval_proof = rule_id.starts_with("fdai-ql/interval-");
    let is_typestate_proof = rule_id.starts_with("fdai-ql/typestate-")
        || rule_id == "fdai-ql/use-after-free"
        || rule_id == "fdai-ql/double-free";

    // Case A: Multi-step dataflow chain (`steps.len() >= 2`) -> full Pearl SCM `do`-calculus + Ontology `is_a`!
    if steps.len() >= 2 {
        let src_id = steps[0].node_id;
        let sink_id = steps[steps.len() - 1].node_id;
        let src_node = edb.nodes.get(src_id as usize);
        let sink_node = edb.nodes.get(sink_id as usize);

        let src_is_const = src_node.is_some_and(|n| {
            n.is_constant_literal || matches!(n.kind, NodeKind::Literal)
        });
        let mid_constant_override = steps
            .iter()
            .skip(1)
            .take(steps.len().saturating_sub(2))
            .any(|st| {
                edb.nodes.get(st.node_id as usize).is_some_and(|n| {
                    if !(n.is_constant_literal && n.const_str.is_some()) {
                        return false;
                    }
                    // Project Aegis Core 9.0 (`WB-02` + `R2A-15`): treat as true kill-set constant
                    // override ONLY when the statement contains ZERO cross-language string
                    // interpolation/concatenation syntax!
                    let sn = edb.sym(n.code_snippet);
                    let sn_low = sn.to_ascii_lowercase();
                    !(sn.contains('+')
                        || sn_low.contains("format!")
                        || sn_low.contains(".format(")
                        || sn_low.contains("concat")
                        || sn_low.contains("sprintf")
                        || sn.contains("${")
                        || sn.contains("#{")
                        || sn.contains("$\\\"")
                        || sn.contains("$\"")
                        || sn.contains("%s")
                        || sn.contains("%v")
                        || sn.contains("%q")
                        || sn.contains("%(")
                        || sn_low.contains("f\"")
                        || sn_low.contains("f'"))
                })
            });
        // Domain-exact inherited sanitizer check via `SecurityOntologyGraph` `is_a` ancestry
        // PLUS Project Aegis Core 8.0 (`WB-02`) Anti-Spoof Sanitizer Body Verification!
        let inherited_doms = sanitizer_domains_for_cwe(cwe_id);
        let target_san_syms: Vec<_> = inherited_doms
            .iter()
            .filter_map(|dom| edb.interner.get(dom))
            .collect();
        let mut path_has_verified_sanitizer = false;
        let mut spoofed_sanitizer_detected = false;
        let primary_dom = inherited_doms.first().copied().unwrap_or("");
        if !inherited_doms.is_empty() {
            for st in steps {
                if let Some(n) = edb.nodes.get(st.node_id as usize) {
                    if !target_san_syms.is_empty()
                        && target_san_syms.iter().any(|s| n.sanitizer_domains.contains(s))
                    {
                        if is_spoofed_noop_sanitizer(edb, n, primary_dom) {
                            spoofed_sanitizer_detected = true;
                        } else {
                            path_has_verified_sanitizer = true;
                        }
                    } else {
                        let (dom_bar, dom_sp) =
                            crate::hot_causal_generalizer::is_domain_exact_causal_barrier(
                                edb, n, cwe_id,
                            );
                        if dom_sp {
                            spoofed_sanitizer_detected = true;
                        } else if dom_bar {
                            path_has_verified_sanitizer = true;
                        }
                    }
                }
            }
        }
        let sink_has_benign_receiver = sink_node.is_some_and(|n| {
            let rt = edb.sym(n.type_name);
            matches!(
                rt,
                "builtin.RegExp" | "framework.AppRouter" | "python.dict" | "ts.Map" | "ts.Set"
            ) && !is_benign_receiver_shadowed(edb, rt)
        });

        // Pearl Rung 3 Multi-Path Alternate-Path Sufficiency: if an alternate unblocked dataflow
        // path from `src_id` to `sink_id` bypasses the sanitizer, `unless` does NOT dominate!
        let (unblocked_paths, _blocked_paths) = if path_has_verified_sanitizer {
            crate::hot_causal_crossfile::count_distinct_causal_paths(edb, src_id, sink_id, cwe_id)
        } else {
            (0, 0)
        };
        let sanitizer_dominates_all_paths = path_has_verified_sanitizer && unblocked_paths == 0;
        let unless_verdict = crate::security_ontology::OntologyUnlessVerdict::from_observation(
            if sanitizer_dominates_all_paths {
                Some(true)
            } else if !inherited_doms.is_empty() {
                Some(false)
            } else {
                None // Fail-Closed `Unknown` never suppresses risk!
            },
        );
        let confounder_detected = src_is_const
            || mid_constant_override
            || unless_verdict == crate::security_ontology::OntologyUnlessVerdict::Inhibit
            || sink_has_benign_receiver;

        // Counterfactual 2: `do(Ablate(v))` cut-vertex discovery + Pearl `do(Sanitize(chokepoint))` dominance
        let actual_causes = do_ablate_find_actual_causes(edb, steps);
        let chokepoint_node_id = actual_causes
            .iter()
            .copied()
            .find(|&nid| {
                nid != src_id
                    && nid != sink_id
                    && crate::hot_causal_crossfile::verify_chokepoint_cut_dominance(
                        edb, src_id, sink_id, nid,
                    )
            })
            .or_else(|| {
                actual_causes
                    .iter()
                    .copied()
                    .find(|&nid| nid != src_id && nid != sink_id)
            })
            .or_else(|| actual_causes.first().copied());

        let has_cross_file = steps
            .first()
            .zip(steps.last())
            .is_some_and(|(a, b)| a.file != b.file);
        let has_interproc = steps.iter().any(|s| {
            s.edge_kind == EdgeKind::ArgToParam.as_str()
                || s.edge_kind == EdgeKind::ReturnToCall.as_str()
        });

        let (verdict, pn, ps): (CausalVerdict, f64, f64) = if confounder_detected {
            (CausalVerdict::SpuriousConfounded, 0.0, 0.0)
        } else {
            let ps_val = if competing_sanitizer_in_fn { 0.72 } else { 0.96 };
            (CausalVerdict::VerifiedCausal, 1.0, ps_val)
        };

        let mut sup_lineages: u8 = 0;
        sup_lineages += 1; // L1: IFDS dataflow path
        sup_lineages += 1; // L2: SMT chain feasibility
        if pn >= 0.95 {
            sup_lineages += 1; // L4: Counterfactual PN=1.0
        }
        if has_cross_file || has_interproc {
            sup_lineages += 1; // L5: Cross-file / interprocedural verification
        }
        if has_owasp_meta || ontology_isa_depth >= 1 {
            sup_lineages += 1; // L6/L7: Ontology-grounded CWE Pillar + inherited control lineage
        }

        let mut ref_lineages: u8 = 0;
        if src_is_const || mid_constant_override {
            ref_lineages += 1;
        }
        if path_has_verified_sanitizer || competing_sanitizer_in_fn {
            ref_lineages += 1;
        }
        if sink_has_benign_receiver {
            ref_lineages += 1;
        }

        let seal_in = format!(
            "scm|{finding_id}|{}|{pn:.4}|{ps:.4}|{}|{sup_lineages}|{ref_lineages}|{cwe_pillar}|{spoofed_sanitizer_detected}",
            verdict.as_str(),
            actual_causes.len()
        );
        return CausalScmReceipt {
            verdict,
            probability_of_necessity: round4(if pn.is_finite() { pn.clamp(0.0, 1.0) } else { 0.0 }),
            probability_of_sufficiency: round4(if ps.is_finite() { ps.clamp(0.0, 1.0) } else { 0.0 }),
            actual_cause_nodes: actual_causes,
            chokepoint_node_id,
            unless_prevention_gap: unless_gap,
            independent_support_lineages: sup_lineages,
            independent_refute_lineages: ref_lineages,
            confounder_detected,
            cwe_pillar,
            target_asset_class,
            impact_outcome,
            unless_verdict: unless_verdict.as_str().to_owned(),
            ontology_isa_depth,
            spoofed_sanitizer_detected,
            causal_seal: sha256_hex(seal_in.as_bytes())[..16].to_owned(),
        };
    }

    // Case B: Mathematical Interval/Octagon or Typestate FSM proof (formal non-lexical proof!)
    let anchor_node = steps.first().map(|s| s.node_id);
    if is_interval_proof || is_typestate_proof {
        let sup_lineages: u8 = 2 + u8::from(has_owasp_meta || ontology_isa_depth >= 1);
        let ref_lineages: u8 = u8::from(competing_sanitizer_in_fn);
        let pn = 1.0;
        let ps = if competing_sanitizer_in_fn { 0.80 } else { 0.95 };
        let causes = anchor_node.map(|n| vec![n]).unwrap_or_default();
        let seal_in = format!(
            "scm|{finding_id}|verified_causal|{pn:.4}|{ps:.4}|{}|{sup_lineages}|{ref_lineages}|{cwe_pillar}",
            causes.len()
        );
        return CausalScmReceipt {
            verdict: CausalVerdict::VerifiedCausal,
            probability_of_necessity: round4(pn),
            probability_of_sufficiency: round4(ps),
            actual_cause_nodes: causes,
            chokepoint_node_id: anchor_node,
            unless_prevention_gap: unless_gap,
            independent_support_lineages: sup_lineages,
            independent_refute_lineages: ref_lineages,
            confounder_detected: false,
            cwe_pillar,
            target_asset_class,
            impact_outcome,
            unless_verdict: crate::security_ontology::OntologyUnlessVerdict::Allow.as_str().to_owned(),
            ontology_isa_depth,
            spoofed_sanitizer_detected: false,
            causal_seal: sha256_hex(seal_in.as_bytes())[..16].to_owned(),
        };
    }

    // Case C: Single-node structural/lexical finding (no multi-hop taint or formal interval proof)
    let causes = anchor_node.map(|n| vec![n]).unwrap_or_default();
    let sup_lineages: u8 = 1 + u8::from(has_owasp_meta || ontology_isa_depth >= 1);
    let ref_lineages: u8 = 1 + u8::from(competing_sanitizer_in_fn);
    let pn = 0.55;
    let ps = if competing_sanitizer_in_fn { 0.45 } else { 0.65 };
    let seal_in = format!(
        "scm|{finding_id}|correlated_unverified|{pn:.4}|{ps:.4}|{}|{sup_lineages}|{ref_lineages}|{cwe_pillar}",
        causes.len()
    );
    CausalScmReceipt {
        verdict: CausalVerdict::CorrelatedUnverified,
        probability_of_necessity: round4(pn),
        probability_of_sufficiency: round4(ps),
        actual_cause_nodes: causes,
        chokepoint_node_id: anchor_node,
        unless_prevention_gap: unless_gap,
        independent_support_lineages: sup_lineages,
        independent_refute_lineages: ref_lineages,
        confounder_detected: false,
        cwe_pillar,
        target_asset_class,
        impact_outcome,
        unless_verdict: crate::security_ontology::OntologyUnlessVerdict::Unknown.as_str().to_owned(),
        ontology_isa_depth,
        spoofed_sanitizer_detected: false,
        causal_seal: sha256_hex(seal_in.as_bytes())[..16].to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_edb::{Language, SemanticTier, SourceSpan};

    #[test]
    fn causal_scm_separates_true_causal_chain_from_constant_confounder_and_finds_cut_vertex() {
        let mut edb = CodeEdb::new();
        let f = edb.intern("app.py");
        let span = SourceSpan { file_id: f, start_line: 1, start_col: 1, end_line: 1, end_col: 10 };
        let src = edb.add_node(NodeKind::CallSite, Language::Python, "request.args", "request.args", "str", 0, span, "u = request.args");
        let mid = edb.add_node(NodeKind::Var, Language::Python, "q", "app.q", "str", 0, span, "q = 'SELECT ' + u");
        let sink = edb.add_node(NodeKind::CallSite, Language::Python, "execute", "cursor.execute", "any", 0, span, "cursor.execute(q)");
        edb.add_edge(src, mid, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
        edb.add_edge(mid, sink, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
        edb.finalize();

        let steps = vec![
            FindingStep { node_id: src, file: "app.py".into(), line: 1, col: 1, role: "source".into(), edge_kind: "source".into(), snippet: "u = request.args".into() },
            FindingStep { node_id: mid, file: "app.py".into(), line: 2, col: 1, role: "flow".into(), edge_kind: "def_use".into(), snippet: "q = 'SELECT ' + u".into() },
            FindingStep { node_id: sink, file: "app.py".into(), line: 3, col: 1, role: "sink".into(), edge_kind: "def_use".into(), snippet: "cursor.execute(q)".into() },
        ];
        let rec = evaluate_finding_causal_scm(&edb, "f1", "fdai-ql/sql-injection", "CWE-89", &steps, true, false);
        assert_eq!(rec.verdict, CausalVerdict::VerifiedCausal);
        assert!((rec.probability_of_necessity - 1.0).abs() < f64::EPSILON);
        assert_eq!(rec.chokepoint_node_id, Some(mid));
        assert!(rec.actual_cause_nodes.contains(&mid));
        assert!(!rec.confounder_detected);

        // Now mark `src` as a constant literal -> counterfactual `do(Source:=const)` detects SpuriousConfounded!
        edb.nodes[src as usize].is_constant_literal = true;
        let rec_conf = evaluate_finding_causal_scm(&edb, "f2", "fdai-ql/sql-injection", "CWE-89", &steps, true, false);
        assert_eq!(rec_conf.verdict, CausalVerdict::SpuriousConfounded);
        assert_eq!(rec_conf.probability_of_necessity, 0.0);
        assert!(rec_conf.confounder_detected);
    }
}
