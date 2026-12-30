// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Fail-Closed Authorization Scope Gate and Zero-Credential Sandbox SSRF Guard.
//!
//! Guarantees that FDAI never actively probes or visually captures:
//! - Loopback, RFC1918 private networks, link-local / cloud IMDS (`169.254.169.254`),
//!   CGNAT (`100.64.0.0/10`), multicast, documentation, unspecified, or IPv4-mapped IPv6 variants;
//! - Non-HTTP(S) schemes (`file://`, `gopher://`, `ftp://`, `javascript:`) or credential-bearing URLs;
//! - Any host or public IP lacking verified ownership (Azure ARG match, DNS TXT verification,
//!   or explicit operator-approved scope allowlist).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use core::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use fdai_contracts::external_attack_surface::{
    AuthorizationScopeDecision, AuthorizationScopePolicy,
};

fn is_blocked_ipv4(ip: Ipv4Addr) -> Option<&'static str> {
    let [a, b, c, d] = ip.octets();
    if ip.is_unspecified() || a == 0 {
        return Some("unspecified_ipv4_blocked");
    }
    if ip.is_loopback() {
        return Some("loopback_ipv4_blocked");
    }
    if a == 169 && b == 254 {
        if c == 169 && d == 254 {
            return Some("cloud_imds_169_254_169_254_blocked");
        }
        return Some("link_local_ipv4_blocked");
    }
    if ip.is_private() {
        return Some("rfc1918_private_ipv4_blocked");
    }
    if a == 100 && (64..=127).contains(&b) {
        return Some("cgnat_100_64_ipv4_blocked");
    }
    // Azure WireServer / host fabric metadata & DNS endpoint (`168.63.129.16`).
    if a == 168 && b == 63 && c == 129 && d == 16 {
        return Some("azure_wireserver_168_63_129_16_blocked");
    }
    // IETF protocol assignments (`192.0.0.0/24`) and RFC 2544 benchmarking (`198.18.0.0/15`).
    if (a == 192 && b == 0 && c == 0) || (a == 198 && (b == 18 || b == 19)) {
        return Some("ietf_special_purpose_ipv4_blocked");
    }
    if ip.is_multicast() || ip.is_broadcast() {
        return Some("multicast_or_broadcast_ipv4_blocked");
    }
    if a >= 240 {
        return Some("reserved_ipv4_blocked");
    }
    None
}

fn is_blocked_ipv6(ip: Ipv6Addr) -> Option<&'static str> {
    if let Some(mapped) = ip.to_ipv4_mapped() {
        return is_blocked_ipv4(mapped);
    }
    let segs = ip.segments();
    // Deprecated IPv4-compatible IPv6 `::a.b.c.d` (e.g., `::169.254.169.254`, `::127.0.0.1`).
    if segs[0..6] == [0, 0, 0, 0, 0, 0] && (segs[6] != 0 || segs[7] > 1) {
        let embedded = Ipv4Addr::new(
            (segs[6] >> 8) as u8,
            (segs[6] & 0xff) as u8,
            (segs[7] >> 8) as u8,
            (segs[7] & 0xff) as u8,
        );
        if let Some(reason) = is_blocked_ipv4(embedded) {
            return Some(reason);
        }
    }
    // NAT64 well-known (`64:ff9b::/96`) and local-use (`64:ff9b:1::/48`) prefixes embed IPv4.
    if segs[0] == 0x0064 && segs[1] == 0xff9b && ((segs[2..6] == [0, 0, 0, 0]) || segs[2] == 1) {
        let embedded = Ipv4Addr::new(
            (segs[6] >> 8) as u8,
            (segs[6] & 0xff) as u8,
            (segs[7] >> 8) as u8,
            (segs[7] & 0xff) as u8,
        );
        if let Some(reason) = is_blocked_ipv4(embedded) {
            return Some(reason);
        }
    }
    // 6to4 (`2002::/16`) embeds IPv4 in segments[1..3].
    if segs[0] == 0x2002 {
        let embedded = Ipv4Addr::new(
            (segs[1] >> 8) as u8,
            (segs[1] & 0xff) as u8,
            (segs[2] >> 8) as u8,
            (segs[2] & 0xff) as u8,
        );
        if let Some(reason) = is_blocked_ipv4(embedded) {
            return Some(reason);
        }
    }
    // Teredo (`2001:0000::/32`) and IPv6 documentation (`2001:db8::/32`).
    if segs[0] == 0x2001 && (segs[1] == 0x0000 || segs[1] == 0x0db8) {
        return Some("special_purpose_ipv6_blocked");
    }
    if ip.is_unspecified() {
        return Some("unspecified_ipv6_blocked");
    }
    if ip.is_loopback() {
        return Some("loopback_ipv6_blocked");
    }
    if ip.is_multicast() {
        return Some("multicast_ipv6_blocked");
    }
    let segs = ip.segments();
    if (segs[0] & 0xffc0) == 0xfe80 {
        return Some("link_local_ipv6_blocked");
    }
    if (segs[0] & 0xfe00) == 0xfc00 {
        return Some("unique_local_ipv6_blocked");
    }
    None
}

/// Returns `Some(reason)` when an IP address belongs to IMDS, loopback, private, link-local,
/// CGNAT, multicast, reserved, or IPv4-mapped internal space.
#[must_use]
pub fn is_blocked_internal_or_special_ip(raw: &str) -> Option<&'static str> {
    let trimmed = raw.trim().trim_matches(|c| c == '[' || c == ']');
    if trimmed.is_empty() {
        return None;
    }
    let ip: IpAddr = trimmed.parse().ok()?;
    match ip {
        IpAddr::V4(v4) => is_blocked_ipv4(v4),
        IpAddr::V6(v6) => is_blocked_ipv6(v6),
    }
}

/// Validates a normalized hostname label (blocks control chars, whitespace, path/query smuggling).
#[must_use]
pub fn is_valid_host_label(host: &str) -> bool {
    let h = host.trim().trim_end_matches('.');
    if h.is_empty() || h.len() > 253 {
        return false;
    }
    if h.parse::<IpAddr>().is_ok() {
        return true;
    }
    if !h.contains('.') {
        return false;
    }
    h.split('.').all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    })
}

fn normalize_domain(raw: &str) -> String {
    raw.trim()
        .trim_end_matches('.')
        .trim_start_matches("*.")
        .to_ascii_lowercase()
}

fn host_matches_domain(host: &str, domain: &str) -> bool {
    let h = normalize_domain(host);
    let d = normalize_domain(domain);
    if h.is_empty() || d.is_empty() {
        return false;
    }
    if h == d {
        return true;
    }
    h.strip_suffix(&d)
        .is_some_and(|prefix| prefix.ends_with('.'))
}

fn ip_matches_cidr_or_exact(ip: IpAddr, rule: &str) -> bool {
    let trimmed = rule.trim();
    if trimmed.is_empty() {
        return false;
    }
    if let Ok(exact) = trimmed.parse::<IpAddr>() {
        return ip == exact;
    }
    let Some((net_raw, prefix_raw)) = trimmed.split_once('/') else {
        return false;
    };
    let Ok(prefix_len) = prefix_raw.trim().parse::<u32>() else {
        return false;
    };
    match (ip, net_raw.trim().parse::<IpAddr>().ok()) {
        (IpAddr::V4(v4), Some(IpAddr::V4(net))) if prefix_len <= 32 => {
            let mask = if prefix_len == 0 {
                0_u32
            } else {
                u32::MAX << (32 - prefix_len)
            };
            (u32::from(v4) & mask) == (u32::from(net) & mask)
        }
        (IpAddr::V6(v6), Some(IpAddr::V6(net))) if prefix_len <= 128 => {
            let mask = if prefix_len == 0 {
                0_u128
            } else {
                u128::MAX << (128 - prefix_len)
            };
            (u128::from(v6) & mask) == (u128::from(net) & mask)
        }
        _ => false,
    }
}

/// Fail-Closed Authorization Scope Gate for active external probing and visual capture.
#[must_use]
pub fn validate_authorization_scope(
    host: &str,
    ip: &str,
    policy: &AuthorizationScopePolicy,
) -> AuthorizationScopeDecision {
    let h = host.trim().trim_end_matches('.').to_ascii_lowercase();
    let ip_s = ip.trim().trim_matches(|c| c == '[' || c == ']');

    if h.is_empty() && ip_s.is_empty() {
        return AuthorizationScopeDecision::DeniedInvalidTarget {
            reason: String::from("both host and ip are empty"),
        };
    }

    if h == "localhost"
        || h.ends_with(".localhost")
        || h.ends_with(".local")
        || h.ends_with(".internal")
        || h.ends_with(".svc.cluster.local")
        || h.ends_with(".cluster.local")
        || h == "metadata"
        || h == "instance-data"
        || h == "metadata.google.internal"
        || h == "metadata.azure.internal"
    {
        return AuthorizationScopeDecision::DeniedBlockedAddress {
            reason: format!("internal_or_metadata_hostname_blocked:{h}"),
        };
    }

    if !h.is_empty() {
        if let Some(reason) = is_blocked_internal_or_special_ip(&h) {
            return AuthorizationScopeDecision::DeniedBlockedAddress {
                reason: String::from(reason),
            };
        }
        if !is_valid_host_label(&h) {
            return AuthorizationScopeDecision::DeniedInvalidTarget {
                reason: format!("invalid_host_label:{h}"),
            };
        }
    }

    if !ip_s.is_empty() {
        if let Some(reason) = is_blocked_internal_or_special_ip(ip_s) {
            return AuthorizationScopeDecision::DeniedBlockedAddress {
                reason: String::from(reason),
            };
        }
        if ip_s.parse::<IpAddr>().is_err() {
            return AuthorizationScopeDecision::DeniedInvalidTarget {
                reason: format!("invalid_ip_address:{ip_s}"),
            };
        }
    }

    if !ip_s.is_empty()
        && policy
            .azure_arg_public_ips
            .iter()
            .any(|p| p.trim().eq_ignore_ascii_case(ip_s))
    {
        return AuthorizationScopeDecision::Allowed {
            ownership_basis: String::from("azure_arg_public_ip"),
        };
    }
    if !h.is_empty()
        && policy
            .azure_arg_fqdns
            .iter()
            .any(|f| host_matches_domain(&h, f))
    {
        return AuthorizationScopeDecision::Allowed {
            ownership_basis: String::from("azure_arg_fqdn"),
        };
    }
    if !h.is_empty()
        && policy
            .dns_txt_verified_domains
            .iter()
            .any(|d| host_matches_domain(&h, d))
    {
        return AuthorizationScopeDecision::Allowed {
            ownership_basis: String::from("dns_txt_verified_domain"),
        };
    }
    if !h.is_empty()
        && policy
            .verified_domains
            .iter()
            .any(|d| host_matches_domain(&h, d))
    {
        return AuthorizationScopeDecision::Allowed {
            ownership_basis: String::from("verified_domain_registry"),
        };
    }
    if let Ok(parsed_ip) = ip_s.parse::<IpAddr>() {
        if policy
            .explicit_approved_cidrs_or_ips
            .iter()
            .any(|rule| ip_matches_cidr_or_exact(parsed_ip, rule))
        {
            return AuthorizationScopeDecision::Allowed {
                ownership_basis: String::from("explicit_approved_cidr"),
            };
        }
    }

    if !policy.verified_domains.is_empty()
        || !policy.dns_txt_verified_domains.is_empty()
        || !policy.azure_arg_public_ips.is_empty()
        || !policy.azure_arg_fqdns.is_empty()
        || !policy.explicit_approved_cidrs_or_ips.is_empty()
    {
        AuthorizationScopeDecision::DeniedThirdPartyHost {
            reason: String::from("target does not match verified customer ownership scope"),
        }
    } else {
        AuthorizationScopeDecision::DeniedUnverifiedOwnership {
            reason: String::from("authorization scope policy is empty (fail-closed)"),
        }
    }
}

/// Validates a full URL destined for the Zero-Credential Headless Chromium sandbox worker.
/// Blocks non-HTTP(S) schemes, embedded credentials, IMDS/loopback/RFC1918 targets, and out-of-scope hosts.
#[must_use]
pub fn validate_sandbox_probe_url(
    url: &str,
    resolved_ip: &str,
    policy: &AuthorizationScopePolicy,
) -> AuthorizationScopeDecision {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.len() > 2_048 {
        return AuthorizationScopeDecision::DeniedInvalidTarget {
            reason: String::from("url_empty_or_too_long"),
        };
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) || trimmed.contains('\\') {
        return AuthorizationScopeDecision::DeniedInvalidTarget {
            reason: String::from("url_contains_control_whitespace_or_backslash"),
        };
    }
    let lower_scheme_prefix: String = trimmed.chars().take(8).collect::<String>().to_ascii_lowercase();
    let rest = if lower_scheme_prefix.starts_with("https://") {
        &trimmed[8..]
    } else if lower_scheme_prefix.starts_with("http://") {
        &trimmed[7..]
    } else {
        return AuthorizationScopeDecision::DeniedBlockedAddress {
            reason: String::from("non_http_scheme_blocked"),
        };
    };
    // Fail-Closed DNS-rebinding guard: headless sandbox probes MUST supply a pre-resolved IP.
    let resolved_clean = resolved_ip.trim();
    if resolved_clean.is_empty() {
        return AuthorizationScopeDecision::DeniedUnverifiedOwnership {
            reason: String::from("resolved_ip_required_for_sandbox_probe"),
        };
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() {
        return AuthorizationScopeDecision::DeniedInvalidTarget {
            reason: String::from("url_missing_authority"),
        };
    }
    if authority.contains('@') || authority.contains('%') {
        return AuthorizationScopeDecision::DeniedBlockedAddress {
            reason: String::from("embedded_url_credentials_or_percent_smuggling_blocked"),
        };
    }
    let host = if let Some(after_bracket) = authority.strip_prefix('[') {
        after_bracket.split(']').next().unwrap_or("")
    } else {
        authority.split(':').next().unwrap_or("")
    };
    if host.trim().is_empty() {
        return AuthorizationScopeDecision::DeniedInvalidTarget {
            reason: String::from("url_missing_host"),
        };
    }
    validate_authorization_scope(host, resolved_clean, policy)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_policy() -> AuthorizationScopePolicy {
        AuthorizationScopePolicy {
            verified_domains: vec![String::from("contoso.example")],
            dns_txt_verified_domains: vec![String::from("corp.example")],
            azure_arg_public_ips: vec![String::from("203.0.113.42")],
            azure_arg_fqdns: vec![String::from("app.azurewebsites.net")],
            explicit_approved_cidrs_or_ips: vec![String::from("198.51.100.0/24")],
            max_requests_per_domain_per_min: 30,
        }
    }

    #[test]
    fn scope_gate_fails_closed_on_imds_rfc1918_ipv4_mapped_and_third_party() {
        let policy = sample_policy();
        assert!(!validate_sandbox_probe_url("http://169.254.169.254/metadata/instance", "169.254.169.254", &policy).is_allowed());
        assert!(!validate_sandbox_probe_url("http://[::ffff:169.254.169.254]/", "::ffff:169.254.169.254", &policy).is_allowed());
        assert!(!validate_sandbox_probe_url("http://127.0.0.1:8080/admin", "127.0.0.1", &policy).is_allowed());
        assert!(!validate_sandbox_probe_url("http://10.0.0.5/", "10.0.0.5", &policy).is_allowed());
        assert!(!validate_sandbox_probe_url("file:///etc/passwd", "", &policy).is_allowed());
        assert!(!validate_sandbox_probe_url("https://user:pass@vpn.contoso.example/", "203.0.113.42", &policy).is_allowed());
        assert!(!validate_sandbox_probe_url("https://thirdparty.invalid/login", "192.0.2.99", &policy).is_allowed());
        assert!(!validate_authorization_scope("vpn.contoso.example", "203.0.113.42", &AuthorizationScopePolicy::default()).is_allowed());
    }

    #[test]
    fn scope_gate_allows_verified_domain_arg_ip_and_cidr_targets() {
        let policy = sample_policy();
        assert!(validate_sandbox_probe_url("https://vpn.contoso.example/remote/login", "203.0.113.42", &policy).is_allowed());
        assert!(validate_sandbox_probe_url("https://portal.corp.example/signin", "198.51.100.77", &policy).is_allowed());
        assert!(!validate_sandbox_probe_url("https://vpn.contoso.example/login", "169.254.169.254", &policy).is_allowed());
        // Hardening regression checks: empty resolved_ip, NAT64 embedded IMDS, and backslash smuggling MUST fail closed.
        assert!(!validate_sandbox_probe_url("https://vpn.contoso.example/login", "", &policy).is_allowed());
        assert!(!validate_sandbox_probe_url("https://vpn.contoso.example/login", "64:ff9b::169.254.169.254", &policy).is_allowed());
        assert!(!validate_sandbox_probe_url("https://169.254.169.254\\@vpn.contoso.example/", "203.0.113.42", &policy).is_allowed());
        assert!(validate_sandbox_probe_url("HTTPS://vpn.contoso.example/login", "203.0.113.42", &policy).is_allowed());

        // Round 4 SSRF hardening: Azure WireServer, IPv4-compat/6to4/Teredo IPv6, empty host, percent smuggling.
        assert!(!validate_sandbox_probe_url("http://168.63.129.16/machine/?comp=goalstate", "168.63.129.16", &policy).is_allowed());
        assert!(!validate_sandbox_probe_url("https://vpn.contoso.example/", "::169.254.169.254", &policy).is_allowed());
        assert!(!validate_sandbox_probe_url("https://vpn.contoso.example/", "2002:a9fe:a9fe::1", &policy).is_allowed());
        assert!(!validate_sandbox_probe_url("https://vpn.contoso.example/", "2001:0000:4136:e378::1", &policy).is_allowed());
        assert!(!validate_sandbox_probe_url("https://:443/login", "203.0.113.42", &policy).is_allowed());
        assert!(!validate_sandbox_probe_url("https://vpn.contoso.example%2f@169.254.169.254/", "203.0.113.42", &policy).is_allowed());
        assert!(!validate_sandbox_probe_url("http://metadata.azure.internal/", "203.0.113.42", &policy).is_allowed());
    }
}
