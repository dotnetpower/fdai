// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Edition upgrade, stencil reconciliation, and transport-only entitlement handoff routes.

use crate::hub_routes::{empty_resp, err_resp, json_resp, read_json_limited};
use crate::hub_state::{
    canonical_json_bytes, compute_edition_diff, edition_requires_entitlement, sha256_hex, HubError,
    LifecycleHubState, MAX_APPROVAL_BYTES, MAX_ENROLLMENT_BYTES,
};
use fdai_http_runtime::axum::extract::{Path as AxPath, Request, State};
use fdai_http_runtime::axum::http::StatusCode;
use fdai_http_runtime::axum::response::Response;
use fdai_http_runtime::format_utc_rfc3339_now;
use serde_json::{json, Value};
use std::sync::Arc;

pub(crate) fn verify_state_signature(
    inst_id: &str,
    reported_at: &str,
    body: &serde_json::Map<String, Value>,
    pk: &str,
    sig: &str,
) -> bool {
    let mut signed_obj = json!({
        "installation_id": inst_id,
        "reported_at": reported_at,
        "current_release": body.get("current_release").and_then(Value::as_str),
        "health": body.get("health").and_then(Value::as_str),
        "schema_revision": body.get("schema_revision").and_then(Value::as_u64),
    });
    for key in [
        "current_edition",
        "database_mode",
        "entitlement_status",
        "observed_workloads",
        "entities",
        "active_command_ids",
        "command_block_reason",
    ] {
        if let Some(val) = body.get(key) {
            if !val.is_null() {
                signed_obj[key] = val.clone();
            }
        }
    }
    LifecycleHubState::verify_ed25519_b64(pk, &canonical_json_bytes(&signed_obj), sig)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn verify_report_signature_and_stencil_rollback(
    inst_id: &str,
    plan_id: &str,
    attempt: u64,
    outcome: &str,
    reason_code: &str,
    exact_digest: Option<&str>,
    reported_at: &str,
    body: &serde_json::Map<String, Value>,
    pk: &str,
    sig: &str,
) -> Result<Option<Value>, HubError> {
    let mut signed_body = json!({
        "installation_id": inst_id,
        "plan_id": plan_id,
        "attempt": attempt,
        "outcome": outcome,
        "reason_code": reason_code,
        "exact_plan_digest": exact_digest,
        "reported_at": reported_at,
    });
    for key in [
        "observed_edition",
        "observed_entitlement_status",
        "observed_schema_revision",
        "observed_health",
    ] {
        if let Some(val) = body.get(key) {
            if !val.is_null() {
                signed_body[key] = val.clone();
            }
        }
    }
    if !LifecycleHubState::verify_ed25519_b64(pk, &canonical_json_bytes(&signed_body), sig) {
        return Err(HubError::new(403, "invalid_agent_signature"));
    }
    if let Some(srb) = body.get("stencil_rollback_readback") {
        let (Some(restored_ed), Some(restored_env), Some(proof_sig)) = (
            srb.get("restored_edition").and_then(Value::as_str),
            srb.get("restored_stencil_env"),
            srb.get("signature").and_then(Value::as_str),
        ) else {
            return Err(HubError::unprocessable("invalid_stencil_rollback_readback"));
        };
        if outcome != "rolled-back" || reason_code != "health_check_failed_rolled_back" || exact_digest.is_none() {
            return Err(HubError::unprocessable("invalid_stencil_rollback_readback"));
        }
        let proof = canonical_json_bytes(&json!({
            "schema": "fdai.lifecycle.stencil-rollback-readback.v1",
            "installation_id": inst_id,
            "plan_id": plan_id,
            "exact_plan_digest": exact_digest,
            "attempt": attempt,
            "reported_at": reported_at,
            "restored_edition": restored_ed,
            "restored_stencil_env": restored_env,
        }));
        if !LifecycleHubState::verify_ed25519_b64(pk, &proof, proof_sig) {
            return Err(HubError::new(403, "invalid_stencil_rollback_readback_signature"));
        }
        return Ok(Some(json!({
            "restored_edition": restored_ed,
            "restored_stencil_env": restored_env,
        })));
    }
    Ok(None)
}

pub(crate) fn apply_reported_edition_and_topology(
    inst: &mut crate::hub_state::InstallationRecord,
    body: &serde_json::Map<String, Value>,
) {
    if let Some(ed) = body
        .get("current_edition")
        .and_then(Value::as_str)
        .and_then(fdai_contracts::console_menu_catalog::normalize_edition_id)
    {
        inst.current_edition = Some(ed.to_string());
    }
    if let Some(es) = body
        .get("entitlement_status")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| matches!(*s, "lite-free" | "carrier-staged" | "active-full" | "trial-active" | "not-activated"))
    {
        inst.entitlement_status = Some(es.to_string());
    }
    if let Some(dm) = body
        .get("database_mode")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| matches!(*s, "managed" | "self-hosted"))
    {
        inst.database_mode = Some(dm.to_string());
    }
    if let Some(arr) = body.get("observed_workloads").and_then(Value::as_array) {
        let cleaned: Vec<String> = arr
            .iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|s| {
                matches!(
                    *s,
                    "core-control-plane"
                        | "operator-service"
                        | "console-v1"
                        | "isolated-executor"
                        | "document-ingestion-api"
                        | "document-processing-worker"
                )
            })
            .map(String::from)
            .collect();
        if !cleaned.is_empty() {
            inst.observed_workloads = cleaned;
        }
    }
    if let Some(arr) = body.get("active_command_ids").and_then(Value::as_array) {
        let mut ids: Vec<String> = arr
            .iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|s| {
                !s.is_empty()
                    && s.len() <= 128
                    && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
            })
            .take(64)
            .map(String::from)
            .collect();
        ids.sort();
        ids.dedup();
        inst.applied_command_ids = ids;
    }
    if let Some(val) = body.get("command_block_reason") {
        inst.command_block_reason = val
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.len() <= 256 && !s.bytes().any(|b| b < 0x20 || b == 0x7f))
            .map(String::from);
    }
}

pub(crate) async fn handle_entitlement_handoff(
    State(st): State<Arc<LifecycleHubState>>,
    AxPath(inst_id): AxPath<String>,
) -> Response {
    let guard = match st.data.read() {
        Ok(g) => g,
        Err(_) => return err_resp(&HubError::unavailable("storage_unavailable")),
    };
    if !guard.installations.contains_key(&inst_id) {
        return err_resp(&HubError::not_found("unknown_installation"));
    }
    let Some(carrier) = guard.entitlement_handoffs.get(&inst_id) else {
        return empty_resp(StatusCode::NO_CONTENT);
    };
    json_resp(StatusCode::OK, carrier)
}

/// Default maximum entitlement handoff lifetime (days).
pub const DEFAULT_ENTITLEMENT_HANDOFF_MAX_DAYS: u64 = 90;

/// Maximum handoff lifetime from `FDAI_LIFECYCLE_HUB_ENTITLEMENT_HANDOFF_MAX_DAYS` (1..=90).
#[must_use]
pub fn entitlement_handoff_max_secs() -> u64 {
    std::env::var("FDAI_LIFECYCLE_HUB_ENTITLEMENT_HANDOFF_MAX_DAYS")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|d| *d >= 1)
        .unwrap_or(DEFAULT_ENTITLEMENT_HANDOFF_MAX_DAYS)
        .min(DEFAULT_ENTITLEMENT_HANDOFF_MAX_DAYS)
        * 86_400
}

pub(crate) async fn handle_post_entitlement_handoff(
    State(st): State<Arc<LifecycleHubState>>,
    AxPath(inst_id): AxPath<String>,
    req: Request,
) -> Response {
    let req_principal = req
        .extensions()
        .get::<fdai_http_runtime::VerifiedHubPrincipal>()
        .cloned();
    // `read_json_limited` already enforces the mutation-origin (CSRF) check.
    let (_headers, body) = match read_json_limited(req, MAX_APPROVAL_BYTES, &st.remote_policy).await {
        Ok(v) => v,
        Err(e) => return err_resp(&e),
    };
    let carrier_payload = body.get("carrier_b64").and_then(Value::as_str).unwrap_or("").trim();
    let tier = body.get("tier").and_then(Value::as_str).unwrap_or("enterprise").trim();
    if carrier_payload.is_empty() {
        return err_resp(&HubError::unprocessable("entitlement_carrier_required"));
    }
    if let Err(e) = crate::hub_security_helpers::validate_carrier_b64(carrier_payload) {
        return err_resp(&e);
    }
    let actor = crate::hub_security_helpers::resolve_request_actor(&st, req_principal.as_ref());
    let now_s = format_utc_rfc3339_now();
    let now_u = crate::hub_state::now_unix_secs();
    let max_expiry_u = now_u.saturating_add(entitlement_handoff_max_secs());
    let expires_at = match body.get("expires_at").and_then(Value::as_str) {
        Some(raw) => {
            let trimmed = raw.trim();
            match crate::hub_state::parse_rfc3339_to_unix(trimmed) {
                Some(u) if u > now_u => {
                    // W2-12: clamp to the configured maximum handoff lifetime.
                    crate::hub_state::format_unix_rfc3339(u.min(max_expiry_u))
                }
                _ => return err_resp(&HubError::unprocessable("entitlement_expiry_invalid")),
            }
        }
        None => crate::hub_state::format_unix_rfc3339(now_u.saturating_add(30 * 86_400).min(max_expiry_u)),
    };
    let v2 = crate::hub_planner::signature_v2_enabled();
    let mut unsigned = json!({
        "installation_id": inst_id,
        "tier": tier,
        "carrier_b64": carrier_payload,
        "issued_at": now_s,
        "expires_at": expires_at,
        "hub_key_id": st.hub_key_id,
    });
    if v2 {
        unsigned["signature_domain"] = json!(crate::hub_planner::HANDOFF_SIGNATURE_DOMAIN_V2);
    }
    let canon = canonical_json_bytes(&unsigned);
    let sig = if v2 {
        st.sign_b64(&crate::hub_planner::domain_tagged_signing_input(
            crate::hub_planner::HANDOFF_SIGNATURE_DOMAIN_V2,
            &canon,
        ))
    } else {
        st.sign_b64(&canon)
    };
    let mut signed = json!({
        "installation_id": inst_id,
        "tier": tier,
        "carrier_b64": carrier_payload,
        "issued_at": now_s,
        "expires_at": expires_at,
        "hub_key_id": st.hub_key_id,
        "staged_by": actor,
        "signature": sig,
    });
    if v2 {
        signed["signature_domain"] = json!(crate::hub_planner::HANDOFF_SIGNATURE_DOMAIN_V2);
    }
    // If rotating in remote mode via a second operator bearer token, verify the distinct human principal
    // BEFORE acquiring the write lock.
    let mut verified_second_approver: Option<String> = None;
    if st.remote_policy.is_remote_mode() {
        if let Some(tok) = body
            .get("rotation_receipt")
            .and_then(|r| r.get("approver_token"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let auth_hdr = if tok.starts_with("Bearer ") {
                tok.to_string()
            } else {
                format!("Bearer {tok}")
            };
            let mut approver_headers = fdai_http_runtime::axum::http::HeaderMap::new();
            if let Ok(hv) = fdai_http_runtime::axum::http::HeaderValue::from_str(&auth_hdr) {
                approver_headers.insert(fdai_http_runtime::axum::http::header::AUTHORIZATION, hv);
            }
            if let Ok(Some(second)) = fdai_http_runtime::hub_security::enforce_hub_remote_auth_principal(
                &st.authenticator,
                &st.remote_policy,
                &approver_headers,
                &fdai_http_runtime::axum::http::Method::POST,
                &format!("/v1/installations/{inst_id}/entitlement-handoff"),
                false,
            )
            .await
            {
                let same_sub = req_principal
                    .as_ref()
                    .is_some_and(|p| p.subject_id.eq_ignore_ascii_case(&second.subject_id));
                let second_actor =
                    crate::hub_security_helpers::resolve_request_actor(&st, Some(&second));
                if !same_sub
                    && second.principal_kind == fdai_http_runtime::OperatorPrincipalKind::Human
                    && !second_actor.eq_ignore_ascii_case(&actor)
                {
                    verified_second_approver = Some(second_actor);
                }
            }
        }
    }

    let result = st.mutate_and_persist(|draft| {
        if !draft.installations.contains_key(&inst_id) {
            return Err(HubError::not_found("unknown_installation"));
        }
        if let Some(existing) = draft.entitlement_handoffs.get(&inst_id).cloned() {
            let same_carrier = existing.get("carrier_b64").and_then(Value::as_str) == Some(carrier_payload)
                && existing.get("tier").and_then(Value::as_str) == Some(tier);
            if same_carrier {
                return Ok((StatusCode::OK, existing));
            }
            let receipt = body.get("rotation_receipt").and_then(Value::as_object);
            let prev_sig_ok = receipt
                .and_then(|r| r.get("previous_signature").and_then(Value::as_str))
                .is_some_and(|ps| existing.get("signature").and_then(Value::as_str) == Some(ps));
            let reason_ok = receipt
                .and_then(|r| r.get("reason").and_then(Value::as_str))
                .map(str::trim)
                .is_some_and(|rs| rs.len() >= 3);
            let approver_ok = if st.remote_policy.is_remote_mode() {
                let server_conf_ok = receipt
                    .and_then(|r| r.get("confirmation_plan_id").and_then(Value::as_str))
                    .is_some_and(|pid| {
                        draft.confirmations.iter().any(|c| {
                            c.installation_id == inst_id
                                && c.plan_id == pid
                                && c.status == "confirmed"
                                && c.decided_by
                                    .as_deref()
                                    .is_some_and(|d| !d.is_empty() && !d.eq_ignore_ascii_case(&actor))
                        })
                    });
                verified_second_approver.is_some() || server_conf_ok
            } else {
                let staged_by = existing.get("staged_by").and_then(Value::as_str);
                receipt
                    .and_then(|r| r.get("approved_by").and_then(Value::as_str))
                    .map(str::trim)
                    .is_some_and(|ab| {
                        !ab.is_empty()
                            && ab != actor
                            && staged_by.is_none_or(|sb| !sb.eq_ignore_ascii_case(ab))
                    })
            };
            if !(prev_sig_ok && approver_ok && reason_ok) {
                return Err(HubError::conflict("entitlement_rotation_receipt_required"));
            }
            LifecycleHubState::append_audit(draft, "entitlement_handoff_rotated", &inst_id, tier);
        } else {
            LifecycleHubState::append_audit(draft, "entitlement_handoff_staged", &inst_id, tier);
        }
        draft.entitlement_handoffs.insert(inst_id.clone(), signed.clone());
        if let Some(inst) = draft.installations.get_mut(&inst_id) {
            if inst.entitlement_status.as_deref() != Some("active-full") {
                inst.entitlement_status = Some(String::from("carrier-staged"));
            }
        }
        let _ = st.evaluate_and_plan_locked(draft, &inst_id);
        Ok((StatusCode::CREATED, signed.clone()))
    });
    match result {
        Ok((code, payload)) => json_resp(code, &payload),
        Err(e) => err_resp(&e),
    }
}

pub(crate) async fn handle_get_edition_upgrade_readiness(
    State(st): State<Arc<LifecycleHubState>>,
    AxPath(inst_id): AxPath<String>,
) -> Response {
    let guard = match st.data.read() {
        Ok(g) => g,
        Err(_) => return err_resp(&HubError::unavailable("storage_unavailable")),
    };
    let Some(inst) = guard.installations.get(&inst_id) else {
        return err_resp(&HubError::not_found("unknown_installation"));
    };
    let current_ed = inst
        .current_edition
        .as_deref()
        .unwrap_or(fdai_contracts::console_menu_catalog::EDITION_LITE_ID);
    let handoff = guard.entitlement_handoffs.get(&inst_id);
    let entitlement_staged = handoff.is_some();
    let entitlement_active = inst.entitlement_status.as_deref() == Some("active-full");
    let open_plan = guard
        .plans
        .values()
        .find(|p| p.installation_id == inst_id && p.is_open())
        .map(|p| {
            let latest_report = p.reports.last().map(|r| {
                json!({
                    "attempt": r.attempt,
                    "outcome": r.outcome,
                    "reason_code": r.reason_code,
                    "summary": r.summary,
                    "reported_at": r.reported_at,
                })
            });
            json!({
                "plan_id": p.plan_id,
                "plan_type": p.plan_type,
                "sequence": p.sequence,
                "target_release_id": p.target_release_id,
                "target_edition": p.target_edition,
                "expires_at": p.expires_at,
                "status": p.derived_status(),
                "latest_report": latest_report,
            })
        });
    let pending_release_upgrade = guard
        .plans
        .values()
        .find(|p| p.installation_id == inst_id && p.is_open() && p.plan_type == "upgrade")
        .map(|p| p.target_release_id.clone());
    let release_hub_url = guard
        .release_connection
        .configured_endpoint
        .clone()
        .filter(|s| !s.is_empty());
    let runtime = if inst
        .entities
        .iter()
        .any(|e| e.entity_id.contains("aks") || e.entity_id.contains("k8s"))
    {
        "aks"
    } else {
        "aca"
    };
    let observed_set: std::collections::BTreeSet<&str> = if inst.observed_workloads.is_empty() {
        ["core-control-plane", "operator-service", "console-v1"]
            .into_iter()
            .collect()
    } else {
        inst.observed_workloads.iter().map(String::as_str).collect()
    };
    let candidates: Vec<Value> = [
        fdai_contracts::console_menu_catalog::EDITION_LITE_ID,
        fdai_contracts::console_menu_catalog::EDITION_STANDARD_ID,
        fdai_contracts::console_menu_catalog::EDITION_ENTERPRISE_ID,
        fdai_contracts::console_menu_catalog::ROLE_SRE_AGENT_ID,
        fdai_contracts::console_menu_catalog::ROLE_CHANGE_MANAGEMENT_ID,
        fdai_contracts::console_menu_catalog::ROLE_SECURITY_WATCH_ID,
        fdai_contracts::console_menu_catalog::ROLE_FINOPS_COST_ID,
    ]
    .iter()
    .map(|ed| {
        let mut diff = compute_edition_diff(Some(current_ed), ed);
        let req_workloads = crate::hub_state::required_workloads_for_edition(ed);
        let missing_workloads: Vec<&str> = req_workloads
            .iter()
            .copied()
            .filter(|w| !observed_set.contains(w))
            .collect();
        let topology_ready = missing_workloads.is_empty();
        if let Some(obj) = diff.as_object_mut() {
            let needs_ent = edition_requires_entitlement(ed);
            obj.insert(String::from("is_current"), Value::Bool(*ed == current_ed));
            obj.insert(
                String::from("ready_for_direct_upgrade"),
                Value::Bool(!needs_ent || entitlement_staged || entitlement_active),
            );
            obj.insert(String::from("missing_workloads"), json!(missing_workloads));
            obj.insert(String::from("topology_ready"), Value::Bool(topology_ready));
        }
        diff
    })
    .collect();
    json_resp(
        StatusCode::OK,
        &json!({
            "installation_id": inst_id,
            "current_edition": inst.current_edition,
            "effective_current_edition": current_ed,
            "desired_edition": inst.desired_edition,
            "approved_target_edition": inst.approved_target_edition,
            "database_mode": inst.database_mode,
            "managed_db_warning": inst.database_mode.as_deref() == Some("self-hosted"),
            "observed_workloads": observed_set.into_iter().collect::<Vec<_>>(),
            "entitlement_status": inst.entitlement_status,
            "entitlement_staged": entitlement_staged,
            "entitlement_handoff": handoff.map(|h| json!({
                "tier": h.get("tier"),
                "issued_at": h.get("issued_at"),
                "expires_at": h.get("expires_at"),
                "signature": h.get("signature"),
            })),
            "agent_enrolled": inst.installation_public_key_b64.is_some(),
            "runtime": runtime,
            "release_hub_url": release_hub_url,
            "pending_release_upgrade": pending_release_upgrade,
            "last_evaluation": inst.last_evaluation,
            "open_plan": open_plan,
            "candidates": candidates,
        }),
    )
}

pub(crate) async fn handle_post_edition_upgrade(
    State(st): State<Arc<LifecycleHubState>>,
    AxPath(inst_id): AxPath<String>,
    req: Request,
) -> Response {
    let req_principal = req
        .extensions()
        .get::<fdai_http_runtime::VerifiedHubPrincipal>()
        .cloned();
    let (_headers, body) = match read_json_limited(req, MAX_APPROVAL_BYTES, &st.remote_policy).await {
        Ok(v) => v,
        Err(e) => return err_resp(&e),
    };
    let actor = crate::hub_security_helpers::resolve_request_actor(&st, req_principal.as_ref());
    let raw_target = body
        .get("target_edition")
        .or_else(|| body.get("edition"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let Some(target_ed) = fdai_contracts::console_menu_catalog::normalize_edition_id(raw_target) else {
        return err_resp(&HubError::unprocessable("invalid_edition"));
    };
    let confirmation = body.get("confirmation").and_then(Value::as_str).unwrap_or("").trim();
    if confirmation != inst_id {
        return err_resp(&HubError::unprocessable("confirmation_mismatch"));
    }
    let allow_trial_watermark = body
        .get("allow_trial_watermark")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let override_maintenance_window = body
        .get("override_maintenance_window")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let custom_panels: Vec<String> = body
        .get("enabled_panel_ids")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();
    if !custom_panels.is_empty() {
        let valid: std::collections::BTreeSet<&str> =
            fdai_contracts::console_menu_catalog::all_catalog_panel_ids()
                .into_iter()
                .collect();
        if !custom_panels.iter().all(|p| valid.contains(p.as_str())) {
            return err_resp(&HubError::unprocessable("invalid_custom_stencil_panels"));
        }
    }
    let reason = body
        .get("reason")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("operator_approved_edition_upgrade");

    let inline_carrier = body
        .get("carrier_b64")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(carrier_b64) = inline_carrier {
        if let Err(e) = crate::hub_security_helpers::validate_carrier_b64(carrier_b64) {
            return err_resp(&e);
        }
    }
    let validated_expires_at = match body.get("expires_at").and_then(Value::as_str) {
        Some(raw) => {
            let trimmed = raw.trim();
            if crate::hub_state::parse_rfc3339_to_unix(trimmed)
                .is_none_or(|u| u <= crate::hub_state::now_unix_secs())
            {
                return err_resp(&HubError::unprocessable("entitlement_expiry_invalid"));
            }
            Some(trimmed.to_string())
        }
        None => None,
    };

    let res = st.mutate_and_persist(|draft| {
        if !draft.installations.contains_key(&inst_id) {
            return Err(HubError::not_found("unknown_installation"));
        }

        if let Some(carrier_b64) = inline_carrier {
            let tier = body.get("tier").and_then(Value::as_str).unwrap_or("enterprise").trim();
            let existing_same = draft.entitlement_handoffs.get(&inst_id).is_some_and(|e| {
                e.get("carrier_b64").and_then(Value::as_str) == Some(carrier_b64)
                    && e.get("tier").and_then(Value::as_str) == Some(tier)
            });
            if draft.entitlement_handoffs.contains_key(&inst_id) && !existing_same {
                return Err(HubError::conflict("entitlement_rotation_receipt_required"));
            }
            if !existing_same {
                let now_s = format_utc_rfc3339_now();
                let expires_at = validated_expires_at.clone().unwrap_or_else(|| {
                    crate::hub_state::format_unix_rfc3339(
                        crate::hub_state::now_unix_secs().saturating_add(30 * 86_400),
                    )
                });
                let v2 = crate::hub_planner::signature_v2_enabled();
                let mut unsigned = json!({
                    "installation_id": inst_id,
                    "tier": tier,
                    "carrier_b64": carrier_b64,
                    "issued_at": now_s,
                    "expires_at": expires_at,
                    "hub_key_id": st.hub_key_id,
                });
                if v2 {
                    unsigned["signature_domain"] = json!(crate::hub_planner::HANDOFF_SIGNATURE_DOMAIN_V2);
                }
                let canon = canonical_json_bytes(&unsigned);
                let sig = if v2 {
                    st.sign_b64(&crate::hub_planner::domain_tagged_signing_input(
                        crate::hub_planner::HANDOFF_SIGNATURE_DOMAIN_V2,
                        &canon,
                    ))
                } else {
                    st.sign_b64(&canon)
                };
                let mut signed = json!({
                    "installation_id": inst_id,
                    "tier": tier,
                    "carrier_b64": carrier_b64,
                    "issued_at": now_s,
                    "expires_at": expires_at,
                    "hub_key_id": st.hub_key_id,
                    "staged_by": actor,
                    "signature": sig,
                });
                if v2 {
                    signed["signature_domain"] = json!(crate::hub_planner::HANDOFF_SIGNATURE_DOMAIN_V2);
                }
                draft.entitlement_handoffs.insert(inst_id.clone(), signed);
                LifecycleHubState::append_audit(draft, "entitlement_handoff_staged", &inst_id, tier);
            }
        }

        let has_staged = draft.entitlement_handoffs.contains_key(&inst_id);
        let current_ed = {
            let Some(inst) = draft.installations.get(&inst_id) else {
                return Err(HubError::not_found("unknown_installation"));
            };
            if inst.current_edition.as_deref() == Some(target_ed) {
                return Err(HubError::conflict("edition_already_active"));
            }
            let has_entitlement = has_staged
                || inst.entitlement_status.as_deref() == Some("active-full")
                || allow_trial_watermark;
            if edition_requires_entitlement(target_ed) && !has_entitlement {
                return Err(HubError::unprocessable("entitlement_required_for_enterprise"));
            }
            inst.current_edition.clone()
        };

        if let Some(inst) = draft.installations.get_mut(&inst_id) {
            inst.desired_edition = Some(target_ed.to_string());
            inst.approved_target_edition = Some(target_ed.to_string());
            inst.allow_trial_watermark_upgrade = allow_trial_watermark;
            inst.override_maintenance_window = override_maintenance_window;
            inst.desired_stencil_panels = custom_panels.clone();
            if has_staged && inst.entitlement_status.as_deref() != Some("active-full") {
                inst.entitlement_status = Some(String::from("carrier-staged"));
            }
        }
        LifecycleHubState::append_audit(
            draft,
            "edition_upgrade_approved",
            &inst_id,
            &format!("{}->{}:{}", current_ed.as_deref().unwrap_or("unknown"), target_ed, reason),
        );
        let eval = st.evaluate_and_plan_locked(draft, &inst_id)?;
        let open_plan = draft
            .plans
            .values()
            .find(|p| p.installation_id == inst_id && p.is_open())
            .map(|p| {
                json!({
                    "plan_id": p.plan_id,
                    "plan_type": p.plan_type,
                    "sequence": p.sequence,
                    "target_edition": p.target_edition,
                    "target_stencil_env": p.target_stencil_env,
                    "expires_at": p.expires_at,
                    "exact_plan_digest": p.exact_plan_digest,
                })
            });
        let diff = compute_edition_diff(current_ed.as_deref(), target_ed);
        Ok(json!({
            "installation_id": inst_id,
            "current_edition": current_ed,
            "desired_edition": target_ed,
            "diff": diff,
            "evaluation": eval,
            "open_plan": open_plan,
        }))
    });
    match res {
        Ok(payload) => json_resp(StatusCode::OK, &payload),
        Err(e) => err_resp(&e),
    }
}

pub(crate) async fn handle_stencil_state_put(
    State(st): State<Arc<LifecycleHubState>>,
    AxPath(inst_id): AxPath<String>,
    req: Request,
) -> Response {
    let (_headers, body) = match read_json_limited(req, MAX_ENROLLMENT_BYTES, &st.remote_policy).await {
        Ok(v) => v,
        Err(e) => return err_resp(&e),
    };
    if body.contains_key("pinned_grant_id")
        || body.contains_key("pinned_grant_revision")
        || body.contains_key("pinned_grant_scope_digest")
    {
        return err_resp(&HubError::unprocessable("server_pinned_grant_fields_forbidden"));
    }
    let rec = json!({
        "installation_id": inst_id,
        "state": Value::Object(body),
        "updated_at": format_utc_rfc3339_now(),
    });
    let res = st.mutate_and_persist(|draft| {
        draft.stencil_states.insert(inst_id.clone(), rec.clone());
        LifecycleHubState::append_audit(draft, "stencil_state_saved", &inst_id, "put");
        Ok(())
    });
    match res {
        Ok(()) => json_resp(StatusCode::OK, &rec),
        Err(e) => err_resp(&e),
    }
}

pub(crate) async fn handle_stencil_readiness_get(
    State(st): State<Arc<LifecycleHubState>>,
    AxPath(inst_id): AxPath<String>,
) -> Response {
    let guard = match st.data.read() {
        Ok(g) => g,
        Err(_) => return err_resp(&HubError::unavailable("storage_unavailable")),
    };
    let val = guard.stencil_states.get(&inst_id);
    let inst = guard.installations.get(&inst_id);
    if val.is_none() && inst.is_none() {
        return err_resp(&HubError::not_found("stencil_state_not_found"));
    }
    let desired = inst
        .and_then(|i| i.desired_edition.as_deref())
        .or_else(|| val.and_then(|v| v.pointer("/state/selected_stencil_id").and_then(Value::as_str)));
    let needs_entitlement = desired.is_some_and(edition_requires_entitlement);
    let entitlement_ready = !needs_entitlement
        || guard.entitlement_handoffs.contains_key(&inst_id)
        || inst.is_some_and(|i| {
            i.entitlement_status.as_deref() == Some("active-full") || i.allow_trial_watermark_upgrade
        });
    let agent_ready = inst.is_none_or(|i| !i.entities.is_empty());
    let ready = entitlement_ready && agent_ready;
    let blocker = if !entitlement_ready {
        Some("entitlement_required_for_enterprise")
    } else if !agent_ready {
        Some("no_managed_entity")
    } else {
        None
    };
    json_resp(
        StatusCode::OK,
        &json!({
            "installation_id": inst_id,
            "ready": ready,
            "blocker_code": blocker,
            "current_edition": inst.and_then(|i| i.current_edition.as_deref()),
            "desired_edition": desired,
            "entitlement_ready": entitlement_ready,
            "state": val,
        }),
    )
}

pub(crate) async fn handle_stencil_reconcile_post(
    State(st): State<Arc<LifecycleHubState>>,
    AxPath(inst_id): AxPath<String>,
    req: Request,
) -> Response {
    let (_headers, body) = match read_json_limited(req, MAX_ENROLLMENT_BYTES, &st.remote_policy).await {
        Ok(v) => v,
        Err(e) => return err_resp(&e),
    };
    let input_digest = sha256_hex(&canonical_json_bytes(&Value::Object(body.clone())));
    let res = st.mutate_and_persist(|draft| {
        if !draft.stencil_states.contains_key(&inst_id) && !draft.installations.contains_key(&inst_id) {
            return Err(HubError::not_found("stencil_state_not_found"));
        }
        let selected_stencil = body
            .get("selected_stencil_id")
            .or_else(|| body.get("target_edition"))
            .and_then(Value::as_str)
            .or_else(|| {
                draft
                    .stencil_states
                    .get(&inst_id)
                    .and_then(|v| v.pointer("/state/selected_stencil_id").and_then(Value::as_str))
            })
            .map(String::from);
        if let (Some(raw_sel), Some(inst)) =
            (selected_stencil.as_deref(), draft.installations.get_mut(&inst_id))
        {
            if let Some(canon) = fdai_contracts::console_menu_catalog::normalize_edition_id(raw_sel) {
                inst.desired_edition = Some(canon.to_string());
            }
        }
        let evaluation = if draft.installations.contains_key(&inst_id) {
            st.evaluate_and_plan_locked(draft, &inst_id).ok()
        } else {
            None
        };
        let rec = json!({
            "installation_id": inst_id,
            "reconciled": true,
            "input_digest": input_digest,
            "reconciled_at": format_utc_rfc3339_now(),
            "evaluation": evaluation,
        });
        LifecycleHubState::append_audit(draft, "stencil_reconciled", &inst_id, "reconcile");
        Ok(rec)
    });
    match res {
        Ok(rec) => json_resp(StatusCode::OK, &rec),
        Err(e) => err_resp(&e),
    }
}
