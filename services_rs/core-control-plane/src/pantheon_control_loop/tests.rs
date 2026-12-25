
use super::part2_forseti_evaluate_with_opa::read_rule_activation_overrides;
use super::*;
use tokio::io::AsyncReadExt;
use tokio::net::{TcpListener, TcpStream};

async fn reply_pg(
    socket: &mut TcpStream,
    tag: u8,
    payload: &[u8],
) -> std::io::Result<()> {
    socket.write_u8(tag).await?;
    socket.write_u32((payload.len() + 4) as u32).await?;
    socket.write_all(payload).await
}

async fn script_pg_queries(
    listener: TcpListener,
    queries: &[(&str, Option<&[&str]>)],
) -> std::io::Result<()> {
    let (mut socket, _) = listener.accept().await?;
    let len = socket.read_u32().await? as usize;
    socket.read_exact(&mut vec![0; len - 4]).await?;
    reply_pg(&mut socket, b'R', &0_i32.to_be_bytes()).await?;
    reply_pg(&mut socket, b'Z', b"I").await?;
    for (query, row) in queries.iter().copied() {
        assert_eq!(socket.read_u8().await?, b'Q');
        let len = socket.read_u32().await? as usize;
        let mut sql = vec![0; len - 4];
        socket.read_exact(&mut sql).await?;
        assert!(String::from_utf8_lossy(&sql).contains(query));
        if let Some(row) = row {
            if !row.is_empty() {
                let mut data = (row.len() as u16).to_be_bytes().to_vec();
                for cell in row {
                    data.extend_from_slice(&(cell.len() as u32).to_be_bytes());
                    data.extend_from_slice(cell.as_bytes());
                }
                reply_pg(&mut socket, b'D', &data).await?;
            }
            reply_pg(&mut socket, b'C', b"SELECT 0\0").await?;
        } else {
            reply_pg(&mut socket, b'E', b"SERROR\0C42501\0Mtest query rejected\0\0").await?;
        }
        reply_pg(&mut socket, b'Z', b"I").await?;
    }
    Ok(())
}

#[tokio::test]
async fn rule_activation_read_failure_abstains_instead_of_evaluating_catalog_defaults()
-> Result<(), Box<dyn std::error::Error>> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let dsn = format!("postgres://test@{}/test?sslmode=disable", listener.local_addr()?);
    let (result, server) = tokio::time::timeout(
        Duration::from_secs(3),
        async {
            tokio::join!(
                forseti_evaluate_with_opa(
                    &dsn,
                    Some(Path::new("unused-opa")),
                    Path::new(env!("CARGO_MANIFEST_DIR")),
                    None,
                    "2026-01-01T00:00:00Z",
                ),
                script_pg_queries(
                    listener,
                    &[("operator-state:governance:rule-activation", None)],
                ),
            )
        },
    )
    .await?;
    server?;
    assert_eq!(result.err().as_deref(), Some("rule_activation_overrides_read_failed"));
    Ok(())
}

#[tokio::test]
async fn incident_projection_read_failure_does_not_produce_incident_envelopes()
-> Result<(), Box<dyn std::error::Error>> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let dsn = format!("postgres://test@{}/test?sslmode=disable", listener.local_addr()?);
    let finding = ["fixture-rule", "scope-fixture/vm", "medium", "open", "", "", "", "", ""];
    let queries = [
        ("FROM ontology_finding", Some(finding.as_slice())),
        ("FROM operator_incident_projection", None),
    ];
    let (result, server) = tokio::time::timeout(
        Duration::from_secs(3),
        async {
            tokio::join!(
                canonical_incident_projection::build_canonical_incident_envelopes_from_db(
                    &dsn,
                    "2026-01-01T00:00:00Z",
                ),
                script_pg_queries(listener, &queries),
            )
        },
    )
    .await?;
    server?;
    assert_eq!(
        result.err().as_deref(),
        Some("canonical_incident_projection_read_failed")
    );
    Ok(())
}

#[tokio::test]
async fn saga_reuses_the_recorded_incident_receipt_on_replay()
-> Result<(), Box<dyn std::error::Error>> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let dsn = format!("postgres://test@{}/test?sslmode=disable", listener.local_addr()?);
    let envelope = PantheonEnvelope {
        event_id: deterministic_uuid_v4("fixture-incident-replay"),
        correlation_id: String::from("fixture-correlation"),
        idempotency_key: String::from("fixture-idempotency"),
        topic: String::from(TOPIC_OBJECT_VERDICT),
        publisher: String::from(PantheonAgent::Forseti.as_str()),
        emitted_at: String::from("2026-01-01T00:00:00Z"),
        payload: json!({"action_kind": "incident.open"}),
    };
    let receipt = ["12", "recorded-entry-hash", "true"];
    let queries = [
        ("BEGIN", Some(&[][..])),
        ("pg_advisory_xact_lock", Some(&[][..])),
        ("FROM audit_log WHERE event_id", Some(receipt.as_slice())),
        ("COMMIT", Some(&[][..])),
    ];
    let (result, server) = tokio::time::timeout(Duration::from_secs(3), async {
        tokio::join!(
            saga_append_audit_entry(&dsn, &envelope),
            script_pg_queries(listener, &queries),
        )
    }).await?;
    server?;
    assert_eq!(result?, Some((12, String::from("recorded-entry-hash"), false)));
    Ok(())
}

#[tokio::test]
async fn canonical_incident_exact_projection_ignores_roster_recency()
-> Result<(), Box<dyn std::error::Error>> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let dsn = format!("postgres://test@{}/test?sslmode=disable", listener.local_addr()?);
    let finding = ["fixture-rule", "scope-fixture/vm", "medium", "open", "", "", "", "", ""];
    let (correlation, id, number) =
        canonical_incident_projection::canonical_incident_identity("fixture-rule", "scope-fixture");
    let exact_lookup = format!("AND correlation_id IN ('{correlation}')");
    let existing = [correlation.as_str(), "open", id.as_str(), number.as_str(), "fixture-rule", "scope-fixture"];
    let queries = [
        ("FROM ontology_finding", Some(finding.as_slice())),
        (exact_lookup.as_str(), Some(existing.as_slice())),
        ("operator-projection:operations:scope.effective", Some(&[][..])),
    ];
    let (result, server) = tokio::time::timeout(Duration::from_secs(3), async {
        tokio::join!(
            canonical_incident_projection::build_canonical_incident_envelopes_from_db(
                &dsn, "2026-01-01T00:00:00Z",
            ),
            script_pg_queries(listener, &queries),
        )
    }).await?;
    server?;
    assert!(result?.is_empty(), "existing open incident must not be re-created");
    Ok(())
}

#[tokio::test]
async fn rule_activation_and_finding_reconciliation_follow_persisted_state()
-> Result<(), Box<dyn std::error::Error>> {
    let Some(opa) = resolve_opa_binary() else {
        return Ok(());
    };
    let policies = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../policies");
    let resource_id = "scope-test/resource-group/rg-1/vm-1";
    let filter = BTreeSet::from([String::from(resource_id)]);
    let resource = json!({"name":"vm-1", "type":"compute.vm", "properties":{"tags":{}}}).to_string();
    let finding_id = "00000000-0000-0000-0000-000000000001";
    for (enabled, already_open, cross_producer_open, severity, rejection) in [
        (true, false, false, "medium", None),
        (true, true, false, "high", None),
        (true, false, true, "high", None),
        (false, false, false, "medium", None),
        (
            true,
            false,
            false,
            "medium",
            Some(("INSERT INTO ontology_finding", "finding_insert_failed")),
        ),
        (
            true,
            false,
            false,
            "high",
            Some(("fdai_operational_alerts", "finding_console_alert_write_failed")),
        ),
        (
            true,
            false,
            false,
            "high",
            Some(("COMMIT", "finding_reconciliation_commit_failed")),
        ),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?;
        let dsn = format!("postgres://test@{addr}/test?sslmode=disable");
        let version = format!("finding-reconcile-{addr}-{enabled}-{already_open}-{severity}");
        let catalog_version = [version.as_str(), "1", "1"];
        let rules = json!([{
            "id": "test-rego", "resource_type": "compute.vm", "severity": severity, "origin": "active",
            "check_logic": {"kind": "rego", "reference": "policies/compute/vm_environment_tag_required.rego"}
        }]).to_string();
        let catalog = [version.as_str(), "1", "1", &rules];
        let ontology_row = [resource_id, &resource];
        let existing = [finding_id, "test-rego", resource_id];
        let inserted = [finding_id];
        let activation = json!({"enabled": enabled}).to_string();
        let activation_row = [
            "operator-state:governance:rule-activation:test-rego",
            &activation,
        ];
        let mut queries: Vec<(&str, Option<&[&str]>)> = vec![
            ("rule-activation:", Some(&activation_row)),
            ("current_database()", Some(&catalog_version)),
            ("value->'rules'", Some(&catalog)),
            ("FROM ontology_resource", Some(&ontology_row)),
            ("pg_advisory_xact_lock", Some(&[])),
            ("FROM ontology_finding", Some(if already_open { &existing } else { &[] })),
        ];
        if enabled && !already_open {
            if cross_producer_open {
                queries.push(("AND NOT EXISTS (SELECT 1 FROM ontology_finding", Some(&[])));
                queries.push(("SELECT 1 FROM ontology_finding", Some(&["1"])));
            } else {
                queries.push(("INSERT INTO ontology_finding", Some(&inserted)));
            }
            if severity == "high" && !cross_producer_open {
                queries.push(("fdai_operational_alerts", Some(&[])));
            }
        }
        queries.extend([("COMMIT", Some(&[][..])), ("observation-campaign:source:rules", Some(&[][..]))]);
        if let Some((rejected, _)) = rejection {
            let index = queries.iter().position(|(query, _)| *query == rejected).unwrap();
            queries[index].1 = None;
            queries.truncate(index + 1);
        }
        let (result, server) = tokio::time::timeout(Duration::from_secs(8), async {
            tokio::join!(
                forseti_evaluate_with_opa(&dsn, Some(&opa), &policies, Some(&filter), "2026-01-01T00:00:00Z"),
                script_pg_queries(listener, &queries),
            )
        }).await?;
        server?;
        if let Some((_, expected)) = rejection {
            assert_eq!(result.err().as_deref(), Some(expected));
        } else {
            let report = result?;
            assert_eq!(report.open_findings, usize::from(enabled));
            assert_eq!(
                report.newly_opened,
                usize::from(enabled && !already_open && !cross_producer_open)
            );
        }
    }
    Ok(())
}

#[test]
fn individual_rule_toggles_override_bulk_regardless_of_read_order() -> Result<(), String> {
    let rows = [
        vec![
            Some(String::from("operator-state:governance:rule-activation:rule-a")),
            Some(json!({"enabled": false}).to_string()),
        ],
        vec![
            Some(String::from("operator-state:governance:rule-activation:rule-b")),
            Some(json!({"enabled": true}).to_string()),
        ],
        vec![
            Some(String::from(RULE_ACTIVATIONS_KV_KEY)),
            Some(json!({"activations": {
                "rule-a": {"enabled": true},
                "rule-b": {"enabled": true, "mode": "Disabled"},
                "rule-c": {"enabled": true, "mode": "Disabled"}
            }}).to_string()),
        ],
    ];
    let toggles = read_rule_activation_overrides(&rows)?;
    assert_eq!(
        toggles,
        BTreeMap::from([
            (String::from("rule-a"), false),
            (String::from("rule-b"), true),
            (String::from("rule-c"), false),
        ])
    );
    Ok(())
}

#[test]
fn incomplete_rule_toggles_are_not_treated_as_catalog_defaults() {
    let malformed = vec![
        Some(String::from(RULE_ACTIVATIONS_KV_KEY)),
        Some(json!({"activations": {"rule-a": {"enabled": "false"}}}).to_string()),
    ];
    assert!(read_rule_activation_overrides(&[malformed]).is_err());
    let rows: Vec<_> = (0..5_001)
        .map(|index| {
            vec![
                Some(format!("operator-state:governance:rule-activation:rule-{index}")),
                Some(json!({"enabled": false}).to_string()),
            ]
        })
        .collect();
    assert!(read_rule_activation_overrides(&rows[..5_000]).is_ok());
    assert!(read_rule_activation_overrides(&rows).is_err());
}

#[test]
fn single_writer_topic_ownership_is_strictly_enforced() {
    assert!(assert_can_publish(PantheonAgent::Huginn, TOPIC_OBJECT_CHANGE).is_ok());
    assert!(assert_can_publish(PantheonAgent::Forseti, TOPIC_OBJECT_VERDICT).is_ok());
    assert!(assert_can_publish(PantheonAgent::Saga, TOPIC_OBJECT_AUDIT).is_ok());
    // Cross-agent topic writes MUST fail closed
    assert!(assert_can_publish(PantheonAgent::Forseti, TOPIC_OBJECT_AUDIT).is_err());
    assert!(assert_can_publish(PantheonAgent::Huginn, TOPIC_OBJECT_VERDICT).is_err());
    assert!(assert_can_publish(PantheonAgent::Saga, TOPIC_OBJECT_CHANGE).is_err());
}

#[test]
fn forseti_hot_verdict_is_subtractive_and_preserves_no_authority() {
    let (route_auto, bind_auto, adj_auto) =
        evaluate_forseti_verdict_hot("rule-a", "res-1", "auto", 0, 0.32, 11);
    assert!(matches!(route_auto.as_str(), "hil" | "abstain"));
    assert!(adj_auto.downgraded);
    assert!(!bind_auto.execution_authority);
    assert!(!bind_auto.phenomenal_consciousness_proven);

    let (route_deny, _, adj_deny) =
        evaluate_forseti_verdict_hot("rule-b", "res-2", "deny", 4, 0.05, 12);
    assert_eq!(route_deny, "deny");
    assert!(!adj_deny.downgraded);
}

#[test]
fn policy_ref_mapping_and_rego_projection_preserve_honest_observed_set() {
    assert_eq!(
        policy_ref_to_package_key("policies/compute/vm_environment_tag_required.rego"),
        Some((
            String::from("compute"),
            String::from("vm_environment_tag_required")
        ))
    );
    let vm_env = json!({
        "id": "scope-1/resource-group/rg-1/vm-1",
        "name": "vm-1",
        "type": "compute.vm",
        "properties": {
            "tags": { "owner": "sre" },
            "identity_type": "SystemAssigned",
            "properties": {}
        }
    });
    let proj = project_resource_for_rego("scope-1/resource-group/rg-1/vm-1", &vm_env)
        .expect("vm projection");
    assert!(proj.observed_props.contains("tags"));
    assert!(proj.observed_props.contains("identity_type"));
    assert!(!proj.observed_props.contains("diagnostic_settings"));
    assert_eq!(
        proj.rego_input["resource"]["props"]["identity_type"],
        "SystemAssigned"
    );

    let kv_with_diag = json!({
        "id": "scope-1/resource-group/rg-1/kv-1",
        "name": "kv-1",
        "type": "secret-store",
        "properties": {
            "tags": {},
            "diagnostic_settings": [
                { "name": "audit-to-law", "workspaceId": "/subscriptions/sub-1/resourceGroups/rg-sec/providers/Microsoft.OperationalInsights/workspaces/law-1" }
            ],
            "properties": {}
        }
    });
    let kv_proj = project_resource_for_rego("scope-1/resource-group/rg-1/kv-1", &kv_with_diag)
        .expect("kv projection");
    assert!(kv_proj.observed_props.contains("diagnostic_settings"));
}

#[tokio::test]
async fn opa_batch_eval_executes_real_rego_policies_when_opa_installed() {
    let Some(opa) = resolve_opa_binary() else {
        return;
    };
    let policies_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .map(|r| r.join("policies"))
        .unwrap_or_else(|| PathBuf::from("policies"));
    if !policies_dir.is_dir() {
        return;
    }
    let vm_missing_tag = project_resource_for_rego(
        "scope-test/resource-group/rg-1/vm-1",
        &json!({
            "name": "vm-1",
            "type": "compute.vm",
            "properties": { "tags": {} }
        }),
    )
    .expect("proj");
    let results = run_opa_batch_eval(&opa, &policies_dir, &[vm_missing_tag])
        .await
        .expect("opa batch eval");
    assert_eq!(results.len(), 1);
    assert_eq!(
        results[0]["compute"]["vm_environment_tag_required"]["deny"],
        Value::Bool(true)
    );
    assert_eq!(
        results[0]["compute"]["vm_environment_tag_required"]["deny_reason"],
        Value::String(String::from("missing_required_tag:environment"))
    );
}

#[test]
fn parse_rego_rules_from_rules_json_extracts_only_rego_rules() {
    let raw = r#"[
        {"id":"r-rego","resource_type":"Compute.VM","severity":"High","category":"governance","title_ko":"VM 태그 필수","origin":"active","check_logic":{"kind":"rego","reference":"policies/compute/vm_environment_tag_required.rego"}},
        {"id":"r-arg","resource_type":"compute.vm","severity":"critical","category":"security","title":"ARG query","origin":"collected","check_logic":{"kind":"arg","reference":"queries/vm.kql"}}
    ]"#;
    let rows = parse_rego_rules_from_rules_json(raw);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, "r-rego");
    assert_eq!(rows[0].resource_type, "compute.vm");
    assert_eq!(rows[0].title, "VM 태그 필수");
    assert_eq!(
        rows[0].pkg_key,
        (
            String::from("compute"),
            String::from("vm_environment_tag_required")
        )
    );
}

#[test]
fn canonical_incident_plan_correlates_ranks_caps_and_never_fabricates() {
    use canonical_incident_projection::*;

    let empty = build_canonical_incident_plan(&[], &[], &BTreeMap::new(), 25);
    assert!(empty.to_open.is_empty());
    assert!(empty.to_resolve.is_empty());

    let sub_id = "00000000-0000-0000-0000-000000000101";
    let scope_key = scope_hash_for_subscription(sub_id);
    let mut scope_map = BTreeMap::new();
    scope_map.insert(scope_key.clone(), sub_id.to_string());

    let findings = vec![
        // Low-only hygiene findings MUST NOT fabricate incidents.
        ObservedFindingInput {
            rule_id: String::from("resource-group.owner-tag.required"),
            resource_ref: format!("{scope_key}/resource-group/rg-a"),
            severity: String::from("low"),
            state: String::from("open"),
            evaluator: String::from("fdai.pantheon.forseti.t0_opa"),
            category: String::from("config_drift"),
            title: String::from("Owner tag required"),
            observation: String::from("missing_required_tag:owner"),
            detected_at: String::from("2026-12-16T05:00:00Z"),
        },
        // Raw Azure Policy high finding (2 affected resources)
        ObservedFindingInput {
            rule_id: String::from("azure-policy.11111111-2222-3333-4444-555555555555"),
            resource_ref: format!("{scope_key}/resource-group/rg-a/providers/microsoft.web/sites/app-1"),
            severity: String::from("high"),
            state: String::from("open"),
            evaluator: String::from("fdai.delivery.azure_inventory_observer"),
            category: String::from("security"),
            title: String::new(),
            observation: String::from("Azure Policy NonCompliant: 11111111"),
            detected_at: String::from("2026-12-16T05:01:00Z"),
        },
        ObservedFindingInput {
            rule_id: String::from("azure-policy.11111111-2222-3333-4444-555555555555"),
            resource_ref: format!("{scope_key}/resource-group/rg-a/providers/microsoft.web/sites/app-2"),
            severity: String::from("high"),
            state: String::from("open"),
            evaluator: String::from("fdai.delivery.azure_inventory_observer"),
            category: String::from("security"),
            title: String::new(),
            observation: String::from("Azure Policy NonCompliant: 11111111"),
            detected_at: String::from("2026-12-16T05:02:00Z"),
        },
        // Forseti T0 OPA high finding should rank ahead of raw azure-policy UUID at same severity
        ObservedFindingInput {
            rule_id: String::from("network.nsg.open-ssh-blocked"),
            resource_ref: format!("{scope_key}/resource-group/rg-a/providers/microsoft.network/networksecuritygroups/nsg-prod"),
            severity: String::from("high"),
            state: String::from("open"),
            evaluator: String::from("fdai.pantheon.forseti.t0_opa"),
            category: String::from("security"),
            title: String::from("Block unrestricted SSH on NSG"),
            observation: String::from("Port 22 open to 0.0.0.0/0"),
            detected_at: String::from("2026-12-16T05:03:00Z"),
        },
    ];

    let plan = build_canonical_incident_plan(&findings, &[], &scope_map, 25);
    assert_eq!(plan.to_open.len(), 2);
    assert_eq!(plan.to_open[0].rule_id, "network.nsg.open-ssh-blocked");
    assert_eq!(plan.to_open[0].subscription, sub_id);
    assert_eq!(plan.to_open[0].affected_resource_count, 1);
    assert_eq!(plan.to_open[0].actor, "Forseti");
    assert_eq!(plan.to_open[1].rule_id, "azure-policy.11111111-2222-3333-4444-555555555555");
    assert_eq!(plan.to_open[1].affected_resource_count, 2);
    assert_eq!(plan.to_open[1].actor, "Heimdall");

    // Envelope matches PostgreSQL trigger 0008/0012/0071 contract
    let env = build_incident_open_envelope(&plan.to_open[0], "2026-12-16T05:10:00Z");
    assert_eq!(env.publisher, PantheonAgent::Forseti.as_str());
    assert_eq!(env.topic, TOPIC_OBJECT_VERDICT);
    assert_eq!(env.payload["kind"], "incident.open");
    assert_eq!(env.payload["action_kind"], "incident.open");
    assert!(!env.payload["incident_id"].as_str().unwrap_or("").is_empty());
    assert!(env.payload["incident_number"].as_str().unwrap_or("").starts_with("INC-"));
    assert_eq!(env.payload["state"], "open");
    assert_eq!(env.payload["severity"], "high");
    assert_eq!(env.payload["vertical"], "change_safety");
    assert_eq!(env.payload["subscription"], sub_id);
    assert_eq!(env.payload["execution_authority"], Value::Bool(false));

    // Idempotency: already-open canonical projection is skipped
    let existing = vec![ExistingCanonicalProjection {
        correlation_id: plan.to_open[0].correlation_id.clone(),
        projected_state: String::from("open"),
        canonical_incident_id: plan.to_open[0].incident_id.clone(),
        canonical_incident_number: plan.to_open[0].incident_number.clone(),
        rule_id: plan.to_open[0].rule_id.clone(),
        scope_key: scope_key.clone(),
    }];
    let second_plan = build_canonical_incident_plan(&findings, &existing, &scope_map, 25);
    assert_eq!(second_plan.to_open.len(), 1);
    assert_eq!(second_plan.to_open[0].rule_id, "azure-policy.11111111-2222-3333-4444-555555555555");
    assert!(second_plan.to_resolve.is_empty());

    // Evidence-governed resolution: missing findings do NOT auto-resolve; explicit resolved finding DOES
    let unobserved_plan = build_canonical_incident_plan(&[], &existing, &scope_map, 25);
    assert!(unobserved_plan.to_resolve.is_empty());

    let resolved_findings = vec![ObservedFindingInput {
        rule_id: String::from("network.nsg.open-ssh-blocked"),
        resource_ref: format!("{scope_key}/resource-group/rg-a/providers/microsoft.network/networksecuritygroups/nsg-prod"),
        severity: String::from("high"),
        state: String::from("resolved"),
        evaluator: String::from("fdai.pantheon.forseti.t0_opa"),
        category: String::from("security"),
        title: String::from("Block unrestricted SSH on NSG"),
        observation: String::from("Compliant"),
        detected_at: String::from("2026-12-16T05:20:00Z"),
    }];
    let resolve_plan = build_canonical_incident_plan(&resolved_findings, &existing, &scope_map, 25);
    assert!(resolve_plan.to_open.is_empty());
    assert_eq!(resolve_plan.to_resolve.len(), 1);
    let res_env = build_incident_resolve_envelope(&resolve_plan.to_resolve[0], "2026-12-16T05:25:00Z");
    assert_eq!(res_env.payload["kind"], "incident.transition");
    assert_eq!(res_env.payload["to_state"], "resolved");
    assert_eq!(res_env.payload["outcome"], "resolved");
}

#[test]
fn every_outcome_of_a_pass_is_stored() {
    let rows: Vec<(String, String, &'static str)> = (0..1_234)
        .map(|n| (String::from("rule.a"), format!("scope/r{n}"), "abstained"))
        .collect();
    let sqls = part2_forseti_evaluate_with_opa::outcome_upsert_sqls(&rows, "2026-12-25T00:00:00Z");
    let stored: usize = sqls.iter().map(|sql| sql.matches("\"rule_ref\"").count()).sum();
    assert_eq!(stored, rows.len());
}
