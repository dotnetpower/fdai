// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Complete Axum 0.8 router for Lifecycle Hub.

use crate::hub_azure_update::{
    handle_abort_azure_update, handle_discover_azure_installations, handle_get_azure_update_status,
    handle_list_azure_installations, handle_start_azure_update, handle_start_azure_update_dry_run,
};
use crate::hub_bootstrap::{
    build_bootstrap_routes_with_defaults, BootstrapDefaults,
};
use crate::hub_catalog_routes::{
    handle_catalog_import, handle_catalog_releases, handle_catalog_trust_approve,
    handle_catalog_trust_get, handle_catalog_updates_apply, handle_catalog_updates_check,
    handle_catalog_updates_get, handle_config_keys_op, handle_config_keys_status,
    handle_config_op, handle_config_read, handle_get_bundle_imports,
    handle_get_release_hub_connection, handle_local_channels_get, handle_local_channels_post,
    handle_native_op, handle_post_bundle_import, handle_post_release_hub_connection,
    handle_recompute, handle_release_hub_catalog_preview, handle_release_hub_provision,
    handle_update_installation_channel,
};
pub use crate::hub_catalog_routes::execute_live_update_check;
use crate::hub_edition_routes::{
    handle_entitlement_handoff, handle_get_edition_upgrade_readiness, handle_post_edition_upgrade,
    handle_post_entitlement_handoff, handle_stencil_readiness_get, handle_stencil_reconcile_post,
    handle_stencil_state_put,
};
use crate::hub_state::{
    canonical_json_bytes, compute_settings_digest, detect_workstation_accounts,
    is_valid_installation_id, parse_rfc3339_to_unix, parse_strict_json_object, sha256_hex,
    ActiveEntraSession, DestructiveConfirmationRecord, EntityRecord, HubError, InstallationRecord,
    LifecycleHubState, MaintenanceWindow, PendingEnrollmentRecord,
    PlanReportRecord, SuppressionRecord, MAX_APPROVAL_BYTES, MAX_ENROLLMENT_BYTES,
    MAX_REPORT_BYTES, MAX_STATE_BYTES,
};
use fdai_http_runtime::axum::body::{to_bytes, Body};
use fdai_http_runtime::axum::extract::{Path as AxPath, Query, Request, State};
use fdai_http_runtime::axum::http::header::{self, HeaderName};
use fdai_http_runtime::axum::http::{HeaderMap, StatusCode};
use fdai_http_runtime::axum::response::Response;
use fdai_http_runtime::axum::routing::{get, post, put};
use fdai_http_runtime::axum::Router;
use fdai_http_runtime::format_utc_rfc3339_now;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Maximum tolerated agent clock skew into the future for `reported_at` (W2-11).
pub(crate) const MAX_AGENT_CLOCK_SKEW_SECS: u64 = 300;

pub(crate) fn json_resp(status: StatusCode, val: &Value) -> Response {
    let bytes = serde_json::to_vec(val).unwrap_or_else(|_| b"{}".to_vec());
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::CACHE_CONTROL, "no-store")
        .header(HeaderName::from_static("x-content-type-options"), "nosniff")
        .header(HeaderName::from_static("x-frame-options"), "DENY")
        .header(HeaderName::from_static("referrer-policy"), "no-referrer")
        .header(
            HeaderName::from_static("content-security-policy"),
            "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'",
        )
        .body(Body::from(bytes))
        .unwrap_or_else(|_| Response::new(Body::empty()))
}

pub(crate) fn empty_resp(status: StatusCode) -> Response {
    Response::builder()
        .status(status)
        .header(header::CACHE_CONTROL, "no-store")
        .header(HeaderName::from_static("x-content-type-options"), "nosniff")
        .header(HeaderName::from_static("x-frame-options"), "DENY")
        .header(HeaderName::from_static("referrer-policy"), "no-referrer")
        .body(Body::empty())
        .unwrap_or_else(|_| Response::new(Body::empty()))
}

pub(crate) fn err_resp(e: &HubError) -> Response {
    let st = StatusCode::from_u16(e.status).unwrap_or(StatusCode::BAD_REQUEST);
    json_resp(st, &json!({"error": e.code}))
}

pub(crate) fn check_mutation_origin(
    headers: &HeaderMap,
    policy: &fdai_http_runtime::HubRemotePolicy,
) -> Result<(), HubError> {
    crate::hub_security_helpers::check_mutation_origin_with_policy(headers, policy)
}

pub(crate) async fn read_json_limited(
    req: Request,
    max_bytes: usize,
    policy: &fdai_http_runtime::HubRemotePolicy,
) -> Result<(HeaderMap, Map<String, Value>), HubError> {
    let headers = req.headers().clone();
    check_mutation_origin(&headers, policy)?;
    let ct = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if ct != "application/json" {
        return Err(HubError::new(415, "unsupported_media_type"));
    }
    let ce = headers
        .get(header::CONTENT_ENCODING)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("identity")
        .trim()
        .to_ascii_lowercase();
    if ce != "identity" {
        return Err(HubError::new(415, "unsupported_content_encoding"));
    }
    let bytes = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        to_bytes(req.into_body(), max_bytes.saturating_add(1)),
    )
    .await
    .map_err(|_| HubError::new(408, "request_timeout"))?
    .map_err(|_| HubError::new(413, "request_too_large"))?;
    if bytes.len() > max_bytes {
        return Err(HubError::new(413, "request_too_large"));
    }
    let obj = parse_strict_json_object(&bytes)?;
    Ok((headers, obj))
}

fn entra_status_val(st: &LifecycleHubState) -> Value {
    let active = st.entra_session.read().ok().and_then(|g| g.clone());
    let actor = active.as_ref().map(|s| s.principal.as_str()).unwrap_or("local-operator");
    json!({
        "authenticated": active.is_some(),
        "actor": actor,
        "session": active,
        "detected_accounts": detect_workstation_accounts(),
    })
}

async fn handle_healthz() -> Response {
    let build = crate::hub_build_info();
    json_resp(
        StatusCode::OK,
        &json!({
            "status": "ok",
            "version": build.version,
            "git_sha": build.git_sha,
            "built_at": build.built_at,
            "build_label": build.build_label,
            "revision": build.revision,
        }),
    )
}

async fn handle_readyz(State(st): State<Arc<LifecycleHubState>>) -> Response {
    let hydrated = st.pg_hydrated.load(std::sync::atomic::Ordering::Acquire);
    let pg_ok = if let Some(ref pg) = st.pg_ledger {
        hydrated && pg.check_ready().await
    } else {
        true
    };
    let chain_ok = st.audit_chain_intact.load(std::sync::atomic::Ordering::Acquire);
    let inst_count = st.data.read().map(|d| d.installations.len()).unwrap_or(0);
    let key_ok = !st.hub_public_key_bytes.is_empty();
    let backend = if st.pg_ledger.is_some() { "postgres" } else { "file" };
    if pg_ok && chain_ok && key_ok {
        json_resp(StatusCode::OK, &json!({
            "status": "ready",
            "signing_key": true,
            "storage_backend": backend,
            "storage_ok": true,
            "pg_hydrated": hydrated,
            "audit_chain_intact": true,
            "installations": inst_count,
        }))
    } else {
        json_resp(StatusCode::SERVICE_UNAVAILABLE, &json!({
            "status": "not-ready",
            "signing_key": key_ok,
            "storage_backend": backend,
            "storage_ok": pg_ok,
            "pg_hydrated": hydrated,
            "audit_chain_intact": chain_ok,
        }))
    }
}

async fn handle_metrics(State(st): State<Arc<LifecycleHubState>>, headers: HeaderMap) -> Response {
    if !fdai_http_runtime::check_metrics_bearer(&headers, &st.remote_policy) {
        return Response::builder()
            .status(StatusCode::UNAUTHORIZED)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::WWW_AUTHENTICATE, "Bearer")
            .body(Body::from("{\"error\":\"metrics_bearer_required\"}"))
            .unwrap_or_else(|_| Response::new(Body::empty()));
    }
    let intact = u8::from(st.audit_chain_intact.load(std::sync::atomic::Ordering::Acquire));
    let (insts, pending, open_plans, audits, cat_rev) = st
        .data
        .read()
        .map(|d| {
            let op = d.plans.values().filter(|p| p.is_open()).count();
            let crev = d.accepted_catalog.as_ref().map_or(0, |c| c.revision);
            (d.installations.len(), d.pending_enrollments.len(), op, d.audit_records.len(), crev)
        })
        .unwrap_or((0, 0, 0, 0, 0));
    let pg_flag = u8::from(st.pg_ledger.is_some());
    let text = format!(
        "# TYPE fdai_lifecycle_hub_installations_total gauge\nfdai_lifecycle_hub_installations_total {insts}\n\
# TYPE fdai_lifecycle_hub_pending_enrollments gauge\nfdai_lifecycle_hub_pending_enrollments {pending}\n\
# TYPE fdai_lifecycle_hub_open_plans gauge\nfdai_lifecycle_hub_open_plans {open_plans}\n\
# TYPE fdai_lifecycle_hub_audit_records_total gauge\nfdai_lifecycle_hub_audit_records_total {audits}\n\
# TYPE fdai_lifecycle_hub_audit_chain_intact gauge\nfdai_lifecycle_hub_audit_chain_intact {intact}\n\
# TYPE fdai_lifecycle_hub_accepted_catalog_revision gauge\nfdai_lifecycle_hub_accepted_catalog_revision {cat_rev}\n\
# TYPE fdai_lifecycle_hub_storage_pg_enabled gauge\nfdai_lifecycle_hub_storage_pg_enabled {pg_flag}\n{storage}",
        storage = st.render_storage_metrics()
    );
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/plain; version=0.0.4; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-store")
        .body(Body::from(text))
        .unwrap_or_else(|_| Response::new(Body::empty()))
}

async fn handle_hub_public_key(State(st): State<Arc<LifecycleHubState>>) -> Response {
    json_resp(StatusCode::OK, &json!({
        "hub_key_id": st.hub_key_id,
        "algorithm": "Ed25519",
        "public_key_b64": st.hub_public_key_b64,
        "public_key_pem": st.hub_public_key_pem,
    }))
}

async fn handle_setup_status(State(st): State<Arc<LifecycleHubState>>) -> Response {
    let guard = match st.data.read() { Ok(g) => g, Err(_) => return err_resp(&HubError::unavailable("storage_unavailable")) };
    let is_remote = st.remote_policy.is_remote_mode();
    let accepted = guard.accepted_catalog.as_ref();
    let build = crate::hub_build_info();
    json_resp(StatusCode::OK, &json!({
        "ready": true,
        "hub_key_id": st.hub_key_id,
        "hub_version": build.version,
        "hub_git_sha": build.git_sha,
        "hub_built_at": build.built_at,
        "hub_build_label": build.build_label,
        "hub_revision": build.revision,
        "remote_mode": is_remote,
        "bootstrap_setup_available": !is_remote,
        "dev_channel_enabled": st.dev_channel_enabled,
        "allowed_channels": st.allowed_channels(),
        "enrolled_count": guard.installations.len(),
        "pending_count": guard.pending_enrollments.len(),
        "catalog_configured": accepted.is_some(),
        "accepted_catalog_revision": accepted.map(|c| c.revision),
        "accepted_catalog_expires_at": accepted.map(|c| c.expires_at.as_str()),
        "accepted_release_count": accepted.map_or(0, |c| c.releases.len()),
        "release_hub_endpoint": guard.release_connection.endpoint,
        "storage_backend": if st.pg_ledger.is_some() { "postgres" } else { "file" },
    }))
}

async fn handle_auth_config(State(st): State<Arc<LifecycleHubState>>) -> Response {
    let extra = if st.remote_policy.is_remote_mode() { None } else { Some(entra_status_val(&st)) };
    json_resp(StatusCode::OK, &st.remote_policy.auth_config_json(extra))
}

async fn lifecycle_hub_guard_middleware(
    State(st): State<Arc<LifecycleHubState>>,
    mut req: Request,
    next: fdai_http_runtime::axum::middleware::Next,
) -> Response {
    let corr_id = fdai_http_runtime::resolve_or_generate_correlation_id(req.headers());
    let path_q = req.uri().path_and_query().map(|pq| pq.as_str()).unwrap_or("/");
    let peer_ip = req
        .extensions()
        .get::<fdai_http_runtime::axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .map(|ci| ci.0.ip());
    match fdai_http_runtime::hub_security::check_trusted_host_with_peer(
        req.headers(),
        req.method(),
        path_q,
        &st.remote_policy,
        peer_ip,
    ) {
        fdai_http_runtime::HostCheckOutcome::Allowed => {}
        fdai_http_runtime::HostCheckOutcome::RedirectPermanent(loc) => {
            return Response::builder()
                .status(StatusCode::PERMANENT_REDIRECT)
                .header(header::LOCATION, loc)
                .header(HeaderName::from_static("x-correlation-id"), corr_id)
                .body(Body::empty())
                .unwrap_or_else(|_| Response::new(Body::empty()));
        }
        fdai_http_runtime::HostCheckOutcome::UntrustedHost => {
            fdai_http_runtime::log_structured_hub_event("hub", "warn", "untrusted_host", &corr_id, path_q);
            return json_resp(StatusCode::FORBIDDEN, &json!({"error": "untrusted_host"}));
        }
    }
    let path = req.uri().path().to_string();
    if st.remote_policy.is_remote_mode()
        && matches!(*req.method(), fdai_http_runtime::axum::http::Method::GET | fdai_http_runtime::axum::http::Method::HEAD)
        && matches!(path.as_str(), "/setup" | "/setup/")
    {
        let mut resp = crate::hub_security_helpers::remote_setup_notice_response();
        if let Ok(hv) = fdai_http_runtime::axum::http::HeaderValue::from_str(&corr_id) {
            resp.headers_mut().insert(HeaderName::from_static("x-correlation-id"), hv);
        }
        return resp;
    }
    match fdai_http_runtime::hub_security::enforce_hub_remote_auth_principal(
        &st.authenticator,
        &st.remote_policy,
        req.headers(),
        req.method(),
        &path,
        false,
    )
    .await
    {
        Ok(Some(principal)) => {
            let matched = req
                .extensions()
                .get::<fdai_http_runtime::axum::extract::MatchedPath>()
                .map(|m| m.as_str().to_string());
            if let Err(code) = crate::hub_route_policy::enforce_route_rbac_with_template(
                req.method(),
                matched.as_deref(),
                &path,
                &principal,
                &st.remote_policy,
            ) {
                fdai_http_runtime::log_structured_hub_event("hub", "warn", "rbac_denied", &corr_id, code);
                let mut resp = json_resp(StatusCode::FORBIDDEN, &json!({"error": code}));
                if let Ok(hv) = fdai_http_runtime::axum::http::HeaderValue::from_str(&corr_id) {
                    resp.headers_mut().insert(HeaderName::from_static("x-correlation-id"), hv);
                }
                return resp;
            }
            req.extensions_mut().insert(principal);
        }
        Ok(None) => {}
        Err((code, msg)) => {
            fdai_http_runtime::log_structured_hub_event("hub", "warn", "auth_denied", &corr_id, &msg);
            let mut resp = json_resp(code, &json!({"error": msg}));
            if code == StatusCode::UNAUTHORIZED {
                resp.headers_mut().insert(header::WWW_AUTHENTICATE, fdai_http_runtime::axum::http::HeaderValue::from_static("Bearer"));
            }
            if let Ok(hv) = fdai_http_runtime::axum::http::HeaderValue::from_str(&corr_id) {
                resp.headers_mut().insert(HeaderName::from_static("x-correlation-id"), hv);
            }
            return resp;
        }
    }
    let audit_ctx = crate::hub_audit::AuditContext::from_request(
        &st,
        req.extensions().get::<fdai_http_runtime::VerifiedHubPrincipal>(),
        &corr_id,
    );
    let mut resp = crate::hub_audit::AUDIT_CONTEXT.scope(audit_ctx, next.run(req)).await;
    if let Ok(hv) = fdai_http_runtime::axum::http::HeaderValue::from_str(&corr_id) {
        resp.headers_mut().insert(HeaderName::from_static("x-correlation-id"), hv);
    }
    resp
}

async fn handle_auth_session(State(st): State<Arc<LifecycleHubState>>, req: Request) -> Response {
    if st.remote_policy.is_remote_mode() {
        let p = req.extensions().get::<fdai_http_runtime::VerifiedHubPrincipal>();
        let actor = crate::hub_security_helpers::resolve_request_actor(&st, p);
        return json_resp(StatusCode::OK, &json!({
            "authenticated": p.is_some(),
            "actor": actor,
            "session": p.map(|pr| json!({
                "principal": actor,
                "subject_id": pr.subject_id,
                "auth_method": "entra-jwt-rs256",
            })),
            "detected_accounts": [],
        }));
    }
    json_resp(StatusCode::OK, &entra_status_val(&st))
}

/// Resolve the local operator identity from verifiable workstation sources only.
fn resolve_verified_local_operator(
    requested: &str,
    requested_tenant: Option<&str>,
) -> Result<(String, String), HubError> {
    let mut candidates: Vec<(String, String)> = detect_workstation_accounts()
        .iter()
        .filter_map(|v| {
            Some((
                v.get("principal")?.as_str()?.to_string(),
                v.get("tenant_id")?.as_str()?.to_string(),
            ))
        })
        .collect();
    if let Ok(configured) = std::env::var("FDAI_LIFECYCLE_HUB_LOCAL_OPERATOR") {
        let c = configured.trim();
        if !c.is_empty() && c.len() <= 320 {
            let tenant = std::env::var("FDAI_ENTRA_TENANT_ID")
                .ok()
                .map(|t| t.trim().to_ascii_lowercase())
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| String::from("00000000-0000-0000-0000-000000000000"));
            candidates.push((c.to_string(), tenant));
        }
    }
    let tenant_ok = |t: &str| requested_tenant.is_none_or(|rt| rt.eq_ignore_ascii_case(t));
    let found = if requested.is_empty() {
        candidates.into_iter().find(|(_, t)| tenant_ok(t))
    } else {
        candidates
            .into_iter()
            .find(|(p, t)| p.eq_ignore_ascii_case(requested) && tenant_ok(t))
    };
    found.ok_or_else(|| HubError::new(403, "local_operator_identity_unverified"))
}

fn is_plausible_upn(p: &str) -> bool {
    let p = p.trim();
    p.len() <= 320
        && !p.chars().any(|c| c.is_whitespace() || c.is_control())
        && p.split_once('@').is_some_and(|(u, d)| !u.is_empty() && d.contains('.') && !d.starts_with('.'))
}

async fn handle_entra_login(State(st): State<Arc<LifecycleHubState>>, req: Request) -> Response {
    if st.remote_policy.is_remote_mode() {
        return err_resp(&HubError::new(403, "remote_local_session_disabled"));
    }
    let (_, body) = match read_json_limited(req, 8192, &st.remote_policy).await { Ok(v) => v, Err(e) => return err_resp(&e) };
    let mode = body.get("mode").and_then(Value::as_str).unwrap_or("workstation");
    let principal = body.get("principal").and_then(Value::as_str).unwrap_or("").trim().to_string();
    let requested_tenant = body.get("tenant_id").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
    // W2-15: the local session actor is bound to a *verified* local operator identity — an
    // account signed in to the workstation Azure CLI profile, or the explicitly configured
    // `FDAI_LIFECYCLE_HUB_LOCAL_OPERATOR`. Arbitrary principal strings are rejected.
    // Browser MSAL (PKCE) sign-in cannot be re-verified by a loopback-only Hub without the
    // Azure CLI profile, so it is accepted only for a well-formed UPN and recorded with an
    // explicit `-client-asserted` auth method so audit readers can tell it apart.
    let msal_asserted = mode == "msal_account";
    let verified = match resolve_verified_local_operator(&principal, requested_tenant) {
        Ok(v) => v,
        Err(_) if msal_asserted && is_plausible_upn(&principal) => (
            principal.clone(),
            requested_tenant
                .map(str::to_ascii_lowercase)
                .unwrap_or_else(|| String::from("00000000-0000-0000-0000-000000000000")),
        ),
        Err(e) => return err_resp(&e),
    };
    let msal_client_asserted = msal_asserted
        && resolve_verified_local_operator(&verified.0, Some(verified.1.as_str())).is_err();
    let (resolved_principal, tenant_id) = verified;
    let display_name = body
        .get("display_name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 256)
        .unwrap_or(&resolved_principal)
        .to_string();
    if crate::hub_bootstrap_identity::is_managed_identity_principal(&resolved_principal) {
        return err_resp(&HubError::unprocessable("managed_identity_not_operator"));
    }
    let sess = ActiveEntraSession {
        principal: resolved_principal.clone(),
        display_name: if display_name.is_empty() { resolved_principal } else { display_name },
        tenant_id,
        auth_method: if msal_client_asserted {
            String::from("entra-msal-pkce-client-asserted")
        } else if msal_asserted {
            String::from("entra-msal-pkce")
        } else {
            String::from("entra-workstation")
        },
        signed_in_at: format_utc_rfc3339_now(),
    };
    if let Ok(mut g) = st.entra_session.write() { *g = Some(sess); }
    json_resp(StatusCode::OK, &entra_status_val(&st))
}

async fn handle_entra_logout(State(st): State<Arc<LifecycleHubState>>, headers: HeaderMap) -> Response {
    if st.remote_policy.is_remote_mode() {
        return err_resp(&HubError::new(403, "remote_local_session_disabled"));
    }
    if let Err(e) = check_mutation_origin(&headers, &st.remote_policy) { return err_resp(&e); }
    if let Ok(mut g) = st.entra_session.write() { *g = None; }
    json_resp(StatusCode::OK, &entra_status_val(&st))
}

async fn handle_post_enrollment(
    State(st): State<Arc<LifecycleHubState>>,
    AxPath(inst_id): AxPath<String>,
    req: Request,
) -> Response {
    if !is_valid_installation_id(&inst_id) { return err_resp(&HubError::unprocessable("installation_id_invalid")); }
    let req_principal = req.extensions().get::<fdai_http_runtime::VerifiedHubPrincipal>().cloned();
    let (_, raw_body) = match read_json_limited(req, MAX_ENROLLMENT_BYTES, &st.remote_policy).await { Ok(v) => v, Err(e) => return err_resp(&e) };
    let body = if let (Some(sp_b64), Some(proof_b64)) = (
        raw_body.get("signed_payload").and_then(Value::as_str),
        raw_body.get("proof").and_then(Value::as_str),
    ) {
        use fdai_http_runtime::base64::engine::general_purpose::STANDARD as B64;
        use fdai_http_runtime::base64::Engine as _;
        let Ok(payload_bytes) = B64.decode(sp_b64) else {
            return err_resp(&HubError::unprocessable("enrollment_proof_invalid"));
        };
        if B64.decode(proof_b64).is_err() || proof_b64.is_empty() {
            return err_resp(&HubError::unprocessable("enrollment_proof_invalid"));
        }
        let inner = match parse_strict_json_object(&payload_bytes) {
            Ok(m) => m,
            Err(e) => return err_resp(&e),
        };
        if inner.get("installation_id").and_then(Value::as_str) != Some(inst_id.as_str()) {
            return err_resp(&HubError::unprocessable("enrollment_installation_id_mismatch"));
        }
        let Some(pk_b64) = inner
            .get("public_key_b64")
            .or_else(|| inner.get("installation_public_key_b64"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return err_resp(&HubError::unprocessable("enrollment_proof_invalid"));
        };
        if !LifecycleHubState::verify_ed25519_b64(pk_b64, &payload_bytes, proof_b64) {
            return err_resp(&HubError::unprocessable("enrollment_proof_invalid"));
        }
        inner
    } else if st.remote_policy.is_remote_mode() {
        return err_resp(&HubError::unprocessable("enrollment_proof_required"));
    } else {
        raw_body
    };
    let installation_public_key_b64 = body
        .get("public_key_b64")
        .or_else(|| body.get("installation_public_key_b64"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let key_id = if let Some(ref pk_b64) = installation_public_key_b64 {
        use fdai_http_runtime::base64::engine::general_purpose::STANDARD as B64;
        use fdai_http_runtime::base64::Engine as _;
        let Ok(pk_bytes) = B64.decode(pk_b64) else {
            return err_resp(&HubError::unprocessable("installation_public_key_invalid"));
        };
        if pk_bytes.len() != 32 {
            return err_resp(&HubError::unprocessable("installation_public_key_invalid"));
        }
        let derived = sha256_hex(&pk_bytes)[..16].to_string();
        if let Some(provided) = body.get("installation_key_id").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
            if provided != derived {
                return err_resp(&HubError::unprocessable("installation_key_id_mismatch"));
            }
        }
        derived
    } else {
        body.get("installation_key_id").and_then(Value::as_str)
            .map(String::from)
            .unwrap_or_else(|| sha256_hex(inst_id.as_bytes())[..16].to_string())
    };
    let channel = body
        .get("channel")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("RELEASE_CANDIDATE")
        .to_string();
    if !st.is_channel_allowed(&channel) {
        return err_resp(&HubError::new(403, "dev_channel_requires_vendor_key"));
    }
    let version_range = body.get("version_range").and_then(Value::as_str).unwrap_or("*").to_string();
    let region = body.get("region").and_then(Value::as_str).unwrap_or("koreacentral").to_string();
    let schema_revision = body.get("schema_revision").and_then(Value::as_u64).unwrap_or(1);
    let entities: Vec<EntityRecord> = body.get("entities")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_else(|| vec![EntityRecord {
            entity_id: format!("{inst_id}-core"),
            kind: String::from("application"),
            managed: true,
            ownership_gap: None,
            release_id: None,
            health: Some(String::from("healthy")),
        }]);
    let now_s = format_utc_rfc3339_now();
    let cfg_dig = body.get("configuration_digest").and_then(Value::as_str)
        .map(String::from)
        .unwrap_or_else(|| sha256_hex(format!("cfg:{inst_id}:{now_s}").as_bytes()));
    let console_url = body
        .get("console_url")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.trim_end_matches('/').to_string());
    if let Some(ref url) = console_url {
        if let Err(e) = crate::hub_security_helpers::validate_console_url(url) {
            return err_resp(&e);
        }
    }
    let current_edition = body
        .get("current_edition")
        .or_else(|| body.get("edition"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|raw| {
            fdai_contracts::console_menu_catalog::normalize_edition_id(raw)
                .map(String::from)
                .ok_or_else(|| HubError::unprocessable("invalid_edition"))
        })
        .transpose();
    let current_edition = match current_edition {
        Ok(v) => v,
        Err(e) => return err_resp(&e),
    };
    let database_mode = body
        .get("database_mode")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| matches!(*s, "managed" | "self-hosted"))
        .map(String::from);
    let actor = crate::hub_security_helpers::resolve_request_actor(&st, req_principal.as_ref());
    let rec = PendingEnrollmentRecord {
        installation_id: inst_id.clone(),
        installation_key_id: key_id.clone(),
        installation_public_key_b64,
        requested_at: now_s.clone(),
        request_id: body.get("request_id").and_then(Value::as_str).map(String::from),
        requested_by: Some(actor),
        requested_via: Some(String::from("agent")),
        channel,
        version_range,
        region: region.clone(),
        allowed_regions: vec![region],
        entities,
        reported_at: now_s,
        schema_revision,
        configuration_digest: cfg_dig,
        console_url,
        current_edition,
        database_mode,
    };
    let res = st.mutate_and_persist(|draft| {
        if draft
            .installations
            .get(&inst_id)
            .is_some_and(|i| !crate::hub_installation_admin::is_decommissioned(&i.enrollment))
        {
            return Err(HubError::conflict("installation_already_enrolled"));
        }
        if draft.pending_enrollments.contains_key(&inst_id) {
            return Err(HubError::conflict("enrollment_already_pending"));
        }
        draft.pending_enrollments.insert(inst_id.clone(), rec);
        LifecycleHubState::append_audit(draft, "enrollment_requested", &inst_id, &key_id);
        Ok(())
    });
    if let Err(e) = res { return err_resp(&e); }
    json_resp(StatusCode::ACCEPTED, &json!({"status": "pending", "installation_id": inst_id, "installation_key_id": key_id}))
}

async fn handle_list_pending(State(st): State<Arc<LifecycleHubState>>) -> Response {
    let guard = match st.data.read() { Ok(g) => g, Err(_) => return err_resp(&HubError::unavailable("storage_unavailable")) };
    let list: Vec<&PendingEnrollmentRecord> = guard.pending_enrollments.values().collect();
    json_resp(StatusCode::OK, &json!({"enrollments": list}))
}

async fn handle_get_pending(State(st): State<Arc<LifecycleHubState>>, AxPath(inst_id): AxPath<String>) -> Response {
    let guard = match st.data.read() { Ok(g) => g, Err(_) => return err_resp(&HubError::unavailable("storage_unavailable")) };
    let Some(item) = guard.pending_enrollments.get(&inst_id) else {
        return err_resp(&HubError::not_found("not_pending"));
    };
    let mut shown = json!(item);
    shown["starts_release_id"] = json!(starts_release(&st, &guard, &inst_id, item));
    json_resp(StatusCode::OK, &shown)
}

/// The release that starts at once when this request is accepted with automatic updates. Nothing is stored.
fn starts_release(st: &LifecycleHubState, data: &crate::hub_state_model::PersistedLifecycleHubData, inst_id: &str, pending: &PendingEnrollmentRecord) -> Option<String> {
    let mut draft = data.clone();
    draft.installations.insert(inst_id.to_string(), enrolled(inst_id, pending.clone(), "auto"));
    let evaluation = st.evaluate_and_plan_locked(&mut draft, inst_id).ok()?;
    evaluation.target_release_id.filter(|_| evaluation.outcome == "issued")
}

fn enrolled(inst_id: &str, pending: PendingEnrollmentRecord, policy: &str) -> InstallationRecord {
    let set_dig = compute_settings_digest(None, &[], 60);
    InstallationRecord {
        installation_id: inst_id.to_string(),
        enrollment: String::from("enrolled"),
        installation_key_id: pending.installation_key_id,
        installation_public_key_b64: pending.installation_public_key_b64,
        channel: pending.channel,
        version_range: pending.version_range,
        region: pending.region,
        allowed_regions: pending.allowed_regions,
        windows: Vec::new(),
        plan_duration_minutes: 60,
        upgrade_policy: policy.to_string(),
        approved_target_release: None,
        product: None,
        settings_digest: set_dig,
        configuration_digest: pending.configuration_digest,
        reported_at: pending.reported_at,
        schema_revision: pending.schema_revision,
        current_release: pending.entities.first().and_then(|e| e.release_id.clone()),
        health: pending.entities.first().and_then(|e| e.health.clone()).or_else(|| Some(String::from("healthy"))),
        entities: pending.entities,
        suppressions: Vec::new(),
        last_evaluation: None,
        plan_sequence: 0,
        console_url: pending.console_url,
        entitlement_status: pending.current_edition.as_deref().map(|ed| {
            if crate::hub_state::edition_requires_entitlement(ed) {
                String::from("not-activated")
            } else {
                String::from("lite-free")
            }
        }),
        current_edition: pending.current_edition,
        desired_edition: None,
        approved_target_edition: None,
        allow_trial_watermark_upgrade: false,
        override_maintenance_window: false,
        desired_stencil_panels: Vec::new(),
        database_mode: pending.database_mode,
        observed_workloads: vec![
            String::from("core-control-plane"),
            String::from("operator-service"),
            String::from("console-v1"),
        ],
        applied_command_ids: Vec::new(),
        command_block_reason: None,
    }
}

async fn handle_list_bindable(State(st): State<Arc<LifecycleHubState>>) -> Response {
    let guard = match st.data.read() { Ok(g) => g, Err(_) => return err_resp(&HubError::unavailable("storage_unavailable")) };
    let mut items = Vec::new();
    for id in guard.installations.keys() {
        items.push(json!({"installation_id": id, "status": "enrolled"}));
    }
    for id in guard.pending_enrollments.keys() {
        items.push(json!({"installation_id": id, "status": "pending"}));
    }
    json_resp(StatusCode::OK, &json!({"installations": items}))
}

fn is_upgrade_policy(policy: &str) -> bool {
    matches!(policy, "auto" | "manual" | "patch-only-auto")
}

async fn handle_approve_enrollment(
    State(st): State<Arc<LifecycleHubState>>,
    AxPath(inst_id): AxPath<String>,
    req: Request,
) -> Response {
    let (_, body) = match read_json_limited(req, MAX_APPROVAL_BYTES, &st.remote_policy).await { Ok(v) => v, Err(e) => return err_resp(&e) };
    let key_id = body.get("installation_key_id").and_then(Value::as_str).unwrap_or("").trim();
    if key_id.is_empty() { return err_resp(&HubError::unprocessable("approval_invalid")); }
    let policy = body.get("upgrade_policy").and_then(Value::as_str).map_or("auto", str::trim);
    if !is_upgrade_policy(policy) { return err_resp(&HubError::unprocessable("upgrade_policy_invalid")); }
    let res = st.mutate_and_persist(|draft| {
        let Some(pending) = draft.pending_enrollments.get(&inst_id).cloned() else {
            return Err(HubError::not_found("not_pending"));
        };
        if pending.installation_key_id != key_id {
            return Err(HubError::conflict("installation_key_mismatch"));
        }
        draft.pending_enrollments.remove(&inst_id);
        draft.installations.insert(inst_id.clone(), enrolled(&inst_id, pending, policy));
        LifecycleHubState::append_audit(draft, "enrollment_approved", &inst_id, key_id);
        let _ = st.evaluate_and_plan_locked(draft, &inst_id);
        Ok(())
    });
    if let Err(e) = res { return err_resp(&e); }
    json_resp(StatusCode::OK, &json!({"enrolled": inst_id}))
}

async fn handle_reject_enrollment(
    State(st): State<Arc<LifecycleHubState>>,
    AxPath(inst_id): AxPath<String>,
    req: Request,
) -> Response {
    let (_, body) = match read_json_limited(req, MAX_APPROVAL_BYTES, &st.remote_policy).await { Ok(v) => v, Err(e) => return err_resp(&e) };
    let reason = body.get("reason").and_then(Value::as_str).unwrap_or("").trim();
    if reason.len() < 3 { return err_resp(&HubError::unprocessable("rejection_invalid")); }
    let res = st.mutate_and_persist(|draft| {
        if draft.pending_enrollments.remove(&inst_id).is_none() {
            return Err(HubError::not_found("not_pending"));
        }
        LifecycleHubState::append_audit(draft, "enrollment_rejected", &inst_id, reason);
        Ok(())
    });
    if let Err(e) = res { return err_resp(&e); }
    json_resp(StatusCode::OK, &json!({"rejected": inst_id}))
}

async fn handle_list_installations(
    State(st): State<Arc<LifecycleHubState>>,
    Query(q): Query<BTreeMap<String, String>>,
) -> Response {
    let guard = match st.data.read() { Ok(g) => g, Err(_) => return err_resp(&HubError::unavailable("storage_unavailable")) };
    let ch_f = q.get("channel").map(String::as_str);
    let h_f = q.get("health").map(String::as_str);
    let items: Vec<Value> = guard
        .installations
        .values()
        .filter(|i| ch_f.is_none_or(|c| i.channel == c))
        .filter(|i| h_f.is_none_or(|h| i.health.as_deref() == Some(h)))
        .map(|i| LifecycleHubState::build_installation_summary(&guard, i))
        .collect();
    json_resp(StatusCode::OK, &json!({"installations": items}))
}

async fn handle_get_installation(State(st): State<Arc<LifecycleHubState>>, AxPath(inst_id): AxPath<String>) -> Response {
    let guard = match st.data.read() { Ok(g) => g, Err(_) => return err_resp(&HubError::unavailable("storage_unavailable")) };
    let Some(inst) = guard.installations.get(&inst_id) else {
        return err_resp(&HubError::not_found("unknown_installation"));
    };
    json_resp(StatusCode::OK, &LifecycleHubState::build_installation_detail(&guard, inst))
}

/// Shared signed-plan payload builder for `GET .../plan` and `GET .../plans/{plan_id}`.
fn build_plan_payload(plan: &crate::hub_state::PlanRecord, include_history: bool) -> Value {
    let mut payload = json!({
        "plan_id": plan.plan_id,
        "installation_id": plan.installation_id,
        "sequence": plan.sequence,
        "plan_type": plan.plan_type,
        "target_release_id": plan.target_release_id,
        "target_release_digest": plan.target_release_digest,
        "target_images": plan.target_images,
        "target_schema_revision": plan.target_schema_revision,
        "source_state_digest": plan.source_state_digest,
        "configuration_digest": plan.configuration_digest,
        "hub_key_id": plan.hub_key_id,
        "entity_ids": plan.entity_ids,
        "expires_at": plan.expires_at,
        "exact_plan_digest": plan.exact_plan_digest,
        "signature": plan.signature,
    });
    let Some(obj) = payload.as_object_mut() else { return payload; };
    if include_history {
        obj.insert(String::from("status"), json!(plan.derived_status()));
        obj.insert(String::from("events"), json!(plan.events));
        obj.insert(String::from("evaluations"), json!(plan.evaluations));
        obj.insert(String::from("reports"), json!(plan.reports));
    }
    if let Some(ref src_reg) = plan.target_source_registry {
        obj.insert(String::from("target_source_registry"), Value::String(src_reg.clone()));
    }
    if let Some(ref ed) = plan.target_edition {
        obj.insert(String::from("target_edition"), Value::String(ed.clone()));
    }
    if !plan.target_stencil_env.is_empty() {
        obj.insert(String::from("target_stencil_env"), json!(plan.target_stencil_env));
    }
    if let Some(ref handoff) = plan.entitlement_carrier_handoff {
        obj.insert(String::from("entitlement_carrier_handoff"), handoff.clone());
    }
    if let Some(ref nbf) = plan.not_before {
        obj.insert(String::from("not_before"), Value::String(nbf.clone()));
    }
    if let Some(ref dom) = plan.signature_domain {
        obj.insert(String::from("signature_domain"), Value::String(dom.clone()));
    }
    payload
}

async fn handle_get_plan(State(st): State<Arc<LifecycleHubState>>, AxPath(inst_id): AxPath<String>) -> Response {
    let guard = match st.data.read() { Ok(g) => g, Err(_) => return err_resp(&HubError::unavailable("storage_unavailable")) };
    let Some(inst) = guard.installations.get(&inst_id) else {
        return err_resp(&HubError::not_found("unknown_installation"));
    };
    if crate::hub_installation_admin::is_decommissioned(&inst.enrollment) {
        return err_resp(&HubError::new(410, "installation_decommissioned"));
    }
    let now_s = format_utc_rfc3339_now();
    let Some(plan) = guard
        .plans
        .values()
        .find(|p| p.installation_id == inst_id && p.is_open() && p.expires_at.as_str() > now_s.as_str())
    else {
        return empty_resp(StatusCode::NO_CONTENT);
    };
    json_resp(StatusCode::OK, &build_plan_payload(plan, false))
}

async fn handle_get_plan_detail(
    State(st): State<Arc<LifecycleHubState>>,
    AxPath((inst_id, plan_id)): AxPath<(String, String)>,
) -> Response {
    let guard = match st.data.read() { Ok(g) => g, Err(_) => return err_resp(&HubError::unavailable("storage_unavailable")) };
    let Some(plan) = guard.plans.get(&plan_id).filter(|p| p.installation_id == inst_id) else {
        return err_resp(&HubError::not_found("unknown_plan"));
    };
    json_resp(StatusCode::OK, &build_plan_payload(plan, true))
}

async fn handle_post_state(
    State(st): State<Arc<LifecycleHubState>>,
    AxPath(inst_id): AxPath<String>,
    req: Request,
) -> Response {
    let (headers, body) = match read_json_limited(req, MAX_STATE_BYTES, &st.remote_policy).await { Ok(v) => v, Err(e) => return err_resp(&e) };
    let reported_at = body.get("reported_at").and_then(Value::as_str).unwrap_or("").trim();
    let Some(reported_unix) = parse_rfc3339_to_unix(reported_at) else {
        return err_resp(&HubError::unprocessable("state_invalid"));
    };
    if reported_unix > crate::hub_state::now_unix_secs().saturating_add(MAX_AGENT_CLOCK_SKEW_SECS) {
        return err_resp(&HubError::unprocessable("reported_at_in_future"));
    }
    let provided_sig = headers
        .get("x-fdai-agent-signature")
        .and_then(|v| v.to_str().ok())
        .or_else(|| body.get("signature").and_then(Value::as_str))
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let res = st.mutate_and_persist(|draft| {
        let Some(inst) = draft.installations.get_mut(&inst_id) else {
            return Err(HubError::not_found("unknown_installation"));
        };
        if crate::hub_installation_admin::is_decommissioned(&inst.enrollment) {
            return Err(HubError::new(410, "installation_decommissioned"));
        }
        if st.remote_policy.is_remote_mode() && provided_sig.is_none() {
            return Err(HubError::new(403, "agent_signature_required"));
        }
        if let Some(sig) = provided_sig {
            let Some(pk) = inst.installation_public_key_b64.as_deref() else {
                return Err(HubError::new(403, "installation_public_key_missing"));
            };
            if !crate::hub_edition_routes::verify_state_signature(&inst_id, reported_at, &body, pk, sig) {
                return Err(HubError::new(403, "invalid_agent_signature"));
            }
        }
        // Strictly increasing: an equal timestamp is a replay (409, no audit append).
        if parse_rfc3339_to_unix(&inst.reported_at).is_some_and(|prev_u| reported_unix <= prev_u) {
            return Err(HubError::conflict("stale_state"));
        }
        let before = inst.clone();
        inst.reported_at = reported_at.to_string();
        if let Some(sr) = body.get("schema_revision").and_then(Value::as_u64) { inst.schema_revision = sr; }
        if let Some(cr) = body.get("current_release").and_then(Value::as_str) { inst.current_release = Some(cr.to_string()); }
        crate::hub_edition_routes::apply_reported_edition_and_topology(inst, &body);
        if let Some(h) = body.get("health").and_then(Value::as_str) { inst.health = Some(h.to_string()); }
        if let Some(ents) = body.get("entities").and_then(|v| serde_json::from_value::<Vec<EntityRecord>>(v.clone()).ok()) {
            inst.entities = ents;
        }
        if crate::hub_state::installation_report_changed(&before, inst) {
            LifecycleHubState::append_audit(draft, "state_recorded", &inst_id, reported_at);
        }
        let _ = st.evaluate_and_plan_locked(draft, &inst_id);
        Ok(())
    });
    if let Err(e) = res { return err_resp(&e); }
    empty_resp(StatusCode::ACCEPTED)
}

async fn handle_post_report(
    State(st): State<Arc<LifecycleHubState>>,
    AxPath((inst_id, plan_id)): AxPath<(String, String)>,
    req: Request,
) -> Response {
    let (headers, body) = match read_json_limited(req, MAX_REPORT_BYTES, &st.remote_policy).await { Ok(v) => v, Err(e) => return err_resp(&e) };
    let attempt = match body.get("attempt").and_then(Value::as_u64) {
        Some(a) if a >= 1 => a,
        _ => return err_resp(&HubError::unprocessable("report_invalid")),
    };
    let outcome = body.get("outcome").and_then(Value::as_str).unwrap_or("").trim().to_string();
    let reason_code = body.get("reason_code").and_then(Value::as_str).unwrap_or("ok").to_string();
    let summary = body.get("summary").and_then(Value::as_str).unwrap_or("").to_string();
    let reported_at = body.get("reported_at").and_then(Value::as_str).map(str::trim).map(String::from).unwrap_or_else(format_utc_rfc3339_now);
    match parse_rfc3339_to_unix(&reported_at) {
        None => return err_resp(&HubError::unprocessable("report_invalid")),
        Some(u) if u > crate::hub_state::now_unix_secs().saturating_add(MAX_AGENT_CLOCK_SKEW_SECS) => {
            return err_resp(&HubError::unprocessable("reported_at_in_future"));
        }
        Some(_) => {}
    }
    let exact_digest = body
        .get("exact_plan_digest")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    if exact_digest.is_none() {
        return err_resp(&HubError::unprocessable("report_invalid"));
    }
    let observed_schema_revision = body.get("observed_schema_revision").and_then(Value::as_u64);
    let observed_health = body.get("observed_health").and_then(Value::as_str).map(String::from);
    let provided_sig = headers
        .get("x-fdai-agent-signature")
        .and_then(|v| v.to_str().ok())
        .or_else(|| body.get("signature").and_then(Value::as_str))
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if outcome.is_empty() { return err_resp(&HubError::unprocessable("report_invalid")); }

    let res = st.mutate_and_persist(|draft| {
        if st.remote_policy.is_remote_mode() && provided_sig.is_none() {
            return Err(HubError::new(403, "agent_signature_required"));
        }
        if draft
            .installations
            .get(&inst_id)
            .is_some_and(|i| crate::hub_installation_admin::is_decommissioned(&i.enrollment))
        {
            return Err(HubError::new(410, "installation_decommissioned"));
        }
        let mut verified_rollback = None;
        let mut verified_stencil_rollback = None;
        if let Some(sig) = provided_sig {
            let Some(pk) = draft
                .installations
                .get(&inst_id)
                .and_then(|i| i.installation_public_key_b64.as_deref())
            else {
                return Err(HubError::new(403, "installation_public_key_missing"));
            };
            verified_stencil_rollback = crate::hub_edition_routes::verify_report_signature_and_stencil_rollback(
                &inst_id, &plan_id, attempt, &outcome, &reason_code, exact_digest.as_deref(),
                &reported_at, &body, pk, sig,
            )?;
            if let Some(rollback) = body.get("rollback_readback") {
                let (Some(release_id), Some(image_digest), Some(proof_signature)) = (
                    rollback.get("release_id").and_then(Value::as_str),
                    rollback.get("image_digest").and_then(Value::as_str),
                    rollback.get("signature").and_then(Value::as_str),
                ) else {
                    return Err(HubError::unprocessable("invalid_rollback_readback"));
                };
                if outcome != "rolled-back" || reason_code != "health_check_failed_rolled_back"
                    || exact_digest.is_none() || !crate::hub_catalog::is_valid_sha256_digest(image_digest)
                {
                    return Err(HubError::unprocessable("invalid_rollback_readback"));
                }
                let proof = canonical_json_bytes(&json!({
                    "schema": "fdai.lifecycle.rollback-readback.v1",
                    "installation_id": inst_id, "plan_id": plan_id,
                    "exact_plan_digest": exact_digest, "attempt": attempt, "reported_at": reported_at,
                    "release_id": release_id, "image_digest": image_digest,
                }));
                if !LifecycleHubState::verify_ed25519_b64(pk, &proof, proof_signature) {
                    return Err(HubError::new(403, "invalid_rollback_readback_signature"));
                }
                verified_rollback = Some(crate::hub_state::VerifiedRollbackReadback {
                    release_id: release_id.to_owned(),
                    image_digest: image_digest.to_owned(),
                });
            }
        } else if body.get("rollback_readback").is_some() {
            return Err(HubError::new(403, "rollback_readback_signature_required"));
        }
        let Some(plan) = draft.plans.get_mut(&plan_id).filter(|p| p.installation_id == inst_id) else {
            return Err(HubError::not_found("unknown_plan"));
        };
        if plan.reports.iter().any(|r| matches!(r.outcome.as_str(), "succeeded" | "applied" | "failed" | "rolled-back")) {
            return Err(HubError::conflict("report_progression_invalid"));
        }
        if let Some(ref d) = exact_digest {
            if d != &plan.exact_plan_digest {
                return Err(HubError::conflict("plan_digest_mismatch"));
            }
        }
        let expected_attempt = plan.reports.len() as u64 + 1;
        if attempt > expected_attempt {
            return Err(HubError::conflict("report_attempt_gap"));
        }
        if attempt < expected_attempt {
            return Err(HubError::conflict("report_conflict"));
        }
        let now_s = format_utc_rfc3339_now();
        let plan_type = plan.plan_type.clone();
        let target_rel = plan.target_release_id.clone();
        let target_ed = plan.target_edition.clone();
        let target_schema = plan.target_schema_revision;
        let observed_edition = body
            .get("observed_edition")
            .and_then(Value::as_str)
            .and_then(fdai_contracts::console_menu_catalog::normalize_edition_id)
            .map(String::from);
        let observed_entitlement_status = body
            .get("observed_entitlement_status")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| matches!(*s, "lite-free" | "carrier-staged" | "active-full" | "trial-active" | "not-activated"))
            .map(String::from);
        plan.reports.push(PlanReportRecord {
            plan_id: plan_id.clone(),
            attempt,
            outcome: outcome.clone(),
            reason_code: reason_code.clone(),
            exact_plan_digest: exact_digest.clone(),
            summary: summary.clone(),
            reported_at: reported_at.clone(),
            received_at: now_s.clone(),
            authenticated: provided_sig.is_some(),
            rollback_readback: verified_rollback,
            stencil_rollback_readback: verified_stencil_rollback,
        });
        if matches!(outcome.as_str(), "succeeded" | "applied") {
            if let Some(inst) = draft.installations.get_mut(&inst_id) {
                if plan_type == "edition-upgrade" {
                    let effective_ed = observed_edition.or(target_ed);
                    if let Some(ref ed) = effective_ed {
                        inst.current_edition = Some(ed.clone());
                        if inst.approved_target_edition.as_deref() == Some(ed.as_str()) {
                            inst.approved_target_edition = None;
                        }
                        if inst.desired_edition.as_deref() == Some(ed.as_str()) {
                            inst.desired_edition = Some(ed.clone());
                        }
                    }
                    if let Some(es) = observed_entitlement_status {
                        inst.entitlement_status = Some(es);
                    }
                    if inst.current_release.is_none() && target_rel != "current" {
                        inst.current_release = Some(target_rel);
                    }
                } else {
                    if inst.approved_target_release.as_deref() == Some(target_rel.as_str()) {
                        inst.approved_target_release = None;
                    }
                    inst.current_release = Some(target_rel);
                }
                inst.reported_at = reported_at.clone();
                inst.health = Some(observed_health.clone().unwrap_or_else(|| String::from("healthy")));
                if let Some(sr) = observed_schema_revision.or(target_schema) {
                    if sr >= inst.schema_revision {
                        inst.schema_revision = sr;
                    }
                }
            }
            LifecycleHubState::supersede_open_plans(draft, &inst_id, &now_s);
        } else if outcome == "failed" || outcome == "rolled-back" {
            if let Some(inst) = draft.installations.get_mut(&inst_id) {
                if plan_type == "edition-upgrade" {
                    inst.approved_target_edition = None;
                    inst.override_maintenance_window = false;
                }
                inst.suppressions.push(SuppressionRecord {
                    scope: String::from("installation"),
                    starts_at: now_s.clone(),
                    ends_at: crate::hub_state::format_unix_rfc3339(crate::hub_state::now_unix_secs().saturating_add(3600)),
                    origin: String::from("failure"),
                    failed_plan_id: Some(plan_id.clone()),
                    lifted: false,
                });
            }
            LifecycleHubState::supersede_open_plans(draft, &inst_id, &now_s);
        }
        LifecycleHubState::append_audit(draft, "plan_report_recorded", &inst_id, &format!("{plan_id}:{outcome}"));
        Ok(())
    });
    if let Err(e) = res { return err_resp(&e); }
    empty_resp(StatusCode::ACCEPTED)
}

async fn handle_post_suppression(
    State(st): State<Arc<LifecycleHubState>>,
    AxPath(inst_id): AxPath<String>,
    req: Request,
) -> Response {
    let (_, body) = match read_json_limited(req, MAX_APPROVAL_BYTES, &st.remote_policy).await { Ok(v) => v, Err(e) => return err_resp(&e) };
    let scope = body.get("scope").and_then(Value::as_str).unwrap_or("installation").to_string();
    let starts_at = body.get("starts_at").and_then(Value::as_str).map(str::trim).map(String::from).unwrap_or_else(format_utc_rfc3339_now);
    let ends_at = body.get("ends_at").and_then(Value::as_str).unwrap_or("").trim().to_string();
    let conf = body.get("confirmation").and_then(Value::as_str).unwrap_or("");
    if ends_at.is_empty() || conf != inst_id {
        return err_resp(&HubError::unprocessable("suppression_invalid"));
    }
    let (Some(start_u), Some(end_u)) = (parse_rfc3339_to_unix(&starts_at), parse_rfc3339_to_unix(&ends_at)) else {
        return err_resp(&HubError::unprocessable("suppression_invalid"));
    };
    if end_u <= start_u {
        return err_resp(&HubError::unprocessable("suppression_window_invalid"));
    }
    let (starts_at, ends_at) = (crate::hub_state::format_unix_rfc3339(start_u), crate::hub_state::format_unix_rfc3339(end_u));
    let rec = SuppressionRecord {
        scope: scope.clone(),
        starts_at,
        ends_at,
        origin: String::from("manual"),
        failed_plan_id: None,
        lifted: false,
    };
    let res = st.mutate_and_persist(|draft| {
        let Some(inst) = draft.installations.get_mut(&inst_id) else {
            return Err(HubError::not_found("unknown_installation"));
        };
        inst.suppressions.push(rec.clone());
        let now_s = format_utc_rfc3339_now();
        LifecycleHubState::supersede_open_plans(draft, &inst_id, &now_s);
        LifecycleHubState::append_audit(draft, "suppression_added", &inst_id, &scope);
        Ok(())
    });
    if let Err(e) = res { return err_resp(&e); }
    json_resp(StatusCode::OK, &json!(rec))
}

async fn handle_lift_suppression(
    State(st): State<Arc<LifecycleHubState>>,
    AxPath(inst_id): AxPath<String>,
    req: Request,
) -> Response {
    let (_, body) = match read_json_limited(req, MAX_APPROVAL_BYTES, &st.remote_policy).await { Ok(v) => v, Err(e) => return err_resp(&e) };
    let scope = body.get("scope").and_then(Value::as_str).unwrap_or("installation");
    let conf = body.get("confirmation").and_then(Value::as_str).unwrap_or("");
    if conf != inst_id { return err_resp(&HubError::unprocessable("suppression_invalid")); }
    let res = st.mutate_and_persist(|draft| {
        let Some(inst) = draft.installations.get_mut(&inst_id) else {
            return Err(HubError::not_found("unknown_installation"));
        };
        let mut lifted = 0_usize;
        for s in &mut inst.suppressions {
            if !s.lifted && s.scope == scope {
                s.lifted = true;
                lifted += 1;
            }
        }
        LifecycleHubState::append_audit(draft, "suppression_lifted", &inst_id, scope);
        let _ = st.evaluate_and_plan_locked(draft, &inst_id);
        Ok(lifted)
    });
    match res {
        Ok(lifted) => json_resp(StatusCode::OK, &json!({"lifted": lifted, "scope": scope})),
        Err(e) => err_resp(&e),
    }
}

async fn handle_get_execution_settings(State(st): State<Arc<LifecycleHubState>>, AxPath(inst_id): AxPath<String>) -> Response {
    let guard = match st.data.read() { Ok(g) => g, Err(_) => return err_resp(&HubError::unavailable("storage_unavailable")) };
    let Some(inst) = guard.installations.get(&inst_id) else { return err_resp(&HubError::not_found("unknown_installation")); };
    json_resp(StatusCode::OK, &json!({
        "settings_digest": inst.settings_digest,
        "product": inst.product,
        "windows": inst.windows,
        "plan_duration_minutes": inst.plan_duration_minutes,
        "upgrade_policy": if inst.upgrade_policy.is_empty() { "auto" } else { inst.upgrade_policy.as_str() },
        "approved_target_release": inst.approved_target_release,
    }))
}

async fn handle_post_execution_settings(
    State(st): State<Arc<LifecycleHubState>>,
    AxPath(inst_id): AxPath<String>,
    req: Request,
) -> Response {
    let (_, body) = match read_json_limited(req, MAX_APPROVAL_BYTES, &st.remote_policy).await { Ok(v) => v, Err(e) => return err_resp(&e) };
    let expected = body.get("expected_settings_digest").and_then(Value::as_str).unwrap_or("").trim();
    let conf = body.get("confirmation").and_then(Value::as_str).unwrap_or("");
    // The screen asks for the longer sentence.
    let is_confirmed = conf == inst_id || conf == format!("update execution settings {inst_id} {expected}");
    if !is_confirmed || expected.is_empty() {
        return err_resp(&HubError::unprocessable("execution_settings_invalid"));
    }
    if let Some(pol) = body.get("upgrade_policy").and_then(Value::as_str) {
        if !is_upgrade_policy(pol.trim()) {
            return err_resp(&HubError::unprocessable("upgrade_policy_invalid"));
        }
    }
    let res = st.mutate_and_persist(|draft| {
        let Some(inst) = draft.installations.get_mut(&inst_id) else { return Err(HubError::not_found("unknown_installation")); };
        if expected != inst.settings_digest {
            return Err(HubError::conflict("settings_digest_mismatch"));
        }
        if let Some(prod) = body.get("product").and_then(Value::as_str) {
            inst.product = Some(prod.to_string());
        }
        if let Some(wins) = body.get("windows").and_then(|v| serde_json::from_value::<Vec<MaintenanceWindow>>(v.clone()).ok()) {
            inst.windows = wins;
        }
        if let Some(dur) = body.get("plan_duration_minutes").and_then(Value::as_u64) {
            inst.plan_duration_minutes = dur.clamp(5, 1440) as u32;
        }
        if let Some(pol) = body.get("upgrade_policy").and_then(Value::as_str) {
            inst.upgrade_policy = pol.trim().to_string();
        }
        let new_dig = compute_settings_digest(inst.product.as_deref(), &inst.windows, inst.plan_duration_minutes);
        let changed = new_dig != inst.settings_digest || body.contains_key("upgrade_policy");
        inst.settings_digest = new_dig.clone();
        LifecycleHubState::append_audit(draft, "execution_settings_updated", &inst_id, &new_dig);
        let _ = st.evaluate_and_plan_locked(draft, &inst_id);
        Ok((changed, new_dig))
    });
    match res {
        Ok((changed, new_dig)) => json_resp(StatusCode::OK, &json!({"changed": changed, "settings_digest": new_dig})),
        Err(e) => err_resp(&e),
    }
}

async fn handle_approve_upgrade(
    State(st): State<Arc<LifecycleHubState>>,
    AxPath(inst_id): AxPath<String>,
    req: Request,
) -> Response {
    let (_, body) = match read_json_limited(req, MAX_APPROVAL_BYTES, &st.remote_policy).await { Ok(v) => v, Err(e) => return err_resp(&e) };
    let target_release = body.get("target_release_id").and_then(Value::as_str).unwrap_or("").trim().to_string();
    let conf = body.get("confirmation").and_then(Value::as_str).unwrap_or("").trim();
    if target_release.is_empty() || conf != target_release {
        return err_resp(&HubError::unprocessable("upgrade_approval_invalid"));
    }
    let res = st.mutate_and_persist(|draft| {
        let Some(inst) = draft.installations.get_mut(&inst_id) else {
            return Err(HubError::not_found("unknown_installation"));
        };
        inst.approved_target_release = Some(target_release.clone());
        LifecycleHubState::append_audit(draft, "upgrade_approved", &inst_id, &target_release);
        st.evaluate_and_plan_locked(draft, &inst_id)
    });
    match res {
        Ok(eval) => json_resp(StatusCode::OK, &json!({
            "installation_id": inst_id,
            "approved_target_release": target_release,
            "outcome": eval.outcome,
            "plan_id": eval.plan_id,
        })),
        Err(e) => err_resp(&e),
    }
}

async fn handle_list_audit(
    State(st): State<Arc<LifecycleHubState>>,
    Query(q): Query<BTreeMap<String, String>>,
) -> Response {
    let inst_f = q.get("installation_id").map(String::as_str);
    let action_f = q.get("action").map(String::as_str);
    let limit = q.get("limit").and_then(|s| s.parse::<usize>().ok()).unwrap_or(100).clamp(1, 500);
    let offset = q.get("offset").and_then(|s| s.parse::<usize>().ok()).unwrap_or(0);
    let (recs, intact) = match st.list_audit_page(inst_f, action_f, offset, limit).await {
        Ok(v) => v,
        Err(e) => return err_resp(&e),
    };
    let (anchor, checkpoint) = st
        .data
        .read()
        .ok()
        .map(|g| (g.audit_anchor.clone(), st.current_audit_checkpoint(&g)))
        .unwrap_or((None, None));
    json_resp(
        StatusCode::OK,
        &json!({
            "chain_intact": intact,
            "records": recs,
            "archive_anchor": anchor,
            "checkpoint": checkpoint,
        }),
    )
}

async fn handle_get_audit_checkpoint(State(st): State<Arc<LifecycleHubState>>) -> Response {
    let guard = match st.data.read() {
        Ok(g) => g,
        Err(_) => return err_resp(&HubError::unavailable("storage_unavailable")),
    };
    let intact = st.audit_chain_ok_cached(&guard);
    let checkpoint = st.current_audit_checkpoint(&guard);
    let external_configured = st.audit_checkpoint_path().is_some();
    json_resp(
        StatusCode::OK,
        &json!({
            "chain_intact": intact,
            "external_checkpoint_configured": external_configured,
            "checkpoint": checkpoint,
        }),
    )
}

async fn handle_list_configurations(State(st): State<Arc<LifecycleHubState>>) -> Response {
    let guard = match st.data.read() { Ok(g) => g, Err(_) => return err_resp(&HubError::unavailable("storage_unavailable")) };
    let mut by_dig: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for inst in guard.installations.values() {
        by_dig.entry(inst.configuration_digest.clone()).or_default().push(inst.installation_id.clone());
    }
    // W2-15: never fabricate `imported_at` / key counts. Report the recorded import time and
    // counts only when a configuration import record exists; otherwise omit them.
    let items: Vec<Value> = by_dig.into_iter().map(|(dig, ids)| {
        let mut item = json!({
            "digest": dig,
            "installation_ids": ids,
            "signature_status": "not-recorded",
        });
        let recorded = ids.iter().filter_map(|id| guard.configurations.get(id)).find(|c| {
            c.get("digest").and_then(Value::as_str) == Some(dig.as_str())
        });
        let imported_at = recorded
            .and_then(|c| c.get("imported_at").or_else(|| c.get("updated_at")))
            .and_then(Value::as_str);
        if let Some(obj) = item.as_object_mut() {
            obj.insert(String::from("imported_at"), imported_at.map_or(Value::Null, |t| Value::String(t.to_string())));
            for key in ["schema_key_count", "override_count"] {
                if let Some(n) = recorded.and_then(|c| c.get(key)).and_then(Value::as_u64) {
                    obj.insert(String::from(key), json!(n));
                }
            }
        }
        item
    }).collect();
    json_resp(StatusCode::OK, &json!({"configurations": items}))
}

async fn handle_get_commands(State(st): State<Arc<LifecycleHubState>>) -> Response {
    let guard = match st.data.read() { Ok(g) => g, Err(_) => return err_resp(&HubError::unavailable("storage_unavailable")) };
    let now_u = crate::hub_state::now_unix_secs();
    let items: Vec<Value> = guard.commands.iter().rev().map(|c| {
        let (active, expired) = crate::hub_state::command_window_state(c, now_u);
        json!({
            "command_id": c.command_id, "installation_id": c.installation_id, "kind": c.kind,
            "actor": c.actor, "reason": c.reason, "scope": c.scope, "starts_at": c.starts_at,
            "expires_at": c.expires_at, "active": active, "expired": expired,
            "reconciles_to_git_on_expiry": true, "target_action_type": c.target_action_type,
            "target_mode": c.target_mode, "target_autonomy": c.target_autonomy,
            "engage_kill_switch": c.engage_kill_switch, "bypass_scopes": c.bypass_scopes,
            "override_count": c.override_count,
        })
    }).collect();
    json_resp(StatusCode::OK, &json!({"commands": items}))
}

async fn handle_get_confirmations(State(st): State<Arc<LifecycleHubState>>) -> Response {
    let guard = match st.data.read() { Ok(g) => g, Err(_) => return err_resp(&HubError::unavailable("storage_unavailable")) };
    let items: Vec<Value> = guard.confirmations.iter().rev().map(|c| {
        let plan_current = guard.plans.get(&c.plan_id).is_some_and(|p| p.is_open() && p.exact_plan_digest == c.exact_plan_digest);
        json!({
            "installation_id": c.installation_id, "plan_id": c.plan_id, "exact_plan_digest": c.exact_plan_digest,
            "change_kind": c.change_kind, "title": c.title, "summary": c.summary, "impact": c.impact,
            "replace_count": c.replace_count, "delete_count": c.delete_count,
            "affected_addresses": c.affected_addresses, "foundation_ownership_verified": c.foundation_ownership_verified,
            "within_local_envelope": c.within_local_envelope, "dry_run_succeeded": c.dry_run_succeeded,
            "status": c.status, "plan_current": plan_current, "created_at": c.created_at,
            "decided_by": c.decided_by, "decided_at": c.decided_at, "decision_reason": c.decision_reason,
        })
    }).collect();
    json_resp(StatusCode::OK, &json!({"confirmations": items}))
}

async fn handle_post_confirmation_proposal(
    State(st): State<Arc<LifecycleHubState>>,
    AxPath((inst_id, plan_id)): AxPath<(String, String)>,
    req: Request,
) -> Response {
    let (_, body) = match read_json_limited(req, MAX_APPROVAL_BYTES, &st.remote_policy).await { Ok(v) => v, Err(e) => return err_resp(&e) };
    let res = st.mutate_and_persist(|draft| {
        let Some(plan) = draft.plans.get(&plan_id).filter(|p| p.installation_id == inst_id).cloned() else {
            return Err(HubError::not_found("unknown_plan"));
        };
        let rec = DestructiveConfirmationRecord {
            installation_id: inst_id.clone(),
            plan_id: plan_id.clone(),
            exact_plan_digest: plan.exact_plan_digest,
            change_kind: body.get("change_kind").and_then(Value::as_str).unwrap_or("resource-replacement").to_string(),
            title: body.get("title").and_then(Value::as_str).unwrap_or("Destructive plan change").to_string(),
            summary: body.get("summary").and_then(Value::as_str).unwrap_or("").to_string(),
            impact: body.get("impact").and_then(Value::as_str).unwrap_or("").to_string(),
            replace_count: body.get("replace_count").and_then(Value::as_u64).unwrap_or(0),
            delete_count: body.get("delete_count").and_then(Value::as_u64).unwrap_or(0),
            affected_addresses: body.get("affected_addresses").and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect()).unwrap_or_default(),
            foundation_ownership_verified: body.get("foundation_ownership_verified").and_then(Value::as_bool).unwrap_or(false),
            within_local_envelope: body.get("within_local_envelope").and_then(Value::as_bool).unwrap_or(false),
            dry_run_succeeded: body.get("dry_run_succeeded").and_then(Value::as_bool).unwrap_or(false),
            status: String::from("pending"),
            created_at: format_utc_rfc3339_now(),
            decided_by: None,
            decided_at: None,
            decision_reason: None,
        };
        draft.confirmations.push(rec.clone());
        LifecycleHubState::append_audit(draft, "destructive_confirmation_proposed", &inst_id, &plan_id);
        Ok(rec)
    });
    match res {
        Ok(rec) => json_resp(StatusCode::CREATED, &json!(rec)),
        Err(e) => err_resp(&e),
    }
}

async fn handle_post_confirmation_decision(
    State(st): State<Arc<LifecycleHubState>>,
    AxPath((inst_id, plan_id)): AxPath<(String, String)>,
    req: Request,
) -> Response {
    let req_principal = req.extensions().get::<fdai_http_runtime::VerifiedHubPrincipal>().cloned();
    let (_, body) = match read_json_limited(req, MAX_APPROVAL_BYTES, &st.remote_policy).await { Ok(v) => v, Err(e) => return err_resp(&e) };
    let decision = body.get("decision").and_then(Value::as_str).unwrap_or("");
    if !matches!(decision, "confirm" | "hold") { return err_resp(&HubError::unprocessable("decision_invalid")); }
    let exp_dig = body.get("expected_plan_digest").and_then(Value::as_str).unwrap_or("");
    let reason = body.get("reason").and_then(Value::as_str).unwrap_or("").trim().to_string();
    let conf = body.get("confirmation").and_then(Value::as_str).unwrap_or("");
    if conf != plan_id || reason.len() < 3 {
        return err_resp(&HubError::unprocessable("decision_confirmation_invalid"));
    }
    let confirmed_addrs: Vec<String> = body
        .get("confirmed_addresses")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
        .unwrap_or_default();
    let actor = crate::hub_security_helpers::resolve_request_actor(&st, req_principal.as_ref());
    let outcome = st.mutate_and_persist(|draft| {
        let plan_is_open = draft.plans.get(&plan_id).is_some_and(|p| p.installation_id == inst_id && p.is_open());
        let Some(item) = draft.confirmations.iter_mut().rev().find(|c| c.installation_id == inst_id && c.plan_id == plan_id) else {
            return Err(HubError::not_found("confirmation_not_found"));
        };
        if !plan_is_open {
            item.status = String::from("invalidated");
            LifecycleHubState::append_audit(draft, "destructive_confirmation_invalidated", &inst_id, &plan_id);
            return Ok(None);
        }
        if item.status != "pending" {
            return Err(HubError::conflict("confirmation_already_decided"));
        }
        if exp_dig != item.exact_plan_digest {
            return Err(HubError::conflict("plan_digest_mismatch"));
        }
        if decision == "confirm" && item.affected_addresses.iter().any(|addr| !confirmed_addrs.contains(addr)) {
            return Err(HubError::unprocessable("confirmed_addresses_mismatch"));
        }
        item.status = if decision == "confirm" { String::from("confirmed") } else { String::from("held") };
        item.decided_by = Some(actor.clone());
        item.decided_at = Some(format_utc_rfc3339_now());
        item.decision_reason = Some(reason.clone());
        let updated = item.clone();
        LifecycleHubState::append_audit(draft, "destructive_confirmation_decided", &inst_id, &format!("{plan_id}:{decision}"));
        Ok(Some(updated))
    });
    match outcome {
        Ok(Some(updated)) => json_resp(StatusCode::OK, &json!(updated)),
        Ok(None) => err_resp(&HubError::conflict("confirmation_invalidated")),
        Err(e) => err_resp(&e),
    }
}

pub fn build_lifecycle_hub_router_with_state(state: Arc<LifecycleHubState>) -> Router {
    build_lifecycle_hub_router_with_state_and_bootstrap(state, BootstrapDefaults::from_env())
}

pub fn build_lifecycle_hub_router_with_bootstrap(defaults: BootstrapDefaults) -> Router {
    let state = LifecycleHubState::open_from_env();
    if !defaults.release_hub_url.trim().is_empty() {
        if let Ok(mut guard) = state.data.write() {
            if guard.release_connection.source == "local-default" {
                guard.release_connection.endpoint = defaults.release_hub_url.clone();
            }
        }
    }
    let _ = spawn_catalog_update_poller(Arc::clone(&state));
    build_lifecycle_hub_router_with_state_and_bootstrap(state, defaults)
}

pub fn build_lifecycle_hub_router_with_state_and_bootstrap(
    state: Arc<LifecycleHubState>,
    defaults: BootstrapDefaults,
) -> Router {
    let app = Router::new()
        .route("/healthz", get(handle_healthz).head(handle_healthz))
        .route("/readyz", get(handle_readyz).head(handle_readyz))
        .route("/metrics", get(handle_metrics))
        .route("/v1/hub/public-key", get(handle_hub_public_key))
        .route("/v1/setup/status", get(handle_setup_status))
        .merge(build_bootstrap_routes_with_defaults(Arc::clone(&state), defaults))
        .route("/auth/config", get(handle_auth_config))
        .route("/auth/session", get(handle_auth_session))
        .route("/auth/entra/login", post(handle_entra_login))
        .route("/auth/entra/logout", post(handle_entra_logout))
        .route("/v1/auth/session", get(handle_auth_session))
        .route("/v1/auth/entra/login", post(handle_entra_login))
        .route("/v1/auth/entra/logout", post(handle_entra_logout))
        .route("/v1/installations", get(handle_list_installations).head(handle_list_installations))
        .route("/v1/azure-installations", get(handle_list_azure_installations))
        .route("/v1/azure-installations/discover", post(handle_discover_azure_installations))
        .route("/v1/azure-installations/resources", get(crate::hub_azure_update_resources::handle_get_azure_installation_resources))
        .merge(crate::hub_vulnerability_data::routes())
        .route("/v1/azure-installations/update/dry-run", post(handle_start_azure_update_dry_run))
        .route("/v1/azure-installations/update", post(handle_start_azure_update))
        .route("/v1/azure-installations/update/status", get(handle_get_azure_update_status))
        .route("/v1/azure-installations/update/log", get(crate::hub_azure_update_report::handle_get_azure_update_log))
        .route("/v1/azure-installations/update/abort", post(handle_abort_azure_update))
        .route("/v1/installations/{installation_id}", get(handle_get_installation))
        .route("/v1/installations/{installation_id}/enrollment", post(handle_post_enrollment))
        .route("/v1/installations/{installation_id}/enrollment-request", post(handle_post_enrollment))
        .route("/v1/enrollments/{installation_id}/requests", post(handle_post_enrollment))
        .route("/v1/enrollments/pending", get(handle_list_pending))
        .route("/v1/enrollments/pending/{installation_id}", get(handle_get_pending))
        .route("/v1/enrollments/bindable", get(handle_list_bindable))
        .route("/v1/installations/{installation_id}/enrollment/approve", post(handle_approve_enrollment))
        .route("/v1/installations/{installation_id}/enrollment/reject", post(handle_reject_enrollment))
        .route("/v1/installations/{installation_id}/plan", get(handle_get_plan))
        .route("/v1/installations/{installation_id}/plans/{plan_id}", get(handle_get_plan_detail))
        .route("/v1/installations/{installation_id}/plans/{plan_id}/reports", post(handle_post_report))
        .route("/v1/installations/{installation_id}/state", post(handle_post_state))
        .route("/v1/installations/{installation_id}/entitlement-handoff", get(handle_entitlement_handoff).post(handle_post_entitlement_handoff))
        .route("/v1/installations/{installation_id}/suppressions", post(handle_post_suppression))
        .route("/v1/installations/{installation_id}/suppressions/lift", post(handle_lift_suppression))
        .route("/v1/installations/{installation_id}/execution-settings", get(handle_get_execution_settings).post(handle_post_execution_settings))
        .route("/v1/installations/{installation_id}/approve-upgrade", post(handle_approve_upgrade))
        .route("/v1/installations/{installation_id}/edition-upgrade", get(handle_get_edition_upgrade_readiness).post(handle_post_edition_upgrade))
        .route("/v1/installations/{installation_id}/approve-edition-upgrade", post(handle_post_edition_upgrade))
        .route("/v1/installations/{installation_id}/application-binding", get(handle_get_execution_settings).post(handle_post_execution_settings))
        .route("/v1/installations/{installation_id}/channel", post(handle_update_installation_channel))
        .route("/v1/installations/{installation_id}/recompute", post(handle_recompute))
        .route("/v1/installations/{installation_id}/commands", post(crate::hub_lifecycle_commands::handle_post_command))
        .route("/v1/installations/{installation_id}/commands/active", get(crate::hub_lifecycle_commands::handle_get_active_commands))
        .route("/v1/installations/{installation_id}/rotate-key", post(crate::hub_installation_admin::handle_rotate_installation_key))
        .route("/v1/installations/{installation_id}/decommission", post(crate::hub_installation_admin::handle_decommission_installation))
        .route("/v1/installations/{installation_id}/plans/{plan_id}/confirmations", post(handle_post_confirmation_proposal))
        .route("/v1/installations/{installation_id}/plans/{plan_id}/confirmations/decision", post(handle_post_confirmation_decision))
        .route("/v1/installations/{installation_id}/configuration-keys", get(handle_config_keys_status))
        .route("/v1/installations/{installation_id}/configuration-keys/requests/{digest}", get(handle_config_keys_status))
        .route("/v1/installations/{installation_id}/configuration-keys/{operation}", post(handle_config_keys_op))
        .route("/v1/installations/{installation_id}/configuration", get(handle_config_read))
        .route("/v1/installations/{installation_id}/configuration/revisions/{digest}", get(handle_config_read))
        .route("/v1/installations/{installation_id}/configuration-scope/requests/{digest}", get(handle_config_read))
        .route("/v1/installations/{installation_id}/configuration/{operation}", post(handle_config_op))
        .route("/v1/installations/{installation_id}/configuration-scope/{operation}", post(handle_config_op))
        .route("/v1/installations/{installation_id}/stencil-state", put(handle_stencil_state_put))
        .route("/v1/installations/{installation_id}/stencil-readiness", get(handle_stencil_readiness_get))
        .route("/v1/installations/{installation_id}/stencil-reconcile", post(handle_stencil_reconcile_post))
        .route("/v1/installations/{installation_id}/{op}", post(handle_native_op))
        .route("/v1/commands", get(handle_get_commands))
        .route("/v1/confirmations", get(handle_get_confirmations))
        .route("/v1/bundle-imports", get(handle_get_bundle_imports).post(handle_post_bundle_import))
        .route("/v1/configurations", get(handle_list_configurations))
        .route("/v1/audit", get(handle_list_audit).head(handle_list_audit))
        .route("/v1/audit/checkpoint", get(handle_get_audit_checkpoint))
        .route("/v1/release-hub/connection", get(handle_get_release_hub_connection).post(handle_post_release_hub_connection))
        .route("/v1/release-hub/catalog", get(handle_release_hub_catalog_preview))
        .route("/v1/release-hub/provision", post(handle_release_hub_provision))
        .route("/v1/catalog/trust", get(handle_catalog_trust_get))
        .route("/v1/catalog/trust/approve", post(handle_catalog_trust_approve))
        .route("/v1/catalog/import", post(handle_catalog_import))
        .route("/v1/catalog/updates", get(handle_catalog_updates_get))
        .route("/v1/catalog/updates/check", post(handle_catalog_updates_check))
        .route("/v1/catalog/updates/apply", post(handle_catalog_updates_apply))
        .route("/v1/catalog/releases", get(handle_catalog_releases))
        .route("/v1/catalog/local-channels", get(handle_local_channels_get).post(handle_local_channels_post))
        .with_state(Arc::clone(&state));
    // The router above is the only HTTP surface (its routes are enumerated in
    // `hub_route_policy::HUB_ROUTE_POLICY`).
    let limiter = crate::hub_rate_limit::HubRateLimiter::from_env();
    app.layer(fdai_http_runtime::axum::middleware::from_fn_with_state(
        limiter,
        crate::hub_rate_limit::rate_limit_middleware,
    ))
    .layer(fdai_http_runtime::axum::middleware::from_fn_with_state(
        state,
        lifecycle_hub_guard_middleware,
    ))
}

pub fn build_lifecycle_hub_router() -> Router {
    build_lifecycle_hub_router_with_state(LifecycleHubState::open_from_env())
}

/// Spawns a single bounded background poller per `LifecycleHubState` that periodically runs
/// `execute_live_update_check` against the configured Release Hub to stage reviewed catalog
/// candidates without auto-mutating workloads. Disabled when `FDAI_LIFECYCLE_HUB_AUTO_POLL_INTERVAL_SECS=0`.
pub fn spawn_catalog_update_poller(state: Arc<LifecycleHubState>) -> Option<tokio::task::JoinHandle<()>> {
    let interval_secs = std::env::var("FDAI_LIFECYCLE_HUB_AUTO_POLL_INTERVAL_SECS")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .or_else(|| {
            std::env::var("FDAI_LIFECYCLE_HUB_UPDATE_CHECK_SECONDS")
                .ok()
                .and_then(|v| v.trim().parse::<u64>().ok())
        })
        .unwrap_or(300);
    if interval_secs == 0 || tokio::runtime::Handle::try_current().is_err() {
        return None;
    }
    if state
        .poller_started
        .compare_exchange(
            false,
            true,
            std::sync::atomic::Ordering::AcqRel,
            std::sync::atomic::Ordering::Acquire,
        )
        .is_err()
    {
        return None;
    }
    let period = std::time::Duration::from_secs(interval_secs.clamp(15, 86_400));
    Some(tokio::spawn(async move {
        let mut ticker = tokio::time::interval(period);
        // First tick fires immediately; delay initial network poll until first interval elapses.
        ticker.tick().await;
        loop {
            ticker.tick().await;
            let _ = execute_live_update_check(&state).await;
        }
    }))
}

#[cfg(test)]
#[path = "hub_routes_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "hub_security_tests.rs"]
mod security_tests;

#[cfg(test)]
#[path = "hub_w2_tests.rs"]
mod w2_tests;
