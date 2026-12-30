// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Approver-gated installation administration (W2-10): Lifecycle Agent key rotation and
//! installation decommissioning, both audited.

use crate::hub_routes::{err_resp, json_resp, read_json_limited};
use crate::hub_state::{canonical_json_bytes, sha256_hex, HubError, LifecycleHubState, MAX_APPROVAL_BYTES};
use fdai_http_runtime::axum::extract::{Path as AxPath, Request, State};
use fdai_http_runtime::axum::http::StatusCode;
use fdai_http_runtime::axum::response::Response;
use fdai_http_runtime::base64::engine::general_purpose::STANDARD as B64;
use fdai_http_runtime::base64::Engine as _;
use fdai_http_runtime::format_utc_rfc3339_now;
use serde_json::{json, Map, Value};
use std::sync::Arc;

/// Domain-separation prefix for installation key rotation proofs.
pub const KEY_ROTATION_SIGNING_DOMAIN: &str = "fdai.hub.installation-key-rotation.v1\n";
/// Enrollment state recorded for decommissioned installations.
pub const DECOMMISSIONED: &str = "decommissioned";

/// Canonical message both the previous and the new installation key sign to authorise rotation.
#[must_use]
pub fn key_rotation_message(
    installation_id: &str,
    previous_key_id: &str,
    new_key_id: &str,
    new_public_key_b64: &str,
) -> Vec<u8> {
    let mut msg = KEY_ROTATION_SIGNING_DOMAIN.as_bytes().to_vec();
    msg.extend_from_slice(&canonical_json_bytes(&json!({
        "installation_id": installation_id,
        "previous_installation_key_id": previous_key_id,
        "new_installation_key_id": new_key_id,
        "new_public_key_b64": new_public_key_b64,
    })));
    msg
}

fn str_field<'a>(body: &'a Map<String, Value>, key: &str) -> &'a str {
    body.get(key).and_then(Value::as_str).map(str::trim).unwrap_or("")
}

/// Returns `true` when the installation record has been decommissioned.
#[must_use]
pub fn is_decommissioned(enrollment: &str) -> bool {
    enrollment == DECOMMISSIONED
}

pub(crate) async fn handle_rotate_installation_key(
    State(st): State<Arc<LifecycleHubState>>,
    AxPath(inst_id): AxPath<String>,
    req: Request,
) -> Response {
    let req_principal = req.extensions().get::<fdai_http_runtime::VerifiedHubPrincipal>().cloned();
    let (_, body) = match read_json_limited(req, MAX_APPROVAL_BYTES, &st.remote_policy).await {
        Ok(v) => v,
        Err(e) => return err_resp(&e),
    };
    let actor = crate::hub_security_helpers::resolve_request_actor(&st, req_principal.as_ref());
    if str_field(&body, "confirmation") != inst_id {
        return err_resp(&HubError::unprocessable("confirmation_mismatch"));
    }
    let reason = str_field(&body, "reason").to_string();
    if reason.len() < 3 || reason.len() > 512 {
        return err_resp(&HubError::unprocessable("key_rotation_reason_required"));
    }
    let new_pk = str_field(&body, "new_public_key_b64").to_string();
    let Ok(new_pk_bytes) = B64.decode(&new_pk) else {
        return err_resp(&HubError::unprocessable("installation_public_key_invalid"));
    };
    if new_pk_bytes.len() != 32 {
        return err_resp(&HubError::unprocessable("installation_public_key_invalid"));
    }
    let new_kid = sha256_hex(&new_pk_bytes)[..16].to_string();
    let provided_kid = str_field(&body, "new_installation_key_id");
    if !provided_kid.is_empty() && provided_kid != new_kid {
        return err_resp(&HubError::unprocessable("installation_key_id_mismatch"));
    }
    let break_glass = body.get("break_glass").and_then(Value::as_bool).unwrap_or(false);
    if break_glass && reason.len() < 10 {
        return err_resp(&HubError::unprocessable("break_glass_reason_required"));
    }
    let old_sig = str_field(&body, "old_key_signature").to_string();
    let new_sig = str_field(&body, "new_key_signature").to_string();
    let res = st.mutate_and_persist(|draft| {
        let Some(inst) = draft.installations.get_mut(&inst_id) else {
            return Err(HubError::not_found("unknown_installation"));
        };
        if is_decommissioned(&inst.enrollment) {
            return Err(HubError::conflict("installation_decommissioned"));
        }
        let prev_kid = inst.installation_key_id.clone();
        if prev_kid == new_kid {
            return Err(HubError::conflict("installation_key_unchanged"));
        }
        let msg = key_rotation_message(&inst_id, &prev_kid, &new_kid, &new_pk);
        // Proof of possession of the new key is always required.
        if !LifecycleHubState::verify_ed25519_b64(&new_pk, &msg, &new_sig) {
            return Err(HubError::new(403, "new_key_signature_invalid"));
        }
        let old_ok = inst
            .installation_public_key_b64
            .as_deref()
            .is_some_and(|old_pk| LifecycleHubState::verify_ed25519_b64(old_pk, &msg, &old_sig));
        if !old_ok && !break_glass {
            return Err(HubError::new(403, "old_key_signature_required"));
        }
        inst.installation_public_key_b64 = Some(new_pk.clone());
        inst.installation_key_id = new_kid.clone();
        let mode = if old_ok { "old-key-signed" } else { "break-glass" };
        LifecycleHubState::append_audit(
            draft,
            "installation_key_rotated",
            &inst_id,
            &format!("{prev_kid}->{new_kid}:{mode}:by={actor}"),
        );
        Ok(json!({
            "installation_id": inst_id,
            "previous_installation_key_id": prev_kid,
            "installation_key_id": new_kid,
            "authorization": mode,
            "rotated_at": format_utc_rfc3339_now(),
            "rotated_by": actor,
        }))
    });
    match res {
        Ok(v) => json_resp(StatusCode::OK, &v),
        Err(e) => err_resp(&e),
    }
}

pub(crate) async fn handle_decommission_installation(
    State(st): State<Arc<LifecycleHubState>>,
    AxPath(inst_id): AxPath<String>,
    req: Request,
) -> Response {
    let req_principal = req.extensions().get::<fdai_http_runtime::VerifiedHubPrincipal>().cloned();
    let (_, body) = match read_json_limited(req, MAX_APPROVAL_BYTES, &st.remote_policy).await {
        Ok(v) => v,
        Err(e) => return err_resp(&e),
    };
    let actor = crate::hub_security_helpers::resolve_request_actor(&st, req_principal.as_ref());
    if str_field(&body, "confirmation") != format!("decommission {inst_id}") {
        return err_resp(&HubError::unprocessable("confirmation_mismatch"));
    }
    let reason = str_field(&body, "reason").to_string();
    if reason.len() < 3 || reason.len() > 512 {
        return err_resp(&HubError::unprocessable("decommission_reason_required"));
    }
    let res = st.mutate_and_persist(|draft| {
        let Some(inst) = draft.installations.get_mut(&inst_id) else {
            return Err(HubError::not_found("unknown_installation"));
        };
        if is_decommissioned(&inst.enrollment) {
            return Err(HubError::conflict("installation_already_decommissioned"));
        }
        inst.enrollment = String::from(DECOMMISSIONED);
        inst.approved_target_release = None;
        inst.approved_target_edition = None;
        let now_s = format_utc_rfc3339_now();
        let superseded = LifecycleHubState::supersede_open_plans(draft, &inst_id, &now_s);
        draft.entitlement_handoffs.remove(&inst_id);
        LifecycleHubState::append_audit(
            draft,
            "installation_decommissioned",
            &inst_id,
            &format!("by={actor}:superseded_plans={superseded}"),
        );
        Ok(json!({
            "installation_id": inst_id,
            "enrollment": DECOMMISSIONED,
            "superseded_plans": superseded,
            "decommissioned_at": now_s,
            "decommissioned_by": actor,
            "reason": reason,
        }))
    });
    match res {
        Ok(v) => json_resp(StatusCode::OK, &v),
        Err(e) => err_resp(&e),
    }
}
