// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use serde_json::json;

#[test]
fn arm_permissions_distinguish_owner_contributor_uaa_reader() {
    let owner = json!({ "value": [{ "actions": ["*"], "notActions": [] }] });
    assert_eq!(evaluate_arm_permissions_json(&owner), (true, true));

    let contributor = json!({
        "value": [{
            "actions": ["*"],
            "notActions": [
                "Microsoft.Authorization/*/Delete",
                "Microsoft.Authorization/*/Write",
                "Microsoft.Authorization/elevateAccess/Action"
            ]
        }]
    });
    assert_eq!(evaluate_arm_permissions_json(&contributor), (true, false));

    let uaa = json!({
        "value": [{
            "actions": ["*/read", "Microsoft.Authorization/*"],
            "notActions": []
        }]
    });
    assert_eq!(evaluate_arm_permissions_json(&uaa), (false, true));

    let reader = json!({ "value": [{ "actions": ["*/read"], "notActions": [] }] });
    assert_eq!(evaluate_arm_permissions_json(&reader), (false, false));
}

#[test]
fn entra_app_create_permission_evaluates_roles_and_policy() {
    let restricted = json!({ "defaultUserRolePermissions": { "allowedToCreateApps": false } });
    let allowed = json!({ "defaultUserRolePermissions": { "allowedToCreateApps": true } });
    let caa_roles = json!({ "value": [{ "displayName": "Cloud Application Administrator" }] });
    let no_roles = json!({ "value": [] });

    assert_eq!(
        evaluate_entra_app_create_permission(Some(&restricted), Some(&no_roles)),
        "handoff_required"
    );
    assert_eq!(
        evaluate_entra_app_create_permission(Some(&restricted), Some(&caa_roles)),
        "verified"
    );
    assert_eq!(
        evaluate_entra_app_create_permission(Some(&allowed), Some(&no_roles)),
        "verified"
    );
    assert_eq!(evaluate_entra_app_create_permission(None, None), "unknown");
    assert!(is_managed_identity_user_key(Some("userAssignedIdentity:MSIResource-123")));
    assert!(is_managed_identity_user_key(Some("systemAssignedIdentity")));
    assert!(!is_managed_identity_user_key(Some("admin@contoso.onmicrosoft.com")));
    assert_eq!(
        evaluate_entra_app_create_permission_for_identity(None, None, true),
        "handoff_required"
    );
    assert_eq!(
        evaluate_entra_app_create_permission_for_identity(None, None, false),
        "unknown"
    );
    let (mi_split, mi_en, mi_ko) = build_permissions_probe_summary_for_scope(
        "verified",
        "verified",
        "handoff_required",
        &[],
        Some("subscription"),
        None,
    );
    assert!(!mi_split, "a missing Entra right alone must not look like a missing permission");
    assert!(mi_en.contains("may need an Entra administrator after the installation"));
    assert!(mi_ko.contains("설치 뒤 Entra 관리자"));
}

#[test]
fn parse_and_verify_rbac_handoff_handles_required_and_optional_roles() {
    let snippet = r#"
# Run as Azure Subscription Owner or User Access Administrator (NOT Entra ID Admin):
az account set --subscription "00000000-0000-0000-0000-00000000a060"
az role assignment create --assignee-object-id "00000000-0000-0000-0000-00000000a0e0" --assignee-principal-type ServicePrincipal --role "AcrPull" --scope "/subscriptions/sub1/resourceGroups/rg1/providers/Microsoft.ContainerRegistry/registries/acr1"
az role assignment create --assignee-object-id "00000000-0000-0000-0000-00000000a0f0" --assignee-principal-type ServicePrincipal --role "Reader" --scope "/subscriptions/sub1"
az role assignment create --assignee-object-id "00000000-0000-0000-0000-00000000a0f0" --assignee-principal-type ServicePrincipal --role "Cognitive Services OpenAI User" --scope "/subscriptions/sub1/resourceGroups/rg-common/providers/Microsoft.CognitiveServices/accounts/oai1"
# Optional read-only observability roles (FinOps, Monitor, Security, Log Analytics):
az role assignment create --assignee-object-id "00000000-0000-0000-0000-00000000a0f0" --assignee-principal-type ServicePrincipal --role "Cost Management Reader" --scope "/subscriptions/sub1"
"#;
    let parsed = parse_rbac_handoff_commands(snippet);
    assert_eq!(parsed.len(), 4);
    assert_eq!(parsed.iter().filter(|p| p.required).count(), 3);
    assert_eq!(parsed.iter().filter(|p| !p.required).count(), 1);

    let mut map = BTreeMap::new();
    map.insert(
        String::from("00000000-0000-0000-0000-00000000a0e0"),
        vec![json!({
            "roleDefinitionName": "AcrPull",
            "scope": "/subscriptions/sub1/resourceGroups/rg1/providers/Microsoft.ContainerRegistry/registries/acr1"
        })],
    );
    map.insert(
        String::from("00000000-0000-0000-0000-00000000a0f0"),
        vec![
            json!({ "roleDefinitionName": "Reader", "scope": "/subscriptions/sub1" }),
            json!({
                "roleDefinitionName": "Cognitive Services OpenAI User",
                "scope": "/subscriptions/sub1/resourceGroups/rg-common/providers/Microsoft.CognitiveServices/accounts/oai1"
            }),
        ],
    );
    let res = evaluate_rbac_handoff_verification(&parsed, &map);
    assert!(res.verified);
    assert_eq!(res.required_verified, 3);
    assert_eq!(res.required_total, 3);
    assert_eq!(res.optional_verified, 0);
    assert_eq!(res.optional_total, 1);
}

#[test]
fn parse_entra_handoff_extracts_display_name_owner_and_approle() {
    let snippet = r#"
APP_ID=$(az ad app create --display-name "fdai-console-aca-abcd1234" --sign-in-audience AzureADMyOrg --query appId -o tsv)
az ad app owner add --id "$APP_ID" --owner-object-id "00000000-0000-0000-0000-00000000a100"
"#;
    let parsed = parse_entra_handoff_target(snippet);
    assert_eq!(parsed.display_name.as_deref(), Some("fdai-console-aca-abcd1234"));
    assert_eq!(
        parsed.owner_object_id.as_deref(),
        Some("00000000-0000-0000-0000-00000000a100")
    );
    assert!(parsed.app_id.is_none());
}

#[test]
fn required_providers_for_matrix_excludes_unused_aks_and_managed_pg_providers() {
    let aca_self =
        required_resource_providers_for_matrix("container-apps", "postgres-aca", "private-backends");
    assert!(aca_self.contains(&"Microsoft.App"));
    assert!(aca_self.contains(&"Microsoft.ContainerRegistry"));
    assert!(aca_self.contains(&"Microsoft.Storage"));
    let (rt_reg, rt_tot, rt_miss, rt_cmds) = evaluate_registered_providers_for_list(
        &[String::from("Microsoft.ResourceGraph"), String::from("Microsoft.Insights")],
        RUNTIME_DISCOVERY_RESOURCE_PROVIDERS,
        "00000000-0000-0000-0000-000000000001",
    );
    assert_eq!(rt_tot, 7);
    assert_eq!(rt_reg, 2);
    assert_eq!(rt_miss.len(), 5);
    assert!(rt_miss.iter().any(|p| p == "Microsoft.PolicyInsights"));
    assert!(rt_miss.iter().any(|p| p == "Microsoft.CostManagement"));
    assert_eq!(rt_cmds.len(), 5);
    assert!(aca_self.contains(&"Microsoft.Network"));
    assert!(aca_self.contains(&"Microsoft.ContainerInstance"));
    assert!(!required_resource_providers_for_matrix("container-apps", "postgres-aca", "public")
        .contains(&"Microsoft.ContainerInstance"));
    assert!(!aca_self.contains(&"Microsoft.ContainerService"));
    assert!(!aca_self.contains(&"Microsoft.DBforPostgreSQL"));
    assert!(aca_self.contains(&"Microsoft.KeyVault"));
    assert!(!aca_self.contains(&"Microsoft.CognitiveServices"));

    let aks_flex =
        required_resource_providers_for_matrix("aks", "postgres-flex", "private-backends");
    assert!(aks_flex.contains(&"Microsoft.ContainerService"));
    assert!(aks_flex.contains(&"Microsoft.DBforPostgreSQL"));
    assert!(!aks_flex.contains(&"Microsoft.App"));
}

#[test]
fn rg_scoped_contributor_summary_enables_split_privilege_mode() {
    let (split, en, ko) = build_permissions_probe_summary_for_scope(
        "verified",
        "handoff_required",
        "unknown",
        &[String::from("Microsoft.App")],
        Some("resource_group"),
        Some("rg-app-dev"),
    );
    assert!(split);
    assert!(en.contains("RG-scoped Contributor verified (rg-app-dev)"));
    assert!(ko.contains("RG 범위 Contributor 권한 확인됨 (rg-app-dev)"));
}

#[test]
fn parse_and_verify_provider_handoff_checks_registered_namespaces() {
    let cmds = r#"
# Run as Azure Subscription Contributor or Owner (subscription scope):
az account set --subscription "11111111-1111-1111-1111-111111111111"
az provider register --namespace "Microsoft.App" --subscription "11111111-1111-1111-1111-111111111111" --wait
az provider register --namespace "Microsoft.Storage" --subscription "11111111-1111-1111-1111-111111111111" --wait
"#;
    let parsed = parse_provider_handoff_commands(cmds);
    assert_eq!(parsed, vec!["Microsoft.App", "Microsoft.Storage"]);

    let partial = evaluate_provider_handoff_verification(
        &parsed,
        &[String::from("Microsoft.App")],
    );
    assert!(!partial.verified);
    assert_eq!(partial.required_verified, 1);
    assert_eq!(partial.required_total, 2);

    let full = evaluate_provider_handoff_verification(
        &parsed,
        &[String::from("microsoft.app"), String::from("Microsoft.Storage")],
    );
    assert!(full.verified);
    assert_eq!(full.required_verified, 2);

    let log = "\
ERROR: Required Azure Resource Provider(s) are not registered (Microsoft.App Microsoft.Storage).\n\
--- FDAI_PRIVILEGED_HANDOFF_BEGIN (azure_provider_admin) ---\n\
az provider register --namespace \"Microsoft.App\" --subscription \"11111111-1111-1111-1111-111111111111\" --wait\n\
--- FDAI_PRIVILEGED_HANDOFF_END ---";
    let diag = crate::hub_bootstrap_exec::classify_bootstrap_failure(log);
    assert_eq!(diag.category, "azure_provider_registration_denied");
    assert!(diag.is_handoff);
    assert!(!diag.retryable);
}

#[test]
fn arm_detailed_permissions_and_rg_creation_handoff_work() {
    let contrib = json!({"value": [{"actions": ["*"], "notActions": ["Microsoft.Authorization/*/write"]}]});
    assert_eq!(evaluate_arm_permissions_detailed(&contrib), (true, false, true));
    let reader = json!({"value": [{"actions": ["*/read"], "notActions": []}]});
    assert_eq!(evaluate_arm_permissions_detailed(&reader), (false, false, false));

    let rg_log = "\
ERROR: lacks Microsoft.Resources/subscriptions/resourcegroups/write to create resource group 'rg-app-dev'\n\
--- FDAI_PRIVILEGED_HANDOFF_BEGIN (azure_rg_admin) ---\n\
az account set --subscription \"11111111-1111-1111-1111-111111111111\"\n\
az group create --name \"rg-app-dev\" --location \"koreacentral\"\n\
--- FDAI_PRIVILEGED_HANDOFF_END ---";
    let diag = crate::hub_bootstrap_exec::classify_bootstrap_failure(rg_log);
    assert_eq!(diag.category, "azure_rg_creation_denied");
    assert!(diag.is_handoff);
    assert_eq!(
        parse_rg_handoff_target(diag.handoff_commands.as_deref().unwrap_or("")).as_deref(),
        Some("rg-app-dev")
    );

    let missing_rg = evaluate_rg_handoff_verification(Some("rg-app-dev"), false, None);
    assert!(!missing_rg.verified);
    let no_write = evaluate_rg_handoff_verification(Some("rg-app-dev"), true, Some(false));
    assert!(!no_write.verified);
    assert_eq!(no_write.required_total, 2);
    assert_eq!(no_write.required_verified, 1);
    let ready_rg = evaluate_rg_handoff_verification(Some("rg-app-dev"), true, Some(true));
    assert!(ready_rg.verified);
    assert_eq!(ready_rg.required_total, 2);
    assert_eq!(ready_rg.required_verified, 2);
}

#[tokio::test]
async fn zero_graph_managed_identity_entra_handoff_verifies_when_app_id_configured() {
    let snippet = "az ad app create --display-name \"fdai-app-acme-dev\"";
    let unconfigured = verify_privileged_handoff_with_context(
        "entra_app_registration_denied",
        snippet,
        None,
        None,
        true,
    )
    .await;
    assert!(!unconfigured.verified);
    assert!(unconfigured.summary.contains("ENTRA_APP_ID"));

    let configured = verify_privileged_handoff_with_context(
        "entra_app_registration_denied",
        snippet,
        None,
        Some("11111111-2222-3333-4444-555555555555"),
        true,
    )
    .await;
    assert!(configured.verified);
    assert_eq!(configured.required_verified, 1);
}

#[test]
fn extract_registered_provider_namespaces_parses_arm_rest_and_plain_array() {
    let arm_payload = json!({
        "value": [
            {"namespace": "Microsoft.App", "registrationState": "Registered"},
            {"namespace": "Microsoft.Storage", "registrationState": "NotRegistered"},
            {"namespace": "microsoft.network", "registrationState": "registered"},
            {"namespace": "Microsoft.Insights", "registrationState": "Registering"}
        ],
        "nextLink": "https://management.azure.com/subscriptions/11111111-1111-1111-1111-111111111111/providers?$skiptoken=page2"
    });
    assert_eq!(
        extract_registered_provider_namespaces(&arm_payload),
        Some((
            vec![
                String::from("Microsoft.App"),
                String::from("microsoft.network"),
            ],
            Some(String::from(
                "https://management.azure.com/subscriptions/11111111-1111-1111-1111-111111111111/providers?$skiptoken=page2"
            )),
        ))
    );

    let untrusted_next = json!({
        "value": [{"namespace": "Microsoft.App", "registrationState": "Registered"}],
        "nextLink": "https://evil.example.com/providers"
    });
    assert_eq!(
        extract_registered_provider_namespaces(&untrusted_next),
        Some((vec![String::from("Microsoft.App")], None))
    );

    let array_payload = json!(["Microsoft.App", "Microsoft.ContainerRegistry", ""]);
    assert_eq!(
        extract_registered_provider_namespaces(&array_payload),
        Some((
            vec![
                String::from("Microsoft.App"),
                String::from("Microsoft.ContainerRegistry"),
            ],
            None,
        ))
    );

    assert!(extract_registered_provider_namespaces(&json!({"unexpected": true})).is_none());
}
