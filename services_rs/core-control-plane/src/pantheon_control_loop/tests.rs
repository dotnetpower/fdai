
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
