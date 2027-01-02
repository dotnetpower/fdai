// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Console v1 fail-closed RBAC access gate and self-service Access Request surface.
//!
//! Enforces FDAI's `user-rbac-and-identity.md` §11.3 contract inside `fdai-console-v1`:
//! - When Entra / Easy Auth enforcement is active, every Console page and data/SSE/search API
//!   requires a verified identity carrying at least one FDAI App Role (`Reader`, `Contributor`,
//!   `Approver`, or `Owner`).
//! - Authenticated users without an FDAI App Role are redirected from HTML pages to
//!   `/access-required` and receive `HTTP 403 Forbidden` JSON on `/api/*` endpoints (including
//!   `/api/v1/live/pulse` and `/api/v1/console/search`) without executing any DB query.
//! - Role-optional `/api/v1/auth/self` and `POST /api/v1/auth/access-requests/self` allow the
//!   signed-in principal to check their status and submit a server-pinned `Reader` access request
//!   persisted to PostgreSQL `state_kv` (`settings:iam:request:*`) for Owner review in Settings IAM.

use axum::{
    body::Body,
    extract::State,
    http::{header, HeaderMap, HeaderValue, Request, StatusCode},
    middleware::Next,
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
    Json, Router,
};
use fdai_http_runtime::auth::{
    verify_easy_auth_assertion_jwt_for_secret, OperatorAuthenticator, OperatorRole,
    VerifiedOperatorIdentity, READER_ROLES,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::account_profile::{self, ProfileCredential};
use crate::mutation_auth::{constant_time_eq_str, HEADER_OPERATOR_TOKEN};
use crate::repos;
use crate::AppState;

const ACCESS_REQUIRED_HTML: &str = include_str!("../templates/access_required.html");
const ACCESS_REQUIRED_CSS: &str = include_str!("../templates/access_required.css");
const SIGN_IN_URL: &str = "/.auth/login/aad?post_login_redirect_uri=/";
const SIGN_OUT_URL: &str = "/.auth/logout?post_logout_redirect_uri=/";
/// Signs out and stays on the platform's signed-out page; `SIGN_OUT_URL` returns to sign-in instead.
const END_SESSION_URL: &str = "/.auth/logout";
const MAX_DISPLAY_CLAIM_CHARS: usize = 160;
/// Requests from before the reason became optional carry this text instead of a reason.
const LEGACY_EMPTY_REASON: &str =
    "Self-service Reader access request submitted from Console sign-in gate.";
const MAX_SELF_REASON_CHARS: usize = 500;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/access-required", get(page_access_required))
        .route("/api/v1/auth/self", get(api_auth_self))
        .route(account_profile::PHOTO_URL, get(api_auth_self_photo))
        .route(
            "/api/v1/auth/access-requests/self",
            post(api_auth_self_access_request_create),
        )
}

/// Returns `true` when Console v1 must enforce Entra / Easy Auth RBAC on pages and data APIs.
/// Local developer mode (`FDAI_OPERATOR_API_DEV_MODE=1` or no Entra/Easy Auth configured) stays open.
pub fn is_console_access_gate_enforced(state: &AppState) -> bool {
    is_gate_enforced(state.trust_easy_auth)
}

/// The same for work without a request, which holds no [`AppState`].
pub(crate) fn is_gate_enforced(trust_easy_auth: bool) -> bool {
    if trust_easy_auth {
        return true;
    }
    let dev_mode = std::env::var("FDAI_OPERATOR_API_DEV_MODE")
        .ok()
        .is_some_and(|v| {
            matches!(
                v.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "yes" | "on"
            )
        });
    if dev_mode {
        return false;
    }
    std::env::var("FDAI_ENTRA_TENANT_ID").is_ok_and(|s| !s.trim().is_empty())
        && std::env::var("FDAI_API_AUDIENCE").is_ok_and(|s| !s.trim().is_empty())
}

fn is_always_public_path(path: &str) -> bool {
    matches!(
        path,
        "/healthz"
            | "/readyz"
            | "/access-required"
            | "/setup/mail-approval"
            | "/teams"
            | crate::domains::chat::OUTSIDE_CALL_PATH
            | "/api/v1/auth/self"
            | "/api/v1/auth/access-requests/self"
            | "/api/v4/auth/self"
            | "/api/v4/auth/access-requests/self"
            | "/favicon.ico"
            | "/apple-touch-icon.png"
            | "/fdai-console-shared.css"
            | "/fdai-console-i18n.js"
            | "/fdai-console-i18n-catalog.js"
    ) || path.starts_with("/assets/")
        || path.starts_with("/brand/")
        || path.starts_with("/.auth/")
        || crate::domains::aks_observers::is_relayed_path(path)
}

fn has_valid_operator_control_token(headers: &HeaderMap) -> bool {
    let Some(expected) = std::env::var("FDAI_OPERATOR_CONTROL_TOKEN")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| s.len() >= 16)
    else {
        return false;
    };
    headers
        .get(HEADER_OPERATOR_TOKEN)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .is_some_and(|provided| constant_time_eq_str(provided, &expected))
}

fn has_console_role(identity: &VerifiedOperatorIdentity) -> bool {
    identity
        .principal
        .roles
        .iter()
        .any(|role| READER_ROLES.contains(role))
}

fn pascal_role(role: OperatorRole) -> &'static str {
    match role {
        OperatorRole::Reader => "Reader",
        OperatorRole::Contributor => "Contributor",
        OperatorRole::Approver => "Approver",
        OperatorRole::Owner => "Owner",
        OperatorRole::BreakGlass => "BreakGlass",
    }
}

fn roles_vec(identity: &VerifiedOperatorIdentity) -> Vec<&'static str> {
    identity
        .principal
        .roles
        .iter()
        .filter(|role| READER_ROLES.contains(role))
        .map(|role| pascal_role(*role))
        .collect()
}

fn extract_bearer_token(headers: &HeaderMap) -> Option<&str> {
    let raw = headers.get(header::AUTHORIZATION)?.to_str().ok()?.trim();
    raw.strip_prefix("Bearer ")
        .or_else(|| raw.strip_prefix("bearer "))
        .map(str::trim)
        .filter(|t| !t.is_empty())
}

/// Reads one display-only claim from the bearer token. Callers MUST have verified the token first;
/// the value never takes part in an authorization decision.
fn verified_display_claim(headers: &HeaderMap, claim: &str) -> Option<String> {
    use fdai_http_runtime::base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use fdai_http_runtime::base64::Engine as _;
    let payload = extract_bearer_token(headers)?.split('.').nth(1)?;
    let claims: Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(payload).ok()?).ok()?;
    let value = claims.get(claim)?.as_str()?.trim();
    let usable = !value.is_empty()
        && value.chars().count() <= MAX_DISPLAY_CLAIM_CHARS
        && !value.chars().any(char::is_control);
    usable.then(|| value.to_string())
}

/// Describes how the current session signed in. Sign-out links exist only behind platform sign-in.
fn session_payload(source: &str, interactive: bool) -> Value {
    json!({
        "source": source,
        "interactive": interactive,
        "switch_account_url": interactive.then_some(SIGN_OUT_URL),
        "end_session_url": interactive.then_some(END_SESSION_URL)
    })
}

fn photo_url(readable: bool) -> Option<&'static str> {
    (readable && account_profile::photo_enabled()).then_some(account_profile::PHOTO_URL)
}

fn jwt_header_alg(token: &str) -> Option<String> {
    use fdai_http_runtime::base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use fdai_http_runtime::base64::Engine as _;
    let h_b64 = token.split('.').next()?;
    let bytes = URL_SAFE_NO_PAD.decode(h_b64).ok()?;
    let hdr: Value = serde_json::from_slice(&bytes).ok()?;
    hdr.get("alg").and_then(Value::as_str).map(str::to_string)
}

async fn resolve_console_identity(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<VerifiedOperatorIdentity, StatusCode> {
    let auth_header = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok());

    // Fast path: HS256 internal assertion JWT minted by `bridge_easy_auth_bearer`.
    if let (Some(token), Some(secret)) = (
        extract_bearer_token(headers),
        state.easy_auth_assertion_key.as_deref(),
    ) {
        if jwt_header_alg(token).as_deref() == Some("HS256") {
            return verify_easy_auth_assertion_jwt_for_secret(token, secret)
                .map_err(|_| StatusCode::UNAUTHORIZED);
        }
    }

    // Standard path: full OperatorAuthenticator (Entra RS256 JWKS / Easy Auth / static bearer).
    let authenticator =
        OperatorAuthenticator::from_env_for_request().await.map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    if authenticator.mode_label() == "fail-closed-unconfigured" {
        return Err(StatusCode::UNAUTHORIZED);
    }
    authenticator
        .authenticate(auth_header)
        .await
        .map_err(|_| StatusCode::UNAUTHORIZED)
}

/// Whose private data (such as chat history) a request may read or change.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PrivateDataViewer {
    /// `None` on a local console without a sign-in check, where one person owns everything.
    owner: Option<String>,
    /// Records written before ownership existed name nobody. Only an Owner may still open them.
    sees_unowned: bool,
}

impl PrivateDataViewer {
    /// The person who owns a stored record, for work that FDAI does for this person later. A record without
    /// an owner comes from a local console, where one person owns everything.
    pub(crate) fn of_record(owner: &str) -> Self {
        Self { owner: (!owner.is_empty()).then(|| owner.to_string()), sees_unowned: false }
    }

    #[cfg(test)]
    pub(crate) fn signed_in(owner: &str, sees_unowned: bool) -> Self {
        Self {
            owner: Some(owner.to_string()),
            sees_unowned,
        }
    }

    /// The owner to store on a new record. Empty on a local console.
    pub(crate) fn owner_id(&self) -> &str {
        self.owner.as_deref().unwrap_or("")
    }

    /// `None` means that no restriction applies.
    pub(crate) fn restriction(&self) -> Option<(&str, bool)> {
        self.owner.as_deref().map(|id| (id, self.sees_unowned))
    }

    /// Whether the viewer may see records about other people that only an Owner reviews.
    pub(crate) fn is_owner_role(&self) -> bool {
        self.restriction().is_none_or(|(_, owner_role)| owner_role)
    }

    /// The same limit as [`Self::may_access`], as an SQL condition on the column that names the owner.
    pub(crate) fn owner_condition(&self, column: &str) -> String {
        match self.restriction() {
            None => String::from("TRUE"),
            Some((viewer, sees_unowned)) => {
                let own = fdai_adapter_postgres::pg_quote_literal(viewer);
                if sees_unowned {
                    format!("{column} IN ({own}, '')")
                } else {
                    format!("{column} = {own}")
                }
            }
        }
    }

    pub(crate) fn may_access(&self, record_owner: &str) -> bool {
        match self.restriction() {
            None => true,
            Some((_, sees_unowned)) if record_owner.is_empty() => sees_unowned,
            Some((viewer, _)) => viewer == record_owner,
        }
    }
}

/// Who is asking, with the names to show next to the account ID in a record.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct SignedInPerson {
    pub(crate) subject_id: String,
    pub(crate) username: String,
    pub(crate) display_name: String,
}

impl SignedInPerson {
    /// Whether an ID or an email that someone typed means this person.
    pub(crate) fn is(&self, typed: &str) -> bool {
        !typed.is_empty()
            && [&self.subject_id, &self.username]
                .iter()
                .any(|own| own.eq_ignore_ascii_case(typed))
    }

    /// The name for a record about `subject_id`, or nothing when that is somebody else.
    pub(crate) fn name_for(&self, subject_id: &str) -> &str {
        if !self.is(subject_id) {
            ""
        } else if self.display_name.is_empty() {
            &self.username
        } else {
            &self.display_name
        }
    }
}

/// The verified person on a console with sign-in, or the Azure CLI user on a local console.
pub(crate) async fn signed_in_person(state: &AppState, headers: &HeaderMap) -> SignedInPerson {
    if is_console_access_gate_enforced(state) {
        return resolve_console_identity(state, headers)
            .await
            .map(|identity| SignedInPerson {
                subject_id: identity.principal.subject_id,
                username: identity.username.unwrap_or_default(),
                display_name: verified_display_claim(headers, "name").unwrap_or_default(),
            })
            .unwrap_or_default();
    }
    crate::domains::settings::resolve_cached_local_azure_principal()
        .await
        .map(|az| SignedInPerson {
            subject_id: az.subject_id,
            username: az.username,
            display_name: az.display_name.unwrap_or_default(),
        })
        .unwrap_or_default()
}

/// The verified person behind a request on a console with sign-in. `None` on a local console.
pub(crate) async fn signed_in_principal(state: &AppState, headers: &HeaderMap) -> Option<Value> {
    if !is_console_access_gate_enforced(state) {
        return None;
    }
    let identity = resolve_console_identity(state, headers).await.ok()?;
    Some(json!({
        "subject_id": identity.principal.subject_id,
        "username": identity.username,
        "display_name": verified_display_claim(headers, "name"),
        "roles": roles_vec(&identity),
    }))
}

pub(crate) async fn private_data_viewer(
    state: &AppState,
    headers: &HeaderMap,
) -> PrivateDataViewer {
    if !is_console_access_gate_enforced(state) {
        return PrivateDataViewer::default();
    }
    if let Ok(identity) = resolve_console_identity(state, headers).await {
        return PrivateDataViewer {
            owner: Some(identity.principal.subject_id.clone()),
            sees_unowned: identity.principal.roles.contains(&OperatorRole::Owner),
        };
    }
    // The gate lets a service through on the control token; it acts for the person it names.
    let service = if has_valid_operator_control_token(headers) {
        crate::mutation_auth::sanitized_actor_header(headers, "control-token")
    } else {
        String::from("unverified")
    };
    PrivateDataViewer {
        owner: Some(format!("service:{service}")),
        sees_unowned: false,
    }
}

fn no_store_json(status: StatusCode, payload: Value) -> Response {
    let mut resp = (status, Json(payload)).into_response();
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    resp
}

fn no_store_redirect(location: &str) -> Response {
    let mut resp = Redirect::to(location).into_response();
    *resp.status_mut() = StatusCode::SEE_OTHER;
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    resp
}

fn wants_api_response(path: &str, headers: &HeaderMap) -> bool {
    if path.starts_with("/api/") {
        return true;
    }
    headers
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|accept| {
            accept.contains("application/json") || accept.contains("text/event-stream")
        })
}

/// Middleware that enforces FDAI App Role presence on all protected Console routes and data APIs.
/// Must run *inside* `bridge_easy_auth_bearer` so Easy Auth headers are already promoted to Bearer JWT.
pub async fn enforce_console_access_gate(
    State(state): State<AppState>,
    req: Request<Body>,
    next: Next,
) -> Response {
    if !is_console_access_gate_enforced(&state) {
        return next.run(req).await;
    }

    let path = req.uri().path().to_string();
    if is_always_public_path(&path) {
        return next.run(req).await;
    }

    let is_api = wants_api_response(&path, req.headers());
    if is_api && has_valid_operator_control_token(req.headers()) {
        return next.run(req).await;
    }

    match resolve_console_identity(&state, req.headers()).await {
        Ok(identity) if has_console_role(&identity) => next.run(req).await,
        Ok(identity) => {
            if is_api {
                no_store_json(
                    StatusCode::FORBIDDEN,
                    json!({
                        "error": "access_role_required",
                        "code": "no_fdai_app_role",
                        "can_access_console": false,
                        "access_request_url": "/access-required",
                        "principal": {
                            "subject_id": identity.principal.subject_id,
                            "username": identity.username,
                            "roles": []
                        },
                        "message": "Signed-in account has no FDAI App Role assigned. Submit an access request at /access-required."
                    }),
                )
            } else {
                no_store_redirect("/access-required")
            }
        }
        Err(_) => {
            if is_api {
                no_store_json(
                    StatusCode::UNAUTHORIZED,
                    json!({
                        "error": "authentication_required",
                        "code": "sign_in_required",
                        "can_access_console": false,
                        "login_url": SIGN_IN_URL,
                        "message": "Sign in with Microsoft Entra ID to access FDAI Console APIs."
                    }),
                )
            } else {
                no_store_redirect("/access-required")
            }
        }
    }
}

async fn find_latest_self_request(state: &AppState, subject_id: &str) -> Option<Value> {
    if !state.db.is_configured() {
        return None;
    }
    let requests_kv =
        repos::settings::fetch_kv_prefix_list(&state.db, "settings:iam:request:", 100)
            .await
            .unwrap_or_default();
    let decisions_kv =
        repos::settings::fetch_kv_prefix_list(&state.db, "settings:iam:decision:", 100)
            .await
            .unwrap_or_default();

    let mut decision_by_req: HashMap<String, (String, String, String, String)> = HashMap::new();
    for (_k, v, ts) in decisions_kv {
        if let Some(req_id) = v.get("request_id").and_then(Value::as_str) {
            let dec = v
                .get("decision")
                .and_then(Value::as_str)
                .unwrap_or("decided")
                .to_string();
            let actor = v
                .get("actor_subject_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let note = v
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            decision_by_req
                .entry(req_id.to_string())
                .or_insert((dec, actor, note, ts));
        }
    }

    // `fetch_kv_prefix_list` orders by `updated_at DESC`, so the first match for this subject is latest.
    for (k, v, ts) in requests_kv {
        let req_sub = v
            .get("requester_subject_id")
            .and_then(Value::as_str)
            .unwrap_or("");
        let target_sub = v
            .get("target_subject_id")
            .and_then(Value::as_str)
            .unwrap_or("");
        if !req_sub.eq_ignore_ascii_case(subject_id) && !target_sub.eq_ignore_ascii_case(subject_id)
        {
            continue;
        }
        let req_id = v
            .get("request_id")
            .and_then(Value::as_str)
            .unwrap_or(k.strip_prefix("settings:iam:request:").unwrap_or(&k))
            .to_string();
        let (status, decided_by, reviewer_note, decided_at) = match decision_by_req.get(&req_id) {
            Some((dec, actor, note, dts)) => (
                if dec == "approve" {
                    "approved"
                } else {
                    "rejected"
                },
                actor.clone(),
                note.clone(),
                dts.clone(),
            ),
            None => ("pending", String::new(), String::new(), String::new()),
        };
        return Some(json!({
            "request_id": req_id,
            "requester_subject_id": req_sub,
            "requester_username": v.get("requester_username").and_then(Value::as_str).unwrap_or(""),
            "requested_role": v.get("requested_role").and_then(Value::as_str).unwrap_or("Reader"),
            "scope": v.get("scope").and_then(Value::as_str).unwrap_or("subscription"),
            "reason": v.get("reason").and_then(Value::as_str).filter(|r| *r != LEGACY_EMPTY_REASON).unwrap_or(""),
            "status": status,
            "created_at": ts,
            "decided_by": decided_by,
            "decided_at": decided_at,
            "reviewer_note": reviewer_note
        }));
    }
    None
}

async fn build_auth_self_payload(state: &AppState, headers: &HeaderMap) -> Value {
    if !is_console_access_gate_enforced(state) {
        let local_az = crate::domains::settings::resolve_cached_local_azure_principal().await;
        let (subject_id, username) = match local_az {
            Some(ref az) => (az.subject_id.as_str(), az.username.as_str()),
            None => ("local-dev-operator", "local-dev@localhost"),
        };
        // The operator service decides what this account may do, so its role is the one to show.
        let granted = state.upstream.get_json("/iam/self", None).await;
        let granted: Vec<&str> = granted
            .payload
            .as_ref()
            .filter(|_| granted.reachable && granted.status == 200)
            .and_then(|body| body.pointer("/principal/roles"))
            .and_then(Value::as_array)
            .map(|roles| roles.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let roles = if granted.is_empty() { vec!["Owner"] } else { granted };
        let tenant_id = local_az.as_ref().and_then(|az| az.tenant_id.as_deref());
        let tenant_name =
            account_profile::organization_name(tenant_id, ProfileCredential::LocalAzureCli).await;
        return json!({
            "authenticated": true,
            "can_access_console": true,
            "enforcement_active": false,
            "principal": {
                "subject_id": subject_id,
                "username": username,
                "display_name": local_az.as_ref().and_then(|az| az.display_name.as_deref()),
                "tenant_id": tenant_id,
                "tenant_name": tenant_name,
                "photo_url": photo_url(local_az.is_some()),
                "roles": roles
            },
            "session": session_payload(
                local_az.as_ref().map_or("local-dev", |az| az.auth_source),
                false
            ),
            "request": null,
            "persistence_available": state.db.settings_mutations_allowed(),
            "login_url": SIGN_IN_URL,
            "refresh_login_url": SIGN_IN_URL,
            "sign_out_url": SIGN_OUT_URL
        });
    }

    match resolve_console_identity(state, headers).await {
        Ok(identity) => {
            let roles = roles_vec(&identity);
            let can_access = !roles.is_empty();
            let request = if can_access {
                None
            } else {
                find_latest_self_request(state, &identity.principal.subject_id).await
            };
            let display_name = verified_display_claim(headers, "name")
                .filter(|name| identity.username.as_deref() != Some(name.as_str()));
            let tenant_id = verified_display_claim(headers, "tid");
            let tenant_name = if can_access {
                account_profile::organization_name(
                    tenant_id.as_deref(),
                    ProfileCredential::ConsoleIdentity,
                )
                .await
            } else {
                None
            };
            json!({
                "authenticated": true,
                "can_access_console": can_access,
                "enforcement_active": true,
                "principal": {
                    "subject_id": identity.principal.subject_id,
                    "username": identity.username,
                    "display_name": display_name,
                    "tenant_id": tenant_id,
                    "tenant_name": tenant_name,
                    "photo_url": photo_url(can_access),
                    "roles": roles
                },
                "session": session_payload("entra", state.trust_easy_auth),
                "request": request,
                "persistence_available": state.db.settings_mutations_allowed(),
                "login_url": SIGN_IN_URL,
                "refresh_login_url": SIGN_IN_URL,
                "sign_out_url": SIGN_OUT_URL
            })
        }
        Err(_) => json!({
            "authenticated": false,
            "can_access_console": false,
            "enforcement_active": true,
            "principal": null,
            "session": session_payload("entra", state.trust_easy_auth),
            "request": null,
            "persistence_available": state.db.settings_mutations_allowed(),
            "login_url": SIGN_IN_URL,
            "refresh_login_url": SIGN_IN_URL,
            "sign_out_url": SIGN_OUT_URL
        }),
    }
}

async fn page_access_required(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let payload = build_auth_self_payload(&state, &headers).await;
    if payload
        .get("can_access_console")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        && payload
            .get("enforcement_active")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    {
        return no_store_redirect("/overview/dashboard");
    }

    let safe_json = payload
        .to_string()
        .replace("</", "<\\/")
        .replace("<!--", "<\\!--");
    let bootstrap_tag = format!("<script>window.__FDAI_ACCESS_SELF__={safe_json};</script>");
    let html = ACCESS_REQUIRED_HTML
        .replace("/*FDAI_ACCESS_STYLE*/", ACCESS_REQUIRED_CSS)
        .replace("<!--FDAI_ACCESS_BOOTSTRAP-->", &bootstrap_tag);

    let mut resp = Html(html).into_response();
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    resp
}

async fn api_auth_self(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let payload = build_auth_self_payload(&state, &headers).await;
    no_store_json(StatusCode::OK, payload)
}

/// Serves the caller's own photo. The object ID comes only from the verified sign-in, or from the
/// local Azure CLI user in local mode; the route takes no parameter.
async fn api_auth_self_photo(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if !account_profile::photo_enabled() {
        return account_profile::photo_response(None);
    }
    let caller = if is_console_access_gate_enforced(&state) {
        resolve_console_identity(&state, &headers)
            .await
            .ok()
            .filter(has_console_role)
            .map(|id| (id.principal.subject_id, ProfileCredential::ConsoleIdentity))
    } else {
        crate::domains::settings::resolve_cached_local_azure_principal()
            .await
            .map(|az| (az.subject_id, ProfileCredential::LocalAzureCli))
    };
    account_profile::photo_response(match caller {
        Some((object_id, credential)) => account_profile::photo(&object_id, credential).await,
        None => None,
    })
}

#[derive(Debug, Deserialize)]
struct SelfAccessRequestBody {
    #[serde(default, alias = "reason")]
    message: Option<String>,
}

fn has_disallowed_control_chars(s: &str) -> bool {
    s.chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
}

async fn api_auth_self_access_request_create(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<SelfAccessRequestBody>,
) -> Response {
    let identity = match resolve_console_identity(&state, &headers).await {
        Ok(id) => id,
        Err(status) => {
            return no_store_json(
                status,
                json!({
                    "error": "authentication_required",
                    "message": "Sign in with Microsoft Entra ID before requesting Console access."
                }),
            );
        }
    };

    if has_console_role(&identity) {
        return no_store_json(
            StatusCode::CONFLICT,
            json!({
                "error": "already_authorized",
                "can_access_console": true,
                "message": "Signed-in account already has an FDAI App Role assigned."
            }),
        );
    }

    let raw_msg = req.message.as_deref().unwrap_or("").trim();
    if has_disallowed_control_chars(raw_msg) {
        return no_store_json(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_message_characters",
                "message": "Justification must not contain control characters."
            }),
        );
    }
    if raw_msg.chars().count() > MAX_SELF_REASON_CHARS {
        return no_store_json(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "message_too_long",
                "message": "Justification must not exceed 500 characters."
            }),
        );
    }
    let subject_id = identity.principal.subject_id.clone();
    // Empty when the sign-in names nobody. An account ID is not a name.
    let username = identity.username.clone().unwrap_or_default();
    let name = verified_display_claim(&headers, "name").unwrap_or_default();

    // Prevent duplicate pending self-requests for the same verified principal.
    if let Some(existing) = find_latest_self_request(&state, &subject_id).await {
        if existing.get("status").and_then(Value::as_str) == Some("pending") {
            return no_store_json(
                StatusCode::OK,
                json!({
                    "validated": true,
                    "persisted": true,
                    "already_pending": true,
                    "request": existing
                }),
            );
        }
    }

    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let request_id = format!("req-iam-self-{}", now_ms % 100_000_000);
    let record = json!({
        "request_id": request_id,
        "requester_subject_id": subject_id,
        "requester_username": username,
        "requester_name": name,
        "target_subject_id": subject_id,
        "target_username": username,
        "target_name": name,
        "requested_role": "Reader",
        "scope": "subscription",
        "reason": raw_msg,
        "source": "self_service_access_gate",
        "status": "pending",
        "self_approval_blocked": true,
        "execution_authority": false
    });

    if !state.db.settings_mutations_allowed() {
        return no_store_json(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({
                "error": "persistence_disabled",
                "message": "Access request storage is read-only in this environment."
            }),
        );
    }

    let kv_key = format!("settings:iam:request:{request_id}");
    let idem_key = headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 128)
        .map(str::to_string)
        .unwrap_or_else(|| format!("self-access-{subject_id}-{request_id}"));

    match state
        .db
        .execute_audited_kv_mutation(
            &kv_key,
            &record.to_string(),
            &subject_id,
            "iam.access_request.self_submit",
            &idem_key,
        )
        .await
    {
        Ok(receipt) => no_store_json(
            StatusCode::CREATED,
            json!({
                "validated": true,
                "persisted": true,
                "already_pending": false,
                "request": record,
                "db_receipt": receipt
            }),
        ),
        Err(err) => no_store_json(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({
                "error": "persistence_failed",
                "message": format!("Failed to persist access request: {err}")
            }),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_owner_condition_limits_a_query_as_the_viewer_is_limited() {
        let sql = |viewer: PrivateDataViewer| viewer.owner_condition("principal_id");
        assert_eq!(sql(PrivateDataViewer::default()), "TRUE");
        assert_eq!(sql(PrivateDataViewer::signed_in("a'b", false)), "principal_id = 'a''b'");
        assert_eq!(sql(PrivateDataViewer::signed_in("owner", true)), "principal_id IN ('owner', '')");
    }
    use axum::http::Method;
    use fdai_http_runtime::base64::engine::general_purpose::STANDARD;
    use fdai_http_runtime::base64::Engine as _;
    use http_body_util::BodyExt;
    use std::path::PathBuf;
    use tower::ServiceExt;

    const TEST_SECRET: &str = "fdai-test-easy-auth-assertion-secret-0123456789abcdef";

    fn easy_auth_header(oid: &str, email: &str, roles: &[&str]) -> String {
        let mut claims = vec![
            json!({"typ": "http://schemas.microsoft.com/identity/claims/objectidentifier", "val": oid}),
            json!({"typ": "preferred_username", "val": email}),
        ];
        for role in roles {
            claims.push(json!({"typ": "roles", "val": role}));
        }
        let payload = json!({
            "auth_typ": "aad",
            "claims": claims,
            "name_typ": "preferred_username",
            "role_typ": "roles"
        });
        STANDARD.encode(payload.to_string().as_bytes())
    }

    fn test_app(trust_easy_auth: bool) -> Router {
        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("workspace root")
            .to_path_buf();
        let state = AppState::from_repo_root(repo_root, "http://127.0.0.1:1".to_string())
            .with_trust_easy_auth(trust_easy_auth)
            .with_easy_auth_assertion_key(Some(TEST_SECRET.to_string()));
        crate::build_router(state)
    }

    #[tokio::test]
    async fn roleless_user_redirected_to_access_required_and_blocked_from_data_apis() {
        let app = test_app(true);
        let hdr = easy_auth_header("oid-no-role-1", "guest@contoso.com", &[]);

        // 1. HTML dashboard redirects to /access-required (no dashboard shell rendered)
        let page_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/overview/dashboard")
                    .header("x-ms-client-principal", &hdr)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(page_resp.status(), StatusCode::SEE_OTHER);
        assert_eq!(
            page_resp
                .headers()
                .get(header::LOCATION)
                .and_then(|v| v.to_str().ok()),
            Some("/access-required")
        );

        // 2. Live SSE pulse and search APIs return 403 JSON with zero DB data leak
        for api_path in [
            "/api/v1/live/pulse",
            "/api/v1/console/search?q=aks",
            "/api/v1/overview/summary",
        ] {
            let api_resp = app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(api_path)
                        .header("x-ms-client-principal", &hdr)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(
                api_resp.status(),
                StatusCode::FORBIDDEN,
                "expected 403 on {api_path}"
            );
            let bytes = api_resp.into_body().collect().await.unwrap().to_bytes();
            let v: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(v["code"], "no_fdai_app_role");
            assert_eq!(v["can_access_console"], false);
            assert_eq!(v["access_request_url"], "/access-required");
        }
    }

    #[tokio::test]
    async fn roleless_user_can_load_access_required_page_and_self_status() {
        let app = test_app(true);
        let hdr = easy_auth_header("oid-guest-2", "operator@example.com", &[]);

        let html_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/access-required")
                    .header("x-ms-client-principal", &hdr)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(html_resp.status(), StatusCode::OK);
        let body = String::from_utf8(
            html_resp
                .into_body()
                .collect()
                .await
                .unwrap()
                .to_bytes()
                .to_vec(),
        )
        .unwrap();
        assert!(body.contains("window.__FDAI_ACCESS_SELF__="));
        assert!(body.contains("operator@example.com"));
        assert!(body.contains("arRequestForm"));

        let self_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/auth/self")
                    .header("x-ms-client-principal", &hdr)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(self_resp.status(), StatusCode::OK);
        let bytes = self_resp.into_body().collect().await.unwrap().to_bytes();
        let v: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(v["authenticated"], true);
        assert_eq!(v["can_access_console"], false);
        assert_eq!(v["principal"]["subject_id"], "oid-guest-2");
        assert_eq!(v["principal"]["username"], "operator@example.com");
    }

    /// Every route here once accepted a write from any signed-in reader. A wrong control token is
    /// refused by the shared verifier and by nothing else, so 403 shows that the route asks it.
    #[tokio::test]
    async fn routes_that_change_something_ask_the_shared_role_check() {
        let app = test_app(false);
        for (method, path, body) in [
            ("POST", "/api/v1/agents/handover/stewards", "{}"),
            ("POST", "/api/v1/agents/controls/kill-switch", "{}"),
            ("POST", "/api/v1/agents/controls/action-mode", "{}"),
            ("POST", "/api/v1/agents/controls/redrive", "{}"),
            ("POST", "/api/v1/agents/controls/rule-draft", "{}"),
            ("POST", "/api/v1/agents/controls/rule-withdraw", "{}"),
            ("POST", "/api/v1/agents/controls/budget", "{}"),
            ("POST", "/api/v1/agents/controls/objective", "{}"),
            ("POST", "/api/v1/agents/controls/what-if", "{}"),
            ("POST", "/api/v1/agents/controls/python-tasks", "{}"),
            ("POST", "/api/v1/agents/controls/python-schedule", "{}"),
            ("POST", "/api/v1/changes/requests/CHG-1/approve", "{}"),
            ("POST", "/api/v1/changes/requests/CHG-1/start", "{}"),
            ("POST", "/api/v1/changes/windows/WIN-1/switch-off", "{}"),
            ("POST", "/api/v1/operations/change-history/start", r#"{"days":7}"#),
            ("POST", "/api/v1/operations/change-history/stop", "{}"),
            ("POST", "/api/v1/operations/change-history/check", "{}"),
            ("POST", "/api/v1/knowledge/ingest", "{}"),
            ("POST", "/api/v1/chat/benchmark", r#"{"benchmark_id":"b","prompt":"p"}"#),
            ("POST", "/api/v1/chat/benchmark/v1/chat/completions", "{}"),
            ("POST", "/api/v1/chat/benchmark/judge/v1/chat/completions", "{}"),
            ("POST", "/api/v1/chat/memory", "{}"),
            ("POST", "/api/v1/chat/reports", "{}"),
            ("DELETE", "/api/v1/chat/reports/rep-1", ""),
            ("POST", "/api/v1/chat/reports/rep-1/refresh", "{}"),
            ("POST", "/api/v1/chat/sessions/s1/turns/0/send", "{}"),
            ("POST", "/api/v1/chat/distill-rule", "{}"),
            ("POST", "/api/v1/chat/support-tickets/submit", "{}"),
            ("POST", "/api/v1/evidence/site-login-captures/scan", "{}"),
            ("POST", "/api/v1/evidence/reports/schedules/s1/run-now", "{}"),
            ("DELETE", "/api/v1/evidence/reports/schedules/s1", ""),
            ("POST", "/api/v1/evidence/reports/schedules/acs-activate", "{}"),
            ("POST", "/api/v1/settings/integrations/ocr-benchmark", "{}"),
        ] {
            let resp = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method(method)
                        .uri(path)
                        .header(header::HOST, "127.0.0.1:5290")
                        .header(header::CONTENT_TYPE, "application/json")
                        .header(HEADER_OPERATOR_TOKEN, "not-the-control-token")
                        .body(Body::from(body))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(resp.status(), StatusCode::FORBIDDEN, "{method} {path}");
            let bytes = resp.into_body().collect().await.unwrap().to_bytes();
            assert!(
                String::from_utf8_lossy(&bytes).contains("invalid_operator_control_token"),
                "{method} {path}"
            );
        }
    }

    async fn auth_self(app: &Router, principal: Option<String>) -> Value {
        let mut req = Request::builder().uri("/api/v1/auth/self");
        if let Some(hdr) = principal {
            req = req.header("x-ms-client-principal", hdr);
        }
        let resp = app
            .clone()
            .oneshot(req.body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(
            resp.headers().get(header::CACHE_CONTROL),
            Some(&HeaderValue::from_static("no-store"))
        );
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        serde_json::from_slice(&bytes).unwrap()
    }

    fn named_principal(name: &str) -> String {
        let payload = json!({
            "auth_typ": "aad",
            "claims": [
                {"typ": "http://schemas.microsoft.com/identity/claims/objectidentifier", "val": "oid-named-1"},
                {"typ": "http://schemas.microsoft.com/identity/claims/tenantid", "val": "tenant-1"},
                {"typ": "preferred_username", "val": "reader@contoso.com"},
                {"typ": "name", "val": name},
                {"typ": "roles", "val": "Reader"}
            ]
        });
        STANDARD.encode(payload.to_string().as_bytes())
    }

    #[tokio::test]
    async fn self_status_carries_display_identity_and_platform_sign_out() {
        let app = test_app(true);
        let v = auth_self(&app, Some(named_principal("홍길동 Reader"))).await;
        assert_eq!(v["principal"]["display_name"], "홍길동 Reader");
        assert_eq!(v["principal"]["tenant_id"], "tenant-1");
        assert_eq!(v["principal"]["roles"], json!(["Reader"]));
        assert_eq!(v["session"]["source"], "entra");
        assert_eq!(v["session"]["interactive"], true);
        assert_eq!(v["session"]["end_session_url"], END_SESSION_URL);
        assert_eq!(v["session"]["switch_account_url"], SIGN_OUT_URL);
    }

    #[tokio::test]
    async fn self_status_drops_unusable_display_names() {
        let app = test_app(true);
        for name in ["reader@contoso.com", "line\nbreak", &"n".repeat(200)] {
            let v = auth_self(&app, Some(named_principal(name))).await;
            assert_eq!(v["authenticated"], true);
            assert_eq!(v["principal"]["display_name"], Value::Null, "{name:?}");
        }
        let missing = auth_self(
            &app,
            Some(easy_auth_header("oid-r", "reader@contoso.com", &["Reader"])),
        )
        .await;
        assert_eq!(missing["principal"]["display_name"], Value::Null);
        assert_eq!(missing["principal"]["tenant_id"], Value::Null);
    }

    #[tokio::test]
    async fn unauthenticated_self_status_has_no_principal() {
        let v = auth_self(&test_app(true), None).await;
        assert_eq!(v["authenticated"], false);
        assert_eq!(v["principal"], Value::Null);
    }

    #[tokio::test]
    async fn profile_lookups_are_off_by_default_and_the_photo_route_needs_a_role() {
        let app = test_app(true);
        let v = auth_self(&app, Some(named_principal("Sample Reader"))).await;
        assert_eq!(v["principal"]["tenant_name"], Value::Null);
        assert_eq!(v["principal"]["photo_url"], Value::Null);
        for (principal, expected) in [
            (None, StatusCode::UNAUTHORIZED),
            (Some(easy_auth_header("oid-guest", "guest@contoso.com", &[])), StatusCode::FORBIDDEN),
            (Some(named_principal("Sample Reader")), StatusCode::NO_CONTENT),
        ] {
            let mut req = Request::builder().uri(account_profile::PHOTO_URL);
            if let Some(hdr) = principal {
                req = req.header("x-ms-client-principal", hdr);
            }
            let resp = app
                .clone()
                .oneshot(req.body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(resp.status(), expected);
        }
    }

    #[test]
    fn sign_out_links_require_platform_sign_in() {
        let local = session_payload("local-dev", false);
        assert_eq!(local["end_session_url"], Value::Null);
        assert_eq!(local["switch_account_url"], Value::Null);
    }

    #[tokio::test]
    async fn authorized_reader_passes_gate_and_is_redirected_away_from_access_required() {
        let app = test_app(true);
        let hdr = easy_auth_header("oid-reader-1", "reader@contoso.com", &["Reader"]);

        let page_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/overview/dashboard")
                    .header("x-ms-client-principal", &hdr)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(page_resp.status(), StatusCode::OK);

        let ar_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/access-required")
                    .header("x-ms-client-principal", &hdr)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ar_resp.status(), StatusCode::SEE_OTHER);
        assert_eq!(
            ar_resp
                .headers()
                .get(header::LOCATION)
                .and_then(|v| v.to_str().ok()),
            Some("/overview/dashboard")
        );

        // Authorized user submitting self-request gets 409 already_authorized
        let post_resp = app
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/auth/access-requests/self")
                    .header("x-ms-client-principal", &hdr)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"message":"trying again"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(post_resp.status(), StatusCode::CONFLICT);
    }

    #[tokio::test]
    async fn unauthenticated_requests_fail_closed_when_gate_enforced() {
        let app = test_app(true);

        let api_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/live/pulse")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(api_resp.status(), StatusCode::UNAUTHORIZED);

        let post_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/auth/access-requests/self")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"message":"unauthenticated attempt"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(post_resp.status(), StatusCode::UNAUTHORIZED);

        // Health probes and static brand/CSS assets stay reachable
        for pub_path in ["/healthz", "/readyz", "/assets/fdai-console-shared.css"] {
            let ok_resp = app
                .clone()
                .oneshot(Request::builder().uri(pub_path).body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(ok_resp.status(), StatusCode::OK, "expected 200 on {pub_path}");
        }

        // The mail approval lands here from Microsoft, possibly without a Console session. It shows
        // nothing and only forwards the answer to the Settings page, which stays gated.
        let approval = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/setup/mail-approval?error=access_denied&state=s1")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(approval.status(), StatusCode::SEE_OTHER);
        let next = approval.headers()[header::LOCATION].to_str().unwrap().to_string();
        assert_eq!(next, "/settings/integrations?mail_approval=refused&mail_state=s1");
        let gated = app
            .clone()
            .oneshot(Request::builder().uri(&next).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_ne!(gated.status(), StatusCode::OK);
    }
}
