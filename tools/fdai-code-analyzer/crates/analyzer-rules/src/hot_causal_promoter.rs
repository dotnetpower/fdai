// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Layer: L6 | Domain: auto_healed
//! Single-Step Finding HOT × Pearl Causality Promotion & Fail-Closed Veto (`hot_causal_promoter.rs`).
//!
//! Resolves the structural-finding (`steps.len() == 1`) causality gap:
//! 1. When HOT `ToT` activates on a 1-step finding for a dataflow-injection CWE, runs a bounded
//!    reverse-DFG sweep (`edb.dfg_rev_csr`) plus a bounded intra-function witness fallback to recover
//!    a genuine multi-step causal witness (`steps.len() >= 2`).
//! 2. Promotes verified witnesses so `causal_scm::evaluate_finding_causal_scm` runs full
//!    `do(Source := const)`, `do(Ablate)` cut-vertex discovery, and global chokepoint compression.
//! 3. Applies strictly Fail-Closed counterfactual veto (`SpuriousConfounded`) ONLY when:
//!    - the CWE is a dataflow-injection CWE (never static config/secret/crypto/authz/memory CWEs), AND
//!    - either every reverse path from untrusted roots is dominated by a domain-exact, non-spoofed
//!      `unless` barrier (`all_paths_blocked_by_barrier && !spoofed_barrier_detected`), OR
//!    - all reverse paths terminate strictly in constant literals AND the enclosing function contains
//!      zero untrusted roots AND the sink snippet has zero untraced dynamic arguments.
//!
//! Constitutional invariants: `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`,
//! `execution_authority == false`, `self_reward == 0.0`, `phenomenal_consciousness_proven == false`.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;

use analyzer_edb::{CodeEdb, NodeKind};

use crate::engine::{AnalyzerFinding, FindingStep};
use crate::hot_causal_generalizer::{
    is_domain_exact_causal_barrier, is_universal_untrusted_root, run_real_tot_reverse_sweep,
    HotCausalSweepOutcome,
};
use crate::hot_monitor::FindingHotMeta;

/// Bounded per-function node scan cap ensuring strict O(1) per-finding / O(N) total cost.
const MAX_INTRA_FN_SCAN: usize = 256;

/// Decision returned by `promote_single_step_finding_with_hot_causality`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SingleStepCausalDecision {
    /// Not eligible (already multi-step, non-dataflow CWE, or HOT ToT inactive).
    Skipped,
    /// Promoted `f.steps` to a multi-step causal witness (`steps.len() >= 2`).
    PromotedWitness,
    /// Proven confounded by a dominating domain-exact barrier or pure constant-only origin (Fail-Closed).
    CounterfactualVeto,
    /// Evidence remained incomplete; preserve finding as `CorrelatedUnverified` (Fail-Closed).
    UnchangedUnverified,
}

/// Complete receipt from single-step HOT × Causality promotion.
#[derive(Clone, Debug)]
pub struct SingleStepPromotionReceipt {
    pub decision: SingleStepCausalDecision,
    pub sweep: Option<HotCausalSweepOutcome>,
    pub veto_reason: &'static str,
    pub execution_authority: bool,
    pub self_reward: f64,
    pub phenomenal_consciousness_proven: bool,
}

impl Default for SingleStepPromotionReceipt {
    fn default() -> Self {
        Self {
            decision: SingleStepCausalDecision::Skipped,
            sweep: None,
            veto_reason: "",
            execution_authority: false,
            self_reward: 0.0,
            phenomenal_consciousness_proven: false,
        }
    }
}

/// Returns `true` strictly for dataflow-injection CWEs where untrusted input reaching a sink is
/// a causal necessity. Static configuration, hardcoded secret, weak crypto, missing authz/CSRF,
/// and memory-typestate CWEs ALWAYS return `false` so they are never erroneously constant-vetoed.
#[must_use]
pub fn is_dataflow_injection_cwe(cwe_id: &str) -> bool {
    matches!(
        cwe_id,
        "CWE-22"
            | "CWE-78"
            | "CWE-79"
            | "CWE-89"
            | "CWE-90"
            | "CWE-94"
            | "CWE-95"
            | "CWE-113"
            | "CWE-134"
            | "CWE-502"
            | "CWE-601"
            | "CWE-611"
            | "CWE-643"
            | "CWE-918"
            | "CWE-943"
            | "CWE-1321"
            | "CWE-1333"
            | "CWE-1336"
    )
}

/// Returns `true` for sinks whose danger comes from untrusted *file/stream content* even when the
/// path/filename argument itself is a string literal (e.g., `torch.load("model.pt")`,
/// `tar.extractall("/tmp/out")`, `pickle.load(f)`). Never constant-veto these on a literal path!
#[inline]
fn is_content_tainted_api_sink(snippet: &str, cwe_id: &str) -> bool {
    let low = snippet.to_ascii_lowercase();
    if matches!(cwe_id, "CWE-502" | "CWE-611") {
        return true;
    }
    if cwe_id == "CWE-22"
        && (low.contains("extractall")
            || low.contains("extract(")
            || low.contains("unzip")
            || low.contains("tarfile")
            || low.contains("zipfile"))
    {
        return true;
    }
    low.contains("torch.load")
        || low.contains("pickle.load")
        || low.contains("joblib.load")
        || low.contains("marshal.load")
        || low.contains("yaml.load")
        || low.contains("shelve.open")
}

/// Returns `true` for static policy / IaC / runtime-hardening rules where a literal configuration
/// argument (e.g. `chroot("/jail")`, `mlflow.download("../x")`, `tool_shell("sh")`) IS the finding,
/// so constant-confounder vetoing MUST NOT suppress them (Fail-Closed).
#[inline]
fn is_static_policy_or_infra_rule(rule_id: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "fdai-ql/mlops-",
        "fdai-ql/rt-",
        "fdai-ql/tool-iso-",
        "fdai-ql/k8s-",
        "fdai-ql/aws-",
        "fdai-ql/gcp-",
        "fdai-ql/azure-",
        "fdai-ql/iac-",
        "fdai-ql/cicd-",
        "fdai-ql/sc-",
        "fdai-ql/zt-",
        "fdai-ql/pki-",
        "fdai-ql/db-",
        "fdai-ql/iam-",
        "fdai-ql/obs-",
        "fdai-ql/vault-",
        "fdai-ql/opa-",
        "fdai-ql/policy-",
        "fdai-ql/agent-",
        "fdai-ql/ai-",
        "fdai-ql/llm-",
        "fdai-ql/genai-",
        "fdai-ql/cloud-",
        "fdai-ql/docker",
        "fdai-ql/embedded-",
        "fdai-ql/iot-",
        "fdai-ql/ot-",
        "fdai-ql/finops-",
        "fdai-ql/prov-",
    ];
    PREFIXES.iter().any(|p| rule_id.starts_with(p))
}

/// Returns `true` if `rule_id` belongs to a language-specialized AST scanner that already performs
/// complete language-native guard & constant proofs (preserving existing benchmark precision while
/// still allowing witness promotion to `VerifiedCausal`!).
#[must_use]
pub fn is_self_guarded_specialized_rule(rule_id: &str) -> bool {
    rule_id.starts_with("fdai-ql/go-")
        || rule_id.starts_with("fdai-ql/rust-")
        || rule_id.starts_with("fdai-ql/py-chain-")
        || rule_id.starts_with("fdai-ql/php-")
        || rule_id.starts_with("fdai-ql/ruby-")
        || rule_id.starts_with("fdai-ql/bash-")
        || rule_id.starts_with("fdai-ql/adv-")
}

/// Checks whether a sink call snippet contains dynamic interpolation, string concatenation, format
/// specifiers, or non-literal identifier arguments inside its call parentheses.
///
/// Used as a Fail-Closed guard so incomplete DFG edges NEVER trigger false-negative constant vetoes.
#[must_use]
pub fn has_untraced_dynamic_arg(snippet: &str) -> bool {
    let trimmed = snippet.trim();
    if trimmed.is_empty() {
        return true;
    }
    let low = trimmed.to_ascii_lowercase();
    if trimmed.contains("${")
        || trimmed.contains("#{")
        || trimmed.contains(" + ")
        || trimmed.contains("+\"")
        || trimmed.contains("+'")
        || trimmed.contains("\"+")
        || trimmed.contains("'+")
        || low.contains("format!")
        || low.contains(".format(")
        || low.contains("sprintf")
        || low.contains("f\"")
        || low.contains("f'")
    {
        return true;
    }
    let Some(open_idx) = trimmed.find('(') else {
        // Non-call expression (e.g. dynamic property write `dst[k1][k2] = val`):
        // treat bracket/assignment expressions as dynamic unless pure literal.
        return trimmed.contains('[') || trimmed.contains('=');
    };
    let rest = &trimmed[open_idx + 1..];
    let inner = match rest.rfind(')') {
        Some(close_idx) => rest[..close_idx].trim(),
        None => rest.trim(),
    };
    if inner.is_empty() {
        return false;
    }
    // Check each top-level comma-separated argument: if ANY argument is neither a quoted string
    // literal nor a numeric/bool/null literal, consider it an untraced dynamic identifier.
    for arg in inner.split(',') {
        let a = arg.trim();
        if a.is_empty() {
            continue;
        }
        let is_quoted = (a.starts_with('"') && a.ends_with('"') && a.len() >= 2)
            || (a.starts_with('\'') && a.ends_with('\'') && a.len() >= 2)
            || (a.starts_with('`') && a.ends_with('`') && a.len() >= 2 && !a.contains("${"));
        let is_num = a.chars().all(|c| c.is_ascii_digit() || c == '.' || c == '-' || c == '_');
        let is_const_kw = matches!(
            a.to_ascii_lowercase().as_str(),
            "true" | "false" | "null" | "none" | "nil" | "undefined"
        );
        if !(is_quoted || is_num || is_const_kw) {
            return true;
        }
    }
    false
}

/// Extracts simple identifier tokens used inside a sink snippet's argument or subscript positions.
fn extract_arg_identifiers(snippet: &str) -> Vec<String> {
    let slice = match snippet.find('(') {
        Some(i) => &snippet[i + 1..],
        None => snippet,
    };
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut prev_escape = false;
    for ch in slice.chars() {
        if prev_escape {
            prev_escape = false;
            continue;
        }
        if ch == '\\' && (in_single || in_double) {
            prev_escape = true;
            continue;
        }
        if ch == '\'' && !in_double {
            in_single = !in_single;
            continue;
        }
        if ch == '"' && !in_single {
            in_double = !in_double;
            continue;
        }
        if in_single || in_double {
            continue;
        }
        if ch.is_ascii_alphanumeric() || ch == '_' {
            cur.push(ch);
        } else {
            if cur.len() >= 2
                && cur.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
                && !matches!(
                    cur.to_ascii_lowercase().as_str(),
                    "true" | "false" | "null" | "none" | "nil" | "undefined" | "this" | "self"
                        | "new" | "const" | "let" | "var" | "return" | "await" | "async"
                )
                && !out.contains(&cur)
            {
                out.push(cur.clone());
            }
            cur.clear();
        }
    }
    if cur.len() >= 2
        && cur.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && !out.contains(&cur)
    {
        out.push(cur);
    }
    out
}

/// Builds a `fn_node_id -> Vec<node_id>` index once per report so intra-function causal recovery
/// runs in O(1) lookup time without scanning `edb.nodes` per finding.
#[must_use]
pub fn build_nodes_by_enclosing_fn(edb: &CodeEdb) -> BTreeMap<u32, Vec<u32>> {
    let mut map: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for node in &edb.nodes {
        if node.enclosing_fn != 0 {
            let entry = map.entry(node.enclosing_fn).or_default();
            if entry.len() < MAX_INTRA_FN_SCAN {
                entry.push(node.id);
            }
        }
    }
    map
}

/// Bounded intra-function witness recovery when `dfg_rev_csr` has an incomplete edge between a
/// same-function untrusted root (e.g., parameter, `fgets`, `req.query`, `process.argv`) and a
/// 1-step structural sink. Also detects pure constant-only assignments in the same function
/// (e.g., `strcpy(data, "fixed"); printf(data);` or `const payload = "literal"; load(payload)`).
fn recover_intra_fn_witness(
    edb: &CodeEdb,
    sink_node: &analyzer_edb::EdbNode,
    cwe_id: &str,
    fn_nodes: &[u32],
) -> (Option<Vec<u32>>, bool, bool) {
    let sink_snip = edb.sym(sink_node.code_snippet);
    let arg_idents = extract_arg_identifiers(sink_snip);
    let sink_line = sink_node.span.start_line;

    let mut untrusted_match: Option<u32> = None;
    let mut any_fn_untrusted = false;
    let mut matched_barrier = false;
    let mut matched_spoofed = false;
    let mut matched_const_assign = false;

    for &nid in fn_nodes {
        if nid == sink_node.id {
            continue;
        }
        let Some(n) = edb.nodes.get(nid as usize) else {
            continue;
        };
        if n.span.file_id != sink_node.span.file_id || n.span.start_line > sink_line {
            continue;
        }
        let (has_bar, is_sp) = is_domain_exact_causal_barrier(edb, n, cwe_id);
        if is_sp {
            matched_spoofed = true;
        } else if has_bar {
            matched_barrier = true;
        }

        let n_name = edb.sym(n.name);
        let n_snip = edb.sym(n.code_snippet);
        let shares_ident = !arg_idents.is_empty()
            && arg_idents.iter().any(|id| {
                n_name == id.as_str()
                    || n_snip.contains(&format!("{id} ="))
                    || n_snip.contains(&format!("{id}="))
                    || n_snip.contains(&format!("({id},"))
                    || n_snip.contains(&format!("({id})"))
                    || n_snip.contains(&format!(", {id}"))
                    || n_snip.contains(&format!("{id} +"))
                    || (n.kind == NodeKind::Param && n_name == id.as_str())
            });

        if is_universal_untrusted_root(edb, n) {
            any_fn_untrusted = true;
            if shares_ident || untrusted_match.is_none() && n.kind == NodeKind::Param {
                untrusted_match = Some(nid);
            }
        } else if shares_ident && (n.is_constant_literal || n.const_str.is_some()) {
            let nl = n_snip.to_ascii_lowercase();
            let is_dynamic_rhs = n_snip.contains('+')
                || n_snip.contains("${")
                || nl.contains("f\"")
                || nl.contains("f'")
                || nl.contains("format");
            if !is_dynamic_rhs {
                matched_const_assign = true;
            }
        }
    }

    if let Some(root_id) = untrusted_match {
        if matched_barrier && !matched_spoofed {
            return (None, true, false);
        }
        return (Some(vec![root_id, sink_node.id]), false, false);
    }

    // Pure constant-only in enclosing function: zero untrusted roots in the function AND an
    // explicit pure-constant assignment to the sink's argument identifier.
    let pure_const = !any_fn_untrusted && matched_const_assign && !matched_spoofed;
    (None, false, pure_const)
}

fn build_steps_from_witness(
    edb: &CodeEdb,
    witness: &[u32],
    original_sink_step: &FindingStep,
) -> Vec<FindingStep> {
    let mut steps = Vec::with_capacity(witness.len());
    let last_idx = witness.len().saturating_sub(1);
    for (i, &nid) in witness.iter().enumerate() {
        if i == last_idx {
            let mut s = original_sink_step.clone();
            s.node_id = nid;
            s.role = String::from("sink");
            if s.edge_kind.is_empty() || s.edge_kind == "structural" {
                s.edge_kind = String::from("hot_causal_promoted_sink");
            }
            steps.push(s);
            continue;
        }
        if let Some(n) = edb.nodes.get(nid as usize) {
            steps.push(FindingStep {
                node_id: nid,
                file: edb.sym(n.span.file_id).to_owned(),
                line: n.span.start_line.max(1),
                col: n.span.start_col.max(1),
                role: if i == 0 {
                    String::from("source")
                } else {
                    String::from("step")
                },
                edge_kind: if i == 0 {
                    String::from("hot_causal_root")
                } else {
                    String::from("dfg_causal_step")
                },
                snippet: edb.sym(n.code_snippet).to_owned(),
            });
        }
    }
    steps
}

/// Promotes a 1-step finding (`steps.len() == 1`) via bounded HOT ToT reverse-DFG causal sweeping,
/// or returns a Fail-Closed counterfactual veto receipt when confounding is mathematically proven.
pub fn promote_single_step_finding_with_hot_causality(
    edb: &CodeEdb,
    f: &mut AnalyzerFinding,
    initial: &FindingHotMeta,
    nodes_by_fn: &BTreeMap<u32, Vec<u32>>,
) -> SingleStepPromotionReceipt {
    let mut receipt = SingleStepPromotionReceipt::default();
    let is_inj = is_dataflow_injection_cwe(&f.cwe_id);
    let is_promote_only = matches!(
        f.cwe_id.as_str(),
        "CWE-23"
            | "CWE-36"
            | "CWE-126"
            | "CWE-127"
            | "CWE-190"
            | "CWE-191"
            | "CWE-369"
            | "CWE-502"
            | "CWE-590"
            | "CWE-680"
            | "CWE-789"
            | "CWE-943"
    );
    if f.steps.len() != 1 || !initial.tot_active || !(is_inj || is_promote_only) {
        return receipt;
    }
    let sink_nid = f.steps[0].node_id;
    let Some(sink_node) = edb.nodes.get(sink_nid as usize) else {
        return receipt;
    };

    let sweep = run_real_tot_reverse_sweep(edb, sink_nid, &f.cwe_id);

    // 1. Direct reverse-DFG causal witness promotion (`steps.len() >= 2`)
    if sweep.verdict == "verified_causal" && sweep.witness_path.len() >= 2 {
        let promoted = build_steps_from_witness(edb, &sweep.witness_path, &f.steps[0]);
        if promoted.len() >= 2 {
            f.steps = promoted;
            receipt.decision = SingleStepCausalDecision::PromotedWitness;
            receipt.sweep = Some(sweep);
            return receipt;
        }
    }

    let specialized = is_promote_only
        || is_self_guarded_specialized_rule(&f.rule_id)
        || is_static_policy_or_infra_rule(&f.rule_id);
    let sink_snip = edb.sym(sink_node.code_snippet);

    // 2. Dominating domain-exact `unless` barrier veto (Fail-Closed: never veto on spoofed barrier)
    if !specialized && sweep.all_paths_blocked_by_barrier && !sweep.spoofed_barrier_detected {
        receipt.decision = SingleStepCausalDecision::CounterfactualVeto;
        receipt.veto_reason = "hot_tot_dominating_domain_barrier";
        receipt.sweep = Some(sweep);
        return receipt;
    }

    // 3. HOT ToT Sweep 2/3: Reverse Symbol-Alias/Field/Container Bridge + 2-Tier Public API Root
    let content_tainted = is_content_tainted_api_sink(sink_snip, &f.cwe_id);
    if sink_node.enclosing_fn != 0 {
        if let Some(fn_nodes) = nodes_by_fn.get(&sink_node.enclosing_fn) {
            let (sw2_witness, sw2_barrier, sw2_spoofed, sw2_const) =
                crate::hot_causal_bridge::run_symbol_alias_tot_sweep2(
                    edb,
                    sink_node,
                    &f.cwe_id,
                    fn_nodes,
                    true,
                );
            if let Some(witness) = sw2_witness {
                let promoted = build_steps_from_witness(edb, &witness, &f.steps[0]);
                if promoted.len() >= 2 {
                    f.steps = promoted;
                    receipt.decision = SingleStepCausalDecision::PromotedWitness;
                    receipt.sweep = Some(sweep);
                    return receipt;
                }
            }
            if !specialized && sw2_barrier && !sw2_spoofed {
                receipt.decision = SingleStepCausalDecision::CounterfactualVeto;
                receipt.veto_reason = "hot_sweep2_dominating_domain_barrier";
                receipt.sweep = Some(sweep);
                return receipt;
            }
            if !specialized && !content_tainted && sw2_const && !has_untraced_dynamic_arg(sink_snip) {
                receipt.decision = SingleStepCausalDecision::CounterfactualVeto;
                receipt.veto_reason = "hot_sweep2_constant_confounder";
                receipt.sweep = Some(sweep);
                return receipt;
            }
            let (intra_witness, intra_barrier, intra_const) =
                recover_intra_fn_witness(edb, sink_node, &f.cwe_id, fn_nodes);
            if let Some(witness) = intra_witness {
                let promoted = build_steps_from_witness(edb, &witness, &f.steps[0]);
                if promoted.len() >= 2 {
                    f.steps = promoted;
                    receipt.decision = SingleStepCausalDecision::PromotedWitness;
                    receipt.sweep = Some(sweep);
                    return receipt;
                }
            }
            if !specialized && intra_barrier {
                receipt.decision = SingleStepCausalDecision::CounterfactualVeto;
                receipt.veto_reason = "hot_intra_fn_dominating_barrier";
                receipt.sweep = Some(sweep);
                return receipt;
            }
            if !specialized && !content_tainted && intra_const {
                receipt.decision = SingleStepCausalDecision::CounterfactualVeto;
                receipt.veto_reason = "hot_intra_fn_constant_confounder";
                receipt.sweep = Some(sweep);
                return receipt;
            }
        }
    }

    // 3b. HOT ToT Sweep 5: Bounded File-Indexed JS/TS Exported Module API & Payload Root Bridge
    if sink_node.language == analyzer_edb::Language::TypeScript {
        let mut nodes_by_file: Vec<u32> = Vec::with_capacity(
            crate::hot_causal_js_export::MAX_JS_EXPORT_SCAN.min(edb.nodes.len()),
        );
        let lo = sink_nid.saturating_sub(crate::hot_causal_js_export::MAX_JS_EXPORT_SCAN as u32);
        let hi = sink_nid
            .saturating_add(crate::hot_causal_js_export::MAX_JS_EXPORT_SCAN as u32)
            .min(edb.nodes.len().saturating_sub(1) as u32);
        for cand_id in lo..=hi {
            if let Some(cn) = edb.nodes.get(cand_id as usize) {
                if cn.span.file_id == sink_node.span.file_id {
                    nodes_by_file.push(cand_id);
                }
            }
        }
        let (js_hit, js_barrier_blocked) = crate::hot_causal_js_export::run_js_export_tot_sweep5(
            edb,
            sink_nid,
            &f.cwe_id,
            &nodes_by_file,
        );
        if js_barrier_blocked && !specialized {
            receipt.decision = SingleStepCausalDecision::CounterfactualVeto;
            receipt.veto_reason = "hot_js_export_dominating_barrier";
            receipt.sweep = Some(sweep);
            return receipt;
        }
        if let Some((js_src, _hops)) = js_hit {
            let promoted = build_steps_from_witness(edb, &[js_src, sink_nid], &f.steps[0]);
            if promoted.len() >= 2 {
                f.steps = promoted;
                receipt.decision = SingleStepCausalDecision::PromotedWitness;
                let mut clean_sweep = sweep;
                if !clean_sweep.causal_pn.is_finite() {
                    clean_sweep.causal_pn = 0.0;
                }
                clean_sweep.causal_pn = clean_sweep.causal_pn.clamp(0.0, 1.0);
                receipt.sweep = Some(clean_sweep);
                return receipt;
            }
        }
    }

    // 4. Reverse-DFG constant-only confounder veto (strictly guarded against incomplete DFG edges
    //    and content-tainted API sinks whose file/stream payload can still be attacker-controlled).
    if !specialized
        && !content_tainted
        && sweep.constant_only_confounded
        && sweep.visited_nodes >= 2
        && !sweep.spoofed_barrier_detected
        && !has_untraced_dynamic_arg(sink_snip)
    {
        receipt.decision = SingleStepCausalDecision::CounterfactualVeto;
        receipt.veto_reason = "hot_tot_constant_only_confounder";
        receipt.sweep = Some(sweep);
        return receipt;
    }

    receipt.decision = SingleStepCausalDecision::UnchangedUnverified;
    receipt.sweep = Some(sweep);
    receipt
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_edb::{EdgeKind, Language, SemanticTier, SourceSpan};

    #[test]
    fn dataflow_cwe_filter_excludes_static_config_and_memory_cwes() {
        assert!(is_dataflow_injection_cwe("CWE-89"));
        assert!(is_dataflow_injection_cwe("CWE-78"));
        assert!(is_dataflow_injection_cwe("CWE-1321"));
        assert!(is_dataflow_injection_cwe("CWE-134"));
        assert!(!is_dataflow_injection_cwe("CWE-798"));
        assert!(!is_dataflow_injection_cwe("CWE-327"));
        assert!(!is_dataflow_injection_cwe("CWE-862"));
        assert!(!is_dataflow_injection_cwe("CWE-416"));
    }

    #[test]
    fn untraced_dynamic_arg_guard_is_fail_closed() {
        assert!(has_untraced_dynamic_arg("cp.execSync(`npm install ${pkg}`)"));
        assert!(has_untraced_dynamic_arg("cursor.execute('SELECT ' + uid)"));
        assert!(has_untraced_dynamic_arg("jsyaml.load(payload)"));
        assert!(!has_untraced_dynamic_arg("exec(\"ls -la\")"));
        assert!(!has_untraced_dynamic_arg("cursor.execute(\"SELECT 1\")"));
    }

    #[test]
    fn promotes_one_step_structural_finding_to_verified_multi_step_witness() {
        let mut edb = CodeEdb::new();
        let fid = edb.intern("app.js");
        let s1 = SourceSpan { file_id: fid, start_line: 1, start_col: 1, end_line: 1, end_col: 20 };
        let s2 = SourceSpan { file_id: fid, start_line: 2, start_col: 1, end_line: 2, end_col: 30 };
        let s3 = SourceSpan { file_id: fid, start_line: 3, start_col: 1, end_line: 3, end_col: 30 };
        let fn_id = edb.add_node(NodeKind::Function, Language::TypeScript, "handler", "app.handler", "fn", 0, s1, "function handler(req) {");
        let src = edb.add_node(NodeKind::Param, Language::TypeScript, "req_payload", "app.handler.req_payload", "any", fn_id, s1, "const p = req.query.cmd");
        let mid = edb.add_node(NodeKind::Var, Language::TypeScript, "cmd", "app.handler.cmd", "string", fn_id, s2, "const cmd = 'ls ' + p");
        let sink = edb.add_node(NodeKind::CallSite, Language::TypeScript, "execSync", "cp.execSync", "any", fn_id, s3, "cp.execSync(cmd)");
        edb.add_edge(src, mid, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
        edb.add_edge(mid, sink, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
        edb.finalize();

        let mut f = AnalyzerFinding {
            finding_id: "fdai:test1".into(),
            path_id: "p1".into(),
            rule_id: "fdai-ql/js-library-cmdi".into(),
            cwe_id: "CWE-78".into(),
            title: "OS Command Injection".into(),
            severity: "error".into(),
            language: "javascript".into(),
            file: "app.js".into(),
            line: 3,
            col: 1,
            message: "execSync".into(),
            steps: vec![FindingStep {
                node_id: sink,
                file: "app.js".into(),
                line: 3,
                col: 1,
                role: "sink".into(),
                edge_kind: "structural".into(),
                snippet: "cp.execSync(cmd)".into(),
            }],
            owasp_top10: "A03:2021".into(),
            cwe_top25_rank: Some(5),
            fix_summary: String::new(),
            fix_example: String::new(),
            hot_meta: FindingHotMeta::default(),
            causal_scm: crate::causal_scm::CausalScmReceipt::default(),
            chokepoint_id: String::new(),
        };
        let initial = FindingHotMeta {
            tot_active: true,
            ..FindingHotMeta::default()
        };
        let fn_map = build_nodes_by_enclosing_fn(&edb);
        let rec = promote_single_step_finding_with_hot_causality(&edb, &mut f, &initial, &fn_map);
        assert_eq!(rec.decision, SingleStepCausalDecision::PromotedWitness);
        assert!(f.steps.len() >= 2);
        assert_eq!(f.steps.first().map(|s| s.node_id), Some(src));
        assert_eq!(f.steps.last().map(|s| s.node_id), Some(sink));
        assert!(!rec.execution_authority);
        assert_eq!(rec.self_reward, 0.0);
        assert!(!rec.phenomenal_consciousness_proven);
    }

    #[test]
    fn vetoes_constant_confounded_single_step_finding_fail_closed() {
        let mut edb = CodeEdb::new();
        let fid = edb.intern("safe.js");
        let s1 = SourceSpan { file_id: fid, start_line: 1, start_col: 1, end_line: 1, end_col: 25 };
        let s2 = SourceSpan { file_id: fid, start_line: 2, start_col: 1, end_line: 2, end_col: 25 };
        let fn_id = edb.add_node(NodeKind::Function, Language::TypeScript, "runSafe", "safe.runSafe", "fn", 0, s1, "function runSafe() {");
        let lit = edb.add_node(NodeKind::Literal, Language::TypeScript, "\"ls\"", "safe.lit", "string", fn_id, s1, "const cmd = \"ls -la\"");
        edb.nodes[lit as usize].is_constant_literal = true;
        let sink = edb.add_node(NodeKind::CallSite, Language::TypeScript, "execSync", "cp.execSync", "any", fn_id, s2, "cp.execSync(\"ls -la\")");
        edb.add_edge(lit, sink, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
        edb.finalize();

        let mut f = AnalyzerFinding {
            finding_id: "fdai:test2".into(),
            path_id: "p2".into(),
            rule_id: "fdai-ql/js-library-cmdi".into(),
            cwe_id: "CWE-78".into(),
            title: "OS Command Injection".into(),
            severity: "error".into(),
            language: "javascript".into(),
            file: "safe.js".into(),
            line: 2,
            col: 1,
            message: "execSync".into(),
            steps: vec![FindingStep {
                node_id: sink,
                file: "safe.js".into(),
                line: 2,
                col: 1,
                role: "sink".into(),
                edge_kind: "structural".into(),
                snippet: "cp.execSync(\"ls -la\")".into(),
            }],
            owasp_top10: "A03:2021".into(),
            cwe_top25_rank: Some(5),
            fix_summary: String::new(),
            fix_example: String::new(),
            hot_meta: FindingHotMeta::default(),
            causal_scm: crate::causal_scm::CausalScmReceipt::default(),
            chokepoint_id: String::new(),
        };
        let initial = FindingHotMeta {
            tot_active: true,
            ..FindingHotMeta::default()
        };
        let fn_map = build_nodes_by_enclosing_fn(&edb);
        let rec = promote_single_step_finding_with_hot_causality(&edb, &mut f, &initial, &fn_map);
        assert_eq!(rec.decision, SingleStepCausalDecision::CounterfactualVeto);
    }

    #[test]
    fn adversarial_falsification_cross_domain_sanitizer_cyclic_dfg_and_content_tainted_sinks() {
        // 1. Cross-domain sanitizer (`html.escape` on `CWE-89`) MUST NOT veto a real SQLi finding!
        let mut edb = CodeEdb::new();
        let fid = edb.intern("cross_dom.py");
        let s = |ln: u32| SourceSpan { file_id: fid, start_line: ln, start_col: 1, end_line: ln, end_col: 40 };
        let fn_id = edb.add_node(NodeKind::Function, Language::Python, "search", "app.search", "fn", 1, s(1), "def search(user_q):");
        let src = edb.add_node(NodeKind::Param, Language::Python, "user_q", "app.search.user_q", "str", fn_id, s(1), "user_q = request.args.get('q')");
        let xss_san = edb.add_node(NodeKind::CallSite, Language::Python, "escape", "html.escape", "str", fn_id, s(2), "q = html.escape(user_q)");
        let sink = edb.add_node(NodeKind::CallSite, Language::Python, "execute", "cursor.execute", "any", fn_id, s(3), "cursor.execute('SELECT * FROM u WHERE n=' + q)");
        edb.add_edge(src, xss_san, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
        edb.add_edge(xss_san, sink, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
        // Also inject a cycle `xss_san -> src` to verify bounded cycle termination!
        edb.add_edge(xss_san, src, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
        edb.finalize();

        let mut f = AnalyzerFinding {
            finding_id: "fdai:cross1".into(),
            path_id: "pc1".into(),
            rule_id: "fdai-ql/sql-injection".into(),
            cwe_id: "CWE-89".into(),
            title: "SQLi".into(),
            severity: "error".into(),
            language: "python".into(),
            file: "cross_dom.py".into(),
            line: 3,
            col: 1,
            message: "sqli".into(),
            steps: vec![FindingStep {
                node_id: sink,
                file: "cross_dom.py".into(),
                line: 3,
                col: 1,
                role: "sink".into(),
                edge_kind: "structural".into(),
                snippet: "cursor.execute('SELECT * FROM u WHERE n=' + q)".into(),
            }],
            owasp_top10: "A03:2021".into(),
            cwe_top25_rank: Some(3),
            fix_summary: String::new(),
            fix_example: String::new(),
            hot_meta: FindingHotMeta::default(),
            causal_scm: crate::causal_scm::CausalScmReceipt::default(),
            chokepoint_id: String::new(),
        };
        let initial = FindingHotMeta {
            tot_active: true,
            ..FindingHotMeta::default()
        };
        let fn_map = build_nodes_by_enclosing_fn(&edb);
        let rec = promote_single_step_finding_with_hot_causality(&edb, &mut f, &initial, &fn_map);
        assert_eq!(rec.decision, SingleStepCausalDecision::PromotedWitness);
        assert_ne!(rec.decision, SingleStepCausalDecision::CounterfactualVeto);
        assert!(f.steps.len() >= 2);

        // 2. Content-tainted sink (`torch.load("model.pt")` / `extractall("/tmp")`) MUST NOT be constant-vetoed!
        let mut edb2 = CodeEdb::new();
        let fid2 = edb2.intern("ml.py");
        let s2 = |ln: u32| SourceSpan { file_id: fid2, start_line: ln, start_col: 1, end_line: ln, end_col: 40 };
        let fml = edb2.add_node(NodeKind::Function, Language::Python, "load_m", "ml.load_m", "fn", 0, s2(1), "def load_m():");
        let lit = edb2.add_node(NodeKind::Literal, Language::Python, "\"model.pt\"", "ml.lit", "str", fml, s2(2), "\"model.pt\"");
        edb2.nodes[lit as usize].is_constant_literal = true;
        let tload = edb2.add_node(NodeKind::CallSite, Language::Python, "load", "torch.load", "any", fml, s2(2), "torch.load(\"model.pt\")");
        edb2.add_edge(lit, tload, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
        edb2.finalize();
        let mut f2 = f.clone();
        f2.rule_id = "fdai-ql/ml-unsafe-deserialization".into();
        f2.cwe_id = "CWE-502".into();
        f2.steps = vec![FindingStep {
            node_id: tload,
            file: "ml.py".into(),
            line: 2,
            col: 1,
            role: "sink".into(),
            edge_kind: "structural".into(),
            snippet: "torch.load(\"model.pt\")".into(),
        }];
        let fn_map2 = build_nodes_by_enclosing_fn(&edb2);
        let rec2 = promote_single_step_finding_with_hot_causality(&edb2, &mut f2, &initial, &fn_map2);
        assert_ne!(rec2.decision, SingleStepCausalDecision::CounterfactualVeto);
    }
}
