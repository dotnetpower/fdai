//! Console -> Core Control Plane (`UAMI_CORE`) read-only Azure scope listing proxy.
//!
//! When `FDAI_CORE_URL` or `FDAI_CORE_CONTROL_PLANE_URL` is configured (such as on Azure
//! Container Apps where `ca-fdai-console` intentionally holds no Azure Reader RBAC and
//! `ca-fdai-core-control-plane` holds `UAMI_CORE`), Console delegates subscription and
//! resource-group discovery to `core-control-plane` first before falling back to local ARM/CLI.
#![deny(clippy::all)]

use super::part7_azure_scope::{
    classify_role_names, project_resource_groups, project_subscriptions, AzureRoleLookup,
};
use super::*;
use std::collections::BTreeMap;

const CORE_SCOPE_PROXY_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_CORE_SCOPE_PROXY_BYTES: usize = 4 * 1_048_576;

/// Resolves an explicitly configured Core Control Plane base URL for read-only Azure scope proxy.
/// Returns `None` when neither env var is set so offline/local tests never probe unrelated ports.
pub(super) fn resolve_core_scope_proxy_base_url() -> Option<String> {
    for key in ["FDAI_CORE_URL", "FDAI_CORE_CONTROL_PLANE_URL"] {
        if let Ok(raw) = std::env::var(key) {
            let trimmed = raw.trim().trim_end_matches('/');
            if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

async fn get_core_proxy_json(url: &str) -> Result<Value, String> {
    let mut req_builder = Request::builder()
        .method(Method::GET)
        .uri(url)
        .header(header::ACCEPT, "application/json");
    if let Ok(tok) = std::env::var("FDAI_INTERNAL_SERVICE_TOKEN") {
        let t = tok.trim();
        if !t.is_empty() {
            req_builder = req_builder.header("x-fdai-internal-token", t);
        }
    }
    if let Ok(tok) = std::env::var("FDAI_OPERATOR_CONTROL_TOKEN") {
        let t = tok.trim();
        if !t.is_empty() {
            req_builder = req_builder.header("x-fdai-operator-control-token", t);
        }
    }
    let req = req_builder
        .body(Full::new(Bytes::new()))
        .map_err(|e| format!("proxy_req_build_failed: {e}"))?;
    let client = diagnostic_http_client();
    let resp = timeout(CORE_SCOPE_PROXY_TIMEOUT, client.request(req))
        .await
        .map_err(|_| String::from("core_proxy_timeout"))?
        .map_err(|e| format!("core_proxy_transport_failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("core_proxy_http_{}", resp.status().as_u16()));
    }
    let body = timeout(CORE_SCOPE_PROXY_TIMEOUT, resp.into_body().collect())
        .await
        .map_err(|_| String::from("core_proxy_body_timeout"))?
        .map_err(|e| format!("core_proxy_body_failed: {e}"))?
        .to_bytes();
    if body.len() > MAX_CORE_SCOPE_PROXY_BYTES {
        return Err(String::from("core_proxy_response_too_large"));
    }
    serde_json::from_slice::<Value>(&body).map_err(|e| format!("core_proxy_json_invalid: {e}"))
}

fn static_role_reason(raw: &str) -> &'static str {
    match raw {
        "role_assignments_forbidden" => "role_assignments_forbidden",
        "arm_token_unauthorized" => "arm_token_unauthorized",
        "other_tenant_subscription" => "other_tenant_subscription",
        "arm_role_lookup_failed" => "arm_role_lookup_failed",
        _ => "role_lookup_skipped",
    }
}

/// Projects a Core Control Plane `/internal/inventory/observer/azure-scope/subscriptions` response
/// through Console's single-source-of-truth `classify_role_names` and `project_subscriptions`.
pub(super) fn project_core_proxy_subscriptions(payload: &Value) -> Result<Vec<Value>, String> {
    let rows = payload
        .get("subscriptions")
        .and_then(Value::as_array)
        .ok_or_else(|| String::from("core_proxy_missing_subscriptions"))?;
    let mut roles: BTreeMap<String, AzureRoleLookup> = BTreeMap::new();
    if let Some(map) = payload
        .get("rolesBySubscription")
        .and_then(Value::as_object)
    {
        for (sub_id, entry) in map {
            let status = entry
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("not-measured");
            if status == "measured" {
                let names: Vec<&str> = entry
                    .get("roleNames")
                    .and_then(Value::as_array)
                    .map(|arr| arr.iter().filter_map(Value::as_str).collect())
                    .unwrap_or_default();
                roles.insert(sub_id.to_ascii_lowercase(), classify_role_names(names));
            } else {
                let reason = entry
                    .get("reason")
                    .and_then(Value::as_str)
                    .map(static_role_reason)
                    .unwrap_or("role_lookup_skipped");
                roles.insert(
                    sub_id.to_ascii_lowercase(),
                    AzureRoleLookup::NotMeasured(reason),
                );
            }
        }
    }
    Ok(project_subscriptions(rows, &roles))
}

pub(super) async fn fetch_subscriptions_via_core_proxy() -> Result<Vec<Value>, String> {
    let base = resolve_core_scope_proxy_base_url()
        .ok_or_else(|| String::from("core_proxy_unconfigured"))?;
    let url = format!("{base}/internal/inventory/observer/azure-scope/subscriptions");
    let payload = get_core_proxy_json(&url).await?;
    project_core_proxy_subscriptions(&payload)
}

pub(super) async fn fetch_resource_groups_via_core_proxy(
    subscription_id: &str,
) -> Result<Vec<Value>, String> {
    let base = resolve_core_scope_proxy_base_url()
        .ok_or_else(|| String::from("core_proxy_unconfigured"))?;
    let url = format!(
        "{base}/internal/inventory/observer/azure-scope/resource-groups?subscription_id={subscription_id}"
    );
    let payload = get_core_proxy_json(&url).await?;
    let rows = payload
        .get("resourceGroups")
        .and_then(Value::as_array)
        .ok_or_else(|| String::from("core_proxy_missing_resource_groups"))?;
    Ok(project_resource_groups(rows))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn core_proxy_projection_allows_reader_and_custom_reader_roles() {
        const SUB_A: &str = "00000000-0000-0000-0000-000000000001";
        const SUB_B: &str = "00000000-0000-0000-0000-000000000002";
        const SUB_C: &str = "00000000-0000-0000-0000-000000000003";
        let payload = json!({
            "source": "core-control-plane-uami",
            "subscriptions": [
                { "id": SUB_A, "displayName": "example-reader", "state": "Enabled" },
                { "id": SUB_B, "displayName": "example-custom-reader", "state": "Enabled" },
                { "id": SUB_C, "displayName": "example-no-role", "state": "Enabled" }
            ],
            "rolesBySubscription": {
                SUB_A: { "status": "measured", "roleNames": ["Reader"] },
                SUB_B: { "status": "measured", "roleNames": ["FDAI Reader v1"] },
                SUB_C: { "status": "measured", "roleNames": [] }
            }
        });
        let res = project_core_proxy_subscriptions(&payload);
        assert!(res.is_ok());
        let projected = res.unwrap_or_default();
        assert_eq!(projected.len(), 3);
        assert_eq!(projected[0]["selectable"], json!(true));
        assert_eq!(projected[0]["unavailableReason"], Value::Null);
        assert_eq!(projected[0]["readOnlyObservation"], json!(true));
        assert_eq!(projected[1]["selectable"], json!(true));
        assert_eq!(projected[1]["unavailableReason"], Value::Null);
        assert_eq!(projected[2]["selectable"], json!(false));
        assert_eq!(projected[2]["unavailableReason"], json!("no_role_assignment"));
    }
}
