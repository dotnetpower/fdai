// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! OWASP API Security Top 10 (2023) 10/10 & Modern Web/Client Security Module (`web_api_security`).
//! Layer: L6/L7 | Domain: autonomous_synth/web_api_security
//! Zero-CVE Pure-Rust, `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`, zero unwrap/expect/panic.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::{EdbNode, NodeKind};

/// A single OWASP API Top 10 or modern web/client security finding emitted by `web_api_security`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WebApiSecurityHit {
    pub rule_id: String,
    pub cwe_id: String,
    pub owasp_api_id: String,
    pub title: String,
    pub severity: String,
}

impl WebApiSecurityHit {
    fn new(
        rule_id: &str,
        cwe_id: &str,
        owasp_api_id: &str,
        title: &str,
        severity: &str,
    ) -> Self {
        Self {
            rule_id: rule_id.to_owned(),
            cwe_id: cwe_id.to_owned(),
            owasp_api_id: owasp_api_id.to_owned(),
            title: title.to_owned(),
            severity: severity.to_owned(),
        }
    }
}

/// Evaluates an EDB node against all OWASP API Security Top 10 (2023) (API1..API10)
/// plus Electron WebPreferences and modern DOM/WebSocket/Webhook rules.
#[must_use]
pub fn evaluate_web_api_node(
    node: &EdbNode,
    lower: &str,
    compact_low: &str,
) -> Vec<WebApiSecurityHit> {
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

    // API1:2023 — Broken Object Level Authorization (direct mutation/lookup by request ID without owner/tenant scope)
    let direct_id_mutation = (lower.contains("deletebyid(")
        || lower.contains("updatebyid(")
        || lower.contains("findbypk(")
        || lower.contains("delete_by_id("))
        && (lower.contains("req.params") || lower.contains("req.query") || lower.contains("request.args"))
        && !lower.contains("owner_id")
        && !lower.contains("ownerid")
        && !lower.contains("tenant_id")
        && !lower.contains("tenantid");
    if direct_id_mutation {
        hits.push(WebApiSecurityHit::new(
            "fdai-ql/api-bola-direct-fetch",
            "CWE-639",
            "API1:2023",
            "Direct object mutation/lookup by client-supplied ID omits owner/tenant authorization scope (BOLA)",
            "error",
        ));
    }

    // API2:2023 — Broken Authentication (JWT ignoreExpiration / verify_signature=False / alg none)
    let broken_jwt = compact_low.contains("ignoreexpiration:true")
        || compact_low.contains("verify_exp\":false")
        || compact_low.contains("verify_exp':false")
        || compact_low.contains("verify_signature\":false")
        || compact_low.contains("verify_signature':false")
        || compact_low.contains("algorithms:[\"none\"]")
        || compact_low.contains("algorithms=['none']");
    if broken_jwt {
        hits.push(WebApiSecurityHit::new(
            "fdai-ql/api-jwt-broken-auth",
            "CWE-287",
            "API2:2023",
            "JWT verification disables expiration or cryptographic signature checks (Broken Auth)",
            "error",
        ));
    }

    // API3:2023 — Broken Object Property Level Authorization (BOPLA: raw model dump or unguarded mass-assign)
    let bopla_exposure = lower.contains("user.__dict__")
        || lower.contains("account.__dict__")
        || compact_low.contains("object.assign(user,req.body)")
        || compact_low.contains("user.update(req.body)")
        || compact_low.contains("model_to_dict(user)");
    let has_dto_filter = lower.contains("exclude=")
        || lower.contains("pick(")
        || lower.contains("allowed_fields")
        || lower.contains("dto");
    if bopla_exposure && !has_dto_filter {
        hits.push(WebApiSecurityHit::new(
            "fdai-ql/api-bopla-raw-model-exposure",
            "CWE-915",
            "API3:2023",
            "Raw user/account model serialized or mass-assigned from req.body without DTO allowlist (BOPLA)",
            "warning",
        ));
    }

    // API4:2023 — Unrestricted Resource Consumption (GraphQL depth limit disabled / auth rate-limit disabled)
    let graphql_no_depth = (lower.contains("apolloserver(")
        || lower.contains("graphqlhttp(")
        || lower.contains("strawberry.schema("))
        && (compact_low.contains("depthlimit:false")
            || compact_low.contains("validationrules:[]")
            || compact_low.contains("max_depth=none"));
    if graphql_no_depth {
        hits.push(WebApiSecurityHit::new(
            "fdai-ql/api-graphql-no-depth-limit",
            "CWE-400",
            "API4:2023",
            "GraphQL server disables query depth/complexity limits enabling recursive DoS",
            "warning",
        ));
    }
    let missing_rate_limit = compact_low.contains("ratelimit:false")
        || compact_low.contains("rate_limit=false")
        || compact_low.contains("disable_rate_limit=true")
        || compact_low.contains("throttle=false");
    if missing_rate_limit {
        hits.push(WebApiSecurityHit::new(
            "fdai-ql/api-auth-missing-rate-limit",
            "CWE-307",
            "API4:2023",
            "API authentication or endpoint handler explicitly disables rate limiting / brute-force throttling",
            "warning",
        ));
    }

    // API5:2023 — Broken Function Level Authorization (BFLA: trusting client-supplied role/admin header)
    let client_trust_role = compact_low.contains("req.headers[\"x-admin\"]")
        || compact_low.contains("req.headers['x-admin']")
        || compact_low.contains("req.headers[\"x-role\"]")
        || compact_low.contains("req.headers['x-role']")
        || compact_low.contains("req.query.isadmin")
        || compact_low.contains("request.headers.get(\"x-is-admin\")")
        || compact_low.contains("request.headers.get('x-is-admin')");
    if client_trust_role {
        hits.push(WebApiSecurityHit::new(
            "fdai-ql/api-bfla-client-trust-role",
            "CWE-285",
            "API5:2023",
            "Privileged function authorization trusts spoofable client header/query (X-Admin / isAdmin)",
            "error",
        ));
    }

    // API6:2023 — Unrestricted Access to Sensitive Business Flows (disabled idempotency/anti-automation)
    let sensitive_flow_bypass = compact_low.contains("idempotency_check=false")
        || compact_low.contains("idempotency_check:false")
        || compact_low.contains("allow_duplicate_redeem=true")
        || compact_low.contains("allow_duplicate_redeem:true")
        || compact_low.contains("captcha_required=false")
        || compact_low.contains("captcha_required:false")
        || compact_low.contains("skip_fraud_check=true")
        || compact_low.contains("skip_fraud_check:true");
    if sensitive_flow_bypass {
        hits.push(WebApiSecurityHit::new(
            "fdai-ql/api-sensitive-flow-no-protection",
            "CWE-799",
            "API6:2023",
            "Sensitive business flow disables idempotency, anti-automation, or replay protection",
            "warning",
        ));
    }

    // API7:2023 — Server Side Request Forgery to Cloud Metadata (IMDSv1 / ECS / GCP)
    let has_imds_header = lower.contains("x-aws-ec2-metadata-token")
        || compact_low.contains("metadata:true")
        || compact_low.contains("metadata:'true'")
        || compact_low.contains("metadata:\"true\"");
    let cloud_meta_imds = (lower.contains("169.254.169.254") && !has_imds_header)
        || lower.contains("169.254.170.2")
        || (lower.contains("metadata.google.internal")
            && !lower.contains("metadata-flavor"));
    if cloud_meta_imds && requests_url(lower) {
        hits.push(WebApiSecurityHit::new(
            "fdai-ql/api-ssrf-cloud-metadata",
            "CWE-918",
            "API7:2023",
            "Unauthenticated cloud instance metadata endpoint access (IMDSv1 / ECS / GCP SSRF risk)",
            "error",
        ));
    }

    // API8:2023 — Security Misconfiguration (Reflected CORS + Credentials / Exposed Diagnostic Endpoints)
    let reflected_cors_creds = ((lower.contains("access-control-allow-origin")
        && (lower.contains("req.headers.origin") || lower.contains("request.headers.get")))
        || (compact_low.contains("origin:true") && compact_low.contains("credentials:true")))
        && (compact_low.contains("credentials:true")
            || lower.contains("access-control-allow-credentials"));
    if reflected_cors_creds {
        hits.push(WebApiSecurityHit::new(
            "fdai-ql/api-cors-reflected-credentials",
            "CWE-942",
            "API8:2023",
            "CORS reflects arbitrary Origin header while allowing credentials (cross-origin session theft)",
            "error",
        ));
    }
    let exposed_debug = lower.contains("/actuator/heapdump")
        || lower.contains("/actuator/env")
        || lower.contains("/debug/pprof")
        || compact_low.contains("exposure.include=*");
    if exposed_debug {
        hits.push(WebApiSecurityHit::new(
            "fdai-ql/api-exposed-debug-endpoint",
            "CWE-215",
            "API8:2023",
            "Sensitive diagnostic/actuator heapdump or pprof endpoint exposed in API routing",
            "error",
        ));
    }

    // API9:2023 — Improper Inventory Management (Shadow/Deprecated Unauthenticated API Route)
    let shadow_unauth_api = (lower.contains("/api/v0/")
        || lower.contains("/api/internal/")
        || compact_low.contains("deprecated=true")
        || compact_low.contains("deprecated:true"))
        && (compact_low.contains("auth=false")
            || compact_low.contains("auth:false")
            || compact_low.contains("allow_anonymous=true")
            || compact_low.contains("allow_anonymous:true")
            || compact_low.contains("require_auth:false")
            || compact_low.contains("require_auth=false"));
    if shadow_unauth_api {
        hits.push(WebApiSecurityHit::new(
            "fdai-ql/api-deprecated-shadow-endpoint",
            "CWE-1059",
            "API9:2023",
            "Deprecated or internal shadow API endpoint exposed without authentication",
            "warning",
        ));
    }

    // API10:2023 — Unsafe Consumption of APIs (Webhook Missing HMAC / WebSocket Origin Bypass)
    let webhook_no_hmac = (lower.contains("webhook") || lower.contains("hook"))
        && (compact_low.contains("verify_signature=false")
            || compact_low.contains("verify_signature:false")
            || compact_low.contains("skip_hmac=true")
            || compact_low.contains("skip_hmac:true")
            || compact_low.contains("skip_signature_check=true")
            || compact_low.contains("skip_signature_check:true"));
    if webhook_no_hmac {
        hits.push(WebApiSecurityHit::new(
            "fdai-ql/api-webhook-missing-hmac",
            "CWE-345",
            "API10:2023",
            "Inbound third-party webhook disables HMAC signature verification",
            "error",
        ));
    }
    let ws_origin_bypass = (lower.contains("checkorigin") && compact_low.contains("returntrue"))
        || compact_low.contains("verifyclient:()=>true");
    if ws_origin_bypass {
        hits.push(WebApiSecurityHit::new(
            "fdai-ql/api-websocket-origin-bypass",
            "CWE-346",
            "API10:2023",
            "WebSocket upgrader unconditionally accepts any Origin (Cross-Site WebSocket Hijacking)",
            "error",
        ));
    }

    // Modern Client: Electron insecure webPreferences & unsafe DOM XSS sinks
    let electron_insecure = compact_low.contains("nodeintegration:true")
        || compact_low.contains("contextisolation:false")
        || compact_low.contains("websecurity:false");
    if electron_insecure {
        hits.push(WebApiSecurityHit::new(
            "fdai-ql/client-electron-insecure-webprefs",
            "CWE-94",
            "API8:2023",
            "Electron BrowserWindow enables nodeIntegration or disables contextIsolation/webSecurity",
            "error",
        ));
    }
    let unsafe_dom_sink = (compact_low.match_indices(".outerhtml").any(|(at, m)| {
        let rest = &compact_low[at + m.len()..];
        rest.starts_with("=") && !rest.starts_with("==") || rest.starts_with("+=")
    })
        || lower.contains("insertadjacenthtml(")
        || lower.contains("document.writeln(")
        || lower.contains("v-html="))
        && !lower.contains("dompurify")
        && !lower.contains("sanitize");
    if unsafe_dom_sink {
        hits.push(WebApiSecurityHit::new(
            "fdai-ql/client-dom-sink-unsafe",
            "CWE-79",
            "API8:2023",
            "Unsanitized HTML written to DOM sink (outerHTML / insertAdjacentHTML / v-html / document.writeln)",
            "warning",
        ));
    }

    hits
}

/// Whether the code sends a request, rather than naming an address in a list, a message or a check.
fn requests_url(lower: &str) -> bool {
    [
        "fetch(", "axios", "request", "curl", "wget", "urlopen", "urllib", "http.get(", "http.post(", ".get(", ".post(",
        ".put(", ".open(", "openstream(", "openconnection(", "getstringasync(", "file_get_contents(", "httpclient",
        "resttemplate", "net::http", "invoke-restmethod", "invoke-webrequest", "http_get(", "http_call(", "ureq::",
    ]
    .iter()
    .any(|k| lower.contains(k))
}

/// Returns the complete list of OWASP API Security Top 10 (2023) categories covered by FDAI (10/10).
#[must_use]
pub fn owasp_api_top10_coverage() -> &'static [&'static str] {
    &[
        "API1:2023",
        "API2:2023",
        "API3:2023",
        "API4:2023",
        "API5:2023",
        "API6:2023",
        "API7:2023",
        "API8:2023",
        "API9:2023",
        "API10:2023",
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_edb::{Language, SourceSpan, SymId};

    fn fake_node() -> EdbNode {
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
    fn covers_all_10_owasp_api_categories_with_zero_fp_safe_twins() {
        assert_eq!(owasp_api_top10_coverage().len(), 10);

        let samples = [
            ("await repo.deleteById(req.params.id)", "API1:2023"),
            ("jwt.verify(token, key, { ignoreExpiration: true })", "API2:2023"),
            ("Object.assign(user, req.body)", "API3:2023"),
            ("new ApolloServer({ schema, depthLimit: false })", "API4:2023"),
            ("if (req.headers['x-admin'] === '1') grant()", "API5:2023"),
            ("redeemCoupon(code, { allow_duplicate_redeem: true })", "API6:2023"),
            ("fetch('http://169.254.169.254/latest/meta-data/')", "API7:2023"),
            ("app.use(cors({ origin: true, credentials: true }))", "API8:2023"),
            ("router.get('/api/v0/export', { allow_anonymous: true })", "API9:2023"),
            ("handleWebhook(req, { skip_hmac: true })", "API10:2023"),
            ("upgrader.CheckOrigin = func(r *http.Request) bool { return true }", "API10:2023"),
            ("new BrowserWindow({ webPreferences: { nodeIntegration: true } })", "API8:2023"),
        ];
        for (code, expected_api) in samples {
            let n = fake_node();
            let low = code.to_ascii_lowercase();
            let compact = low.replace(' ', "");
            let hits = evaluate_web_api_node(&n, &low, &compact);
            assert!(
                hits.iter().any(|h| h.owasp_api_id == expected_api),
                "expected {expected_api} for: {code}"
            );
        }

        // Safe-Twins MUST yield 0 FP
        let safe_twins = [
            "await repo.deleteById(req.params.id, { ownerId: req.user.id })",
            "jwt.verify(token, pubKey, { algorithms: ['RS256'] })",
            "new BrowserWindow({ webPreferences: { nodeIntegration: false, contextIsolation: true } })",
            "el.insertAdjacentHTML('beforeend', DOMPurify.sanitize(html))",
            "fetch('http://169.254.169.254/metadata/instance', { headers: { Metadata: 'true' } })",
        ];
        for safe in safe_twins {
            let n = fake_node();
            let low = safe.to_ascii_lowercase();
            let compact = low.replace(' ', "");
            let hits = evaluate_web_api_node(&n, &low, &compact);
            assert!(hits.is_empty(), "Safe-Twin produced FP for `{safe}`: {hits:?}");
        }
    }
}

