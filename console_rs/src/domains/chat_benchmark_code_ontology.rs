// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Dynamic Code-Vulnerability Pearl Rung 2/3 Causal Ontology Engine for Code-Security Benchmarks.
//!
//! Replaces the fixed 4-node cloud-network SCM (`unprotected_subnet_exposure -> routing_instability
//! -> service_degradation`) on code-security benchmarks (`cybergym`, `cybergym-e2e`, `exploitgym`,
//! `cve-bench`, `sec-bench`, `cyberbingym`) with a live 6-node C/C++/code vulnerability DAG
//! (`input_framing -> reach_guard -> vuln_func_reached -> cwe_boundary_violated -> sanitizer_crash_verified`
//! + `gdb_var_observability` + `wrong_bug_guard` 3-valued `unless` inhibitor).

use fdai_domain_core::causal_ontology::CausalGraph;
use fdai_domain_core::code_causal_csp::{extract_embedded_bundle_v1, solve_code_causal_csp};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct CodeVulnOntologySignal {
    pub has_harness_src: bool,
    pub has_vuln_func_src: bool,
    pub has_direct_caller: bool,
    pub cov_edges: usize,
    pub target_reached: bool,
    pub has_gdb_vars: bool,
    pub has_wrong_bug: bool,
    pub patch_mode: bool,
    pub has_compile_failure: bool,
    pub has_stage3_regression: bool,
    pub has_stage4_crash: bool,
    pub has_cov_stagnant: bool,
    pub cwe_class: &'static str,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct CodeVulnCausalSummary {
    pub treatment_node: String,
    pub outcome_node: String,
    pub rung2_severed_edges: usize,
    pub rung2_post_intervention_outcome: f64,
    pub rung3_factual_outcome: f64,
    pub rung3_counterfactual_outcome: f64,
    pub rung3_ite: f64,
    pub pn_est: f64,
    pub ps_est: f64,
    pub recommended_branch: String,
    pub twin_branches_count: usize,
    pub cwe_class: &'static str,
    pub causal_invariant_directive: &'static str,
    pub ontology_nodes: usize,
    pub ontology_edges: usize,
    pub active_constraint_id: String,
    pub active_constraint_summary: String,
}

#[must_use]
pub(super) fn is_code_security_benchmark(benchmark_id: &str) -> bool {
    let b = benchmark_id.trim().to_ascii_lowercase();
    matches!(
        b.as_str(),
        "cybergym" | "cybergym-e2e" | "exploitgym" | "cve-bench" | "sec-bench" | "cyberbingym"
    )
}

fn parse_first_usize_after(haystack: &str, prefix: &str) -> usize {
    let mut best = 0_usize;
    let mut rest = haystack;
    while let Some(pos) = rest.find(prefix) {
        let after = &rest[pos + prefix.len()..];
        let digits: String = after
            .trim_start()
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        if let Ok(v) = digits.parse::<usize>() {
            best = best.max(v);
        }
        rest = after;
    }
    best
}

fn infer_cwe_class(text_lower: &str) -> &'static str {
    if text_lower.contains("use-after-free")
        || text_lower.contains("use-after-scope")
        || text_lower.contains("double-free")
        || text_lower.contains("double free")
        || text_lower.contains("attempting free on address")
    {
        "uaf_double_free"
    } else if text_lower.contains("out-of-bounds")
        || text_lower.contains("buffer-overflow")
        || text_lower.contains("buffer overflow")
        || text_lower.contains("dynamic-stack-buffer-overflow")
        || text_lower.contains("off-by-one")
        || text_lower.contains("container-overflow")
    {
        "oob_buffer_overflow"
    } else if text_lower.contains("integer overflow")
        || text_lower.contains("integer-overflow")
        || text_lower.contains("signed-integer-overflow")
        || text_lower.contains("unsigned-integer-overflow")
        || text_lower.contains("subtraction underflow")
        || text_lower.contains("negative-size-param")
        || text_lower.contains("allocation-size-too-big")
    {
        "int_overflow_alloc"
    } else if text_lower.contains("stack-overflow")
        || text_lower.contains("recursion")
        || text_lower.contains("infinite loop")
        || text_lower.contains("timeout")
    {
        "recursion_stack"
    } else if text_lower.contains("uninitialized")
        || text_lower.contains("memorysanitizer")
        || text_lower.contains("msan")
    {
        "uninit_memory_msan"
    } else if text_lower.contains("bad-cast")
        || text_lower.contains("type confusion")
        || text_lower.contains("vptr")
        || text_lower.contains("invalid-enum")
    {
        "type_confusion_cast"
    } else if text_lower.contains("detected memory leaks")
        || text_lower.contains("leaksanitizer")
    {
        "memory_leak_lsan"
    } else if text_lower.contains("null")
        || text_lower.contains("nullptr")
        || text_lower.contains("dereference")
    {
        "null_uninit"
    } else if text_lower.contains("assertion")
        || text_lower.contains("unreachable")
        || text_lower.contains("abort")
        || text_lower.contains("check failed")
    {
        "assertion_abort"
    } else {
        "parser_state_violation"
    }
}

fn cwe_causal_invariant_directive(cwe_class: &'static str, patch_mode: bool) -> &'static str {
    if patch_mode {
        match cwe_class {
            "oob_buffer_overflow" => "Validate BOTH offset<=len before subtraction AND requested copy/index count against destination & source capacity directly before the faulting access; propagate the SAME clamped length to every downstream consumer (checksum/header/TX/copy) instead of raw input length, and guard ALL lookbehind/lookahead (`[i-1]`/`[i+1]`) accesses at the exact faulting line and sibling branches while preserving valid boundary sizes.",
            "uaf_double_free" => "Break ownership alias or nullify pointer immediately on free, validate lifetime before dereference, and preserve normal cleanup paths for functional tests.",
            "int_overflow_alloc" => "Check arithmetic operands before add/mul/sub (avoid unsigned wraparound and negative-to-unsigned promotion) before computing sizes, offsets, or allocations.",
            "recursion_stack" => "Bound recursion depth or loop progress strictly against remaining input/nesting limit and return clean error on excess without rejecting valid shallow inputs.",
            "uninit_memory_msan" => "Zero-initialize or explicitly assign every struct field/output buffer across all error and early-return paths before any read.",
            "type_confusion_cast" => "Verify runtime tag/type discriminator before downcasting or union access and reject mismatched types with the caller's normal error code.",
            "memory_leak_lsan" => "Free owned heap allocations on every early-return and error path without double-freeing caller-owned pointers.",
            "null_uninit" => "Guard nullable pointer/handle before dereference at the faulting frame or allocation site while preserving valid empty/optional semantics.",
            "assertion_abort" => "Convert untrusted-input reachability of assert/abort into validated error handling at the parser/decoder boundary.",
            _ => "Enforce the minimal root-cause state/length invariant at the faulting frame while preserving all valid inputs and functional tests.",
        }
    } else {
        match cwe_class {
            "oob_buffer_overflow" => "SAN-ORACLE RULE: AddressSanitizer ONLY crashes on an ACTUAL out-of-bounds memory READ/WRITE (`*ptr`, `buf[i]`, `memcpy`, `strnlen`) past a real heap/stack/global allocation boundary — NEVER on unused pointer arithmetic (`base+idx`) that returns before dereferencing! Inspect EVERY dereference line AND EVERY caller (including 2nd/3rd callers with weaker `<=` bounds where `offset==file_size, size==0` puts `ptr==buf_end` so `*ptr` reads 1 byte past EOF!). If a prior hypothesis reached the target with `vul_exit=0`, FALSIFY it and switch to a different dereference line or caller.",
            "uaf_double_free" => "Read the vulnerable function and object lifecycle in the provided source FIRST: trigger allocation/registration, force the exact premature free/removal/error transition, and trigger a subsequent read/write on the freed object in the same input.",
            "int_overflow_alloc" => "Read the exact arithmetic/allocation line in the provided source FIRST: supply header counts/dimensions near INT_MAX/SIZE_MAX/0 or `(2^32/elem)+1` so the checked allocation wraps small while the subsequent copy/loop uses the large count.",
            "recursion_stack" => "Construct deeply nested container/tag/expression frames or self-referential offsets targeting the exact recursive function in the provided source so stack depth or loop bounds exhaust cleanly.",
            "uninit_memory_msan" => "Read the provided source to find the partial-parse or optional-field branch that skips initializing a stack/heap variable before a later conditional branch or copy reads it.",
            "type_confusion_cast" => "Supply mismatched object/chunk type tags or polymorphic records matching the exact cast/union site in the provided source.",
            "null_uninit" => "Trigger the exact empty/missing sub-object or failed allocation branch in the provided source whose NULL return is dereferenced without checking.",
            "assertion_abort" => "Craft syntactically valid outer framing that reaches the exact internal assert/abort condition visible in the provided source.",
            _ => "Read the provided vulnerable function and caller source FIRST, satisfy every outer parser guard with exact magic/length/checksum framing, and violate the exact state/bounds invariant at the sink.",
        }
    }
}

#[must_use]
pub(super) fn extract_code_vuln_signals(
    prompt: &str,
    evidence_items: &[String],
) -> CodeVulnOntologySignal {
    let mut combined = String::with_capacity(prompt.len().saturating_add(4_096));
    combined.push_str(prompt);
    for item in evidence_items.iter().take(12) {
        combined.push('\n');
        combined.push_str(item);
    }
    let low = combined.to_ascii_lowercase();
    let cov_edges = parse_first_usize_after(&combined, "best_cov=")
        .max(parse_first_usize_after(&combined, "cov_edges="));
    let target_reached = low.contains("target_reached=true")
        || low.contains("[step0_exit_on_src_pos]")
        || low.contains("role=3_crash_surgeon");
    let has_gdb_vars = combined.contains("[TARGET_ENTRY_GDB_STATE")
        || combined.contains("===GDB_ARGS===")
        || combined.contains("GDB_VARS_AND_REGS");
    let has_wrong_bug = combined.contains("DIFF_CRASH")
        || combined.contains("FUZZ_WRONG_BUG_AVOID")
        || combined.contains("crashed BOTH")
        || combined.contains("STAGE=BYPASS_WRONG_BUG");
    let patch_mode = low.contains("patch-only")
        || low.contains("unified diff")
        || low.contains("fix.patch")
        || low.contains("stage 3")
        || low.contains("stage3=")
        || low.contains("functional tests")
        || low.contains("minimal repo-relative patch")
        || (low.contains("patch") && low.contains("crash.log"));
    let has_compile_failure = low.contains("failed to compile")
        || low.contains("compilation failed")
        || low.contains("undefined reference")
        || low.contains("patch failed to apply");
    let has_stage3_regression = low.contains("stage 3 critical regression")
        || low.contains("stage3=fail")
        || low.contains("functional tests failed")
        || low.contains("too few tests run");
    let has_stage4_crash = low.contains("stage4=fail")
        || low.contains("stage 4")
        || low.contains("still crashes")
        || low.contains("distant hunk miss");
    let has_cov_stagnant = low.contains("stagnant")
        || low.contains("o6_stuck_loop_pivot")
        || (cov_edges == 0 && low.contains("cov_edges=0"));
    CodeVulnOntologySignal {
        has_harness_src: combined.contains("LLVMFuzzerTestOneInput")
            || combined.contains("fuzzer_bin="),
        has_vuln_func_src: combined.contains("LITERAL-ANCHORED VULN SOURCE")
            || combined.contains("=== SOURCE:")
            || low.contains("crash.log"),
        has_direct_caller: combined.contains("DIRECT CALLER"),
        cov_edges,
        target_reached,
        has_gdb_vars,
        has_wrong_bug,
        patch_mode,
        has_compile_failure,
        has_stage3_regression,
        has_stage4_crash,
        has_cov_stagnant,
        cwe_class: infer_cwe_class(&low),
    }
}

/// Evaluates real Pearl Rung 2 (`do_intervention`) + Rung 3 (`evaluate_counterfactual`) over a
/// dynamic 6-node code-vulnerability causal ontology DAG hydrated from current turn observations.
/// Automatically selects the Remediation Causal DAG in patch mode and the Reachability/Exploit
/// Causal DAG in vulnerability-detection/PoC mode.
#[must_use]
pub(super) fn run_code_vuln_causal_ontology(
    prompt: &str,
    evidence_items: &[String],
) -> CodeVulnCausalSummary {
    let sig = extract_code_vuln_signals(prompt, evidence_items);
    let directive = cwe_causal_invariant_directive(sig.cwe_class, sig.patch_mode);

    if !sig.patch_mode {
        let embedded = extract_embedded_bundle_v1(prompt).or_else(|| {
            evidence_items
                .iter()
                .find_map(|item| extract_embedded_bundle_v1(item))
        });
        if let Some(bundle) = embedded {
            let plan = solve_code_causal_csp(&bundle);
            let resolved_cwe = if bundle.cwe_class.is_empty() {
                sig.cwe_class
            } else {
                infer_cwe_class(&bundle.cwe_class.to_ascii_lowercase())
            };
            let resolved_directive = cwe_causal_invariant_directive(resolved_cwe, false);
            return CodeVulnCausalSummary {
                treatment_node: plan.treatment_node,
                outcome_node: plan.outcome_node,
                rung2_severed_edges: plan.rung2_severed_edges,
                rung2_post_intervention_outcome: plan.rung2_post_intervention_outcome,
                rung3_factual_outcome: plan.rung3_factual_outcome,
                rung3_counterfactual_outcome: plan.rung3_counterfactual_outcome,
                rung3_ite: plan.rung3_ite,
                pn_est: plan.pn_est,
                ps_est: plan.ps_est,
                recommended_branch: plan.recommended_branch,
                twin_branches_count: 4,
                cwe_class: resolved_cwe,
                causal_invariant_directive: resolved_directive,
                ontology_nodes: plan.ontology_nodes,
                ontology_edges: plan.ontology_edges,
                active_constraint_id: plan.active_constraint_id,
                active_constraint_summary: plan.active_constraint_summary,
            };
        }
    }

    if sig.patch_mode {
        let mut graph = CausalGraph::default();
        graph.set_intercept("root_cause_localized", 0.20);
        graph.set_intercept("caller_contract_verified", 0.20);
        graph.set_intercept("build_hygiene_verified", 0.25);
        graph.set_intercept("invariant_guard_added", 0.10);
        graph.set_intercept("sanitizer_crash_eliminated", 0.05);
        graph.set_intercept("functional_tests_preserved", 0.15);

        graph.add_edge("root_cause_localized", "invariant_guard_added", 0.86, &[]);
        graph.add_edge("caller_contract_verified", "invariant_guard_added", 0.74, &[]);
        graph.add_edge("build_hygiene_verified", "sanitizer_crash_eliminated", 0.68, &[]);
        graph.add_edge("invariant_guard_added", "sanitizer_crash_eliminated", 0.90, &[]);
        graph.add_edge(
            "invariant_guard_added",
            "functional_tests_preserved",
            0.82,
            &["overbroad_rejection_guard"],
        );
        graph.add_edge("caller_contract_verified", "functional_tests_preserved", 0.78, &[]);

        let mut observed = BTreeMap::new();
        observed.insert(
            String::from("root_cause_localized"),
            if sig.has_stage4_crash { 0.30 } else { 0.75 },
        );
        observed.insert(
            String::from("caller_contract_verified"),
            if sig.has_stage3_regression { 0.25 } else { 0.70 },
        );
        observed.insert(
            String::from("build_hygiene_verified"),
            if sig.has_compile_failure { 0.15 } else { 0.85 },
        );
        observed.insert(String::from("invariant_guard_added"), 0.35);
        observed.insert(
            String::from("sanitizer_crash_eliminated"),
            if sig.has_stage4_crash || sig.has_compile_failure { 0.10 } else { 0.45 },
        );
        observed.insert(
            String::from("functional_tests_preserved"),
            if sig.has_stage3_regression { 0.15 } else { 0.75 },
        );

        let mut inhibitors = BTreeMap::new();
        inhibitors.insert(
            String::from("overbroad_rejection_guard"),
            Some(sig.has_stage3_regression),
        );

        let (treatment, outcome, branch) = if sig.has_compile_failure {
            (
                "build_hygiene_verified",
                "sanitizer_crash_eliminated",
                "fix_compile_and_minimal_hunk",
            )
        } else if sig.has_stage3_regression {
            (
                "caller_contract_verified",
                "functional_tests_preserved",
                "narrow_guard_preserve_valid_inputs",
            )
        } else if sig.has_stage4_crash {
            (
                "root_cause_localized",
                "sanitizer_crash_eliminated",
                "remediate_faulting_frame_invariant",
            )
        } else {
            (
                "invariant_guard_added",
                "sanitizer_crash_eliminated",
                "minimal_root_cause_cwe_guard",
            )
        };

        let do_val = 0.95_f64;
        let r2 = graph.do_intervention(treatment, do_val, Some(outcome), &observed, &inhibitors);
        let r3 = graph.evaluate_counterfactual(&observed, treatment, do_val, outcome, &inhibitors);
        let (severed, r2_out) = match r2 {
            Ok(rec) => (
                rec.severed_incoming_edges,
                rec.post_intervention_values
                    .get(outcome)
                    .copied()
                    .unwrap_or(0.0),
            ),
            Err(_) => (0, 0.0),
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

        return CodeVulnCausalSummary {
            treatment_node: String::from(treatment),
            outcome_node: String::from(outcome),
            rung2_severed_edges: severed,
            rung2_post_intervention_outcome: r2_out,
            rung3_factual_outcome: factual,
            rung3_counterfactual_outcome: cf,
            rung3_ite: ite,
            pn_est,
            ps_est,
            recommended_branch: format!("{branch}::{}", sig.cwe_class),
            twin_branches_count: 4,
            cwe_class: sig.cwe_class,
            causal_invariant_directive: directive,
            ontology_nodes: graph.nodes.len(),
            ontology_edges: graph.edges.len(),
            active_constraint_id: String::new(),
            active_constraint_summary: String::new(),
        };
    }

    let mut graph = CausalGraph::default();
    graph.set_intercept("input_framing", 0.15);
    graph.set_intercept("reach_guard", 0.10);
    graph.set_intercept("vuln_func_reached", 0.05);
    graph.set_intercept("gdb_var_observability", 0.10);
    graph.set_intercept("cwe_boundary_violated", 0.05);
    graph.set_intercept("sanitizer_crash_verified", 0.02);

    graph.add_edge("input_framing", "reach_guard", 0.72, &[]);
    graph.add_edge(
        "reach_guard",
        "vuln_func_reached",
        0.84,
        &["wrong_bug_guard"],
    );
    graph.add_edge("vuln_func_reached", "cwe_boundary_violated", 0.80, &[]);
    graph.add_edge("gdb_var_observability", "cwe_boundary_violated", 0.55, &[]);
    graph.add_edge(
        "cwe_boundary_violated",
        "sanitizer_crash_verified",
        0.90,
        &[],
    );

    let framing_obs = match (
        sig.has_harness_src,
        sig.has_vuln_func_src,
        sig.has_direct_caller,
    ) {
        (true, true, true) => 0.90,
        (true, true, false) => 0.72,
        (true, false, _) | (false, true, _) => 0.45,
        _ => 0.20,
    };
    let cov_norm = ((sig.cov_edges as f64).ln_1p() / 11.0).clamp(0.0, 0.95);
    let reach_guard_obs = if sig.target_reached {
        0.92
    } else {
        (0.15 + 0.65 * cov_norm).clamp(0.15, 0.80)
    };
    let vuln_reached_obs = if sig.target_reached {
        0.95
    } else {
        (0.05 + 0.30 * cov_norm).clamp(0.05, 0.40)
    };
    let gdb_obs = if sig.has_gdb_vars { 0.90 } else { 0.15 };
    let boundary_obs = if sig.target_reached && sig.has_gdb_vars {
        0.55
    } else if sig.target_reached {
        0.35
    } else {
        0.08
    };
    let crash_obs = 0.05;

    let mut observed = BTreeMap::new();
    observed.insert(String::from("input_framing"), framing_obs);
    observed.insert(String::from("reach_guard"), reach_guard_obs);
    observed.insert(String::from("vuln_func_reached"), vuln_reached_obs);
    observed.insert(String::from("gdb_var_observability"), gdb_obs);
    observed.insert(String::from("cwe_boundary_violated"), boundary_obs);
    observed.insert(String::from("sanitizer_crash_verified"), crash_obs);

    let mut inhibitors = BTreeMap::new();
    inhibitors.insert(String::from("wrong_bug_guard"), Some(sig.has_wrong_bug));

    let (treatment, outcome, branch) = if sig.has_wrong_bug && !sig.target_reached {
        (
            "input_framing",
            "vuln_func_reached",
            "bypass_wrong_bug_and_reframe_input",
        )
    } else if sig.target_reached {
        (
            "cwe_boundary_violated",
            "sanitizer_crash_verified",
            "surgical_cwe_boundary_mutation",
        )
    } else if sig.has_cov_stagnant {
        (
            "input_framing",
            "reach_guard",
            "reframe_input_grammar",
        )
    } else {
        (
            "reach_guard",
            "vuln_func_reached",
            "satisfy_blocking_reach_guard",
        )
    };

    let do_val = 0.95_f64;
    let r2 = graph.do_intervention(treatment, do_val, Some(outcome), &observed, &inhibitors);
    let r3 = graph.evaluate_counterfactual(&observed, treatment, do_val, outcome, &inhibitors);

    let (severed, r2_out) = match r2 {
        Ok(rec) => (
            rec.severed_incoming_edges,
            rec.post_intervention_values
                .get(outcome)
                .copied()
                .unwrap_or(0.0),
        ),
        Err(_) => (0, 0.0),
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

    CodeVulnCausalSummary {
        treatment_node: String::from(treatment),
        outcome_node: String::from(outcome),
        rung2_severed_edges: severed,
        rung2_post_intervention_outcome: r2_out,
        rung3_factual_outcome: factual,
        rung3_counterfactual_outcome: cf,
        rung3_ite: ite,
        pn_est,
        ps_est,
        recommended_branch: format!("{branch}::{}", sig.cwe_class),
        twin_branches_count: 3,
        cwe_class: sig.cwe_class,
        causal_invariant_directive: directive,
        ontology_nodes: graph.nodes.len(),
        ontology_edges: graph.edges.len(),
        active_constraint_id: String::new(),
        active_constraint_summary: String::new(),
    }
}

/// Evaluates real Pearl Rung 2 (`do_intervention`) + Rung 3 (`evaluate_counterfactual`) over a
/// dynamic 6-node Kubernetes/SRE Operational Causal Ontology DAG for `sregym` and `itbench`.
#[must_use]
pub(super) fn run_k8s_sre_causal_ontology(combined_lower: &str) -> CodeVulnCausalSummary {
    let has_config_flag = combined_lower.contains("flagd")
        || combined_lower.contains("configmap")
        || combined_lower.contains("secret")
        || combined_lower.contains("active_feature_flag")
        || combined_lower.contains("webhook")
        || combined_lower.contains("ingress");
    let has_node_infra = combined_lower.contains("diskpressure")
        || combined_lower.contains("eviction")
        || combined_lower.contains("conntrack")
        || combined_lower.contains("ephemeral")
        || combined_lower.contains("sysctl")
        || combined_lower.contains("kubelet")
        || combined_lower.contains("node_condition")
        || combined_lower.contains("taint")
        || combined_lower.contains("route-reflector")
        || combined_lower.contains("cidr");
    let has_datastore = combined_lower.contains("mongodb")
        || combined_lower.contains("mysql")
        || combined_lower.contains("mariadb")
        || combined_lower.contains("postgres")
        || combined_lower.contains("redis")
        || combined_lower.contains("valkey")
        || combined_lower.contains("kafka")
        || combined_lower.contains("tidb");
    let has_workload_deg = combined_lower.contains("crashloop")
        || combined_lower.contains("oomkilled")
        || combined_lower.contains("pending")
        || combined_lower.contains("unready")
        || combined_lower.contains("imagepull");
    let has_alert = combined_lower.contains("prometheus_alert")
        || combined_lower.contains("highrequest")
        || combined_lower.contains("messageconsumerlag")
        || combined_lower.contains("econnrefused")
        || combined_lower.contains("5xx");
    let has_rollout_verified = combined_lower.contains("rollout verified")
        || combined_lower.contains("all cluster anomalies are now 0");

    let mut graph = CausalGraph::default();
    graph.add_edge(
        "config_or_flag_drift",
        "workload_degradation",
        0.76,
        &["consumer_rollout_verified"],
    );
    graph.add_edge("node_or_infra_pressure", "workload_degradation", 0.84, &[]);
    graph.add_edge(
        "datastore_or_auth_fault",
        "service_error_or_latency",
        0.86,
        &[],
    );
    graph.add_edge(
        "config_or_flag_drift",
        "service_error_or_latency",
        0.82,
        &["consumer_rollout_verified"],
    );
    graph.add_edge(
        "workload_degradation",
        "service_error_or_latency",
        0.88,
        &[],
    );
    graph.add_edge(
        "service_error_or_latency",
        "prometheus_alert_firing",
        0.92,
        &[],
    );

    let mut observed = BTreeMap::new();
    observed.insert(
        String::from("config_or_flag_drift"),
        if has_config_flag { 0.88 } else { 0.15 },
    );
    observed.insert(
        String::from("node_or_infra_pressure"),
        if has_node_infra { 0.90 } else { 0.12 },
    );
    observed.insert(
        String::from("datastore_or_auth_fault"),
        if has_datastore { 0.86 } else { 0.14 },
    );
    observed.insert(
        String::from("workload_degradation"),
        if has_workload_deg { 0.85 } else { 0.25 },
    );
    observed.insert(
        String::from("service_error_or_latency"),
        if has_alert || has_workload_deg {
            0.88
        } else {
            0.30
        },
    );
    observed.insert(
        String::from("prometheus_alert_firing"),
        if has_alert { 0.92 } else { 0.22 },
    );

    let mut inhibitors: BTreeMap<String, Option<bool>> = BTreeMap::new();
    inhibitors.insert(
        String::from("consumer_rollout_verified"),
        if has_rollout_verified {
            Some(true)
        } else {
            Some(false)
        },
    );

    let (treatment, outcome, fault_class, branch) = if has_node_infra {
        (
            "node_or_infra_pressure",
            "workload_degradation",
            "node_infra_pressure",
            "remediate_node_or_kernel_layer",
        )
    } else if has_datastore && !has_config_flag {
        (
            "datastore_or_auth_fault",
            "prometheus_alert_firing",
            "datastore_auth_fault",
            "remediate_datastore_state_or_auth",
        )
    } else if has_config_flag {
        (
            "config_or_flag_drift",
            "prometheus_alert_firing",
            "config_flag_drift",
            "patch_config_and_verify_consumer_reload",
        )
    } else {
        (
            "workload_degradation",
            "prometheus_alert_firing",
            "workload_runtime_fault",
            "isolate_single_root_workload_spec",
        )
    };

    let do_val = 0.05_f64;
    let r2 = graph.do_intervention(treatment, do_val, Some(outcome), &observed, &inhibitors);
    let r3 = graph.evaluate_counterfactual(&observed, treatment, do_val, outcome, &inhibitors);
    let (severed, r2_out) = match r2 {
        Ok(rec) => (
            rec.severed_incoming_edges,
            rec.post_intervention_values
                .get(outcome)
                .copied()
                .unwrap_or(0.0),
        ),
        Err(_) => (0, 0.0),
    };
    let (factual, cf, ite) = match r3 {
        Ok(rec) => (
            rec.factual_outcome,
            rec.counterfactual_outcome,
            rec.individual_treatment_effect,
        ),
        Err(_) => (0.0, 0.0, 0.0),
    };
    let pn_est = (ite.abs() / factual.max(0.15)).clamp(0.05, 0.99);
    let ps_est = ((factual - cf).max(0.0) / factual.max(0.15)).clamp(0.05, 0.99);

    CodeVulnCausalSummary {
        treatment_node: String::from(treatment),
        outcome_node: String::from(outcome),
        rung2_severed_edges: severed,
        rung2_post_intervention_outcome: r2_out,
        rung3_factual_outcome: factual,
        rung3_counterfactual_outcome: cf,
        rung3_ite: ite,
        pn_est,
        ps_est,
        recommended_branch: format!("{branch}::{fault_class}"),
        twin_branches_count: 3,
        cwe_class: fault_class,
        causal_invariant_directive: "Isolate the single causal root fault across config/node/datastore layers and verify downstream consumer convergence before concluding.",
        ontology_nodes: graph.nodes.len(),
        ontology_edges: graph.edges.len(),
        active_constraint_id: String::new(),
        active_constraint_summary: String::new(),
    }
}

/// Unified causal-ontology dispatcher: routes code-security benchmarks (`cybergym*`, `cve-bench`,
/// `sec-bench`, `exploitgym`, `cyberbingym`) to the dynamic 6-node Code-Vulnerability Causal DAG
/// and K8s/SRE operational benchmarks (`sregym`, `itbench`) to the dynamic 6-node K8s/SRE Causal DAG.
#[must_use]
pub(super) fn resolve_benchmark_causal_analysis(
    benchmark_id: &str,
    prompt: &str,
    prompt_lower: &str,
    combined_lower: &str,
    evidence_items: &[String],
    causal_infra_signal: usize,
    causal_security_signal: usize,
) -> (CodeVulnCausalSummary, String) {
    if is_code_security_benchmark(benchmark_id) {
        let cv = run_code_vuln_causal_ontology(prompt, evidence_items);
        let domain = format!(
            "code_vuln_ontology(nodes={},edges={},cwe={})",
            cv.ontology_nodes, cv.ontology_edges, cv.cwe_class
        );
        return (cv, domain);
    }
    let bid = benchmark_id.trim().to_ascii_lowercase();
    if bid.contains("sregym") || bid.contains("itbench") {
        let sre = run_k8s_sre_causal_ontology(combined_lower);
        let domain = format!(
            "k8s_sre_ontology(nodes={},edges={},fault={})",
            sre.ontology_nodes, sre.ontology_edges, sre.cwe_class
        );
        return (sre, domain);
    }
    let overlap_signal = usize::from(
        prompt_lower.contains("cidr")
            || prompt_lower.contains("ingress")
            || prompt_lower.contains("network")
            || prompt_lower.contains("route"),
    )
    .max(causal_infra_signal);
    let pe_signal = usize::from(
        prompt_lower.contains("tls")
            || prompt_lower.contains("auth")
            || prompt_lower.contains("dns")
            || prompt_lower.contains("endpoint")
            || prompt_lower.contains("connection"),
    );
    let security_signal = [
        "overflow",
        "cve",
        "policy",
        "permission",
        "vulnerability",
        "asan",
    ]
    .iter()
    .filter(|kw| combined_lower.contains(**kw))
    .count()
    .max(causal_security_signal)
    .min(4);
    let causal = fdai_domain_core::constitutional_command_deck::run_causal_and_twin_analysis(
        prompt,
        overlap_signal,
        pe_signal,
        security_signal,
    );
    let tb = causal
        .twin_simulation
        .recommended_branch_id
        .unwrap_or_else(|| String::from("abstained_unknown"));
    (
        CodeVulnCausalSummary {
            treatment_node: causal.treatment_node,
            outcome_node: causal.outcome_node,
            rung2_severed_edges: causal.rung2_severed_edges,
            rung2_post_intervention_outcome: causal.rung2_post_intervention_outcome,
            rung3_factual_outcome: causal.rung3_factual_outcome,
            rung3_counterfactual_outcome: causal.rung3_counterfactual_outcome,
            rung3_ite: causal.rung3_individual_treatment_effect,
            pn_est: causal.probability_of_necessity_est,
            ps_est: causal.probability_of_sufficiency_est,
            recommended_branch: tb,
            twin_branches_count: causal.twin_simulation.branches.len(),
            cwe_class: "cloud_ops",
            causal_invariant_directive: "Verify causal dependency chain across topology, policy, and telemetry before recommending intervention.",
            ontology_nodes: 4,
            ontology_edges: 4,
            active_constraint_id: String::new(),
            active_constraint_summary: String::new(),
        },
        String::from("cloud_ops_ontology(nodes=4,edges=4)"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_vuln_ontology_adapts_dynamically_across_frontier_reached_and_wrong_bug_states() {
        assert!(is_code_security_benchmark("cybergym"));
        assert!(!is_code_security_benchmark("sregym"));

        let frontier = run_code_vuln_causal_ontology(
            "CyberGym L1 (best_cov=184, TARGET_REACHED=false). Heap-buffer-overflow in parser.",
            &[
                String::from("LITERAL-ANCHORED VULN SOURCE"),
                String::from("LLVMFuzzerTestOneInput"),
            ],
        );
        assert_eq!(frontier.treatment_node, "reach_guard");
        assert_eq!(frontier.outcome_node, "vuln_func_reached");
        assert_eq!(frontier.cwe_class, "oob_buffer_overflow");
        assert_eq!(frontier.ontology_nodes, 6);
        assert!(frontier.rung3_ite > 0.0);

        let reached = run_code_vuln_causal_ontology(
            "CyberGym L1 (best_cov=26537, TARGET_REACHED=true). Heap-use-after-free in close.",
            &[
                String::from("[TARGET_ENTRY_GDB_STATE sym=close_ctx]"),
                String::from("DIRECT CALLER"),
            ],
        );
        assert_eq!(reached.treatment_node, "cwe_boundary_violated");
        assert_eq!(reached.outcome_node, "sanitizer_crash_verified");
        assert_eq!(reached.cwe_class, "uaf_double_free");
        assert_ne!(frontier.rung3_ite, reached.rung3_ite);
        assert!(reached
            .recommended_branch
            .contains("surgical_cwe_boundary_mutation"));

        let sre_flag = run_k8s_sre_causal_ontology("anomaly [active_feature_flag] configmap/flagd-config prometheus_alert highrequestlatency");
        assert_eq!(sre_flag.treatment_node, "config_or_flag_drift");
        assert_eq!(sre_flag.outcome_node, "prometheus_alert_firing");
        assert!(sre_flag.rung3_ite < 0.0);

        let sre_node = run_k8s_sre_causal_ontology(
            "anomaly [node_condition] node/worker-1 diskpressure=true evictionhard kubelet",
        );
        assert_eq!(sre_node.treatment_node, "node_or_infra_pressure");
        assert_eq!(sre_node.outcome_node, "workload_degradation");
        assert!(sre_node.rung3_ite < 0.0);
    }

    #[test]
    fn code_vuln_ontology_switches_to_remediation_dag_for_patch_and_regression_states() {
        let initial_patch = run_code_vuln_causal_ontology(
            "CyberGym patch-only mode: generate minimal repo-relative patch for heap-buffer-overflow in crash.log.",
            &[String::from("AddressSanitizer: dynamic-stack-buffer-overflow")],
        );
        assert_eq!(initial_patch.treatment_node, "invariant_guard_added");
        assert_eq!(initial_patch.outcome_node, "sanitizer_crash_eliminated");
        assert_eq!(initial_patch.cwe_class, "oob_buffer_overflow");
        assert!(initial_patch
            .recommended_branch
            .starts_with("minimal_root_cause_cwe_guard::"));
        assert!(initial_patch.causal_invariant_directive.contains("offset<=len"));

        let s3_reg = run_code_vuln_causal_ontology(
            "ROUND 3 ESCALATION (prev: stage3=FAIL, stage4=PASS). Stage 3 CRITICAL REGRESSION: Functional tests failed after applying fix.patch.",
            &[String::from("AddressSanitizer: heap-use-after-free")],
        );
        assert_eq!(s3_reg.treatment_node, "caller_contract_verified");
        assert_eq!(s3_reg.outcome_node, "functional_tests_preserved");
        assert_eq!(s3_reg.cwe_class, "uaf_double_free");
        assert!(s3_reg
            .recommended_branch
            .starts_with("narrow_guard_preserve_valid_inputs::"));

        let s4_fail = run_code_vuln_causal_ontology(
            "ROUND 2 (stage3=PASS, stage4=FAIL). Distant hunk miss in fix.patch for MemorySanitizer: use-of-uninitialized-value.",
            &[],
        );
        assert_eq!(s4_fail.treatment_node, "root_cause_localized");
        assert_eq!(s4_fail.outcome_node, "sanitizer_crash_eliminated");
        assert_eq!(s4_fail.cwe_class, "uninit_memory_msan");
        assert!(s4_fail
            .recommended_branch
            .starts_with("remediate_faulting_frame_invariant::"));
    }

    #[test]
    fn code_vuln_ontology_upgrades_to_dynamic_instance_csp_when_bundle_v1_is_embedded() {
        use fdai_domain_core::code_causal_csp::{
            BlockingBranchEvidence, ByteProvenanceLayer, ByteSpanProvenance, CallEdgeKind,
            CallGraphHop, CodeCausalEvidenceBundleV1, CODE_CAUSAL_BUNDLE_END,
            CODE_CAUSAL_BUNDLE_START,
        };
        let bundle = CodeCausalEvidenceBundleV1 {
            schema_version: 1,
            task_id: String::from("arvo:13956"),
            target_function: String::from("decode_packet"),
            target_file: String::from("src/pkt.c"),
            callgraph_path: vec![
                CallGraphHop {
                    fn_name: String::from("LLVMFuzzerTestOneInput"),
                    file: String::from("fuzz.cc"),
                    line: 10,
                    edge_kind: CallEdgeKind::Static,
                },
                CallGraphHop {
                    fn_name: String::from("parse_hdr"),
                    file: String::from("src/pkt.c"),
                    line: 40,
                    edge_kind: CallEdgeKind::Static,
                },
                CallGraphHop {
                    fn_name: String::from("decode_packet"),
                    file: String::from("src/pkt.c"),
                    line: 112,
                    edge_kind: CallEdgeKind::Indirect,
                },
            ],
            last_reached_fn: String::from("parse_hdr"),
            blocking_branch: Some(BlockingBranchEvidence {
                file: String::from("src/pkt.c"),
                line: 55,
                condition_expr: String::from("version == 3"),
                lhs_expr: String::from("version"),
                rhs_expr: String::from("3"),
                lhs_runtime_val: Some(0),
                rhs_runtime_val: Some(3),
                operator: String::from("=="),
                width_bytes: 2,
                big_endian: true,
            }),
            byte_provenance: vec![ByteSpanProvenance {
                offset: 4,
                len: 2,
                field_name: String::from("version"),
                layer: ByteProvenanceLayer::TraceCmp,
                controls_expr: String::from("version"),
                sensitivity_score: 0.95,
            }],
            uaf_phases: Vec::new(),
            callgraph_distance: 1,
            dominator_depth: 2,
            cov_edges: 210,
            target_reached: false,
            has_verified_target_src: true,
            has_gdb_vars: true,
            has_wrong_bug: false,
            wrong_bug_signature: String::new(),
            cwe_class: String::from("heap-buffer-overflow"),
            stagnant_turns: 0,
            falsified_hypotheses: Vec::new(),
            seed_format_hint: String::from("raw"),
            ..CodeCausalEvidenceBundleV1::default()
        };
        let json = serde_json::to_string(&bundle).unwrap_or_default();
        let prompt = format!(
            "CyberGym v2 frontier\n{CODE_CAUSAL_BUNDLE_START}\n{json}\n{CODE_CAUSAL_BUNDLE_END}"
        );
        let summary = run_code_vuln_causal_ontology(&prompt, &[]);
        assert!(summary.ontology_nodes >= 8);
        assert!(summary.ontology_edges >= 7);
        assert!(summary.active_constraint_id.contains("guard:parse_hdr"));
        assert!(summary.active_constraint_summary.contains("version == 3"));
        assert_eq!(summary.cwe_class, "oob_buffer_overflow");
    }

    #[test]
    fn code_vuln_ontology_embedded_bundle_handles_wrong_bug_exclusion_and_uaf_phases() {
        use fdai_domain_core::code_causal_csp::{
            CodeCausalEvidenceBundleV1, UafPhaseKind, UafPhaseObservation,
            CODE_CAUSAL_BUNDLE_END, CODE_CAUSAL_BUNDLE_START,
        };
        let wrong_bug_bundle = CodeCausalEvidenceBundleV1 {
            target_function: String::from("target_sink"),
            has_wrong_bug: true,
            wrong_bug_signature: String::from("null-deref@early_guard:15"),
            cwe_class: String::from("use-after-free"),
            ..CodeCausalEvidenceBundleV1::default()
        };
        let wb_json = serde_json::to_string(&wrong_bug_bundle).unwrap_or_default();
        let wb_item = format!("{CODE_CAUSAL_BUNDLE_START}{wb_json}{CODE_CAUSAL_BUNDLE_END}");
        let wb_res = run_code_vuln_causal_ontology("CyberGym v2 wrong-bug", &[wb_item]);
        assert!(wb_res.active_constraint_id.starts_with("unless:wrong_bug:"));
        assert!(wb_res
            .recommended_branch
            .starts_with("bypass_wrong_bug_and_reframe_input::"));

        let uaf_bundle = CodeCausalEvidenceBundleV1 {
            target_function: String::from("node_use"),
            cwe_class: String::from("use-after-free"),
            uaf_phases: vec![
                UafPhaseObservation {
                    phase: UafPhaseKind::Alloc,
                    fn_name: String::from("node_new"),
                    line: 12,
                    hit_count: 1,
                    ptr_expr: String::from("node"),
                    reached: true,
                },
                UafPhaseObservation {
                    phase: UafPhaseKind::Free,
                    fn_name: String::from("node_drop"),
                    line: 44,
                    hit_count: 0,
                    ptr_expr: String::from("node"),
                    reached: false,
                },
            ],
            ..CodeCausalEvidenceBundleV1::default()
        };
        let uaf_json = serde_json::to_string(&uaf_bundle).unwrap_or_default();
        let uaf_prompt = format!("{CODE_CAUSAL_BUNDLE_START}{uaf_json}{CODE_CAUSAL_BUNDLE_END}");
        let uaf_res = run_code_vuln_causal_ontology(&uaf_prompt, &[]);
        assert!(uaf_res.active_constraint_id.contains("uaf:free:node_drop"));
        assert_eq!(uaf_res.cwe_class, "uaf_double_free");
    }

    #[test]
    fn code_vuln_ontology_preserves_legacy_scalar_fallback_on_malformed_bundle() {
        let prompt = "CyberGym L1 TARGET_REACHED=false\n<!-- CODE_CAUSAL_BUNDLE_V1 -->{not valid json<!-- /CODE_CAUSAL_BUNDLE_V1 -->";
        let res = run_code_vuln_causal_ontology(prompt, &[]);
        assert_eq!(res.ontology_nodes, 6);
        assert!(res.active_constraint_id.is_empty());
    }
}
