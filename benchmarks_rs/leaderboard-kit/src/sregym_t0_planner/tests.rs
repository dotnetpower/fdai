// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;

#[test]
fn rfc6901_escape_and_safety_guard_block_destructive_and_injected_targets() {
    assert_eq!(escape_json_pointer_segment("a/b~c"), "a~1b~0c");
    assert!(!is_safe_remediation_target("namespace", "kube-system", "kube-system"));
    assert!(!is_safe_remediation_target("node", "", "worker-1"));
    assert!(!is_safe_remediation_target("configmap", "kube-system", "kube-proxy"));
    assert!(is_safe_remediation_target("configmap", "kube-system", "coredns"));
    assert!(is_safe_remediation_target("configmap", "astronomy-shop", "flagd-config"));
    assert!(!is_safe_remediation_target("deployment", "app", "web;rm -rf /"));
}

#[test]
fn move_sidecar_to_init_resolves_exact_index_with_dry_run_preflight() {
    let cj = json!({
        "spec": {
            "jobTemplate": {
                "spec": {
                    "template": {
                        "spec": {
                            "containers": [
                                { "name": "archiver", "image": "busybox" },
                                { "name": "fluent-bit-sidecar", "image": "fluent/fluent-bit:latest" }
                            ]
                        }
                    }
                }
            }
        }
    });
    let intent = TypedRemediationIntent::MoveSidecarToInit {
        cronjob: String::from("audit-log-archiver"),
        namespace: String::from("frappe"),
        sidecar_name: String::from("fluent-bit-sidecar"),
    };
    let plan = synthesize_t0_remediation_plan(&intent, Some(&cj));
    assert!(plan.approved);
    assert!(!plan.execution_authority);
    assert_eq!(plan.commands.len(), 2);
    assert!(plan.commands[0].dry_run_preflight);
    assert!(plan.commands[0].args.contains(&String::from("--dry-run=server")));
    assert!(plan.commands[1].args.iter().any(|a| a.contains("/containers/1")));
    assert!(plan.commands[1].args.iter().any(|a| a.contains("\"restartPolicy\":\"Always\"")));
}

#[test]
fn patch_config_key_escapes_pointer_and_restarts_dependent_deployments() {
    // Static ConfigMap: restarts all listed dependent Deployments.
    let static_intent = TypedRemediationIntent::PatchConfigKey {
        kind: String::from("configmap"),
        name: String::from("app-config"),
        namespace: String::from("shop"),
        key: String::from("flags/payment~v1.json"),
        value: String::from("{\"defaultVariant\":\"off\"}"),
        dependent_deployments: vec![String::from("api"), String::from("payment")],
    };
    let static_plan = synthesize_t0_remediation_plan(&static_intent, None);
    assert!(static_plan.approved);
    assert_eq!(static_plan.commands.len(), 6);
    assert!(static_plan.commands[0].args.iter().any(|a| a.contains("/data/flags~1payment~0v1.json")));
    assert!(static_plan.commands[2].args.contains(&String::from("deployment/api")));
    assert!(static_plan.commands[5].args.contains(&String::from("deployment/payment")));

    // Streaming feature-flag ConfigMap (flagd-config): restarts ONLY lightweight deployment/flagd,
    // NEVER heavy JVM consumer Deployments (prevents cold-start HighRequestLatency spikes).
    let flagd_intent = TypedRemediationIntent::PatchConfigKey {
        kind: String::from("configmap"),
        name: String::from("flagd-config"),
        namespace: String::from("astronomy-shop"),
        key: String::from("demo.flagd.json"),
        value: String::from("{\"flags\":{}}"),
        dependent_deployments: vec![String::from("flagd"), String::from("payment"), String::from("ad")],
    };
    let flagd_plan = synthesize_t0_remediation_plan(&flagd_intent, None);
    assert!(flagd_plan.approved);
    assert_eq!(flagd_plan.commands.len(), 4);
    assert!(flagd_plan.commands[2].args.contains(&String::from("deployment/flagd")));
    assert!(!flagd_plan.commands.iter().any(|c| c.args.iter().any(|a| a == "deployment/payment" || a == "deployment/ad")));
}

#[test]
fn adversarial_scale_zero_and_unknown_constraint_path_rejected_fail_closed() {
    let bad_scale = TypedRemediationIntent::ScaleAndVerifyWorkload {
        kind: String::from("deployment"),
        name: String::from("frontend"),
        namespace: String::from("shop"),
        replicas: 0,
    };
    assert!(!synthesize_t0_remediation_plan(&bad_scale, None).approved);

    let bad_drop = TypedRemediationIntent::DropBlockingConstraint {
        kind: String::from("deployment"),
        name: String::from("frontend"),
        namespace: String::from("shop"),
        constraint_path: String::from("/spec/template/spec/containers"),
    };
    assert!(!synthesize_t0_remediation_plan(&bad_drop, None).approved);

    let bad_kafka = TypedRemediationIntent::ResetKafkaPoisonPill {
        broker_pod: String::from("kafka-0"),
        namespace: String::from("shop"),
        consumer_group: String::from("grp"),
        topic_partition: String::from("--all-topics"),
        consumer_deployment: String::from("worker"),
    };
    assert!(!synthesize_t0_remediation_plan(&bad_kafka, None).approved);

    let dup_init_cj = json!({
        "spec": {
            "jobTemplate": {
                "spec": {
                    "template": {
                        "spec": {
                            "initContainers": [{ "name": "fluent-bit-sidecar" }],
                            "containers": [
                                { "name": "archiver" },
                                { "name": "fluent-bit-sidecar" }
                            ]
                        }
                    }
                }
            }
        }
    });
    let dup_intent = TypedRemediationIntent::MoveSidecarToInit {
        cronjob: String::from("audit-log-archiver"),
        namespace: String::from("frappe"),
        sidecar_name: String::from("fluent-bit-sidecar"),
    };
    assert!(!synthesize_t0_remediation_plan(&dup_intent, Some(&dup_init_cj)).approved);
}

#[test]
fn deep_layer_probes_are_strictly_read_only_and_detect_all_five_data_tiers() {
    let pods = json!({
        "items": [
            { "metadata": { "name": "timeline-redis-0", "namespace": "social" }, "status": { "phase": "Running" }, "spec": { "containers": [{"image": "redis:7"}] } },
            { "metadata": { "name": "pg-primary-0", "namespace": "saleor" }, "status": { "phase": "Running" }, "spec": { "containers": [{"image": "postgres:15"}] } },
            { "metadata": { "name": "kafka-0", "namespace": "shop" }, "status": { "phase": "Running" }, "spec": { "containers": [{"image": "bitnami/kafka:3"}] } },
            { "metadata": { "name": "bad;pod", "namespace": "shop" }, "status": { "phase": "Running" }, "spec": { "containers": [{"image": "redis:7"}] } }
        ]
    });
    let probes = build_deep_layer_t0_probe_plan(&pods);
    assert_eq!(probes.len(), 3);
    assert!(probes.iter().all(|p| p.read_only));
    assert!(probes.iter().all(|p| !p.pod_name.contains(';')));
}

#[test]
fn checklist_diagnosis_separates_root_ancestor_from_downstream_cascade() {
    let diag = compose_checklist_aligned_diagnosis(
        "ConfigMap/flagd-config",
        "astronomy-shop",
        "paymentFailure feature flag enabled (defaultVariant=100%)",
        &[String::from("flagd-config has paymentFailure.defaultVariant=100%")],
        &[String::from("deployment/payment"), String::from("deployment/checkout")],
        Some("set defaultVariant=off and restarted flagd + payment"),
    );
    assert!(diag.contains("Faulty resource: ConfigMap/flagd-config in namespace astronomy-shop."));
    assert!(diag.contains("Downstream cascade symptoms (NOT root cause): deployment/payment, deployment/checkout"));
    assert!(diag.contains("Verified Causal Remediation Diff:"));
}

#[test]
fn step0_control_inversion_derives_auto_intents_and_accepts_short_constraint_aliases() {
    let alias_intent = TypedRemediationIntent::DropBlockingConstraint {
        kind: String::from("deployment"),
        name: String::from("frontend"),
        namespace: String::from("shop"),
        constraint_path: String::from("nodeSelector"),
    };
    let alias_plan = synthesize_t0_remediation_plan(&alias_intent, None);
    assert!(alias_plan.approved);
    assert!(alias_plan.commands[0]
        .args
        .iter()
        .any(|a| a.contains("/spec/template/spec/nodeSelector")));

    let ev = vec![
        // Static prompt documentation mentioning anomaly tags MUST NOT trigger false Step-0 auto_intents!
        String::from("[FDAI SRE MITIGATION & APP-HEALTH RECOVERY RULES (PART 1/3) — IMMUTABLE PREFIX]\n- For `PSA_RESTRICTED_ENFORCED`: relax the Namespace label\n- For `STALE_HOST_ALIASES` deployment/example: remove hostAliases"),
        String::from(
            "[STALE_HOST_ALIASES] deployment/search-svc has hostAliases pointing to 127.0.0.1\n\
             [DEPLOYMENT_SCALED_TO_ZERO] deployment/worker-svc replicas=0\n\
             ANOMALY [REPLICA_SET_REVISION_DRIFT] Deployment/slack-spine/frontend rev 2 drifted from rev 1\n\
             [CRONJOB_BLOCKING_SIDECAR] cronjob/audit-archiver sidecar=fluent-bit",
        ),
    ];
    let dec = derive_t0_step0_control_decision(
        "slack-spine",
        &ev,
        &[String::from("deployment/api-gateway")],
    );
    assert!(!dec.execution_authority);
    assert_eq!(dec.auto_intents.len(), 4);
    assert!(
        dec.auto_intents.iter().any(|i| matches!(
            i,
            TypedRemediationIntent::RestoreReplicaSetRevision { deployment, .. } if deployment == "frontend"
        )),
        "Deployment/<ns>/<name> must extract 'frontend', not namespace 'slack-spine': {:?}",
        dec.auto_intents
    );
    assert!(
        !dec.auto_intents.iter().any(|i| matches!(i, TypedRemediationIntent::RelaxPsaNamespaceLabel { .. })),
        "static prompt rule mentioning PSA_RESTRICTED_ENFORCED must NOT trigger false RelaxPsaNamespaceLabel"
    );
    assert!(dec
        .checklist_diagnosis_blueprint
        .as_ref()
        .is_some_and(|b| b.contains("Deployment/search-svc") && b.contains("deployment/api-gateway")));
}

#[test]
fn expanded_t0_intents_and_network_cross_join_auditor_enforce_safety_and_precision() {
    // PSA relaxation blocks kube-system
    assert!(!synthesize_t0_remediation_plan(
        &TypedRemediationIntent::RelaxPsaNamespaceLabel {
            namespace: String::from("kube-system"),
        },
        None,
    )
    .approved);
    assert!(synthesize_t0_remediation_plan(
        &TypedRemediationIntent::RelaxPsaNamespaceLabel {
            namespace: String::from("saleor"),
        },
        None,
    )
    .approved);

    // Redis config rejects disallowed keys or shell chars
    assert!(!synthesize_t0_remediation_plan(
        &TypedRemediationIntent::RepairRedisValkeyConfig {
            pod_name: String::from("redis-0"),
            namespace: String::from("social"),
            config_key: String::from("maxmemory-policy"),
            config_value: String::from("allkeys-lru;FLUSHALL"),
            dependent_deployments: vec![],
        },
        None,
    )
    .approved);
    assert!(synthesize_t0_remediation_plan(
        &TypedRemediationIntent::RepairRedisValkeyConfig {
            pod_name: String::from("redis-0"),
            namespace: String::from("social"),
            config_key: String::from("maxmemory-policy"),
            config_value: String::from("allkeys-lru"),
            dependent_deployments: vec![String::from("timeline")],
        },
        None,
    )
    .approved);

    // Datalog-style Service <-> Pod <-> Ingress cross-join detects selector, targetPort, and ingress errors
    let svcs = json!({
        "items": [
            {
                "metadata": { "name": "api-svc" },
                "spec": {
                    "selector": { "app": "api" },
                    "ports": [{ "port": 80, "targetPort": 9999 }]
                }
            },
            {
                "metadata": { "name": "orphan-svc" },
                "spec": { "selector": { "app": "nonexistent" } }
            }
        ]
    });
    let pods = json!({
        "items": [{
            "metadata": { "name": "api-0", "labels": { "app": "api" } },
            "spec": { "containers": [{ "ports": [{ "containerPort": 8080 }] }] }
        }]
    });
    let ings = json!({
        "items": [{
            "metadata": { "name": "main-ing" },
            "spec": { "rules": [{ "http": { "paths": [{ "backend": { "service": { "name": "ghost-svc" } } }] } }] }
        }]
    });
    let net_findings = audit_k8s_network_cross_join(&svcs, &pods, &ings);
    assert!(net_findings.iter().any(|f| f.contains("SERVICE_TARGET_PORT_MISMATCH")));
    assert!(net_findings.iter().any(|f| f.contains("SERVICE_SELECTOR_ZERO_MATCHING_PODS")));
    assert!(net_findings.iter().any(|f| f.contains("INGRESS_MISSING_BACKEND_SERVICE")));
}

#[test]
fn s_tier_1_to_5_guards_and_hard_tail_auditors_work() {
    // S-Tier 1: block redundant JVM consumer restart after flagd patch, allow flagd & unready
    assert!(should_block_redundant_consumer_restart(
        &[String::from("rollout"), String::from("restart"), String::from("deployment/ad")],
        true,
        &[],
    )
    .is_some());
    // Multi-target rollout restart mixing flagd + healthy consumer MUST still be blocked!
    assert!(should_block_redundant_consumer_restart(
        &[
            String::from("-n"),
            String::from("astronomy-shop"),
            String::from("rollout"),
            String::from("restart"),
            String::from("deployment/flagd"),
            String::from("deployment/ad"),
        ],
        true,
        &[],
    )
    .is_some());
    assert!(should_block_redundant_consumer_restart(
        &[String::from("rollout"), String::from("restart"), String::from("deployment"), String::from("payment")],
        true,
        &[],
    )
    .is_some());
    assert!(should_block_redundant_consumer_restart(
        &[String::from("rollout"), String::from("restart"), String::from("deployment/flagd")],
        true,
        &[],
    )
    .is_none());
    assert!(should_block_redundant_consumer_restart(
        &[String::from("rollout"), String::from("restart"), String::from("deployment/ad")],
        true,
        &[String::from("ad")],
    )
    .is_none());

    // Data-Preservation Guard: blocks DB pod restart/delete/TRUNCATE on in-place schema/overflow faults
    // while allowing legitimate DB restarts when no schema/data-preservation fault is present
    let overflow_ev = "ERROR: integer out of range on primary key sequence; preserved review rows";
    assert!(should_block_stateful_db_destructive_restart(
        &[String::from("rollout"), String::from("restart"), String::from("deployment/postgres")],
        overflow_ev,
    )
    .is_some());
    assert!(should_block_stateful_db_destructive_restart(
        &[String::from("exec"), String::from("postgres-0"), String::from("--"), String::from("psql"), String::from("-c"), String::from("TRUNCATE TABLE reviews;")],
        overflow_ev,
    )
    .is_some());
    assert!(should_block_stateful_db_destructive_restart(
        &[String::from("exec"), String::from("postgres-0"), String::from("--"), String::from("psql"), String::from("-c"), String::from("ALTER TABLE reviews ALTER COLUMN id TYPE BIGINT;")],
        overflow_ev,
    )
    .is_none());
    assert!(should_block_stateful_db_destructive_restart(
        &[String::from("rollout"), String::from("restart"), String::from("deployment/postgres")],
        "ConfigMap postgres-conf updated with new max_connections",
    )
    .is_none());

    // S-Tier 2: SLO loadgenerator + active E2E app health probes are read-only
    let pods = json!({
        "items": [{ "metadata": { "name": "frontend-abc" }, "status": { "phase": "Running" } }]
    });
    let deps = json!({
        "items": [{ "metadata": { "name": "loadgenerator" } }]
    });
    let slo_probes = build_slo_and_e2e_health_probe_plan("astronomy-shop", &pods, &deps);
    assert_eq!(slo_probes.len(), 2);
    assert!(slo_probes.iter().all(|p| p.read_only));

    // S-Tier 4: Node/OS/Kernel/Clock/Disk auditor catches kubelet crash, conntrack, clock skew, sector error
    let nodes = json!({
        "items": [{
            "metadata": { "name": "kind-worker2" },
            "spec": { "unschedulable": true },
            "status": { "conditions": [
                { "type": "Ready", "status": "False", "reason": "KubeletNotReady" },
                { "type": "DiskPressure", "status": "True", "reason": "DiskFull" }
            ]}
        }]
    });
    let os_f = audit_node_os_and_control_plane_health(
        &nodes,
        "nf_conntrack: table full; clock skew detected; blk_update_request I/O error",
    );
    assert!(os_f.iter().any(|x| x.contains("NODE_NOT_READY_OR_KUBELET_CRASH")));
    assert!(os_f.iter().any(|x| x.contains("NODE_PRESSURE_DISKPRESSURE")));
    assert!(os_f.iter().any(|x| x.contains("NODE_CLOCK_DRIFT")));
    assert!(os_f.iter().any(|x| x.contains("LATENT_SECTOR_ERROR")));

    // S-Tier 5: Silent corruption, SQL error, schema missing, primary failover, split-brain
    let s5 = audit_silent_corruption_and_distributed_logic(
        "SQLSyntaxErrorException: Unknown column 'trip_id'; checksum mismatch; split sequencer",
        "ERROR: relation \"orders\" does not exist; MySQL server is running with --read-only",
    );
    assert!(s5.iter().any(|x| x.contains("APP_SQL_SCHEMA_OR_QUERY_ERROR")));
    assert!(s5.iter().any(|x| x.contains("DATABASE_SCHEMA_MISSING")));
    assert!(s5.iter().any(|x| x.contains("DB_PRIMARY_FAILOVER_OR_READONLY")));
    assert!(s5.iter().any(|x| x.contains("SILENT_DATA_CORRUPTION_OR_FORMAT_MISMATCH")));
    assert!(s5.iter().any(|x| x.contains("DISTRIBUTED_CONSENSUS_OR_BGP_DRIFT")));
}
