// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Unit tests for `repos::governance`.

use super::*;

#[test]
fn rule_activation_readback_prefers_individual_and_respects_disabled_mode() {
    let row = |key: &str, value: &str| vec![Some(key.to_string()), Some(value.to_string())];
    let overrides = rules_cache::parse_activation_overrides(&[
        row(
            "operator-state:governance:rule-activation:fixture-rule",
            r#"{"enabled":true,"mode":"Disabled"}"#,
        ),
        row(
            "operator-state:governance:rule-activations",
            r#"{"activations":{"fixture-rule":{"enabled":true},"bulk-only":{"enabled":true}}}"#,
        ),
    ])
    .expect("valid activation settings");
    assert_eq!(overrides["fixture-rule"]["enabled"], false);
    assert_eq!(overrides["bulk-only"]["enabled"], true);
}

#[test]
fn rule_activation_readback_never_uses_partial_or_malformed_settings() {
    let mut rows: Vec<_> = (0..5_000)
        .map(|index| {
            vec![
                Some(format!("operator-state:governance:rule-activation:fixture-{index}")),
                Some(r#"{"enabled":false}"#.to_string()),
            ]
        })
        .collect();
    let overrides = rules_cache::parse_activation_overrides(&rows).expect("supported settings");
    assert_eq!(overrides["fixture-4999"]["enabled"], false);
    rows.push(vec![
        Some("operator-state:governance:rule-activation:one-too-many".to_string()),
        Some(r#"{"enabled":true}"#.to_string()),
    ]);
    assert_eq!(
        rules_cache::parse_activation_overrides(&rows),
        Err("rule_activation_overrides_limit_exceeded")
    );
    rows.truncate(1);
    rows[0][1] = Some(r#"{"enabled":"false"}"#.to_string());
    assert_eq!(
        rules_cache::parse_activation_overrides(&rows),
        Err("invalid_rule_activation_override")
    );
}

#[test]
fn parse_rule_catalog_snapshot_computes_counts_and_deterministic_sort() {
    let raw = r#"{
            "rules": [
                {"id":"r-crit","severity":"critical","origin":"collected"},
                {"id":"r-high-act","severity":"high","origin":"active"},
                {"id":"r-med-act","severity":"medium","origin":"active"},
                {"id":"r-low","severity":"low","origin":"collected"}
            ],
            "details": {
                "collected:r-low": {
                    "id":"r-low","severity":"low","origin":"collected","category":"cost","source":"wara",
                    "resource_type":"azure.storage","explanation":{"title":"Low Rule","details":{"title_ko":"낮음 규칙"}}
                },
                "active:r-high-act": {
                    "id":"r-high-act","severity":"high","origin":"active","category":"security","source":"mcsb",
                    "resource_type":"azure.aks","explanation":{"title":"High Active","details":{"title_ko":"높음 활성"}}
                },
                "collected:r-crit": {
                    "id":"r-crit","severity":"critical","origin":"collected","category":"security","source":"msrc_csaf",
                    "resource_type":"azure.vm","explanation":{"title":"Crit Rule","details":{"title_ko":"긴급 규칙"}}
                },
                "active:r-med-act": {
                    "id":"r-med-act","severity":"medium","origin":"active","category":"reliability","source":"azure_policy",
                    "resource_type":"azure.sql","explanation":{"title":"Med Active","details":{"title_ko":"보통 활성"}}
                }
            }
        }"#;
    let snap = parse_rule_catalog_snapshot("fdai|2026-11-29|42".to_string(), raw);
    assert_eq!(snap.rules_total, 4);
    assert_eq!(snap.rules_mandatory, 2);
    assert_eq!(snap.rules_active, 2);
    assert_eq!(snap.rules_mandatory_not_active, 1);

    assert_eq!(snap.details_total, 4);
    assert_eq!(snap.details_mandatory, 2);
    assert_eq!(snap.details_non_mandatory_active, 1);
    assert_eq!(snap.details_critical, 1);
    assert_eq!(snap.details_high, 1);
    assert_eq!(snap.details_medium, 1);
    assert_eq!(snap.details_low, 1);
    assert_eq!(snap.details_msrc_cnt, 1);
    assert_eq!(snap.details_security_cnt, 2);
    assert_eq!(snap.details_active_security_cnt, 1);
    assert_eq!(snap.details_mcsb_cnt, 1);
    assert_eq!(snap.details_azure_policy_cnt, 1);
    assert_eq!(
        snap.severity_by_detail_key
            .get("collected:r-crit")
            .map(String::as_str),
        Some("critical")
    );

    let ordered_ids: Vec<&str> = snap.details.iter().map(|d| d.rule_id.as_str()).collect();
    assert_eq!(
        ordered_ids,
        vec!["r-crit", "r-high-act", "r-med-act", "r-low"]
    );
}

#[test]
fn tokenize_for_similarity_handles_korean_particles_and_dotted_ids() {
    let a =
        document_upload_parser::tokenize_for_similarity("클러스터에서만 ops.scale-in 장애 발생");
    let b = document_upload_parser::tokenize_for_similarity("클러스터 ops.scale-in 장애 발생");
    assert!(a.contains("클러스터"));
    assert!(a.contains("ops.scale-in"));
    let sim = document_upload_parser::jaccard_similarity(&a, &b);
    assert!(
        sim >= 0.99,
        "expected near-identical similarity across Korean particle forms, got {sim}"
    );
}

#[test]
fn parse_rule_catalog_snapshot_tolerates_explicit_null_fields() {
    let raw = r#"{
            "rules": [
                {"id":"r-collected-null","severity":"high","origin":"collected"}
            ],
            "details": {
                "collected:r-collected-null": {
                    "id": "r-collected-null",
                    "rule_id": null,
                    "severity": "high",
                    "origin": "collected",
                    "category": "security",
                    "source": "azure_policy",
                    "resource_type": "azure.storage",
                    "remediates": null,
                    "check_logic_body": null,
                    "remediation_body": null,
                    "explanation": {
                        "title": "Storage HTTPS Only",
                        "description": null,
                        "details": {
                            "title_ko": "스토리지 HTTPS 전용 강제",
                            "description_ko": null,
                            "remediation_action": null,
                            "evaluated_properties": null,
                            "trigger_signals": null
                        }
                    },
                    "applies_to": {"resource_types": null},
                    "remediation": {"template_ref": null},
                    "check_logic": {"kind": null, "reference": null},
                    "provenance": {"source_url": null},
                    "parameters": null
                }
            }
        }"#;
    let snap = parse_rule_catalog_snapshot("fdai|2026-12-04|77".to_string(), raw);
    assert_eq!(snap.rules_total, 1);
    assert_eq!(snap.details_total, 1);
    assert_eq!(snap.details.len(), 1);
    assert_eq!(snap.details[0].rule_id, "r-collected-null");
    assert_eq!(snap.details[0].title_ko, "스토리지 HTTPS 전용 강제");
    assert_eq!(snap.details[0].check_logic_body, "");
}

#[test]
fn reassemble_chunked_rule_list_rows_joins_chunks_and_enforces_limit() {
    let empty: Vec<Vec<Option<String>>> = Vec::new();
    assert_eq!(
        rules_cache::reassemble_chunked_rule_list_rows(&empty, 1024).unwrap(),
        None
    );

    let rows = vec![
        vec![
            Some("fdai".to_string()),
            Some("2026-12-04".to_string()),
            Some("99".to_string()),
            Some("{\"rules\":[],".to_string()),
        ],
        vec![
            Some("fdai".to_string()),
            Some("2026-12-04".to_string()),
            Some("99".to_string()),
            Some("\"details\":{}}".to_string()),
        ],
    ];
    let (ver, joined) = rules_cache::reassemble_chunked_rule_list_rows(&rows, 1024)
        .unwrap()
        .expect("expected joined payload");
    assert_eq!(ver, "fdai|2026-12-04|99");
    assert_eq!(joined, "{\"rules\":[],\"details\":{}}");

    let err = rules_cache::reassemble_chunked_rule_list_rows(&rows, 10)
        .expect_err("expected payload limit enforcement");
    assert_eq!(err, "rule_catalog_payload_exceeds_limit");
}

#[test]
fn blast_radius_meta_node_filter_rejects_resource_type_and_classification_links() {
    assert!(blast_radius::is_blast_radius_meta_node(
        "ResourceType",
        "ResourceType",
        "resource_classified_as"
    ));
    assert!(blast_radius::is_blast_radius_meta_node(
        "Resource",
        "api-gateway",
        "resource_classified_as"
    ));
    assert!(blast_radius::is_blast_radius_meta_node(
        "Resource",
        "ResourceType",
        "contains"
    ));
    assert!(!blast_radius::is_blast_radius_meta_node(
        "Resource",
        "api-gateway",
        "contains"
    ));
    assert!(!blast_radius::is_blast_radius_meta_node(
        "Resource",
        "kubernetes-cluster",
        "depends_on"
    ));
    for link_type in ["authorization_targets", "incident_affects_resource", ""] {
        assert!(
            blast_radius::is_blast_radius_meta_node("Resource", "api-gateway", link_type),
            "{link_type}"
        );
    }
}

#[test]
fn expand_ontology_search_terms_maps_korean_resource_aliases() {
    let k8s = ontology_graph::expand_ontology_search_terms("쿠버네티스");
    assert!(k8s.iter().any(|t| t == "kubernetes"));
    assert!(k8s.iter().any(|t| t == "aks"));

    let kv = ontology_graph::expand_ontology_search_terms("키 볼트");
    assert!(kv.iter().any(|t| t == "keyvault"));

    let rg = ontology_graph::expand_ontology_search_terms("리소스 그룹");
    assert!(rg.iter().any(|t| t == "resource-group"));

    let plain = ontology_graph::expand_ontology_search_terms("apim-fdai");
    assert_eq!(plain, vec!["apim-fdai"]);
}

#[test]
fn ontology_structured_search_tokens_and_redacted_tags_behave_safely() {
    let vm_clause = crate::repos::overview::structured_search_clause("type:vm");
    assert!(vm_clause
        .as_deref()
        .is_some_and(|s| s.contains("virtualmachines") && s.contains("NOT ILIKE '%/extensions%'")));

    let rg_clause = crate::repos::overview::structured_search_clause("rg:rg-bench-cybergym");
    assert!(rg_clause
        .as_deref()
        .is_some_and(|s| s.contains("rg-bench-cybergym")));

    let bad_tag = crate::repos::overview::structured_search_clause("tag:=");
    assert_eq!(bad_tag.as_deref(), Some("(1 = 0)"));

    let redacted = crate::repos::overview::sanitize_resource_tags(&serde_json::json!({
        "env": "benchmark",
        "client_secret": "do-not-leak"
    }));
    assert_eq!(redacted["env"], "benchmark");
    assert_eq!(redacted["client_secret"], "[REDACTED]");
}

#[test]
fn extract_ancestor_candidate_ids_resolves_hierarchy_in_priority_order() {
    let disk = "scope-ddcc51d93c16973d/resource-group/rg-fdai-ci-workers-wus3/providers/microsoft.compute/disks/fdai-ci-worker-docker-99a53e4baf6447f6881disk1_78fd906d8dda4c368f521204377f3d91";
    let disk_anc = ontology_graph::extract_ancestor_candidate_ids(disk);
    assert_eq!(
        disk_anc,
        vec![
            "scope-ddcc51d93c16973d/resource-group/rg-fdai-ci-workers-wus3",
            "scope-ddcc51d93c16973d",
        ]
    );

    let subnet = "scope-abc123/resource-group/rg-net/providers/microsoft.network/virtualnetworks/vnet-main/subnets/snet-app";
    let subnet_anc = ontology_graph::extract_ancestor_candidate_ids(subnet);
    assert_eq!(
            subnet_anc,
            vec![
                "scope-abc123/resource-group/rg-net/providers/microsoft.network/virtualnetworks/vnet-main",
                "scope-abc123/resource-group/rg-net",
                "scope-abc123",
            ]
        );

    assert!(ontology_graph::extract_ancestor_candidate_ids("plain-name").is_empty());
}

#[test]
fn extract_arch_rg_from_item_parses_rg_and_resource_paths() {
    let rg_item = "scope-ddcc51d93c16973d/resource-group/rg-fdai-ci-workers-wus3";
    assert_eq!(
        exemptions_and_gates_p1::extract_arch_rg_from_item(rg_item).as_deref(),
        Some("rg-fdai-ci-workers-wus3")
    );
    assert!(exemptions_and_gates_p1::is_arch_rg_item_only(rg_item));

    let res_item = "/subscriptions/0000/resourceGroups/rg-demo/providers/Microsoft.Compute/virtualMachines/vm-01";
    assert_eq!(
        exemptions_and_gates_p1::extract_arch_rg_from_item(res_item).as_deref(),
        Some("rg-demo")
    );
    assert!(!exemptions_and_gates_p1::is_arch_rg_item_only(res_item));

    assert_eq!(
        exemptions_and_gates_p1::extract_arch_rg_from_item("rg:rg-ops").as_deref(),
        Some("rg-ops")
    );
    assert!(exemptions_and_gates_p1::is_arch_rg_item_only("rg:rg-ops"));
    assert_eq!(
        exemptions_and_gates_p1::extract_arch_rg_from_item("vm-plain"),
        None
    );
}

#[test]
fn trust_routing_window_clause_resolves_supported_intervals() {
    assert_eq!(
        trust_routing::trust_routing_window_clause(None),
        ("all", "")
    );
    assert_eq!(
        trust_routing::trust_routing_window_clause(Some("all")),
        ("all", "")
    );
    assert_eq!(
        trust_routing::trust_routing_window_clause(Some("24h")),
        ("24h", " AND created_at >= now() - INTERVAL '24 hours'")
    );
    assert_eq!(
        trust_routing::trust_routing_window_clause(Some("7d")),
        ("7d", " AND created_at >= now() - INTERVAL '7 days'")
    );
    assert_eq!(
        trust_routing::trust_routing_window_clause(Some("30d")),
        ("30d", " AND created_at >= now() - INTERVAL '30 days'")
    );
    assert_eq!(
        trust_routing::trust_routing_window_clause(Some("invalid")),
        ("all", "")
    );
}

#[test]
fn ontology_resource_priority_orders_workloads_network_ancillary_and_rbac() {
    // Tier 0: core workloads, data, AI, gateways
    for rt in [
        "compute.vm",
        "kubernetes-cluster",
        "kubernetes-node-pool",
        "postgresql-server",
        "secret-store",
        "api-gateway",
        "llm-endpoint",
        "object-storage",
        "Microsoft.Compute/virtualMachines",
    ] {
        assert_eq!(
            ontology_graph::ontology_resource_priority_rank(rt, false),
            0,
            "expected tier 0 for {rt}"
        );
    }

    // Tier 1: core network, security boundaries, observability
    for rt in [
        "network.vnet",
        "network.subnet",
        "network.nsg",
        "network.private-endpoint",
        "log-workspace",
        "application-insights",
    ] {
        assert_eq!(
            ontology_graph::ontology_resource_priority_rank(rt, false),
            1,
            "expected tier 1 for {rt}"
        );
    }

    // Tier 2: hierarchy & identity (non-subscription center) + unknown types
    for rt in [
        "resource-group",
        "subscription",
        "managed-identity",
        "managed-certificate",
        "custom.unclassified-resource",
    ] {
        assert_eq!(
            ontology_graph::ontology_resource_priority_rank(rt, false),
            2,
            "expected tier 2 for {rt}"
        );
    }

    // Tier 3: ancillary resources (disks, NICs, public IPs, extensions, DNS links)
    for rt in [
        "disk",
        "network.interface",
        "network.public-ip",
        "network.private-dns-zone-link",
        "compute.vm-extension",
        "Microsoft.Compute/disks",
        "Microsoft.Compute/virtualMachines/extensions",
    ] {
        assert_eq!(
            ontology_graph::ontology_resource_priority_rank(rt, false),
            3,
            "expected tier 3 for {rt}"
        );
    }

    // Tier 4: RBAC, resource change & delta noise
    for rt in [
        "authorization.role-assignment",
        "roleassignment",
        "arm.resourcechange.update",
        "inventory.delta",
    ] {
        assert_eq!(
            ontology_graph::ontology_resource_priority_rank(rt, false),
            4,
            "expected tier 4 for {rt}"
        );
    }

    // Subscription-centered view promotes resource-group to tier 0
    assert_eq!(
        ontology_graph::ontology_resource_priority_rank("resource-group", true),
        0
    );
    assert!(
        ontology_graph::ontology_resource_priority_rank("resource-group", true)
            < ontology_graph::ontology_resource_priority_rank("authorization.role-assignment", true)
    );

    // SQL CASE helper embeds all tiers and promotes resource-group when center_is_subscription=true
    let sql_default = ontology_graph::sql_ontology_resource_priority_case("r.rtype", false);
    assert!(sql_default.contains("'compute.vm'"));
    assert!(sql_default.contains("'kubernetes-cluster'"));
    assert!(sql_default.contains("'postgresql-server'"));
    assert!(sql_default.contains("'network.vnet'"));
    assert!(sql_default.contains("'network.nsg'"));
    assert!(sql_default.contains("'managed-identity'"));
    assert!(sql_default.contains("'disk'"));
    assert!(sql_default.contains("'network.interface'"));
    assert!(sql_default.contains("'network.public-ip'"));
    assert!(sql_default.contains("'authorization.role-assignment'"));
    assert!(sql_default.contains("'inventory.delta'"));
    assert!(sql_default.contains("arm.resourcechange.%"));
    assert!(sql_default.contains("~ '(microsoft\\.compute/disks|networkinterfaces|publicipaddresses|virtualnetworklinks|privatednszonegroups|virtualmachines/extensions)' THEN 3"));
    assert!(sql_default.contains("~ '(virtualmachines|managedclusters|storageaccounts|keyvault|dbforpostgresql|sql|cosmos|redis|applicationgateways|apimanagement|frontdoor)' THEN 0"));
    assert!(sql_default.contains("~ '(virtualnetworks|subnets|networksecuritygroups|firewallpolicies|natgateways|bastionhosts|privateendpoints|routetables|dnszones|privatednszones|operationalinsights|insights/components|metricalerts|actiongroups|datacollectionrules)' THEN 1"));
    assert!(!sql_default.contains("WHEN lower(COALESCE(r.rtype, '')) IN ('resource-group', 'resourcegroup') OR lower(COALESCE(r.rtype, '')) LIKE '%/resourcegroups' THEN 0"));

    let sql_sub = ontology_graph::sql_ontology_resource_priority_case("r.rtype", true);
    assert!(sql_sub.contains("WHEN lower(COALESCE(r.rtype, '')) IN ('resource-group', 'resourcegroup') OR lower(COALESCE(r.rtype, '')) LIKE '%/resourcegroups' THEN 0"));
}

#[test]
fn a_rule_that_fdai_cannot_evaluate_is_neither_mandatory_nor_active() {
    let rule = |id: &str, severity: &str, origin: &str, kind: &str| {
        serde_json::json!({"id": id, "severity": severity, "origin": origin, "check_logic": {"kind": kind}})
    };
    let rules = [
        rule("rego-high", "high", "active", "rego"),
        rule("rego-low", "low", "collected", "rego"),
        rule("azure-high", "high", "collected", "expression"),
        rule("azure-medium", "medium", "collected", "expression"),
        // Forseti loads only `rego` rules, so any other kind is reference only.
        rule("other-kind", "high", "active", "rust_cross_plane_ontology"),
    ];
    let details: serde_json::Map<String, Value> = rules
        .iter()
        .map(|r| (format!("{}:{}", r["origin"].as_str().unwrap(), r["id"].as_str().unwrap()), r.clone()))
        .collect();
    let raw = serde_json::json!({"rules": rules, "details": details}).to_string();
    let snap = parse_rule_catalog_snapshot("fdai|evaluator|1".to_string(), &raw);
    assert_eq!((snap.rules_total, snap.rules_mandatory, snap.rules_active), (5, 1, 1));
    assert_eq!((snap.details_mandatory, snap.details_non_mandatory_active), (1, 0));

    let activation = |id: &str, stored: Option<bool>| {
        let detail = snap.details.iter().find(|d| d.rule_id == id).unwrap();
        let state = detail.activation(stored);
        (state.mandatory, state.enabled, state.mode)
    };
    assert_eq!(activation("rego-high", None), (true, true, "Enforce"));
    assert_eq!(activation("rego-high", Some(false)), (true, false, "Disabled"));
    assert_eq!(activation("rego-low", None), (false, false, "Disabled"));
    assert_eq!(activation("rego-low", Some(true)), (false, true, "Shadow"));
    // A stored setting from before cannot turn on a rule that nothing evaluates.
    assert_eq!(activation("azure-high", None), (false, false, "Disabled"));
    assert_eq!(activation("azure-medium", Some(true)), (false, false, "Disabled"));
    assert_eq!(activation("other-kind", Some(true)), (false, false, "Disabled"));
}

#[test]
fn a_rule_says_what_it_cannot_do() {
    let rule = |id: &str, kind: &str, action: &str, resource_type: &str| {
        serde_json::json!({"id": id, "origin": "active", "severity": "high", "check_logic": {"kind": kind},
            "remediates": action, "resource_type": resource_type,
            "parameters": {"tag_name": "owner", "tag_value": "platform"}})
    };
    let rules = [
        rule("storage-tag", "rego", "remediate.tag-add", "object-storage"),
        rule("vault-key", "rego", "remediate.rotate-secret", "secret-store"),
        rule("ops.change-summary", "rego", "tool.generate-iac-pr", "inventory.delta"),
        rule("azure-policy", "expression", "remediate.unknown", "object-storage"),
        rule("other-kind", "rust_cross_plane_ontology", "remediate.unknown", "object-storage"),
    ];
    let details: serde_json::Map<String, Value> =
        rules.iter().map(|r| (r["id"].as_str().unwrap().to_string(), r.clone())).collect();
    let raw = serde_json::json!({"rules": rules, "details": details}).to_string();
    let snap = parse_rule_catalog_snapshot("fdai|limits|1".to_string(), &raw);
    let limits = |id: &str| {
        let detail = snap.details.iter().find(|d| d.rule_id == id).unwrap();
        (detail.detect_only(), detail.input_not_collected())
    };
    assert_eq!(limits("storage-tag"), (false, false));
    assert_eq!(limits("vault-key"), (true, false));
    assert_eq!(limits("ops.change-summary"), (true, true));
    // The Console already says that nothing evaluates this one.
    assert_eq!(limits("azure-policy"), (false, false));
    let reason = |id: &str| {
        rules_evaluation::catalog_rule_not_evaluated_reason_ko(snap.details.iter().find(|d| d.rule_id == id).unwrap())
    };
    assert!(reason("azure-policy").contains("Azure Policy"));
    // Azure Policy cannot evaluate this one either.
    assert!(!reason("other-kind").contains("Azure Policy"));
    // No agent proposes a change for a rule of the subscription shield.
    let shield = load_subscription_security_operational_rules();
    assert!(!shield.is_empty());
    for summary_only in [true, false] {
        for on in [true, false] {
            let shown = render_subscription_shield_rule_json(&shield[0], summary_only, on, None);
            assert_eq!(shown["detect_only"], true);
            assert_eq!((&shown["enabled"], &shown["can_deactivate"]), (&json!(on), &json!(true)));
        }
    }
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn saved_exemptions_say_whether_they_are_in_force() {
    let graph = crate::repos::test_graph::TestGraph::create("exemptions", &[], &[]).await;
    graph
        .run(
            "CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz DEFAULT now()); \
             INSERT INTO state_kv SELECT 'operator-state:governance:exemption:' || id, value FROM (VALUES \
               ('a-expired', '{\"exemption\": {\"exemption_id\": \"a-expired\", \"expires_at_ms\": 1000}}'::jsonb), \
               ('b-revoked', '{\"exemption_id\": \"b-revoked\", \"status\": \"revoked\"}'), \
               ('c-active', '{\"exemption\": {\"exemption_id\": \"c-active\", \"expires_at_ms\": 99999999999999}}'), \
               ('d-broken', '{\"exemption\": {\"expires_at_ms\": \"soon\"}}')) AS v(id, value)",
        )
        .await;
    let listed = list_governance_exemptions(&graph.db).await;
    graph.remove().await;
    assert_eq!(listed["count"], 4);
    assert_eq!(listed["active_count"], 1);
    let states: Vec<&str> =
        listed["exemptions"].as_array().unwrap().iter().filter_map(|e| e["status"].as_str()).collect();
    assert_eq!(states, ["active", "expired", "revoked", "expired"]);
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn nobody_promotes_a_candidate_that_they_registered() {
    let graph = crate::repos::test_graph::TestGraph::create("promotions", &[], &[]).await;
    graph
        .run(
            "CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz DEFAULT now()); \
             INSERT INTO state_kv VALUES ('operator-state:governance:rule-candidate:rc-from-before', \
               '{\"status\": \"shadow_active\"}')",
        )
        .await;
    let db = graph.writable();
    let candidate: CandidateRuleCreateReq = serde_json::from_value(serde_json::json!({
        "candidate_id": "rc-one", "episode_id": "ep-1", "invariant_id": "INV-01",
        "structural_pattern": "invariant=INV-01", "backtest_samples": 52,
        "backtest_precision_bps": 9800, "backtest_false_positive_bps": 20,
        "eligible_for_shadow_promotion": true, "reason_ko": "backtest passed"
    }))
    .unwrap();
    let saved = register_candidate_rule(&db, &candidate, "person-a", "r-1").await.unwrap();
    assert_eq!(saved["candidate"]["proposed_by"], "person-a");

    let request = |mode: &str| -> CandidateRulePromoteReq {
        serde_json::from_value(serde_json::json!({ "target_mode": mode, "shadow_verified": true })).unwrap()
    };
    for mode in ["shadow", "enforce"] {
        let own = promote_candidate_rule(&db, "rc-one", &request(mode), "Person-A", "p-own").await;
        assert_eq!(own.unwrap_err().0, 403, "{mode}");
        let key = format!("p-{mode}");
        let done = promote_candidate_rule(&db, "rc-one", &request(mode), "person-b", &key).await.unwrap();
        assert_eq!(done["record"]["approved_by"], "person-b");
        assert_eq!(done["record"]["proposed_by"], "person-a");
    }
    let old = promote_candidate_rule(&db, "rc-from-before", &request("enforce"), "person-b", "p-old").await;
    assert_eq!(old.unwrap_err().1["code"], "candidate_proposer_unknown");
    graph.remove().await;
}

#[test]
fn a_wara_item_keeps_the_impact_of_its_source() {
    let raw = serde_json::json!([
        {"id":"w-high","area":"azure-resources.aad.domainservices","wara":{"impact":"High"}},
        {"id":"w-low","area":"azure-waf.reliability","wara":{"impact":"Low"}},
        {"id":"own","severity":"critical","wara":{"impact":"Low"}},
        {"id":"none"}
    ]);
    let parsed = parse_framework_controls_json("v1".to_string(), &raw.to_string());
    let shown: Vec<_> = parsed.controls.iter().map(|c| c.severity.as_str()).collect();
    // The last one has no severity in its source, so nothing is made up.
    assert_eq!(shown, ["high", "low", "critical", ""]);
    assert_eq!(parsed.controls[0].area, "azure-resources.aad.domainservices");
}
