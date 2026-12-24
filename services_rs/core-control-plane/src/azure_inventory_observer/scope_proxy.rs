//! Internal read-only Azure scope proxy endpoints served by `core-control-plane` (`UAMI_CORE`).
//!
//! Allows `ca-fdai-console` (`UAMI_CONSOLE`, which intentionally holds no broad Azure Reader RBAC)
//! to list visible subscriptions, roles, and resource groups through `core-control-plane`'s
//! least-privilege `UAMI_CORE` token without ever granting Azure ARM read permissions to Console.
#![deny(clippy::all)]

use super::{list_arm_paginated, send_arm_json, AzureInventoryObserverState};
use fdai_http_runtime::axum::{
    extract::{Query, State},
    http::StatusCode,
    response::IntoResponse,
    Json,
};
use fdai_http_runtime::hyper::Method;
use fdai_http_runtime::serde::Deserialize;
use fdai_http_runtime::serde_json::{json, Map, Value};
use std::collections::BTreeMap;

const MAX_ROLE_LOOKUPS_PER_CALL: usize = 64;

#[derive(Debug, Default, Deserialize)]
pub(super) struct ScopeResourceGroupsQuery {
    #[serde(default)]
    pub(super) subscription_id: Option<String>,
}

/// Validates a canonical Azure GUID (`8-4-4-4-12` hex digits) and returns lowercase form.
pub(super) fn normalize_guid(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.len() != 36 {
        return None;
    }
    for (idx, b) in trimmed.bytes().enumerate() {
        if matches!(idx, 8 | 13 | 18 | 23) {
            if b != b'-' {
                return None;
            }
        } else if !b.is_ascii_hexdigit() {
            return None;
        }
    }
    Some(trimmed.to_ascii_lowercase())
}

fn decode_base64url_no_pad(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity((input.len() * 3) / 4);
    let mut buf: u32 = 0;
    let mut bits: u32 = 0;
    for b in input.bytes() {
        let val = match b {
            b'A'..=b'Z' => (b - b'A') as u32,
            b'a'..=b'z' => (b - b'a' + 26) as u32,
            b'0'..=b'9' => (b - b'0' + 52) as u32,
            b'-' => 62,
            b'_' => 63,
            b'=' => break,
            _ => return None,
        };
        buf = (buf << 6) | val;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    Some(out)
}

/// Extracts a string claim (e.g. `oid`, `tid`) from an unverified JWT payload for read-only
/// ARM role-assignment filtering. Never used for authentication decisions.
pub(super) fn extract_jwt_claim_str(token: &str, claim: &str) -> Option<String> {
    let payload_b64 = token.split('.').nth(1)?;
    let decoded = decode_base64url_no_pad(payload_b64)?;
    let val: Value = fdai_http_runtime::serde_json::from_slice(&decoded).ok()?;
    val.get(claim)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
}

/// Normalizes an ARM `/subscriptions` row into a compact projection consumable by Console.
pub(super) fn normalize_arm_subscription_for_proxy(row: &Value) -> Option<Value> {
    let sub_id = row
        .get("subscriptionId")
        .or_else(|| row.get("id"))
        .and_then(Value::as_str)
        .map(|s| s.rsplit('/').next().unwrap_or(s))
        .and_then(normalize_guid)?;
    let name = row
        .get("displayName")
        .or_else(|| row.get("name"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&sub_id);
    let state = row
        .get("state")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Unknown");
    let tenant_id = row
        .get("tenantId")
        .and_then(Value::as_str)
        .and_then(normalize_guid);
    Some(json!({
        "id": sub_id,
        "subscriptionId": sub_id,
        "name": name,
        "displayName": name,
        "state": state,
        "tenantId": tenant_id,
    }))
}

/// Subscriptions the installer saw but could not grant Core access to
/// (`FDAI_PENDING_SUBSCRIPTIONS_B64`, base64url JSON `[{id, name}]`). One that Core can read by now
/// is dropped, so the console shows "permission needed" only while it is true.
fn pending_subscriptions(raw: Option<&str>, readable: &[Value]) -> Vec<Value> {
    let Some(rows) = raw
        .and_then(|r| decode_base64url_no_pad(r.trim()))
        .and_then(|b| fdai_http_runtime::serde_json::from_slice::<Vec<Value>>(&b).ok())
    else {
        return Vec::new();
    };
    rows.iter()
        .filter_map(|row| {
            let id = normalize_guid(row.get("id")?.as_str()?)?;
            if readable.iter().any(|s| s.get("subscriptionId").and_then(Value::as_str) == Some(&id)) {
                return None;
            }
            normalize_arm_subscription_for_proxy(
                &json!({"subscriptionId": id, "displayName": row.get("name"), "state": "Enabled"}),
            )
        })
        .take(crate::observed_subscriptions::MAX_OBSERVED)
        .collect()
}

async fn lookup_role_names_for_subscription(
    arm_base: &str,
    token: &str,
    sub_id: &str,
    oid: &str,
    allow_loopback_test: bool,
) -> Value {
    let assign_url = format!(
        "{arm_base}/subscriptions/{sub_id}/providers/Microsoft.Authorization/roleAssignments?$filter=assignedTo('{oid}')&api-version=2022-04-01"
    );
    let assign_res = match list_arm_paginated(&assign_url, token, allow_loopback_test).await {
        Ok(res) => res,
        Err(err) => {
            let reason = if err.contains("403") {
                "role_assignments_forbidden"
            } else if err.contains("401") {
                "arm_token_unauthorized"
            } else {
                "arm_role_lookup_failed"
            };
            return json!({
                "status": "not-measured",
                "reason": reason,
                "roleNames": [],
            });
        }
    };
    let mut def_ids: Vec<String> = Vec::new();
    for row in &assign_res.rows {
        if let Some(def_id) = row
            .get("properties")
            .and_then(|p| p.get("roleDefinitionId"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| s.starts_with('/'))
        {
            if !def_ids.iter().any(|existing| existing.eq_ignore_ascii_case(def_id)) {
                def_ids.push(def_id.to_string());
            }
        }
    }
    let mut role_names: Vec<String> = Vec::new();
    for def_id in def_ids.iter().take(24) {
        let def_url = format!("{arm_base}{def_id}?api-version=2022-04-01");
        if let Ok(def_val) = send_arm_json(Method::GET, &def_url, token, None).await {
            if let Some(rname) = def_val
                .get("properties")
                .and_then(|p| p.get("roleName"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                role_names.push(rname.to_string());
            }
        }
    }
    json!({
        "status": "measured",
        "reason": Value::Null,
        "roleNames": role_names,
    })
}

async fn acquire_token_with_retry_get(
    state: &AzureInventoryObserverState,
    url: &str,
) -> Result<(String, super::ArgQueryPageResult), String> {
    let allow_loopback = state.config.allow_loopback_test;
    let tok = state.acquire_cached_arm_token(false).await?;
    match list_arm_paginated(url, &tok, allow_loopback).await {
        Ok(res) => Ok((tok, res)),
        Err(err) if err.contains("401") => {
            let refreshed = state.acquire_cached_arm_token(true).await?;
            let res = list_arm_paginated(url, &refreshed, allow_loopback).await?;
            Ok((refreshed, res))
        }
        Err(err) => Err(err),
    }
}

pub(super) async fn handle_azure_scope_subscriptions(
    State(state): State<AzureInventoryObserverState>,
) -> impl IntoResponse {
    let arm_base = state.config.arm_base_url.trim_end_matches('/');
    let subs_url = format!("{arm_base}/subscriptions?api-version=2022-12-01");
    let (token, page_res) = match acquire_token_with_retry_get(&state, &subs_url).await {
        Ok(pair) => pair,
        Err(err) => {
            return (
                StatusCode::BAD_GATEWAY,
                Json(json!({
                    "source": "core-control-plane-uami",
                    "error": "core_arm_subscription_listing_failed",
                    "detail": err,
                })),
            );
        }
    };

    let mut subscriptions: Vec<Value> = page_res
        .rows
        .iter()
        .filter_map(normalize_arm_subscription_for_proxy)
        .collect();

    let oid = extract_jwt_claim_str(&token, "oid").and_then(|s| normalize_guid(&s));
    let token_tid = extract_jwt_claim_str(&token, "tid").and_then(|s| normalize_guid(&s));
    let allow_loopback = state.config.allow_loopback_test;

    let mut roles_by_sub: Map<String, Value> = Map::new();
    let enabled_targets: Vec<(String, Option<String>)> = subscriptions
        .iter()
        .filter(|s| s.get("state").and_then(Value::as_str) == Some("Enabled"))
        .filter_map(|s| {
            let sid = s.get("subscriptionId").and_then(Value::as_str)?.to_string();
            let tid = s.get("tenantId").and_then(Value::as_str).map(String::from);
            Some((sid, tid))
        })
        .take(MAX_ROLE_LOOKUPS_PER_CALL)
        .collect();

    if let Some(oid_ref) = oid.as_deref() {
        let mut results: BTreeMap<String, Value> = BTreeMap::new();
        for (sid, sub_tid) in enabled_targets {
            if let (Some(tt), Some(st)) = (token_tid.as_deref(), sub_tid.as_deref()) {
                if tt != st {
                    results.insert(
                        sid,
                        json!({
                            "status": "not-measured",
                            "reason": "other_tenant_subscription",
                            "roleNames": [],
                        }),
                    );
                    continue;
                }
            }
            let lookup = lookup_role_names_for_subscription(
                arm_base,
                &token,
                &sid,
                oid_ref,
                allow_loopback,
            )
            .await;
            results.insert(sid, lookup);
        }
        for (k, v) in results {
            roles_by_sub.insert(k, v);
        }
    }

    let pending = pending_subscriptions(
        std::env::var("FDAI_PENDING_SUBSCRIPTIONS_B64").ok().as_deref(),
        &subscriptions,
    );
    for sub in pending {
        if let Some(id) = sub.get("subscriptionId").and_then(Value::as_str) {
            roles_by_sub.insert(
                id.to_string(),
                json!({ "status": "measured", "reason": "no_role_assignment", "roleNames": [] }),
            );
        }
        subscriptions.push(sub);
    }

    (
        StatusCode::OK,
        Json(json!({
            "source": "core-control-plane-uami",
            "total": subscriptions.len(),
            "complete": page_res.complete,
            "subscriptions": subscriptions,
            "rolesBySubscription": roles_by_sub,
        })),
    )
}

pub(super) async fn handle_azure_scope_resource_groups(
    State(state): State<AzureInventoryObserverState>,
    Query(query): Query<ScopeResourceGroupsQuery>,
) -> impl IntoResponse {
    let Some(sub_id) = query
        .subscription_id
        .as_deref()
        .and_then(normalize_guid)
    else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({
                "source": "core-control-plane-uami",
                "error": "invalid_subscription_id",
            })),
        );
    };

    let arm_base = state.config.arm_base_url.trim_end_matches('/');
    let rg_url = format!("{arm_base}/subscriptions/{sub_id}/resourcegroups?api-version=2021-04-01");
    match acquire_token_with_retry_get(&state, &rg_url).await {
        Ok((_, page_res)) => {
            let resource_groups: Vec<Value> = page_res
                .rows
                .iter()
                .filter_map(|row| {
                    let name = row.get("name").and_then(Value::as_str)?.trim();
                    if name.is_empty() {
                        return None;
                    }
                    let location = row
                        .get("location")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .unwrap_or("");
                    Some(json!({
                        "name": name,
                        "location": location,
                    }))
                })
                .collect();
            (
                StatusCode::OK,
                Json(json!({
                    "source": "core-control-plane-uami",
                    "subscriptionId": sub_id,
                    "total": resource_groups.len(),
                    "complete": page_res.complete,
                    "resourceGroups": resource_groups,
                })),
            )
        }
        Err(err) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({
                "source": "core-control-plane-uami",
                "subscriptionId": sub_id,
                "error": "core_arm_resource_group_listing_failed",
                "detail": err,
            })),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_guid_validates_strict_format() {
        assert_eq!(
            normalize_guid("00000000-0000-0000-0000-00000000000A").as_deref(),
            Some("00000000-0000-0000-0000-00000000000a")
        );
        assert_eq!(normalize_guid("not-a-guid"), None);
        assert_eq!(normalize_guid("../etc/passwd"), None);
    }

    #[test]
    fn extract_jwt_claim_decodes_oid_and_tid() {
        // Header: {"alg":"none"}, Payload: {"oid":"00000000-0000-0000-0000-000000000011","tid":"00000000-0000-0000-0000-000000000022"}
        let fake_jwt = "eyJhbGciOiJub25lIn0.eyJvaWQiOiIwMDAwMDAwMC0wMDAwLTAwMDAtMDAwMC0wMDAwMDAwMDAwMTEiLCJ0aWQiOiIwMDAwMDAwMC0wMDAwLTAwMDAtMDAwMC0wMDAwMDAwMDAwMjIifQ.sig";
        assert_eq!(
            extract_jwt_claim_str(fake_jwt, "oid").as_deref(),
            Some("00000000-0000-0000-0000-000000000011")
        );
        assert_eq!(
            extract_jwt_claim_str(fake_jwt, "tid").as_deref(),
            Some("00000000-0000-0000-0000-000000000022")
        );
        assert_eq!(extract_jwt_claim_str("malformed", "oid"), None);
    }

    #[test]
    fn normalize_arm_subscription_extracts_id_name_and_state() {
        let row = json!({
            "id": "/subscriptions/00000000-0000-0000-0000-000000000001",
            "subscriptionId": "00000000-0000-0000-0000-000000000001",
            "displayName": "example-prod",
            "state": "Enabled",
            "tenantId": "00000000-0000-0000-0000-000000000099"
        });
        let norm_opt = normalize_arm_subscription_for_proxy(&row);
        assert!(norm_opt.is_some());
        if let Some(norm) = norm_opt {
            assert_eq!(norm["subscriptionId"], json!("00000000-0000-0000-0000-000000000001"));
            assert_eq!(norm["displayName"], json!("example-prod"));
            assert_eq!(norm["state"], json!("Enabled"));
            assert_eq!(norm["tenantId"], json!("00000000-0000-0000-0000-000000000099"));
        }
    }

    #[test]
    fn pending_subscriptions_disappear_once_core_can_read_them() {
        // [{"id":"00000000-0000-0000-0000-00000000000A","name":"Sub A"},
        //  {"id":"00000000-0000-0000-0000-00000000000b","name":"Sub B"},{"id":"bad","name":"x"}]
        let raw = "W3siaWQiOiIwMDAwMDAwMC0wMDAwLTAwMDAtMDAwMC0wMDAwMDAwMDAwMEEiLCJuYW1lIjoiU3ViIEEifSx7ImlkIjoiMDAwMDAwMDAtMDAwMC0wMDAwLTAwMDAtMDAwMDAwMDAwMDBiIiwibmFtZSI6IlN1YiBCIn0seyJpZCI6ImJhZCIsIm5hbWUiOiJ4In1d";
        let all = pending_subscriptions(Some(raw), &[]);
        assert_eq!(all.len(), 2, "an invalid id is dropped");
        assert_eq!(all[0]["displayName"], "Sub A");
        let left = pending_subscriptions(Some(raw), &all[..1]);
        assert_eq!(left.len(), 1);
        assert_eq!(left[0]["displayName"], "Sub B");
        for none in [None, Some(""), Some("%%%"), Some("e30")] {
            assert!(pending_subscriptions(none, &[]).is_empty(), "{none:?}");
        }
    }
}
