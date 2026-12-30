// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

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
    let queries =
        [("runtime:operational-alert:", Some(&[][..])), ("FROM operator_incident_projection", None)];
    let (result, server) = tokio::time::timeout(Duration::from_secs(3), async {
        tokio::join!(
            canonical_incident_projection::build_incident_envelopes_from_db(
                &dsn, "2026-01-01T00:00:00Z",
            ),
            script_pg_queries(listener, &queries),
        )
    })
    .await?;
    server?;
    assert_eq!(result.err().as_deref(), Some("canonical_incident_projection_read_failed"));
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
        (false, false, false, "high", None),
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
        let existing = [finding_id, "test-rego", resource_id, "true", "missing_required_tag:environment"];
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
            if !cross_producer_open {
                queries.push(("INSERT INTO agent_state", Some(&[])));
                queries.push(("UPDATE agent_runtime", Some(&[])));
            }
        }
        // A pass over one resource leaves the health record of the full pass alone.
        queries.push(("COMMIT", Some(&[])));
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
fn a_rule_incident_becomes_a_finding_unless_a_person_works_on_it() {
    use canonical_incident_projection::*;
    let incident = |worked: bool, resolved: bool| RuleIncident {
        correlation_id: String::from("inc-corr-a"),
        state: String::from("open"),
        incident_id: String::from("inc-a"),
        rule_id: String::from("rule-a"),
        last_seq: String::from("7"),
        has_operator_work: worked,
        is_verified_resolved: resolved,
        ..RuleIncident::default()
    };
    let plan = |worked, resolved| {
        plan_rule_incidents(&[incident(worked, resolved)], "2026-12-16T05:10:00Z")
    };
    // Resolved means that recovery was verified, so a reclassified record is closed instead.
    for resolved in [false, true] {
        let moved = plan(false, resolved);
        assert_eq!(moved[0].payload["to_state"], "closed");
        assert_eq!(moved[0].payload["reason"], RECLASSIFIED_AS_FINDING);
        assert_eq!(moved[0].payload["execution_authority"], Value::Bool(false));
    }
    assert!(plan(true, false).is_empty());
    assert_eq!(plan(true, true)[0].payload["to_state"], "resolved");
    // Two replicas that read the same state store one transition.
    assert_eq!(plan(false, false)[0].idempotency_key, plan(false, false)[0].idempotency_key);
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
