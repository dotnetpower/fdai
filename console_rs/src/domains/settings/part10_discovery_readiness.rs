// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Console Discovery Readiness & Access Matrix (`GET /api/v1/settings/discovery-readiness`).
//!
//! Aggregates live `state_kv` collector outcomes (`observation-campaign:source:*`,
//! `inventory-observer:latest-status`) and `ontology_resource` posture hints (Private AKS
//! clusters, Private-Only Log Analytics workspaces) into a 9-domain readiness matrix with
//! exact machine reason codes and 1-click customer-agnostic Admin Handoff CLI commands.
#![deny(clippy::all)]

use super::*;
use std::collections::BTreeMap;

/// Detected Private AKS or `disableLocalAccounts=true` cluster summary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PrivateAksClusterSummary {
    pub(super) neutral_id: String,
    pub(super) name: String,
    pub(super) private_cluster: bool,
    pub(super) disable_local_accounts: bool,
}

fn classify_campaign_status(entry: Option<&Value>, sub_reason_match: Option<&str>) -> (&'static str, Option<String>) {
    let Some(val) = entry else {
        return ("not_configured", Some(String::from("collector_not_yet_observed")));
    };
    let status = val
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("unknown")
        .to_ascii_lowercase();
    let coverage = val
        .get("coverage")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_lowercase();
    let reason_codes: Vec<String> = val
        .get("reason_codes")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let err = val
        .get("error")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);

    if let Some(needle) = sub_reason_match {
        if let Some(found) = reason_codes.iter().find(|c| c.contains(needle)) {
            return ("degraded", Some(found.clone()));
        }
    }

    if coverage == "tombstone_frozen" {
        return (
            "degraded",
            reason_codes
                .first()
                .cloned()
                .or_else(|| Some(String::from("scope_access_lost_tombstone_frozen"))),
        );
    }
    if coverage == "private_link_required" {
        return (
            "degraded",
            err.or_else(|| Some(String::from("log_analytics_public_query_disabled"))),
        );
    }
    match status.as_str() {
        "healthy" | "ok" | "ready" if coverage != "partial" => ("ready", None),
        "healthy" | "ok" | "ready" | "partial" | "partial_degraded" => (
            "partial",
            reason_codes
                .first()
                .cloned()
                .or(err)
                .or_else(|| Some(String::from("partial_domain_coverage"))),
        ),
        "degraded" | "error" | "failed" | "unreachable" => (
            "degraded",
            reason_codes
                .first()
                .cloned()
                .or(err)
                .or_else(|| Some(String::from("collector_degraded"))),
        ),
        _ => (
            "not_configured",
            reason_codes
                .first()
                .cloned()
                .or(err)
                .or_else(|| Some(String::from("collector_not_yet_observed"))),
        ),
    }
}

/// Microsoft Graph application permissions that the Entra reads of Core need, all read-only.
const GRAPH_APP_PERMISSIONS: [&str; 5] = [
    "AuditLog.Read.All",
    "Directory.Read.All",
    "Policy.Read.All",
    "IdentityRiskEvent.Read.All",
    "IdentityRiskyUser.Read.All",
];

/// Commands that grant [`GRAPH_APP_PERMISSIONS`] to the Core identity. A managed identity has no
/// consent page, so an administrator assigns the app roles through Microsoft Graph.
const GRAPH_GRANT_CLI: &str = r#"# 1) Entra ID: run in bash (for example Azure Cloud Shell) as Privileged Role Administrator or Global Administrator.
#    A permission that is already granted only prints an error, and the loop continues.
CORE_ID="<UAMI_CORE_OBJECT_ID>"
GRAPH_APP="00000003-0000-0000-c000-000000000000"
GRAPH_ID=$(az ad sp show --id "$GRAPH_APP" --query id -o tsv)
for PERMISSION in {permissions}; do
  ROLE_ID=$(az ad sp show --id "$GRAPH_APP" --query "appRoles[?value=='$PERMISSION'].id | [0]" -o tsv)
  az rest --method POST --url "https://graph.microsoft.com/v1.0/servicePrincipals/$CORE_ID/appRoleAssignments" \
    --body "{\"principalId\":\"$CORE_ID\",\"resourceId\":\"$GRAPH_ID\",\"appRoleId\":\"$ROLE_ID\"}"
done
# 2) Private AKS or disableLocalAccounts=true clusters: deploy fdai-aks-observer from /v1/connector/render"#;

/// The commands for one identity and some read permissions. Running them twice does no harm.
pub(crate) fn graph_grant_command(object_id: &str, permissions: &[&str]) -> String {
    let steps = GRAPH_GRANT_CLI.split("\n# 2)").next().unwrap_or_default();
    steps.replace("# 1) Entra ID: run", "# Run").replace("<UAMI_CORE_OBJECT_ID>", object_id).replace("CORE_ID", "IDENTITY_ID").replace("{permissions}", &permissions.join(" "))
}

/// Pure, deterministic builder for the 9-domain Discovery Readiness & Access Matrix.
/// Contains strictly customer-agnostic placeholders (`<UAMI_CORE_OBJECT_ID>`, `<SUBSCRIPTION_ID>`,
/// `<RESOURCE_GROUP>`) and never leaks tenant/subscription identifiers or secrets.
pub(super) fn build_discovery_readiness_matrix(
    kv_entries: &BTreeMap<String, Value>,
    private_aks_clusters: &[PrivateAksClusterSummary],
    private_only_law_count: usize,
) -> Value {
    let inv = kv_entries.get("observation-campaign:source:inventory");
    let activity = kv_entries.get("observation-campaign:source:activity-log");
    // `azure_log_observer` records the Log Analytics outcome under the `logs` source id.
    let log_analytics = kv_entries.get("observation-campaign:source:logs");
    let metrics = kv_entries.get("observation-campaign:source:metrics");
    let cost = kv_entries.get("observation-campaign:source:cost");

    let (inv_st, inv_reason) = classify_campaign_status(inv, None);
    let (rbac_st, rbac_reason) = classify_campaign_status(inv, Some("role_assignments"));
    let (pol_st, pol_reason) = classify_campaign_status(inv, Some("policy_noncompliant"));
    let (def_st, def_reason) = classify_campaign_status(inv, Some("defender_assessments"));
    let (act_st, act_reason) = classify_campaign_status(activity, None);
    let (mut law_st, mut law_reason) = classify_campaign_status(log_analytics, None);
    if private_only_law_count > 0 && law_st == "not_configured" {
        law_st = "degraded";
        law_reason = Some(format!(
            "log_analytics_public_query_disabled ({private_only_law_count} workspace(s))"
        ));
    }
    let (met_st, met_reason) = classify_campaign_status(metrics, None);
    let (cost_st, cost_reason) = classify_campaign_status(cost, None);

    let (entra_aks_st, entra_aks_reason) = if !private_aks_clusters.is_empty() {
        (
            "partial",
            Some(format!(
                "aks_private_cluster_outbound_connector_required ({} cluster(s))",
                private_aks_clusters.len()
            )),
        )
    } else if inv_st == "ready" {
        // The inventory proves that no private AKS cluster exists. No collector records whether the
        // Graph permissions are granted, so this domain is never reported as ready.
        ("partial", Some(String::from("graph_permission_not_checked")))
    } else {
        ("not_configured", Some(String::from("entra_or_aks_not_measured")))
    };

    let domains = vec![
        json!({
            "domain": "inventory",
            "label": "Inventory (ARM / ARG)",
            "labelKo": "인벤토리 (ARM / Resource Graph)",
            "status": inv_st,
            "reasonCode": inv_reason,
            "requiredRole": "Reader (or custom 'FDAI Reader v1')",
            "requiredProvider": "Microsoft.ResourceGraph",
            "adminHandoffCli": "az role assignment create --assignee-object-id \"<UAMI_CORE_OBJECT_ID>\" --assignee-principal-type ServicePrincipal --role \"Reader\" --scope \"/subscriptions/<SUBSCRIPTION_ID>\" && az provider register --namespace Microsoft.ResourceGraph --subscription \"<SUBSCRIPTION_ID>\""
        }),
        json!({
            "domain": "rbac",
            "label": "RBAC & Role Assignments",
            "labelKo": "RBAC 역할 할당 분석",
            "status": rbac_st,
            "reasonCode": rbac_reason,
            "requiredRole": "Reader (Microsoft.Authorization/roleAssignments/read)",
            "requiredProvider": "Microsoft.Authorization",
            "adminHandoffCli": "az role assignment create --assignee-object-id \"<UAMI_CORE_OBJECT_ID>\" --assignee-principal-type ServicePrincipal --role \"Reader\" --scope \"/subscriptions/<SUBSCRIPTION_ID>\""
        }),
        json!({
            "domain": "policy",
            "label": "Azure Policy Compliance",
            "labelKo": "Azure Policy 준수 현황",
            "status": pol_st,
            "reasonCode": pol_reason,
            "requiredRole": "Reader",
            "requiredProvider": "Microsoft.PolicyInsights",
            "adminHandoffCli": "az provider register --namespace Microsoft.PolicyInsights --subscription \"<SUBSCRIPTION_ID>\""
        }),
        json!({
            "domain": "defender",
            "label": "Defender for Cloud Posture",
            "labelKo": "Defender for Cloud 보안 평가",
            "status": def_st,
            "reasonCode": def_reason,
            "requiredRole": "Security Reader",
            "requiredProvider": "Microsoft.Security",
            "adminHandoffCli": "az role assignment create --assignee-object-id \"<UAMI_CORE_OBJECT_ID>\" --assignee-principal-type ServicePrincipal --role \"Security Reader\" --scope \"/subscriptions/<SUBSCRIPTION_ID>\" && az provider register --namespace Microsoft.Security --subscription \"<SUBSCRIPTION_ID>\""
        }),
        json!({
            "domain": "activity-log",
            "label": "Activity Log & Change Audit",
            "labelKo": "Activity Log 변경 감사",
            "status": act_st,
            "reasonCode": act_reason,
            "requiredRole": "Monitoring Reader (or Reader)",
            "requiredProvider": "Microsoft.Insights",
            "adminHandoffCli": "az role assignment create --assignee-object-id \"<UAMI_CORE_OBJECT_ID>\" --assignee-principal-type ServicePrincipal --role \"Monitoring Reader\" --scope \"/subscriptions/<SUBSCRIPTION_ID>\" && az provider register --namespace Microsoft.Insights --subscription \"<SUBSCRIPTION_ID>\""
        }),
        json!({
            "domain": "log-analytics",
            "label": "Log Analytics (KQL / AMPLS)",
            "labelKo": "Log Analytics 로그·KQL (AMPLS)",
            "status": law_st,
            "reasonCode": law_reason,
            "requiredRole": "Log Analytics Reader (+ AMPLS when publicNetworkAccessForQuery=Disabled)",
            "requiredProvider": "Microsoft.OperationalInsights",
            "adminHandoffCli": "az role assignment create --assignee-object-id \"<UAMI_CORE_OBJECT_ID>\" --assignee-principal-type ServicePrincipal --role \"Log Analytics Reader\" --scope \"/subscriptions/<SUBSCRIPTION_ID>\""
        }),
        json!({
            "domain": "metrics",
            "label": "Azure Monitor Metrics",
            "labelKo": "Azure Monitor 메트릭",
            "status": met_st,
            "reasonCode": met_reason,
            "requiredRole": "Monitoring Reader",
            "requiredProvider": "Microsoft.Insights",
            "adminHandoffCli": "az role assignment create --assignee-object-id \"<UAMI_CORE_OBJECT_ID>\" --assignee-principal-type ServicePrincipal --role \"Monitoring Reader\" --scope \"/subscriptions/<SUBSCRIPTION_ID>\""
        }),
        json!({
            "domain": "cost",
            "label": "FinOps / Cost Management",
            "labelKo": "비용 관리 (Cost Management)",
            "status": cost_st,
            "reasonCode": cost_reason,
            "requiredRole": "Cost Management Reader",
            "requiredProvider": "Microsoft.CostManagement",
            "adminHandoffCli": "az role assignment create --assignee-object-id \"<UAMI_CORE_OBJECT_ID>\" --assignee-principal-type ServicePrincipal --role \"Cost Management Reader\" --scope \"/subscriptions/<SUBSCRIPTION_ID>\" && az provider register --namespace Microsoft.CostManagement --subscription \"<SUBSCRIPTION_ID>\""
        }),
        json!({
            "domain": "entra-aks",
            "label": "Entra Graph & Private AKS",
            "labelKo": "Entra ID Graph 및 Private AKS",
            "status": entra_aks_st,
            "reasonCode": entra_aks_reason,
            "requiredRole": format!("Graph App Permissions ({}) / fdai-aks-observer", GRAPH_APP_PERMISSIONS.join(", ")),
            "requiredProvider": "Microsoft.ContainerService",
            "adminHandoffCli": GRAPH_GRANT_CLI.replace("{permissions}", &GRAPH_APP_PERMISSIONS.join(" "))
        }),
    ];

    let mut ready_cnt = 0usize;
    let mut partial_cnt = 0usize;
    let mut degraded_cnt = 0usize;
    let mut unconfigured_cnt = 0usize;
    for d in &domains {
        match d.get("status").and_then(Value::as_str).unwrap_or("") {
            "ready" => ready_cnt += 1,
            "partial" => partial_cnt += 1,
            "degraded" => degraded_cnt += 1,
            _ => unconfigured_cnt += 1,
        }
    }
    let overall_status = if degraded_cnt > 0 {
        "degraded"
    } else if partial_cnt > 0 {
        "partial"
    } else if ready_cnt == domains.len() {
        "ready"
    } else if ready_cnt > 0 {
        "partial"
    } else {
        "not_configured"
    };

    let aks_json: Vec<Value> = private_aks_clusters
        .iter()
        .map(|c| {
            json!({
                "neutralId": c.neutral_id,
                "name": c.name,
                "enablePrivateCluster": c.private_cluster,
                "disableLocalAccounts": c.disable_local_accounts,
                "recommendedConnector": "fdai-aks-observer",
                "onboardingGuide": "Direct listClusterUserCredential is blocked on Private/Entra-only AKS clusters; deploy the read-only outbound fdai-aks-observer connector."
            })
        })
        .collect();

    json!({
        "domain": "settings",
        "panel": "settings-scope",
        "overallStatus": overall_status,
        "summary": {
            "totalDomains": domains.len(),
            "ready": ready_cnt,
            "partial": partial_cnt,
            "degraded": degraded_cnt,
            "notConfigured": unconfigured_cnt,
            "privateOnlyLogWorkspaces": private_only_law_count,
            "privateAksClustersCount": aks_json.len(),
        },
        "domains": domains,
        "privateAksClusters": aks_json,
    })
}

pub(super) async fn api_settings_discovery_readiness(State(state): State<AppState>) -> Response {
    let mut kv_entries: BTreeMap<String, Value> = BTreeMap::new();
    let mut private_aks_clusters: Vec<PrivateAksClusterSummary> = Vec::new();
    let mut private_only_law_count: usize = 0;

    if state.db.is_configured() {
        let kv_sql = "SELECT key, COALESCE(value::text, '{}') \
                      FROM state_kv \
                      WHERE key LIKE 'observation-campaign:source:%' \
                         OR key = 'inventory-observer:latest-status' \
                      LIMIT 32";
        if let Ok(qr) = state.db.query_single_readonly(kv_sql).await {
            for row in qr.rows {
                if let (Some(Some(k)), Some(Some(v_raw))) = (row.first(), row.get(1)) {
                    if let Ok(parsed) = serde_json::from_str::<Value>(v_raw) {
                        kv_entries.insert(k.clone(), parsed);
                    }
                }
            }
        }

        let aks_sql = "SELECT id, COALESCE(properties->>'name', id), \
                              COALESCE(properties->'properties'->'properties'->'apiServerAccessProfile'->>'enablePrivateCluster', 'false'), \
                              COALESCE(properties->'properties'->'properties'->>'disableLocalAccounts', 'false') \
                       FROM ontology_resource \
                       WHERE object_type = 'Resource' \
                         AND LOWER(COALESCE(properties->'properties'->>'providerType', '')) = 'microsoft.containerservice/managedclusters' \
                       LIMIT 64";
        if let Ok(qr) = state.db.query_single_readonly(aks_sql).await {
            for row in qr.rows {
                let id = row.first().and_then(|v| v.as_deref()).unwrap_or("").trim();
                let name = row.get(1).and_then(|v| v.as_deref()).unwrap_or(id).trim();
                let priv_c = row
                    .get(2)
                    .and_then(|v| v.as_deref())
                    .is_some_and(|s| s.eq_ignore_ascii_case("true"));
                let dis_local = row
                    .get(3)
                    .and_then(|v| v.as_deref())
                    .is_some_and(|s| s.eq_ignore_ascii_case("true"));
                if !id.is_empty() && (priv_c || dis_local) {
                    private_aks_clusters.push(PrivateAksClusterSummary {
                        neutral_id: id.to_string(),
                        name: name.to_string(),
                        private_cluster: priv_c,
                        disable_local_accounts: dis_local,
                    });
                }
            }
        }

        let law_sql = "SELECT count(*) \
                       FROM ontology_resource \
                       WHERE object_type = 'Resource' \
                         AND LOWER(COALESCE(properties->'properties'->>'providerType', '')) = 'microsoft.operationalinsights/workspaces' \
                         AND LOWER(COALESCE(properties->'properties'->'properties'->>'publicNetworkAccessForQuery', 'enabled')) = 'disabled'";
        if let Ok(qr) = state.db.query_single_readonly(law_sql).await {
            if let Some(cnt_str) = qr
                .rows
                .first()
                .and_then(|r| r.first())
                .and_then(|v| v.as_deref())
            {
                private_only_law_count = cnt_str.trim().parse::<usize>().unwrap_or(0);
            }
        }
    }

    let payload =
        build_discovery_readiness_matrix(&kv_entries, &private_aks_clusters, private_only_law_count);
    settings_json_response(StatusCode::OK, payload)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readiness_matrix_covers_9_domains_flags_tombstone_private_law_cost_and_private_aks() {
        let mut kv = BTreeMap::new();
        kv.insert(
            String::from("observation-campaign:source:inventory"),
            json!({
                "status": "degraded",
                "coverage": "tombstone_frozen",
                "reason_codes": [
                    "scope_access_lost_tombstone_frozen",
                    "defender_assessments_query_failed"
                ]
            }),
        );
        kv.insert(
            String::from("observation-campaign:source:cost"),
            json!({
                "status": "degraded",
                "coverage": "unreachable",
                "error": "arm http status 403: AuthorizationFailed"
            }),
        );
        kv.insert(
            String::from("observation-campaign:source:metrics"),
            json!({
                "status": "healthy",
                "coverage": "ready"
            }),
        );

        let aks = vec![PrivateAksClusterSummary {
            neutral_id: String::from("scope-aaa/resource-group/rg-aks/kubernetes/aks-priv-01"),
            name: String::from("aks-priv-01"),
            private_cluster: true,
            disable_local_accounts: true,
        }];

        let matrix = build_discovery_readiness_matrix(&kv, &aks, 2);
        assert_eq!(matrix["overallStatus"], json!("degraded"));
        let domains = matrix["domains"].as_array().map_or(&[][..], Vec::as_slice);
        assert_eq!(domains.len(), 9);

        let inv = domains.iter().find(|d| d["domain"] == "inventory");
        assert_eq!(inv.map(|d| &d["status"]), Some(&json!("degraded")));
        assert_eq!(
            inv.map(|d| &d["reasonCode"]),
            Some(&json!("scope_access_lost_tombstone_frozen"))
        );

        let def = domains.iter().find(|d| d["domain"] == "defender");
        assert_eq!(def.map(|d| &d["status"]), Some(&json!("degraded")));
        assert_eq!(
            def.map(|d| &d["reasonCode"]),
            Some(&json!("defender_assessments_query_failed"))
        );

        let law = domains.iter().find(|d| d["domain"] == "log-analytics");
        assert_eq!(law.map(|d| &d["status"]), Some(&json!("degraded")));
        assert!(law
            .and_then(|d| d["reasonCode"].as_str())
            .is_some_and(|s| s.contains("log_analytics_public_query_disabled")));

        let cost = domains.iter().find(|d| d["domain"] == "cost");
        assert_eq!(cost.map(|d| &d["status"]), Some(&json!("degraded")));
        assert!(cost
            .and_then(|d| d["adminHandoffCli"].as_str())
            .is_some_and(|s| s.contains("<UAMI_CORE_OBJECT_ID>")));

        let aks_list = matrix["privateAksClusters"]
            .as_array()
            .map_or(&[][..], Vec::as_slice);
        assert_eq!(aks_list.len(), 1);
        assert_eq!(aks_list[0]["recommendedConnector"], json!("fdai-aks-observer"));
    }

    #[test]
    fn readiness_reads_the_log_collector_and_never_claims_an_unchecked_graph_permission() {
        let healthy = json!({ "status": "healthy", "coverage": "ready" });
        let kv: BTreeMap<String, Value> = ["inventory", "activity-log", "logs", "metrics", "cost"]
            .into_iter()
            .map(|id| (format!("observation-campaign:source:{id}"), healthy.clone()))
            .collect();
        let matrix = build_discovery_readiness_matrix(&kv, &[], 0);
        let find = |id: &str| -> Value {
            matrix["domains"]
                .as_array()
                .and_then(|domains| domains.iter().find(|d| d["domain"] == id).cloned())
                .unwrap_or(Value::Null)
        };
        assert_eq!(find("log-analytics")["status"], json!("ready"));
        assert_eq!(find("entra-aks")["status"], json!("partial"));
        assert_eq!(find("entra-aks")["reasonCode"], json!("graph_permission_not_checked"));
        let entra = find("entra-aks");
        let command = entra["adminHandoffCli"].as_str().unwrap_or_default();
        for permission in GRAPH_APP_PERMISSIONS {
            assert!(entra["requiredRole"].as_str().is_some_and(|role| role.contains(permission)));
            assert!(command.contains(permission), "{permission}");
        }
        assert!(command.contains("/appRoleAssignments") && !command.contains("{permissions}"));
        assert_eq!(matrix["summary"]["ready"], json!(8));
        assert_eq!(matrix["overallStatus"], json!("partial"));

        let empty = build_discovery_readiness_matrix(&BTreeMap::new(), &[], 0);
        assert_eq!(empty["overallStatus"], json!("not_configured"));
    }

    #[test]
    fn healthy_collector_with_partial_coverage_is_partial_not_unmeasured() {
        let entry = json!({ "status": "healthy", "coverage": "partial" });
        assert_eq!(classify_campaign_status(Some(&entry), None).0, "partial");
    }
}
