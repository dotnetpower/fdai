// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Lifecycle commands (suppression window, authority lowering, break-glass / kill switch):
//! strict validation, idempotent `command_id`, bounded break-glass windows, and the signed
//! agent-pull delivery channel `GET /v1/installations/{id}/commands/active` (W2-4).

use crate::hub_routes::{err_resp, json_resp, read_json_limited};
use crate::hub_state::{
    canonical_json_bytes, format_unix_rfc3339, now_unix_secs, parse_rfc3339_to_unix, sha256_hex,
    HubError, LifecycleCommandRecord, LifecycleHubState, MAX_APPROVAL_BYTES,
};
use fdai_http_runtime::axum::extract::{Path as AxPath, Request, State};
use fdai_http_runtime::axum::http::StatusCode;
use fdai_http_runtime::axum::response::Response;
use fdai_http_runtime::format_utc_rfc3339_now;
use serde_json::{json, Map, Value};
use std::sync::Arc;

/// Domain-separation prefix for the signed agent command bundle.
pub const LIFECYCLE_COMMANDS_SIGNING_DOMAIN: &str = "fdai.hub.lifecycle-commands.v1\n";
/// Default upper bound for a break-glass window (hours).
pub const DEFAULT_BREAK_GLASS_MAX_HOURS: u64 = 24;
const ALLOWED_BYPASS_SCOPES: [&str; 3] = ["maintenance-window", "suppression-window", "version-range"];
const ALLOWED_TARGET_MODES: [&str; 1] = ["shadow"];
const ALLOWED_TARGET_AUTONOMY: [&str; 2] = ["shadow", "hil"];

/// Break-glass window cap from `FDAI_LIFECYCLE_HUB_BREAK_GLASS_MAX_HOURS` (1..=24, default 24).
#[must_use]
pub fn break_glass_max_secs() -> u64 {
    let hours = std::env::var("FDAI_LIFECYCLE_HUB_BREAK_GLASS_MAX_HOURS")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|h| *h >= 1)
        .unwrap_or(DEFAULT_BREAK_GLASS_MAX_HOURS)
        .min(DEFAULT_BREAK_GLASS_MAX_HOURS);
    hours * 3600
}

fn is_safe_token(raw: &str, max_len: usize) -> bool {
    !raw.is_empty()
        && raw.len() <= max_len
        && raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
}

fn optional_enum(
    body: &Map<String, Value>,
    key: &str,
    allowed: &[&str],
) -> Result<Option<String>, HubError> {
    match body.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => {
            let t = s.trim();
            if t.is_empty() {
                Ok(None)
            } else if allowed.contains(&t) {
                Ok(Some(t.to_string()))
            } else {
                Err(HubError::unprocessable("command_enum_invalid"))
            }
        }
        Some(_) => Err(HubError::unprocessable("command_enum_invalid")),
    }
}

/// Validate a lifecycle command request body and build the record (without persisting).
pub(crate) fn build_command_record(
    inst_id: &str,
    body: &Map<String, Value>,
    actor: String,
    now_u: u64,
) -> Result<LifecycleCommandRecord, HubError> {
    let kind = body.get("kind").and_then(Value::as_str).unwrap_or("");
    if !matches!(kind, "suppression-window" | "authority-lowering" | "break-glass") {
        return Err(HubError::unprocessable("command_invalid"));
    }
    if body.get("confirmation").and_then(Value::as_str).unwrap_or("") != inst_id {
        return Err(HubError::unprocessable("confirmation_mismatch"));
    }
    let starts_at = body
        .get("starts_at")
        .and_then(Value::as_str)
        .map(str::trim)
        .map(String::from)
        .unwrap_or_else(|| format_unix_rfc3339(now_u));
    let expires_at = body
        .get("expires_at")
        .and_then(Value::as_str)
        .map(str::trim)
        .map(String::from)
        .unwrap_or_else(|| format_unix_rfc3339(now_u.saturating_add(3600)));
    let (Some(start_u), Some(exp_u)) = (parse_rfc3339_to_unix(&starts_at), parse_rfc3339_to_unix(&expires_at)) else {
        return Err(HubError::unprocessable("command_invalid"));
    };
    if exp_u <= start_u || exp_u <= now_u {
        return Err(HubError::unprocessable("command_window_invalid"));
    }
    if kind == "break-glass" && exp_u.saturating_sub(start_u.max(now_u)) > break_glass_max_secs() {
        return Err(HubError::unprocessable("break_glass_window_too_long"));
    }
    let target_mode = optional_enum(body, "target_mode", &ALLOWED_TARGET_MODES)?;
    let target_autonomy = optional_enum(body, "target_autonomy", &ALLOWED_TARGET_AUTONOMY)?;
    let engage_kill_switch = match body.get("engage_kill_switch") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => return Err(HubError::unprocessable("command_invalid")),
    };
    let mut bypass_scopes: Vec<String> = Vec::new();
    match body.get("bypass_scopes") {
        None | Some(Value::Null) => {}
        Some(Value::Array(items)) => {
            for item in items {
                let Some(s) = item.as_str().map(str::trim) else {
                    return Err(HubError::unprocessable("command_bypass_scope_invalid"));
                };
                if !ALLOWED_BYPASS_SCOPES.contains(&s) {
                    return Err(HubError::unprocessable("command_bypass_scope_invalid"));
                }
                if !bypass_scopes.iter().any(|b| b == s) {
                    bypass_scopes.push(s.to_string());
                }
            }
        }
        Some(_) => return Err(HubError::unprocessable("command_bypass_scope_invalid")),
    }
    if kind != "break-glass" && !bypass_scopes.is_empty() {
        return Err(HubError::unprocessable("command_bypass_requires_break_glass"));
    }
    if kind != "authority-lowering" && (target_mode.is_some() || target_autonomy.is_some() || engage_kill_switch) {
        return Err(HubError::unprocessable("command_authority_fields_require_authority_lowering"));
    }
    let target_action_type = match body.get("target_action_type") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if s.trim().is_empty() => None,
        Some(Value::String(s)) if is_safe_token(s.trim(), 128) => Some(s.trim().to_string()),
        Some(_) => return Err(HubError::unprocessable("command_invalid")),
    };
    let reason = body.get("reason").and_then(Value::as_str).unwrap_or("operator command").trim();
    if reason.is_empty() || reason.len() > 512 {
        return Err(HubError::unprocessable("command_reason_invalid"));
    }
    let scope = body.get("scope").and_then(Value::as_str).unwrap_or("installation").trim();
    if !is_safe_token(scope, 128) {
        return Err(HubError::unprocessable("command_scope_invalid"));
    }
    let request_digest = sha256_hex(&canonical_json_bytes(&Value::Object(body.clone())));
    let command_id = match body.get("command_id").and_then(Value::as_str).map(str::trim) {
        Some(id) if is_safe_token(id, 96) => id.to_string(),
        Some(_) => return Err(HubError::unprocessable("command_id_invalid")),
        None => {
            let rand = crate::hub_security_helpers::random_hex_16()
                .map_err(|_| HubError::unavailable("csprng_unavailable"))?;
            format!("cmd-{rand}")
        }
    };
    Ok(LifecycleCommandRecord {
        command_id,
        installation_id: inst_id.to_string(),
        kind: kind.to_string(),
        actor,
        reason: reason.to_string(),
        scope: scope.to_string(),
        starts_at,
        expires_at,
        target_action_type,
        target_mode,
        target_autonomy,
        engage_kill_switch,
        bypass_scopes,
        override_count: 1,
        request_digest: Some(request_digest),
    })
}

pub(crate) async fn handle_post_command(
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
    let rec = match build_command_record(&inst_id, &body, actor, now_unix_secs()) {
        Ok(r) => r,
        Err(e) => return err_resp(&e),
    };
    let res = st.mutate_and_persist(|draft| {
        if !draft.installations.contains_key(&inst_id) {
            return Err(HubError::not_found("unknown_installation"));
        }
        if let Some(existing) = draft.commands.iter().find(|c| c.command_id == rec.command_id) {
            if existing.installation_id == inst_id && existing.request_digest == rec.request_digest {
                return Ok((StatusCode::OK, existing.clone()));
            }
            return Err(HubError::conflict("command_id_conflict"));
        }
        draft.commands.push(rec.clone());
        LifecycleHubState::append_audit(draft, "lifecycle_command_issued", &inst_id, &rec.command_id);
        Ok((StatusCode::CREATED, rec.clone()))
    });
    match res {
        Ok((code, r)) => json_resp(code, &json!(r)),
        Err(e) => err_resp(&e),
    }
}

/// Commands currently in force for an installation (`starts_at <= now < expires_at`).
#[must_use]
pub fn active_commands_for(commands: &[LifecycleCommandRecord], inst_id: &str, now_u: u64) -> Vec<Value> {
    commands
        .iter()
        .filter(|c| c.installation_id == inst_id)
        .filter(|c| {
            let start_ok = parse_rfc3339_to_unix(&c.starts_at).is_some_and(|s| s <= now_u);
            let exp_ok = parse_rfc3339_to_unix(&c.expires_at).is_some_and(|x| x > now_u);
            start_ok && exp_ok
        })
        .map(|c| {
            json!({
                "command_id": c.command_id,
                "kind": c.kind,
                "scope": c.scope,
                "reason": c.reason,
                "actor": c.actor,
                "starts_at": c.starts_at,
                "expires_at": c.expires_at,
                "target_action_type": c.target_action_type,
                "target_mode": c.target_mode,
                "target_autonomy": c.target_autonomy,
                "engage_kill_switch": c.engage_kill_switch,
                "bypass_scopes": c.bypass_scopes,
                "reconciles_to_git_on_expiry": true,
            })
        })
        .collect()
}

/// `GET /v1/installations/{id}/commands/active` — agent-authenticated pull channel.
///
/// Response: `{schema, delivery: "agent-pull", installation_id, generated_at, commands: [...],
/// hub_key_id, signature}` where `signature` is Ed25519 (Hub key) over
/// `LIFECYCLE_COMMANDS_SIGNING_DOMAIN || canonical_json(payload without "signature")`.
pub(crate) async fn handle_get_active_commands(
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
    let commands = active_commands_for(&guard.commands, &inst_id, now_unix_secs());
    drop(guard);
    let mut payload = json!({
        "schema": "fdai.lifecycle.active-commands.v1",
        "delivery": "agent-pull",
        "installation_id": inst_id,
        "generated_at": format_utc_rfc3339_now(),
        "hub_key_id": st.hub_key_id,
        "commands": commands,
    });
    let mut msg = LIFECYCLE_COMMANDS_SIGNING_DOMAIN.as_bytes().to_vec();
    msg.extend_from_slice(&canonical_json_bytes(&payload));
    let sig = st.sign_b64(&msg);
    if let Some(obj) = payload.as_object_mut() {
        obj.insert(String::from("signature"), Value::String(sig));
    }
    json_resp(StatusCode::OK, &payload)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(v: Value) -> Map<String, Value> {
        v.as_object().cloned().unwrap_or_default()
    }

    #[test]
    fn command_validation_enforces_enums_scopes_and_break_glass_cap() {
        let now = 1_900_000_000_u64;
        let ok = build_command_record(
            "i1",
            &body(json!({"kind": "break-glass", "confirmation": "i1", "bypass_scopes": ["maintenance-window"],
                "expires_at": format_unix_rfc3339(now + 3600)})),
            String::from("op"),
            now,
        );
        assert!(ok.is_ok());
        let too_long = build_command_record(
            "i1",
            &body(json!({"kind": "break-glass", "confirmation": "i1",
                "expires_at": format_unix_rfc3339(now + 25 * 3600)})),
            String::from("op"),
            now,
        );
        assert_eq!(too_long.err().map(|e| e.code).as_deref(), Some("break_glass_window_too_long"));
        for bad in [
            json!({"kind": "break-glass", "confirmation": "i1", "bypass_scopes": ["recall"]}),
            json!({"kind": "authority-lowering", "confirmation": "i1", "target_mode": "enforce"}),
            json!({"kind": "authority-lowering", "confirmation": "i1", "target_autonomy": "a3e"}),
            json!({"kind": "suppression-window", "confirmation": "i1", "bypass_scopes": ["version-range"]}),
            json!({"kind": "suppression-window", "confirmation": "i1", "engage_kill_switch": true}),
            json!({"kind": "raise-authority", "confirmation": "i1"}),
            json!({"kind": "break-glass", "confirmation": "other"}),
            json!({"kind": "break-glass", "confirmation": "i1", "command_id": "bad id with spaces"}),
        ] {
            assert!(build_command_record("i1", &body(bad.clone()), String::from("op"), now).is_err(), "{bad}");
        }
        let lowering = build_command_record(
            "i1",
            &body(json!({"kind": "authority-lowering", "confirmation": "i1", "target_mode": "shadow",
                "target_autonomy": "hil", "engage_kill_switch": true})),
            String::from("op"),
            now,
        )
        .expect("authority lowering valid");
        assert!(lowering.engage_kill_switch);
        assert!(lowering.command_id.starts_with("cmd-"));
        assert_eq!(lowering.command_id.len(), 36);
    }

    #[test]
    fn active_commands_respect_starts_at_and_expiry() {
        let now = 1_900_000_000_u64;
        let mk = |id: &str, start: u64, end: u64| LifecycleCommandRecord {
            command_id: id.to_string(),
            installation_id: String::from("i1"),
            kind: String::from("suppression-window"),
            actor: String::from("op"),
            reason: String::from("r"),
            scope: String::from("installation"),
            starts_at: format_unix_rfc3339(start),
            expires_at: format_unix_rfc3339(end),
            target_action_type: None,
            target_mode: None,
            target_autonomy: None,
            engage_kill_switch: false,
            bypass_scopes: Vec::new(),
            override_count: 1,
            request_digest: None,
        };
        let cmds = vec![mk("active", now - 10, now + 10), mk("future", now + 5, now + 10), mk("expired", now - 20, now)];
        let active = active_commands_for(&cmds, "i1", now);
        assert_eq!(active.len(), 1);
        assert_eq!(active[0]["command_id"], "active");
        assert!(active_commands_for(&cmds, "other", now).is_empty());
    }
}
