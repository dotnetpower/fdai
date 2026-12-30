// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Network Gateway, Reverse Proxy (NGINX/Envoy/Traefik), WAF, DNS, mTLS, SSH & HTTP/2 Zero-Trust Module (`network_gateway_zerotrust_security`).
//! Zero-CVE Pure-Rust, `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`, zero unwrap/expect/panic.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::{EdbNode, NodeKind};

/// A single Network Gateway / Ingress / Zero-Trust security finding emitted by `network_gateway_zerotrust_security`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NetworkGatewayHit {
    pub rule_id: String,
    pub cwe_id: String,
    pub gateway_layer: String,
    pub title: String,
    pub severity: String,
}

impl NetworkGatewayHit {
    fn new(
        rule_id: &str,
        cwe_id: &str,
        gateway_layer: &str,
        title: &str,
        severity: &str,
    ) -> Self {
        Self {
            rule_id: rule_id.to_owned(),
            cwe_id: cwe_id.to_owned(),
            gateway_layer: gateway_layer.to_owned(),
            title: title.to_owned(),
            severity: severity.to_owned(),
        }
    }
}

/// Evaluates an EDB node against 10 NGINX/Envoy/Traefik/WAF/HSTS/DNS/mTLS/SSH/HTTP2 rules.
#[must_use]
pub fn evaluate_network_gateway_node(
    node: &EdbNode,
    lower: &str,
    compact_low: &str,
) -> Vec<NetworkGatewayHit> {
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

    // 1. NGINX `autoindex on;` Directory Listing or Alias Traversal (CWE-548 / CWE-22)
    if lower.contains("autoindex on;") || lower.contains("autoindex on") && !lower.contains("autoindex off") {
        hits.push(NetworkGatewayHit::new(
            "fdai-ql/net-nginx-autoindex-enabled",
            "CWE-548",
            "NGINX-Proxy",
            "NGINX enables autoindex on exposing directory listing to unauthenticated clients",
            "warning",
        ));
    }

    // 2. HTTP Request Smuggling Proxy Misconfig (`merge_slashes off` / `ignore_invalid_headers off`, CWE-444)
    if lower.contains("merge_slashes off") || lower.contains("ignore_invalid_headers off") {
        hits.push(NetworkGatewayHit::new(
            "fdai-ql/net-proxy-request-smuggling",
            "CWE-444",
            "Reverse-Proxy",
            "Proxy disables merge_slashes or ignore_invalid_headers enabling HTTP request smuggling",
            "error",
        ));
    }

    // 3. WAF Disabled or Detection-Only Mode (CWE-693)
    if compact_low.contains("waf_enabled=false")
        || compact_low.contains("waf_mode=\"detection\"")
        || compact_low.contains("waf_mode='detection'")
        || compact_low.contains("disable_waf_rules=true")
    {
        hits.push(NetworkGatewayHit::new(
            "fdai-ql/net-waf-disabled-or-detection",
            "CWE-693",
            "Edge-WAF",
            "WAF is disabled or set to Detection-only mode; enable Prevention mode",
            "warning",
        ));
    }

    // 4. HSTS Disabled or `max-age=0` (CWE-523)
    if compact_low.contains("hsts_enabled=false")
        || (lower.contains("strict-transport-security") && compact_low.contains("max-age=0"))
    {
        hits.push(NetworkGatewayHit::new(
            "fdai-ql/net-hsts-disabled",
            "CWE-523",
            "Transport-HSTS",
            "HTTP gateway disables HSTS or sets max-age=0 allowing SSL-stripping downgrade",
            "warning",
        ));
    }

    // 5. Wildcard `ALLOWED_HOSTS = ['*']` Host-Header Injection / DNS Rebinding (CWE-350)
    if compact_low.contains("allowed_hosts=[\"*\"]")
        || compact_low.contains("allowed_hosts=['*']")
        || compact_low.contains("check_host_header=false")
    {
        hits.push(NetworkGatewayHit::new(
            "fdai-ql/net-wildcard-allowed-hosts",
            "CWE-350",
            "Host-Validation",
            "Application accepts wildcard ALLOWED_HOSTS=['*'] enabling Host-header injection & DNS rebinding",
            "error",
        ));
    }

    // 6. mTLS Client Certificate Verification Bypassed (`optional_no_ca` / `NoClientCert`, CWE-295)
    if lower.contains("ssl_verify_client optional_no_ca")
        || compact_low.contains("client_auth:noclientcert")
        || compact_low.contains("clientauth:tls.noclientcert")
    {
        hits.push(NetworkGatewayHit::new(
            "fdai-ql/net-mtls-client-cert-bypass",
            "CWE-295",
            "ZeroTrust-mTLS",
            "mTLS listener uses optional_no_ca or NoClientCert bypassing peer certificate validation",
            "error",
        ));
    }

    // 7. Weak SSH Daemon Config (`PermitRootLogin yes` / `PermitEmptyPasswords yes`, CWE-287)
    if lower.contains("permitrootlogin yes")
        || lower.contains("permitemptypasswords yes")
        || lower.contains("passwordauthentication yes")
    {
        hits.push(NetworkGatewayHit::new(
            "fdai-ql/net-ssh-weak-daemon-config",
            "CWE-287",
            "SSH-Bastion",
            "SSH daemon permits root login, password auth, or empty passwords; enforce key-only non-root",
            "error",
        ));
    }

    // 8. Exposed Envoy / Traefik Insecure Admin Interface (CWE-306)
    if compact_low.contains("api.insecure:true")
        || compact_low.contains("--api.insecure=true")
        || (lower.contains("envoy") && lower.contains("admin") && lower.contains("0.0.0.0"))
    {
        hits.push(NetworkGatewayHit::new(
            "fdai-ql/net-gateway-admin-public",
            "CWE-306",
            "Ingress-Admin",
            "Traefik/Envoy admin API bound insecurely or exposed on 0.0.0.0 without authentication",
            "error",
        ));
    }

    // 9. Unrestricted DNS Zone Transfer / Disabled DNSSEC (CWE-200)
    if lower.contains("allow-transfer { any;") || lower.contains("dnssec-validation no") {
        hits.push(NetworkGatewayHit::new(
            "fdai-ql/net-dns-zone-transfer-or-no-dnssec",
            "CWE-200",
            "DNS-Security",
            "DNS server permits unrestricted AXFR zone transfer or disables DNSSEC validation",
            "error",
        ));
    }

    // 10. HTTP/2 Rapid Reset Unbounded Concurrent Streams (CVE-2023-44487, CWE-400)
    if compact_low.contains("max_concurrent_streams=0")
        || compact_low.contains("maxconcurrentstreams:0")
        || compact_low.contains("max_header_list_size=none")
    {
        hits.push(NetworkGatewayHit::new(
            "fdai-ql/net-http2-rapid-reset-unbounded",
            "CWE-400",
            "HTTP2-DoS",
            "HTTP/2 server disables max_concurrent_streams cap (vulnerable to CVE-2023-44487 Rapid Reset)",
            "warning",
        ));
    }

    hits
}

/// Returns the 6 Network Gateway & Zero-Trust Ingress domains covered by FDAI.
#[must_use]
pub fn network_gateway_coverage() -> &'static [&'static str] {
    &[
        "NGINX-PROXY-SMUGGLING",
        "WAF-HSTS-EDGE",
        "DNS-HOST-REBINDING",
        "MTLS-PEER-AUTH",
        "SSH-BASTION-HARDENING",
        "HTTP2-RAPID-RESET",
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_edb::{Language, SourceSpan, SymId};

    fn net_node() -> EdbNode {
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
    fn covers_all_10_network_gateway_rules_with_zero_fp_safe_twins() {
        assert_eq!(network_gateway_coverage().len(), 6);
        let cases = [
            ("cfg = 'autoindex on;'", "fdai-ql/net-nginx-autoindex-enabled"),
            ("cfg = 'merge_slashes off;'", "fdai-ql/net-proxy-request-smuggling"),
            ("gateway(waf_mode='Detection')", "fdai-ql/net-waf-disabled-or-detection"),
            ("header('Strict-Transport-Security', 'max-age=0')", "fdai-ql/net-hsts-disabled"),
            ("ALLOWED_HOSTS = ['*']", "fdai-ql/net-wildcard-allowed-hosts"),
            ("nginx = 'ssl_verify_client optional_no_ca;'", "fdai-ql/net-mtls-client-cert-bypass"),
            ("sshd = 'PermitRootLogin yes'", "fdai-ql/net-ssh-weak-daemon-config"),
            ("traefik('--api.insecure=true')", "fdai-ql/net-gateway-admin-public"),
            ("named = 'allow-transfer { any; };'", "fdai-ql/net-dns-zone-transfer-or-no-dnssec"),
            ("http2_server(max_concurrent_streams=0)", "fdai-ql/net-http2-rapid-reset-unbounded"),
        ];
        for (code, expected) in cases {
            let n = net_node();
            let low = code.to_ascii_lowercase();
            let compact = low.replace(' ', "");
            let hits = evaluate_network_gateway_node(&n, &low, &compact);
            assert!(
                hits.iter().any(|h| h.rule_id == expected),
                "expected {expected} for: {code}"
            );
        }

        let safe_twins = [
            "cfg = 'autoindex off;'",
            "gateway(waf_mode='Prevention')",
            "ALLOWED_HOSTS = ['console.example.com']",
            "sshd = 'PermitRootLogin no'",
            "http2_server(max_concurrent_streams=128)",
        ];
        for safe in safe_twins {
            let n = net_node();
            let low = safe.to_ascii_lowercase();
            let compact = low.replace(' ', "");
            let hits = evaluate_network_gateway_node(&n, &low, &compact);
            assert!(hits.is_empty(), "Safe-Twin produced FP for `{safe}`: {hits:?}");
        }
    }
}

