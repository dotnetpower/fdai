// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;

#[test]
fn enforces_readonly_diagnosis_and_blocks_cluster_wipes_in_mitigation() {
    assert!(validate_kubectl_args(
        "diagnosis",
        &[String::from("get"), String::from("pods"), String::from("-n"), String::from("app")]
    )
    .is_ok());
    assert!(validate_kubectl_args(
        "diagnosis",
        &[String::from("patch"), String::from("deploy/web")]
    )
    .is_err());
    assert!(validate_kubectl_args(
        "mitigation",
        &[String::from("patch"), String::from("deploy/web"), String::from("-n"), String::from("app")]
    )
    .is_ok());
    assert!(validate_kubectl_args(
        "mitigation",
        &[String::from("delete"), String::from("namespace"), String::from("app")]
    )
    .is_err());
}

#[test]
fn parses_step_decision_from_raw_or_fenced_json() {
    let wrapped = "Here is the decision:\n{\"action\":\"submit\",\"diagnosis_or_summary\":\"Missing ConfigMap\",\"rationale\":\"pod event confirmed\"}\n";
    let parsed = parse_step_decision(wrapped);
    assert!(parsed.is_ok());
    if let Ok(d) = parsed {
        assert_eq!(d.action, "submit");
        assert_eq!(d.diagnosis_or_summary, "Missing ConfigMap");
    }
}

#[test]
fn parses_object_style_kubectl_batch_and_blocks_coredns_corefile_removal() {
    let raw = r#"{"action":"kubectl_batch","kubectl_batch":[{"command":"kubectl get cm coredns -n kube-system -o yaml || true"},"kubectl get pods -n app"]}"#;
    let parsed = match parse_step_decision(raw) {
        Ok(p) => p,
        Err(e) => {
            assert!(e.is_empty(), "must parse object kubectl_batch: {e}");
            return;
        }
    };
    assert_eq!(parsed.action, "kubectl_batch");
    assert_eq!(parsed.kubectl_batch.len(), 2);
    assert_eq!(parsed.kubectl_batch[0], vec!["get", "cm", "coredns", "-n", "kube-system", "-o", "yaml"]);
    assert_eq!(parsed.kubectl_batch[1], vec!["get", "pods", "-n", "app"]);

    assert!(validate_kubectl_args(
        "mitigation",
        &[
            String::from("patch"),
            String::from("configmap"),
            String::from("coredns"),
            String::from("-n"),
            String::from("kube-system"),
            String::from("--type=json"),
            String::from("-p"),
            String::from("[{\"op\":\"remove\",\"path\":\"/data/Corefile\"}]"),
        ]
    )
    .is_err());
}

#[test]
fn external_rl_outcome_payload_enforces_zero_self_reward() {
    let cfg = SregymDriverConfig::default();
    assert_eq!(cfg.model_preference, "mini");
    let payload = build_external_rl_outcome_payload(4, 2, 0, 1.0, 0.25, true);
    assert_eq!(payload["state_bucket"], 4);
    assert_eq!(payload["option_idx"], 2);
    assert_eq!(payload["claimed_self_reward"], 0.0);
    assert_eq!(payload["external_oracle_reward"], 1.0);
    assert_eq!(payload["terminal"], true);
}

#[test]
fn v21_allows_leading_namespace_flag_before_kubectl_verb_in_diag_and_mit() {
    let diag_cmd = vec![
        String::from("-n"),
        String::from("astronomy-shop"),
        String::from("get"),
        String::from("configmap"),
        String::from("flagd-config"),
    ];
    assert_eq!(extract_kubectl_verb(&diag_cmd).as_deref(), Some("get"));
    assert!(validate_kubectl_args("diagnosis", &diag_cmd).is_ok());

    let mit_patch = vec![
        String::from("-n"),
        String::from("astronomy-shop"),
        String::from("patch"),
        String::from("configmap"),
        String::from("flagd-config"),
        String::from("--type=merge"),
        String::from("-p"),
        String::from("{\"data\":{\"demo.flagd.json\":\"{}\"}}"),
    ];
    assert_eq!(extract_kubectl_verb(&mit_patch).as_deref(), Some("patch"));
    assert!(validate_kubectl_args("diagnosis", &mit_patch).is_err());
    assert!(validate_kubectl_args("mitigation", &mit_patch).is_ok());
    assert_eq!(
        benchmark_sub_url("http://127.0.0.1:5297/api/v1/chat/benchmark/", "verify-submission"),
        "http://127.0.0.1:5297/api/v1/chat/benchmark/verify-submission"
    );
    // Prompt-cache invariant: every immutable rule chunk stays <= 2950 chars (zero :5297 3000-char truncation!)
    assert!(SREGYM_DIAGNOSIS_STATIC_RULES.len() > 1_200 && SREGYM_DIAGNOSIS_STATIC_RULES.len() <= 2_950);
    assert!(SREGYM_MITIGATION_STATIC_RULES_PART1.len() > 1_200 && SREGYM_MITIGATION_STATIC_RULES_PART1.len() <= 2_950);
    assert!(SREGYM_MITIGATION_STATIC_RULES_PART2.len() > 1_200 && SREGYM_MITIGATION_STATIC_RULES_PART2.len() <= 2_950);
    assert!(SREGYM_MITIGATION_STATIC_RULES_PART3.len() > 1_200 && SREGYM_MITIGATION_STATIC_RULES_PART3.len() <= 2_950);
    assert!(!SREGYM_DIAGNOSIS_STATIC_RULES.contains("step "));
    assert!(!SREGYM_MITIGATION_STATIC_RULES_PART1.contains("step "));
    assert!(!SREGYM_MITIGATION_STATIC_RULES_PART2.contains("step "));
    assert!(!SREGYM_MITIGATION_STATIC_RULES_PART3.contains("step "));

    // Verify v29 0-truncation JSON ConfigMap path updater preserves sibling flags cleanly
    let mut doc = serde_json::json!({
        "flags": {
            "adFailure": {"state": "ENABLED", "defaultVariant": "on"},
            "cartFailure": {"state": "ENABLED", "defaultVariant": "off"}
        }
    });
    assert!(update_json_by_path(&mut doc, "/flags/adFailure/defaultVariant", serde_json::json!("off")).is_ok());
    assert_eq!(doc["flags"]["adFailure"]["defaultVariant"], "off");
    assert_eq!(doc["flags"]["cartFailure"]["defaultVariant"], "off");

    // Verify v30 KEP-753 CronJob native sidecar migration moves sidecar to initContainers with restartPolicy=Always
    let mut cj = serde_json::json!({
        "apiVersion": "batch/v1",
        "kind": "CronJob",
        "metadata": {"name": "audit-log-archiver", "resourceVersion": "99"},
        "spec": {"jobTemplate": {"spec": {"template": {"spec": {
            "containers": [
                {"name": "archiver", "image": "busybox"},
                {"name": "fluent-bit-sidecar", "image": "fluent-bit:latest"}
            ]
        }}}}}
    });
    assert!(migrate_cronjob_sidecar_json(&mut cj, "fluent-bit-sidecar").is_ok());
    assert_eq!(
        cj["spec"]["jobTemplate"]["spec"]["template"]["spec"]["containers"]
            .as_array()
            .map_or(0, Vec::len),
        1
    );
    assert_eq!(cj["spec"]["jobTemplate"]["spec"]["template"]["spec"]["initContainers"][0]["name"], "fluent-bit-sidecar");
    assert_eq!(cj["spec"]["jobTemplate"]["spec"]["template"]["spec"]["initContainers"][0]["restartPolicy"], "Always");

    // Verify v31 t0_remediate TypedRemediationIntent parsing + v33 wrapped kubectl_batch action unwrap
    let raw_t0 = r#"{"action":"t0_remediate","t0_intent":{"intent":"scale_and_verify_workload","kind":"deployment","name":"cart","namespace":"astronomy-shop","replicas":1},"rationale":"restore scaled-to-zero deployment"}"#;
    let dec = parse_step_decision(raw_t0).ok();
    assert!(dec.as_ref().is_some_and(|d| d.action == "t0_remediate" && d.t0_intent.is_some()));

    let wrapped = r#"{"action":"kubectl_batch","kubectl_batch":[{"action":"patch_json_configmap_key","kubectl_args":["astronomy-shop","flagd-config","demo.flagd.json","/flags/adFailure/defaultVariant","off"]}]}"#;
    let dec_w = parse_step_decision(wrapped).ok();
    assert!(dec_w.as_ref().is_some_and(|d| {
        d.action == "patch_json_configmap_key"
            && d.kubectl_args.get(1).map(String::as_str) == Some("flagd-config")
    }));
}

#[test]
fn token_budget_reserves_mitigation_and_synthesizes_grounded_fallback_submission() {
    assert!(!is_stage_near_token_budget("diagnosis", 15_000, 60_000));
    assert!(is_stage_near_token_budget("diagnosis", 20_000, 60_000));
    assert!(!is_stage_near_token_budget("mitigation", 35_000, 60_000));
    assert!(is_stage_near_token_budget("mitigation", 46_000, 60_000));

    let from_bp = synthesize_t0_fallback_submission(
        "diagnosis",
        "hotel-reservation",
        Some("Primary active fault: Node conntrack table nf_conntrack_max exhausted on worker-1."),
        Some("Deployment/frontend"),
        &[],
        0,
        "hard_token_cap_reached",
    );
    assert!(from_bp.contains("nf_conntrack_max"));
    assert!(!from_bp.contains("closing stage cleanly"));

    let from_ev = synthesize_t0_fallback_submission(
        "diagnosis",
        "hotel-reservation",
        None,
        Some("Deployment/rate"),
        &[String::from(
            "ANOMALY [NODE_KERNEL_SYSCTL_CONNTRACK] net.netfilter.nf_conntrack_max=64 exhausted",
        )],
        0,
        "hard_token_cap_reached",
    );
    assert!(from_ev.contains("Deployment/rate"));
    assert!(from_ev.contains("NODE_KERNEL_SYSCTL_CONNTRACK"));
    assert!(!from_ev.contains("closing stage cleanly"));

    assert_eq!(
        parse_flagd_deployment_from_kubectl_names(
            "exit_code=0\ndeployment.apps/ad\ndeployment.apps/astronomy-shop-flagd\n"
        ),
        Some(String::from("deployment/astronomy-shop-flagd"))
    );
    assert_eq!(
        parse_flagd_deployment_from_kubectl_names("deployment.apps/flagd\n"),
        Some(String::from("deployment/flagd"))
    );

    let ev_node = vec![
        String::from("NODE_CONNTRACK_EXHAUSTION: node=kind-worker2 net.netfilter.nf_conntrack_max=64"),
        String::from("EPHEMERAL_PORT_RANGE_EXHAUSTION: node=kind-worker net.ipv4.ip_local_port_range='50000 50010'"),
        String::from("KUBELET_EVICTION_THRESHOLD_MISCONFIG: node=kind-worker3 evictionHard='nodefs.available<95%'"),
        String::from("ANOMALY [POSTGRES_SEQUENCE_EXHAUSTED] Pod/postgresql-6bd9b846cb-9bd6f in astronomy-shop has sequence near max_value"),
    ];
    let node_targets = extract_node_sysctl_remediation_targets(&ev_node);
    assert_eq!(node_targets.len(), 3);
    assert_eq!(node_targets[0], (String::from("kind-worker2"), "conntrack"));
    assert_eq!(node_targets[1], (String::from("kind-worker"), "ephemeral_port"));
    assert_eq!(node_targets[2], (String::from("kind-worker3"), "kubelet_eviction"));
    assert_eq!(
        extract_postgres_sequence_exhausted_pods(&ev_node),
        vec![String::from("postgresql-6bd9b846cb-9bd6f")]
    );
}
