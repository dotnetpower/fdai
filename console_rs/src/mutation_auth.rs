// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Unified fail-closed mutation authentication & CSRF origin guard for FDAI Console v1.
//!
//! Single source of truth across Console v1 write domains (`settings`, `agent_gateway`,
//! `governance`, `advisor`, `operations`, `agents`). Enforces:
//! 1. Strict `Authorization` header syntax validation (rejects oversized or control-char headers).
//! 2. Constant-time `x-fdai-operator-token` verification against `FDAI_OPERATOR_CONTROL_TOKEN` (>=16B).
//! 3. Fail-closed cross-origin CSRF denial for non-loopback `Origin`/`Referer` headers when no valid
//!    cryptographic credential is verified.
//! 4. Verified loopback same-origin dev `LocalAzureCli` session support (`RUNTIME_ENV=dev` +
//!    `FDAI_OPERATOR_API_LOCAL_AZURE_CLI=true` + `FDAI_OPERATOR_API_LOCAL_AZURE_CLI_CONFIRM=true` +
//!    loopback `Host`/`Origin`/`Referer` + absent `Authorization` + `OnceLock`-cached profile).
//! 5. Cryptographic `OperatorAuthenticator::from_env().require_any(...)` role enforcement whenever
//!    Entra, E2E Bearer, Dev Mode, or Local Azure CLI auth is configured.
//! 6. Fail-closed rejection (`401`/`403`/`503`) for forged Bearer tokens, unconfigured live DBs, or
//!    missing credentials.

use axum::http::{header, HeaderMap, StatusCode};
use std::sync::OnceLock;

pub const MAX_AUTH_HEADER_BYTES: usize = 4096;
pub const HEADER_OPERATOR_TOKEN: &str = "x-fdai-operator-token";

#[derive(Clone, Copy, Debug)]
pub struct MutationAuthPolicy {
    pub allow_contributor: bool,
    pub require_owner_only: bool,
    pub require_credential_when_offline: bool,
    /// Refuses the shared control token, which identifies a service and not a person.
    pub require_signed_in_person: bool,
}

impl MutationAuthPolicy {
    pub const fn operator_write() -> Self {
        Self {
            allow_contributor: true,
            require_owner_only: false,
            require_credential_when_offline: false,
            require_signed_in_person: false,
        }
    }

    pub const fn approver_write() -> Self {
        Self {
            allow_contributor: false,
            require_owner_only: false,
            require_credential_when_offline: false,
            require_signed_in_person: false,
        }
    }

    pub const fn owner_write() -> Self {
        Self {
            allow_contributor: false,
            require_owner_only: true,
            require_credential_when_offline: false,
            require_signed_in_person: false,
        }
    }

    /// A Contributor, Approver or Owner whose name goes into a change record.
    pub const fn recorded_person() -> Self {
        Self {
            allow_contributor: true,
            require_owner_only: false,
            require_credential_when_offline: true,
            require_signed_in_person: true,
        }
    }

    /// The Approver or Owner who makes a decision, such as an approval or an exemption.
    pub const fn deciding_approver() -> Self {
        Self {
            allow_contributor: false,
            require_owner_only: false,
            require_credential_when_offline: true,
            require_signed_in_person: true,
        }
    }

    pub const fn strict_contributor() -> Self {
        Self {
            allow_contributor: true,
            require_owner_only: false,
            require_credential_when_offline: true,
            require_signed_in_person: false,
        }
    }
}

pub fn constant_time_eq_str(a: &str, b: &str) -> bool {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    if ab.len() != bb.len() {
        return false;
    }
    let mut diff: u8 = 0;
    for (x, y) in ab.iter().zip(bb.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn is_loopback_host_str(raw: &str) -> bool {
    fdai_http_runtime::host_guard::is_loopback_host(raw)
}

pub fn is_loopback_origin_header(raw: &str) -> bool {
    let trimmed = raw.trim();
    let Some(after_scheme) = trimmed
        .strip_prefix("http://")
        .or_else(|| trimmed.strip_prefix("https://"))
    else {
        return false;
    };
    if after_scheme.contains(['/', '?', '#']) {
        return false;
    }
    is_loopback_host_str(after_scheme)
}

pub fn is_loopback_url_header(raw: &str) -> bool {
    let trimmed = raw.trim();
    let Some(after_scheme) = trimmed
        .strip_prefix("http://")
        .or_else(|| trimmed.strip_prefix("https://"))
    else {
        return false;
    };
    let authority = after_scheme.split(['/', '?', '#']).next().unwrap_or("");
    is_loopback_host_str(authority)
}

fn is_truthy_env(key: &str) -> bool {
    std::env::var(key).is_ok_and(|s| {
        matches!(
            s.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )
    })
}

pub fn sanitized_actor_header(headers: &HeaderMap, default_actor: &str) -> String {
    headers
        .get("x-fdai-actor-id")
        .or_else(|| headers.get("x-fdai-actor"))
        .or_else(|| headers.get("x-fdai-operator"))
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| {
            !s.is_empty()
                && s.len() <= 120
                && s.chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '@' | ':'))
        })
        .unwrap_or(default_actor)
        .to_string()
}

pub fn validate_authorization_header_syntax(headers: &HeaderMap) -> Result<Option<&str>, &'static str> {
    let Some(val) = headers.get(header::AUTHORIZATION) else {
        return Ok(None);
    };
    let Ok(raw) = val.to_str() else {
        return Err("invalid_authorization_header");
    };
    if raw.len() > MAX_AUTH_HEADER_BYTES || raw.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return Err("invalid_authorization_header");
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    Ok(Some(trimmed))
}

pub fn has_non_loopback_browser_origin(headers: &HeaderMap) -> bool {
    let cross_site_fetch = headers
        .get("sec-fetch-site")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|s| s.trim().eq_ignore_ascii_case("cross-site"));
    let bad_origin = headers.get(header::ORIGIN).is_some_and(|v| {
        v.to_str()
            .map(|s| !is_loopback_origin_header(s))
            .unwrap_or(true)
    });
    let bad_referer = headers.get(header::REFERER).is_some_and(|v| {
        v.to_str()
            .map(|s| !is_loopback_url_header(s))
            .unwrap_or(true)
    });
    cross_site_fetch || bad_origin || bad_referer
}

/// Verifies a loopback same-origin local dev browser session backed by `az login` (`LocalAzureCli`).
/// Returns `Some("local-azure-cli:<username>")` ONLY when:
/// - `RUNTIME_ENV=dev`, `FDAI_OPERATOR_API_LOCAL_AZURE_CLI=true`, `FDAI_OPERATOR_API_LOCAL_AZURE_CLI_CONFIRM=true`
/// - No explicit `Authorization` header was provided (explicit tokens always undergo cryptographic check)
/// - `Host` is strictly loopback (`127.0.0.1` / `localhost` / `::1`)
/// - `Origin` and `Referer` (when present) are strictly loopback
/// - `OperatorAuthenticator::from_env()` confirms a live `local_cli_profile_and_token()`
pub fn try_verify_loopback_local_cli_dev_session(headers: &HeaderMap) -> Option<String> {
    let local_cli_enabled = is_truthy_env("FDAI_OPERATOR_API_LOCAL_AZURE_CLI")
        && is_truthy_env("FDAI_OPERATOR_API_LOCAL_AZURE_CLI_CONFIRM")
        && std::env::var("RUNTIME_ENV")
            .is_ok_and(|s| s.trim().eq_ignore_ascii_case("dev"));
    if !local_cli_enabled {
        return None;
    }
    let explicit_auth_present = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .is_some_and(|s| !s.is_empty());
    if explicit_auth_present {
        return None;
    }
    let host_ok = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .is_some_and(is_loopback_host_str);
    if !host_ok || has_non_loopback_browser_origin(headers) {
        return None;
    }
    static LOCAL_CLI_SUBJECT: OnceLock<Option<String>> = OnceLock::new();
    let verified_subject = LOCAL_CLI_SUBJECT
        .get_or_init(|| {
            fdai_http_runtime::OperatorAuthenticator::from_env()
                .ok()
                .and_then(|auth| {
                    auth.local_cli_profile_and_token()
                        .map(|(p, _)| p.username.clone())
                })
                .filter(|s| !s.trim().is_empty())
        })
        .clone();
    verified_subject.map(|subject| format!("local-azure-cli:{subject}"))
}

pub fn has_env_authenticator_configured() -> bool {
    (std::env::var("FDAI_ENTRA_TENANT_ID").is_ok_and(|s| !s.trim().is_empty())
        && std::env::var("FDAI_API_AUDIENCE").is_ok_and(|s| !s.trim().is_empty()))
        || (is_truthy_env("FDAI_CONSOLE_V1_TRUST_EASY_AUTH")
            && std::env::var("FDAI_EASY_AUTH_ASSERTION_KEY")
                .is_ok_and(|s| s.trim().len() >= 16))
        || std::env::var("FDAI_E2E_BEARER").is_ok_and(|s| !s.trim().is_empty())
        || is_truthy_env("FDAI_OPERATOR_API_DEV_MODE")
        || is_truthy_env("FDAI_OPERATOR_API_LOCAL_AZURE_CLI")
}

/// Who made a request: the account id, and the sign-in name when the token holds one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MutationActor {
    pub id: String,
    pub name: Option<String>,
    /// Whether the person has the Owner role, which some approvals need.
    pub owner: bool,
}

impl MutationActor {
    fn unnamed(id: impl Into<String>) -> Self {
        Self { id: id.into(), name: None, owner: false }
    }
}

impl From<fdai_http_runtime::VerifiedOperatorIdentity> for MutationActor {
    fn from(verified: fdai_http_runtime::VerifiedOperatorIdentity) -> Self {
        let owner = verified.principal.roles.contains(&fdai_http_runtime::OperatorRole::Owner);
        Self { id: verified.principal.subject_id, name: verified.username, owner }
    }
}

fn try_verify_easy_auth_hs256_mutation(
    explicit_auth_hdr: Option<&str>,
    policy: MutationAuthPolicy,
) -> Option<Result<MutationActor, (StatusCode, &'static str)>> {
    if !is_truthy_env("FDAI_CONSOLE_V1_TRUST_EASY_AUTH") {
        return None;
    }
    let secret = std::env::var("FDAI_EASY_AUTH_ASSERTION_KEY")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| s.len() >= 16)?;
    let raw_hdr = explicit_auth_hdr?;
    let token = raw_hdr.strip_prefix("Bearer ").map(str::trim)?;
    if token.is_empty() {
        return None;
    }
    // Only intercept HS256 internal Easy Auth assertion JWTs; leave RS256 tokens for full authenticator.
    let header_b64 = token.split('.').next()?;
    let header_bytes = fdai_http_runtime::base64::Engine::decode(
        &fdai_http_runtime::base64::engine::general_purpose::URL_SAFE_NO_PAD,
        header_b64,
    )
    .ok()?;
    let hdr_val: serde_json::Value = serde_json::from_slice(&header_bytes).ok()?;
    if hdr_val.get("alg").and_then(serde_json::Value::as_str) != Some("HS256") {
        return None;
    }
    let verified = match fdai_http_runtime::auth::verify_easy_auth_assertion_jwt_for_secret(
        token, &secret,
    ) {
        Ok(v) => v,
        Err(_) => return Some(Err((StatusCode::UNAUTHORIZED, "operator_authentication_required"))),
    };
    let allowed: &[fdai_http_runtime::OperatorRole] = if policy.require_owner_only {
        &[fdai_http_runtime::OperatorRole::Owner]
    } else if policy.allow_contributor {
        &[
            fdai_http_runtime::OperatorRole::Contributor,
            fdai_http_runtime::OperatorRole::Approver,
            fdai_http_runtime::OperatorRole::Owner,
        ]
    } else {
        &[
            fdai_http_runtime::OperatorRole::Owner,
            fdai_http_runtime::OperatorRole::Approver,
        ]
    };
    if verified.principal.roles.iter().any(|r| allowed.contains(r)) {
        Some(Ok(verified.into()))
    } else {
        Some(Err((
            StatusCode::FORBIDDEN,
            if policy.require_owner_only {
                "owner_role_required"
            } else {
                "insufficient_operator_role"
            },
        )))
    }
}

pub async fn verify_mutation_auth_with_token(
    headers: &HeaderMap,
    db_configured: bool,
    expected_control_token: Option<&str>,
    policy: MutationAuthPolicy,
) -> Result<String, (StatusCode, &'static str)> {
    let actor = verify_mutation_actor_with_token(headers, db_configured, expected_control_token, policy);
    actor.await.map(|actor| actor.id)
}

/// Core fail-closed mutation authentication verifier shared across all Console v1 write domains.
async fn verify_mutation_actor_with_token(
    headers: &HeaderMap,
    db_configured: bool,
    expected_control_token: Option<&str>,
    policy: MutationAuthPolicy,
) -> Result<MutationActor, (StatusCode, &'static str)> {
    let explicit_auth_hdr = match validate_authorization_header_syntax(headers) {
        Ok(hdr) => hdr,
        Err(code) => return Err((StatusCode::BAD_REQUEST, code)),
    };

    let valid_expected = expected_control_token.filter(|t| t.len() >= 16);
    if let Some(provided_tok) = headers
        .get(HEADER_OPERATOR_TOKEN)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if provided_tok.len() > MAX_AUTH_HEADER_BYTES || provided_tok.chars().any(char::is_control) {
            return Err((StatusCode::BAD_REQUEST, "invalid_operator_control_token"));
        }
        if let Some(expected) = valid_expected {
            if constant_time_eq_str(provided_tok, expected) {
                // A name that comes with the shared token is only a claim, so it is stored as a service.
                if policy.require_signed_in_person {
                    return Err((StatusCode::FORBIDDEN, "signed_in_person_required"));
                }
                let claimed = sanitized_actor_header(headers, "control-token");
                return Ok(MutationActor::unnamed(format!("service:{claimed}")));
            }
            return Err((StatusCode::FORBIDDEN, "invalid_operator_control_token"));
        }
        return Err((StatusCode::FORBIDDEN, "invalid_operator_control_token"));
    }

    if let Some(local_cli_actor) = try_verify_loopback_local_cli_dev_session(headers) {
        let name = local_cli_actor.strip_prefix("local-azure-cli:").map(String::from);
        // This session also passes where only an owner may act.
        return Ok(MutationActor { id: local_cli_actor, name, owner: true });
    }

    if explicit_auth_hdr.is_none() && has_non_loopback_browser_origin(headers) {
        return Err((StatusCode::FORBIDDEN, "cross_origin_mutation_denied"));
    }

    if let Some(easy_auth_result) = try_verify_easy_auth_hs256_mutation(explicit_auth_hdr, policy) {
        return easy_auth_result;
    }

    if has_env_authenticator_configured() {
        if let Ok(auth) = fdai_http_runtime::OperatorAuthenticator::from_env_for_request().await {
            let allowed: &[fdai_http_runtime::OperatorRole] = if policy.require_owner_only {
                &[fdai_http_runtime::OperatorRole::Owner]
            } else if policy.allow_contributor {
                &[
                    fdai_http_runtime::OperatorRole::Contributor,
                    fdai_http_runtime::OperatorRole::Approver,
                    fdai_http_runtime::OperatorRole::Owner,
                ]
            } else {
                &[
                    fdai_http_runtime::OperatorRole::Owner,
                    fdai_http_runtime::OperatorRole::Approver,
                ]
            };
            return match auth.require_any(explicit_auth_hdr, allowed).await {
                Ok(verified) => Ok(verified.into()),
                Err(fdai_http_runtime::AuthError::Unauthenticated(_)) => {
                    Err((StatusCode::UNAUTHORIZED, "operator_authentication_required"))
                }
                Err(fdai_http_runtime::AuthError::Forbidden(_)) => Err((
                    StatusCode::FORBIDDEN,
                    if policy.require_owner_only {
                        "owner_role_required"
                    } else {
                        "insufficient_operator_role"
                    },
                )),
            };
        }
    }

    if valid_expected.is_some() {
        return Err((StatusCode::UNAUTHORIZED, "operator_authentication_required"));
    }
    if db_configured {
        return Err((
            StatusCode::SERVICE_UNAVAILABLE,
            "operator_authenticator_unconfigured",
        ));
    }
    if explicit_auth_hdr.is_some() || policy.require_credential_when_offline {
        return Err((StatusCode::UNAUTHORIZED, "operator_authentication_required"));
    }
    if has_non_loopback_browser_origin(headers) {
        return Err((StatusCode::FORBIDDEN, "cross_origin_mutation_denied"));
    }

    Ok(MutationActor::unnamed("console-v1-offline-dryrun"))
}

pub async fn verify_mutation_auth(
    headers: &HeaderMap,
    db_configured: bool,
    policy: MutationAuthPolicy,
) -> Result<String, (StatusCode, &'static str)> {
    verify_mutation_actor(headers, db_configured, policy).await.map(|actor| actor.id)
}

/// Like `verify_mutation_auth`, with the name of the person for a change record.
pub async fn verify_mutation_actor(
    headers: &HeaderMap,
    db_configured: bool,
    policy: MutationAuthPolicy,
) -> Result<MutationActor, (StatusCode, &'static str)> {
    let expected_tok = std::env::var("FDAI_OPERATOR_CONTROL_TOKEN")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| s.len() >= 16);
    verify_mutation_actor_with_token(headers, db_configured, expected_tok.as_deref(), policy).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[tokio::test]
    async fn forged_bearer_token_is_always_rejected_fail_closed() {
        let mut forged = HeaderMap::new();
        forged.insert(
            header::AUTHORIZATION,
            HeaderValue::from_static("Bearer 12345678"),
        );

        let err_live = verify_mutation_auth_with_token(
            &forged,
            true,
            Some("fdai-control-secret-token-2026-abcdef"),
            MutationAuthPolicy::operator_write(),
        )
        .await;
        assert!(matches!(err_live, Err((StatusCode::UNAUTHORIZED, _))));

        let err_offline = verify_mutation_auth_with_token(
            &forged,
            false,
            None,
            MutationAuthPolicy::operator_write(),
        )
        .await;
        assert!(matches!(
            err_offline,
            Err((StatusCode::UNAUTHORIZED, "operator_authentication_required"))
        ));
    }

    #[tokio::test]
    async fn cross_origin_browser_headers_are_rejected_even_offline() {
        let mut csrf = HeaderMap::new();
        csrf.insert(header::HOST, HeaderValue::from_static("127.0.0.1:5290"));
        csrf.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://evil.example"),
        );
        let res = verify_mutation_auth_with_token(
            &csrf,
            false,
            None,
            MutationAuthPolicy::operator_write(),
        )
        .await;
        assert!(matches!(
            res,
            Err((StatusCode::FORBIDDEN, "cross_origin_mutation_denied"))
        ));

        let mut csrf_ref = HeaderMap::new();
        csrf_ref.insert(
            header::REFERER,
            HeaderValue::from_static("https://evil.example/attack"),
        );
        let res_ref = verify_mutation_auth_with_token(
            &csrf_ref,
            true,
            Some("fdai-control-secret-token-2026-abcdef"),
            MutationAuthPolicy::approver_write(),
        )
        .await;
        assert!(matches!(
            res_ref,
            Err((StatusCode::FORBIDDEN, "cross_origin_mutation_denied"))
        ));
    }

    #[tokio::test]
    async fn constant_time_control_token_and_live_db_fail_closed_invariants() {
        let expected = "fdai-control-secret-token-2026-abcdef";
        let mut wrong = HeaderMap::new();
        wrong.insert(
            HEADER_OPERATOR_TOKEN,
            HeaderValue::from_static("fdai-wrong-secret-token-2026-abcdef"),
        );
        let err_wrong = verify_mutation_auth_with_token(
            &wrong,
            true,
            Some(expected),
            MutationAuthPolicy::approver_write(),
        )
        .await;
        assert!(matches!(
            err_wrong,
            Err((StatusCode::FORBIDDEN, "invalid_operator_control_token"))
        ));

        let mut good = HeaderMap::new();
        good.insert(
            HEADER_OPERATOR_TOKEN,
            HeaderValue::from_static("fdai-control-secret-token-2026-abcdef"),
        );
        good.insert("x-fdai-operator", HeaderValue::from_static("sec-ops-lead"));
        let ok = verify_mutation_auth_with_token(
            &good,
            true,
            Some(expected),
            MutationAuthPolicy::approver_write(),
        )
        .await;
        assert_eq!(ok.as_deref(), Ok("service:sec-ops-lead"));
        let decision = MutationAuthPolicy::deciding_approver();
        let refused = verify_mutation_auth_with_token(&good, true, Some(expected), decision).await;
        assert_eq!(refused, Err((StatusCode::FORBIDDEN, "signed_in_person_required")));

        let empty = HeaderMap::new();
        let unconfigured = verify_mutation_auth_with_token(
            &empty,
            true,
            None,
            MutationAuthPolicy::operator_write(),
        )
        .await;
        assert!(matches!(
            unconfigured,
            Err((StatusCode::SERVICE_UNAVAILABLE, "operator_authenticator_unconfigured"))
        ));

        let strict_offline = verify_mutation_auth_with_token(
            &empty,
            false,
            None,
            MutationAuthPolicy::strict_contributor(),
        )
        .await;
        assert!(matches!(
            strict_offline,
            Err((StatusCode::UNAUTHORIZED, "operator_authentication_required"))
        ));
    }

    #[tokio::test]
    async fn malformed_authorization_header_returns_bad_request() {
        let mut bad = HeaderMap::new();
        let oversized = format!("Bearer {}", "a".repeat(MAX_AUTH_HEADER_BYTES + 16));
        if let Ok(hv) = HeaderValue::from_str(&oversized) {
            bad.insert(header::AUTHORIZATION, hv);
        }
        let res = verify_mutation_auth_with_token(
            &bad,
            false,
            None,
            MutationAuthPolicy::operator_write(),
        )
        .await;
        assert!(matches!(
            res,
            Err((StatusCode::BAD_REQUEST, "invalid_authorization_header"))
        ));
    }

    #[tokio::test]
    async fn loopback_parser_sec_fetch_site_and_unsolicited_control_token_fail_closed() {
        assert!(is_loopback_host_str("127.0.0.1:5290"));
        assert!(is_loopback_host_str("localhost:5290"));
        assert!(is_loopback_host_str("[::1]:5290"));
        assert!(!is_loopback_host_str("localhost.evil.com"));
        assert!(!is_loopback_host_str("127.0.0.1.evil.com"));
        assert!(!is_loopback_host_str("localhost:80@evil.com"));
        assert!(!is_loopback_host_str("127.0.0.1:abc"));
        assert!(!is_loopback_host_str("[::1]@evil.com"));
        assert!(!is_loopback_origin_header("http://localhost:80@evil.com"));
        assert!(!is_loopback_origin_header("http://localhost:5290/extra"));
        assert!(is_loopback_origin_header("http://127.0.0.1:5290"));
        assert!(is_loopback_url_header("http://127.0.0.1:5290/operations"));

        let mut cross_site = HeaderMap::new();
        cross_site.insert("sec-fetch-site", HeaderValue::from_static("cross-site"));
        let res_sfs = verify_mutation_auth_with_token(
            &cross_site,
            false,
            None,
            MutationAuthPolicy::operator_write(),
        )
        .await;
        assert!(matches!(
            res_sfs,
            Err((StatusCode::FORBIDDEN, "cross_origin_mutation_denied"))
        ));

        let mut unsolicited = HeaderMap::new();
        unsolicited.insert(
            HEADER_OPERATOR_TOKEN,
            HeaderValue::from_static("bogus-token-when-unconfigured"),
        );
        let res_unsolicited = verify_mutation_auth_with_token(
            &unsolicited,
            false,
            None,
            MutationAuthPolicy::operator_write(),
        )
        .await;
        assert!(matches!(
            res_unsolicited,
            Err((StatusCode::FORBIDDEN, "invalid_operator_control_token"))
        ));
    }
}
