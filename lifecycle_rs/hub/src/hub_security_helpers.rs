//! Hardened security, crypto, SSRF, RFC3339, RBAC, and atomic-file helpers for Lifecycle Hub.

use crate::hub_state::{canonical_json_bytes, sha256_hex, HubError, LifecycleHubState};
use fdai_http_runtime::axum::body::Body;
use fdai_http_runtime::axum::http::header::{self, HeaderName};
use fdai_http_runtime::axum::http::{HeaderMap, Method, StatusCode, Uri};
use fdai_http_runtime::axum::response::Response;
use fdai_http_runtime::base64::engine::general_purpose::{STANDARD as B64, URL_SAFE_NO_PAD as B64URL};
use fdai_http_runtime::base64::Engine as _;
use fdai_http_runtime::ring::rand::{SecureRandom as _, SystemRandom};
use fdai_http_runtime::{HubRemotePolicy, OperatorPrincipalKind, OperatorRole, VerifiedHubPrincipal};
use serde_json::{Map, Value};
use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::{Path, PathBuf};

const MAX_CARRIER_DECODED_BYTES: usize = 64 * 1024;

pub(crate) fn random_hex_16() -> Result<String, &'static str> {
    let rng = SystemRandom::new();
    let mut buf = [0_u8; 16];
    rng.fill(&mut buf).map_err(|_| "csprng_unavailable")?;
    let mut out = String::with_capacity(32);
    for b in buf {
        out.push_str(&format!("{b:02x}"));
    }
    Ok(out)
}

pub fn create_secure_temp_dir(prefix: &str) -> Result<PathBuf, &'static str> {
    let rand = random_hex_16()?;
    let dir = std::env::temp_dir().join(format!("{prefix}-{}-{rand}", std::process::id()));
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        builder.mode(0o700);
    }
    builder.create(&dir).map_err(|_| "temp_dir_create_failed")?;
    Ok(dir)
}

pub(crate) fn write_file_atomic_0600(
    target: &Path,
    bytes: &[u8],
    create_only: bool,
) -> Result<(), String> {
    if let Some(parent) = target.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("create_dir_all failed: {e}"))?;
        }
    }
    if create_only {
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            opts.mode(0o600);
        }
        let mut file = opts
            .open(target)
            .map_err(|e| format!("create_new 0600 failed: {e}"))?;
        file.write_all(bytes)
            .map_err(|e| format!("write failed: {e}"))?;
        file.sync_all()
            .map_err(|e| format!("sync_all failed: {e}"))?;
        return Ok(());
    }

    let rand = random_hex_16().map_err(String::from)?;
    let file_name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("hub-state");
    let tmp = target.with_file_name(format!(".{file_name}.tmp.{rand}"));
    let write_res = (|| -> Result<(), String> {
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            opts.mode(0o600);
        }
        let mut file = opts
            .open(&tmp)
            .map_err(|e| format!("temp open 0600 failed: {e}"))?;
        file.write_all(bytes)
            .map_err(|e| format!("temp write failed: {e}"))?;
        file.sync_all()
            .map_err(|e| format!("temp sync_all failed: {e}"))?;
        fs::rename(&tmp, target).map_err(|e| format!("atomic rename failed: {e}"))?;
        Ok(())
    })();
    if write_res.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    write_res
}

fn is_leap_year(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

fn days_in_month(year: i64, month: u32) -> Option<u32> {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => Some(31),
        4 | 6 | 9 | 11 => Some(30),
        2 => Some(if is_leap_year(year) { 29 } else { 28 }),
        _ => None,
    }
}

fn parse_exact_digits(s: &str, len: usize) -> Option<u32> {
    if s.len() != len || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse::<u32>().ok()
}

/// Strict bounds-checked RFC3339 timestamp parser returning Unix epoch seconds (`>= 0`).
/// Rejects invalid calendar dates, out-of-range times/offsets, pre-1970 timestamps, and malformed syntax
/// without any unchecked arithmetic or panics.
#[must_use]
pub fn parse_rfc3339_strict(raw: &str) -> Option<u64> {
    let s = raw.trim();
    if s.len() < 20 || s.len() > 64 || !s.is_ascii() {
        return None;
    }
    let bytes = s.as_bytes();
    if bytes[4] != b'-'
        || bytes[7] != b'-'
        || !(bytes[10] == b'T' || bytes[10] == b't')
        || bytes[13] != b':'
        || bytes[16] != b':'
    {
        return None;
    }
    let year = i64::from(parse_exact_digits(&s[0..4], 4)?);
    if !(1970..=9999).contains(&year) {
        return None;
    }
    let month = parse_exact_digits(&s[5..7], 2)?;
    let max_day = days_in_month(year, month)?;
    let day = parse_exact_digits(&s[8..10], 2)?;
    if day == 0 || day > max_day {
        return None;
    }
    let hour = parse_exact_digits(&s[11..13], 2)?;
    let minute = parse_exact_digits(&s[14..16], 2)?;
    let second = parse_exact_digits(&s[17..19], 2)?;
    if hour > 23 || minute > 59 || second > 59 {
        return None;
    }

    let mut rest = &s[19..];
    if let Some(after_dot) = rest.strip_prefix('.') {
        let frac_len = after_dot
            .bytes()
            .take_while(|b| b.is_ascii_digit())
            .count();
        if frac_len == 0 || frac_len > 9 {
            return None;
        }
        rest = &after_dot[frac_len..];
    }

    let offset_secs: i64 = if rest == "Z" || rest == "z" {
        0
    } else if rest.len() == 6 && (rest.starts_with('+') || rest.starts_with('-')) {
        if rest.as_bytes()[3] != b':' {
            return None;
        }
        let sign: i64 = if rest.starts_with('+') { 1 } else { -1 };
        let oh = i64::from(parse_exact_digits(&rest[1..3], 2)?);
        let om = i64::from(parse_exact_digits(&rest[4..6], 2)?);
        if oh > 23 || om > 59 {
            return None;
        }
        sign.checked_mul(oh.checked_mul(3600)?.checked_add(om.checked_mul(60)?)?)?
    } else {
        return None;
    };

    // Howard Hinnant's civil-from-days inverse using checked i64 arithmetic.
    let y = if month <= 2 { year.checked_sub(1)? } else { year };
    let era = y.div_euclid(400);
    let yoe = y.checked_sub(era.checked_mul(400)?)?;
    let m_i64 = i64::from(month);
    let mp = if month > 2 { m_i64 - 3 } else { m_i64 + 9 };
    let doy = (153_i64.checked_mul(mp)?.checked_add(2)?) / 5 + i64::from(day) - 1;
    let doe = yoe
        .checked_mul(365)?
        .checked_add(yoe / 4)?
        .checked_sub(yoe / 100)?
        .checked_add(doy)?;
    let days = era
        .checked_mul(146_097)?
        .checked_add(doe)?
        .checked_sub(719_468)?;
    let local_secs = days
        .checked_mul(86_400)?
        .checked_add(i64::from(hour) * 3600)?
        .checked_add(i64::from(minute) * 60)?
        .checked_add(i64::from(second))?;
    let utc_secs = local_secs.checked_sub(offset_secs)?;
    u64::try_from(utc_secs).ok()
}

pub(crate) fn validate_console_url(raw: &str) -> Result<(), HubError> {
    if raw.is_empty()
        || raw.len() > 256
        || raw.bytes().any(|b| b <= 0x20 || b == 0x7f)
        || raw.contains('@')
    {
        return Err(HubError::unprocessable("console_url_invalid"));
    }
    let uri: Uri = raw
        .parse()
        .map_err(|_| HubError::unprocessable("console_url_invalid"))?;
    let scheme = uri
        .scheme_str()
        .ok_or_else(|| HubError::unprocessable("console_url_invalid"))?;
    let host = uri
        .host()
        .ok_or_else(|| HubError::unprocessable("console_url_invalid"))?;
    let host_clean = host.trim_start_matches('[').trim_end_matches(']').to_ascii_lowercase();
    if host_clean.is_empty() {
        return Err(HubError::unprocessable("console_url_invalid"));
    }
    match scheme {
        "https" => Ok(()),
        "http" => {
            let is_loopback = host_clean == "localhost"
                || host_clean == "127.0.0.1"
                || host_clean == "::1"
                || host_clean.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback());
            if is_loopback {
                Ok(())
            } else {
                Err(HubError::unprocessable("console_url_invalid"))
            }
        }
        _ => Err(HubError::unprocessable("console_url_invalid")),
    }
}

pub(crate) fn validate_carrier_b64(raw: &str) -> Result<Vec<u8>, HubError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > (MAX_CARRIER_DECODED_BYTES * 4 / 3 + 16) {
        return Err(HubError::unprocessable("entitlement_carrier_invalid"));
    }
    if trimmed.bytes().any(|b| b <= 0x20 || b == 0x7f) {
        return Err(HubError::unprocessable("entitlement_carrier_invalid"));
    }
    let decoded = B64
        .decode(trimmed)
        .or_else(|_| B64URL.decode(trimmed))
        .map_err(|_| HubError::unprocessable("entitlement_carrier_invalid"))?;
    if decoded.is_empty() || decoded.len() > MAX_CARRIER_DECODED_BYTES {
        return Err(HubError::unprocessable("entitlement_carrier_invalid"));
    }
    Ok(decoded)
}

fn is_ipv4_public_routable(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    let is_cgnat = o[0] == 100 && (o[1] & 0b1100_0000) == 64;
    let is_benchmark = o[0] == 198 && (o[1] == 18 || o[1] == 19);
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_documentation()
        || ip.is_unspecified()
        || ip.is_multicast()
        || o[0] == 0
        || is_cgnat
        || is_benchmark)
}

fn is_ipv6_public_routable(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_ipv4_public_routable(v4);
    }
    let segs = ip.segments();
    let is_unique_local = (segs[0] & 0xfe00) == 0xfc00;
    let is_link_local = (segs[0] & 0xffc0) == 0xfe80;
    let is_doc = segs[0] == 0x2001 && segs[1] == 0x0db8;
    !(ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || is_unique_local
        || is_link_local
        || is_doc)
}

#[must_use]
pub fn is_ip_public_routable(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_ipv4_public_routable(v4),
        IpAddr::V6(v6) => is_ipv6_public_routable(v6),
    }
}

pub(crate) fn validate_https_host_not_private_literal(host: &str) -> Result<(), HubError> {
    let clean = host.trim().trim_start_matches('[').trim_end_matches(']').to_ascii_lowercase();
    if clean.is_empty() || clean == "localhost" || clean.ends_with(".localhost") || clean.ends_with(".internal") {
        return Err(HubError::unprocessable("release_hub_ssrf_blocked"));
    }
    if let Ok(ip) = clean.parse::<IpAddr>() {
        if !is_ip_public_routable(ip) {
            return Err(HubError::unprocessable("release_hub_ssrf_blocked"));
        }
    }
    Ok(())
}

pub(crate) async fn validate_outbound_url_ssrf(url: &str) -> Result<(), HubError> {
    let uri: Uri = url
        .parse()
        .map_err(|_| HubError::unprocessable("release_hub_endpoint_invalid"))?;
    let scheme = uri
        .scheme_str()
        .ok_or_else(|| HubError::unprocessable("release_hub_endpoint_invalid"))?;
    let host = uri
        .host()
        .ok_or_else(|| HubError::unprocessable("release_hub_endpoint_invalid"))?;
    let host_clean = host.trim_start_matches('[').trim_end_matches(']').to_ascii_lowercase();
    if scheme == "http" {
        let is_loopback = host_clean == "localhost"
            || host_clean == "127.0.0.1"
            || host_clean == "::1"
            || host_clean.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback());
        return if is_loopback {
            Ok(())
        } else {
            Err(HubError::unprocessable("release_hub_ssrf_blocked"))
        };
    }
    if scheme != "https" {
        return Err(HubError::unprocessable("release_hub_endpoint_invalid"));
    }
    if std::env::var("FDAI_ALLOW_PRIVATE_RELEASE_HUB_HTTPS")
        .ok()
        .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
    {
        return Ok(());
    }
    validate_https_host_not_private_literal(&host_clean)?;
    let port = uri.port_u16().unwrap_or(443);
    let lookup_target = format!("{host_clean}:{port}");
    let addrs = tokio::time::timeout(
        std::time::Duration::from_secs(3),
        tokio::net::lookup_host(lookup_target.as_str()),
    )
    .await
    .map_err(|_| HubError::unavailable("release_hub_timeout"))?
    .map_err(|_| HubError::unavailable("release_hub_unreachable"))?;
    let mut saw_any = false;
    for addr in addrs {
        saw_any = true;
        if !is_ip_public_routable(addr.ip()) {
            return Err(HubError::unprocessable("release_hub_ssrf_blocked"));
        }
    }
    if !saw_any {
        return Err(HubError::unavailable("release_hub_unreachable"));
    }
    Ok(())
}

fn origin_of_url(raw: &str) -> Option<String> {
    let uri: Uri = raw.trim().parse().ok()?;
    let scheme = uri.scheme_str()?.to_ascii_lowercase();
    let host = uri.host()?.to_ascii_lowercase();
    let default_port = if scheme == "https" { 443 } else { 80 };
    match uri.port_u16() {
        Some(p) if p != default_port => Some(format!("{scheme}://{host}:{p}")),
        _ => Some(format!("{scheme}://{host}")),
    }
}

/// Only attach `FDAI_RELEASE_HUB_BEARER_TOKEN` when the target URL's HTTPS origin matches the
/// configured trusted Release Hub origin (never to arbitrary user-entered endpoints or plain HTTP).
#[must_use]
pub fn should_attach_release_hub_bearer(target_url: &str) -> bool {
    let Some(target_origin) = origin_of_url(target_url) else {
        return false;
    };
    if !target_origin.starts_with("https://") {
        return false;
    }
    for env_key in ["FDAI_RELEASE_HUB_ENDPOINT", "FDAI_RELEASE_HUB_URL"] {
        if let Ok(raw) = std::env::var(env_key) {
            if let Some(trusted_origin) = origin_of_url(&raw) {
                if trusted_origin.starts_with("https://") && trusted_origin == target_origin {
                    return true;
                }
            }
        }
    }
    false
}

pub(crate) fn check_mutation_origin_with_policy(
    headers: &HeaderMap,
    policy: &HubRemotePolicy,
) -> Result<(), HubError> {
    let Some(origin_raw) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) else {
        return Ok(());
    };
    let origin = origin_raw.trim().trim_end_matches('/');
    if policy.is_remote_mode() {
        let Some(ref ro) = policy.remote_origin else {
            return Err(HubError::new(403, "untrusted_origin"));
        };
        let ro_clean = ro.trim().trim_end_matches('/');
        if !ro_clean.starts_with("https://") || origin != ro_clean {
            return Err(HubError::new(403, "untrusted_origin"));
        }
        return Ok(());
    }
    let host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .trim();
    if host.is_empty() {
        return Err(HubError::new(403, "untrusted_origin"));
    }
    if origin == format!("http://{host}") || origin == format!("https://{host}") {
        Ok(())
    } else {
        Err(HubError::new(403, "untrusted_origin"))
    }
}

fn is_high_privilege_admin_route(path: &str) -> bool {
    path == "/v1/catalog/trust/approve"
        || path == "/v1/catalog/import"
        || path == "/v1/catalog/updates/apply"
        || path == "/v1/bundle-imports"
        || path == "/v1/release-hub/connection"
        || path.ends_with("/enrollment/approve")
        || path.ends_with("/enrollment/reject")
        || path.ends_with("/entitlement-handoff")
        || path.ends_with("/edition-upgrade")
        || path.ends_with("/approve-edition-upgrade")
        || path.ends_with("/approve-upgrade")
        || path.ends_with("/confirmations/decision")
}

pub(crate) fn enforce_route_rbac(
    method: &Method,
    path: &str,
    principal: &VerifiedHubPrincipal,
    policy: &HubRemotePolicy,
) -> Result<(), &'static str> {
    if principal.principal_kind != OperatorPrincipalKind::Human {
        return Ok(());
    }
    if matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS) {
        return Ok(());
    }
    let min_role = if is_high_privilege_admin_route(path) {
        OperatorRole::Approver
    } else {
        OperatorRole::Contributor
    };
    if !principal.rbac_roles.is_empty() {
        let highest = principal
            .rbac_roles
            .iter()
            .map(|r| r.rank())
            .max()
            .unwrap_or(-1);
        if highest < min_role.rank() {
            return Err("insufficient_operator_role");
        }
        return Ok(());
    }
    // Reject tokens that only declare read-only custom viewer app roles (even if operator_scope matched).
    if !principal.app_roles.is_empty()
        && principal.app_roles.iter().all(|r| {
            let low = r.to_ascii_lowercase();
            low.contains("reader") || low.contains("viewer") || low.ends_with(".read")
        })
    {
        return Err("insufficient_operator_role");
    }
    // If neither RBAC roles nor operator_ids allowlisted the principal for high-privilege admin routes,
    // require explicit operator_scope or operator_ids (already checked by enforce_hub_remote_auth_principal).
    let principal_low = principal.subject_id.to_ascii_lowercase();
    let name_low = principal.username.as_deref().unwrap_or("").to_ascii_lowercase();
    let id_allowed = !policy.operator_ids.is_empty()
        && (policy.operator_ids.contains(&principal_low)
            || (!name_low.is_empty() && policy.operator_ids.contains(&name_low)));
    if is_high_privilege_admin_route(path) && !id_allowed && policy.operator_scope.is_none() {
        return Err("insufficient_operator_role");
    }
    Ok(())
}

pub(crate) fn remote_setup_notice_response() -> Response {
    const HTML: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">\
<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
<title>FDAI Lifecycle Hub — Local Setup Required</title>\
<style>body{font-family:system-ui,-apple-system,sans-serif;max-width:680px;margin:48px auto;padding:0 20px;line-height:1.5;color:#111827}\
code,pre{background:#f3f4f6;padding:2px 6px;border-radius:4px;font-family:ui-monospace,monospace}\
pre{padding:12px 14px;overflow:auto}.card{border:1px solid #e5e7eb;border-radius:10px;padding:24px}</style>\
</head><body><div class=\"card\"><h1>Azure Setup Wizard Runs Locally</h1>\
<p>This Lifecycle Hub is running in <strong>remote mode</strong>. For security, the interactive Azure bootstrap wizard is disabled on remote servers and must be executed from a local operator workstation with Azure CLI.</p>\
<pre>fdai-hub start</pre>\
<p>To manage already-deployed installations, return to the <a href=\"/\">Lifecycle Hub Console</a>.</p>\
</div></body></html>";
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-store")
        .header(HeaderName::from_static("x-content-type-options"), "nosniff")
        .header(HeaderName::from_static("x-frame-options"), "DENY")
        .header(HeaderName::from_static("referrer-policy"), "no-referrer")
        .header(
            HeaderName::from_static("content-security-policy"),
            "default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; frame-ancestors 'none'",
        )
        .body(Body::from(HTML))
        .unwrap_or_else(|_| Response::new(Body::empty()))
}

pub(crate) fn resolve_request_actor(
    st: &LifecycleHubState,
    principal: Option<&VerifiedHubPrincipal>,
) -> String {
    if let Some(p) = principal {
        if let Some(ref uname) = p.username {
            if !uname.trim().is_empty() {
                return uname.clone();
            }
        }
        if !p.subject_id.trim().is_empty() {
            return p.subject_id.clone();
        }
    }
    if st.remote_policy.is_remote_mode() {
        return String::from("authenticated-remote-operator");
    }
    st.current_actor()
}

/// Server-side cryptographic verification for offline air-gapped bundle imports (P0-05).
/// Never trusts client-supplied `signature_verified` / `checksums_verified` booleans.
pub(crate) fn verify_offline_bundle_payload(
    trusted_pk: Option<&str>,
    body: &Map<String, Value>,
    bundle_id: &str,
) -> Result<(String, u64), HubError> {
    let Some(pk) = trusted_pk.map(str::trim).filter(|s| !s.is_empty()) else {
        return Err(HubError::conflict("catalog_trust_not_configured"));
    };
    let sig_b64 = body
        .get("signature")
        .or_else(|| body.get("manifest_signature"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| HubError::unprocessable("bundle_signature_required"))?;

    let (manifest_bytes, manifest_doc): (Vec<u8>, Value) = if let Some(raw_str) = body
        .get("manifest_raw")
        .or_else(|| body.get("signed_payload"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        let raw_bytes = if raw_str.trim_start().starts_with('{') {
            raw_str.as_bytes().to_vec()
        } else {
            B64.decode(raw_str.trim())
                .map_err(|_| HubError::unprocessable("bundle_manifest_invalid"))?
        };
        let doc: Value = serde_json::from_slice(&raw_bytes)
            .map_err(|_| HubError::unprocessable("bundle_manifest_invalid"))?;
        (raw_bytes, doc)
    } else if let Some(manifest_val) = body.get("manifest").filter(|v| v.is_object()) {
        (canonical_json_bytes(manifest_val), manifest_val.clone())
    } else {
        return Err(HubError::unprocessable("bundle_manifest_required"));
    };

    if !LifecycleHubState::verify_ed25519_b64(pk, &manifest_bytes, sig_b64) {
        return Err(HubError::new(403, "bundle_signature_invalid"));
    }

    if let Some(m_bid) = manifest_doc.get("bundle_id").and_then(Value::as_str) {
        if m_bid != bundle_id {
            return Err(HubError::unprocessable("bundle_id_mismatch"));
        }
    }

    let manifest_export_sha = manifest_doc
        .get("catalog_export_sha256")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let body_export_sha = body
        .get("catalog_export_sha256")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let expected_export_sha = match (manifest_export_sha, body_export_sha) {
        (Some(m), Some(b)) if m != b => {
            return Err(HubError::unprocessable("bundle_checksum_mismatch"));
        }
        (Some(m), _) => m.to_ascii_lowercase(),
        (None, Some(b)) => b.to_ascii_lowercase(),
        (None, None) => return Err(HubError::unprocessable("bundle_checksum_required")),
    };
    let clean_export_sha = expected_export_sha
        .strip_prefix("sha256:")
        .unwrap_or(&expected_export_sha);
    if clean_export_sha.len() != 64 || !clean_export_sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(HubError::unprocessable("bundle_checksum_invalid"));
    }

    if let Some(export_raw) = body.get("catalog_export_raw").and_then(Value::as_str) {
        if sha256_hex(export_raw.as_bytes()) != clean_export_sha {
            return Err(HubError::unprocessable("bundle_checksum_mismatch"));
        }
    }

    let checksums = body
        .get("checksums")
        .or_else(|| manifest_doc.get("checksums"))
        .and_then(Value::as_array)
        .filter(|arr| !arr.is_empty())
        .ok_or_else(|| HubError::unprocessable("bundle_checksums_required"))?;

    let mut verified_count = 0_u64;
    for entry in checksums {
        let Some(obj) = entry.as_object() else {
            return Err(HubError::unprocessable("bundle_checksum_invalid"));
        };
        let path_ok = obj
            .get("path")
            .or_else(|| obj.get("name"))
            .and_then(Value::as_str)
            .is_some_and(|p| !p.trim().is_empty());
        let Some(raw_sha) = obj.get("sha256").and_then(Value::as_str).map(str::trim) else {
            return Err(HubError::unprocessable("bundle_checksum_invalid"));
        };
        let norm_sha = raw_sha.strip_prefix("sha256:").unwrap_or(raw_sha).to_ascii_lowercase();
        if !path_ok || norm_sha.len() != 64 || !norm_sha.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(HubError::unprocessable("bundle_checksum_invalid"));
        }
        if let Some(content_b64) = obj.get("content_b64").and_then(Value::as_str) {
            let content = B64
                .decode(content_b64.trim())
                .map_err(|_| HubError::unprocessable("bundle_checksum_invalid"))?;
            if sha256_hex(&content) != norm_sha {
                return Err(HubError::unprocessable("bundle_checksum_mismatch"));
            }
        } else if let Some(content_utf8) = obj.get("content").and_then(Value::as_str) {
            if sha256_hex(content_utf8.as_bytes()) != norm_sha {
                return Err(HubError::unprocessable("bundle_checksum_mismatch"));
            }
        }
        verified_count = verified_count.saturating_add(1);
    }

    Ok((clean_export_sha.to_string(), verified_count))
}

#[must_use]
pub fn detect_workstation_accounts() -> Vec<Value> {
    let Some(home) = std::env::var_os("HOME") else { return Vec::new(); };
    let target = PathBuf::from(home).join(".azure/azureProfile.json");
    let Ok(meta) = fs::metadata(&target) else { return Vec::new(); };
    if !meta.is_file() || meta.len() > 2 * 1024 * 1024 { return Vec::new(); }
    let Ok(raw) = fs::read(&target) else { return Vec::new(); };
    let text = std::str::from_utf8(&raw).unwrap_or("").trim_start_matches('\u{feff}');
    let Ok(doc) = serde_json::from_str::<Value>(text) else { return Vec::new(); };
    let Some(subs) = doc.get("subscriptions").and_then(Value::as_array) else { return Vec::new(); };
    let mut grouped: std::collections::BTreeMap<String, (bool, bool, String, String, String)> =
        std::collections::BTreeMap::new();
    for sub in subs {
        let user_obj = sub.get("user");
        let name = user_obj.and_then(|u| u.get("name")).and_then(Value::as_str).unwrap_or("").trim();
        let user_type = user_obj.and_then(|u| u.get("type")).and_then(Value::as_str).unwrap_or("").trim();
        let tid = sub.get("tenantId").and_then(Value::as_str).unwrap_or("").trim().to_ascii_lowercase();
        if name.is_empty()
            || tid.len() != 36
            || user_type.eq_ignore_ascii_case("servicePrincipal")
            || crate::hub_bootstrap_identity::is_managed_identity_principal(name)
        {
            continue;
        }
        let sub_id = sub.get("id").and_then(Value::as_str).unwrap_or("").trim();
        let sub_name = sub.get("name").and_then(Value::as_str).unwrap_or("").trim();
        let is_placeholder = sub_name.to_ascii_lowercase().starts_with("n/a(")
            || (!sub_id.is_empty() && sub_id.eq_ignore_ascii_case(&tid));
        let has_real_sub = !is_placeholder && !sub_id.is_empty() && !sub_name.is_empty();
        let is_default = has_real_sub && sub.get("isDefault").and_then(Value::as_bool).unwrap_or(false);
        let lbl = sub
            .get("tenantDisplayName")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.to_ascii_lowercase().starts_with("n/a("))
            .or(if has_real_sub { Some(sub_name) } else { None })
            .unwrap_or("Microsoft Entra Tenant")
            .to_string();
        let key = format!("{}|{}", name.to_ascii_lowercase(), tid);
        grouped
            .entry(key)
            .and_modify(|e| {
                if is_default { e.0 = true; }
                if has_real_sub && !e.1 { e.1 = true; e.4 = lbl.clone(); }
                else if is_default && !lbl.is_empty() { e.4 = lbl.clone(); }
            })
            .or_insert_with(|| (is_default, has_real_sub, name.to_string(), tid, lbl));
    }
    let mut items: Vec<_> = grouped.into_values().collect();
    items.sort_by(|a, b| (!a.0, !a.1, &a.2).cmp(&(!b.0, !b.1, &b.2)));
    items
        .into_iter()
        .map(|(is_default, _has_real, principal, tenant_id, tenant_label)| {
            serde_json::json!({
                "principal": principal,
                "tenant_id": tenant_id,
                "tenant_label": tenant_label,
                "is_default": is_default,
            })
        })
        .collect()
}
