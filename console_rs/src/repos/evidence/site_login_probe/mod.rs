//! Pure-Rust Site Login Screen Capture & Health/Security Probe Engine.
//!
//! Discovers web sites from ontology inventory (`microsoft.web/sites`,
//! `microsoft.app/containerapps`, `microsoft.web/staticsites`,
//! `microsoft.network/frontdoors`) plus built-in loopback demonstration login
//! sites, executes read-only HTTP inspection + deterministic health/security
//! grading, captures real PNG screenshots via local Headless Chromium when
//! installed, and persists metadata to `state_kv` + PNG files to `.fdai/`.

pub mod demo_sites;

use crate::db::{cell_str, DbHandle};
use fdai_http_runtime::base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use fdai_http_runtime::base64::Engine as _;
use fdai_http_runtime::http_body_util::{BodyExt as _, Empty as HrEmpty, Limited as HrLimited};
use fdai_http_runtime::hyper::{body::Bytes as HrBytes, Method as HrMethod, Request as HrRequest};
use fdai_http_runtime::hyper_rustls::HttpsConnectorBuilder;
use fdai_http_runtime::hyper_util::{
    client::legacy::Client as HrClient, rt::TokioExecutor as HrTokioExecutor,
};
use fdai_http_runtime::ring::digest::{digest, SHA256};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::env;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::process::Command;
use tokio::time::timeout;

pub const SITE_LOGIN_CAPTURES_KV_KEY: &str = "runtime:evidence:site-login-captures:v1";
pub const SITE_LOGIN_CAPTURE_PNG_KV_PREFIX: &str = "runtime:evidence:site-login-captures:png:";
const MAX_HTTP_BODY_BYTES: usize = 256 * 1024;
const MAX_PERSISTED_PNG_BYTES: usize = 2 * 1024 * 1024;
const HTTP_PROBE_TIMEOUT_SECS: u64 = 10;
const CHROMIUM_CAPTURE_TIMEOUT_SECS: u64 = 30;
const MAX_ONTOLOGY_SITES: usize = 6;
const MAX_HTTP_REDIRECTS: usize = 2;
const PNG_MAGIC: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

static TEMP_NONCE_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SiteSecurityHeaders {
    pub hsts: bool,
    pub csp: bool,
    pub x_frame_options: bool,
    pub x_content_type_options: bool,
    pub referrer_policy: bool,
    pub passed_count: u8,
    pub total_count: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SiteFinding {
    pub severity: String,
    pub code: String,
    pub message_ko: String,
    pub message_en: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SiteLoginCaptureItem {
    pub site_id: String,
    pub display_name_ko: String,
    pub display_name_en: String,
    pub target_url: String,
    pub display_host: String,
    pub resource_type: String,
    pub source_kind: String,
    pub status: String,
    pub status_label_ko: String,
    pub status_label_en: String,
    pub health_score: u8,
    pub http_status: u16,
    pub latency_ms: u64,
    pub login_surface_detected: bool,
    pub sso_detected: bool,
    pub security_headers: SiteSecurityHeaders,
    pub verdict_ko: String,
    pub verdict_en: String,
    pub findings: Vec<SiteFinding>,
    pub capture_state: String,
    pub screenshot_file: Option<String>,
    pub screenshot_sha256: Option<String>,
    pub screenshot_bytes: u64,
    pub screenshot_api_url: Option<String>,
    pub captured_at_utc: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SiteLoginCaptureSnapshot {
    pub schema_version: String,
    pub measurement_state: String,
    pub captured_at_utc: String,
    pub chromium_available: bool,
    pub chromium_binary_label: String,
    pub total_sites: usize,
    pub healthy_count: usize,
    pub warning_count: usize,
    pub issue_count: usize,
    pub demo_examples_included: bool,
    pub items: Vec<SiteLoginCaptureItem>,
}

#[derive(Debug, Clone)]
struct CandidateSite {
    site_id: String,
    display_name_ko: String,
    display_name_en: String,
    target_url: String,
    display_host: String,
    resource_type: String,
    source_kind: String,
}

#[derive(Debug, Clone)]
pub struct HttpProbeOutput {
    pub http_status: u16,
    pub latency_ms: u64,
    pub headers: HashMap<String, String>,
    pub body_text: String,
    pub transport_error: Option<String>,
}

fn is_writable_capture_dir(dir: &Path) -> bool {
    if std::fs::create_dir_all(dir).is_err() {
        return false;
    }
    let nonce = TEMP_NONCE_SEQ.fetch_add(1, Ordering::Relaxed);
    let probe = dir.join(format!(".fdai-write-probe-{}-{nonce}", std::process::id()));
    if std::fs::write(&probe, b"ok").is_ok() {
        let _ = std::fs::remove_file(&probe);
        true
    } else {
        false
    }
}

pub fn default_capture_dir(repo_root: &Path) -> PathBuf {
    if let Ok(custom) = env::var("FDAI_SITE_CAPTURE_DIR") {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    let fdai_dir = repo_root.join(".fdai").join("site-login-captures");
    if repo_root.exists() && is_writable_capture_dir(&fdai_dir) {
        fdai_dir
    } else {
        env::temp_dir().join("fdai-site-login-captures")
    }
}

pub fn is_safe_site_id(site_id: &str) -> bool {
    !site_id.is_empty()
        && site_id.len() <= 80
        && site_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

pub fn now_iso8601_utc() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    format_unix_secs_utc(secs)
}

fn format_unix_secs_utc(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let hour = rem / 3600;
    let minute = (rem % 3600) / 60;
    let second = rem % 60;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    (year, m as u32, d as u32)
}

fn sha256_hex(bytes: &[u8]) -> String {
    let d = digest(&SHA256, bytes);
    let mut out = String::with_capacity(64);
    for b in d.as_ref() {
        let _ = write!(out, "{b:02x}");
    }
    out
}

pub fn find_chromium_binary() -> Option<PathBuf> {
    for env_key in ["FDAI_CHROMIUM_BIN", "CHROME_BIN"] {
        if let Ok(explicit) = env::var(env_key) {
            let trimmed = explicit.trim();
            if !trimmed.is_empty() {
                let p = PathBuf::from(trimmed);
                if p.is_file() {
                    return Some(p);
                }
            }
        }
    }

    if let Ok(home) = env::var("HOME") {
        let ms_pw = PathBuf::from(home).join(".cache").join("ms-playwright");
        if let Ok(entries) = std::fs::read_dir(&ms_pw) {
            let mut candidates: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect();
            candidates.sort();
            candidates.reverse();

            for dir in &candidates {
                let name = dir
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or_default();
                if name.starts_with("chromium_headless_shell-") {
                    for rel in [
                        "chrome-headless-shell-linux64/chrome-headless-shell",
                        "chrome-linux/headless_shell",
                    ] {
                        let bin = dir.join(rel);
                        if bin.is_file() {
                            return Some(bin);
                        }
                    }
                }
            }
            for dir in &candidates {
                let name = dir
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or_default();
                if name.starts_with("chromium-") {
                    for rel in ["chrome-linux64/chrome", "chrome-linux/chrome"] {
                        let bin = dir.join(rel);
                        if bin.is_file() {
                            return Some(bin);
                        }
                    }
                }
            }
        }
    }

    for sys in [
        "/opt/chrome-headless-shell/chrome-headless-shell",
        "/usr/bin/chromium",
        "/usr/bin/chromium-browser",
        "/usr/bin/google-chrome",
        "/usr/bin/google-chrome-stable",
    ] {
        let p = PathBuf::from(sys);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

fn is_rfc1918_172_host(host: &str) -> bool {
    host.starts_with("172.")
        && host
            .split('.')
            .nth(1)
            .and_then(|oct| oct.parse::<u8>().ok())
            .is_some_and(|v| (16..=31).contains(&v))
}

fn is_host_in_private_domain_allowlist(host: &str) -> bool {
    let Ok(raw) = fdai_contracts::runtime_settings::var("FDAI_PRIVATE_ALLOWED_DOMAINS") else {
        return false;
    };
    raw.split(',').any(|entry| {
        let pat = entry.trim().trim_end_matches('.').to_ascii_lowercase();
        if pat.is_empty() {
            return false;
        }
        if let Some(suffix) = pat.strip_prefix('.') {
            host == suffix || host.ends_with(&format!(".{suffix}"))
        } else {
            host == pat || host.ends_with(&format!(".{pat}"))
        }
    })
}

/// True for a local or private address written as IPv6 or as a non-standard IPv4 number, such as
/// `[::1]`, `2130706433`, or `0x7f.0.0.1`. Plain dotted IPv4 and names have their own checks.
pub(crate) fn is_disguised_local_ip(host: &str) -> bool {
    let is_number = host.starts_with('[')
        || host.split('.').all(|part| part.starts_with("0x") || part.bytes().all(|b| b.is_ascii_digit()));
    is_number
        && host.parse::<std::net::Ipv4Addr>().is_err()
        && fdai_domain_core::azure_resource_hot_causal_shield::is_obfuscated_private_or_metadata_ip(host)
}

pub fn is_allowed_probe_url(url: &str, self_base_url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.len() > 512 {
        return false;
    }
    let self_demo_prefix = format!("{}/demo-sites/login/", self_base_url.trim_end_matches('/'));
    if trimmed.starts_with(&self_demo_prefix) {
        let suffix = &trimmed[self_demo_prefix.len()..];
        return is_safe_site_id(suffix);
    }
    if !trimmed.starts_with("https://") {
        return false;
    }
    let without_scheme = &trimmed["https://".len()..];
    let authority = without_scheme.split(['/', '?', '#']).next().unwrap_or_default();
    // User information hides the real host: `https://portal.example.com@127.0.0.1/`.
    if authority.contains(['@', '\\']) {
        return false;
    }
    let host = if authority.starts_with('[') {
        authority.split_inclusive(']').next().unwrap_or_default()
    } else {
        authority.split(':').next().unwrap_or_default()
    }
    .trim_end_matches('.')
    .to_ascii_lowercase();
    // Always block cloud metadata (IMDS), Azure Wireserver, loopback, and unspecified addresses.
    if host.is_empty()
        || host == "localhost"
        || host.ends_with(".localhost")
        || host.starts_with("127.")
        || host.starts_with("169.254.")
        || host.starts_with("168.63.129.")
        || host == "0.0.0.0"
        || is_disguised_local_ip(&host)
    {
        return false;
    }
    let is_private_target = host.starts_with("10.")
        || is_rfc1918_172_host(&host)
        || host.starts_with("192.168.")
        || host.ends_with(".internal")
        || host.contains(".internal.")
        || host.ends_with(".local")
        || host.ends_with(".corp")
        || host.ends_with(".intranet");
    if is_private_target {
        let allow_private_probes = std::env::var("FDAI_ALLOW_PRIVATE_SITE_PROBES")
            .ok()
            .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"));
        return allow_private_probes || is_host_in_private_domain_allowlist(&host);
    }
    true
}

async fn discover_ontology_sites(db: &DbHandle, self_base_url: &str) -> Vec<CandidateSite> {
    let sql = "SELECT \
               COALESCE(NULLIF(trim(properties->>'name'), ''), id) AS name, \
               COALESCE( \
                   NULLIF(trim(properties->'properties'->>'providerType'), ''), \
                   NULLIF(trim(properties->>'type'), ''), \
                   'microsoft.web/sites' \
               ) AS resource_type, \
               COALESCE( \
                   NULLIF(trim(properties->'properties'->'properties'->>'defaultHostName'), ''), \
                   NULLIF(trim(properties->'properties'->'properties'->>'defaultHostname'), ''), \
                   NULLIF(trim(properties->'properties'->'properties'->'configuration'->'ingress'->>'fqdn'), ''), \
                   NULLIF(trim(properties->>'defaultHostName'), ''), \
                   NULLIF(trim(properties->'configuration'->'ingress'->>'fqdn'), ''), \
                   '' \
               ) AS host, \
               LOWER(COALESCE(properties->'properties'->>'kind', '')) AS kind, \
               LOWER(COALESCE(properties->'properties'->'properties'->'configuration'->'ingress'->>'external', '')) AS ingress_external, \
               LOWER(COALESCE(properties->'properties'->'tags'->>'purpose', '')) AS purpose_tag, \
               LOWER(COALESCE(properties->'properties'->'tags'->>'scenario', '')) AS scenario_tag \
               FROM ontology_resource \
               WHERE object_type = 'Resource' \
                 AND ( \
                     LOWER(COALESCE(properties->'properties'->>'providerType', '')) LIKE '%web/sites%' \
                     OR LOWER(COALESCE(properties->'properties'->>'providerType', '')) LIKE '%containerapps%' \
                     OR LOWER(COALESCE(properties->'properties'->>'providerType', '')) LIKE '%staticsites%' \
                     OR LOWER(COALESCE(properties->'properties'->>'providerType', '')) LIKE '%frontdoor%' \
                     OR LOWER(COALESCE(properties->>'type', '')) IN ( \
                         'compute.container-app', 'app-service', 'web-app', 'static-web-app', 'front-door' \
                     ) \
                 ) \
               ORDER BY \
                 CASE WHEN LOWER(COALESCE(properties->'properties'->'tags'->>'purpose', '')) = 'fdai-site-login-audit-demo' THEN 0 ELSE 1 END, \
                 CASE WHEN LOWER(COALESCE(properties->'properties'->>'providerType', '')) LIKE '%web/sites%' THEN 0 ELSE 1 END, \
                 COALESCE(properties->>'name', id) ASC \
               LIMIT 24";
    let Ok(qr) = db.query_single_readonly(sql).await else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for row in qr.rows {
        let name = cell_str(&row, 0);
        let rtype = cell_str(&row, 1);
        let host = cell_str(&row, 2).trim().to_string();
        let kind = cell_str(&row, 3).trim().to_ascii_lowercase();
        let ingress_external = cell_str(&row, 4).trim().to_ascii_lowercase();
        let purpose_tag = cell_str(&row, 5).trim().to_ascii_lowercase();
        let scenario_tag = cell_str(&row, 6).trim().to_ascii_lowercase();

        if host.is_empty()
            || kind.contains("functionapp")
            || ingress_external == "false"
            || host.to_ascii_lowercase().contains(".internal.")
        {
            continue;
        }
        let target_url = if host.starts_with("https://") {
            host.clone()
        } else {
            format!("https://{host}")
        };
        if !is_allowed_probe_url(&target_url, self_base_url) {
            continue;
        }
        let slug: String = name
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
            .take(48)
            .collect();
        let site_id = format!("onto-{}", slug.trim_matches('-'));
        if !is_safe_site_id(&site_id) {
            continue;
        }
        let (display_name_ko, display_name_en) = if purpose_tag == "fdai-site-login-audit-demo" {
            match scenario_tag.as_str() {
                "healthy" => (
                    format!("{name} · 기업 통합 포털 로그인 (Azure 배포)"),
                    format!("{name} · Enterprise SSO Portal Login (Azure Live)"),
                ),
                "security-issue" => (
                    format!("{name} · 레거시 운영 관리자 콘솔 (Azure 배포)"),
                    format!("{name} · Legacy Admin Console Login (Azure Live)"),
                ),
                "sso-outage-503" => (
                    format!("{name} · 파트너 SSO 인증 게이트웨이 (Azure 배포)"),
                    format!("{name} · Partner SSO Auth Gateway (Azure Live)"),
                ),
                _ => (
                    format!("{name} (Azure 식별 사이트)"),
                    format!("{name} (Azure Discovered Site)"),
                ),
            }
        } else {
            (
                format!("{name} (Azure 식별 사이트)"),
                format!("{name} (Azure Discovered Site)"),
            )
        };
        out.push(CandidateSite {
            site_id,
            display_name_ko,
            display_name_en,
            target_url,
            display_host: host,
            resource_type: rtype,
            source_kind: String::from("ontology_discovered"),
        });
        if out.len() >= MAX_ONTOLOGY_SITES {
            break;
        }
    }
    out
}

fn build_demo_candidates(self_base_url: &str) -> Vec<CandidateSite> {
    let base = self_base_url.trim_end_matches('/');
    demo_sites::DEMO_LOGIN_SITES
        .iter()
        .map(|d| CandidateSite {
            site_id: d.site_id.to_string(),
            display_name_ko: d.display_name_ko.to_string(),
            display_name_en: d.display_name_en.to_string(),
            target_url: format!("{base}{}", d.path),
            display_host: d.host_label.to_string(),
            resource_type: d.resource_type.to_string(),
            source_kind: String::from("demo_example"),
        })
        .collect()
}

fn resolve_redirect_url(current_url: &str, location: &str) -> Option<String> {
    let loc = location.trim();
    if loc.is_empty() {
        return None;
    }
    if loc.starts_with("https://") || loc.starts_with("http://") {
        return Some(loc.to_string());
    }
    if loc.starts_with('/') {
        let scheme_end = current_url.find("://")? + 3;
        let rest = &current_url[scheme_end..];
        let origin_end = rest.find('/').map(|i| scheme_end + i).unwrap_or(current_url.len());
        return Some(format!("{}{}", &current_url[..origin_end], loc));
    }
    None
}

pub async fn fetch_http_snapshot(url: &str, self_base_url: &str) -> HttpProbeOutput {
    let start = Instant::now();
    let https = HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_or_http()
        .enable_http1()
        .build();
    let client: HrClient<_, HrEmpty<HrBytes>> = HrClient::builder(HrTokioExecutor::new()).build(https);

    let mut current_url = url.to_string();
    for hop in 0..=MAX_HTTP_REDIRECTS {
        let req = match HrRequest::builder()
            .method(HrMethod::GET)
            .uri(&current_url)
            .header("user-agent", "FDAI-SiteLoginProbe/1.0 (Read-Only Security Audit)")
            .header("accept", "text/html,application/xhtml+xml;q=0.9,*/*;q=0.8")
            .body(HrEmpty::<HrBytes>::new())
        {
            Ok(r) => r,
            Err(e) => {
                return HttpProbeOutput {
                    http_status: 0,
                    latency_ms: start.elapsed().as_millis() as u64,
                    headers: HashMap::new(),
                    body_text: String::new(),
                    transport_error: Some(format!("request_build_error: {e}")),
                };
            }
        };

        let resp = match timeout(Duration::from_secs(HTTP_PROBE_TIMEOUT_SECS), client.request(req)).await {
            Ok(Ok(r)) => r,
            Ok(Err(e)) => {
                return HttpProbeOutput {
                    http_status: 0,
                    latency_ms: start.elapsed().as_millis() as u64,
                    headers: HashMap::new(),
                    body_text: String::new(),
                    transport_error: Some(format!("http_transport_error: {e}")),
                };
            }
            Err(_) => {
                return HttpProbeOutput {
                    http_status: 0,
                    latency_ms: start.elapsed().as_millis() as u64,
                    headers: HashMap::new(),
                    body_text: String::new(),
                    transport_error: Some(String::from("http_timeout")),
                };
            }
        };

        let status = resp.status().as_u16();
        let mut headers = HashMap::new();
        for (k, v) in resp.headers() {
            if let Ok(val) = v.to_str() {
                headers.insert(k.as_str().to_ascii_lowercase(), val.to_string());
            }
        }

        if matches!(status, 301 | 302 | 303 | 307 | 308) && hop < MAX_HTTP_REDIRECTS {
            if let Some(loc) = headers.get("location") {
                if let Some(next_url) = resolve_redirect_url(&current_url, loc) {
                    if is_allowed_probe_url(&next_url, self_base_url) {
                        current_url = next_url;
                        continue;
                    }
                }
            }
        }

        let body_bytes = match timeout(
            Duration::from_secs(HTTP_PROBE_TIMEOUT_SECS),
            HrLimited::new(resp.into_body(), MAX_HTTP_BODY_BYTES).collect(),
        )
        .await
        {
            Ok(Ok(c)) => c.to_bytes(),
            _ => HrBytes::new(),
        };

        return HttpProbeOutput {
            http_status: status,
            latency_ms: start.elapsed().as_millis() as u64,
            headers,
            body_text: String::from_utf8_lossy(&body_bytes).into_owned(),
            transport_error: None,
        };
    }

    HttpProbeOutput {
        http_status: 0,
        latency_ms: start.elapsed().as_millis() as u64,
        headers: HashMap::new(),
        body_text: String::new(),
        transport_error: Some(String::from("too_many_redirects")),
    }
}

pub fn evaluate_login_screen(
    http: &HttpProbeOutput,
    target_url: &str,
) -> (
    String,
    String,
    String,
    u8,
    bool,
    bool,
    SiteSecurityHeaders,
    String,
    String,
    Vec<SiteFinding>,
) {
    let hsts = http.headers.contains_key("strict-transport-security");
    let csp = http.headers.contains_key("content-security-policy");
    let xfo = http.headers.contains_key("x-frame-options")
        || http
            .headers
            .get("content-security-policy")
            .map(|v| v.to_ascii_lowercase().contains("frame-ancestors"))
            .unwrap_or(false);
    let xcto = http.headers.contains_key("x-content-type-options");
    let rp = http.headers.contains_key("referrer-policy");
    let passed_count = [hsts, csp, xfo, xcto, rp].into_iter().filter(|b| *b).count() as u8;
    let sec_headers = SiteSecurityHeaders {
        hsts,
        csp,
        x_frame_options: xfo,
        x_content_type_options: xcto,
        referrer_policy: rp,
        passed_count,
        total_count: 5,
    };

    let lower = http.body_text.to_ascii_lowercase();
    let login_detected = lower.contains("type=\"password\"")
        || lower.contains("type='password'")
        || lower.contains("sign in")
        || lower.contains("로그인")
        || lower.contains("entra id")
        || lower.contains("oauth2")
        || lower.contains("data-login-mode=");
    let sso_detected = lower.contains("entra id")
        || lower.contains("fido2")
        || lower.contains("단일 계정 로그인")
        || lower.contains("entra-sso-mfa");

    let mut score: i32 = 100;
    let mut findings: Vec<SiteFinding> = Vec::new();
    let mut has_critical_issue = false;

    if let Some(err) = &http.transport_error {
        score = 0;
        has_critical_issue = true;
        findings.push(SiteFinding {
            severity: String::from("critical"),
            code: String::from("HTTP_UNREACHABLE"),
            message_ko: format!("사이트에 연결할 수 없어 로그인 화면 점검에 실패했습니다 ({err})."),
            message_en: format!("Unable to reach target login endpoint ({err})."),
        });
    } else if http.http_status >= 500 {
        score -= 65;
        has_critical_issue = true;
        findings.push(SiteFinding {
            severity: String::from("critical"),
            code: String::from("HTTP_5XX_OUTAGE"),
            message_ko: format!(
                "로그인 화면이 HTTP {} 서버 오류를 반환해 인증이 불가능한 장애 상태입니다.",
                http.http_status
            ),
            message_en: format!(
                "Login endpoint returned HTTP {} server outage; users cannot sign in.",
                http.http_status
            ),
        });
    } else if http.http_status >= 400 {
        score -= 45;
        has_critical_issue = true;
        findings.push(SiteFinding {
            severity: String::from("high"),
            code: String::from("HTTP_4XX_ERROR"),
            message_ko: format!("로그인 경로가 HTTP {} 오류를 반환했습니다.", http.http_status),
            message_en: format!("Login endpoint returned HTTP {} error.", http.http_status),
        });
    }

    if lower.contains("aadsts") || lower.contains("handshake") || lower.contains("exception:") {
        score -= 20;
        has_critical_issue = true;
        findings.push(SiteFinding {
            severity: String::from("critical"),
            code: String::from("SSO_ERROR_EXPOSED"),
            message_ko: String::from(
                "Entra SSO 오류 코드(AADSTS) 또는 내부 예외 스택이 로그인 화면에 그대로 노출되어 있습니다.",
            ),
            message_en: String::from(
                "Identity provider error code (AADSTS) or internal exception details are exposed on screen.",
            ),
        });
    }

    if lower.contains("debug mode") || lower.contains("default admin hint") || lower.contains("mfa disabled") {
        score -= 28;
        has_critical_issue = true;
        findings.push(SiteFinding {
            severity: String::from("high"),
            code: String::from("DEBUG_OR_DEFAULT_HINT_EXPOSED"),
            message_ko: String::from(
                "디버그 모드 배너, 기본 관리자 계정 힌트 또는 MFA 비활성화 상태가 로그인 화면에 노출되어 있습니다.",
            ),
            message_en: String::from(
                "Debug mode banner, default admin hint, or disabled MFA state is exposed on the login page.",
            ),
        });
    }

    if lower.contains("action=\"http://") {
        score -= 18;
        has_critical_issue = true;
        findings.push(SiteFinding {
            severity: String::from("high"),
            code: String::from("INSECURE_HTTP_FORM_ACTION"),
            message_ko: String::from(
                "로그인 폼 제출 경로가 평문 HTTP로 설정되어 자격증명 탈취 위험이 있습니다.",
            ),
            message_en: String::from(
                "Login form posts credentials over unencrypted HTTP action URL.",
            ),
        });
    }

    if !xfo {
        score -= 10;
        findings.push(SiteFinding {
            severity: String::from("medium"),
            code: String::from("MISSING_CLICKJACKING_HEADER"),
            message_ko: String::from(
                "X-Frame-Options 또는 CSP frame-ancestors 헤더가 누락되어 클릭재킹 위험이 있습니다.",
            ),
            message_en: String::from(
                "Missing X-Frame-Options or CSP frame-ancestors clickjacking protection header.",
            ),
        });
    }
    if !csp {
        score -= 8;
        findings.push(SiteFinding {
            severity: String::from("medium"),
            code: String::from("MISSING_CSP"),
            message_ko: String::from("Content-Security-Policy(CSP) 보안 헤더가 설정되어 있지 않습니다."),
            message_en: String::from("Content-Security-Policy (CSP) security header is missing."),
        });
    }
    if !hsts && target_url.starts_with("https://") {
        score -= 6;
        findings.push(SiteFinding {
            severity: String::from("low"),
            code: String::from("MISSING_HSTS"),
            message_ko: String::from("Strict-Transport-Security(HSTS) 헤더가 누락되었습니다."),
            message_en: String::from("Strict-Transport-Security (HSTS) header is missing."),
        });
    } else if !hsts && lower.contains("missing headers:") {
        score -= 6;
        findings.push(SiteFinding {
            severity: String::from("medium"),
            code: String::from("MISSING_HSTS"),
            message_ko: String::from("Strict-Transport-Security(HSTS) 강제 전송 헤더가 누락되었습니다."),
            message_en: String::from("Strict-Transport-Security (HSTS) header is missing."),
        });
    }
    if !xcto {
        score -= 4;
        findings.push(SiteFinding {
            severity: String::from("low"),
            code: String::from("MISSING_XCTO"),
            message_ko: String::from("X-Content-Type-Options: nosniff 헤더가 누락되었습니다."),
            message_en: String::from("X-Content-Type-Options: nosniff header is missing."),
        });
    }

    let clamped = score.clamp(0, 100) as u8;
    let (status, label_ko, label_en, verdict_ko, verdict_en) = if has_critical_issue || clamped < 60 {
        (
            String::from("issue"),
            String::from("문제 감지"),
            String::from("Issue Detected"),
            if http.http_status >= 500 || http.transport_error.is_some() {
                String::from("로그인 화면 장애 또는 연결 불가 상태입니다. 즉시 인증 게이트웨이 및 SSO 설정을 복구하세요.")
            } else {
                String::from("로그인 화면에서 보안 헤더 누락·취약 노출 신호가 확인되었습니다. SSO 전환 및 헤더 보강이 필요합니다.")
            },
            if http.http_status >= 500 || http.transport_error.is_some() {
                String::from("Login surface is unavailable or returning 5xx errors. Restore SSO gateway immediately.")
            } else {
                String::from("Security weaknesses detected on the login surface. Enforce SSO/MFA and security headers.")
            },
        )
    } else if clamped < 85 || !findings.is_empty() {
        (
            String::from("warning"),
            String::from("주의 필요"),
            String::from("Needs Attention"),
            String::from("로그인 화면은 정상 표시되나 일부 보안 헤더 보강이 권장됩니다."),
            String::from("Login page renders normally, but hardening missing security headers is recommended."),
        )
    } else {
        (
            String::from("healthy"),
            String::from("정상"),
            String::from("Healthy"),
            String::from("로그인 화면이 정상 렌더링되며 Entra SSO·보안 헤더 기준을 모두 충족합니다."),
            String::from("Login screen renders cleanly and meets Entra SSO and security header baselines."),
        )
    };

    (
        status,
        label_ko,
        label_en,
        clamped,
        login_detected,
        sso_detected,
        sec_headers,
        verdict_ko,
        verdict_en,
        findings,
    )
}

struct TempProfileGuard(PathBuf);

impl Drop for TempProfileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn build_chromium_capture_args(
    chromium_bin: &Path,
    profile_dir: &Path,
    url: &str,
    dest_png: &Path,
) -> Vec<String> {
    let is_headless_shell = chromium_bin
        .file_name()
        .and_then(|n| n.to_str())
        .map(|n| n.contains("headless-shell") || n.contains("headless_shell"))
        .unwrap_or(false);

    let mut args = Vec::with_capacity(20);
    if !is_headless_shell {
        args.push(String::from("--headless=new"));
    }
    args.extend([
        String::from("--disable-gpu"),
        String::from("--no-sandbox"),
        String::from("--disable-setuid-sandbox"),
        String::from("--disable-dev-shm-usage"),
        String::from("--no-first-run"),
        String::from("--no-default-browser-check"),
        String::from("--disable-background-networking"),
        String::from("--disable-extensions"),
        String::from("--disable-sync"),
        String::from("--metrics-recording-only"),
        String::from("--mute-audio"),
        String::from("--hide-scrollbars"),
        String::from("--window-size=1280,800"),
        String::from("--virtual-time-budget=2500"),
        format!("--user-data-dir={}", profile_dir.join("user-data").display()),
        format!("--crash-dumps-dir={}", profile_dir.join("crashes").display()),
        format!("--screenshot={}", dest_png.display()),
        url.to_string(),
    ]);
    args
}

async fn capture_screenshot_png(
    chromium_bin: &Path,
    url: &str,
    dest_png: &Path,
) -> Result<(Vec<u8>, String), String> {
    if let Some(parent) = dest_png.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| format!("capture_dir_error: {e}"))?;
    }
    let _ = tokio::fs::remove_file(dest_png).await;

    let nonce = TEMP_NONCE_SEQ.fetch_add(1, Ordering::Relaxed);
    let profile_dir = env::temp_dir().join(format!(
        "fdai-chromium-profile-{}-{nonce}",
        std::process::id()
    ));
    let config_dir = profile_dir.join("config");
    let cache_dir = profile_dir.join("cache");
    let user_data_dir = profile_dir.join("user-data");
    let crash_dir = profile_dir.join("crashes");
    for dir in [&profile_dir, &config_dir, &cache_dir, &user_data_dir, &crash_dir] {
        tokio::fs::create_dir_all(dir)
            .await
            .map_err(|e| format!("chromium_profile_dir_error: {e}"))?;
    }
    let _profile_guard = TempProfileGuard(profile_dir.clone());

    let args = build_chromium_capture_args(chromium_bin, &profile_dir, url, dest_png);
    let mut cmd = Command::new(chromium_bin);
    cmd.kill_on_drop(true);
    cmd.env("HOME", &profile_dir);
    cmd.env("XDG_CONFIG_HOME", &config_dir);
    cmd.env("XDG_CACHE_HOME", &cache_dir);
    cmd.args(&args);

    let out = timeout(
        Duration::from_secs(CHROMIUM_CAPTURE_TIMEOUT_SECS),
        cmd.output(),
    )
    .await
    .map_err(|_| String::from("chromium_capture_timeout"))?
    .map_err(|e| format!("chromium_spawn_failed: {e}"))?;

    let bytes = tokio::fs::read(dest_png).await.map_err(|_| {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let snippet: String = stderr.chars().take(160).collect();
        format!("screenshot_not_written (exit={:?}): {snippet}", out.status.code())
    })?;
    if bytes.len() < 128 || !bytes.starts_with(PNG_MAGIC) {
        return Err(String::from("invalid_png_output"));
    }
    let digest_hex = sha256_hex(&bytes);
    Ok((bytes, format!("sha256:{digest_hex}")))
}

pub fn png_kv_key(site_id: &str) -> Option<String> {
    if !is_safe_site_id(site_id) {
        return None;
    }
    Some(format!("{SITE_LOGIN_CAPTURE_PNG_KV_PREFIX}{site_id}"))
}

pub fn encode_persisted_png_record(
    site_id: &str,
    bytes: &[u8],
    sha256: &str,
    captured_at_utc: &str,
) -> Result<String, String> {
    if !is_safe_site_id(site_id) {
        return Err(String::from("invalid_site_id"));
    }
    if bytes.len() < 128 || bytes.len() > MAX_PERSISTED_PNG_BYTES || !bytes.starts_with(PNG_MAGIC) {
        return Err(String::from("invalid_png_bytes"));
    }
    let payload = json!({
        "schema_version": "v4",
        "site_id": site_id,
        "sha256": sha256,
        "bytes": bytes.len(),
        "captured_at_utc": captured_at_utc,
        "png_base64": BASE64_STANDARD.encode(bytes),
    });
    serde_json::to_string(&payload).map_err(|e| format!("encode_png_json_error: {e}"))
}

pub fn decode_persisted_png_record(raw_json: &str) -> Option<(Vec<u8>, Option<String>)> {
    let val: Value = serde_json::from_str(raw_json).ok()?;
    let b64 = val.get("png_base64").and_then(Value::as_str)?;
    let bytes = BASE64_STANDARD.decode(b64.trim()).ok()?;
    if bytes.len() < 128 || bytes.len() > MAX_PERSISTED_PNG_BYTES || !bytes.starts_with(PNG_MAGIC) {
        return None;
    }
    let sha = val
        .get("sha256")
        .and_then(Value::as_str)
        .map(str::to_string);
    Some((bytes, sha))
}

async fn persist_captured_site_png(
    db: &DbHandle,
    site_id: &str,
    bytes: &[u8],
    sha256: &str,
    captured_at_utc: &str,
) {
    let Some(key) = png_kv_key(site_id) else {
        return;
    };
    if let Ok(payload_json) = encode_persisted_png_record(site_id, bytes, sha256, captured_at_utc) {
        let _ = db.upsert_threat_telemetry_kv(&key, &payload_json).await;
    }
}

pub async fn load_captured_site_png_bytes(
    db: &DbHandle,
    capture_dir: &Path,
    site_id: &str,
    expected_sha256: Option<&str>,
) -> Option<Vec<u8>> {
    if !is_safe_site_id(site_id) {
        return None;
    }
    let expected = expected_sha256.map(str::trim).filter(|s| !s.is_empty());
    let local_path = capture_dir.join(format!("{site_id}.png"));
    let mut local_fallback: Option<Vec<u8>> = None;

    if let Ok(bytes) = tokio::fs::read(&local_path).await {
        if bytes.len() >= 128 && bytes.starts_with(PNG_MAGIC) {
            let matches_expected = match expected {
                Some(exp) => format!("sha256:{}", sha256_hex(&bytes)) == exp,
                None => true,
            };
            if matches_expected {
                return Some(bytes);
            }
            local_fallback = Some(bytes);
        }
    }

    if let Some(key) = png_kv_key(site_id) {
        let sql = format!(
            "SELECT value::text FROM state_kv WHERE key = {} LIMIT 1",
            fdai_adapter_postgres::pg_quote_literal(&key)
        );
        if let Ok(qr) = db.query_single_readonly(&sql).await {
            if let Some(row) = qr.rows.first() {
                let raw = cell_str(row, 0);
                if let Some((bytes, _sha)) = decode_persisted_png_record(&raw) {
                    if tokio::fs::create_dir_all(capture_dir).await.is_ok() {
                        // fdai-ignore: fdai-ql/rust-unrestricted-upload reason=is_safe_site_id limits the name; only a size-limited PNG is stored
                        let _ = tokio::fs::write(&local_path, &bytes).await;
                    }
                    return Some(bytes);
                }
            }
        }
    }

    local_fallback
}

pub async fn run_site_login_capture_scan(
    db: &DbHandle,
    self_base_url: &str,
    capture_dir: &Path,
    include_demo: bool,
) -> SiteLoginCaptureSnapshot {
    let chromium = find_chromium_binary();
    let chromium_available = chromium.is_some();
    let chromium_binary_label = chromium
        .as_ref()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| String::from("unavailable"));

    let mut candidates = discover_ontology_sites(db, self_base_url).await;
    let demo_examples_included = include_demo || candidates.is_empty();
    if demo_examples_included {
        candidates.extend(build_demo_candidates(self_base_url));
    }

    let mut items = Vec::with_capacity(candidates.len());
    for cand in candidates {
        if !is_allowed_probe_url(&cand.target_url, self_base_url) {
            continue;
        }
        let http = fetch_http_snapshot(&cand.target_url, self_base_url).await;
        let (
            status,
            status_label_ko,
            status_label_en,
            health_score,
            login_surface_detected,
            sso_detected,
            security_headers,
            verdict_ko,
            verdict_en,
            findings,
        ) = evaluate_login_screen(&http, &cand.target_url);

        let captured_at_utc = now_iso8601_utc();
        let file_name = format!("{}.png", cand.site_id);
        let dest_png = capture_dir.join(&file_name);
        let (capture_state, screenshot_file, screenshot_sha256, screenshot_bytes, screenshot_api_url) =
            if let Some(bin) = chromium.as_deref() {
                match capture_screenshot_png(bin, &cand.target_url, &dest_png).await {
                    Ok((png_bytes, sha)) => {
                        let len = png_bytes.len() as u64;
                        persist_captured_site_png(
                            db,
                            &cand.site_id,
                            &png_bytes,
                            &sha,
                            &captured_at_utc,
                        )
                        .await;
                        (
                            String::from("captured"),
                            Some(file_name),
                            Some(sha),
                            len,
                            Some(format!(
                                "/api/v1/evidence/site-login-captures/{}/screenshot.png",
                                cand.site_id
                            )),
                        )
                    }
                    Err(err) => (
                        format!("capture_failed:{err}"),
                        None,
                        None,
                        0,
                        None,
                    ),
                }
            } else {
                (String::from("browser_unavailable"), None, None, 0, None)
            };

        items.push(SiteLoginCaptureItem {
            site_id: cand.site_id,
            display_name_ko: cand.display_name_ko,
            display_name_en: cand.display_name_en,
            target_url: cand.target_url,
            display_host: cand.display_host,
            resource_type: cand.resource_type,
            source_kind: cand.source_kind,
            status,
            status_label_ko,
            status_label_en,
            health_score,
            http_status: http.http_status,
            latency_ms: http.latency_ms,
            login_surface_detected,
            sso_detected,
            security_headers,
            verdict_ko,
            verdict_en,
            findings,
            capture_state,
            screenshot_file,
            screenshot_sha256,
            screenshot_bytes,
            screenshot_api_url,
            captured_at_utc,
        });
    }

    let healthy_count = items.iter().filter(|i| i.status == "healthy").count();
    let warning_count = items.iter().filter(|i| i.status == "warning").count();
    let issue_count = items.iter().filter(|i| i.status == "issue").count();
    let snapshot = SiteLoginCaptureSnapshot {
        schema_version: String::from("v4"),
        measurement_state: String::from("measured"),
        captured_at_utc: now_iso8601_utc(),
        chromium_available,
        chromium_binary_label,
        total_sites: items.len(),
        healthy_count,
        warning_count,
        issue_count,
        demo_examples_included,
        items,
    };

    if let Ok(json_str) = serde_json::to_string(&snapshot) {
        let _ = db
            .upsert_threat_telemetry_kv(SITE_LOGIN_CAPTURES_KV_KEY, &json_str)
            .await;
        if tokio::fs::create_dir_all(capture_dir).await.is_ok() {
            let _ = tokio::fs::write(capture_dir.join("snapshot.json"), json_str).await;
        }
    }

    snapshot
}

pub async fn load_latest_site_login_captures(
    db: &DbHandle,
    capture_dir: &Path,
) -> Value {
    let sql = format!(
        "SELECT value::text FROM state_kv WHERE key = '{}' LIMIT 1",
        SITE_LOGIN_CAPTURES_KV_KEY
    );
    if let Ok(qr) = db.query_single_readonly(&sql).await {
        if let Some(row) = qr.rows.first() {
            let raw = cell_str(row, 0);
            if let Ok(val) = serde_json::from_str::<Value>(&raw) {
                return val;
            }
        }
    }

    let local_snap = capture_dir.join("snapshot.json");
    if let Ok(raw) = tokio::fs::read_to_string(&local_snap).await {
        if let Ok(val) = serde_json::from_str::<Value>(&raw) {
            return val;
        }
    }

    let chromium_available = find_chromium_binary().is_some();
    json!({
        "schema_version": "v4",
        "measurement_state": "not_measured",
        "captured_at_utc": "",
        "chromium_available": chromium_available,
        "chromium_binary_label": if chromium_available { "chromium-headless" } else { "unavailable" },
        "total_sites": 0,
        "healthy_count": 0,
        "warning_count": 0,
        "issue_count": 0,
        "demo_examples_included": true,
        "items": [],
        "available_demo_sites": demo_sites::DEMO_LOGIN_SITES.iter().map(|d| json!({
            "site_id": d.site_id,
            "display_name_ko": d.display_name_ko,
            "display_name_en": d.display_name_en,
            "path": d.path
        })).collect::<Vec<_>>()
    })
}

pub async fn load_captured_site_pngs(
    db: &DbHandle,
    snapshot: &Value,
    capture_dir: &Path,
) -> Vec<(String, Vec<u8>)> {
    let mut assets = Vec::new();
    let Some(items) = snapshot.get("items").and_then(Value::as_array) else {
        return assets;
    };
    for item in items {
        let site_id = item
            .get("site_id")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let file = item
            .get("screenshot_file")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if !is_safe_site_id(site_id) || file.is_empty() || file.contains('/') || file.contains("..") {
            continue;
        }
        let expected_sha = item.get("screenshot_sha256").and_then(Value::as_str);
        if let Some(bytes) = load_captured_site_png_bytes(db, capture_dir, site_id, expected_sha).await
        {
            assets.push((format!("captures/{site_id}.png"), bytes));
        }
    }
    assets
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_url_rejects_local_lookalike_and_disguised_local_hosts() {
        let base = "http://127.0.0.1:5290";
        for url in [
            "https://portal.example.com@127.0.0.1/login",
            "https://portal.example.com:x@169.254.169.254/metadata/instance",
            "https://portal.example.com\\@127.0.0.1/login",
            "https://[::1]/login",
            "https://[::ffff:169.254.169.254]/login",
            "https://2130706433/login",
            "https://0x7f.0.0.1/login",
            "https://127.1/login",
        ] {
            assert!(!is_allowed_probe_url(url, base), "{url}");
        }
        assert!(is_allowed_probe_url("https://portal.example.com?next=/a@b", base));
    }

    #[test]
    fn ssrf_guard_allows_only_self_demo_or_public_https() {
        let base = "http://127.0.0.1:5290";
        assert!(is_allowed_probe_url(
            "http://127.0.0.1:5290/demo-sites/login/portal-healthy",
            base
        ));
        assert!(!is_allowed_probe_url("http://127.0.0.1:5290/api/v1/evidence/audit", base));
        assert!(!is_allowed_probe_url("http://169.254.169.254/metadata/instance", base));
        assert!(!is_allowed_probe_url("https://169.254.169.254/metadata/instance", base));
        assert!(!is_allowed_probe_url("https://172.16.0.10/login", base));
        assert!(!is_allowed_probe_url("https://172.31.255.1/login", base));
        assert!(!is_allowed_probe_url("https://localhost/login", base));
        assert!(!is_allowed_probe_url(
            "https://ca-fdai-core.internal.salmonmeadow.koreacentral.azurecontainerapps.io",
            base
        ));
        assert!(is_allowed_probe_url(
            "https://fdai-demo-portal-healthy.azurewebsites.net",
            base
        ));
        assert!(is_allowed_probe_url("https://portal.example.com/login", base));
        assert_eq!(
            resolve_redirect_url("https://portal.example.com/", "/login").as_deref(),
            Some("https://portal.example.com/login")
        );
    }

    #[test]
    fn evaluator_distinguishes_healthy_weak_and_outage_login_screens() {
        let mut healthy_headers = HashMap::new();
        healthy_headers.insert(String::from("strict-transport-security"), String::from("max-age=31536000"));
        healthy_headers.insert(String::from("content-security-policy"), String::from("default-src 'self'; frame-ancestors 'none'"));
        healthy_headers.insert(String::from("x-frame-options"), String::from("DENY"));
        healthy_headers.insert(String::from("x-content-type-options"), String::from("nosniff"));
        healthy_headers.insert(String::from("referrer-policy"), String::from("strict-origin-when-cross-origin"));

        let healthy = evaluate_login_screen(
            &HttpProbeOutput {
                http_status: 200,
                latency_ms: 14,
                headers: healthy_headers,
                body_text: String::from("<main data-login-mode=\"entra-sso-mfa\">Microsoft Entra ID SSO 로그인</main>"),
                transport_error: None,
            },
            "http://127.0.0.1:5290/demo-sites/login/portal-healthy",
        );
        assert_eq!(healthy.0, "healthy");
        assert!(healthy.3 >= 95);

        let weak = evaluate_login_screen(
            &HttpProbeOutput {
                http_status: 200,
                latency_ms: 18,
                headers: HashMap::new(),
                body_text: String::from("<form action=\"http://legacy.local/login\"><input type=\"password\"></form>DEBUG MODE: enabled Default admin hint"),
                transport_error: None,
            },
            "http://127.0.0.1:5290/demo-sites/login/admin-exposed-login",
        );
        assert_eq!(weak.0, "issue");
        assert!(weak.3 < 50);
        assert!(weak.9.len() >= 3);

        let broken = evaluate_login_screen(
            &HttpProbeOutput {
                http_status: 503,
                latency_ms: 22,
                headers: HashMap::new(),
                body_text: String::from("HTTP 503 AADSTS50011 Redirect URI Mismatch"),
                transport_error: None,
            },
            "http://127.0.0.1:5290/demo-sites/login/partner-sso-broken",
        );
        assert_eq!(broken.0, "issue");
        assert!(broken.3 <= 20);
    }

    #[test]
    fn chromium_args_include_readonly_container_and_sandbox_flags() {
        let profile = Path::new("/tmp/fdai-chromium-profile-test");
        let dest = Path::new("/tmp/fdai-site-login-captures/portal-healthy.png");
        let args = build_chromium_capture_args(
            Path::new("/usr/bin/chromium"),
            profile,
            "http://127.0.0.1:5290/demo-sites/login/portal-healthy",
            dest,
        );
        assert!(args.iter().any(|a| a == "--headless=new"));
        assert!(args.iter().any(|a| a == "--no-sandbox"));
        assert!(args.iter().any(|a| a == "--disable-setuid-sandbox"));
        assert!(args.iter().any(|a| a == "--disable-dev-shm-usage"));
        assert!(args
            .iter()
            .any(|a| a == "--user-data-dir=/tmp/fdai-chromium-profile-test/user-data"));
        assert!(args
            .iter()
            .any(|a| a == "--crash-dumps-dir=/tmp/fdai-chromium-profile-test/crashes"));
        assert!(args
            .iter()
            .any(|a| a == "--screenshot=/tmp/fdai-site-login-captures/portal-healthy.png"));

        let hs_args = build_chromium_capture_args(
            Path::new("/opt/chrome-headless-shell"),
            profile,
            "https://portal.example.com/login",
            dest,
        );
        assert!(!hs_args.iter().any(|a| a == "--headless=new"));
    }

    #[test]
    fn persisted_png_record_roundtrips_and_rejects_invalid_bytes() {
        let mut fake_png = Vec::from(*PNG_MAGIC);
        fake_png.extend_from_slice(&[0x42; 256]);
        let sha = format!("sha256:{}", sha256_hex(&fake_png));
        let encoded = encode_persisted_png_record(
            "portal-healthy",
            &fake_png,
            &sha,
            "2026-12-17T00:00:00Z",
        )
        .expect("valid png should encode");
        let (decoded, decoded_sha) =
            decode_persisted_png_record(&encoded).expect("valid record should decode");
        assert_eq!(decoded, fake_png);
        assert_eq!(decoded_sha.as_deref(), Some(sha.as_str()));

        assert!(encode_persisted_png_record(
            "portal-healthy",
            b"not-a-png-payload",
            &sha,
            "2026-12-17T00:00:00Z"
        )
        .is_err());
        assert_eq!(png_kv_key("../bad"), None);
        assert_eq!(
            png_kv_key("onto-app-01").as_deref(),
            Some("runtime:evidence:site-login-captures:png:onto-app-01")
        );
    }

    #[test]
    fn default_capture_dir_falls_back_to_temp_when_repo_root_unwritable() {
        let missing = Path::new("/nonexistent-fdai-readonly-root");
        let resolved = default_capture_dir(missing);
        if env::var("FDAI_SITE_CAPTURE_DIR")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .is_none()
        {
            assert_eq!(resolved, env::temp_dir().join("fdai-site-login-captures"));
        }
    }
}
