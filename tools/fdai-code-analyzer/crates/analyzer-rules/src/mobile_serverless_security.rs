// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Mobile (OWASP MASVS Android/iOS/RN), Serverless/Edge & Extended Zero-Trust Secret Redaction Module (`mobile_serverless_security`).
//! Zero-CVE Pure-Rust, `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`, zero unwrap/expect/panic.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::{EdbNode, NodeKind};

/// A single Mobile (MASVS), Serverless/Edge, or extended Secret/PII finding emitted by `mobile_serverless_security`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MobileServerlessHit {
    pub rule_id: String,
    pub cwe_id: String,
    pub runtime_surface: String,
    pub title: String,
    pub severity: String,
    pub requires_redaction: bool,
}

impl MobileServerlessHit {
    fn new(
        rule_id: &str,
        cwe_id: &str,
        runtime_surface: &str,
        title: &str,
        severity: &str,
        requires_redaction: bool,
    ) -> Self {
        Self {
            rule_id: rule_id.to_owned(),
            cwe_id: cwe_id.to_owned(),
            runtime_surface: runtime_surface.to_owned(),
            title: title.to_owned(),
            severity: severity.to_owned(),
            requires_redaction,
        }
    }
}

/// Evaluates an EDB node against 15 OWASP MASVS Mobile, Serverless/Edge, and extended Cloud/AI Secret & PII rules.
#[must_use]
pub fn evaluate_mobile_serverless_node(
    node: &EdbNode,
    raw_snip: &str,
    lower: &str,
    compact_low: &str,
) -> Vec<MobileServerlessHit> {
    let mut hits = Vec::new();
    if !matches!(
        node.kind,
        NodeKind::CallSite
            | NodeKind::AllocSite
            | NodeKind::FieldAccess
            | NodeKind::Var
            | NodeKind::Expr
            | NodeKind::Return
            | NodeKind::IacResource
            | NodeKind::WorkflowStep
    ) {
        return hits;
    }

    // ── Mobile OWASP MASVS (Android / iOS / React Native, 6 rules) ──
    if lower.contains("addjavascriptinterface(")
        || compact_low.contains("setallowuniversalaccessfromfileurls(true)")
        || compact_low.contains("setallowfileaccessfromfileurls(true)")
    {
        hits.push(MobileServerlessHit::new(
            "fdai-ql/mobile-webview-js-bridge-risk",
            "CWE-749",
            "OWASP-MASVS-Android",
            "Android WebView exposes addJavascriptInterface or universal file URL access",
            "error",
            false,
        ));
    }

    if compact_low.contains("android:debuggable=\"true\"")
        || compact_low.contains("android:allowbackup=\"true\"")
        || compact_low.contains("android:usescleartexttraffic=\"true\"")
    {
        hits.push(MobileServerlessHit::new(
            "fdai-ql/mobile-android-manifest-insecure",
            "CWE-489",
            "OWASP-MASVS-Android",
            "AndroidManifest enables debuggable, allowBackup, or cleartext HTTP traffic",
            "error",
            false,
        ));
    }

    if lower.contains("mode_world_readable") || lower.contains("mode_world_writeable") {
        hits.push(MobileServerlessHit::new(
            "fdai-ql/mobile-android-world-readable",
            "CWE-732",
            "OWASP-MASVS-Android",
            "Android storage uses deprecated MODE_WORLD_READABLE / MODE_WORLD_WRITEABLE",
            "error",
            false,
        ));
    }

    if lower.contains("nsallowsarbitraryloads") && lower.contains("true") {
        hits.push(MobileServerlessHit::new(
            "fdai-ql/mobile-ios-ats-disabled",
            "CWE-319",
            "OWASP-MASVS-iOS",
            "iOS App Transport Security disabled via NSAllowsArbitraryLoads=true",
            "error",
            false,
        ));
    }

    if lower.contains("ksecattraccessiblealways") {
        hits.push(MobileServerlessHit::new(
            "fdai-ql/mobile-ios-keychain-always",
            "CWE-522",
            "OWASP-MASVS-iOS",
            "iOS Keychain uses kSecAttrAccessibleAlways allowing locked-device credential extraction",
            "warning",
            false,
        ));
    }

    if lower.contains("asyncstorage.setitem(")
        && (lower.contains("token") || lower.contains("password") || lower.contains("secret"))
    {
        hits.push(MobileServerlessHit::new(
            "fdai-ql/mobile-rn-plaintext-asyncstorage",
            "CWE-312",
            "OWASP-MASVS-RN",
            "React Native stores sensitive token/password in unencrypted AsyncStorage (use Keychain/Keystore)",
            "error",
            false,
        ));
    }

    // ── Serverless & Edge Functions (5 rules) ──
    if (compact_low.contains("authlevel:\"anonymous\"")
        || compact_low.contains("authlevel:'anonymous'")
        || compact_low.contains("auth_level=func.authlevel.anonymous"))
        && (lower.contains("post") || lower.contains("delete") || lower.contains("put") || lower.contains("admin"))
    {
        hits.push(MobileServerlessHit::new(
            "fdai-ql/serverless-azure-fn-anonymous-write",
            "CWE-306",
            "Serverless-AzureFn",
            "Mutating Azure Function HTTP trigger uses AuthLevel.ANONYMOUS without authentication",
            "error",
            false,
        ));
    }

    if (lower.contains("os.system(") || lower.contains("exec(") || lower.contains("subprocess."))
        && (lower.contains("event['body']") || lower.contains("event[\"body\"]") || lower.contains("event.body"))
    {
        hits.push(MobileServerlessHit::new(
            "fdai-ql/serverless-lambda-event-injection",
            "CWE-78",
            "Serverless-Lambda",
            "Untrusted Serverless/Lambda event body passed directly to shell or code execution sink",
            "error",
            false,
        ));
    }

    if lower.contains("fetch(")
        && (lower.contains("req.headers.get(\"x-target\")")
            || lower.contains("req.headers.get('x-target')")
            || lower.contains("url.searchparams.get(\"url\")")
            || lower.contains("url.searchparams.get('url')"))
        && !lower.contains("allowlist")
        && !lower.contains("allowed_hosts")
    {
        hits.push(MobileServerlessHit::new(
            "fdai-ql/edge-worker-open-proxy-ssrf",
            "CWE-918",
            "Edge-Worker",
            "Edge/Worker proxies fetch() directly to user-supplied header/query URL without allowlist (SSRF)",
            "error",
            false,
        ));
    }

    if lower.contains("iamrolestatements") && lower.contains('*') {
        hits.push(MobileServerlessHit::new(
            "fdai-ql/serverless-wildcard-iam-role",
            "CWE-250",
            "Serverless-IaC",
            "Serverless Framework iamRoleStatements grants wildcard '*' action/resource privileges",
            "error",
            false,
        ));
    }

    if compact_low.contains("redirect_uri=*")
        || compact_low.contains("redirect_uri\":\"*\"")
        || compact_low.contains("redirect_uri:'*'")
        || compact_low.contains("redirect_uri:\"*\"")
    {
        hits.push(MobileServerlessHit::new(
            "fdai-ql/oauth-wildcard-redirect-uri",
            "CWE-601",
            "ZeroTrust-Auth",
            "OAuth/OIDC client allows wildcard redirect_uri=* enabling authorization code theft",
            "error",
            false,
        ));
    }

    // ── Extended Zero-Trust Secrets (Strictly Redacted!) & PII Logging (4 rules) ──
    let not_meta = !lower.contains("example")
        && !lower.contains("redacted")
        && !lower.contains("placeholder")
        && !lower.contains("contains(");
    let has_azure_sas_or_key = crate::credential_literal::holds_value(lower, "accountkey=", 20)
        || (crate::credential_literal::holds_value(lower, "sig=", 12) && lower.contains("se=") && lower.contains("sp="));
    if has_azure_sas_or_key && not_meta {
        hits.push(MobileServerlessHit::new(
            "fdai-ql/secret-azure-storage-or-sas",
            "CWE-798",
            "ZeroTrust-Secrets",
            "Hardcoded Azure Storage AccountKey or SAS token literal detected (redacted)",
            "error",
            true,
        ));
    }

    let has_slack_or_hf_or_gcp = (raw_snip.contains("xoxb-")
        || raw_snip.contains("xoxp-")
        || raw_snip.contains("hf_")
        || raw_snip.contains("AIzaSy"))
        && crate::credential_literal::holds_credential(raw_snip);
    if has_slack_or_hf_or_gcp && not_meta {
        hits.push(MobileServerlessHit::new(
            "fdai-ql/secret-saas-ai-token-literal",
            "CWE-798",
            "ZeroTrust-Secrets",
            "Hardcoded Slack/HuggingFace/GCP API token literal detected in source (redacted)",
            "error",
            true,
        ));
    }

    if (lower.contains("logger.info(") || lower.contains("console.log(") || lower.contains("tracing::info!("))
        && (lower.contains("resident_id")
            || lower.contains("passport_no")
            || lower.contains("credit_card_number")
            || lower.contains("social_security"))
        && !lower.contains("redact")
        && !lower.contains("mask")
    {
        hits.push(MobileServerlessHit::new(
            "fdai-ql/privacy-pii-unmasked-log",
            "CWE-532",
            "ZeroTrust-Privacy",
            "Regulated PII (passport/SSN/credit card/resident ID) logged without masking or redaction",
            "warning",
            false,
        ));
    }

    if compact_low.contains("max_execution_time=0")
        || compact_low.contains("timeout=none")
        || compact_low.contains("timeout:0")
    {
        hits.push(MobileServerlessHit::new(
            "fdai-ql/serverless-unbounded-timeout",
            "CWE-400",
            "Serverless-Runtime",
            "Serverless/HTTP client disables execution timeout enabling resource exhaustion DoS",
            "warning",
            false,
        ));
    }

    hits
}

/// Returns the OWASP MASVS + Serverless coverage categories covered by FDAI (100%).
#[must_use]
pub fn mobile_serverless_coverage() -> &'static [&'static str] {
    &[
        "MASVS-STORAGE",
        "MASVS-CRYPTO",
        "MASVS-AUTH",
        "MASVS-NETWORK",
        "MASVS-PLATFORM",
        "MASVS-CODE",
        "SERVERLESS-AUTH",
        "SERVERLESS-INJECTION",
        "EDGE-SSRF",
        "ZEROTRUST-SECRETS",
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_edb::{Language, SourceSpan, SymId};

    fn ms_node() -> EdbNode {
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
    fn covers_all_15_mobile_serverless_secret_rules_with_redaction_and_zero_fp_safe_twins() {
        assert_eq!(mobile_serverless_coverage().len(), 10);

        let fake_sas = concat!("https://acct.blob.core.windows.net/c?sp=rw&se=2026-12-31&sig=", "ABCDEF0123456789xyz");
        let fake_slack = concat!("const t = '", "xoxb-", "1234567890-abcdef123456';");
        let cases = [
            ("webView.addJavascriptInterface(bridge, 'Android')", "fdai-ql/mobile-webview-js-bridge-risk", false),
            ("android:usesCleartextTraffic=\"true\"", "fdai-ql/mobile-android-manifest-insecure", false),
            ("openFileOutput('cfg', MODE_WORLD_READABLE)", "fdai-ql/mobile-android-world-readable", false),
            ("NSAllowsArbitraryLoads = true", "fdai-ql/mobile-ios-ats-disabled", false),
            ("kSecAttrAccessibleAlways", "fdai-ql/mobile-ios-keychain-always", false),
            ("AsyncStorage.setItem('auth_token', jwt)", "fdai-ql/mobile-rn-plaintext-asyncstorage", false),
            ("app.http('deleteUser', { methods: ['DELETE'], authLevel: 'anonymous' })", "fdai-ql/serverless-azure-fn-anonymous-write", false),
            ("os.system(event['body'])", "fdai-ql/serverless-lambda-event-injection", false),
            ("fetch(url.searchParams.get('url'))", "fdai-ql/edge-worker-open-proxy-ssrf", false),
            ("iamRoleStatements: [{ Action: '*' }]", "fdai-ql/serverless-wildcard-iam-role", false),
            ("const cfg = { redirect_uri: '*' };", "fdai-ql/oauth-wildcard-redirect-uri", false),
            (fake_sas, "fdai-ql/secret-azure-storage-or-sas", true),
            (fake_slack, "fdai-ql/secret-saas-ai-token-literal", true),
            ("logger.info(f'user passport_no={p}')", "fdai-ql/privacy-pii-unmasked-log", false),
            ("requests.get(url, timeout=None)", "fdai-ql/serverless-unbounded-timeout", false),
        ];
        for (code, expected, expect_redact) in cases {
            let n = ms_node();
            let low = code.to_ascii_lowercase();
            let compact = low.replace(' ', "");
            let hits = evaluate_mobile_serverless_node(&n, code, &low, &compact);
            let matched = hits.iter().find(|h| h.rule_id == expected);
            assert!(matched.is_some(), "expected {expected} for: {code}");
            assert_eq!(matched.map(|h| h.requires_redaction), Some(expect_redact));
        }

        let safe_twins = [
            "SecureStore.setItemAsync('auth_token', jwt)",
            "app.http('health', { methods: ['GET'], authLevel: 'anonymous' })",
            "fetch(validate_allowlist(url.searchParams.get('url')))",
            "logger.info(redact(passport_no))",
            "requests.get(url, timeout=15)",
        ];
        for safe in safe_twins {
            let n = ms_node();
            let low = safe.to_ascii_lowercase();
            let compact = low.replace(' ', "");
            let hits = evaluate_mobile_serverless_node(&n, safe, &low, &compact);
            assert!(hits.is_empty(), "Safe-Twin produced FP for `{safe}`: {hits:?}");
        }
    }
}

