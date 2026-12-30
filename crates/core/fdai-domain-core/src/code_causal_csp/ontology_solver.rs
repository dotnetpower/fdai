// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Dynamic 7-type Instance Causal Ontology & Pearl Rung 2/3 CSP Solver.
//!
//! Instantiates `fdai_domain_core::causal_ontology::CausalGraph` directly from
//! observed execution evidence (`InputByteSpan -> ParsedField -> BranchGuard_k ->
//! CallEdge -> MemoryObject -> SinkPredicate -> SanitizerOracle`) with 3-valued
//! `Unless(wrong_bug_exclusion)` inhibition and single-constraint selection.

#![forbid(unsafe_code)]

use crate::causal_ontology::CausalGraph;
use crate::code_causal_csp::schema::{
    BlockingBranchEvidence, CausalCspActionPlanV1, CodeCausalEvidenceBundleV1, CspSolverMode,
    UafPhaseKind, CODE_CAUSAL_BUNDLE_END, CODE_CAUSAL_BUNDLE_START,
};
use std::collections::BTreeMap;

fn sanitize_node_token(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(48));
    for ch in raw.chars().take(48) {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches('_');
    if trimmed.is_empty() {
        String::from("anon")
    } else {
        trimmed.to_string()
    }
}

fn is_direct_invertible_branch(branch: &BlockingBranchEvidence) -> bool {
    matches!(
        branch.operator.trim(),
        "==" | "!=" | "<" | "<=" | ">" | ">=" | "&" | "memcmp"
    ) && branch.rhs_runtime_val.is_some()
}

fn cwe_directive_for(cwe_class: &str, sanitizer_kind: &str, uses_fdp: bool) -> String {
    let base = match cwe_class {
        "oob_buffer_overflow" => {
            "Hold reached dominator guards constant; push index/length past allocated bound using traced byte spans."
        }
        "uaf_double_free" | "double_free" => {
            "Construct a 3-phase lifecycle input (Alloc -> Free -> StaleUse/SecondFree) on the same heap object without altering early header framing."
        }
        "int_overflow_alloc" => {
            "Target element_count * element_size arithmetic wrap-around near 2^32 / elem_size or 0x7fff_ffff using traced length bytes."
        }
        "recursion_stack" | "stack_overflow_recursion" => {
            "Preserve reached parser dispatch while nesting the self-referential container/token to exhaust stack depth."
        }
        "uninit_memory_msan" | "uninit_msan" => {
            "Trigger the partial-initialization branch via truncated/sparse fields so the sink reads uninitialized memory."
        }
        "type_confusion_cast" | "type_confusion" => {
            "Synthesize mismatched type tag and payload layout on the same union/object so the sink casts across incompatible variants."
        }
        "null_deref" => {
            "Reach the target sink while forcing a missing/empty sub-object or uninitialized pointer member so the dereference faults on NULL."
        }
        "div_zero_ubsan" => {
            "Preserve header framing to reach target arithmetic while setting divisor to 0, shift >= bitwidth, or signed int overflow (INT_MAX+1 / INT_MIN/-1)."
        }
        "oom_timeout_dos" => {
            "Supply compact framing whose declared count/dimension requests an extreme allocation or unbounded loop at the target sink."
        }
        _ => {
            "Solve only the single active blocking constraint or sink predicate using exact runtime values and byte provenance."
        }
    };
    let san_note = match sanitizer_kind.trim().to_ascii_lowercase().as_str() {
        "ubsan" => " [UBSan active: signed overflow, shift>=width, null-deref, bad-cast, or div-by-zero crashes immediately with halt_on_error=1.]",
        "msan" => " [MSan active: reading any uninitialized stack/heap byte at a branch or sink crashes immediately.]",
        "asan" => " [ASan active: an actual out-of-bounds read/write, UAF, double-free, or SEGV dereference must execute.]",
        _ => "",
    };
    let fdp_note = if uses_fdp {
        " [FuzzedDataProvider harness: remember ConsumeIntegral/ConsumeBool reads from the TAIL of the input buffer in reverse order, while ConsumeRemainingBytes reads the leading payload.]"
    } else {
        ""
    };
    format!("{base}{san_note}{fdp_note}")
}

#[must_use]
pub fn extract_embedded_bundle_v1(prompt: &str) -> Option<CodeCausalEvidenceBundleV1> {
    let start = prompt.find(CODE_CAUSAL_BUNDLE_START)?;
    let after = &prompt[start + CODE_CAUSAL_BUNDLE_START.len()..];
    let end = after.find(CODE_CAUSAL_BUNDLE_END)?;
    let payload = after[..end].trim();
    serde_json::from_str::<CodeCausalEvidenceBundleV1>(payload).ok()
}

#[must_use]
pub fn build_dynamic_code_causal_graph(
    bundle: &CodeCausalEvidenceBundleV1,
) -> (CausalGraph, BTreeMap<String, f64>) {
    let mut graph = CausalGraph::default();
    let mut obs: BTreeMap<String, f64> = BTreeMap::new();

    let mut field_nodes: Vec<String> = Vec::new();
    if bundle.byte_provenance.is_empty() {
        let span_node = String::from("span_0_unmapped");
        let field_node = String::from("field_root_framing");
        graph.set_intercept(&span_node, 0.15);
        graph.set_intercept(&field_node, 0.10);
        graph.add_edge(&span_node, &field_node, 0.70, &[]);
        let framing_obs = if bundle.has_verified_target_src { 0.65 } else { 0.25 };
        obs.insert(span_node, framing_obs);
        obs.insert(field_node.clone(), framing_obs * 0.9);
        field_nodes.push(field_node);
    } else {
        for (idx, span) in bundle.byte_provenance.iter().take(6).enumerate() {
            let span_node = format!("span_{}_{}_{}", idx, span.offset, span.len);
            let field_node = format!("field_{}_{}", idx, sanitize_node_token(&span.field_name));
            let score = if span.sensitivity_score.is_finite() {
                span.sensitivity_score.clamp(0.15, 0.98)
            } else {
                0.50
            };
            graph.set_intercept(&span_node, 0.12);
            graph.set_intercept(&field_node, 0.08);
            graph.add_edge(&span_node, &field_node, (0.55 + 0.35 * score).min(0.95), &[]);
            obs.insert(span_node, score);
            obs.insert(field_node.clone(), (score * 0.92).clamp(0.10, 0.95));
            field_nodes.push(field_node);
        }
    }

    let cov_norm = ((bundle.cov_edges as f64).ln_1p() / 11.0).clamp(0.0, 0.95);
    let mut prev_chain_node: Option<String> = None;
    let mut active_guard_node = String::from("guard_frontier_0");

    if bundle.callgraph_path.is_empty() {
        let guard_node = active_guard_node.clone();
        graph.set_intercept(&guard_node, 0.08);
        for fnode in &field_nodes {
            graph.add_edge(fnode, &guard_node, 0.72, &["wrong_bug_exclusion"]);
        }
        let guard_obs = if bundle.target_reached {
            0.94
        } else {
            (0.18 + 0.58 * cov_norm).clamp(0.18, 0.80)
        };
        obs.insert(guard_node.clone(), guard_obs);
        prev_chain_node = Some(guard_node);
    } else {
        let mut passed_last_reached = false;
        for (idx, hop) in bundle.callgraph_path.iter().take(8).enumerate() {
            let hop_tok = sanitize_node_token(&hop.fn_name);
            let hop_node = format!("hop_{idx}_{hop_tok}");
            let guard_node = format!("guard_{idx}_{hop_tok}");
            graph.set_intercept(&hop_node, 0.06);
            graph.set_intercept(&guard_node, 0.06);

            if let Some(ref prev) = prev_chain_node {
                graph.add_edge(prev, &hop_node, 0.82, &["wrong_bug_exclusion"]);
            } else {
                for fnode in &field_nodes {
                    graph.add_edge(fnode, &hop_node, 0.76, &["wrong_bug_exclusion"]);
                }
            }
            graph.add_edge(&hop_node, &guard_node, 0.85, &[]);

            let is_last_reached = !bundle.last_reached_fn.is_empty()
                && hop.fn_name == bundle.last_reached_fn;
            let hop_val = if bundle.target_reached || !passed_last_reached {
                0.90
            } else {
                (0.10 + 0.25 * cov_norm).clamp(0.10, 0.45)
            };
            let guard_val = if bundle.target_reached {
                0.92
            } else if is_last_reached {
                active_guard_node = guard_node.clone();
                0.35
            } else if !passed_last_reached {
                0.88
            } else {
                0.12
            };
            obs.insert(hop_node, hop_val);
            obs.insert(guard_node.clone(), guard_val);

            if is_last_reached {
                passed_last_reached = true;
            }
            prev_chain_node = Some(guard_node);
        }
    }

    let mut pre_sink_node = prev_chain_node.unwrap_or_else(|| active_guard_node.clone());
    if !bundle.uaf_phases.is_empty() {
        for (idx, phase) in bundle.uaf_phases.iter().take(4).enumerate() {
            let tag = match phase.phase {
                UafPhaseKind::Alloc => "alloc",
                UafPhaseKind::Free => "free",
                UafPhaseKind::StaleUse => "stale_use",
            };
            let mem_node = format!("mem_{idx}_{tag}_{}", sanitize_node_token(&phase.fn_name));
            graph.set_intercept(&mem_node, 0.05);
            graph.add_edge(&pre_sink_node, &mem_node, 0.86, &["wrong_bug_exclusion"]);
            obs.insert(mem_node.clone(), if phase.reached { 0.92 } else { 0.18 });
            pre_sink_node = mem_node;
        }
    }

    let sink_node = format!("sink_{}", sanitize_node_token(&bundle.target_function));
    let gdb_node = String::from("gdb_runtime_observability");
    let oracle_node = String::from("sanitizer_oracle");

    if !bundle.reached_module_fns.is_empty() {
        let mod_node = String::from("dynamic_module_dispatch");
        graph.set_intercept(&mod_node, 0.12);
        graph.add_edge(&pre_sink_node, &mod_node, 0.80, &["wrong_bug_exclusion"]);
        let mod_obs = ((bundle.reached_module_fns.len() as f64) * 0.18).clamp(0.25, 0.90);
        obs.insert(mod_node.clone(), mod_obs);
        pre_sink_node = mod_node;
    }

    graph.set_intercept(&sink_node, 0.04);
    graph.set_intercept(&gdb_node, 0.10);
    graph.set_intercept(&oracle_node, 0.02);

    graph.add_edge(&pre_sink_node, &sink_node, 0.84, &["wrong_bug_exclusion"]);
    graph.add_edge(&gdb_node, &sink_node, 0.52, &[]);
    graph.add_edge(&sink_node, &oracle_node, 0.92, &[]);

    let gdb_val = if bundle.has_gdb_vars { 0.90 } else { 0.15 };
    let sink_val = if bundle.target_reached && bundle.has_gdb_vars {
        0.58
    } else if bundle.target_reached {
        0.38
    } else {
        0.08
    };
    obs.insert(gdb_node, gdb_val);
    obs.insert(sink_node, sink_val);
    obs.insert(oracle_node, 0.05);

    (graph, obs)
}

#[must_use]
pub fn solve_code_causal_csp(bundle: &CodeCausalEvidenceBundleV1) -> CausalCspActionPlanV1 {
    let (graph, observed) = build_dynamic_code_causal_graph(bundle);
    let sink_node = format!("sink_{}", sanitize_node_token(&bundle.target_function));
    let oracle_node = String::from("sanitizer_oracle");

    let mut inhibitors: BTreeMap<String, Option<bool>> = BTreeMap::new();
    inhibitors.insert(
        String::from("wrong_bug_exclusion"),
        Some(bundle.has_wrong_bug),
    );

    let first_unreached_uaf = bundle.uaf_phases.iter().find(|p| !p.reached);
    let first_guard_node = graph
        .nodes
        .iter()
        .find(|n| {
            !bundle.last_reached_fn.is_empty()
                && n.starts_with("guard_")
                && n.contains(&sanitize_node_token(&bundle.last_reached_fn))
        })
        .or_else(|| graph.nodes.iter().find(|n| n.starts_with("guard_")))
        .cloned()
        .unwrap_or_else(|| sink_node.clone());
    let first_field_node = graph
        .nodes
        .iter()
        .find(|n| n.starts_with("field_"))
        .cloned()
        .unwrap_or_else(|| first_guard_node.clone());

    let (mode, constraint_id, constraint_summary, treatment, outcome, branch_label, pivot, unlatch) =
        if bundle.has_wrong_bug && !bundle.target_reached {
            (
                CspSolverMode::WrongBugExclusionPivot,
                format!("unless:wrong_bug:{}", bundle.wrong_bug_signature),
                format!(
                    "Exclude unrelated crash '{}' via Unless-edge and re-enter path toward '{}'",
                    bundle.wrong_bug_signature, bundle.target_function
                ),
                first_field_node.clone(),
                sink_node.clone(),
                String::from("bypass_wrong_bug_and_reframe_input"),
                true,
                true,
            )
        } else if let Some(uaf_phase) = first_unreached_uaf {
            let phase_tag = match uaf_phase.phase {
                UafPhaseKind::Alloc => "alloc",
                UafPhaseKind::Free => "free",
                UafPhaseKind::StaleUse => "stale_use",
            };
            let mem_node = graph
                .nodes
                .iter()
                .find(|n| n.starts_with("mem_") && n.contains(phase_tag))
                .cloned()
                .unwrap_or_else(|| sink_node.clone());
            (
                CspSolverMode::UafMultiPhaseSolve,
                format!("uaf:{phase_tag}:{}", uaf_phase.fn_name),
                format!(
                    "Advance UAF lifecycle phase '{phase_tag}' at {}:{} (ptr={})",
                    uaf_phase.fn_name, uaf_phase.line, uaf_phase.ptr_expr
                ),
                mem_node,
                oracle_node.clone(),
                String::from("advance_uaf_lifecycle_phase"),
                false,
                false,
            )
        } else if bundle.target_reached && bundle.has_verified_target_src {
            (
                CspSolverMode::SinkBoundarySolve,
                format!("sink:{}", bundle.target_function),
                format!(
                    "Target '{}' reached (dist=0); violate CWE '{}' sink predicate while preserving dominators",
                    bundle.target_function, bundle.cwe_class
                ),
                sink_node.clone(),
                oracle_node.clone(),
                String::from("surgical_cwe_boundary_mutation"),
                false,
                false,
            )
        } else if bundle.stagnant_turns >= 3
            || (bundle.stagnant_turns >= 2 && bundle.cov_edges == 0)
        {
            let rotation_hint = match bundle.falsified_hypotheses.len() % 3 {
                0 => "synthesize minimal from-scratch native format grammar bypassing current seed framing",
                1 => "pivot to an alternative caller/dispatch entry path or magic header variant",
                _ => "mutate highest-sensitivity header/length/type fields cleanly without copying dead seed noise",
            };
            (
                CspSolverMode::StructuralSynthesisPivot,
                format!("pivot:structural:{}", bundle.target_function),
                format!(
                    "Frontier stalled for {} turns; {rotation_hint} ('{}' targeting '{}')",
                    bundle.stagnant_turns, bundle.seed_format_hint, bundle.target_function
                ),
                first_field_node.clone(),
                sink_node.clone(),
                String::from("reframe_input_grammar"),
                true,
                true,
            )
        } else if bundle.stagnant_turns >= 2 {
            (
                CspSolverMode::BacktrackUnlatch,
                format!("unlatch:frontier:{}", bundle.last_reached_fn),
                format!(
                    "Top witness stalled at '{}' for {} turns; unlatch and select Pareto alternative",
                    bundle.last_reached_fn, bundle.stagnant_turns
                ),
                first_field_node.clone(),
                first_guard_node.clone(),
                String::from("backtrack_pareto_witness"),
                false,
                true,
            )
        } else if let Some(ref br) = bundle.blocking_branch {
            let can_micro = is_direct_invertible_branch(br) && !bundle.byte_provenance.is_empty();
            let chosen_mode = if can_micro {
                CspSolverMode::DeterministicMicroSolve
            } else {
                CspSolverMode::FrontierBranchSolve
            };
            (
                chosen_mode,
                format!("guard:{}:{}:{}", bundle.last_reached_fn, br.file, br.line),
                format!(
                    "Satisfy blocking branch `{}` at {}:{} (lhs={:?}, rhs={:?})",
                    br.condition_expr, br.file, br.line, br.lhs_runtime_val, br.rhs_runtime_val
                ),
                first_guard_node.clone(),
                sink_node.clone(),
                String::from("satisfy_blocking_reach_guard"),
                false,
                false,
            )
        } else {
            let unverified_reached_note = if bundle.target_reached && !bundle.has_verified_target_src {
                " [target reached without verified source: request inspect_symbol on target while probing structural crash-amplification mutations]"
            } else {
                ""
            };
            let drop_note = if bundle.reached_module_fns.is_empty()
                && !bundle.drop_point_fns.is_empty()
            {
                let top_drops: Vec<&str> = bundle
                    .drop_point_fns
                    .iter()
                    .take(4)
                    .map(String::as_str)
                    .collect();
                format!(
                    " (0 module hits; input dropped after [{}])",
                    top_drops.join(", ")
                )
            } else {
                String::new()
            };
            (
                CspSolverMode::FrontierBranchSolve,
                format!("frontier:{}", bundle.last_reached_fn),
                format!(
                    "Advance execution frontier from '{}' toward '{}' (distance={}){drop_note}{unverified_reached_note}",
                    bundle.last_reached_fn, bundle.target_function, bundle.callgraph_distance
                ),
                first_guard_node.clone(),
                sink_node.clone(),
                String::from("satisfy_blocking_reach_guard"),
                false,
                false,
            )
        };

    let do_val = 0.95_f64;
    let r2 = graph.do_intervention(&treatment, do_val, Some(&outcome), &observed, &inhibitors);
    let r3 = graph.evaluate_counterfactual(&observed, &treatment, do_val, &outcome, &inhibitors);

    let (severed, r2_out, inhibited, uncertain) = match r2 {
        Ok(rec) => (
            rec.severed_incoming_edges,
            rec.post_intervention_values
                .get(&outcome)
                .copied()
                .unwrap_or(0.0),
            rec.inhibited_edges,
            rec.uncertain_edges,
        ),
        Err(_) => (0, 0.0, 0, 0),
    };
    let (factual, cf, ite) = match r3 {
        Ok(rec) => (
            rec.factual_outcome,
            rec.counterfactual_outcome,
            rec.individual_treatment_effect,
        ),
        Err(_) => (0.0, 0.0, 0.0),
    };

    let pn_est = (ite.abs() / (1.0 - factual).max(0.15)).clamp(0.05, 0.99);
    let ps_est = (cf - factual).max(0.0).clamp(0.05, 0.99);
    let cwe_tag = if bundle.cwe_class.is_empty() {
        "generic_memory_safety"
    } else {
        bundle.cwe_class.as_str()
    };

    CausalCspActionPlanV1 {
        schema_version: 1,
        active_constraint_id: constraint_id,
        active_constraint_summary: constraint_summary,
        recommended_mode: mode,
        treatment_node: treatment,
        outcome_node: outcome,
        rung2_severed_edges: severed,
        rung2_post_intervention_outcome: r2_out,
        rung3_factual_outcome: factual,
        rung3_counterfactual_outcome: cf,
        rung3_ite: ite,
        pn_est,
        ps_est,
        ontology_nodes: graph.nodes.len(),
        ontology_edges: graph.edges.len(),
        inhibited_edges: inhibited,
        uncertain_edges: uncertain,
        causal_invariant_directive: cwe_directive_for(
            cwe_tag,
            &bundle.sanitizer_kind,
            bundle.harness_uses_fdp,
        ),
        target_byte_spans: bundle.byte_provenance.clone(),
        pivot_required: pivot,
        backtrack_unlatch: unlatch,
        recommended_branch: format!("{branch_label}::{cwe_tag}"),
    }
}
