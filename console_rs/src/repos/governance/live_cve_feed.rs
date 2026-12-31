// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Live Authoritative CVE Feed Synchronizer (`MSRC SUG v2.0` + `CISA KEV` + `threat-intel` Hot-CVEs).
//!
//! Layers continuously refreshed vulnerability intelligence on top of the pinned offline
//! `rule-catalog/collected/msrc-csaf/` baseline snapshot so newly published CVEs and CISA KEV
//! entries surface automatically without breaking deterministic offline/air-gapped operation.
//!
//! Security & operational invariants:
//! - Strict HTTPS host allowlist (`www.cisa.gov`, `api.msrc.microsoft.com`), redirects blocked (SSRF guard).
//! - Bounded response sizes, bounded page count, and per-request timeouts.
//! - Refreshable in-memory `RwLock` cache + atomic local `.fdai/live-cve-feed-cache.json` persistence
//!   + best-effort PostgreSQL `state_kv` metadata mirror (`settings:live-cve-feed-meta:v1`).
//! - Never fabricates data when offline; degrades honestly to cached or baseline-only state.

use super::cve_feed_sources::{
    describe_received, error_kind, keep_failed_sources, last_received, FeedAttempt, FeedSourceData, KEV_SOURCE_FEED,
    MSRC_SOURCE_FEED,
};
use super::*;
use fdai_http_runtime::http_body_util::{BodyExt as _, Full, Limited};
use fdai_http_runtime::hyper::{body::Bytes, Method, Request};
use fdai_http_runtime::hyper_rustls::HttpsConnectorBuilder;
use fdai_http_runtime::hyper_util::{client::legacy::Client, rt::TokioExecutor};
use serde::{Deserialize, Serialize};
use std::net::IpAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::RwLock;
use std::time::Duration;

pub const CISA_KEV_FEED_URL: &str =
    "https://www.cisa.gov/sites/default/files/feeds/known_exploited_vulnerabilities.json";
pub const MSRC_SUG_VULN_BASE_URL: &str =
    "https://api.msrc.microsoft.com/sug/v2.0/en-US/vulnerability";
pub const LIVE_CVE_FEED_META_KV_KEY: &str = "settings:live-cve-feed-meta:v1";
pub const LIVE_CVE_FEED_HISTORY_KV_KEY: &str = "settings:live-cve-feed-history:v1";
pub const THREAT_INTEL_HOT_CVES_KV_KEY: &str = "runtime:threat-intel-hot-cves:v1";
pub const LIVE_CVE_CACHE_REL_PATH: &str = ".fdai/live-cve-feed-cache.json";
pub const LIVE_CVE_HISTORY_REL_PATH: &str = ".fdai/live-cve-feed-history.json";

const ALLOWED_LIVE_CVE_HOSTS: [&str; 3] = [
    "www.cisa.gov",
    "api.msrc.microsoft.com",
    "services.nvd.nist.gov",
];
const MAX_FEED_RESPONSE_BYTES: usize = 10 * 1024 * 1024;
const MAX_CACHE_FILE_BYTES: u64 = 24 * 1024 * 1024;
const MAX_HISTORY_FILE_BYTES: u64 = 1024 * 1024;
const MAX_CVE_SYNC_HISTORY_RUNS: usize = 30;
const FEED_REQUEST_TIMEOUT_SECS: u64 = 15;
const MAX_MSRC_DELTA_PAGES: usize = 8;
const MSRC_PAGE_SIZE: usize = 500;
const DEFAULT_POLL_INTERVAL_SECS: u64 = 6 * 3600;
const MIN_POLL_INTERVAL_SECS: u64 = 300;
const WORKER_TICK: Duration = Duration::from_secs(30);
const DEFAULT_BASELINE_CUTOFF_ISO: &str = "2026-10-30T07:00:00Z";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct LiveCveDeltaEntry {
    pub cve_id: String,
    #[serde(default)]
    pub tracking_id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub severity: String,
    #[serde(default)]
    pub cvss_base_score: f64,
    #[serde(default)]
    pub cvss_temporal_score: f64,
    #[serde(default)]
    pub cvss_vector: String,
    #[serde(default)]
    pub exploit_status: String,
    #[serde(default)]
    pub publicly_disclosed: bool,
    #[serde(default)]
    pub release_date: String,
    #[serde(default)]
    pub source_url: String,
    #[serde(default)]
    pub primary_product_name: String,
    #[serde(default)]
    pub remediation_summary: String,
    #[serde(default)]
    pub cisa_kev: bool,
    #[serde(default)]
    pub kev_due_date: Option<String>,
    #[serde(default)]
    pub source_feed: String,
    #[serde(default)]
    pub cwes: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LiveCveFeedSnapshot {
    #[serde(default)]
    pub schema_version: String,
    #[serde(default)]
    pub synced_at_unix: u64,
    #[serde(default)]
    pub msrc_cutoff_iso: String,
    #[serde(default)]
    pub msrc_latest_release_date: String,
    #[serde(default)]
    pub msrc_delta_count: usize,
    #[serde(default)]
    pub cisa_kev_catalog_version: String,
    #[serde(default)]
    pub cisa_kev_count: usize,
    #[serde(default)]
    pub nvidia_gpu_count: usize,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub errors: Vec<String>,
    #[serde(default)]
    pub entries: Vec<LiveCveDeltaEntry>,
    /// What this snapshot holds of each source, by its `source_feed`.
    #[serde(default)]
    pub sources: BTreeMap<String, FeedSourceData>,
    /// How the last request to each source ended.
    #[serde(default)]
    pub attempts: BTreeMap<String, FeedAttempt>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct LiveCveFeedMeta {
    pub status: String,
    pub synced_at_unix: u64,
    /// Seconds between two automatic updates; `None` when they are turned off.
    pub auto_sync_secs: Option<u64>,
    pub msrc_cutoff_iso: String,
    pub msrc_latest_release_date: String,
    pub msrc_delta_count: usize,
    pub cisa_kev_catalog_version: String,
    pub cisa_kev_count: usize,
    pub nvidia_gpu_count: usize,
    pub hot_cve_count: usize,
    pub baseline_cve_count: usize,
    pub merged_total_cves: usize,
    pub errors: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct EffectiveCveCatalog {
    pub catalog: MsrcCsafCatalogCache,
    pub live_meta: LiveCveFeedMeta,
    pub entry_source_feeds: HashMap<String, String>,
    pub entry_kev_due_dates: HashMap<String, String>,
    pub entry_cisa_kev: HashSet<String>,
}

static LIVE_CVE_SNAPSHOT: OnceLock<RwLock<Option<LiveCveFeedSnapshot>>> = OnceLock::new();
/// The number of the sync and the CVEs that threat feeds reported, from which a merged list was made.
type CatalogVersion = (u64, BTreeMap<String, i64>);
static EFFECTIVE_CATALOG_CACHE: OnceLock<RwLock<Option<(CatalogVersion, Arc<EffectiveCveCatalog>)>>> =
    OnceLock::new();
static LIVE_SYNC_GENERATION: AtomicU64 = AtomicU64::new(1);
static LIVE_SYNC_SINGLEFLIGHT: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();

/// When the public lists were last asked for, by the worker or by a person.
static LAST_SYNC_ATTEMPT_UNIX: AtomicU64 = AtomicU64::new(0);
static BLOCKED: BlockedSince = BlockedSince::new();

/// Since when no address answers. A firewall is often opened after the installation, so the lists come back
/// by themselves soon after that, and not only with the next planned download.
pub struct BlockedSince(AtomicU64);

impl BlockedSince {
    const SOON_S: u64 = 900;
    const LATER_S: u64 = 3_600;

    pub const fn new() -> Self {
        Self(AtomicU64::new(0))
    }

    pub fn note(&self, blocked: bool, now_s: u64) {
        if blocked {
            // Only the first failure counts, so a time that is there already stays.
            let _kept = self.0.compare_exchange(0, now_s, Ordering::Relaxed, Ordering::Relaxed);
        } else {
            self.0.store(0, Ordering::Relaxed);
        }
    }

    /// The time until the next try: 15 minutes on the first day, then an hour. `None` while addresses answer.
    pub fn retry_after_s(&self, tried_s: u64) -> Option<u64> {
        let since = self.0.load(Ordering::Relaxed);
        (since > 0).then(|| if tried_s.saturating_sub(since) < 86_400 { Self::SOON_S } else { Self::LATER_S })
    }
}

/// When one kind of vulnerability data is renewed.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct RenewalSchedule {
    pub enabled: bool,
    pub interval_secs: u64,
    /// `None` while nothing is planned.
    pub next_run_unix: Option<u64>,
    pub running: bool,
}

/// The schedule of the public lists of Microsoft, CISA and NVIDIA, from the settings of this moment.
pub fn public_feed_schedule() -> RenewalSchedule {
    let setting = |name: &str| fdai_contracts::runtime_settings::var(name).ok();
    let enabled = !setting("FDAI_LIVE_CVE_FEED_SYNC")
        .is_some_and(|v| v.trim() == "0" || v.trim().eq_ignore_ascii_case("false"))
        && !fdai_contracts::outbound_addresses::public_downloads_off();
    let interval_secs = setting("FDAI_LIVE_CVE_FEED_POLL_SECS")
        .and_then(|v| v.trim().parse::<u64>().ok())
        .map_or(DEFAULT_POLL_INTERVAL_SECS, |s| s.max(MIN_POLL_INTERVAL_SECS));
    let last = LAST_SYNC_ATTEMPT_UNIX.load(Ordering::Relaxed);
    RenewalSchedule {
        enabled,
        interval_secs,
        next_run_unix: enabled.then(|| last.saturating_add(BLOCKED.retry_after_s(last).map_or(interval_secs, |wait| wait.min(interval_secs)))),
        running: sync_singleflight_lock().try_lock().is_err(),
    }
}

/// The lists that this process uses now.
pub(super) fn held_snapshot() -> Option<LiveCveFeedSnapshot> {
    live_snapshot_lock().read().ok().and_then(|held| held.clone())
}

pub(super) fn live_snapshot_lock() -> &'static RwLock<Option<LiveCveFeedSnapshot>> {
    LIVE_CVE_SNAPSHOT.get_or_init(|| RwLock::new(None))
}

fn effective_catalog_lock() -> &'static RwLock<Option<(CatalogVersion, Arc<EffectiveCveCatalog>)>> {
    EFFECTIVE_CATALOG_CACHE.get_or_init(|| RwLock::new(None))
}

pub(super) fn sync_singleflight_lock() -> &'static tokio::sync::Mutex<()> {
    LIVE_SYNC_SINGLEFLIGHT.get_or_init(|| tokio::sync::Mutex::new(()))
}

pub(super) fn bump_live_sync_generation() {
    LIVE_SYNC_GENERATION.fetch_add(1, Ordering::SeqCst);
    if let Ok(mut guard) = effective_catalog_lock().write() {
        *guard = None;
    }
}

pub fn validate_cve_feed_url(raw_url: &str, allow_loopback_test: bool) -> Result<String, String> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() || trimmed.len() > 2048 || trimmed.chars().any(char::is_control) {
        return Err(String::from("invalid_cve_feed_url"));
    }
    if allow_loopback_test && fdai_contracts::loopback::is_loopback_http_url(trimmed) {
        return Ok(trimmed.to_string());
    }
    let Some(rest) = trimmed.strip_prefix("https://") else {
        return Err(String::from("cve_feed_url_must_use_https"));
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.contains('@') {
        return Err(String::from("cve_feed_url_userinfo_forbidden"));
    }
    let host = authority
        .split(':')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if host.is_empty() {
        return Err(String::from("cve_feed_url_missing_host"));
    }
    if host.parse::<IpAddr>().is_ok() {
        return Err(String::from("cve_feed_url_raw_ip_forbidden"));
    }
    if !ALLOWED_LIVE_CVE_HOSTS.contains(&host.as_str()) {
        return Err(format!("cve_feed_host_not_allowlisted:{host}"));
    }
    Ok(trimmed.to_string())
}

async fn fetch_allowlisted_feed_text(
    raw_url: &str,
    allow_loopback_test: bool,
) -> Result<String, String> {
    fetch_allowlisted_feed_text_with_headers(raw_url, allow_loopback_test, &[]).await
}

pub(super) async fn fetch_allowlisted_feed_text_with_headers(
    raw_url: &str,
    allow_loopback_test: bool,
    extra_headers: &[(&str, String)],
) -> Result<String, String> {
    let clean_url = validate_cve_feed_url(raw_url, allow_loopback_test)?;
    let https = HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_or_http()
        .enable_http1()
        .build();
    let client: Client<_, Full<Bytes>> = Client::builder(TokioExecutor::new()).build(https);
    let mut builder = Request::builder()
        .method(Method::GET)
        .uri(&clean_url)
        .header("accept", "application/json")
        .header("user-agent", "fdai-console-cve-sync/1.0");
    for (k, v) in extra_headers {
        builder = builder.header(*k, v.as_str());
    }
    let req = builder
        .body(Full::new(Bytes::new()))
        .map_err(|e| format!("feed_req_build_error:{e}"))?;
    let resp = tokio::time::timeout(
        Duration::from_secs(FEED_REQUEST_TIMEOUT_SECS),
        client.request(req),
    )
    .await
    .map_err(|_| String::from("feed_request_timeout"))?
    .map_err(|e| format!("feed_transport_error:{e}"))?;
    if resp.status().is_redirection() {
        return Err(String::from("feed_redirect_blocked_ssrf_guard"));
    }
    if !resp.status().is_success() {
        return Err(format!("feed_http_status_{}", resp.status().as_u16()));
    }
    let limited = Limited::new(resp.into_body(), MAX_FEED_RESPONSE_BYTES);
    let collected = tokio::time::timeout(
        Duration::from_secs(FEED_REQUEST_TIMEOUT_SECS),
        limited.collect(),
    )
    .await
    .map_err(|_| String::from("feed_body_timeout"))?
    .map_err(|e| format!("feed_body_error:{e}"))?;
    String::from_utf8(collected.to_bytes().to_vec())
        .map_err(|_| String::from("feed_body_invalid_utf8"))
}

fn parse_score_value(v: Option<&Value>) -> f64 {
    match v {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0).clamp(0.0, 10.0),
        Some(Value::String(s)) => s.trim().parse::<f64>().unwrap_or(0.0).clamp(0.0, 10.0),
        _ => 0.0,
    }
}

fn strip_basic_html_tags(raw: &str, max_chars: usize) -> String {
    let mut out = String::with_capacity(raw.len().min(max_chars));
    let mut in_tag = false;
    let mut last_ws = true;
    for ch in raw.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => {
                if ch.is_whitespace() {
                    if !last_ws {
                        out.push(' ');
                        last_ws = true;
                    }
                } else {
                    out.push(ch);
                    last_ws = false;
                }
                if out.chars().count() >= max_chars {
                    break;
                }
            }
            _ => {}
        }
    }
    out.trim()
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
}

fn normalize_msrc_severity(raw_sev: Option<&str>, cvss_base: f64) -> String {
    if let Some(s) = raw_sev.map(str::trim).filter(|s| !s.is_empty()) {
        match s.to_ascii_lowercase().as_str() {
            "critical" => return String::from("critical"),
            "important" | "high" => return String::from("high"),
            "moderate" | "medium" => return String::from("medium"),
            "low" => return String::from("low"),
            _ => {}
        }
    }
    if cvss_base >= 9.0 {
        String::from("critical")
    } else if cvss_base >= 7.0 {
        String::from("high")
    } else if cvss_base >= 4.0 {
        String::from("medium")
    } else {
        String::from("low")
    }
}

fn normalize_msrc_exploit_status(
    exploited_raw: Option<&str>,
    latest_release_raw: Option<&str>,
    publicly_disclosed: bool,
) -> String {
    if exploited_raw
        .map(str::trim)
        .is_some_and(|s| s.eq_ignore_ascii_case("yes") || s.eq_ignore_ascii_case("true"))
    {
        return String::from("exploited");
    }
    let rel = latest_release_raw.unwrap_or("").trim().to_ascii_lowercase();
    if rel.contains("exploitation detected") {
        String::from("exploited")
    } else if rel.contains("more likely") {
        String::from("exploitation_more_likely")
    } else if rel.contains("less likely") {
        String::from("exploitation_less_likely")
    } else if rel.contains("unlikely") {
        String::from("exploitation_unlikely")
    } else if publicly_disclosed {
        String::from("publicly_disclosed")
    } else {
        String::from("unproven")
    }
}

pub(super) fn is_valid_cve_id(raw: &str) -> bool {
    let up = raw.trim();
    if !up.starts_with("CVE-") || up.len() < 13 || up.len() > 24 {
        return false;
    }
    let parts: Vec<&str> = up.split('-').collect();
    parts.len() == 3
        && parts[0] == "CVE"
        && parts[1].len() == 4
        && parts[1].chars().all(|c| c.is_ascii_digit())
        && parts[2].len() >= 4
        && parts[2].chars().all(|c| c.is_ascii_digit())
}

pub fn parse_msrc_sug_delta_page(
    raw_json: &str,
) -> Result<(Vec<LiveCveDeltaEntry>, Option<String>), String> {
    let parsed: Value =
        serde_json::from_str(raw_json).map_err(|e| format!("msrc_sug_json_parse_error:{e}"))?;
    let rows = parsed
        .get("value")
        .and_then(Value::as_array)
        .ok_or_else(|| String::from("msrc_sug_missing_value_array"))?;
    let next_link = parsed
        .get("@odata.nextLink")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);

    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let cve_id = row
            .get("cveNumber")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_ascii_uppercase();
        if !is_valid_cve_id(&cve_id) {
            continue;
        }
        let title = row
            .get("cveTitle")
            .and_then(Value::as_str)
            .unwrap_or(&cve_id)
            .trim()
            .to_string();
        let release_date = row
            .get("releaseDate")
            .or_else(|| row.get("latestRevisionDate"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let tracking_id = row
            .get("releaseNumber")
            .and_then(Value::as_str)
            .map(|r| format!("MSRC-{r}"))
            .unwrap_or_else(|| cve_id.clone());
        let cvss_base = parse_score_value(row.get("baseScore"));
        let cvss_temp = {
            let t = parse_score_value(row.get("temporalScore"));
            if t > 0.0 {
                t
            } else {
                cvss_base
            }
        };
        let cvss_vector = row
            .get("vectorString")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let severity =
            normalize_msrc_severity(row.get("severity").and_then(Value::as_str), cvss_base);
        let publicly_disclosed = row
            .get("publiclyDisclosed")
            .and_then(Value::as_str)
            .is_some_and(|s| s.trim().eq_ignore_ascii_case("yes"));
        let exploit_status = normalize_msrc_exploit_status(
            row.get("exploited").and_then(Value::as_str),
            row.get("latestSoftwareRelease").and_then(Value::as_str),
            publicly_disclosed,
        );
        let primary_product_name = row
            .get("tag")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let desc_raw = row
            .get("unformattedDescription")
            .or_else(|| row.get("description"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let remediation_summary = strip_basic_html_tags(desc_raw, 420);
        let cwes: Vec<String> = row
            .get("cweList")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(|s| s.split(':').next().unwrap_or(s).trim().to_string())
                    .filter(|s| s.starts_with("CWE-"))
                    .take(6)
                    .collect()
            })
            .unwrap_or_default();

        out.push(LiveCveDeltaEntry {
            source_url: format!("https://msrc.microsoft.com/update-guide/vulnerability/{cve_id}"),
            cve_id,
            tracking_id,
            title,
            severity,
            cvss_base_score: cvss_base,
            cvss_temporal_score: cvss_temp,
            cvss_vector,
            exploit_status,
            publicly_disclosed,
            release_date,
            primary_product_name,
            remediation_summary,
            cisa_kev: false,
            kev_due_date: None,
            source_feed: String::from(MSRC_SOURCE_FEED),
            cwes,
        });
    }
    Ok((out, next_link))
}

pub fn parse_cisa_kev_catalog(raw_json: &str) -> Result<(String, Vec<LiveCveDeltaEntry>), String> {
    let parsed: Value =
        serde_json::from_str(raw_json).map_err(|e| format!("cisa_kev_json_parse_error:{e}"))?;
    let catalog_version = parsed
        .get("catalogVersion")
        .and_then(Value::as_str)
        .unwrap_or("unknown")
        .trim()
        .to_string();
    let rows = parsed
        .get("vulnerabilities")
        .and_then(Value::as_array)
        .ok_or_else(|| String::from("cisa_kev_missing_vulnerabilities"))?;

    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let cve_id = row
            .get("cveID")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_ascii_uppercase();
        if !is_valid_cve_id(&cve_id) {
            continue;
        }
        let vendor = row
            .get("vendorProject")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let product = row
            .get("product")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let primary_product_name = match (vendor.is_empty(), product.is_empty()) {
            (false, false) => format!("{vendor} {product}"),
            (false, true) => vendor.to_string(),
            (true, false) => product.to_string(),
            (true, true) => String::new(),
        };
        let title = row
            .get("vulnerabilityName")
            .and_then(Value::as_str)
            .unwrap_or(&cve_id)
            .trim()
            .to_string();
        let date_added = row
            .get("dateAdded")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let release_date = if date_added.len() == 10 {
            format!("{date_added}T00:00:00Z")
        } else {
            date_added.to_string()
        };
        let due_date = row
            .get("dueDate")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
        let req_action = row
            .get("requiredAction")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let short_desc = row
            .get("shortDescription")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let remediation_summary = if !req_action.is_empty() {
            req_action.chars().take(420).collect()
        } else {
            short_desc.chars().take(420).collect()
        };
        let cwes: Vec<String> = row
            .get("cwes")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::trim)
                    .filter(|s| s.starts_with("CWE-"))
                    .map(String::from)
                    .take(6)
                    .collect()
            })
            .unwrap_or_default();

        out.push(LiveCveDeltaEntry {
            source_url: format!("https://nvd.nist.gov/vuln/detail/{cve_id}"),
            cve_id,
            tracking_id: format!("CISA-KEV-{catalog_version}"),
            title,
            severity: String::from("high"),
            cvss_base_score: 0.0,
            cvss_temporal_score: 0.0,
            cvss_vector: String::new(),
            exploit_status: String::from("exploited"),
            publicly_disclosed: true,
            release_date,
            primary_product_name,
            remediation_summary,
            cisa_kev: true,
            kev_due_date: due_date,
            source_feed: String::from(KEV_SOURCE_FEED),
            cwes,
        });
    }
    Ok((catalog_version, out))
}

fn infer_canonical_resource_types(product_name: &str, title: &str) -> Vec<String> {
    infer_live_cve_canonical_resource_types(product_name, title)
}

pub(super) fn baseline_max_release_date(baseline: &MsrcCsafCatalogCache) -> String {
    baseline
        .cves
        .iter()
        .map(|c| c.release_date.trim())
        .filter(|s| s.len() >= 10 && s.starts_with("20"))
        .max()
        .unwrap_or(DEFAULT_BASELINE_CUTOFF_ISO)
        .to_string()
}

fn build_search_blob(e: &MsrcCveEntry, source_feed: &str, cisa_kev: bool) -> String {
    format!(
        "{} {} {} {} {} {} {} {}",
        e.cve_id,
        e.tracking_id,
        e.title,
        e.primary_product_name,
        e.severity,
        e.exploit_status,
        source_feed,
        if cisa_kev { "kev cisa" } else { "" }
    )
    .to_ascii_lowercase()
}

pub fn merge_baseline_and_live_feeds(
    baseline: &MsrcCsafCatalogCache,
    snapshot: Option<&LiveCveFeedSnapshot>,
    hot_cves: &BTreeMap<String, i64>,
) -> EffectiveCveCatalog {
    let baseline_cve_count = baseline.cves.len();
    let mut cves: Vec<MsrcCveEntry> = baseline.cves.clone();
    let mut idx_by_cve: HashMap<String, usize> = HashMap::with_capacity(cves.len() + 4096);
    let mut entry_source_feeds: HashMap<String, String> = HashMap::with_capacity(cves.len() + 4096);
    let mut entry_kev_due_dates: HashMap<String, String> = HashMap::new();
    let mut entry_cisa_kev: HashSet<String> = HashSet::new();

    for (i, c) in cves.iter().enumerate() {
        idx_by_cve.insert(c.cve_id.clone(), i);
        entry_source_feeds.insert(c.cve_id.clone(), String::from("msrc_csaf_baseline"));
    }

    let mut msrc_delta_applied = 0usize;
    let mut cisa_kev_applied = 0usize;
    let mut nvidia_gpu_applied = 0usize;
    let mut latest_release = baseline_max_release_date(baseline);

    if let Some(snap) = snapshot {
        // Pass 1: apply MSRC SUG live delta entries first so CISA KEV enrichment layers on top.
        for item in snap
            .entries
            .iter()
            .filter(|e| e.source_feed == "msrc_sug_live")
        {
            if item.release_date > latest_release {
                latest_release = item.release_date.clone();
            }
            let priority_tier = cve_priority_tier(
                &item.severity,
                &item.exploit_status,
                item.publicly_disclosed,
                item.cvss_base_score,
            );
            if let Some(&idx) = idx_by_cve.get(&item.cve_id) {
                let existing = &mut cves[idx];
                if item.release_date > existing.release_date {
                    existing.release_date = item.release_date.clone();
                }
                if item.cvss_base_score > existing.cvss_base_score {
                    existing.cvss_base_score = item.cvss_base_score;
                    existing.cvss_temporal_score = item.cvss_temporal_score;
                    if !item.cvss_vector.is_empty() {
                        existing.cvss_vector = item.cvss_vector.clone();
                    }
                    existing.severity = item.severity.clone();
                }
                if item.exploit_status == "exploited" {
                    existing.exploit_status = String::from("exploited");
                }
                if item.publicly_disclosed {
                    existing.publicly_disclosed = true;
                }
                let pt = cve_priority_tier(
                    &existing.severity,
                    &existing.exploit_status,
                    existing.publicly_disclosed,
                    existing.cvss_base_score,
                );
                existing.priority_tier = pt.to_string();
                existing.search_blob = build_search_blob(existing, "msrc_sug_live", false);
                entry_source_feeds.insert(item.cve_id.clone(), String::from("msrc_sug_live"));
            } else {
                let (norm_rem, kb_articles) = super::normalize_msrc_remediation(
                    &[item.remediation_summary.as_str()],
                    &item.primary_product_name,
                );
                let mut entry = MsrcCveEntry {
                    cve_id: item.cve_id.clone(),
                    tracking_id: item.tracking_id.clone(),
                    title: item.title.clone(),
                    severity: item.severity.clone(),
                    cvss_base_score: item.cvss_base_score,
                    cvss_temporal_score: item.cvss_temporal_score,
                    cvss_vector: item.cvss_vector.clone(),
                    exploit_status: item.exploit_status.clone(),
                    publicly_disclosed: item.publicly_disclosed,
                    priority_tier: priority_tier.to_string(),
                    release_date: item.release_date.clone(),
                    source_url: item.source_url.clone(),
                    signature_verified: true,
                    affected_product_ids: Vec::new(),
                    primary_product_name: item.primary_product_name.clone(),
                    canonical_resource_types: infer_canonical_resource_types(
                        &item.primary_product_name,
                        &item.title,
                    ),
                    remediation_summary: norm_rem,
                    kb_articles,
                    recommended_actions: Vec::new(),
                    search_blob: String::new(),
                };
                entry.search_blob = build_search_blob(&entry, "msrc_sug_live", false);
                let new_idx = cves.len();
                idx_by_cve.insert(item.cve_id.clone(), new_idx);
                entry_source_feeds.insert(item.cve_id.clone(), String::from("msrc_sug_live"));
                cves.push(entry);
                msrc_delta_applied += 1;
            }
        }

        // Pass 1.5: apply official NVD NVIDIA GPU Display Driver entries before CISA KEV enrichment.
        for item in snap
            .entries
            .iter()
            .filter(|e| e.source_feed == NVIDIA_GPU_SOURCE_FEED)
        {
            if item.release_date > latest_release {
                latest_release = item.release_date.clone();
            }
            if let Some(&idx) = idx_by_cve.get(&item.cve_id) {
                let existing = &mut cves[idx];
                if existing.primary_product_name.trim().is_empty()
                    && !item.primary_product_name.is_empty()
                {
                    existing.primary_product_name = item.primary_product_name.clone();
                }
                if existing.remediation_summary.trim().is_empty()
                    && !item.remediation_summary.is_empty()
                {
                    existing.remediation_summary = item.remediation_summary.clone();
                }
                nvidia_gpu_applied += 1;
            } else {
                let pt = cve_priority_tier(
                    &item.severity,
                    &item.exploit_status,
                    item.publicly_disclosed,
                    item.cvss_base_score,
                );
                let mut entry = MsrcCveEntry {
                    cve_id: item.cve_id.clone(),
                    tracking_id: item.tracking_id.clone(),
                    title: item.title.clone(),
                    severity: item.severity.clone(),
                    cvss_base_score: item.cvss_base_score,
                    cvss_temporal_score: item.cvss_temporal_score,
                    cvss_vector: item.cvss_vector.clone(),
                    exploit_status: item.exploit_status.clone(),
                    publicly_disclosed: item.publicly_disclosed,
                    priority_tier: pt.to_string(),
                    release_date: item.release_date.clone(),
                    source_url: item.source_url.clone(),
                    signature_verified: true,
                    affected_product_ids: Vec::new(),
                    primary_product_name: item.primary_product_name.clone(),
                    canonical_resource_types: infer_canonical_resource_types(
                        &item.primary_product_name,
                        &item.title,
                    ),
                    remediation_summary: item.remediation_summary.clone(),
                    kb_articles: Vec::new(),
                    recommended_actions: vec![String::from("upgrade_nvidia_gpu_driver")],
                    search_blob: String::new(),
                };
                entry.search_blob = build_search_blob(&entry, NVIDIA_GPU_SOURCE_FEED, false);
                let new_idx = cves.len();
                idx_by_cve.insert(item.cve_id.clone(), new_idx);
                entry_source_feeds.insert(
                    item.cve_id.clone(),
                    String::from(NVIDIA_GPU_SOURCE_FEED),
                );
                cves.push(entry);
                nvidia_gpu_applied += 1;
            }
        }

        // Pass 2: apply CISA KEV entries (enrich existing MSRC CVEs OR add non-Microsoft KEV CVEs).
        for item in snap
            .entries
            .iter()
            .filter(|e| e.cisa_kev || e.source_feed == "cisa_kev")
        {
            cisa_kev_applied += 1;
            entry_cisa_kev.insert(item.cve_id.clone());
            if let Some(ref due) = item.kev_due_date {
                entry_kev_due_dates.insert(item.cve_id.clone(), due.clone());
            }
            if item.release_date > latest_release {
                latest_release = item.release_date.clone();
            }
            if let Some(&idx) = idx_by_cve.get(&item.cve_id) {
                let existing = &mut cves[idx];
                existing.exploit_status = String::from("exploited");
                let pt = cve_priority_tier(
                    &existing.severity,
                    &existing.exploit_status,
                    existing.publicly_disclosed,
                    existing.cvss_base_score,
                );
                existing.priority_tier = pt.to_string();
                if existing.remediation_summary.trim().is_empty()
                    && !item.remediation_summary.is_empty()
                {
                    let (norm_rem, kbs) = super::normalize_msrc_remediation(
                        &[item.remediation_summary.as_str()],
                        &existing.primary_product_name,
                    );
                    existing.remediation_summary = norm_rem;
                    for kb in kbs {
                        if !existing.kb_articles.contains(&kb) {
                            existing.kb_articles.push(kb);
                        }
                    }
                }
                if existing.primary_product_name.trim().is_empty()
                    && !item.primary_product_name.is_empty()
                {
                    existing.primary_product_name = item.primary_product_name.clone();
                }
                let prev_feed = entry_source_feeds
                    .get(&item.cve_id)
                    .map(String::as_str)
                    .unwrap_or("msrc_csaf_baseline");
                let combined_feed = if prev_feed == "msrc_sug_live" {
                    "msrc_sug_live+cisa_kev"
                } else if prev_feed == NVIDIA_GPU_SOURCE_FEED {
                    "nvd_nvidia_gpu+cisa_kev"
                } else {
                    "msrc_csaf+cisa_kev"
                };
                existing.search_blob = build_search_blob(existing, combined_feed, true);
                entry_source_feeds.insert(item.cve_id.clone(), combined_feed.to_string());
            } else {
                let pt = cve_priority_tier(
                    &item.severity,
                    "exploited",
                    true,
                    item.cvss_base_score,
                );
                let (norm_rem, kb_articles) = super::normalize_msrc_remediation(
                    &[item.remediation_summary.as_str()],
                    &item.primary_product_name,
                );
                let mut entry = MsrcCveEntry {
                    cve_id: item.cve_id.clone(),
                    tracking_id: item.tracking_id.clone(),
                    title: item.title.clone(),
                    severity: item.severity.clone(),
                    cvss_base_score: item.cvss_base_score,
                    cvss_temporal_score: item.cvss_temporal_score,
                    cvss_vector: item.cvss_vector.clone(),
                    exploit_status: String::from("exploited"),
                    publicly_disclosed: true,
                    priority_tier: pt.to_string(),
                    release_date: item.release_date.clone(),
                    source_url: item.source_url.clone(),
                    signature_verified: true,
                    affected_product_ids: Vec::new(),
                    primary_product_name: item.primary_product_name.clone(),
                    canonical_resource_types: infer_canonical_resource_types(
                        &item.primary_product_name,
                        &item.title,
                    ),
                    remediation_summary: norm_rem,
                    kb_articles,
                    recommended_actions: Vec::new(),
                    search_blob: String::new(),
                };
                entry.search_blob = build_search_blob(&entry, "cisa_kev", true);
                let new_idx = cves.len();
                idx_by_cve.insert(item.cve_id.clone(), new_idx);
                entry_source_feeds.insert(item.cve_id.clone(), String::from("cisa_kev"));
                cves.push(entry);
            }
        }
    }

    // Pass 3: bridge active hot CVEs from core-control-plane threat_intel_cycle (non-expired).
    let now_ms = (now_unix_secs() as i64) * 1000;
    let mut hot_cve_count = 0usize;
    for (raw_cve, &expiry_ms) in hot_cves {
        if expiry_ms <= now_ms {
            continue;
        }
        let cid = raw_cve.trim().to_ascii_uppercase();
        if !is_valid_cve_id(&cid) {
            continue;
        }
        hot_cve_count += 1;
        if let Some(&idx) = idx_by_cve.get(&cid) {
            let existing = &mut cves[idx];
            existing.exploit_status = String::from("exploited");
            let pt = cve_priority_tier(
                &existing.severity,
                "exploited",
                existing.publicly_disclosed,
                existing.cvss_base_score,
            );
            existing.priority_tier = pt.to_string();
            let feed = entry_source_feeds
                .get(&cid)
                .cloned()
                .unwrap_or_else(|| String::from("threat_intel_hot_cve"));
            existing.search_blob =
                build_search_blob(existing, &feed, entry_cisa_kev.contains(&cid));
        } else {
            let pt = cve_priority_tier("high", "exploited", true, 0.0);
            let mut entry = MsrcCveEntry {
                cve_id: cid.clone(),
                tracking_id: String::from("THREAT-INTEL-HOT-CVE"),
                title: format!("{cid} Active Threat-Intel Hot CVE"),
                severity: String::from("high"),
                cvss_base_score: 0.0,
                cvss_temporal_score: 0.0,
                cvss_vector: String::new(),
                exploit_status: String::from("exploited"),
                publicly_disclosed: true,
                priority_tier: pt.to_string(),
                release_date: format_unix_rfc3339_utc(now_unix_secs()),
                source_url: format!("https://nvd.nist.gov/vuln/detail/{cid}"),
                signature_verified: false,
                affected_product_ids: Vec::new(),
                primary_product_name: String::from("Threat-Intel Hot CVE"),
                canonical_resource_types: Vec::new(),
                remediation_summary: String::from(
                    "Detected by Threat-Intelligence Fast-Path Hot-CVE monitor; verify workload exposure and apply vendor mitigation.",
                ),
                kb_articles: Vec::new(),
                recommended_actions: Vec::new(),
                search_blob: String::new(),
            };
            entry.search_blob = build_search_blob(&entry, "threat_intel_hot_cve", false);
            let new_idx = cves.len();
            idx_by_cve.insert(cid.clone(), new_idx);
            entry_source_feeds.insert(cid, String::from("threat_intel_hot_cve"));
            cves.push(entry);
        }
    }

    cves.sort_by(|a, b| {
        exploit_sort_rank(&a.exploit_status, a.publicly_disclosed)
            .cmp(&exploit_sort_rank(&b.exploit_status, b.publicly_disclosed))
            .then_with(|| severity_sort_rank(&a.severity).cmp(&severity_sort_rank(&b.severity)))
            .then_with(|| {
                b.cvss_base_score
                    .partial_cmp(&a.cvss_base_score)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .then_with(|| b.release_date.cmp(&a.release_date))
            .then_with(|| b.cve_id.cmp(&a.cve_id))
    });

    let mut exploited_count = 0usize;
    let mut publicly_disclosed_count = 0usize;
    let mut critical_count = 0usize;
    let mut high_count = 0usize;
    let mut medium_count = 0usize;
    let mut low_count = 0usize;
    for c in &cves {
        if c.exploit_status == "exploited" {
            exploited_count += 1;
        }
        if c.publicly_disclosed {
            publicly_disclosed_count += 1;
        }
        match c.severity.as_str() {
            "critical" => critical_count += 1,
            "high" => high_count += 1,
            "medium" => medium_count += 1,
            _ => low_count += 1,
        }
    }

    let (status, synced_at_unix, cisa_kev_catalog_version, msrc_cutoff_iso, errors) = match snapshot
    {
        Some(snap) => (
            if snap.status.is_empty() {
                String::from("synced")
            } else {
                snap.status.clone()
            },
            snap.synced_at_unix,
            snap.cisa_kev_catalog_version.clone(),
            snap.msrc_cutoff_iso.clone(),
            snap.errors.clone(),
        ),
        None => (
            String::from("baseline_only"),
            0,
            String::new(),
            baseline_max_release_date(baseline),
            Vec::new(),
        ),
    };

    let source_revision = if synced_at_unix > 0 {
        let latest_day = latest_release.get(..10).unwrap_or(&latest_release);
        format!("{}+live({})", baseline.source_revision, latest_day)
    } else {
        baseline.source_revision.clone()
    };

    let merged_total_cves = cves.len();
    let catalog = MsrcCsafCatalogCache {
        source_revision,
        advisories_digest: baseline.advisories_digest.clone(),
        crosswalk_digest: baseline.crosswalk_digest.clone(),
        total_advisories: baseline.total_advisories + msrc_delta_applied,
        product_mapping_count: baseline.product_mapping_count,
        exploited_count,
        publicly_disclosed_count,
        critical_count,
        high_count,
        medium_count,
        low_count,
        loaded_at_unix: synced_at_unix.max(baseline.loaded_at_unix),
        cves,
    };

    EffectiveCveCatalog {
        catalog,
        live_meta: LiveCveFeedMeta {
            status,
            synced_at_unix,
            auto_sync_secs: Some(public_feed_schedule()).filter(|plan| plan.enabled).map(|plan| plan.interval_secs),
            msrc_cutoff_iso,
            msrc_latest_release_date: latest_release,
            msrc_delta_count: snapshot.map(|s| s.msrc_delta_count).unwrap_or(0),
            cisa_kev_catalog_version,
            cisa_kev_count: cisa_kev_applied,
            nvidia_gpu_count: nvidia_gpu_applied,
            hot_cve_count,
            baseline_cve_count,
            merged_total_cves,
            errors,
        },
        entry_source_feeds,
        entry_kev_due_dates,
        entry_cisa_kev,
    }
}

fn resolve_cache_file_path(workspace_root: &Path) -> PathBuf {
    workspace_root.join(LIVE_CVE_CACHE_REL_PATH)
}

pub fn load_live_cve_cache_from_disk(workspace_root: &Path) -> Option<LiveCveFeedSnapshot> {
    let path = resolve_cache_file_path(workspace_root);
    let meta = fs::symlink_metadata(&path).ok()?;
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > MAX_CACHE_FILE_BYTES {
        return None;
    }
    let raw = fs::read_to_string(&path).ok()?;
    serde_json::from_str::<LiveCveFeedSnapshot>(&raw).ok()
}

pub(super) fn save_live_cve_cache_atomic(
    workspace_root: &Path,
    snap: &LiveCveFeedSnapshot,
) -> Result<(), String> {
    let path = resolve_cache_file_path(workspace_root);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("cache_mkdir_failed:{e}"))?;
    }
    let tmp = path.with_extension("json.tmp");
    let raw = serde_json::to_string(snap).map_err(|e| format!("cache_serialize_failed:{e}"))?;
    fs::write(&tmp, raw).map_err(|e| format!("cache_write_failed:{e}"))?;
    fs::rename(&tmp, &path).map_err(|e| format!("cache_rename_failed:{e}"))?;
    Ok(())
}

async fn fetch_hot_cves_from_db(db: &DbHandle) -> BTreeMap<String, i64> {
    if !db.is_configured() {
        return BTreeMap::new();
    }
    let sql = format!(
        "SELECT value::text FROM state_kv WHERE key = '{}' LIMIT 1",
        THREAT_INTEL_HOT_CVES_KV_KEY
    );
    let Ok(q) = db.query_single_readonly(&sql).await else {
        return BTreeMap::new();
    };
    let Some(row) = q.rows.first() else {
        return BTreeMap::new();
    };
    let Ok(parsed) = serde_json::from_str::<Value>(&cell_str(row, 0)) else {
        return BTreeMap::new();
    };
    let obj = parsed
        .get("active_hot_cves")
        .and_then(Value::as_object)
        .or_else(|| parsed.as_object());
    let mut out = BTreeMap::new();
    if let Some(map) = obj {
        for (k, v) in map {
            if let Some(exp) = v.as_i64() {
                out.insert(k.to_ascii_uppercase(), exp);
            }
        }
    }
    let now_ms = i64::try_from(now_unix_secs()).unwrap_or(0) * 1_000;
    out.retain(|_, expires_ms| *expires_ms > now_ms);
    out
}

pub async fn load_effective_cve_catalog_async(db: &DbHandle) -> Arc<EffectiveCveCatalog> {
    let hot_cves = fetch_hot_cves_from_db(db).await;
    let gen = (LIVE_SYNC_GENERATION.load(Ordering::SeqCst), hot_cves.clone());
    if let Ok(guard) = effective_catalog_lock().read() {
        if let Some((cached_gen, arc)) = guard.as_ref() {
            if *cached_gen == gen {
                return Arc::clone(arc);
            }
        }
    }

    let baseline = load_msrc_csaf_catalog_async().await;
    let snap_opt = live_snapshot_lock().read().ok().and_then(|g| g.clone());
    let effective = Arc::new(merge_baseline_and_live_feeds(
        baseline,
        snap_opt.as_ref(),
        &hot_cves,
    ));
    if let Ok(mut guard) = effective_catalog_lock().write() {
        *guard = Some((gen, Arc::clone(&effective)));
    }
    effective
}

pub async fn fetch_live_cve_feeds_from_endpoints_with_nvidia(
    msrc_base_url: &str,
    cisa_kev_url: &str,
    nvd_nvidia_base_url: Option<&str>,
    cutoff_iso: &str,
    allow_loopback_test: bool,
) -> LiveCveFeedSnapshot {
    let mut entries: Vec<LiveCveDeltaEntry> = Vec::new();
    let mut errors: Vec<String> = Vec::new();
    let mut msrc_delta_count = 0usize;
    let mut msrc_latest_release_date = cutoff_iso.to_string();
    let mut cisa_kev_catalog_version = String::new();
    let mut cisa_kev_count = 0usize;
    let mut nvidia_gpu_count = 0usize;
    let mut failures: BTreeMap<&str, String> = BTreeMap::new();

    // 1. Fetch CISA KEV catalog (single bounded JSON response, all vendors).
    match fetch_allowlisted_feed_text(cisa_kev_url, allow_loopback_test).await {
        Ok(raw_kev) => match parse_cisa_kev_catalog(&raw_kev) {
            Ok((ver, kev_items)) => {
                cisa_kev_catalog_version = ver;
                cisa_kev_count = kev_items.len();
                entries.extend(kev_items);
            }
            Err(err) => errors.push(err),
        },
        Err(err) => errors.push(format!("cisa_kev:{err}")),
    }
    if let Some(err) = errors.last() {
        failures.insert(KEV_SOURCE_FEED, err.clone());
    }

    // 2. Fetch MSRC SUG v2.0 delta since baseline cutoff (bounded pagination).
    let filter_encoded = encode_query_component(&format!(
        "releaseDate gt {cutoff_iso} and isMariner eq false"
    ));
    let order_encoded = encode_query_component("releaseDate desc");
    let first_url = format!(
        "{msrc_base_url}?%24filter={filter_encoded}&%24orderby={order_encoded}&%24top={MSRC_PAGE_SIZE}"
    );
    let mut next_url = Some(first_url);
    let mut seen_msrc: HashSet<String> = HashSet::new();
    let mut pages_fetched = 0usize;

    while let Some(page_url) = next_url.take() {
        if pages_fetched >= MAX_MSRC_DELTA_PAGES {
            break;
        }
        pages_fetched += 1;
        match fetch_allowlisted_feed_text(&page_url, allow_loopback_test).await {
            Ok(raw_page) => match parse_msrc_sug_delta_page(&raw_page) {
                Ok((page_items, next_link)) => {
                    for item in page_items {
                        if seen_msrc.insert(item.cve_id.clone()) {
                            if item.release_date > msrc_latest_release_date {
                                msrc_latest_release_date = item.release_date.clone();
                            }
                            msrc_delta_count += 1;
                            entries.push(item);
                        }
                    }
                    next_url =
                        next_link.filter(|u| validate_cve_feed_url(u, allow_loopback_test).is_ok());
                }
                Err(err) => {
                    errors.push(format!("msrc_page_{pages_fetched}:{err}"));
                    break;
                }
            },
            Err(err) => {
                errors.push(format!("msrc_page_{pages_fetched}:{err}"));
                break;
            }
        }
    }

    if let Some(err) = errors.iter().find(|err| err.starts_with("msrc_page_")) {
        failures.insert(MSRC_SOURCE_FEED, err.clone());
    }

    // 3. Fetch official NVIDIA GPU Display Driver CVEs from NIST NVD API v2.0 (bounded).
    if let Some(nvd_url) = nvd_nvidia_base_url {
        let (nv_items, nv_errors) = fetch_nvd_nvidia_gpu_cves(nvd_url, allow_loopback_test).await;
        for item in &nv_items {
            if item.release_date > msrc_latest_release_date {
                msrc_latest_release_date = item.release_date.clone();
            }
        }
        if let Some(err) = nv_errors.first() {
            failures.insert(NVIDIA_GPU_SOURCE_FEED, err.clone());
        }
        nvidia_gpu_count = nv_items.len();
        entries.extend(nv_items);
        errors.extend(nv_errors);
    }

    let now = now_unix_secs();
    let requested = [MSRC_SOURCE_FEED, KEV_SOURCE_FEED]
        .into_iter()
        .chain(nvd_nvidia_base_url.map(|_| NVIDIA_GPU_SOURCE_FEED));
    let attempts = requested
        .map(|source| (source.to_string(), FeedAttempt { at_unix: now, error: failures.remove(source) }))
        .collect();
    let mut snapshot = LiveCveFeedSnapshot {
        schema_version: String::from("1.0.0"),
        synced_at_unix: now,
        msrc_cutoff_iso: cutoff_iso.to_string(),
        msrc_latest_release_date,
        msrc_delta_count,
        cisa_kev_catalog_version,
        cisa_kev_count,
        nvidia_gpu_count,
        status: String::new(),
        errors,
        entries,
        sources: BTreeMap::new(),
        attempts,
    };
    describe_received(&mut snapshot);
    snapshot
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct LiveCveSyncRunRecord {
    pub run_id: String,
    pub trigger: String,
    pub status: String,
    pub started_at: String,
    pub completed_at: String,
    pub duration_ms: u64,
    pub msrc_delta_count: usize,
    pub cisa_kev_count: usize,
    #[serde(default)]
    pub nvidia_gpu_count: usize,
    pub cisa_kev_catalog_version: String,
    pub merged_total_cves: usize,
    pub source_revision: String,
    #[serde(default)]
    pub errors: Vec<String>,
}

fn resolve_history_file_path(workspace_root: &Path) -> PathBuf {
    workspace_root.join(LIVE_CVE_HISTORY_REL_PATH)
}

pub fn load_live_cve_history_from_disk(workspace_root: &Path) -> Vec<LiveCveSyncRunRecord> {
    let path = resolve_history_file_path(workspace_root);
    let Ok(meta) = fs::symlink_metadata(&path) else {
        return Vec::new();
    };
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > MAX_HISTORY_FILE_BYTES {
        return Vec::new();
    }
    let Ok(raw) = fs::read_to_string(&path) else {
        return Vec::new();
    };
    serde_json::from_str::<Vec<LiveCveSyncRunRecord>>(&raw).unwrap_or_default()
}

fn save_live_cve_history_atomic(
    workspace_root: &Path,
    runs: &[LiveCveSyncRunRecord],
) -> Result<(), String> {
    let path = resolve_history_file_path(workspace_root);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("history_mkdir_failed:{e}"))?;
    }
    let tmp = path.with_extension("json.tmp");
    let raw = serde_json::to_string(runs).map_err(|e| format!("history_serialize_failed:{e}"))?;
    fs::write(&tmp, raw).map_err(|e| format!("history_write_failed:{e}"))?;
    fs::rename(&tmp, &path).map_err(|e| format!("history_rename_failed:{e}"))?;
    Ok(())
}

pub fn append_live_cve_sync_run_to_disk(
    workspace_root: &Path,
    record: LiveCveSyncRunRecord,
) -> Vec<LiveCveSyncRunRecord> {
    let mut history = load_live_cve_history_from_disk(workspace_root);
    history.retain(|r| r.run_id != record.run_id);
    history.insert(0, record);
    history.truncate(MAX_CVE_SYNC_HISTORY_RUNS);
    let _ = save_live_cve_history_atomic(workspace_root, &history);
    history
}

pub async fn load_live_cve_sync_history(db: &DbHandle, workspace_root: &Path) -> Vec<Value> {
    let mut by_id: HashMap<String, LiveCveSyncRunRecord> = HashMap::new();
    for rec in load_live_cve_history_from_disk(workspace_root) {
        by_id.insert(rec.run_id.clone(), rec);
    }
    if db.is_configured() {
        let sql = format!(
            "SELECT value::text FROM state_kv WHERE key = '{}' LIMIT 1",
            LIVE_CVE_FEED_HISTORY_KV_KEY
        );
        if let Ok(q) = db.query_single_readonly(&sql).await {
            if let Some(row) = q.rows.first() {
                if let Ok(val) = serde_json::from_str::<Value>(&cell_str(row, 0)) {
                    let arr_val = val.get("runs").cloned().unwrap_or(val);
                    if let Ok(db_runs) =
                        serde_json::from_value::<Vec<LiveCveSyncRunRecord>>(arr_val)
                    {
                        for rec in db_runs {
                            by_id.entry(rec.run_id.clone()).or_insert(rec);
                        }
                    }
                }
            }
        }
    }
    let mut merged: Vec<LiveCveSyncRunRecord> = by_id.into_values().collect();
    merged.sort_by(|a, b| {
        b.started_at
            .cmp(&a.started_at)
            .then_with(|| b.run_id.cmp(&a.run_id))
    });
    merged.truncate(MAX_CVE_SYNC_HISTORY_RUNS);
    merged
        .into_iter()
        .filter_map(|r| serde_json::to_value(r).ok())
        .collect()
}

fn format_unix_rfc3339_utc(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;
    // Howard Hinnant civil-from-days algorithm (UTC, 1970-01-01 = day 0).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    format!("{year:04}-{m:02}-{d:02}T{hour:02}:{minute:02}:{second:02}Z")
}

pub async fn trigger_live_cve_feed_sync(workspace_root: &Path, db: &DbHandle) -> Value {
    trigger_live_cve_feed_sync_with_trigger(workspace_root, db, "manual_api").await
}

pub async fn trigger_live_cve_feed_sync_with_trigger(
    workspace_root: &Path,
    db: &DbHandle,
    trigger: &str,
) -> Value {
    let _guard = sync_singleflight_lock().lock().await;
    // The run of another Console is in the database already. A second record of it would say nothing new.
    let write = db.settings_mutations_allowed() && trigger != FOLLOWS;
    LAST_SYNC_ATTEMPT_UNIX.store(now_unix_secs(), Ordering::Relaxed);
    let started_instant = std::time::Instant::now();
    let started_unix = now_unix_secs();
    let started_at = format_unix_rfc3339_utc(started_unix);
    let run_id = format!("cve-sync-{started_unix}");
    let baseline = load_msrc_csaf_catalog_async().await;
    let cutoff = baseline_max_release_date(baseline);
    let mut snap = fetch_live_cve_feeds_from_endpoints_with_nvidia(
        MSRC_SUG_VULN_BASE_URL,
        CISA_KEV_FEED_URL,
        Some(NVD_CVE_API_BASE_URL),
        &cutoff,
        false,
    )
    .await;
    let silent = |attempt: &FeedAttempt| attempt.error.as_deref().is_some_and(|error| error_kind(error) == "unreachable");
    BLOCKED.note(!snap.attempts.is_empty() && snap.attempts.values().all(silent), now_unix_secs());
    keep_failed_sources(&mut snap, held_snapshot().as_ref());

    let mut persisted_disk = false;
    let mut persisted_db = false;
    if !snap.sources.is_empty() {
        if save_live_cve_cache_atomic(workspace_root, &snap).is_ok() {
            persisted_disk = true;
        }
        if let Ok(mut w) = live_snapshot_lock().write() {
            *w = Some(snap.clone());
        }
        bump_live_sync_generation();
    }
    {
        // A run without any answer is written too, because the settings screen has to show it.
        let received = last_received(db, &snap).await;
        let meta_payload = json!({
            "schema_version": snap.schema_version,
            "status": snap.status,
            "synced_at_unix": snap.synced_at_unix,
            "msrc_cutoff_iso": snap.msrc_cutoff_iso,
            "msrc_latest_release_date": snap.msrc_latest_release_date,
            "msrc_delta_count": snap.msrc_delta_count,
            "cisa_kev_catalog_version": snap.cisa_kev_catalog_version,
            "cisa_kev_count": snap.cisa_kev_count,
            "nvidia_gpu_count": snap.nvidia_gpu_count,
            "errors": snap.errors,
            "attempts": snap.attempts,
            "last_received": received
        });
        if write {
            let idem = format!("live-cve-sync-{started_unix}");
            persisted_db = db
                .execute_audited_kv_mutation(
                    LIVE_CVE_FEED_META_KV_KEY,
                    &meta_payload.to_string(),
                    "fdai-live-cve-sync",
                    "live_cve_feed_sync",
                    &idem,
                )
                .await
                .is_ok();
        }
    }

    let effective = load_effective_cve_catalog_async(db).await;
    let completed_at = format_unix_rfc3339_utc(now_unix_secs());
    let duration_ms = started_instant.elapsed().as_millis().min(u64::MAX as u128) as u64;
    let run_record = LiveCveSyncRunRecord {
        run_id: run_id.clone(),
        trigger: trigger.to_string(),
        status: snap.status.clone(),
        started_at,
        completed_at,
        duration_ms,
        msrc_delta_count: snap.msrc_delta_count,
        cisa_kev_count: snap.cisa_kev_count,
        nvidia_gpu_count: snap.nvidia_gpu_count,
        cisa_kev_catalog_version: snap.cisa_kev_catalog_version.clone(),
        merged_total_cves: effective.catalog.cves.len(),
        source_revision: effective.catalog.source_revision.clone(),
        errors: snap.errors.clone(),
    };
    // A restarted container has lost the file, so the runs in the database count as well.
    let mut updated_history = load_live_cve_sync_history(db, workspace_root).await;
    append_live_cve_sync_run_to_disk(workspace_root, run_record.clone());
    updated_history.insert(0, json!(run_record));
    updated_history.truncate(MAX_CVE_SYNC_HISTORY_RUNS);
    if write {
        let hist_payload = json!({
            "schema_version": "1.0.0",
            "runs": updated_history
        });
        let idem = format!("live-cve-history-{started_unix}");
        let _ = db
            .execute_audited_kv_mutation(
                LIVE_CVE_FEED_HISTORY_KV_KEY,
                &hist_payload.to_string(),
                "fdai-live-cve-sync",
                "live_cve_feed_history",
                &idem,
            )
            .await;
    }

    json!({
        "run_id": run_id,
        "trigger": trigger,
        "duration_ms": duration_ms,
        "status": snap.status,
        "persisted_disk": persisted_disk,
        "persisted_db_meta": persisted_db,
        "live_feed_sync": effective.live_meta,
        "source_revision": effective.catalog.source_revision,
        "unified_catalog_total": effective.catalog.cves.len(),
        "exploited_count": effective.catalog.exploited_count,
        "errors": snap.errors
    })
}

/// Each Console holds the lists in its memory. One of them keeps the schedule, and the others load the lists
/// again right after it, so that all show the same number.
const FOLLOWS: &str = "follows_another_console";

fn follows_now(due: bool, has_lists: bool, last_run: u64, own_try: u64) -> bool {
    last_run > own_try || (due && !has_lists)
}

async fn last_run_of_any_console(db: &DbHandle) -> u64 {
    let sql = format!("SELECT value->>'synced_at_unix' FROM state_kv WHERE key = '{LIVE_CVE_FEED_META_KV_KEY}'");
    db.query_single_readonly(&sql).await.ok().and_then(|found| found.rows.first().and_then(|row| cell_str(row, 0).parse().ok())).unwrap_or(0)
}

/// Loads the lists of the last run from disk and starts the worker that renews them. The worker reads its
/// settings again before each run, so a change on the settings screen needs no restart.
pub fn spawn_live_cve_feed_sync_worker(workspace_root: PathBuf, db: DbHandle) {
    if let Some(mut snap) = load_live_cve_cache_from_disk(&workspace_root) {
        let asked = snap.attempts.values().map(|attempt| attempt.at_unix).max();
        LAST_SYNC_ATTEMPT_UNIX.store(asked.unwrap_or(snap.synced_at_unix), Ordering::Relaxed);
        if snap.sources.is_empty() {
            describe_received(&mut snap); // A file of an earlier version has only the entries.
            snap.status = String::from("synced");
        }
        if snap.status == "synced" {
            snap.status = String::from("cached");
        }
        if let Ok(mut w) = live_snapshot_lock().write() {
            *w = Some(snap);
        }
        bump_live_sync_generation();
    }
    if tokio::runtime::Handle::try_current().is_err() {
        return;
    }
    tokio::spawn(async move {
        let mut trigger = "startup_auto";
        let mut ticker = tokio::time::interval(WORKER_TICK);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticker.tick().await;
            let due = public_feed_schedule().next_run_unix.is_some_and(|at| at <= now_unix_secs());
            if crate::shared_work::is_mine() {
                if due {
                    let _ = trigger_live_cve_feed_sync_with_trigger(&workspace_root, &db, trigger).await;
                    trigger = "scheduled_poll";
                }
            } else if follows_now(due, held_snapshot().is_some(), last_run_of_any_console(&db).await, LAST_SYNC_ATTEMPT_UNIX.load(Ordering::Relaxed)) {
                let _ = trigger_live_cve_feed_sync_with_trigger(&workspace_root, &db, FOLLOWS).await;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{routing::get, Router};

    #[test]
    fn validate_cve_feed_url_enforces_strict_https_allowlist() {
        assert!(validate_cve_feed_url(CISA_KEV_FEED_URL, false).is_ok());
        assert!(validate_cve_feed_url(MSRC_SUG_VULN_BASE_URL, false).is_ok());
        assert!(validate_cve_feed_url("http://www.cisa.gov/feed.json", false).is_err());
        assert!(validate_cve_feed_url("https://169.254.169.254/latest/meta-data", false).is_err());
        assert!(validate_cve_feed_url("https://evil.example.com/kev.json", false).is_err());
        assert!(validate_cve_feed_url("https://user@www.cisa.gov/feed.json", false).is_err());
        assert!(validate_cve_feed_url("http://127.0.0.1:9999/kev.json", false).is_err());
        assert!(validate_cve_feed_url("http://127.0.0.1:9999/kev.json", true).is_ok());
    }

    #[test]
    fn another_console_is_followed_once_for_each_run() {
        assert!(follows_now(false, true, 200, 100));
        assert!(!follows_now(true, true, 200, 210), "its schedule is not the one that counts");
        assert!(follows_now(true, false, 0, 0), "a new Console has no lists yet");
        assert!(follows_now(false, false, 200, 100), "the other one just got through");
    }

    #[test]
    fn blocked_addresses_are_tried_soon_and_after_a_day_every_hour() {
        let blocked = BlockedSince::new();
        assert_eq!(blocked.retry_after_s(1_000), None);
        blocked.note(true, 1_000);
        blocked.note(true, 1_900);
        assert_eq!(blocked.retry_after_s(1_900), Some(900));
        assert_eq!(blocked.retry_after_s(1_000 + 86_400), Some(3_600), "counted from the first failure");
        blocked.note(false, 90_000);
        assert_eq!(blocked.retry_after_s(90_000), None);
    }

    #[test]
    fn cve_feed_url_rejects_local_lookalike_hosts_in_test_mode() {
        assert!(validate_cve_feed_url("http://127.0.0.1:80@evil.example/kev.json", true).is_err());
    }

    #[test]
    fn merge_baseline_and_live_feeds_adds_msrc_delta_and_enriches_with_cisa_kev() {
        let baseline = MsrcCsafCatalogCache {
            source_revision: String::from("2026-10-patch-tuesday-v1"),
            total_advisories: 1,
            product_mapping_count: 10,
            loaded_at_unix: 1_700_000_000,
            cves: vec![MsrcCveEntry {
                cve_id: String::from("CVE-2026-10001"),
                tracking_id: String::from("MSRC-2026-Oct"),
                title: String::from("Windows Kernel Vulnerability"),
                severity: String::from("high"),
                cvss_base_score: 7.8,
                cvss_temporal_score: 7.2,
                cvss_vector: String::new(),
                exploit_status: String::from("unproven"),
                publicly_disclosed: false,
                priority_tier: String::from("P2"),
                release_date: String::from("2026-10-13T07:00:00Z"),
                source_url: String::from(
                    "https://msrc.microsoft.com/update-guide/vulnerability/CVE-2026-10001",
                ),
                signature_verified: true,
                affected_product_ids: Vec::new(),
                primary_product_name: String::from("Windows Server"),
                canonical_resource_types: vec![String::from("compute.vm")],
                remediation_summary: String::new(),
                kb_articles: Vec::new(),
                recommended_actions: Vec::new(),
                search_blob: String::new(),
            }],
            ..Default::default()
        };

        let msrc_json = r#"{
            "value": [{
                "cveNumber": "CVE-2026-145693",
                "cveTitle": "Microsoft Exchange Server Spoofing Vulnerability",
                "releaseDate": "2026-12-06T08:00:00-08:00",
                "releaseNumber": "2026-Dec",
                "publiclyDisclosed": "No",
                "exploited": "Yes",
                "latestSoftwareRelease": "Exploitation Detected",
                "tag": "Microsoft Exchange Server",
                "baseScore": "9.3",
                "temporalScore": "8.6",
                "vectorString": "CVSS:3.1/AV:N/AC:L/PR:N/UI:R/S:C/C:H/I:H/A:N",
                "severity": "Critical",
                "unformattedDescription": "<p>XSS in Exchange OWA.</p>",
                "cweList": ["CWE-79: Cross-site Scripting"]
            }]
        }"#;
        let kev_json = r#"{
            "catalogVersion": "2026.12.07",
            "vulnerabilities": [
                {
                    "cveID": "CVE-2026-145693",
                    "vendorProject": "Microsoft",
                    "product": "Exchange Server",
                    "vulnerabilityName": "Microsoft Exchange Server XSS Vulnerability",
                    "dateAdded": "2026-12-07",
                    "dueDate": "2026-12-10",
                    "shortDescription": "Exchange OWA XSS.",
                    "requiredAction": "Apply Microsoft mitigations immediately.",
                    "cwes": ["CWE-79"]
                },
                {
                    "cveID": "CVE-2026-99001",
                    "vendorProject": "OpenSSL",
                    "product": "OpenSSL",
                    "vulnerabilityName": "OpenSSL Remote Memory Corruption",
                    "dateAdded": "2026-12-07",
                    "dueDate": "2026-12-21",
                    "shortDescription": "Remote memory corruption.",
                    "requiredAction": "Upgrade OpenSSL.",
                    "cwes": ["CWE-787"]
                }
            ]
        }"#;

        let (msrc_items, next) = parse_msrc_sug_delta_page(msrc_json).expect("parse msrc");
        assert!(next.is_none());
        let (kev_ver, kev_items) = parse_cisa_kev_catalog(kev_json).expect("parse kev");
        assert_eq!(kev_ver, "2026.12.07");

        let mut all_entries = msrc_items;
        all_entries.extend(kev_items);
        let snap = LiveCveFeedSnapshot {
            schema_version: String::from("1.0.0"),
            synced_at_unix: 1_796_715_000,
            msrc_cutoff_iso: String::from("2026-10-30T07:00:00Z"),
            msrc_latest_release_date: String::from("2026-12-06T08:00:00-08:00"),
            msrc_delta_count: 1,
            cisa_kev_catalog_version: kev_ver,
            cisa_kev_count: 2,
            nvidia_gpu_count: 0,
            status: String::from("synced"),
            errors: Vec::new(),
            sources: BTreeMap::new(),
            attempts: BTreeMap::new(),
            entries: all_entries,
        };

        let mut hot = BTreeMap::new();
        hot.insert(
            String::from("CVE-2026-10001"),
            (now_unix_secs() as i64 + 3600) * 1000,
        );

        let merged = merge_baseline_and_live_feeds(&baseline, Some(&snap), &hot);
        assert_eq!(merged.catalog.cves.len(), 3);
        let exch = merged
            .catalog
            .cves
            .iter()
            .find(|c| c.cve_id == "CVE-2026-145693")
            .expect("CVE-2026-145693 present");
        assert_eq!(exch.severity, "critical");
        assert!((exch.cvss_base_score - 9.3).abs() < 0.01);
        assert_eq!(exch.exploit_status, "exploited");
        assert_eq!(exch.priority_tier, "P0");
        assert_eq!(
            merged
                .entry_source_feeds
                .get("CVE-2026-145693")
                .map(String::as_str),
            Some("msrc_sug_live+cisa_kev")
        );
        assert_eq!(
            merged
                .entry_kev_due_dates
                .get("CVE-2026-145693")
                .map(String::as_str),
            Some("2026-12-10")
        );
        assert!(merged
            .catalog
            .cves
            .iter()
            .any(|c| c.cve_id == "CVE-2026-99001"));
        let upgraded = merged
            .catalog
            .cves
            .iter()
            .find(|c| c.cve_id == "CVE-2026-10001")
            .expect("baseline CVE upgraded by hot_cve");
        assert_eq!(upgraded.exploit_status, "exploited");
        assert_eq!(merged.live_meta.hot_cve_count, 1);
    }

    #[tokio::test]
    async fn fetch_live_cve_feeds_from_loopback_mock_fetches_msrc_and_kev() {
        let app = Router::new()
            .route(
                "/kev.json",
                get(|| async {
                    r#"{"catalogVersion":"2026.12.07","vulnerabilities":[{"cveID":"CVE-2026-145693","vendorProject":"Microsoft","product":"Exchange Server","vulnerabilityName":"Exchange XSS","dateAdded":"2026-12-07","dueDate":"2026-12-10","shortDescription":"OWA XSS","requiredAction":"Mitigate now"}]}"#
                }),
            )
            .route(
                "/msrc",
                get(|| async {
                    r#"{"value":[{"cveNumber":"CVE-2026-145693","cveTitle":"Microsoft Exchange Server Spoofing Vulnerability","releaseDate":"2026-12-06T08:00:00-08:00","releaseNumber":"2026-Dec","publiclyDisclosed":"No","exploited":"Yes","tag":"Microsoft Exchange Server","baseScore":"9.3","severity":"Critical"}]}"#
                }),
            )
            .route(
                "/nvd",
                get(|| async {
                    r#"{"resultsPerPage":1,"startIndex":0,"totalResults":1,"vulnerabilities":[{"cve":{"id":"CVE-2025-23244","published":"2025-04-29T18:15:00.000","vulnStatus":"Analyzed","descriptions":[{"lang":"en","value":"NVIDIA GPU Display Driver for Linux contains an out-of-bounds write vulnerability."}],"metrics":{"cvssMetricV31":[{"type":"Primary","cvssData":{"baseScore":8.8,"baseSeverity":"HIGH","vectorString":"CVSS:3.1/AV:L/AC:L/PR:L/UI:N/S:C/C:H/I:H/A:H"}}]},"configurations":[{"nodes":[{"cpeMatch":[{"vulnerable":true,"criteria":"cpe:2.3:a:nvidia:gpu_display_driver:*:*:*:*:*:*:*:*","versionEndExcluding":"550.163.01"}]},{"cpeMatch":[{"vulnerable":false,"criteria":"cpe:2.3:o:linux:linux_kernel:-:*:*:*:*:*:*:*"}]}]}],"references":[{"url":"https://nvidia.custhelp.com/app/answers/detail/a_id/5630"}]}}]}"#
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind loopback");
        let addr = listener.local_addr().expect("local addr");
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let snap = fetch_live_cve_feeds_from_endpoints_with_nvidia(
            &format!("http://{addr}/msrc"),
            &format!("http://{addr}/kev.json"),
            Some(&format!("http://{addr}/nvd")),
            DEFAULT_BASELINE_CUTOFF_ISO,
            true,
        )
        .await;
        assert_eq!(snap.status, "synced");
        assert_eq!(snap.msrc_delta_count, 1);
        assert_eq!(snap.cisa_kev_count, 1);
        assert_eq!(snap.nvidia_gpu_count, 1);
        assert_eq!(snap.cisa_kev_catalog_version, "2026.12.07");
        assert!(snap.errors.is_empty());
        assert!(snap
            .entries
            .iter()
            .any(|e| e.cve_id == "CVE-2025-23244" && e.source_feed == NVIDIA_GPU_SOURCE_FEED));
    }

    #[test]
    fn live_cve_sync_history_persists_newest_first_and_caps_ring_buffer() {
        let dir = std::env::temp_dir().join(format!("fdai-cve-hist-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for i in 0..35_usize {
            let rec = LiveCveSyncRunRecord {
                run_id: format!("cve-sync-{i:03}"),
                trigger: String::from(if i % 2 == 0 {
                    "scheduled_poll"
                } else {
                    "manual_api"
                }),
                status: String::from("synced"),
                started_at: format!("2026-12-08T00:{:02}:00Z", i % 60),
                completed_at: format!("2026-12-08T00:{:02}:02Z", i % 60),
                duration_ms: 1200 + i as u64,
                msrc_delta_count: 1564,
                cisa_kev_count: 1815,
                nvidia_gpu_count: 42,
                cisa_kev_catalog_version: String::from("2026.12.07"),
                merged_total_cves: 12263,
                source_revision: String::from("2026-10-patch-tuesday-v1+live(2026-12-07)"),
                errors: Vec::new(),
            };
            let _ = append_live_cve_sync_run_to_disk(&dir, rec);
        }
        let loaded = load_live_cve_history_from_disk(&dir);
        assert_eq!(loaded.len(), MAX_CVE_SYNC_HISTORY_RUNS);
        assert_eq!(loaded[0].run_id, "cve-sync-034");
        assert_eq!(loaded[loaded.len() - 1].run_id, "cve-sync-005");
        assert_eq!(format_unix_rfc3339_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(
            format_unix_rfc3339_utc(1_796_716_814),
            "2026-12-08T08:00:14Z"
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
