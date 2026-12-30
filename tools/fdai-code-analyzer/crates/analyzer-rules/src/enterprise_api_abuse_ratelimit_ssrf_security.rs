// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Enterprise API Abuse, SSRF DNS Rebinding, Upload/ZipSlip, Request Smuggling & Cache Poisoning Module (`enterprise_api_abuse_ratelimit_ssrf_security`).
//! Zero-CVE Pure-Rust, `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`, zero unwrap/expect/panic.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::{EdbNode, NodeKind};

/// A single Enterprise API Abuse / SSRF / Upload / Smuggling finding.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ApiAbuseSsrfHit {
    pub rule_id: String,
    pub cwe_id: String,
    pub category: String,
    pub title: String,
    pub severity: String,
}

impl ApiAbuseSsrfHit {
    fn new(rule_id: &str, cwe_id: &str, category: &str, title: &str, severity: &str) -> Self {
        Self {
            rule_id: rule_id.to_owned(),
            cwe_id: cwe_id.to_owned(),
            category: category.to_owned(),
            title: title.to_owned(),
            severity: severity.to_owned(),
        }
    }
}

/// Evaluates an `EdbNode` against 10 Enterprise API Abuse, SSRF, Upload & Smuggling rules (0-FP Safe-Twin guarded).
#[must_use]
pub fn evaluate_api_abuse_ssrf_node(
    node: &EdbNode,
    lower: &str,
    compact_low: &str,
) -> Vec<ApiAbuseSsrfHit> {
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
    ) {
        return hits;
    }
    if lower.contains("contains(") || lower.contains("fdai-ql/") || lower.contains(".test(") {
        return hits;
    }

    // 1. SSRF DNS Rebinding Without IP Resolution Pinning (CWE-918)
    if compact_low.contains("ssrf_pin_resolved_ip=false")
        || compact_low.contains("allow_private_dns_rebind=true")
        || (lower.contains("validate_hostname_only(") && !lower.contains("pin_ip"))
    {
        hits.push(ApiAbuseSsrfHit::new(
            "fdai-ql/api-ssrf-dns-rebinding-no-ip-pin",
            "CWE-918",
            "API-SSRF-DNS-REBIND",
            "SSRF URL validator checks hostname string without resolving and pinning non-private IP before connect",
            "error",
        ));
    }

    // 2. SSRF Unrestricted HTTP Redirect Following on User URL (CWE-918)
    if (compact_low.contains("follow_redirects=true") || compact_low.contains("allow_redirects=true"))
        && (lower.contains("user_url") || lower.contains("webhook_url") || lower.contains("target_url"))
        && !lower.contains("validate_redirect")
    {
        hits.push(ApiAbuseSsrfHit::new(
            "fdai-ql/api-ssrf-redirect-follow-unrestricted",
            "CWE-918",
            "API-SSRF-REDIRECT",
            "HTTP client follows arbitrary redirects on untrusted URL enabling 302 bypass to internal/IMDS endpoints",
            "error",
        ));
    }

    // 3. Rate Limit Bypass via Unverified `X-Forwarded-For` Trust (CWE-290)
    if (lower.contains("ratelimit") || lower.contains("rate_limit"))
        && (lower.contains("x-forwarded-for") || lower.contains("x-real-ip"))
        && (compact_low.contains("trust_proxy=true") || compact_low.contains("trustproxy:true") || compact_low.contains("trust_all_proxies=true"))
    {
        hits.push(ApiAbuseSsrfHit::new(
            "fdai-ql/api-rate-limit-bypass-xff-trust",
            "CWE-290",
            "API-RATELIMIT-SPOOF",
            "Rate limiter blindly trusts spoofable X-Forwarded-For/X-Real-IP without bounded trusted proxy hop count",
            "warning",
        ));
    }

    // 4. Inbound Webhook Missing HMAC Timestamp Replay Window (CWE-345)
    if (lower.contains("verify_webhook") || lower.contains("webhook_signature"))
        && (compact_low.contains("check_timestamp=false")
            || compact_low.contains("tolerance=0")
            || compact_low.contains("skip_signature_verify=true"))
    {
        hits.push(ApiAbuseSsrfHit::new(
            "fdai-ql/api-webhook-missing-hmac-timestamp",
            "CWE-345",
            "API-WEBHOOK-REPLAY",
            "Inbound webhook verification skips HMAC signature or timestamp replay window enforcement",
            "error",
        ));
    }

    // 5. Unrestricted Multipart File Upload Trusting Client Filename/MIME (CWE-434)
    if (lower.contains("multipart") || lower.contains("upload_file"))
        && (compact_low.contains("trust_client_mime=true")
            || compact_low.contains("allow_any_extension=true")
            || (lower.contains("originalfilename") && lower.contains("save_to_disk")))
    {
        hits.push(ApiAbuseSsrfHit::new(
            "fdai-ql/api-file-upload-unrestricted-mime-ext",
            "CWE-434",
            "API-FILE-UPLOAD",
            "File upload trusts client MIME type or raw originalFilename without extension/magic-byte allowlist",
            "error",
        ));
    }

    // 6. Archive Extraction Zip-Slip / Tar-Slip Without Safe Filter (CWE-22)
    if (lower.contains("tarfile.extractall(") || lower.contains(".extractall("))
        && !lower.contains("filter=\"data\"")
        && !lower.contains("filter='data'")
        && !lower.contains("is_relative_to")
        && !lower.contains("canonicalize")
        && (lower.contains("tar") || lower.contains("zip") || lower.contains("archive"))
    {
        hits.push(ApiAbuseSsrfHit::new(
            "fdai-ql/api-zip-slip-archive-extract",
            "CWE-22",
            "API-ZIP-SLIP",
            "Archive extractall() lacks filter='data' or canonical base-directory check (Zip-Slip/Tar-Slip)",
            "error",
        ));
    }

    // 7. HTTP Request Smuggling / Lenient Parser Flags (CWE-444)
    if compact_low.contains("allow_http_09=true")
        || compact_low.contains("ignore_invalid_headers=true")
        || compact_low.contains("allow_ambiguous_te_cl=true")
    {
        hits.push(ApiAbuseSsrfHit::new(
            "fdai-ql/api-http-request-smuggling-te-cl",
            "CWE-444",
            "API-HTTP-SMUGGLING",
            "HTTP server/proxy enables lenient header/TE-CL parsing exposing HTTP Request Smuggling",
            "error",
        ));
    }

    // 8. Server-Side HTML/SVG-to-PDF Local File Disclosure / XXE (CWE-611)
    if (lower.contains("wkhtmltopdf") || lower.contains("weasyprint") || lower.contains("puppeteer"))
        && (lower.contains("--enable-local-file-access")
            || compact_low.contains("enable_local_file_access=true")
            || compact_low.contains("allow_file_uri=true"))
    {
        hits.push(ApiAbuseSsrfHit::new(
            "fdai-ql/api-xxe-svg-pdf-upload-render",
            "CWE-611",
            "API-PDF-SSRF-XXE",
            "Server-side PDF/SVG renderer enables local file URI access exposing SSRF and local file disclosure",
            "error",
        ));
    }

    // 9. Unbounded API Pagination Limit DoS (CWE-770)
    if compact_low.contains("max_page_size=none")
        || compact_low.contains("max_page_size:null")
        || compact_low.contains("unbounded_pagination=true")
    {
        hits.push(ApiAbuseSsrfHit::new(
            "fdai-ql/api-pagination-unbounded-dos",
            "CWE-770",
            "API-PAGINATION-DOS",
            "API pagination omits upper page-size cap enabling database memory exhaustion DoS",
            "warning",
        ));
    }

    // 10. Web Cache Poisoning via Unkeyed `X-Forwarded-Host` / `X-Original-URL` (CWE-444)
    if (lower.contains("x-forwarded-host") || lower.contains("x-original-url"))
        && (compact_low.contains("cache_key_include_host=false")
            || compact_low.contains("trust_forwarded_host=true")
            || lower.contains("build_cached_redirect("))
    {
        hits.push(ApiAbuseSsrfHit::new(
            "fdai-ql/api-cache-poisoning-unkeyed-header",
            "CWE-444",
            "API-CACHE-POISON",
            "Cached response or redirect trusts unkeyed X-Forwarded-Host/X-Original-URL header (Web Cache Poisoning)",
            "error",
        ));
    }

    hits
}

/// Returns the 6 Enterprise API Abuse, SSRF, Upload & Smuggling coverage categories.
#[must_use]
pub fn api_abuse_ssrf_coverage() -> &'static [&'static str] {
    &[
        "API-SSRF-DNS-REDIRECT",
        "API-RATELIMIT-WEBHOOK",
        "API-UPLOAD-ZIPSLIP",
        "API-HTTP-SMUGGLING",
        "API-PDF-XXE-RENDER",
        "API-PAGINATION-CACHE-POISON",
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
            language: Language::Python,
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
    fn covers_all_10_api_abuse_ssrf_rules_with_zero_fp_safe_twins() {
        assert_eq!(api_abuse_ssrf_coverage().len(), 6);
        let n = test_node();
        let vuln_cases = [
            ("http_guard(ssrf_pin_resolved_ip=False)", "fdai-ql/api-ssrf-dns-rebinding-no-ip-pin"),
            ("requests.get(webhook_url, allow_redirects=True)", "fdai-ql/api-ssrf-redirect-follow-unrestricted"),
            ("rate_limit(key='X-Forwarded-For', trust_proxy=True)", "fdai-ql/api-rate-limit-bypass-xff-trust"),
            ("verify_webhook(payload, sig, check_timestamp=False)", "fdai-ql/api-webhook-missing-hmac-timestamp"),
            ("upload_file(file, trust_client_mime=True)", "fdai-ql/api-file-upload-unrestricted-mime-ext"),
            ("tar.extractall('/tmp/out')", "fdai-ql/api-zip-slip-archive-extract"),
            ("http_parser(allow_ambiguous_te_cl=True)", "fdai-ql/api-http-request-smuggling-te-cl"),
            ("subprocess.run(['wkhtmltopdf', '--enable-local-file-access', html, pdf])", "fdai-ql/api-xxe-svg-pdf-upload-render"),
            ("paginate(query, max_page_size=None)", "fdai-ql/api-pagination-unbounded-dos"),
            ("build_cached_redirect(headers['X-Forwarded-Host'])", "fdai-ql/api-cache-poisoning-unkeyed-header"),
        ];
        for (src, expected_rule) in vuln_cases {
            let low = src.to_ascii_lowercase();
            let hits = evaluate_api_abuse_ssrf_node(&n, &low, &low.replace(' ', ""));
            assert!(
                hits.iter().any(|h| h.rule_id == expected_rule),
                "expected `{expected_rule}` for `{src}`, got {hits:?}"
            );
        }

        let safe_twins = [
            "http_guard(ssrf_pin_resolved_ip=True)",
            "requests.get(webhook_url, allow_redirects=False)",
            "rate_limit(key=peer_ip, trusted_hops=1)",
            "verify_webhook(payload, sig, check_timestamp=True, tolerance=300)",
            "upload_file(file, allowed_exts=['.png'], verify_magic=True)",
            "tar.extractall('/tmp/out', filter='data')",
            "http_parser(strict_rfc9112=True)",
            "subprocess.run(['wkhtmltopdf', '--disable-local-file-access', html, pdf])",
            "paginate(query, max_page_size=100)",
            "build_redirect(canonical_origin)",
        ];
        for src in safe_twins {
            let low = src.to_ascii_lowercase();
            let hits = evaluate_api_abuse_ssrf_node(&n, &low, &low.replace(' ', ""));
            assert!(hits.is_empty(), "unexpected FP for safe twin `{src}`: {hits:?}");
        }
    }
}
