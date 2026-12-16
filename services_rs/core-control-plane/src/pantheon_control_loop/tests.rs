
use super::*;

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
