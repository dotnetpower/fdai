//! Entra ID Sign-In & Directory Audit continuous read-only log monitor (Zero-PII).
//!
//! Collects read-only telemetry from Microsoft Graph (`/v1.0/auditLogs/signIns` and
//! `/v1.0/auditLogs/directoryAudits`) and optional Azure Monitor Log Analytics workspaces,
//! runs deterministic sign-in anomaly detection (`evaluate_entra_signin_records`) and
//! high-risk directory audit classification, pseudonymizes all actors/IPs via HMAC-SHA256
//! (`ring::hmac`), persists snapshots in `state_kv`, and degrades honestly to `not-measured`
//! whenever tokens or permissions are unavailable.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use crate::db::{cell_str, DbHandle};
use fdai_adapter_cloud::KeylessAzureAdapter;
use fdai_contracts::subscription_security::ActivitySignalKind;
use fdai_domain_core::subscription_security_shield::{
    classify_entra_error_code, evaluate_entra_signin_records, parse_entra_signin_record_from_json,
    parse_iso8601_utc_ms, EntraSignInErrorClass, EntraSignInRecord,
};
use fdai_http_runtime::format_utc_rfc3339_now;
use fdai_http_runtime::http_body_util::{BodyExt as _, Full, Limited};
use fdai_http_runtime::hyper::{body::Bytes, Method, Request};
use fdai_http_runtime::hyper_rustls::HttpsConnectorBuilder;
use fdai_http_runtime::hyper_util::{client::legacy::Client, rt::TokioExecutor};
use fdai_http_runtime::ring::hmac;
use fdai_http_runtime::ring::rand::{SecureRandom as _, SystemRandom};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{OnceLock, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const ENTRA_LOG_ANALYSIS_KV_KEY: &str = "runtime:entra-log-analysis:latest";
pub const DEFAULT_ENTRA_POLL_INTERVAL_SECS: u64 = 900;

const MIN_ENTRA_POLL_INTERVAL_SECS: u64 = 60;
const REFRESH_COOLDOWN_SECS: i64 = 30;
const MAX_GRAPH_PAGES: usize = 10;
const HTTP_TIMEOUT_SECS: u64 = 12;
const MAX_HTTP_BODY_BYTES: usize = 4 * 1024 * 1024;
const ENTRA_LOG_SCHEMA_VERSION: &str = "fdai.console.entra_log_analysis.v1";
const GRAPH_RESOURCE: &str = "https://graph.microsoft.com";
const GRAPH_SIGNINS_URL: &str = "https://graph.microsoft.com/v1.0/auditLogs/signIns?$top=200";
const GRAPH_BETA_SIGNINS_URL: &str = "https://graph.microsoft.com/beta/auditLogs/signIns?$top=200";
const GRAPH_DIRECTORY_AUDITS_URL: &str =
    "https://graph.microsoft.com/v1.0/auditLogs/directoryAudits?$top=200";
const LOG_ANALYTICS_RESOURCE: &str = "https://api.loganalytics.io";

fn window_duration_ms(window: &str) -> i64 {
    match normalize_window(window) {
        "24h" => 24 * 3_600 * 1_000,
        "30d" => 30 * 86_400 * 1_000,
        "90d" => 90 * 86_400 * 1_000,
        _ => 7 * 86_400 * 1_000,
    }
}

fn window_kql_ago(window: &str) -> &'static str {
    match normalize_window(window) {
        "24h" => "24h",
        "30d" => "30d",
        "90d" => "90d",
        _ => "7d",
    }
}

static PSEUDONYM_KEY: OnceLock<hmac::Key> = OnceLock::new();
static ENTRA_SNAPSHOT_CACHE: OnceLock<RwLock<Option<Value>>> = OnceLock::new();
static LAST_LIVE_REFRESH_EPOCH_S: OnceLock<AtomicI64> = OnceLock::new();

#[derive(Clone, Debug)]
struct NormalizedEntraSignal {
    signal_id: String,
    timestamp_ms: i64,
    timestamp_utc: String,
    plane: &'static str,
    category: &'static str,
    severity: &'static str,
    mitre_technique: &'static str,
    actor_hmac: String,
    ip_hmac: String,
    summary_ko: String,
    summary_en: String,
    recommended_action_ko: String,
    recommended_action_en: String,
}

#[derive(Clone, Debug)]
struct SpSecretTrackerEntry {
    app_pseudonym: String,
    event_type: String,
    error_code: Option<i64>,
    count: u64,
    severity: &'static str,
    first_seen_ms: i64,
    last_seen_ms: i64,
    recommendation_ko: String,
    recommendation_en: String,
}

#[derive(Clone, Debug, Default)]
struct DailyBucket {
    total_events: u64,
    high_risk_events: u64,
    audit_changes: u64,
}

#[derive(Clone, Debug, Default)]
struct ActorAgg {
    hit_count: u64,
    planes: BTreeSet<&'static str>,
    category_counts: BTreeMap<&'static str, u64>,
}

#[derive(Clone, Debug)]
struct SurfaceCollectResult {
    status: &'static str,
    records: Vec<Value>,
    reason: Option<&'static str>,
}

#[derive(Clone, Debug, Default)]
struct AnalysisCounts {
    signins_evaluated: u64,
    audit_events_evaluated: u64,
    total_signals: u64,
    critical_signals: u64,
    high_signals: u64,
    medium_signals: u64,
    password_spray_hits: u64,
    impossible_travel_hits: u64,
    mfa_fatigue_hits: u64,
    revoked_sp_secret_hits: u64,
    legacy_auth_hits: u64,
    privileged_role_changes: u64,
    app_credential_changes: u64,
    ca_policy_changes: u64,
    consent_grant_changes: u64,
}

fn unix_secs_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

fn unix_ms_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_epoch.saturating_add(719_468);
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    (year, m as u32, d as u32)
}

fn unix_ms_to_utc_rfc3339(ts_ms: i64) -> String {
    let secs = ts_ms.div_euclid(1_000);
    let days = secs.div_euclid(86_400);
    let sod = secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = sod / 3_600;
    let minute = (sod % 3_600) / 60;
    let second = sod % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

fn unix_ms_to_utc_date(ts_ms: i64) -> String {
    let secs = ts_ms.div_euclid(1_000);
    let days = secs.div_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}")
}

fn pseudonym_key() -> &'static hmac::Key {
    PSEUDONYM_KEY.get_or_init(|| {
        if let Ok(salt) = std::env::var("FDAI_LOG_PSEUDONYM_SALT") {
            let trimmed = salt.trim();
            if !trimmed.is_empty() {
                return hmac::Key::new(hmac::HMAC_SHA256, trimmed.as_bytes());
            }
        }
        let mut seed = [0_u8; 32];
        let rng = SystemRandom::new();
        if rng.fill(&mut seed).is_err() {
            let pid = std::process::id().to_le_bytes();
            let now = unix_ms_now().to_le_bytes();
            for (idx, slot) in seed.iter_mut().enumerate() {
                let p = pid[idx % pid.len()];
                let n = now[idx % now.len()];
                *slot = p ^ n ^ (idx as u8).wrapping_mul(31);
            }
        }
        hmac::Key::new(hmac::HMAC_SHA256, &seed)
    })
}

fn pseudonymize_with_key(key: &hmac::Key, prefix: &str, raw: &str) -> String {
    let normalized = raw.trim().to_ascii_lowercase();
    if normalized.is_empty() {
        return format!("{prefix}_unknown");
    }
    let tag = hmac::sign(key, normalized.as_bytes());
    let mut hex = String::with_capacity(16);
    for byte in tag.as_ref().iter().take(8) {
        hex.push_str(&format!("{byte:02x}"));
    }
    format!("{prefix}_{hex}")
}

pub fn pseudonymize_actor(raw: &str) -> String {
    pseudonymize_with_key(pseudonym_key(), "actor", raw)
}

pub fn pseudonymize_ip(raw: &str) -> String {
    pseudonymize_with_key(pseudonym_key(), "ip", raw)
}

fn pseudonymize_app(key: &hmac::Key, raw: &str) -> String {
    pseudonymize_with_key(key, "app", raw)
}

fn snapshot_cache() -> &'static RwLock<Option<Value>> {
    ENTRA_SNAPSHOT_CACHE.get_or_init(|| RwLock::new(None))
}

fn last_refresh_epoch() -> &'static AtomicI64 {
    LAST_LIVE_REFRESH_EPOCH_S.get_or_init(|| AtomicI64::new(0))
}

fn cache_snapshot(val: &Value) {
    if let Ok(mut guard) = snapshot_cache().write() {
        *guard = Some(val.clone());
    }
}

fn read_cached_snapshot() -> Option<Value> {
    snapshot_cache().read().ok().and_then(|g| g.clone())
}

#[must_use]
pub fn configured_poll_interval_secs() -> u64 {
    std::env::var("FDAI_ENTRA_LOG_POLL_INTERVAL_SECS")
        .ok()
        .and_then(|raw| raw.trim().parse::<u64>().ok())
        .map(|v| v.max(MIN_ENTRA_POLL_INTERVAL_SECS))
        .unwrap_or(DEFAULT_ENTRA_POLL_INTERVAL_SECS)
}

fn is_poll_disabled_from_env() -> bool {
    std::env::var("FDAI_ENTRA_LOG_POLL_DISABLED")
        .ok()
        .is_some_and(|raw| {
            matches!(
                raw.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "yes" | "on"
            )
        })
}

fn normalize_window(window: &str) -> &'static str {
    match window.trim().to_ascii_lowercase().as_str() {
        "24h" | "1d" => "24h",
        "30d" => "30d",
        "90d" => "90d",
        _ => "7d",
    }
}

fn normalize_mode(mode: &str) -> &'static str {
    if mode.trim().eq_ignore_ascii_case("sample") {
        "sample"
    } else {
        "live"
    }
}

fn normalize_plane(plane: &str) -> &'static str {
    match plane.trim().to_ascii_lowercase().as_str() {
        "entra_signin" | "signin" => "entra_signin",
        "entra_audit" | "audit" => "entra_audit",
        _ => "all",
    }
}

fn normalize_severity(severity: &str) -> &'static str {
    match severity.trim().to_ascii_lowercase().as_str() {
        "critical" => "critical",
        "high" => "high",
        "medium" => "medium",
        _ => "all",
    }
}

fn setup_guidance_value() -> Value {
    json!({
        "ko": "실측 Entra ID 로그인·디렉터리 감사 로그를 수집하려면 FDAI 실행 ID 또는 로그인 계정에 Microsoft Graph AuditLog.Read.All 및 Directory.Read.All 읽기 전용 권한을 부여하고, 선택적으로 FDAI_MONITOR_WORKSPACE_ID 환경 변수에 Log Analytics 작업 영역 ID를 설정하세요. 권한이 확인되기 전에는 0건 정상으로 표시하지 않습니다.",
        "en": "To collect live Entra ID sign-in and directory audit logs, grant read-only Microsoft Graph AuditLog.Read.All and Directory.Read.All permissions to the FDAI execution identity or signed-in operator, and optionally set FDAI_MONITOR_WORKSPACE_ID for Log Analytics queries. Unmeasured surfaces are never reported as zero-risk healthy.",
        "required_permissions": ["AuditLog.Read.All", "Directory.Read.All"]
    })
}

fn build_not_measured_snapshot(
    window: &str,
    reason: &str,
    signins_status: &str,
    audits_status: &str,
    la_status: &str,
) -> Value {
    let win = normalize_window(window);
    let collected_at_utc = format_utc_rfc3339_now();
    json!({
        "schema_version": ENTRA_LOG_SCHEMA_VERSION,
        "measurement_state": "not-measured",
        "is_sample": false,
        "reason": reason,
        "collected_at_utc": collected_at_utc,
        "poll_interval_secs": configured_poll_interval_secs(),
        "window": win,
        "execution_authority": false,
        "zero_pii_enforced": true,
        "source_surfaces": {
            "entra_graph_signins": { "status": signins_status, "records": 0 },
            "entra_graph_directory_audits": { "status": audits_status, "records": 0 },
            "log_analytics_entra": { "status": la_status, "records": 0 }
        },
        "summary": {
            "signins_evaluated": 0,
            "audit_events_evaluated": 0,
            "total_signals": 0,
            "critical_signals": 0,
            "high_signals": 0,
            "medium_signals": 0,
            "password_spray_hits": 0,
            "impossible_travel_hits": 0,
            "mfa_fatigue_hits": 0,
            "revoked_sp_secret_hits": 0,
            "legacy_auth_hits": 0,
            "privileged_role_changes": 0,
            "app_credential_changes": 0,
            "ca_policy_changes": 0,
            "consent_grant_changes": 0
        },
        "category_counts": {},
        "daily_summary": [],
        "top_pseudonymized_actors": [],
        "sp_secret_tracking": [],
        "recent_signals": [],
        "remediation_checklist": [],
        "setup_guidance": setup_guidance_value()
    })
}

fn is_safe_graph_url(url: &str) -> bool {
    let trimmed = url.trim();
    trimmed.starts_with("https://graph.microsoft.com/")
        && trimmed.len() <= 2_048
        && !trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn is_safe_workspace_id(ws_id: &str) -> bool {
    let trimmed = ws_id.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 128
        && trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
}

type HttpsClient = Client<
    fdai_http_runtime::hyper_rustls::HttpsConnector<
        fdai_http_runtime::hyper_util::client::legacy::connect::HttpConnector,
    >,
    Full<Bytes>,
>;

fn build_https_client() -> HttpsClient {
    static SHARED_HTTPS_CLIENT: OnceLock<HttpsClient> = OnceLock::new();
    SHARED_HTTPS_CLIENT
        .get_or_init(|| {
            let https = HttpsConnectorBuilder::new()
                .with_webpki_roots()
                .https_only()
                .enable_http1()
                .build();
            Client::builder(TokioExecutor::new()).build(https)
        })
        .clone()
}

async fn http_get_graph_json(url: &str, bearer: &str) -> Result<Value, (u16, String)> {
    if !is_safe_graph_url(url) {
        return Err((400, String::from("unsafe_graph_url")));
    }
    let client = build_https_client();
    const MAX_ATTEMPTS: usize = 3;
    for attempt in 1..=MAX_ATTEMPTS {
        let req = Request::builder()
            .method(Method::GET)
            .uri(url)
            .header("authorization", format!("Bearer {bearer}"))
            .header("accept", "application/json")
            .header("user-agent", "fdai-console-entra-monitor/1.0")
            .body(Full::new(Bytes::new()))
            .map_err(|e| (0, format!("graph_req_build:{e}")))?;

        let resp = match tokio::time::timeout(Duration::from_secs(HTTP_TIMEOUT_SECS), client.request(req)).await {
            Ok(Ok(r)) => r,
            Ok(Err(e)) => {
                if attempt < MAX_ATTEMPTS {
                    tokio::time::sleep(Duration::from_millis(250 * attempt as u64)).await;
                    continue;
                }
                return Err((502, format!("graph_transport_error:{e}")));
            }
            Err(_) => {
                if attempt < MAX_ATTEMPTS {
                    tokio::time::sleep(Duration::from_millis(250 * attempt as u64)).await;
                    continue;
                }
                return Err((504, String::from("graph_request_timeout")));
            }
        };

        let status = resp.status();
        if status.is_redirection() {
            return Err((status.as_u16(), String::from("graph_redirect_blocked")));
        }
        let code = status.as_u16();
        let retry_after_secs = resp
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.trim().parse::<u64>().ok())
            .map(|s| s.clamp(1, 15));
        if matches!(code, 429 | 502 | 503 | 504) && attempt < MAX_ATTEMPTS {
            tokio::time::sleep(Duration::from_secs(retry_after_secs.unwrap_or(attempt as u64).min(10))).await;
            continue;
        }
        if !status.is_success() {
            return Err((code, format!("graph_http_{code}")));
        }

        let limited = Limited::new(resp.into_body(), MAX_HTTP_BODY_BYTES);
        let collected = tokio::time::timeout(Duration::from_secs(HTTP_TIMEOUT_SECS), limited.collect())
            .await
            .map_err(|_| (504, String::from("graph_body_timeout")))?
            .map_err(|e| (502, format!("graph_body_error:{e}")))?;

        return serde_json::from_slice::<Value>(&collected.to_bytes())
            .map_err(|e| (502, format!("graph_invalid_json:{e}")));
    }
    Err((503, String::from("graph_retry_exhausted")))
}

async fn fetch_graph_paginated(initial_url: &str, bearer: &str) -> SurfaceCollectResult {
    let mut records = Vec::new();
    let mut next_url = Some(initial_url.to_string());
    let mut pages_fetched = 0_usize;

    while let Some(url) = next_url.take() {
        if pages_fetched >= MAX_GRAPH_PAGES {
            break;
        }
        pages_fetched += 1;
        match http_get_graph_json(&url, bearer).await {
            Ok(payload) => {
                if let Some(items) = payload.get("value").and_then(Value::as_array) {
                    records.extend(items.iter().cloned());
                }
                if pages_fetched < MAX_GRAPH_PAGES {
                    next_url = payload
                        .get("@odata.nextLink")
                        .and_then(Value::as_str)
                        .filter(|s| is_safe_graph_url(s))
                        .map(String::from);
                }
            }
            Err((code, _)) if code == 401 || code == 403 => {
                return SurfaceCollectResult {
                    status: "permission_denied",
                    records,
                    reason: Some("graph_permission_denied"),
                };
            }
            Err(_) => {
                return SurfaceCollectResult {
                    status: if records.is_empty() {
                        "unreachable"
                    } else {
                        "partial"
                    },
                    records,
                    reason: Some("graph_query_failed"),
                };
            }
        }
    }

    SurfaceCollectResult {
        status: "measured",
        records,
        reason: None,
    }
}

async fn query_log_analytics_entra(
    adapter: &KeylessAzureAdapter,
    workspace_id: &str,
    window: &str,
) -> SurfaceCollectResult {
    if !is_safe_workspace_id(workspace_id) {
        return SurfaceCollectResult {
            status: "not_configured",
            records: Vec::new(),
            reason: None,
        };
    }
    let Ok(bearer) = adapter
        .acquire_bearer_token(LOG_ANALYTICS_RESOURCE, None)
        .await
    else {
        return SurfaceCollectResult {
            status: "token_unavailable",
            records: Vec::new(),
            reason: Some("log_analytics_token_unavailable"),
        };
    };

    let url = format!(
        "https://api.loganalytics.io/v1/workspaces/{}/query",
        workspace_id.trim()
    );
    let ago = window_kql_ago(window);
    let kql = format!(
        "union isfuzzy=true SigninLogs, AADNonInteractiveUserSignInLogs, AADServicePrincipalSignInLogs, AADManagedIdentitySignInLogs, AuditLogs \
         | where TimeGenerated > ago({ago}) \
         | project TimeGenerated, Type, \
           UserPrincipalName=coalesce(column_ifexists('UserPrincipalName', ''), column_ifexists('ServicePrincipalName', ''), column_ifexists('AppId', ''), ''), \
           IPAddress=coalesce(column_ifexists('IPAddress', ''), ''), \
           ResultType=coalesce(tostring(column_ifexists('ResultType', '')), ''), \
           ConditionalAccessStatus=coalesce(column_ifexists('ConditionalAccessStatus', ''), ''), \
           RiskLevelDuringSignIn=coalesce(column_ifexists('RiskLevelDuringSignIn', ''), column_ifexists('RiskLevelAggregated', ''), ''), \
           RiskState=coalesce(column_ifexists('RiskState', ''), ''), \
           RiskDetail=coalesce(column_ifexists('RiskDetail', ''), ''), \
           RiskEventTypes_V2=column_ifexists('RiskEventTypes_V2', dynamic(null)), \
           LocationDetails=column_ifexists('LocationDetails', dynamic(null)), \
           DeviceDetail=column_ifexists('DeviceDetail', dynamic(null)), \
           AuthenticationProtocol=coalesce(column_ifexists('AuthenticationProtocol', ''), ''), \
           AuthenticationRequirement=coalesce(column_ifexists('AuthenticationRequirement', ''), ''), \
           UserAgent=coalesce(column_ifexists('UserAgent', ''), ''), \
           AppDisplayName=coalesce(column_ifexists('AppDisplayName', ''), ''), \
           AppId=coalesce(column_ifexists('AppId', ''), ''), \
           ResourceDisplayName=coalesce(column_ifexists('ResourceDisplayName', ''), ''), \
           ClientAppUsed=coalesce(column_ifexists('ClientAppUsed', ''), ''), \
           OperationName=coalesce(column_ifexists('OperationName', ''), ''), \
           InitiatedBy=column_ifexists('InitiatedBy', dynamic(null)), \
           TargetResources=column_ifexists('TargetResources', dynamic(null)) \
         | order by TimeGenerated desc \
         | take 1000"
    );
    let body = json!({ "query": kql });
    let client = build_https_client();
    let Ok(req) = Request::builder()
        .method(Method::POST)
        .uri(&url)
        .header("authorization", format!("Bearer {bearer}"))
        .header("content-type", "application/json")
        .header("accept", "application/json")
        .header("user-agent", "fdai-console-entra-monitor/1.0")
        .body(Full::new(Bytes::from(body.to_string())))
    else {
        return SurfaceCollectResult {
            status: "unreachable",
            records: Vec::new(),
            reason: Some("log_analytics_req_build_failed"),
        };
    };

    let resp = match tokio::time::timeout(Duration::from_secs(HTTP_TIMEOUT_SECS), client.request(req)).await {
        Ok(Ok(r)) => r,
        _ => {
            return SurfaceCollectResult {
                status: "unreachable",
                records: Vec::new(),
                reason: Some("log_analytics_unreachable"),
            };
        }
    };

    let status = resp.status();
    if status.as_u16() == 401 || status.as_u16() == 403 {
        return SurfaceCollectResult {
            status: "permission_denied",
            records: Vec::new(),
            reason: Some("log_analytics_permission_denied"),
        };
    }
    if !status.is_success() {
        return SurfaceCollectResult {
            status: "unreachable",
            records: Vec::new(),
            reason: Some("log_analytics_http_error"),
        };
    }

    let limited = Limited::new(resp.into_body(), MAX_HTTP_BODY_BYTES);
    let Ok(Ok(collected)) =
        tokio::time::timeout(Duration::from_secs(HTTP_TIMEOUT_SECS), limited.collect()).await
    else {
        return SurfaceCollectResult {
            status: "unreachable",
            records: Vec::new(),
            reason: Some("log_analytics_body_failed"),
        };
    };

    let Ok(payload) = serde_json::from_slice::<Value>(&collected.to_bytes()) else {
        return SurfaceCollectResult {
            status: "unreachable",
            records: Vec::new(),
            reason: Some("log_analytics_invalid_json"),
        };
    };

    let rows = parse_log_analytics_table_rows(&payload);
    SurfaceCollectResult {
        status: "measured",
        records: rows,
        reason: None,
    }
}

fn parse_log_analytics_table_rows(payload: &Value) -> Vec<Value> {
    let mut out = Vec::new();
    let Some(tables) = payload.get("tables").and_then(Value::as_array) else {
        return out;
    };
    let Some(first) = tables.first() else {
        return out;
    };
    let cols: Vec<String> = first
        .get("columns")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|c| c.get("name").and_then(Value::as_str).map(String::from))
                .collect()
        })
        .unwrap_or_default();
    if cols.is_empty() {
        return out;
    }
    if let Some(rows) = first.get("rows").and_then(Value::as_array) {
        for row in rows {
            if let Some(cells) = row.as_array() {
                let mut obj = Map::new();
                for (col, cell) in cols.iter().zip(cells.iter()) {
                    obj.insert(col.clone(), cell.clone());
                }
                out.push(Value::Object(obj));
            }
        }
    }
    out
}

fn contains_client_token(hay: &str, token: &str) -> bool {
    if token.is_empty() || hay.len() < token.len() {
        return false;
    }
    let bytes = hay.as_bytes();
    let tlen = token.len();
    let mut offset = 0usize;
    while let Some(rel) = hay[offset..].find(token) {
        let start = offset + rel;
        let end = start + tlen;
        let left_ok = start == 0 || !bytes[start - 1].is_ascii_alphanumeric();
        let right_ok = end == bytes.len() || !bytes[end].is_ascii_alphanumeric();
        if left_ok && right_ok {
            return true;
        }
        offset = start + 1;
        while offset < hay.len() && !hay.is_char_boundary(offset) {
            offset += 1;
        }
    }
    false
}

fn is_legacy_auth_record(rec: &EntraSignInRecord) -> bool {
    let client = rec.client_app_used.trim().to_ascii_lowercase();
    let proto = rec.authentication_protocol.trim().to_ascii_lowercase();
    let legacy_clients = [
        "imap",
        "imap4",
        "pop3",
        "pop",
        "smtp",
        "exchange activesync",
        "other clients",
        "autodiscover",
        "mapi over http",
        "offline address book",
        "exchange web services",
        "authenticated smtp",
    ];
    let legacy_proto = matches!(proto.as_str(), "ropc" | "basic" | "ntlm" | "legacy");
    legacy_proto
        || legacy_clients
            .iter()
            .any(|tok| contains_client_token(&client, tok))
}

fn classify_signin_signal_category(signal_id: &str, kind: ActivitySignalKind) -> (&'static str, &'static str, &'static str) {
    if signal_id.starts_with("entra-ip-spray-compromise-") {
        ("password_spray", "critical", "T1110.003")
    } else if signal_id.starts_with("entra-ip-spray-") || signal_id.starts_with("entra-user-bruteforce-") {
        ("password_spray", "high", "T1110.003")
    } else if signal_id.starts_with("entra-breakout-") {
        ("password_spray", "critical", "T1110.001")
    } else if signal_id.starts_with("entra-impossible-travel-") {
        ("impossible_travel", "critical", "T1078")
    } else if signal_id.starts_with("entra-mfa-fatigue-compromise-") {
        ("mfa_fatigue", "critical", "T1621")
    } else if signal_id.starts_with("entra-mfa-fatigue-") {
        ("mfa_fatigue", "high", "T1621")
    } else if signal_id.starts_with("entra-ca-block-burst-") {
        ("ca_block_burst", "high", "T1078.004")
    } else if signal_id.starts_with("entra-risk-") {
        ("high_risk_signin", "critical", "T1078.004")
    } else if signal_id.contains("sp-secret") || signal_id.contains("secret") {
        ("revoked_sp_secret", "high", "T1528")
    } else if signal_id.contains("ropc") || signal_id.contains("legacy") {
        ("legacy_auth", "high", "T1078")
    } else {
        match kind {
            ActivitySignalKind::RbacEscalation | ActivitySignalKind::StealthPersistenceMutated => {
                ("high_risk_signin", "critical", "T1078.004")
            }
            ActivitySignalKind::DeniedProbeAttempt => ("password_spray", "medium", "T1110"),
            _ => ("signin_anomaly", "medium", "T1078"),
        }
    }
}

fn signin_category_copy(category: &str, severity: &str) -> (String, String, String, String) {
    match category {
        "password_spray" => (
            if severity == "critical" {
                String::from("다수 계정 대상 패스워드 스프레이 이후 성공 로그인 정황이 감지되었습니다.")
            } else {
                String::from("동일 발신지 또는 계정 대상 반복 자격 증명 실패(패스워드 스프레이)가 감지되었습니다.")
            },
            if severity == "critical" {
                String::from("Password spray followed by a successful sign-in was detected.")
            } else {
                String::from("Repeated credential failures consistent with password spray were detected.")
            },
            String::from("대상 세션 토큰을 즉시 폐기하고 발신 IP 차단 및 스마트 잠금·조건부 액세스 정책을 점검하세요."),
            String::from("Revoke active sessions immediately, block the source IP range, and verify Smart Lockout and Conditional Access policies."),
        ),
        "impossible_travel" => (
            String::from("짧은 시간 내 지리적으로 불가능한 두 위치에서의 성공 로그인이 감지되었습니다."),
            String::from("Successful sign-ins from geographically impossible locations within a short interval were detected."),
            String::from("세션 리프레시 토큰을 폐기하고 최근 등록된 인증 수단 및 앱 동의 내역을 확인하세요."),
            String::from("Revoke refresh tokens and review recently registered authentication methods and OAuth consents."),
        ),
        "mfa_fatigue" => (
            String::from("반복적인 MFA 거부 이후 인증 시도(MFA 피로 공격) 패턴이 감지되었습니다."),
            String::from("Repeated MFA denials consistent with MFA fatigue prompting were detected."),
            String::from("계정 암호를 재설정하고 번호 일치(Number Matching) 및 피싱 방지 MFA(FIDO2) 적용을 확인하세요."),
            String::from("Reset the account password and verify Number Matching or phishing-resistant MFA enforcement."),
        ),
        "revoked_sp_secret" => (
            String::from("무효화되었거나 만료된 서비스 주체 클라이언트 시크릿·인증서 재사용 시도가 감지되었습니다."),
            String::from("Authentication attempts using an invalid or expired service principal secret or certificate were detected."),
            String::from("워크로드의 관리 ID 전환을 검토하고 잔존 만료 자격 증명 및 호출 워크로드를 정리하세요."),
            String::from("Migrate the workload to Managed Identity and purge stale client secrets from calling workloads."),
        ),
        "legacy_auth" => (
            String::from("MFA를 우회할 수 있는 레거시 인증 프로토콜(ROPC/IMAP/SMTP 등) 사용이 감지되었습니다."),
            String::from("Legacy authentication protocol usage that can bypass MFA was detected."),
            String::from("조건부 액세스에서 레거시 인증 차단을 강제하고 최신 OAuth2 클라이언트로 전환하세요."),
            String::from("Enforce Block Legacy Authentication in Conditional Access and migrate clients to modern OAuth2."),
        ),
        "ca_block_burst" => (
            String::from("조건부 액세스 정책에 의한 반복 차단 급증이 감지되었습니다."),
            String::from("A burst of Conditional Access policy blocks was detected."),
            String::from("차단된 로그인의 디바이스 준수 상태 및 자격 증명 탈취 여부를 점검하세요."),
            String::from("Verify device compliance posture and check whether credentials were compromised."),
        ),
        _ => (
            String::from("Entra ID 고위험 로그인 이상 징후가 감지되었습니다."),
            String::from("High-risk Entra ID sign-in anomaly was detected."),
            String::from("위험 로그인 상세 컨텍스트와 최근 활동 이력을 검토하고 필요 시 세션을 무효화하세요."),
            String::from("Review sign-in risk context and recent account activity, and revoke sessions if unauthorized."),
        ),
    }
}

fn audit_initiator_raw(row: &Value) -> (String, String) {
    let initiated = row.get("initiatedBy");
    let user = initiated.and_then(|v| v.get("user"));
    let app = initiated.and_then(|v| v.get("app"));

    let actor = user
        .and_then(|u| u.get("userPrincipalName").and_then(Value::as_str))
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            user.and_then(|u| u.get("id").and_then(Value::as_str))
                .filter(|s| !s.trim().is_empty())
        })
        .or_else(|| {
            app.and_then(|a| a.get("servicePrincipalId").and_then(Value::as_str))
                .filter(|s| !s.trim().is_empty())
        })
        .or_else(|| {
            app.and_then(|a| a.get("appId").and_then(Value::as_str))
                .filter(|s| !s.trim().is_empty())
        })
        .or_else(|| {
            app.and_then(|a| a.get("displayName").and_then(Value::as_str))
                .filter(|s| !s.trim().is_empty())
        })
        .unwrap_or("")
        .to_string();

    let ip = user
        .and_then(|u| u.get("ipAddress").and_then(Value::as_str))
        .unwrap_or("")
        .to_string();

    (actor, ip)
}

fn audit_target_hint(row: &Value) -> (String, bool) {
    let mut target_id = String::new();
    let mut has_high_priv_role = false;

    if let Some(targets) = row.get("targetResources").and_then(Value::as_array) {
        for tgt in targets {
            let display = tgt
                .get("displayName")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let id = tgt.get("id").and_then(Value::as_str).unwrap_or_default();
            if target_id.is_empty() {
                if !id.trim().is_empty() {
                    target_id = id.trim().to_string();
                } else if !display.trim().is_empty() {
                    target_id = display.trim().to_string();
                }
            }
            let low = display.to_ascii_lowercase();
            if low.contains("global administrator")
                || low.contains("privileged role administrator")
                || low.contains("security administrator")
                || low.contains("application administrator")
                || low.contains("cloud application administrator")
                || low.contains("company administrator")
            {
                has_high_priv_role = true;
            }
            if let Some(props) = tgt.get("modifiedProperties").and_then(Value::as_array) {
                for prop in props {
                    let new_val = prop
                        .get("newValue")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_ascii_lowercase();
                    if new_val.contains("global administrator")
                        || new_val.contains("privileged role administrator")
                        || new_val.contains("company administrator")
                    {
                        has_high_priv_role = true;
                    }
                }
            }
        }
    }
    (target_id, has_high_priv_role)
}

type AuditSpTrackingHit = (String, String, i64);

fn classify_directory_audit_event(
    row: &Value,
    default_ts_ms: i64,
    key: &hmac::Key,
    idx: usize,
) -> Option<(NormalizedEntraSignal, Option<AuditSpTrackingHit>)> {
    let activity = row
        .get("activityDisplayName")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim();
    if activity.is_empty() {
        return None;
    }
    let low = activity.to_ascii_lowercase();
    let ts_ms = row
        .get("activityDateTime")
        .and_then(Value::as_str)
        .and_then(parse_iso8601_utc_ms)
        .unwrap_or(default_ts_ms);
    let (actor_raw, ip_raw) = audit_initiator_raw(row);
    let actor_hmac = pseudonymize_with_key(key, "actor", &actor_raw);
    let ip_hmac = pseudonymize_with_key(key, "ip", &ip_raw);
    let (target_raw, is_high_priv_role) = audit_target_hint(row);

    let (category, severity, mitre, summary_ko, summary_en, action_ko, action_en, sp_track) =
        if low.contains("add member to role")
            || low.contains("add eligible member to role")
            || low.contains("add scoped member to role")
        {
            let sev = if is_high_priv_role { "critical" } else { "high" };
            (
                "privileged_role_change",
                sev,
                "T1098.003",
                if is_high_priv_role {
                    String::from("전역 관리자 또는 특권 역할 관리자 권한 부여가 감지되었습니다.")
                } else {
                    String::from("Entra ID 디렉터리 역할 멤버 추가 변경이 감지되었습니다.")
                },
                if is_high_priv_role {
                    String::from("Global Administrator or Privileged Role Administrator assignment was detected.")
                } else {
                    String::from("Entra ID directory role member assignment was detected.")
                },
                String::from("PIM 승인 티켓 및 변경 창구 일치 여부를 즉시 검증하고 미승인 권한을 회수하세요."),
                String::from("Verify PIM approval ticket and change window immediately, and revoke unauthorized role grants."),
                None,
            )
        } else if low.contains("add service principal credentials")
            || low.contains("add application credentials")
            || low.contains("add service principal password")
            || low.contains("add key credential")
            || low.contains("certificates and secrets management")
            || low.contains("add owner to application")
            || low.contains("add owner to service principal")
            || low.contains("federated identity credential")
        {
            let app_pseudo = pseudonymize_app(key, if target_raw.is_empty() { &actor_raw } else { &target_raw });
            (
                "app_credential_change",
                "critical",
                "T1098.001",
                String::from("애플리케이션 또는 서비스 주체에 신규 시크릿·인증서·페더레이션 자격 증명 또는 소유자가 추가되었습니다."),
                String::from("A new secret, certificate, federated identity credential, or owner was added to an application or service principal."),
                String::from("신규 등록된 앱 자격 증명(OIDC 페더레이션 포함)의 승인 근거를 확인하고 미인가 시크릿은 즉시 폐기하세요."),
                String::from("Validate authorization for the newly added application credential (including OIDC federation) and revoke any unapproved credentials."),
                Some((app_pseudo, String::from("audit_credential_added"), ts_ms)),
            )
        } else if low.contains("conditional access policy")
            || low.contains("named location")
            || (low.contains("domain") && low.contains("federat"))
        {
            let is_domain_fed = low.contains("domain") && low.contains("federat");
            let sev = if low.contains("delete") || is_domain_fed {
                "critical"
            } else {
                "high"
            };
            let mitre = if is_domain_fed { "T1484.002" } else { "T1562.001" };
            (
                "ca_policy_change",
                sev,
                mitre,
                if is_domain_fed {
                    String::from("Entra ID 도메인 페더레이션 설정 변경(Golden SAML 위험)이 감지되었습니다.")
                } else if low.contains("named location") {
                    String::from("조건부 액세스 신뢰 위치(Named Location) 변경이 감지되었습니다.")
                } else if low.contains("delete") {
                    String::from("조건부 액세스(Conditional Access) 정책 삭제가 감지되었습니다.")
                } else {
                    String::from("조건부 액세스(Conditional Access) 정책 변경이 감지되었습니다.")
                },
                if is_domain_fed {
                    String::from("Entra ID domain federation settings modification (Golden SAML risk) was detected.")
                } else if low.contains("named location") {
                    String::from("Conditional Access Named Location modification was detected.")
                } else if low.contains("delete") {
                    String::from("Deletion of a Conditional Access policy was detected.")
                } else {
                    String::from("Modification of a Conditional Access policy was detected.")
                },
                String::from("제외 대상·신뢰 IP·페더레이션 신뢰 변경 여부를 즉시 비교 검토하고 기준 정책으로 복원하세요."),
                String::from("Diff the policy, trusted IP, or federation change for unauthorized exclusions or trust modifications and restore the baseline."),
                None,
            )
        } else if low.contains("consent to application")
            || low.contains("add app role assignment")
            || low.contains("add oauth2permissiongrant")
            || low.contains("delegated permission grant")
        {
            (
                "consent_grant_change",
                "high",
                "T1550.001",
                String::from("OAuth 애플리케이션 권한 동의 또는 앱 역할 부여가 감지되었습니다."),
                String::from("OAuth application consent or app role assignment was granted."),
                String::from("부여된 Graph 권한 범위(Mail.Read, Directory.ReadWrite.All 등)를 점검하고 불필요한 동의를 철회하세요."),
                String::from("Inspect granted Graph scopes (e.g. Mail.Read, Directory.ReadWrite.All) and revoke unapproved consents."),
                None,
            )
        } else if low.contains("security info")
            || low.contains("authentication method")
            || low.contains("strongauthentication")
            || low.contains("reset user password")
        {
            let sev = if low.contains("admin") || low.contains("deleted") {
                "high"
            } else {
                "medium"
            };
            (
                "mfa_auth_method_change",
                sev,
                "T1098.005",
                String::from("사용자 MFA 또는 인증 수단 등록·변경·삭제 이벤트가 감지되었습니다."),
                String::from("User MFA or authentication method registration, modification, or deletion was detected."),
                String::from("본인 또는 승인된 헬프데스크 요청 여부를 확인하고 미인가 인증 수단을 제거하세요."),
                String::from("Confirm whether the change was user-initiated or ticketed, and remove unauthorized authentication methods."),
                None,
            )
        } else {
            return None;
        };

    let signal = NormalizedEntraSignal {
        signal_id: format!("entra-audit-{category}-{actor_hmac}-{ts_ms}-{idx}"),
        timestamp_ms: ts_ms,
        timestamp_utc: unix_ms_to_utc_rfc3339(ts_ms),
        plane: "entra_audit",
        category,
        severity,
        mitre_technique: mitre,
        actor_hmac,
        ip_hmac,
        summary_ko,
        summary_en,
        recommended_action_ko: action_ko,
        recommended_action_en: action_en,
    };

    Some((signal, sp_track))
}

fn severity_rank(sev: &str) -> u8 {
    match sev {
        "critical" => 3,
        "high" => 2,
        "medium" => 1,
        _ => 0,
    }
}

struct AnalysisEnvelopeMeta<'a> {
    window: &'a str,
    measurement_state: &'a str,
    reason: &'a str,
    signins_status: &'a str,
    audits_status: &'a str,
    la_status: &'a str,
    now_ms: i64,
}

fn analyze_entra_payloads_with_key(
    signin_rows: &[Value],
    audit_rows: &[Value],
    la_rows: &[Value],
    meta: &AnalysisEnvelopeMeta<'_>,
    key: &hmac::Key,
) -> Value {
    let now_ms = meta.now_ms;
    let mut all_signin_records: Vec<EntraSignInRecord> =
        Vec::with_capacity(signin_rows.len() + la_rows.len());
    for row in signin_rows.iter().chain(la_rows.iter()) {
        all_signin_records.push(parse_entra_signin_record_from_json(row, now_ms));
    }

    let report = evaluate_entra_signin_records(&all_signin_records, now_ms);

    let mut counts = AnalysisCounts {
        signins_evaluated: all_signin_records.len() as u64,
        audit_events_evaluated: audit_rows.len() as u64,
        ..AnalysisCounts::default()
    };
    let mut category_counts: BTreeMap<String, u64> = BTreeMap::new();
    let mut daily_map: BTreeMap<String, DailyBucket> = BTreeMap::new();
    let mut actor_map: BTreeMap<String, ActorAgg> = BTreeMap::new();
    let mut sp_track_map: BTreeMap<(String, String), SpSecretTrackerEntry> = BTreeMap::new();
    let mut legacy_auth_buckets: BTreeMap<(String, String, bool), (u64, i64)> = BTreeMap::new();
    let mut signals: Vec<NormalizedEntraSignal> = Vec::new();

    for rec in &all_signin_records {
        let ts = if rec.timestamp_ms > 0 {
            rec.timestamp_ms
        } else {
            now_ms
        };
        let day = unix_ms_to_utc_date(ts);
        let bucket = daily_map.entry(day).or_default();
        bucket.total_events += 1;

        if let Some(code) = rec.error_code {
            let class = classify_entra_error_code(code);
            if matches!(
                class,
                EntraSignInErrorClass::InvalidClientSecret
                    | EntraSignInErrorClass::ExpiredClientSecret
                    | EntraSignInErrorClass::InvalidClientCertificate
                    | EntraSignInErrorClass::UnregisteredAppOrSp
            ) {
                counts.revoked_sp_secret_hits += 1;
                bucket.high_risk_events += 1;
                let app_raw = if !rec.app_id.trim().is_empty() {
                    rec.app_id.as_str()
                } else if !rec.service_principal_id.trim().is_empty() {
                    rec.service_principal_id.as_str()
                } else if !rec.app_display_name.trim().is_empty() {
                    rec.app_display_name.as_str()
                } else {
                    rec.user_principal_name.as_str()
                };
                let app_pseudo = pseudonymize_app(key, app_raw);
                let event_type = match class {
                    EntraSignInErrorClass::InvalidClientSecret => "invalid_client_secret",
                    EntraSignInErrorClass::ExpiredClientSecret => "expired_client_secret",
                    EntraSignInErrorClass::InvalidClientCertificate => "invalid_client_cert",
                    _ => "unregistered_app_probe",
                };
                let sev = if class == EntraSignInErrorClass::InvalidClientSecret {
                    "high"
                } else {
                    "medium"
                };
                let entry = sp_track_map
                    .entry((app_pseudo.clone(), event_type.to_string()))
                    .or_insert_with(|| SpSecretTrackerEntry {
                        app_pseudonym: app_pseudo,
                        event_type: event_type.to_string(),
                        error_code: Some(code),
                        count: 0,
                        severity: sev,
                        first_seen_ms: ts,
                        last_seen_ms: ts,
                        recommendation_ko: String::from(
                            "폐기·만료된 시크릿을 호출하는 워크로드를 식별해 관리 ID 또는 신규 시크릿으로 교체하세요.",
                        ),
                        recommendation_en: String::from(
                            "Identify workloads presenting revoked or expired secrets and migrate to Managed Identity or rotate credentials.",
                        ),
                    });
                entry.count += 1;
                if ts < entry.first_seen_ms {
                    entry.first_seen_ms = ts;
                }
                if ts > entry.last_seen_ms {
                    entry.last_seen_ms = ts;
                }
            }
        }

        if is_legacy_auth_record(rec) {
            let succeeded = rec.error_code.unwrap_or(0) == 0;
            if succeeded {
                counts.legacy_auth_hits += 1;
                bucket.high_risk_events += 1;
            }
            let actor_hmac = pseudonymize_with_key(key, "actor", &rec.user_principal_name);
            let ip_hmac = pseudonymize_with_key(key, "ip", &rec.ip_address);
            let entry = legacy_auth_buckets
                .entry((actor_hmac, ip_hmac, succeeded))
                .or_insert((0, ts));
            entry.0 += 1;
            if ts > entry.1 {
                entry.1 = ts;
            }
        }
    }

    for ((actor_hmac, ip_hmac, succeeded), (attempts, last_ts)) in legacy_auth_buckets {
        if succeeded {
            let (s_ko, s_en, a_ko, a_en) = signin_category_copy("legacy_auth", "high");
            let suffix_ko = if attempts > 1 {
                format!(" (성공 {attempts}회)")
            } else {
                String::new()
            };
            let suffix_en = if attempts > 1 {
                format!(" ({attempts} succeeded)")
            } else {
                String::new()
            };
            signals.push(NormalizedEntraSignal {
                signal_id: format!("entra-signin-legacy_auth-{actor_hmac}-{last_ts}"),
                timestamp_ms: last_ts,
                timestamp_utc: unix_ms_to_utc_rfc3339(last_ts),
                plane: "entra_signin",
                category: "legacy_auth",
                severity: "high",
                mitre_technique: "T1078",
                actor_hmac,
                ip_hmac,
                summary_ko: format!("{s_ko}{suffix_ko}"),
                summary_en: format!("{s_en}{suffix_en}"),
                recommended_action_ko: a_ko,
                recommended_action_en: a_en,
            });
        } else {
            signals.push(NormalizedEntraSignal {
                signal_id: format!("entra-signin-legacy_auth_blocked-{actor_hmac}-{last_ts}"),
                timestamp_ms: last_ts,
                timestamp_utc: unix_ms_to_utc_rfc3339(last_ts),
                plane: "entra_signin",
                category: "legacy_auth_blocked",
                severity: "low",
                mitre_technique: "T1078",
                actor_hmac,
                ip_hmac,
                summary_ko: format!(
                    "조건부 액세스 또는 인증 정책에 의해 차단된 레거시 인증 시도가 관측되었습니다. (차단 {attempts}회)"
                ),
                summary_en: format!(
                    "Legacy authentication attempts were blocked by Conditional Access or sign-in policy ({attempts} blocked)."
                ),
                recommended_action_ko: String::from(
                    "차단 정책은 정상 동작 중입니다. 잔존 레거시 클라이언트(IMAP/SMTP 등)를 최신 OAuth2로 전환하세요.",
                ),
                recommended_action_en: String::from(
                    "Blocking policy is working as intended; migrate remaining legacy mail/script clients to modern OAuth2.",
                ),
            });
        }
    }

    // Emit one aggregated signal per SP secret anomaly bucket so signal stream remains concise & Zero-PII
    for entry in sp_track_map.values() {
        let (s_ko, s_en, a_ko, a_en) = signin_category_copy("revoked_sp_secret", entry.severity);
        signals.push(NormalizedEntraSignal {
            signal_id: format!(
                "entra-signin-revoked_sp_secret-{}-{}",
                entry.app_pseudonym, entry.last_seen_ms
            ),
            timestamp_ms: entry.last_seen_ms,
            timestamp_utc: unix_ms_to_utc_rfc3339(entry.last_seen_ms),
            plane: "entra_signin",
            category: "revoked_sp_secret",
            severity: entry.severity,
            mitre_technique: "T1528",
            actor_hmac: entry.app_pseudonym.clone(),
            ip_hmac: String::from("ip_unknown"),
            summary_ko: format!("{s_ko} (반복 {}회)", entry.count),
            summary_en: format!("{s_en} ({} attempts)", entry.count),
            recommended_action_ko: a_ko,
            recommended_action_en: a_en,
        });
    }

    // Convert domain-core sign-in detection signals into Zero-PII normalized signals
    for (idx, sig) in report.signals.iter().enumerate() {
        let (category, severity, mitre) = classify_signin_signal_category(&sig.signal_id, sig.kind);
        let ts = if sig.event_time_ms > 0 {
            sig.event_time_ms
        } else {
            now_ms
        };
        let is_ip_actor = sig.actor_id.contains('.') && !sig.actor_id.contains('@');
        let actor_hmac = if is_ip_actor {
            pseudonymize_with_key(key, "actor", &sig.target_node_id)
        } else {
            pseudonymize_with_key(key, "actor", &sig.actor_id)
        };
        let ip_hmac = if is_ip_actor {
            pseudonymize_with_key(key, "ip", &sig.actor_id)
        } else {
            String::from("ip_unknown")
        };
        let (s_ko, s_en, a_ko, a_en) = signin_category_copy(category, severity);
        let day = unix_ms_to_utc_date(ts);
        daily_map.entry(day).or_default().high_risk_events += 1;

        signals.push(NormalizedEntraSignal {
            signal_id: format!("entra-signin-{category}-{actor_hmac}-{ts}-{idx}"),
            timestamp_ms: ts,
            timestamp_utc: unix_ms_to_utc_rfc3339(ts),
            plane: "entra_signin",
            category,
            severity,
            mitre_technique: mitre,
            actor_hmac,
            ip_hmac,
            summary_ko: s_ko,
            summary_en: s_en,
            recommended_action_ko: a_ko,
            recommended_action_en: a_en,
        });
    }

    // Analyze directory audit events deterministically
    for (idx, row) in audit_rows.iter().enumerate() {
        let ts = row
            .get("activityDateTime")
            .and_then(Value::as_str)
            .and_then(parse_iso8601_utc_ms)
            .unwrap_or(now_ms);
        let day = unix_ms_to_utc_date(ts);
        daily_map.entry(day.clone()).or_default().total_events += 1;

        if let Some((sig, sp_track)) = classify_directory_audit_event(row, now_ms, key, idx) {
            let bucket = daily_map.entry(day).or_default();
            bucket.audit_changes += 1;
            if matches!(sig.severity, "critical" | "high") {
                bucket.high_risk_events += 1;
            }
            if let Some((app_pseudo, ev_type, ev_ts)) = sp_track {
                let entry = sp_track_map
                    .entry((app_pseudo.clone(), ev_type.clone()))
                    .or_insert_with(|| SpSecretTrackerEntry {
                        app_pseudonym: app_pseudo,
                        event_type: ev_type,
                        error_code: None,
                        count: 0,
                        severity: "critical",
                        first_seen_ms: ev_ts,
                        last_seen_ms: ev_ts,
                        recommendation_ko: String::from(
                            "신규 추가된 서비스 주체 자격 증명의 변경 승인 이력을 확인하고 미승인 키를 제거하세요.",
                        ),
                        recommendation_en: String::from(
                            "Verify change approval for the newly added service principal credential and remove unapproved keys.",
                        ),
                    });
                entry.count += 1;
                if ev_ts < entry.first_seen_ms {
                    entry.first_seen_ms = ev_ts;
                }
                if ev_ts > entry.last_seen_ms {
                    entry.last_seen_ms = ev_ts;
                }
            }
            signals.push(sig);
        }
    }

    // High-frequency account creation / privilege / credential burst detection over directory audits
    let m365_audit_records: Vec<fdai_domain_core::subscription_security_shield::M365AuditRecord> =
        audit_rows
            .iter()
            .map(|row| {
                fdai_domain_core::subscription_security_shield::parse_m365_audit_record_from_json(
                    row,
                    now_ms,
                )
            })
            .filter(|rec| !rec.operation.trim().is_empty())
            .collect();
    let acct_events = fdai_domain_core::subscription_security_shield::extract_account_creation_events_from_m365_audits(
        &m365_audit_records,
        now_ms,
    );
    for burst in fdai_domain_core::subscription_security_shield::evaluate_account_creation_bursts(
        &acct_events,
        now_ms,
    ) {
        let b_ts = if burst.event_time_ms > 0 {
            burst.event_time_ms
        } else {
            now_ms
        };
        let actor_hmac = pseudonymize_with_key(key, "actor", &burst.actor_id);
        let sev = if burst.anomaly_score_x100 >= 850 {
            "critical"
        } else {
            "high"
        };
        signals.push(NormalizedEntraSignal {
            signal_id: format!("entra-burst-{}-{}", burst.signal_id, b_ts),
            timestamp_ms: b_ts,
            timestamp_utc: unix_ms_to_utc_rfc3339(b_ts),
            plane: "entra_audit",
            category: "account_creation_burst",
            severity: sev,
            mitre_technique: "T1136.003",
            actor_hmac,
            ip_hmac: String::from("n/a"),
            summary_ko: format!("고빈도 계정·권한·자격증명 대량 생성 공격 의심: {}", burst.detail),
            summary_en: burst.detail,
            recommended_action_ko: String::from(
                "행위자 세션을 즉시 철회하고 대량 생성된 계정·게스트·앱·역할 할당을 전수 회수하세요.",
            ),
            recommended_action_en: String::from(
                "Revoke the actor's sessions immediately and audit/remove bulk-created accounts, guests, apps, or role grants.",
            ),
        });
    }

    // Tally summary counters, category counts, and actor aggregates
    for sig in &signals {
        counts.total_signals += 1;
        match sig.severity {
            "critical" => counts.critical_signals += 1,
            "high" => counts.high_signals += 1,
            _ => counts.medium_signals += 1,
        }
        match sig.category {
            "password_spray" => counts.password_spray_hits += 1,
            "impossible_travel" => counts.impossible_travel_hits += 1,
            "mfa_fatigue" => counts.mfa_fatigue_hits += 1,
            "privileged_role_change" => counts.privileged_role_changes += 1,
            "app_credential_change" => counts.app_credential_changes += 1,
            "ca_policy_change" => counts.ca_policy_changes += 1,
            "consent_grant_change" => counts.consent_grant_changes += 1,
            _ => {}
        }
        *category_counts.entry(sig.category.to_string()).or_insert(0) += 1;

        let agg = actor_map.entry(sig.actor_hmac.clone()).or_default();
        agg.hit_count += 1;
        agg.planes.insert(sig.plane);
        *agg.category_counts.entry(sig.category).or_insert(0) += 1;
    }

    // Sort signals highest severity FIRST, then newest timestamp, so newer medium alerts
    // never evict older CRITICAL intrusion signals at the 120-item ceiling.
    signals.sort_by(|a, b| {
        severity_rank(b.severity)
            .cmp(&severity_rank(a.severity))
            .then_with(|| b.timestamp_ms.cmp(&a.timestamp_ms))
    });
    signals.truncate(120);

    // Build daily summary with deterministic spike detection
    let avg_total = if daily_map.is_empty() {
        0.0
    } else {
        let sum: u64 = daily_map.values().map(|b| b.total_events).sum();
        (sum as f64) / (daily_map.len() as f64)
    };
    let daily_summary: Vec<Value> = daily_map
        .into_iter()
        .map(|(date, b)| {
            let spike = b.high_risk_events >= 3
                || b.audit_changes >= 3
                || (b.total_events >= 5 && (b.total_events as f64) > avg_total * 2.0);
            json!({
                "date": date,
                "total_events": b.total_events,
                "high_risk_events": b.high_risk_events,
                "audit_changes": b.audit_changes,
                "spike_flag": spike
            })
        })
        .collect();

    // Build top pseudonymized actors (top 10)
    let mut actors_vec: Vec<(String, ActorAgg)> = actor_map.into_iter().collect();
    actors_vec.sort_by(|a, b| b.1.hit_count.cmp(&a.1.hit_count).then_with(|| a.0.cmp(&b.0)));
    actors_vec.truncate(10);
    let top_pseudonymized_actors: Vec<Value> = actors_vec
        .into_iter()
        .map(|(actor_hmac, agg)| {
            let top_cat = agg
                .category_counts
                .iter()
                .max_by_key(|(_, cnt)| *cnt)
                .map(|(cat, _)| *cat)
                .unwrap_or("signin_anomaly");
            let planes: Vec<&'static str> = agg.planes.into_iter().collect();
            json!({
                "actor_hmac": actor_hmac,
                "hit_count": agg.hit_count,
                "planes": planes,
                "top_category": top_cat
            })
        })
        .collect();

    // Build SP secret tracking list
    let mut sp_entries: Vec<SpSecretTrackerEntry> = sp_track_map.into_values().collect();
    sp_entries.sort_by(|a, b| {
        severity_rank(b.severity)
            .cmp(&severity_rank(a.severity))
            .then_with(|| b.count.cmp(&a.count))
    });
    sp_entries.truncate(20);
    let sp_secret_tracking: Vec<Value> = sp_entries
        .into_iter()
        .map(|e| {
            json!({
                "app_pseudonym": e.app_pseudonym,
                "event_type": e.event_type,
                "error_code": e.error_code,
                "count": e.count,
                "severity": e.severity,
                "first_seen_utc": unix_ms_to_utc_rfc3339(e.first_seen_ms),
                "last_seen_utc": unix_ms_to_utc_rfc3339(e.last_seen_ms),
                "recommendation_ko": e.recommendation_ko,
                "recommendation_en": e.recommendation_en
            })
        })
        .collect();

    let recent_signals: Vec<Value> = signals
        .into_iter()
        .map(|s| {
            json!({
                "signal_id": s.signal_id,
                "timestamp_utc": s.timestamp_utc,
                "plane": s.plane,
                "category": s.category,
                "severity": s.severity,
                "mitre_technique": s.mitre_technique,
                "actor_hmac": s.actor_hmac,
                "ip_hmac": s.ip_hmac,
                "summary_ko": s.summary_ko,
                "summary_en": s.summary_en,
                "recommended_action_ko": s.recommended_action_ko,
                "recommended_action_en": s.recommended_action_en
            })
        })
        .collect();

    let remediation_checklist = build_remediation_checklist(&counts);

    json!({
        "schema_version": ENTRA_LOG_SCHEMA_VERSION,
        "measurement_state": meta.measurement_state,
        "is_sample": false,
        "reason": meta.reason,
        "collected_at_utc": unix_ms_to_utc_rfc3339(now_ms),
        "poll_interval_secs": configured_poll_interval_secs(),
        "window": normalize_window(meta.window),
        "execution_authority": false,
        "zero_pii_enforced": true,
        "source_surfaces": {
            "entra_graph_signins": { "status": meta.signins_status, "records": signin_rows.len() },
            "entra_graph_directory_audits": { "status": meta.audits_status, "records": audit_rows.len() },
            "log_analytics_entra": { "status": meta.la_status, "records": la_rows.len() }
        },
        "summary": {
            "signins_evaluated": counts.signins_evaluated,
            "audit_events_evaluated": counts.audit_events_evaluated,
            "total_signals": counts.total_signals,
            "critical_signals": counts.critical_signals,
            "high_signals": counts.high_signals,
            "medium_signals": counts.medium_signals,
            "password_spray_hits": counts.password_spray_hits,
            "impossible_travel_hits": counts.impossible_travel_hits,
            "mfa_fatigue_hits": counts.mfa_fatigue_hits,
            "revoked_sp_secret_hits": counts.revoked_sp_secret_hits,
            "legacy_auth_hits": counts.legacy_auth_hits,
            "privileged_role_changes": counts.privileged_role_changes,
            "app_credential_changes": counts.app_credential_changes,
            "ca_policy_changes": counts.ca_policy_changes,
            "consent_grant_changes": counts.consent_grant_changes
        },
        "category_counts": category_counts,
        "daily_summary": daily_summary,
        "top_pseudonymized_actors": top_pseudonymized_actors,
        "sp_secret_tracking": sp_secret_tracking,
        "recent_signals": recent_signals,
        "remediation_checklist": remediation_checklist,
        "setup_guidance": setup_guidance_value()
    })
}

fn build_remediation_checklist(counts: &AnalysisCounts) -> Vec<Value> {
    let mut items = Vec::new();
    if counts.privileged_role_changes > 0 {
        items.push(json!({
            "priority": "P1",
            "category": "privileged_role_change",
            "title_ko": "특권 디렉터리 역할 부여 승인 검증",
            "title_en": "Verify Privileged Directory Role Assignments",
            "action_ko": "최근 부여된 전역 관리자·특권 역할의 PIM 승인 기록을 대조하고 미인가 영구 할당을 회수하세요.",
            "action_en": "Cross-check recent Global Admin and privileged role grants against PIM approvals and revoke permanent unauthorized assignments."
        }));
    }
    if counts.app_credential_changes > 0 || counts.revoked_sp_secret_hits > 0 {
        items.push(json!({
            "priority": "P1",
            "category": "app_credential_change",
            "title_ko": "서비스 주체 시크릿 추가·폐기 잔여 호출 정리",
            "title_en": "Audit App Credential Additions & Revoked Secret Calls",
            "action_ko": "신규 추가된 앱 시크릿의 소유권과 만료 기간을 검증하고, 폐기 시크릿 재사용 워크로드를 관리 ID로 전환하세요.",
            "action_en": "Verify ownership and TTL of newly added app secrets and migrate workloads reusing revoked secrets to Managed Identity."
        }));
    }
    if counts.ca_policy_changes > 0 {
        items.push(json!({
            "priority": "P1",
            "category": "ca_policy_change",
            "title_ko": "조건부 액세스 정책 변경 무결성 검토",
            "title_en": "Review Conditional Access Policy Modifications",
            "action_ko": "제외 그룹 추가나 보고 전용 전환 여부를 비교하고 기준 조건부 액세스 정책으로 복원하세요.",
            "action_en": "Inspect excluded groups or report-only downgrades and restore the baseline Conditional Access policy."
        }));
    }
    if counts.password_spray_hits > 0 || counts.impossible_travel_hits > 0 || counts.mfa_fatigue_hits > 0 {
        items.push(json!({
            "priority": "P1",
            "category": "signin_anomaly",
            "title_ko": "고위험 로그인 계정 세션 폐기 및 피싱 방지 MFA 점검",
            "title_en": "Revoke High-Risk Sessions & Enforce Phishing-Resistant MFA",
            "action_ko": "이상 징후가 감지된 가명화 액터 매핑 대상의 리프레시 토큰을 폐기하고 번호 일치·FIDO2 정책을 적용하세요.",
            "action_en": "Revoke refresh tokens for affected accounts and enforce Number Matching or FIDO2 phishing-resistant MFA."
        }));
    }
    if counts.legacy_auth_hits > 0 {
        items.push(json!({
            "priority": "P2",
            "category": "legacy_auth",
            "title_ko": "레거시 인증 프로토콜 차단 정책 강제",
            "title_en": "Enforce Block Legacy Authentication Policy",
            "action_ko": "ROPC·IMAP·SMTP 등 레거시 클라이언트를 최신 인증으로 전환하고 조건부 액세스 차단을 적용하세요.",
            "action_en": "Migrate ROPC, IMAP, and SMTP clients to modern OAuth2 and enforce Conditional Access legacy auth blocking."
        }));
    }
    if counts.consent_grant_changes > 0 {
        items.push(json!({
            "priority": "P2",
            "category": "consent_grant_change",
            "title_ko": "OAuth 앱 동의 범위 및 게시자 검증",
            "title_en": "Audit OAuth Application Consent Scopes",
            "action_ko": "신규 동의된 엔터프라이즈 앱의 위임·애플리케이션 권한을 점검하고 관리자 동의 워크플로를 유지하세요.",
            "action_en": "Review delegated and application permissions on newly consented enterprise apps and enforce admin consent workflows."
        }));
    }
    items
}

async fn collect_and_persist_entra_snapshot(db: &DbHandle, window: &str) -> Value {
    let win = normalize_window(window);
    let now_ms = unix_ms_now();
    let workspace_id = std::env::var("FDAI_MONITOR_WORKSPACE_ID")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| is_safe_workspace_id(s));

    let Ok(adapter) = KeylessAzureAdapter::try_new(None) else {
        let snap = build_not_measured_snapshot(
            win,
            "azure_adapter_init_failed",
            "not-measured",
            "not-measured",
            if workspace_id.is_some() {
                "not-measured"
            } else {
                "not_configured"
            },
        );
        cache_snapshot(&snap);
        return snap;
    };

    let la_future = async {
        match workspace_id.as_deref() {
            Some(ws) => query_log_analytics_entra(&adapter, ws, win).await,
            None => SurfaceCollectResult {
                status: "not_configured",
                records: Vec::new(),
                reason: None,
            },
        }
    };

    let since_iso = unix_ms_to_utc_rfc3339(now_ms.saturating_sub(window_duration_ms(win)));
    let signin_url = format!("{GRAPH_SIGNINS_URL}&$filter=createdDateTime%20ge%20{since_iso}");
    let beta_signin_url = format!(
        "{GRAPH_BETA_SIGNINS_URL}&$filter=createdDateTime%20ge%20{since_iso}%20and%20signInEventTypes/any(t:%20t%20eq%20'nonInteractiveUser'%20or%20t%20eq%20'servicePrincipal'%20or%20t%20eq%20'managedIdentity')"
    );
    let audit_url = format!("{GRAPH_DIRECTORY_AUDITS_URL}&$filter=activityDateTime%20ge%20{since_iso}");

    let graph_token = adapter.acquire_bearer_token(GRAPH_RESOURCE, None).await;
    let (signins_res, audits_res, la_res) = match graph_token {
        Ok(bearer) => {
            let (v1_signins, beta_signins, audits, la) = tokio::join!(
                fetch_graph_paginated(&signin_url, &bearer),
                fetch_graph_paginated(&beta_signin_url, &bearer),
                fetch_graph_paginated(&audit_url, &bearer),
                la_future
            );
            let mut merged = v1_signins;
            if beta_signins.status == "measured" || !beta_signins.records.is_empty() {
                let mut seen: BTreeSet<String> = merged
                    .records
                    .iter()
                    .filter_map(|r| r.get("id").and_then(Value::as_str).map(String::from))
                    .collect();
                for r in beta_signins.records {
                    let is_new = r
                        .get("id")
                        .and_then(Value::as_str)
                        .map_or(true, |id| seen.insert(id.to_string()));
                    if is_new {
                        merged.records.push(r);
                    }
                }
            }
            (merged, audits, la)
        }
        Err(_) => {
            let la = la_future.await;
            let signins = SurfaceCollectResult {
                status: "token_unavailable",
                records: Vec::new(),
                reason: Some("graph_token_unavailable"),
            };
            let audits = SurfaceCollectResult {
                status: "token_unavailable",
                records: Vec::new(),
                reason: Some("graph_token_unavailable"),
            };
            (signins, audits, la)
        }
    };

    let any_measured = signins_res.status == "measured"
        || audits_res.status == "measured"
        || la_res.status == "measured";

    let snapshot = if !any_measured {
        let reason = signins_res
            .reason
            .or(audits_res.reason)
            .or(la_res.reason)
            .unwrap_or("graph_token_unavailable");
        build_not_measured_snapshot(win, reason, signins_res.status, audits_res.status, la_res.status)
    } else {
        let all_graph_measured =
            signins_res.status == "measured" && audits_res.status == "measured";
        let state = if all_graph_measured {
            "measured"
        } else {
            "partial"
        };
        let reason = if all_graph_measured {
            "ok"
        } else {
            signins_res
                .reason
                .or(audits_res.reason)
                .or(la_res.reason)
                .unwrap_or("partial_surface_collection")
        };
        let meta = AnalysisEnvelopeMeta {
            window: win,
            measurement_state: state,
            reason,
            signins_status: signins_res.status,
            audits_status: audits_res.status,
            la_status: la_res.status,
            now_ms,
        };
        analyze_entra_payloads_with_key(
            &signins_res.records,
            &audits_res.records,
            &la_res.records,
            &meta,
            pseudonym_key(),
        )
    };

    cache_snapshot(&snapshot);
    let _ = db
        .upsert_threat_telemetry_kv(ENTRA_LOG_ANALYSIS_KV_KEY, &snapshot.to_string())
        .await;
    snapshot
}

/// Spawns the periodic background Entra ID read-only log monitor worker.
/// Skips live network polling if `FDAI_ENTRA_LOG_POLL_DISABLED=1` or running under `cfg(test)`.
pub fn spawn_entra_log_monitor_worker(db: DbHandle) {
    if cfg!(test) || is_poll_disabled_from_env() {
        return;
    }
    let interval_secs = configured_poll_interval_secs();
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(interval_secs));
        loop {
            ticker.tick().await;
            let _ = collect_and_persist_entra_snapshot(&db, "7d").await;
        }
    });
}

async fn load_persisted_snapshot_from_db(db: &DbHandle) -> Option<Value> {
    if !db.is_configured() {
        return None;
    }
    let sql = "SELECT value::text FROM state_kv WHERE key = 'runtime:entra-log-analysis:latest' LIMIT 1";
    let res = db.query_single_readonly(sql).await.ok()?;
    let row = res.rows.first()?;
    let raw = cell_str(row, 0);
    if raw.trim().is_empty() {
        return None;
    }
    serde_json::from_str::<Value>(&raw).ok()
}

fn apply_filters_to_snapshot(
    mut snapshot: Value,
    window: &str,
    mode: &str,
    plane: &str,
    severity: &str,
) -> Value {
    let norm_plane = normalize_plane(plane);
    let norm_sev = normalize_severity(severity);
    let norm_win = normalize_window(window);
    let norm_mode = normalize_mode(mode);

    let mut filtered_count = 0_usize;
    let win_ms = window_duration_ms(norm_win);
    if let Some(obj) = snapshot.as_object_mut() {
        let anchor_ms = obj
            .get("collected_at_utc")
            .and_then(Value::as_str)
            .and_then(parse_iso8601_utc_ms)
            .unwrap_or_else(|| {
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
            });
        let cutoff_ms = anchor_ms.saturating_sub(win_ms);
        if let Some(signals) = obj.get("recent_signals").and_then(Value::as_array) {
            let filtered: Vec<Value> = signals
                .iter()
                .filter(|item| {
                    let item_plane = item.get("plane").and_then(Value::as_str).unwrap_or("");
                    let item_sev = item.get("severity").and_then(Value::as_str).unwrap_or("");
                    let plane_ok = norm_plane == "all" || item_plane == norm_plane;
                    let sev_ok = norm_sev == "all" || item_sev == norm_sev;
                    let time_ok = item
                        .get("timestamp_utc")
                        .and_then(Value::as_str)
                        .and_then(parse_iso8601_utc_ms)
                        .map_or(true, |ts| ts >= cutoff_ms);
                    plane_ok && sev_ok && time_ok
                })
                .cloned()
                .collect();
            filtered_count = filtered.len();
            obj.insert(String::from("recent_signals"), Value::Array(filtered));
        }
        obj.insert(String::from("window"), Value::String(norm_win.to_string()));
        obj.insert(
            String::from("filtered_signal_count"),
            Value::from(filtered_count),
        );
        obj.insert(
            String::from("active_filters"),
            json!({
                "window": norm_win,
                "mode": norm_mode,
                "plane": norm_plane,
                "severity": norm_sev
            }),
        );
    }
    snapshot
}

/// Fetches the latest Entra ID sign-in & directory audit analysis snapshot with plane/severity filtering.
pub async fn fetch_entra_log_analysis(
    db: &DbHandle,
    window: &str,
    mode: &str,
    plane: &str,
    severity: &str,
) -> Value {
    let norm_mode = normalize_mode(mode);
    let norm_win = normalize_window(window);
    if norm_mode == "sample" {
        let sample = sample_entra_log_analysis_snapshot(norm_win);
        return apply_filters_to_snapshot(sample, norm_win, norm_mode, plane, severity);
    }

    if let Some(cached) = read_cached_snapshot() {
        return apply_filters_to_snapshot(cached, norm_win, norm_mode, plane, severity);
    }
    if let Some(persisted) = load_persisted_snapshot_from_db(db).await {
        cache_snapshot(&persisted);
        return apply_filters_to_snapshot(persisted, norm_win, norm_mode, plane, severity);
    }

    let la_status = if std::env::var("FDAI_MONITOR_WORKSPACE_ID")
        .ok()
        .is_some_and(|v| is_safe_workspace_id(&v))
    {
        "not-measured"
    } else {
        "not_configured"
    };
    let empty = build_not_measured_snapshot(
        norm_win,
        "no_live_snapshot_yet",
        "not-measured",
        "not-measured",
        la_status,
    );
    apply_filters_to_snapshot(empty, norm_win, norm_mode, plane, severity)
}

/// Triggers an on-demand live Entra ID read-only collection with a 30-second cooldown.
pub async fn trigger_entra_log_live_refresh(db: &DbHandle) -> Value {
    let now_s = unix_secs_now();
    let last_s = last_refresh_epoch().load(Ordering::Relaxed);
    let elapsed = now_s.saturating_sub(last_s);
    if last_s > 0 && elapsed < REFRESH_COOLDOWN_SECS {
        let remaining = REFRESH_COOLDOWN_SECS.saturating_sub(elapsed);
        let mut current = fetch_entra_log_analysis(db, "7d", "live", "all", "all").await;
        if let Some(obj) = current.as_object_mut() {
            obj.insert(
                String::from("refresh_status"),
                Value::String(String::from("cooldown_active")),
            );
            obj.insert(
                String::from("cooldown_remaining_secs"),
                Value::from(remaining),
            );
        }
        return current;
    }

    last_refresh_epoch().store(now_s, Ordering::Relaxed);
    let mut refreshed = collect_and_persist_entra_snapshot(db, "7d").await;
    if let Some(obj) = refreshed.as_object_mut() {
        obj.insert(
            String::from("refresh_status"),
            Value::String(String::from("refreshed")),
        );
        obj.insert(String::from("cooldown_remaining_secs"), Value::from(0));
    }
    refreshed
}

/// Loads the latest Entra ID snapshot for security report Excel/PDF exporters.
pub async fn load_latest_entra_snapshot_value(db: &DbHandle, window: &str, sample: bool) -> Value {
    if sample {
        return sample_entra_log_analysis_snapshot(window);
    }
    fetch_entra_log_analysis(db, window, "live", "all", "all").await
}


mod sample_and_tests;
pub use sample_and_tests::sample_entra_log_analysis_snapshot;
