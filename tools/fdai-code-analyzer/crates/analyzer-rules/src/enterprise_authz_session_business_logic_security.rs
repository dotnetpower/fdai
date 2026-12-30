// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Enterprise Authorization, Session Hygiene & Business Logic Security Module (`enterprise_authz_session_business_logic_security`).
//! Zero-CVE Pure-Rust, `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`, zero unwrap/expect/panic.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::{EdbNode, NodeKind};

/// A single AuthZ / Session / Business Logic finding emitted by `enterprise_authz_session_business_logic_security`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AuthzBusinessLogicHit {
    pub rule_id: String,
    pub cwe_id: String,
    pub category: String,
    pub title: String,
    pub severity: String,
    pub redact_snippet: bool,
}

impl AuthzBusinessLogicHit {
    fn new(
        rule_id: &str,
        cwe_id: &str,
        category: &str,
        title: &str,
        severity: &str,
        redact_snippet: bool,
    ) -> Self {
        Self {
            rule_id: rule_id.to_owned(),
            cwe_id: cwe_id.to_owned(),
            category: category.to_owned(),
            title: title.to_owned(),
            severity: severity.to_owned(),
            redact_snippet,
        }
    }
}

/// Evaluates an `EdbNode` against 10 Enterprise AuthZ, Session & Business Logic rules (0-FP Safe-Twin guarded).
#[must_use]
pub fn evaluate_authz_business_logic_node(
    node: &EdbNode,
    raw_snip: &str,
    lower: &str,
    compact_low: &str,
) -> Vec<AuthzBusinessLogicHit> {
    let mut hits = Vec::new();
    if !matches!(
        node.kind,
        NodeKind::CallSite
            | NodeKind::AllocSite
            | NodeKind::FieldAccess
            | NodeKind::Var
            | NodeKind::Expr
            | NodeKind::Return
    ) {
        return hits;
    }
    if lower.contains("contains(") || lower.contains("fdai-ql/") || lower.contains(".test(") {
        return hits;
    }

    // 1. Hardcoded / Weak JWT HMAC Signing Secret (Strictly Redacted!, CWE-321)
    let has_weak_jwt_secret = (lower.contains("jwt.sign(") || lower.contains("jwt.encode("))
        && (compact_low.contains("\"secret\"")
            || compact_low.contains("'secret'")
            || compact_low.contains("\"changeme\"")
            || compact_low.contains("'changeme'")
            || compact_low.contains("\"mysecret\"")
            || compact_low.contains("\"supersecret\"")
            || compact_low.contains("jwt_secret=\""))
        && !lower.contains("process.env")
        && !lower.contains("os.environ")
        && !lower.contains("env::var")
        && !lower.contains("example")
        && !lower.contains("redacted");
    if has_weak_jwt_secret && raw_snip.len() >= 18 {
        hits.push(AuthzBusinessLogicHit::new(
            "fdai-ql/authz-jwt-weak-hs256-secret",
            "CWE-321",
            "AUTHZ-JWT",
            "Hardcoded or weak JWT HMAC signing secret detected (redacted); load 256-bit key from secret manager",
            "error",
            true,
        ));
    }

    // 2. Session Fixation (explicit session regeneration disabled, CWE-384)
    if compact_low.contains("sessionfixation().none()")
        || compact_low.contains("regenerate_session=false")
        || compact_low.contains("regeneratesession:false")
    {
        hits.push(AuthzBusinessLogicHit::new(
            "fdai-ql/authz-session-fixation-no-regenerate",
            "CWE-384",
            "SESSION-FIXATION",
            "Session fixation protection disabled; regenerate session ID upon authentication and privilege change",
            "error",
            false,
        ));
    }

    // 3. Insecure Auth Cookie (`httpOnly: false` or `sameSite: "none"` without `secure: true`, CWE-1004 / CWE-1275)
    if compact_low.contains("httponly:false")
        || compact_low.contains("httponly=false")
        || compact_low.contains("sethttponly(false)")
        || ((compact_low.contains("samesite:\"none\"") || compact_low.contains("samesite:'none'") || compact_low.contains("samesite=\"none\""))
            && !compact_low.contains("secure:true")
            && !compact_low.contains("secure=true"))
    {
        hits.push(AuthzBusinessLogicHit::new(
            "fdai-ql/authz-cookie-missing-httponly-samesite",
            "CWE-1004",
            "COOKIE-HYGIENE",
            "Session cookie disables HttpOnly or sets SameSite=None without Secure flag",
            "error",
            false,
        ));
    }

    // 4. Unvalidated Open Redirect (CWE-601) — skip outer route wrapper calls (`app.get(...)`) so only the actual redirect call reports once
    if (lower.contains("res.redirect(req.")
        || lower.contains("response.sendredirect(request.")
        || lower.contains("redirect(request.args")
        || lower.contains("redirect(request.get"))
        && !lower.starts_with("app.get(")
        && !lower.starts_with("app.post(")
        && !lower.starts_with("router.get(")
        && !lower.starts_with("router.post(")
        && !lower.starts_with("req.session.regenerate(")
        && !lower.contains("allowlist")
        && !lower.contains("is_safe_url")
        && !lower.contains("starts_with(\"/\")")
    {
        hits.push(AuthzBusinessLogicHit::new(
            "fdai-ql/authz-open-redirect-unvalidated",
            "CWE-601",
            "OPEN-REDIRECT",
            "HTTP redirect target taken directly from untrusted request parameter without origin allowlist",
            "warning",
            false,
        ));
    }

    // 5. CSRF Protection Explicitly Disabled (CWE-352)
    if lower.contains("@csrf_exempt")
        || compact_low.contains("csrf().disable()")
        || compact_low.contains("csrf(csrf->csrf.disable())")
        || compact_low.contains("csrf_protection=false")
        || compact_low.contains("enablecsrf:false")
    {
        hits.push(AuthzBusinessLogicHit::new(
            "fdai-ql/authz-csrf-protection-disabled",
            "CWE-352",
            "CSRF-GUARD",
            "CSRF protection explicitly disabled on web/API state-mutating endpoints",
            "error",
            false,
        ));
    }

    // 6. Financial / Quota Non-Atomic Check-Then-Act Race Condition (CWE-362)
    if (compact_low.contains("lock_balance=false")
        || compact_low.contains("skip_tx_lock=true")
        || (lower.contains("transfer_funds(") && compact_low.contains("atomic=false")))
        && !lower.contains("for update")
    {
        hits.push(AuthzBusinessLogicHit::new(
            "fdai-ql/biz-race-condition-balance-transfer",
            "CWE-362",
            "BIZ-RACE-TOCTOU",
            "Financial/quota transfer disables transactional row locking enabling double-spend race condition",
            "error",
            false,
        ));
    }

    // 7. Client-Supplied Price / Unchecked Negative Quantity Tampering (CWE-840)
    if ((lower.contains("charge_amount") || lower.contains("order_total"))
        && (lower.contains("req.body.price") || lower.contains("request.json[\"price\"]") || lower.contains("request.json['price']")))
        || compact_low.contains("allow_negative_quantity=true")
    {
        hits.push(AuthzBusinessLogicHit::new(
            "fdai-ql/biz-negative-quantity-price-tamper",
            "CWE-840",
            "BIZ-PRICE-TAMPER",
            "Checkout/order amount trusts client-supplied price or allows negative quantity tampering",
            "error",
            false,
        ));
    }

    // 8. GraphQL Introspection / Playground Forced Enabled in Production (CWE-200)
    if (compact_low.contains("introspection:true") || compact_low.contains("playground:true"))
        && (lower.contains("apollo") || lower.contains("graphql"))
        && !lower.contains("node_env")
        && !lower.contains("is_dev")
    {
        hits.push(AuthzBusinessLogicHit::new(
            "fdai-ql/authz-graphql-introspection-prod",
            "CWE-200",
            "AUTHZ-GRAPHQL",
            "GraphQL introspection/playground forced enabled unconditionally in production server config",
            "warning",
            false,
        ));
    }

    // 9. OAuth2 State Verification / PKCE Disabled (CWE-352)
    if compact_low.contains("verify_state=false")
        || compact_low.contains("check_state:false")
        || compact_low.contains("use_pkce=false")
        || compact_low.contains("pkce:false")
    {
        hits.push(AuthzBusinessLogicHit::new(
            "fdai-ql/authz-oauth-state-pkce-missing",
            "CWE-352",
            "OAUTH-PKCE-STATE",
            "OAuth2/OIDC flow disables state CSRF verification or PKCE code challenge protection",
            "error",
            false,
        ));
    }

    // 10. Predictable Password Reset / Magic-Link Token (CWE-640)
    if (lower.contains("reset_token") || lower.contains("magic_link_token"))
        && (lower.contains("md5(") || lower.contains("time.time(") || lower.contains("date.now(") || lower.contains("math.random("))
        && !lower.contains("secrets.token_urlsafe")
        && !lower.contains("randombytes")
    {
        hits.push(AuthzBusinessLogicHit::new(
            "fdai-ql/authz-password-reset-predictable-token",
            "CWE-640",
            "AUTHZ-RESET-TOKEN",
            "Password reset or magic-link token derived from predictable MD5/timestamp/Math.random; use CSPRNG",
            "error",
            false,
        ));
    }

    hits
}

/// Returns the 6 Enterprise AuthZ, Session & Business Logic coverage categories.
#[must_use]
pub fn authz_business_logic_coverage() -> &'static [&'static str] {
    &[
        "AUTHZ-JWT-OAUTH-PKCE",
        "SESSION-FIXATION-COOKIES",
        "CSRF-OPEN-REDIRECT",
        "BIZ-RACE-TOCTOU",
        "BIZ-PRICE-INTEGRITY",
        "AUTHZ-RECOVERY-TOKEN",
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_edb::{Language, SourceSpan, SymId};

    fn test_node() -> EdbNode {
        EdbNode {
            id: 1,
            kind: NodeKind::CallSite,
            language: Language::TypeScript,
            name: SymId(0),
            qual_name: SymId(0),
            type_name: SymId(0),
            enclosing_fn: 0,
            span: SourceSpan {
                file_id: SymId(0),
                start_line: 1,
                start_col: 1,
                end_line: 1,
                end_col: 10,
            },
            code_snippet: SymId(0),
            active_guards: Vec::new(),
            sanitizer_domains: Vec::new(),
            field_key: SymId(0),
            is_route_entry: false,
            is_constant_literal: false,
            int_range: None,
            const_str: None,
        }
    }

    #[test]
    fn covers_all_10_authz_session_business_logic_rules_with_zero_fp_safe_twins() {
        assert_eq!(authz_business_logic_coverage().len(), 6);
        let n = test_node();
        let fake_jwt = concat!("jwt.sign(payload, \"", "changeme", "\", { algorithm: 'HS256' })");
        let vuln_cases = [
            (fake_jwt, "fdai-ql/authz-jwt-weak-hs256-secret", true),
            ("http.sessionManagement().sessionFixation().none()", "fdai-ql/authz-session-fixation-no-regenerate", false),
            ("res.cookie('sid', token, { httpOnly: false, secure: true })", "fdai-ql/authz-cookie-missing-httponly-samesite", false),
            ("res.redirect(req.query.next)", "fdai-ql/authz-open-redirect-unvalidated", false),
            ("http.csrf().disable()", "fdai-ql/authz-csrf-protection-disabled", false),
            ("transfer_funds(src, dst, amt, atomic=False)", "fdai-ql/biz-race-condition-balance-transfer", false),
            ("const order_total = req.body.price * qty", "fdai-ql/biz-negative-quantity-price-tamper", false),
            ("new ApolloServer({ typeDefs, introspection: true })", "fdai-ql/authz-graphql-introspection-prod", false),
            ("oauthClient.authorize({ pkce: false, scope: 'openid' })", "fdai-ql/authz-oauth-state-pkce-missing", false),
            ("const reset_token = md5(user.email + Date.now())", "fdai-ql/authz-password-reset-predictable-token", false),
        ];
        for (src, expected_rule, expect_redact) in vuln_cases {
            let low = src.to_ascii_lowercase();
            let hits = evaluate_authz_business_logic_node(&n, src, &low, &low.replace(' ', ""));
            let found = hits.iter().find(|h| h.rule_id == expected_rule);
            assert!(found.is_some(), "expected `{expected_rule}` for `{src}`, got {hits:?}");
            if let Some(h) = found {
                assert_eq!(h.redact_snippet, expect_redact);
            }
        }

        let safe_twins = [
            "jwt.sign(payload, process.env.JWT_SIGNING_KEY, { algorithm: 'ES256' })",
            "http.sessionManagement().sessionFixation().migrateSession()",
            "res.cookie('sid', token, { httpOnly: true, secure: true, sameSite: 'strict' })",
            "if (is_safe_url(next)) res.redirect(next)",
            "http.csrf(Customizer.withDefaults())",
            "transfer_funds(src, dst, amt, atomic=True)",
            "const order_total = catalogPrice * Math.max(1, qty)",
            "new ApolloServer({ typeDefs, introspection: process.env.NODE_ENV !== 'production' })",
            "oauthClient.authorize({ pkce: true, state: csrfNonce })",
            "const reset_token = crypto.randomBytes(32).toString('hex')",
        ];
        for src in safe_twins {
            let low = src.to_ascii_lowercase();
            let hits = evaluate_authz_business_logic_node(&n, src, &low, &low.replace(' ', ""));
            assert!(hits.is_empty(), "unexpected FP for safe twin `{src}`: {hits:?}");
        }
    }
}
