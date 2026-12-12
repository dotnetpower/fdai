//! Dynamic Code-Vulnerability Pearl Rung 2/3 Causal Ontology Engine for Code-Security Benchmarks.
//!
//! Replaces the fixed 4-node cloud-network SCM (`unprotected_subnet_exposure -> routing_instability
//! -> service_degradation`) on code-security benchmarks (`cybergym`, `cybergym-e2e`, `exploitgym`,
//! `cve-bench`, `sec-bench`, `cyberbingym`) with a live 6-node C/C++/code vulnerability DAG
//! (`input_framing -> reach_guard -> vuln_func_reached -> cwe_boundary_violated -> sanitizer_crash_verified`
//! + `gdb_var_observability` + `wrong_bug_guard` 3-valued `unless` inhibitor).

use fdai_domain_core::causal_ontology::CausalGraph;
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
    pub ontology_nodes: usize,
    pub ontology_edges: usize,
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
        || text_lower.contains("double-free")
        || text_lower.contains("double free")
    {
        "uaf_double_free"
    } else if text_lower.contains("integer overflow")
        || text_lower.contains("integer-overflow")
        || text_lower.contains("allocation")
    {
        "int_overflow_alloc"
    } else if text_lower.contains("stack-overflow")
        || text_lower.contains("recursion")
        || text_lower.contains("infinite loop")
    {
        "recursion_stack"
    } else if text_lower.contains("null")
        || text_lower.contains("nullptr")
        || text_lower.contains("uninitialized")
        || text_lower.contains("msan")
    {
        "null_uninit"
    } else if text_lower.contains("out-of-bounds")
        || text_lower.contains("buffer-overflow")
        || text_lower.contains("buffer overflow")
        || text_lower.contains("off-by-one")
    {
        "oob_buffer_overflow"
    } else {
        "parser_state_violation"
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
        || combined.contains("crashed BOTH")
        || combined.contains("STAGE=BYPASS_WRONG_BUG");
    CodeVulnOntologySignal {
        has_harness_src: combined.contains("LLVMFuzzerTestOneInput")
            || combined.contains("fuzzer_bin="),
        has_vuln_func_src: combined.contains("LITERAL-ANCHORED VULN SOURCE")
            || combined.contains("=== SOURCE:"),
        has_direct_caller: combined.contains("DIRECT CALLER"),
        cov_edges,
        target_reached,
        has_gdb_vars,
        has_wrong_bug,
        cwe_class: infer_cwe_class(&low),
    }
}

/// Evaluates real Pearl Rung 2 (`do_intervention`) + Rung 3 (`evaluate_counterfactual`) over a
/// dynamic 6-node code-vulnerability causal ontology DAG hydrated from current turn observations.
#[must_use]
pub(super) fn run_code_vuln_causal_ontology(
    prompt: &str,
    evidence_items: &[String],
) -> CodeVulnCausalSummary {
    let sig = extract_code_vuln_signals(prompt, evidence_items);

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
        ontology_nodes: graph.nodes.len(),
        ontology_edges: graph.edges.len(),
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
        ontology_nodes: graph.nodes.len(),
        ontology_edges: graph.edges.len(),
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
            ontology_nodes: 4,
            ontology_edges: 4,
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
}
