//! Domain 6: 설정 (`settings`, 9 panels + SettingsOverlay modal).
//! Owned by the `settings` domain stream.

use axum::{
    extract::{Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use http_body_util::{BodyExt, Full};
use hyper::body::Bytes;
use hyper::{Method, Request, Uri};
use hyper_util::client::legacy::{connect::HttpConnector, Client};
use hyper_util::rt::TokioExecutor;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::net::{IpAddr, Ipv4Addr};
use std::path::Path;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;
use tokio::time::timeout;

use crate::{repos, AppState};

#[cfg(test)]
const TEMPLATE: &str = crate::template_loader::EMBEDDED_SETTINGS;

const PANELS: [&str; 9] = [
    "settings-general",
    "settings-environment",
    "settings-provision",
    "settings-models",
    "settings-runtime",
    "settings-iam",
    "settings-integrations",
    "settings-diagnostics",
    "settings-memory",
];

const MAX_AUTH_HEADER_LEN: usize = 4096;
const MAX_ID_LEN: usize = 128;
const MAX_REASON_LEN: usize = 1000;
const MAX_QUERY_LEN: usize = 256;
const MAX_POLICY_DEPTH: usize = 4;
const MAX_POLICY_KEYS: usize = 32;
const MAX_POLICY_BYTES: usize = 4096;
const MAX_CONCURRENT_DIAGNOSTIC_PROBES: usize = 8;

const ALLOWED_LOCALES: [&str; 2] = ["ko", "en"];
const ALLOWED_ANSWER_DETAILS: [&str; 3] = ["concise", "standard", "detailed"];
const ALLOWED_ANSWER_FORMATS: [&str; 7] = [
    "mixed",
    "prose",
    "bullets",
    "steps",
    "checklist",
    "table",
    "executive",
];
const ALLOWED_AUTONOMY_PROFILES: [&str; 6] = [
    "multi-operator-shadow",
    "standard-shadow",
    "single-operator-prod",
    "single-operator-dev",
    "strict-readonly",
    "enforced-guarded",
];
const ALLOWED_MEMORY_SCOPES: [&str; 4] = ["all", "subscription", "resource-group", "resource"];
const ALLOWED_IANA_AREAS: [&str; 11] = [
    "Africa",
    "America",
    "Antarctica",
    "Arctic",
    "Asia",
    "Atlantic",
    "Australia",
    "Etc",
    "Europe",
    "Indian",
    "Pacific",
];

static DIAG_HTTP_CLIENT: OnceLock<Client<HttpConnector, Full<Bytes>>> = OnceLock::new();
static DIAG_SEMAPHORE: OnceLock<Semaphore> = OnceLock::new();

fn diagnostic_http_client() -> &'static Client<HttpConnector, Full<Bytes>> {
    DIAG_HTTP_CLIENT.get_or_init(|| {
        let mut connector = HttpConnector::new();
        connector.set_connect_timeout(Some(Duration::from_millis(200)));
        connector.set_nodelay(true);
        Client::builder(TokioExecutor::new())
            .pool_max_idle_per_host(16)
            .pool_idle_timeout(Duration::from_secs(60))
            .build(connector)
    })
}

fn diagnostic_semaphore() -> &'static Semaphore {
    DIAG_SEMAPHORE.get_or_init(|| Semaphore::new(MAX_CONCURRENT_DIAGNOSTIC_PROBES))
}

fn settings_persistence_failure(panel: &str, error: &str) -> Response {
    let reason = match error {
        "db_unconfigured"
        | "runtime_5432_write_guard"
        | "pg_mutation_timeout"
        | "db_semaphore_closed" => error,
        _ => "database_write_failed",
    };
    eprintln!("settings_persistence_failed panel={panel} reason={reason}");
    settings_json_response(
        StatusCode::SERVICE_UNAVAILABLE,
        json!({
            "domain": "settings",
            "panel": panel,
            "error": "settings_persistence_failed",
            "message": "Settings were not saved. Check database write guards and retry after recovery.",
            "reason": reason,
            "persisted": false
        }),
    )
}

fn is_empty_for_enrichment(val: &Value, treat_zero_as_empty: bool) -> bool {
    match val {
        Value::Null => true,
        Value::String(s) => s.trim().is_empty(),
        Value::Array(arr) => arr.is_empty(),
        Value::Object(map) => map.is_empty(),
        Value::Number(n) if treat_zero_as_empty => {
            n.as_i64() == Some(0) || n.as_u64() == Some(0) || n.as_f64() == Some(0.0)
        }
        _ => false,
    }
}

/// Enriches `target` object with non-empty fields from `fallback` without overwriting
/// populated upstream values or booleans. Preserves array vs numeric types when filling
/// empty `[]` or `0` count fields from upstream responses.
fn enrich_json_object(target: &mut Map<String, Value>, fallback: &Map<String, Value>) -> bool {
    let mut enriched = false;
    for (key, fb_val) in fallback {
        if is_empty_for_enrichment(fb_val, false) {
            continue;
        }
        match target.get_mut(key) {
            None => {
                target.insert(key.clone(), fb_val.clone());
                enriched = true;
            }
            Some(cur) => {
                if let (Some(cur_obj), Some(fb_obj)) = (cur.as_object_mut(), fb_val.as_object()) {
                    if cur_obj.is_empty() {
                        *cur = fb_val.clone();
                        enriched = true;
                    } else if enrich_json_object(cur_obj, fb_obj) {
                        enriched = true;
                    }
                } else if cur.is_array() {
                    if cur.as_array().is_some_and(Vec::is_empty)
                        && fb_val.as_array().is_some_and(|a| !a.is_empty())
                    {
                        *cur = fb_val.clone();
                        enriched = true;
                    }
                } else if cur.is_number() && is_empty_for_enrichment(cur, true) {
                    if fb_val.is_number() && !is_empty_for_enrichment(fb_val, true) {
                        *cur = fb_val.clone();
                        enriched = true;
                    } else if let Some(fb_arr) = fb_val.as_array() {
                        if !fb_arr.is_empty() {
                            *cur = json!(fb_arr.len());
                            enriched = true;
                        }
                    }
                } else if is_empty_for_enrichment(cur, false)
                    && !is_empty_for_enrichment(fb_val, true)
                {
                    *cur = fb_val.clone();
                    enriched = true;
                }
            }
        }
    }
    enriched
}

fn enrich_json_value(target: &mut Value, fallback: &Value) -> bool {
    match (target.as_object_mut(), fallback.as_object()) {
        (Some(t), Some(f)) => enrich_json_object(t, f),
        _ => false,
    }
}

fn models_needs_resolved_enrichment(val: &Value) -> bool {
    let Some(obj) = val.as_object() else {
        return true;
    };
    for key in ["capabilities", "endpoint_inventory", "model_routing"] {
        if obj
            .get(key)
            .map(|v| is_empty_for_enrichment(v, true))
            .unwrap_or(true)
        {
            return true;
        }
    }
    obj.get("region")
        .map(|v| is_empty_for_enrichment(v, false))
        .unwrap_or(true)
        || obj
            .get("narrator")
            .map(|v| is_empty_for_enrichment(v, false))
            .unwrap_or(true)
}

fn settings_json_response(status: StatusCode, payload: Value) -> Response {
    (
        status,
        [
            (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
            (
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            ),
        ],
        Json(payload),
    )
        .into_response()
}

fn has_control_chars(s: &str) -> bool {
    s.chars().any(char::is_control)
}

pub fn panel_ids() -> &'static [&'static str] {
    &PANELS
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/settings", get(page_settings))
        .route("/api/v4/settings/summary", get(api_settings_summary))
        .route("/api/v4/settings/overlay", get(api_settings_overlay))
        .route(
            "/api/v4/settings/general",
            get(api_settings_general_get).patch(api_settings_general_patch),
        )
        .route("/api/v4/settings/environment", get(api_settings_environment))
        .route(
            "/api/v4/settings/models",
            get(api_settings_models).patch(api_settings_models_patch),
        )
        .route(
            "/api/v4/settings/models/validate-t2",
            post(api_settings_models_validate_t2),
        )
        .route(
            "/api/v4/settings/models/deployments",
            post(api_settings_models_deployment_create),
        )
        .route(
            "/api/v4/settings/models/deployments/delete",
            post(api_settings_models_deployment_delete),
        )
        .route(
            "/api/v4/settings/models/arm-catalog",
            get(api_settings_models_arm_catalog),
        )
        .route(
            "/api/v4/settings/models/provision/plan",
            post(api_settings_models_provision_plan),
        )
        .route(
            "/api/v4/settings/models/provision/apply",
            post(api_settings_models_provision_apply),
        )
        .route(
            "/api/v4/settings/models/provision/jobs",
            get(api_settings_models_provision_jobs),
        )
        .route(
            "/api/v4/settings/models/provision/cancel",
            post(api_settings_models_provision_cancel),
        )
        .route(
            "/api/v4/settings/models/t1-probe",
            get(api_settings_models_t1_probe_get).patch(api_settings_models_t1_probe_patch),
        )
        .route(
            "/api/v4/settings/models/t1-probe/run",
            post(api_settings_models_t1_probe_run),
        )
        .route(
            "/api/v4/settings/runtime",
            get(api_settings_runtime_get).patch(api_settings_runtime_patch),
        )
        .route("/api/v4/settings/iam", get(api_settings_iam))
        .route(
            "/api/v4/settings/iam/azure-groups",
            get(api_settings_iam_azure_groups_get).patch(api_settings_iam_azure_groups_patch),
        )
        .route(
            "/api/v4/settings/telemetry-governance",
            get(api_settings_telemetry_governance_get),
        )
        .route(
            "/api/v4/settings/iam/users",
            post(api_settings_iam_user_assign),
        )
        .route(
            "/api/v4/settings/iam/requests",
            post(api_settings_iam_request_create),
        )
        .route(
            "/api/v4/settings/iam/assignments",
            post(api_settings_iam_assignment_upsert),
        )
        .route(
            "/api/v4/settings/iam/decisions",
            post(api_settings_iam_decision),
        )
        .route(
            "/api/v4/settings/integrations",
            get(api_settings_integrations_get)
                .patch(api_settings_integrations_patch)
                .post(api_settings_integrations_test),
        )
        .route(
            "/api/v4/settings/integrations/test",
            post(api_settings_integrations_test),
        )
        .route("/api/v4/settings/diagnostics", get(api_settings_diagnostics))
        .route(
            "/api/v4/settings/memory",
            get(api_settings_memory).post(api_settings_memory_create),
        )
        .route(
            "/api/v4/settings/memory/extend",
            post(api_settings_memory_extend),
        )
        .route(
            "/api/v4/settings/memory/delete",
            post(api_settings_memory_delete),
        )
}

fn extract_auth(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= MAX_AUTH_HEADER_LEN && !has_control_chars(s))
}

fn extract_idempotency_key(headers: &HeaderMap, prefix: &str) -> String {
    if let Some(raw) = headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
    {
        if !raw.is_empty() && raw.len() <= MAX_ID_LEN && !has_control_chars(raw) {
            return raw.to_string();
        }
    }
    let epoch_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!("{prefix}-{epoch_ms}")
}

fn sanitize_kv_segment(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .take(96)
        .collect();
    if cleaned.is_empty() {
        "default".to_string()
    } else {
        cleaned
    }
}

fn is_valid_email_addr(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 254 || has_control_chars(trimmed) {
        return false;
    }
    if trimmed.chars().any(char::is_whitespace) {
        return false;
    }
    let Some((local, domain)) = trimmed.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && !domain.is_empty()
        && !domain.contains('@')
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
}

fn overlay_contract_json() -> Value {
    json!({
        "contract_version": "v4.1",
        "modal_id": "settings-overlay",
        "scrim_id": "fdaiSettingsOverlayScrim",
        "role": "dialog",
        "aria_modal": true,
        "shortcut": "Ctrl+,",
        "close_keys": ["Escape"],
        "focus_restore": true,
        "dirty_guard": true,
        "readable_form_max_width_px": 860,
        "full_page_route_template": "/settings/{panel_slug}",
        "labs_route_template": "/labs/{panel_id}",
        "groups": [
            {
                "id": "general-env",
                "title": "일반 · 실행 환경",
                "tabs": [
                    { "id": "settings-general", "label": "일반", "endpoint": "/api/v4/settings/general", "methods": ["GET", "PATCH"] },
                    { "id": "settings-environment", "label": "실행 환경 · 수집기", "endpoint": "/api/v4/settings/environment", "methods": ["GET"] },
                    { "id": "settings-provision", "label": "배포 · 초기 설정", "endpoint": "/api/v4/operations/provision", "methods": ["GET"] }
                ]
            },
            {
                "id": "models-runtime",
                "title": "AI 모델 · 운영 정책",
                "tabs": [
                    { "id": "settings-models", "label": "AI 모델", "endpoint": "/api/v4/settings/models", "methods": ["GET", "POST /validate-t2"] },
                    { "id": "settings-runtime", "label": "운영 정책", "endpoint": "/api/v4/settings/runtime", "methods": ["GET", "PATCH"] }
                ]
            },
            {
                "id": "iam",
                "title": "사용자 · 권한",
                "tabs": [
                    { "id": "settings-iam", "label": "사용자 · 권한", "endpoint": "/api/v4/settings/iam", "methods": ["GET", "POST /decisions"] }
                ]
            },
            {
                "id": "integrations",
                "title": "외부 연동",
                "tabs": [
                    { "id": "settings-integrations", "label": "외부 연동", "endpoint": "/api/v4/settings/integrations", "methods": ["GET", "POST /test"] }
                ]
            },
            {
                "id": "diagnostics-memory",
                "title": "상태 진단 · 운영 메모",
                "tabs": [
                    { "id": "settings-diagnostics", "label": "시스템 상태 진단", "endpoint": "/api/v4/settings/diagnostics", "methods": ["GET"], "read_only": true },
                    { "id": "settings-memory", "label": "저장된 운영 메모", "endpoint": "/api/v4/settings/memory", "methods": ["GET", "POST /extend", "POST /delete"] }
                ]
            }
        ]
    })
}

/// Validates an IANA timezone identifier strictly without external dependencies.
/// Rejects path traversal, whitespace, unknown areas, and (when `/usr/share/zoneinfo` is present)
/// nonexistent zone files.
pub fn is_valid_iana_timezone(raw: &str) -> bool {
    let tz = raw.trim();
    if tz.is_empty() || tz.len() > 64 {
        return false;
    }
    if tz.contains("..") || tz.starts_with('/') || tz.ends_with('/') || tz.contains('\\') {
        return false;
    }
    if tz == "UTC" || tz == "Etc/UTC" || tz == "Etc/GMT" {
        return true;
    }
    if let Some(offset) = tz
        .strip_prefix("Etc/GMT+")
        .or_else(|| tz.strip_prefix("Etc/GMT-"))
    {
        if let Ok(hours) = offset.parse::<u8>() {
            return (1..=14).contains(&hours);
        }
        return false;
    }

    let segments: Vec<&str> = tz.split('/').collect();
    if !(2..=3).contains(&segments.len()) {
        return false;
    }
    let area = segments[0];
    if !ALLOWED_IANA_AREAS.contains(&area) {
        return false;
    }
    for seg in &segments[1..] {
        if seg.is_empty() || seg.len() > 32 {
            return false;
        }
        let first_ok = seg
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_alphabetic() || b.is_ascii_digit());
        if !first_ok {
            return false;
        }
        if !seg
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'+'))
        {
            return false;
        }
    }

    let zoneinfo_root = Path::new("/usr/share/zoneinfo");
    if zoneinfo_root.is_dir() {
        let candidate = zoneinfo_root.join(tz);
        return candidate.is_file();
    }
    true
}

/// Masks a webhook URL so userinfo, secret path tokens, query parameters, and fragments
/// are never echoed in responses.
pub fn mask_webhook_url(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let without_frag = trimmed.split('#').next().unwrap_or(trimmed);
    let without_query = without_frag.split('?').next().unwrap_or(without_frag);
    let Some((scheme, rest)) = without_query.split_once("://") else {
        return "****".to_string();
    };
    let mut parts = rest.splitn(2, '/');
    let authority = parts.next().unwrap_or("");
    // Strip any userinfo (`user:pass@`) before masking so credentials never appear.
    let host = authority.rsplit('@').next().unwrap_or("");
    let path = parts.next().unwrap_or("");
    if host.is_empty() {
        return "****".to_string();
    }
    if path.is_empty() {
        return format!("{scheme}://{host}/****");
    }
    let segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    if segs.is_empty() {
        return format!("{scheme}://{host}/****");
    }
    let prefix = segs[0];
    let last = segs[segs.len() - 1];
    let tail: String = if last.len() >= 4 {
        last.chars()
            .rev()
            .take(4)
            .collect::<String>()
            .chars()
            .rev()
            .collect()
    } else {
        String::new()
    };
    if segs.len() == 1 {
        format!("{scheme}://{host}/****{tail}")
    } else {
        format!("{scheme}://{host}/{prefix}/****{tail}")
    }
}

fn is_blocked_ipv4(v4: Ipv4Addr) -> bool {
    let o = v4.octets();
    let is_cgnat = o[0] == 100 && (64..=127).contains(&o[1]);
    v4.is_loopback()
        || v4.is_private()
        || v4.is_link_local()
        || v4.is_broadcast()
        || v4.is_documentation()
        || v4.is_unspecified()
        || v4.is_multicast()
        || o[0] == 0
        || is_cgnat
}

/// Checks whether a webhook URL uses HTTPS, carries no userinfo, and targets a public host.
fn is_safe_webhook_url(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 2048 || has_control_chars(trimmed) {
        return false;
    }
    let Ok(uri) = trimmed.parse::<Uri>() else {
        return false;
    };
    if uri.scheme_str() != Some("https") {
        return false;
    }
    let Some(authority) = uri.authority() else {
        return false;
    };
    // Disallow embedded credentials (`user:pass@host`) which can mask SSRF targets.
    if authority.as_str().contains('@') {
        return false;
    }
    let host_raw = authority.host();
    if host_raw.is_empty() {
        return false;
    }
    let unbracketed = host_raw.trim_start_matches('[').trim_end_matches(']');
    let normalized = unbracketed.trim_end_matches('.');
    if normalized.is_empty()
        || normalized.contains("..")
        || normalized.chars().all(|c| c.is_ascii_digit())
    {
        return false;
    }
    // Block hex/octal IPv4 encodings (e.g. `0x7f000001`, `0177.0.0.1`) that bypass standard IpAddr parsing.
    let lower_pre = normalized.to_ascii_lowercase();
    if lower_pre.starts_with("0x")
        && lower_pre[2..].chars().all(|c| c.is_ascii_hexdigit())
    {
        return false;
    }
    if lower_pre.split('.').all(|seg| {
        !seg.is_empty()
            && (seg.chars().all(|c| c.is_ascii_digit())
                || (seg.starts_with("0x")
                    && seg.len() > 2
                    && seg[2..].chars().all(|c| c.is_ascii_hexdigit())))
    }) {
        // Dotted numeric host that wasn't valid decimal IPv4 (e.g. octal `0177.0.0.1` or mixed hex).
        if let Ok(ip) = normalized.parse::<Ipv4Addr>() {
            return !is_blocked_ipv4(ip);
        }
        return false;
    }
    if let Ok(ip) = normalized.parse::<IpAddr>() {
        return match ip {
            IpAddr::V4(v4) => !is_blocked_ipv4(v4),
            IpAddr::V6(v6) => {
                if let Some(mapped) = v6.to_ipv4_mapped() {
                    if is_blocked_ipv4(mapped) {
                        return false;
                    }
                }
                let segs = v6.segments();
                if segs[0..6] == [0, 0, 0, 0, 0, 0] && (segs[6] != 0 || segs[7] > 1) {
                    let compat = Ipv4Addr::new(
                        (segs[6] >> 8) as u8,
                        (segs[6] & 0xff) as u8,
                        (segs[7] >> 8) as u8,
                        (segs[7] & 0xff) as u8,
                    );
                    if is_blocked_ipv4(compat) {
                        return false;
                    }
                }
                // Block NAT64 well-known prefix (64:ff9b::/96) and 6to4 (2002::/16) carrying blocked IPv4.
                if segs[0] == 0x0064 && segs[1] == 0xff9b && segs[2..6] == [0, 0, 0, 0] {
                    return false;
                }
                if segs[0] == 0x2002 {
                    let embedded = Ipv4Addr::new(
                        (segs[1] >> 8) as u8,
                        (segs[1] & 0xff) as u8,
                        (segs[2] >> 8) as u8,
                        (segs[2] & 0xff) as u8,
                    );
                    if is_blocked_ipv4(embedded) {
                        return false;
                    }
                }
                let seg0 = segs[0];
                let is_ula = (seg0 & 0xfe00) == 0xfc00;
                let is_link_local = (seg0 & 0xffc0) == 0xfe80;
                let is_site_local = (seg0 & 0xffc0) == 0xfec0;
                let is_doc = seg0 == 0x2001 && segs[1] == 0x0db8;
                !(v6.is_loopback()
                    || v6.is_unspecified()
                    || v6.is_multicast()
                    || is_ula
                    || is_link_local
                    || is_site_local
                    || is_doc)
            }
        };
    }

    let lower = lower_pre;
    !(lower == "localhost"
        || lower.ends_with(".localhost")
        || lower.ends_with(".local")
        || lower.ends_with(".internal")
        || lower.ends_with(".home.arpa")
        || lower.ends_with(".svc")
        || lower.ends_with(".lan")
        || lower.ends_with(".corp")
        || lower.ends_with(".intranet")
        || !lower.contains('.'))
}

fn validate_policy_object(val: &Value) -> Result<(), &'static str> {
    if !val.is_object() {
        return Err("availability_policy must be a JSON object");
    }
    if val.to_string().len() > MAX_POLICY_BYTES {
        return Err("availability_policy exceeds 4096 byte size limit");
    }
    fn walk(v: &Value, depth: usize, keys_seen: &mut usize) -> Result<(), &'static str> {
        if depth > MAX_POLICY_DEPTH {
            return Err("availability_policy exceeds maximum nesting depth (4)");
        }
        match v {
            Value::Object(map) => {
                for (k, child) in map {
                    *keys_seen += 1;
                    if *keys_seen > MAX_POLICY_KEYS {
                        return Err("availability_policy exceeds maximum key count (32)");
                    }
                    if k == "__proto__" || k == "constructor" || k == "prototype" {
                        return Err("availability_policy contains prohibited prototype key");
                    }
                    if has_control_chars(k) {
                        return Err("availability_policy key contains control characters");
                    }
                    walk(child, depth + 1, keys_seen)?;
                }
            }
            Value::Array(items) => {
                if items.len() > MAX_POLICY_KEYS {
                    return Err("availability_policy array exceeds maximum length (32)");
                }
                for item in items {
                    walk(item, depth + 1, keys_seen)?;
                }
            }
            Value::String(s) if s.len() > 256 || has_control_chars(s) => {
                return Err("availability_policy string value is invalid");
            }
            _ => {}
        }
        Ok(())
    }
    let mut keys_seen = 0_usize;
    walk(val, 0, &mut keys_seen)
}

/// Validates that primary and secondary T2 model specs use distinct publishers (`provider:model` or `provider/model`).
pub fn has_distinct_t2_publishers(primary: &str, secondary: &str) -> bool {
    fn split_spec(raw: &str) -> Option<(&str, &str)> {
        let trimmed = raw.trim();
        let (pub_part, model_part) = trimmed
            .split_once(':')
            .or_else(|| trimmed.split_once('/'))?;
        let p = pub_part.trim();
        let m = model_part.trim();
        if p.is_empty() || m.is_empty() {
            None
        } else {
            Some((p, m))
        }
    }
    let (Some((p_pub, _)), Some((s_pub, _))) = (split_spec(primary), split_spec(secondary)) else {
        return false;
    };
    !p_pub.eq_ignore_ascii_case(s_pub)
}

async fn page_settings(State(state): State<AppState>) -> Response {
    let tpl = crate::template_loader::domain_html("settings");
    let html = crate::shell::finalize_v4_html_with_stencil(
        &tpl,
        "settings",
        "settings-general",
        &state.operator_url,
        json!({
            "panels": PANELS,
            "overlaySupported": true,
            "apiBase": "/api/v4/settings",
            "readableFormWidthPx": 860,
            "labsRoute": "/labs"
        }),
        state.stencil_script_tag(),
    );
    crate::shell::html_response_with_stencil_injected(html)
}

async fn api_settings_overlay(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let auth = extract_auth(&headers);
    let iam_up = state.upstream.get_json("/iam/self", auth).await;
    if iam_up.reachable && iam_up.status == 200 {
        return settings_json_response(
            StatusCode::OK,
            json!({
                "source": "operator-service",
                "domain": "settings",
                "panel": "settings-overlay",
                "measurement_status": "measured",
                "measurement_state": "measured",
                "overlay_contract": overlay_contract_json(),
                "principal": iam_up.payload.unwrap_or(Value::Null)
            }),
        );
    }

    if state.db.is_configured() {
        if let Some(db_data) = repos::settings::fetch_settings_overlay(&state.db).await {
            return settings_json_response(
                StatusCode::OK,
                json!({
                    "source": "postgres-direct",
                    "domain": "settings",
                    "panel": "settings-overlay",
                    "measurement_status": "measured",
                    "measurement_state": "measured",
                    "overlay_contract": overlay_contract_json(),
                    "principal": Value::Null,
                    "data": db_data
                }),
            );
        }
    }

    settings_json_response(
        StatusCode::OK,
        json!({
            "source": "console-v4-rust",
            "domain": "settings",
            "panel": "settings-overlay",
            "measurement_status": "not-measured",
            "measurement_state": "not-measured",
            "overlay_contract": overlay_contract_json(),
            "principal": Value::Null
        }),
    )
}

async fn api_settings_summary(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let auth = extract_auth(&headers);
    let (iam_up, me_up, rt_up, ds_up) = tokio::join!(
        state.upstream.get_json("/iam/self", auth),
        state.upstream.get_json("/me/context", auth),
        state.upstream.get_json("/runtime/settings", auth),
        state.upstream.get_json("/system/data-sources", auth),
    );

    let measured = iam_up.reachable && iam_up.status == 200;
    if measured {
        let mut resp = json!({
            "source": "operator-service",
            "domain": "settings",
            "measurement_status": "measured",
            "measurement_state": "measured",
            "panels": PANELS,
            "overlay_contract": overlay_contract_json(),
            "data": {
                "iam_self": iam_up.payload.unwrap_or(Value::Null),
                "me_context": if me_up.reachable && me_up.status == 200 { me_up.payload.unwrap_or(Value::Null) } else { Value::Null },
                "runtime_settings": if rt_up.reachable && rt_up.status == 200 { rt_up.payload.unwrap_or(Value::Null) } else { Value::Null },
                "data_sources": if ds_up.reachable && ds_up.status == 200 { ds_up.payload.unwrap_or(Value::Null) } else { Value::Null }
            }
        });
        if state.db.is_configured() {
            let mut pg_sum = repos::settings::fetch_settings_summary(&state.db).await;
            let is_pg_measured = pg_sum
                .get("measurement_status")
                .and_then(Value::as_str)
                == Some("measured");
            if is_pg_measured {
                if let Some(pg_obj) = pg_sum.as_object_mut() {
                    pg_obj.remove("source");
                    pg_obj.remove("measurement_status");
                    pg_obj.remove("measurement_state");
                }
                let enriched = enrich_json_value(&mut resp, &pg_sum);
                if let Some(obj) = resp.as_object_mut() {
                    obj.insert("db_writes_allowed".to_string(), json!(state.db.settings_mutations_allowed()));
                    if enriched {
                        obj.insert("source".to_string(), json!("operator-service+postgres"));
                    }
                }
            }
        }
        return settings_json_response(StatusCode::OK, resp);
    }

    if state.db.is_configured() {
        let mut pg_sum = repos::settings::fetch_settings_summary(&state.db).await;
        let is_pg_measured = pg_sum
            .get("measurement_status")
            .and_then(Value::as_str)
            == Some("measured");
        if let Some(obj) = pg_sum.as_object_mut() {
            obj.insert("domain".to_string(), json!("settings"));
            obj.insert("panels".to_string(), json!(PANELS));
            obj.insert("overlay_contract".to_string(), overlay_contract_json());
            obj.insert(
                "measurement_state".to_string(),
                json!(if is_pg_measured { "measured" } else { "not-measured" }),
            );
            obj.insert("db_writes_allowed".to_string(), json!(state.db.settings_mutations_allowed()));
        }
        return settings_json_response(StatusCode::OK, pg_sum);
    }

    let mut env = state.upstream.not_measured_envelope(
        "settings",
        "/iam/self",
        "operator-service offline or unauthenticated",
    );
    if let Some(obj) = env.as_object_mut() {
        obj.insert("measurement_status".to_string(), json!("not-measured"));
        obj.insert("panels".to_string(), json!(PANELS));
        obj.insert("overlay_contract".to_string(), overlay_contract_json());
    }
    settings_json_response(StatusCode::OK, env)
}

async fn api_settings_general_get(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let auth = extract_auth(&headers);
    let scopes = json!({
        "browser": ["theme", "locale", "reduced_motion", "collapse_chat_trace", "show_token_usage", "capture_model_trace"],
        "account": ["answer_detail", "answer_format", "timezone", "opening_briefing", "briefing_hour", "share_with_learner"]
    });
    let validation_rules = json!({
        "locales": ALLOWED_LOCALES,
        "answer_details": ALLOWED_ANSWER_DETAILS,
        "answer_formats": ALLOWED_ANSWER_FORMATS,
        "timezone_standard": "IANA",
        "briefing_hour_range": [0, 23]
    });
    let up = state.upstream.get_json("/me/context", auth).await;
    if up.reachable && up.status == 200 {
        if let Some(mut payload) = up.payload {
            let mut db_enriched = false;
            if state.db.is_configured() {
                if let Some(db_data) = repos::settings::fetch_settings_general(&state.db).await {
                    db_enriched = enrich_json_value(&mut payload, &db_data);
                    // User-persisted console preferences (`settings:general:v1`) take precedence
                    // over upstream default values so saved settings survive reloads.
                    if db_data
                        .get("persisted_in_kv")
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
                    {
                        if let (Some(p_obj), Some(d_obj)) =
                            (payload.as_object_mut(), db_data.as_object())
                        {
                            for key in [
                                "locale",
                                "answer_detail",
                                "answer_format",
                                "timezone",
                                "briefing_hour",
                                "opening_briefing",
                                "share_with_learner",
                                "browser_preferences",
                                "persisted_in_kv",
                                "has_persisted_preference",
                                "updated_at",
                            ] {
                                if let Some(v) = d_obj.get(key) {
                                    if !v.is_null() {
                                        p_obj.insert(key.to_string(), v.clone());
                                        db_enriched = true;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            let mut resp = json!({
                "source": if db_enriched { "operator-service+postgres" } else { "operator-service" },
                "domain": "settings",
                "panel": "settings-general",
                "measurement_status": "measured",
                "measurement_state": "measured",
                "scopes": scopes,
                "validation_rules": validation_rules,
                "data": payload
            });
            if state.db.is_configured() {
                if let Some(obj) = resp.as_object_mut() {
                    obj.insert("db_writes_allowed".to_string(), json!(state.db.settings_mutations_allowed()));
                }
            }
            return settings_json_response(StatusCode::OK, resp);
        }
    }

    if state.db.is_configured() {
        if let Some(db_data) = repos::settings::fetch_settings_general(&state.db).await {
            return settings_json_response(
                StatusCode::OK,
                json!({
                    "source": "postgres-direct",
                    "domain": "settings",
                    "panel": "settings-general",
                    "measurement_status": "measured",
                    "measurement_state": "measured",
                    "scopes": scopes,
                    "validation_rules": validation_rules,
                    "db_writes_allowed": state.db.settings_mutations_allowed(),
                    "data": db_data
                }),
            );
        }
    }

    let mut env = state.upstream.not_measured_envelope(
        "settings",
        "/me/context",
        "operator-service offline or unauthenticated",
    );
    if let Some(obj) = env.as_object_mut() {
        obj.insert("measurement_status".to_string(), json!("not-measured"));
        obj.insert("panel".to_string(), json!("settings-general"));
        obj.insert("scopes".to_string(), scopes);
        obj.insert("validation_rules".to_string(), validation_rules);
    }
    settings_json_response(StatusCode::OK, env)
}

#[derive(Debug, Deserialize)]
struct GeneralPatchRequest {
    locale: Option<String>,
    answer_detail: Option<String>,
    answer_format: Option<String>,
    timezone: Option<String>,
    briefing_hour: Option<i64>,
    opening_briefing: Option<bool>,
    share_with_learner: Option<bool>,
    reduced_motion: Option<bool>,
    collapse_chat_trace: Option<bool>,
    show_token_usage: Option<bool>,
    capture_model_trace: Option<bool>,
}

async fn api_settings_general_patch(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<GeneralPatchRequest>,
) -> Response {
    let any_field = req.locale.is_some()
        || req.answer_detail.is_some()
        || req.answer_format.is_some()
        || req.timezone.is_some()
        || req.briefing_hour.is_some()
        || req.opening_briefing.is_some()
        || req.share_with_learner.is_some()
        || req.reduced_motion.is_some()
        || req.collapse_chat_trace.is_some()
        || req.show_token_usage.is_some()
        || req.capture_model_trace.is_some();
    if !any_field {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "empty_general_patch",
                "message": "At least one general setting field must be provided"
            }),
        );
    }

    if let Some(ref loc) = req.locale {
        if !ALLOWED_LOCALES.contains(&loc.as_str()) {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "invalid_locale",
                    "message": "locale must be one of: ko, en"
                }),
            );
        }
    }
    if let Some(ref detail) = req.answer_detail {
        if !ALLOWED_ANSWER_DETAILS.contains(&detail.as_str()) {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "invalid_answer_detail",
                    "message": "answer_detail must be one of: concise, standard, detailed"
                }),
            );
        }
    }
    if let Some(ref fmt) = req.answer_format {
        if !ALLOWED_ANSWER_FORMATS.contains(&fmt.as_str()) {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "invalid_answer_format",
                    "message": "answer_format must be one of the 7 canonical formats"
                }),
            );
        }
    }
    if let Some(ref tz) = req.timezone {
        if !is_valid_iana_timezone(tz) {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "invalid_timezone",
                    "message": "timezone must be a valid IANA identifier (e.g. Asia/Seoul or UTC)"
                }),
            );
        }
    }
    if let Some(hour) = req.briefing_hour {
        if !(0..=23).contains(&hour) {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "invalid_briefing_hour",
                    "message": "briefing_hour must be within 0..=23"
                }),
            );
        }
    }

    let normalized = json!({
        "locale": req.locale,
        "answer_detail": req.answer_detail,
        "answer_format": req.answer_format,
        "timezone": req.timezone.as_deref().map(str::trim),
        "briefing_hour": req.briefing_hour,
        "opening_briefing": req.opening_briefing,
        "share_with_learner": req.share_with_learner,
        "browser_preferences": {
            "reduced_motion": req.reduced_motion,
            "collapse_chat_trace": req.collapse_chat_trace,
            "show_token_usage": req.show_token_usage,
            "capture_model_trace": req.capture_model_trace
        }
    });

    let auth = extract_auth(&headers);
    let up = state
        .upstream
        .patch_json("/me/context", normalized.clone(), auth)
        .await;
    if up.reachable && (200..300).contains(&up.status) {
        return settings_json_response(
            StatusCode::OK,
            json!({
                "source": "operator-service",
                "domain": "settings",
                "panel": "settings-general",
                "measurement_status": "measured",
                "measurement_state": "measured",
                "validated": true,
                "persisted": true,
                "persisted_upstream": true,
                "data": up.payload.unwrap_or(normalized)
            }),
        );
    }

    if state.db.settings_mutations_allowed() {
        let idem = extract_idempotency_key(&headers, "settings-general-patch");
        match state
            .db
            .execute_audited_kv_mutation(
                "settings:general:v1",
                &normalized.to_string(),
                "console-v4-operator",
                "settings.general.patch",
                &idem,
            )
            .await
        {
            Ok(receipt) => {
                return settings_json_response(
                    StatusCode::OK,
                    json!({
                        "source": "postgres-direct",
                        "domain": "settings",
                        "panel": "settings-general",
                        "measurement_status": "measured",
                        "measurement_state": "measured",
                        "validated": true,
                        "persisted": true,
                        "persisted_upstream": false,
                        "db_receipt": receipt,
                        "data": normalized
                    }),
                );
            }
            Err(err_code) => {
                return settings_persistence_failure("settings-general", &err_code);
            }
        }
    }

    let status_label = if state.db.is_configured() {
        "measured"
    } else {
        "not-measured"
    };
    let source_label = if state.db.is_configured() {
        "postgres-direct"
    } else {
        "console-v4-rust"
    };
    settings_json_response(
        StatusCode::OK,
        json!({
            "source": source_label,
            "domain": "settings",
            "panel": "settings-general",
            "measurement_status": status_label,
            "measurement_state": status_label,
            "validated": true,
            "persisted": false,
            "persisted_upstream": false,
            "upstream_status": if up.reachable { Value::from(up.status) } else { Value::Null },
            "reason": if state.db.is_configured() {
                "db_writes_disabled_readonly_mode"
            } else {
                "operator-service offline, unauthenticated, or PATCH /me/context not enabled"
            },
            "normalized": normalized
        }),
    )
}

async fn api_settings_environment(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let auth = extract_auth(&headers);
    let (ds_up, routes_up) = tokio::join!(
        state.upstream.get_json("/system/data-sources", auth),
        state.upstream.get_json("/routes", auth),
    );
    if ds_up.reachable && ds_up.status == 200 {
        let mut data = json!({
            "data_sources": ds_up.payload.unwrap_or(Value::Null),
            "routes": if routes_up.reachable && routes_up.status == 200 { routes_up.payload.unwrap_or(Value::Null) } else { Value::Null }
        });
        let mut db_enriched = false;
        if state.db.is_configured() {
            if let Some(db_data) = repos::settings::fetch_settings_environment(&state.db).await {
                db_enriched = enrich_json_value(&mut data, &db_data);
            }
        }
        return settings_json_response(
            StatusCode::OK,
            json!({
                "source": if db_enriched { "operator-service+postgres" } else { "operator-service" },
                "domain": "settings",
                "panel": "settings-environment",
                "measurement_status": "measured",
                "measurement_state": "measured",
                "no_zero_for_unmeasured": true,
                "data": data
            }),
        );
    }

    if state.db.is_configured() {
        if let Some(db_data) = repos::settings::fetch_settings_environment(&state.db).await {
            return settings_json_response(
                StatusCode::OK,
                json!({
                    "source": "postgres-direct",
                    "domain": "settings",
                    "panel": "settings-environment",
                    "measurement_status": "measured",
                    "measurement_state": "measured",
                    "no_zero_for_unmeasured": true,
                    "data": db_data
                }),
            );
        }
    }

    let mut env = state.upstream.not_measured_envelope(
        "settings",
        "/system/data-sources",
        "operator-service offline or unauthenticated",
    );
    if let Some(obj) = env.as_object_mut() {
        obj.insert("measurement_status".to_string(), json!("not-measured"));
        obj.insert("panel".to_string(), json!("settings-environment"));
        obj.insert("no_zero_for_unmeasured".to_string(), json!(true));
    }
    settings_json_response(StatusCode::OK, env)
}

async fn api_settings_models(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let auth = extract_auth(&headers);
    let up = state.upstream.get_json("/models/settings", auth).await;
    let invariants = json!({
        "deterministic_first": true,
        "distinct_publisher_locked": true,
        "console_direct_activation_blocked": true,
        "t2_pr_draft_only": true
    });
    if up.reachable && up.status == 200 {
        if let Some(mut payload) = up.payload {
            let mut db_enriched = false;
            if state.db.is_configured() {
                if let Some(db_data) = repos::settings::fetch_settings_models(&state.db).await {
                    db_enriched = enrich_json_value(&mut payload, &db_data);
                }
            }
            let mut file_enriched = false;
            if models_needs_resolved_enrichment(&payload) {
                if let Some(local_models) =
                    repos::settings::load_local_resolved_models(&state.workspace_root)
                {
                    file_enriched = enrich_json_value(&mut payload, &local_models);
                }
            }
            merge_models_catalog_and_verifiers(&mut payload);
            let source = match (db_enriched, file_enriched) {
                (true, true) => "operator-service+postgres+local-models",
                (true, false) => "operator-service+postgres",
                (false, true) => "operator-service+local-models",
                (false, false) => "operator-service",
            };
            let mut resp = json!({
                "source": source,
                "domain": "settings",
                "panel": "settings-models",
                "measurement_status": "measured",
                "measurement_state": "measured",
                "invariants": invariants,
                "data": payload
            });
            if state.db.is_configured() {
                if let Some(obj) = resp.as_object_mut() {
                    obj.insert(
                        "db_writes_allowed".to_string(),
                        json!(state.db.settings_mutations_allowed()),
                    );
                }
            }
            return settings_json_response(StatusCode::OK, resp);
        }
    }

    if state.db.is_configured() {
        if let Some(mut db_data) = repos::settings::fetch_settings_models(&state.db).await {
            if models_needs_resolved_enrichment(&db_data) {
                if let Some(local_models) =
                    repos::settings::load_local_resolved_models(&state.workspace_root)
                {
                    enrich_json_value(&mut db_data, &local_models);
                }
            }
            merge_models_catalog_and_verifiers(&mut db_data);
            return settings_json_response(
                StatusCode::OK,
                json!({
                    "source": "postgres-direct",
                    "domain": "settings",
                    "panel": "settings-models",
                    "measurement_status": "measured",
                    "measurement_state": "measured",
                    "invariants": invariants,
                    "db_writes_allowed": state.db.settings_mutations_allowed(),
                    "data": db_data
                }),
            );
        }
    }

    let mut env = state.upstream.not_measured_envelope(
        "settings",
        "/models/settings",
        "operator-service offline or unauthenticated",
    );
    if let Some(obj) = env.as_object_mut() {
        obj.insert("measurement_status".to_string(), json!("not-measured"));
        obj.insert("panel".to_string(), json!("settings-models"));
        obj.insert("invariants".to_string(), invariants);
    }
    settings_json_response(StatusCode::OK, env)
}

#[derive(Debug, Deserialize)]
struct ModelsPatchRequest {
    narrator_deployment: Option<String>,
    deterministic_first: Option<bool>,
    t2_primary: Option<String>,
    t2_secondary: Option<String>,
}

async fn api_settings_models_patch(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<ModelsPatchRequest>,
) -> Response {
    let mut changes = Map::new();

    if let Some(ref nar) = req.narrator_deployment {
        let trimmed = nar.trim();
        if trimmed.is_empty() || trimmed.len() > MAX_ID_LEN || has_control_chars(trimmed) {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "invalid_narrator_deployment",
                    "message": "narrator_deployment must be a non-empty identifier without control characters"
                }),
            );
        }
        changes.insert("narrator_deployment".to_string(), json!(trimmed));
    }

    if let Some(det) = req.deterministic_first {
        changes.insert("deterministic_first".to_string(), json!(det));
    }

    if req.t2_primary.is_some() || req.t2_secondary.is_some() {
        let primary = req.t2_primary.as_deref().map(str::trim).unwrap_or("");
        let secondary = req.t2_secondary.as_deref().map(str::trim).unwrap_or("");
        if primary.is_empty()
            || secondary.is_empty()
            || primary.len() > MAX_ID_LEN
            || secondary.len() > MAX_ID_LEN
            || has_control_chars(primary)
            || has_control_chars(secondary)
        {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "invalid_t2_model_spec",
                    "message": "Both t2_primary and t2_secondary must be non-empty provider:model specs without control characters"
                }),
            );
        }
        if !has_distinct_t2_publishers(primary, secondary) {
            return settings_json_response(
                StatusCode::UNPROCESSABLE_ENTITY,
                json!({
                    "error": "t2_same_publisher_blocked",
                    "message": "T2 primary and verifier models must belong to distinct publishers",
                    "distinct_publisher": false,
                    "execution_authority": false
                }),
            );
        }
        changes.insert("t2_primary".to_string(), json!(primary));
        changes.insert("t2_secondary".to_string(), json!(secondary));
    }

    if changes.is_empty() {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "empty_models_patch",
                "message": "At least one model preference field must be provided"
            }),
        );
    }

    let payload = Value::Object(changes);
    if state.db.settings_mutations_allowed() {
        let idem = extract_idempotency_key(&headers, "settings-models-prefs");
        match state
            .db
            .execute_audited_kv_mutation(
                "settings:models:prefs:v1",
                &payload.to_string(),
                "console-v4-operator",
                "settings.models.patch",
                &idem,
            )
            .await
        {
            Ok(receipt) => {
                return settings_json_response(
                    StatusCode::OK,
                    json!({
                        "source": "postgres-direct",
                        "domain": "settings",
                        "panel": "settings-models",
                        "measurement_status": "measured",
                        "measurement_state": "measured",
                        "validated": true,
                        "persisted": true,
                        "execution_authority": false,
                        "console_direct_activation_blocked": true,
                        "db_receipt": receipt,
                        "changes": payload
                    }),
                )
            }
            Err(error) => return settings_persistence_failure("settings-models", &error),
        }
    }

    settings_json_response(
        StatusCode::OK,
        json!({
            "source": if state.db.is_configured() { "postgres-direct" } else { "console-v4-rust" },
            "domain": "settings",
            "panel": "settings-models",
            "measurement_status": if state.db.is_configured() { "measured" } else { "not-measured" },
            "measurement_state": if state.db.is_configured() { "measured" } else { "not-measured" },
            "validated": true,
            "persisted": false,
            "execution_authority": false,
            "console_direct_activation_blocked": true,
            "changes": payload
        }),
    )
}

#[derive(Debug, Deserialize)]
struct ValidateT2Request {
    primary: String,
    secondary: String,
}

async fn api_settings_models_validate_t2(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<ValidateT2Request>,
) -> Response {
    let primary = req.primary.trim();
    let secondary = req.secondary.trim();
    if primary.is_empty()
        || secondary.is_empty()
        || primary.len() > MAX_ID_LEN
        || secondary.len() > MAX_ID_LEN
        || has_control_chars(primary)
        || has_control_chars(secondary)
    {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_t2_model_spec",
                "message": "primary and secondary model specs must be non-empty provider:model strings without control characters"
            }),
        );
    }

    if !has_distinct_t2_publishers(primary, secondary) {
        return settings_json_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            json!({
                "error": "t2_same_publisher_blocked",
                "message": "T2 primary and verifier models must belong to distinct publishers",
                "distinct_publisher": false,
                "execution_authority": false
            }),
        );
    }

    let draft_payload = json!({
        "t2_primary": primary,
        "t2_secondary": secondary,
        "distinct_publisher": true,
        "enforcement": "pr_artifact_only",
        "execution_authority": false
    });

    if state.db.settings_mutations_allowed() {
        let idem = extract_idempotency_key(&headers, "settings-models-t2-draft");
        match state
            .db
            .execute_audited_kv_mutation(
                "settings:models:t2-draft:v1",
                &draft_payload.to_string(),
                "console-v4-operator",
                "settings.models.validate_t2_draft",
                &idem,
            )
            .await
        {
            Ok(receipt) => {
                return settings_json_response(
                    StatusCode::OK,
                    json!({
                        "source": "postgres-direct",
                        "domain": "settings",
                        "panel": "settings-models",
                        "measurement_status": "measured",
                        "measurement_state": "measured",
                        "distinct_publisher": true,
                        "enforcement": "pr_artifact_only",
                        "execution_authority": false,
                        "persisted": true,
                        "db_receipt": receipt,
                        "t2_primary": primary,
                        "t2_secondary": secondary
                    }),
                )
            }
            Err(error) => return settings_persistence_failure("settings-models", &error),
        }
    }

    settings_json_response(
        StatusCode::OK,
        json!({
            "source": if state.db.is_configured() { "postgres-direct" } else { "console-v4-rust" },
            "domain": "settings",
            "panel": "settings-models",
            "measurement_status": if state.db.is_configured() { "measured" } else { "not-measured" },
            "measurement_state": if state.db.is_configured() { "measured" } else { "not-measured" },
            "distinct_publisher": true,
            "enforcement": "pr_artifact_only",
            "execution_authority": false,
            "persisted": false,
            "t2_primary": primary,
            "t2_secondary": secondary
        }),
    )
}

const ALLOWED_MODEL_PUBLISHERS: [&str; 6] = [
    "OpenAI",
    "Anthropic",
    "Google",
    "xAI",
    "Mistral",
    "Azure-Foundry",
];
const ALLOWED_MODEL_TIERS: [&str; 2] = ["T1", "T2"];
const ALLOWED_MODEL_ROLES: [&str; 6] = [
    "t1.narrator",
    "t1.judge",
    "t1.embedding",
    "t1.vision",
    "t2.reasoner.primary",
    "t2.reasoner.verifier",
];
const ALLOWED_MODEL_SKUS: [&str; 4] = [
    "GlobalStandard",
    "Standard",
    "ProvisionedManaged",
    "DataZoneStandard",
];

fn merge_models_catalog_and_verifiers(payload: &mut Value) {
    let Some(obj) = payload.as_object_mut() else {
        return;
    };
    let custom_deps = obj
        .get("custom_deployments")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    // 1. Merge user-registered deployments into capabilities, narrator candidates, and T2 candidates.
    if !custom_deps.is_empty() {
        let caps = obj
            .entry("capabilities".to_string())
            .or_insert_with(|| json!([]));
        if let Some(arr) = caps.as_array_mut() {
            for dep in &custom_deps {
                let dep_id = dep
                    .get("deployment_id")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let role = dep
                    .get("capability_role")
                    .and_then(Value::as_str)
                    .unwrap_or("t2.reasoner.verifier");
                let family = dep
                    .get("family")
                    .and_then(Value::as_str)
                    .or_else(|| dep.get("deployment_name").and_then(Value::as_str))
                    .unwrap_or("custom-model");
                let publisher = dep
                    .get("publisher")
                    .and_then(Value::as_str)
                    .unwrap_or("OpenAI");
                let tier = dep.get("tier").and_then(Value::as_str).unwrap_or("T2");
                let sku = dep
                    .get("sku")
                    .and_then(Value::as_str)
                    .unwrap_or("GlobalStandard");
                let tpm = dep
                    .get("capacity_tpm")
                    .and_then(Value::as_u64)
                    .unwrap_or(100_000);
                arr.push(json!({
                    "deployment_id": dep_id,
                    "name": role,
                    "family": family,
                    "deployment_name": dep.get("deployment_name").and_then(Value::as_str).unwrap_or(family),
                    "publisher": publisher,
                    "tier": tier,
                    "sku": sku,
                    "capacity_tpm": tpm,
                    "selection_mode": "console-registered",
                    "invocation": if tier == "T1" { "always" } else { "on_residual_ambiguity" },
                    "status": "registered",
                    "user_registered": true
                }));
            }
        }

        // Narrator T1 candidates
        let nar = obj
            .entry("narrator".to_string())
            .or_insert_with(|| json!({ "candidates": [] }));
        if let Some(nar_obj) = nar.as_object_mut() {
            let cands = nar_obj
                .entry("candidates".to_string())
                .or_insert_with(|| json!([]));
            if let Some(arr) = cands.as_array_mut() {
                for dep in &custom_deps {
                    let tier = dep.get("tier").and_then(Value::as_str).unwrap_or("");
                    let role = dep
                        .get("capability_role")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    if tier == "T1" || role == "t1.narrator" {
                        let dname = dep
                            .get("deployment_name")
                            .and_then(Value::as_str)
                            .or_else(|| dep.get("family").and_then(Value::as_str))
                            .unwrap_or("");
                        if !dname.is_empty()
                            && !arr.iter().any(|c| {
                                c.get("deployment").and_then(Value::as_str) == Some(dname)
                            })
                        {
                            arr.push(json!({
                                "deployment": dname,
                                "family": dep.get("family").cloned().unwrap_or(Value::Null),
                                "status": "registered"
                            }));
                        }
                    }
                }
            }
        }
    }

    // 2. Merge custom T2 deployments and approved distinct-publisher verifier catalog into t2_model_policy.
    let policy = obj
        .entry("t2_model_policy".to_string())
        .or_insert_with(|| json!({ "primary_candidates": [], "secondary_candidates": [] }));
    if let Some(pol_obj) = policy.as_object_mut() {
        let mut add_t2 = |list_key: &str, publisher: &str, family: &str, status: &str| {
            let entry = pol_obj
                .entry(list_key.to_string())
                .or_insert_with(|| json!([]));
            if let Some(arr) = entry.as_array_mut() {
                let exists = arr.iter().any(|c| {
                    c.get("publisher")
                        .and_then(Value::as_str)
                        .is_some_and(|p| p.eq_ignore_ascii_case(publisher))
                        && c.get("family")
                            .and_then(Value::as_str)
                            .is_some_and(|f| f.eq_ignore_ascii_case(family))
                });
                if !exists {
                    arr.push(json!({
                        "publisher": publisher,
                        "family": family,
                        "catalog_status": status
                    }));
                }
            }
        };

        for dep in &custom_deps {
            let tier = dep.get("tier").and_then(Value::as_str).unwrap_or("");
            if tier == "T2" {
                let pub_name = dep
                    .get("publisher")
                    .and_then(Value::as_str)
                    .unwrap_or("OpenAI");
                let fam = dep
                    .get("family")
                    .and_then(Value::as_str)
                    .or_else(|| dep.get("deployment_name").and_then(Value::as_str))
                    .unwrap_or("");
                if !fam.is_empty() {
                    add_t2("primary_candidates", pub_name, fam, "registered");
                    add_t2("secondary_candidates", pub_name, fam, "registered");
                }
            }
        }

        // Approved cross-provider catalog options so operators can select a valid distinct-publisher T2 verifier draft.
        for (pub_name, fam) in [
            ("OpenAI", "gpt-5.4"),
            ("OpenAI", "o3"),
            ("Anthropic", "claude-sonnet-4.5"),
            ("Anthropic", "claude-opus-4.5"),
            ("Google", "gemini-2.5-pro"),
        ] {
            add_t2("primary_candidates", pub_name, fam, "approved-catalog");
            add_t2("secondary_candidates", pub_name, fam, "approved-catalog");
        }
    }
}

#[derive(Debug, Deserialize)]
struct ModelDeploymentCreateRequest {
    publisher: String,
    family: String,
    deployment_name: String,
    tier: String,
    capability_role: String,
    sku: Option<String>,
    capacity_tpm: Option<u64>,
}

fn contains_secret_pattern(text: &str) -> bool {
    let low = text.to_ascii_lowercase();
    low.contains("sk-")
        || low.contains("ghp_")
        || low.contains("akia")
        || low.contains("bearer ")
        || low.contains("api_key=")
        || low.contains("password=")
        || low.contains("secret=")
        || low.contains("-----begin ")
}

async fn api_settings_models_deployment_create(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<ModelDeploymentCreateRequest>,
) -> Response {
    let publisher = req.publisher.trim();
    let Some(&canon_pub) = ALLOWED_MODEL_PUBLISHERS
        .iter()
        .find(|p| p.eq_ignore_ascii_case(publisher))
    else {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_model_publisher",
                "message": "허용된 AI 모델 공급자(OpenAI, Anthropic, Google, xAI, Mistral, Azure-Foundry)를 선택하세요."
            }),
        );
    };
    let family = req.family.trim();
    let dep_name = req.deployment_name.trim();
    if family.is_empty()
        || family.len() > MAX_ID_LEN
        || has_control_chars(family)
        || family.chars().any(char::is_whitespace)
        || contains_secret_pattern(family)
    {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_model_family",
                "message": "올바른 모델 패밀리 식별자를 입력하세요 (공백·제어문자·비밀키 금지)."
            }),
        );
    }
    if dep_name.is_empty()
        || dep_name.len() > MAX_ID_LEN
        || has_control_chars(dep_name)
        || dep_name.chars().any(char::is_whitespace)
        || !dep_name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | ':'))
        || contains_secret_pattern(dep_name)
    {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_deployment_name",
                "message": "배포 이름은 영문·숫자·._:- 문자만 사용할 수 있습니다."
            }),
        );
    }
    let tier = req.tier.trim();
    let Some(&canon_tier) = ALLOWED_MODEL_TIERS
        .iter()
        .find(|t| t.eq_ignore_ascii_case(tier))
    else {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_model_tier",
                "message": "모델 계층은 T1 또는 T2여야 합니다."
            }),
        );
    };
    let role = req.capability_role.trim();
    if !ALLOWED_MODEL_ROLES.contains(&role) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_capability_role",
                "message": "허용된 모델 역할(capability_role)을 선택하세요."
            }),
        );
    }
    let sku = req
        .sku
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("GlobalStandard");
    if !ALLOWED_MODEL_SKUS.contains(&sku) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_model_sku",
                "message": "허용된 SKU(GlobalStandard, Standard, ProvisionedManaged, DataZoneStandard)를 선택하세요."
            }),
        );
    }
    let tpm = req.capacity_tpm.unwrap_or(100_000);
    if !(1_000..=10_000_000).contains(&tpm) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_capacity_tpm",
                "message": "분당 토큰 한도(TPM)는 1,000~10,000,000 범위여야 합니다."
            }),
        );
    }

    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let dep_id = format!("custom-{}-{}", sanitize_kv_segment(dep_name), now_ms % 1_000_000);
    let record = json!({
        "deployment_id": dep_id,
        "publisher": canon_pub,
        "family": family,
        "deployment_name": dep_name,
        "tier": canon_tier,
        "capability_role": role,
        "sku": sku,
        "capacity_tpm": tpm,
        "auth_mode": "managed_identity",
        "secrets_exposed": false,
        "execution_authority": false,
        "console_direct_activation_blocked": true
    });

    if state.db.settings_mutations_allowed() {
        let kv_key = format!("settings:models:deployment:{}", sanitize_kv_segment(&dep_id));
        let idem = extract_idempotency_key(&headers, "settings-models-deployment-create");
        match state
            .db
            .execute_audited_kv_mutation(
                &kv_key,
                &record.to_string(),
                "console-v4-operator",
                "settings.models.deployment_create",
                &idem,
            )
            .await
        {
            Ok(receipt) => {
                return settings_json_response(
                    StatusCode::OK,
                    json!({
                        "source": "postgres-direct",
                        "domain": "settings",
                        "panel": "settings-models",
                        "measurement_status": "measured",
                        "measurement_state": "measured",
                        "validated": true,
                        "persisted": true,
                        "execution_authority": false,
                        "db_receipt": receipt,
                        "deployment": record
                    }),
                );
            }
            Err(error) => return settings_persistence_failure("settings-models", &error),
        }
    }

    settings_json_response(
        StatusCode::OK,
        json!({
            "source": if state.db.is_configured() { "postgres-direct" } else { "console-v4-rust" },
            "domain": "settings",
            "panel": "settings-models",
            "measurement_status": if state.db.is_configured() { "measured" } else { "not-measured" },
            "measurement_state": if state.db.is_configured() { "measured" } else { "not-measured" },
            "validated": true,
            "persisted": false,
            "execution_authority": false,
            "deployment": record
        }),
    )
}

#[derive(Debug, Deserialize)]
struct ModelDeploymentDeleteRequest {
    deployment_id: String,
    confirmed: bool,
}

async fn api_settings_models_deployment_delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<ModelDeploymentDeleteRequest>,
) -> Response {
    let dep_id = req.deployment_id.trim();
    if dep_id.is_empty()
        || dep_id.len() > MAX_ID_LEN
        || has_control_chars(dep_id)
        || !dep_id.starts_with("custom-")
    {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_deployment_id",
                "message": "사용자가 등록한 모델 배포(custom-*)만 삭제할 수 있습니다."
            }),
        );
    }
    if !req.confirmed {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "delete_confirmation_required",
                "message": "모델 배포 삭제에는 2단계 확인(confirmed=true)이 필요합니다."
            }),
        );
    }

    let tombstone = json!({
        "deployment_id": dep_id,
        "deleted": true,
        "execution_authority": false
    });
    if state.db.settings_mutations_allowed() {
        let kv_key = format!("settings:models:deployment:{}", sanitize_kv_segment(dep_id));
        let idem = extract_idempotency_key(&headers, "settings-models-deployment-delete");
        match state
            .db
            .execute_audited_kv_mutation(
                &kv_key,
                &tombstone.to_string(),
                "console-v4-operator",
                "settings.models.deployment_delete",
                &idem,
            )
            .await
        {
            Ok(receipt) => {
                return settings_json_response(
                    StatusCode::OK,
                    json!({
                        "source": "postgres-direct",
                        "domain": "settings",
                        "panel": "settings-models",
                        "measurement_status": "measured",
                        "measurement_state": "measured",
                        "deployment_id": dep_id,
                        "deleted": true,
                        "persisted": true,
                        "db_receipt": receipt
                    }),
                );
            }
            Err(error) => return settings_persistence_failure("settings-models", &error),
        }
    }

    settings_json_response(
        StatusCode::OK,
        json!({
            "source": if state.db.is_configured() { "postgres-direct" } else { "console-v4-rust" },
            "domain": "settings",
            "panel": "settings-models",
            "measurement_status": if state.db.is_configured() { "measured" } else { "not-measured" },
            "measurement_state": if state.db.is_configured() { "measured" } else { "not-measured" },
            "deployment_id": dep_id,
            "deleted": true,
            "persisted": false
        }),
    )
}

#[derive(Debug, Deserialize)]
struct ArmCatalogQuery {
    auth_mode: Option<String>,
    account: Option<String>,
    subscription_id: Option<String>,
}

async fn api_settings_models_arm_catalog(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<ArmCatalogQuery>,
) -> Response {
    use fdai_http_runtime::model_provisioning::AzureAuthMode;
    use fdai_http_runtime::KeylessAzureAdapter;

    let mode = AzureAuthMode::parse(query.auth_mode.as_deref().unwrap_or("auto"));
    let delegated_bearer = headers
        .get("x-fdai-arm-bearer")
        .or_else(|| headers.get("authorization"))
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let adapter = match KeylessAzureAdapter::try_new(None) {
        Ok(a) => a,
        Err(e) => {
            return settings_json_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({ "error": "adapter_init_failed", "message": e }),
            );
        }
    };

    let preflight = adapter.preflight_auth(mode, delegated_bearer).await;
    let sub_id = query
        .subscription_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .or_else(|| preflight.subscription_id.clone());

    let Some(sub_id) = sub_id else {
        return settings_json_response(
            StatusCode::OK,
            json!({
                "source": "azure-arm-live",
                "domain": "settings",
                "panel": "settings-models",
                "measurement_status": "not-measured",
                "preflight": preflight,
                "accounts": [],
                "selected_account": null,
                "catalog": [],
                "summary": { "t1_deployed": 0, "t1_provisionable": 0, "t2_deployed": 0, "t2_provisionable": 0, "partner_provisionable": 0 },
                "error": "subscription_unresolved",
                "message": "활성 Azure 구독을 확인할 수 없습니다. 로컬 환경에서는 `az login` 후 '로그인 사용자 권한'을 선택하거나, Azure 배포 환경에서는 'FDAI 실행 권한'을 선택하세요."
            }),
        );
    };

    let accounts = match adapter
        .discover_cognitive_accounts(&sub_id, mode, delegated_bearer)
        .await
    {
        Ok(a) => a,
        Err(err) => {
            return settings_json_response(
                StatusCode::OK,
                json!({
                    "source": "azure-arm-live",
                    "domain": "settings",
                    "panel": "settings-models",
                    "measurement_status": "not-measured",
                    "preflight": preflight,
                    "subscription_id": sub_id,
                    "accounts": [],
                    "selected_account": null,
                    "catalog": [],
                    "summary": { "t1_deployed": 0, "t1_provisionable": 0, "t2_deployed": 0, "t2_provisionable": 0, "partner_provisionable": 0 },
                    "error": "arm_accounts_unavailable",
                    "message": err
                }),
            );
        }
    };

    let selected_account = query
        .account
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|wanted| {
            accounts
                .iter()
                .find(|a| a.name.eq_ignore_ascii_case(wanted) || a.id.eq_ignore_ascii_case(wanted))
                .cloned()
        })
        .or_else(|| accounts.first().cloned());

    let Some(account) = selected_account else {
        return settings_json_response(
            StatusCode::OK,
            json!({
                "source": "azure-arm-live",
                "domain": "settings",
                "panel": "settings-models",
                "measurement_status": "measured",
                "preflight": preflight,
                "subscription_id": sub_id,
                "accounts": [],
                "selected_account": null,
                "catalog": [],
                "summary": { "t1_deployed": 0, "t1_provisionable": 0, "t2_deployed": 0, "t2_provisionable": 0, "partner_provisionable": 0 },
                "message": "구독에 Azure OpenAI 또는 Azure AI Foundry(AIServices) 계정이 없습니다."
            }),
        );
    };

    match adapter
        .discover_model_catalog(&sub_id, &account, mode, delegated_bearer)
        .await
    {
        Ok(catalog) => {
            let t1_deployed = catalog.iter().filter(|m| m.tier == "T1" && m.deployed).count();
            let t1_provisionable = catalog.iter().filter(|m| m.tier == "T1" && m.provisionable).count();
            let t2_deployed = catalog.iter().filter(|m| m.tier == "T2" && m.deployed).count();
            let t2_provisionable = catalog.iter().filter(|m| m.tier == "T2" && m.provisionable).count();
            let partner_provisionable = catalog
                .iter()
                .filter(|m| m.is_partner && m.provisionable)
                .count();
            let partner_account_mismatch = catalog
                .iter()
                .filter(|m| m.is_partner && m.status == "account-kind-mismatch")
                .count();
            let t1_probe_config =
                crate::repos::model_provision_executor::load_t1_probe_config(&state.db).await;
            let t1_routing =
                crate::repos::model_provision_executor::load_latest_t1_routing_snapshot(&state.db)
                    .await;
            settings_json_response(
                StatusCode::OK,
                json!({
                    "source": "azure-arm-live",
                    "domain": "settings",
                    "panel": "settings-models",
                    "measurement_status": "measured",
                    "db_writes_allowed": state.db.settings_mutations_allowed(),
                    "preflight": preflight,
                    "subscription_id": sub_id,
                    "accounts": accounts,
                    "selected_account": account,
                    "catalog": catalog,
                    "t1_probe_config": t1_probe_config,
                    "t1_routing": t1_routing,
                    "summary": {
                        "t1_deployed": t1_deployed,
                        "t1_provisionable": t1_provisionable,
                        "t2_deployed": t2_deployed,
                        "t2_provisionable": t2_provisionable,
                        "partner_provisionable": partner_provisionable,
                        "partner_account_mismatch": partner_account_mismatch,
                        "total_catalog": catalog.len()
                    }
                }),
            )
        }
        Err(err) => settings_json_response(
            StatusCode::OK,
            json!({
                "source": "azure-arm-live",
                "domain": "settings",
                "panel": "settings-models",
                "measurement_status": "not-measured",
                "preflight": preflight,
                "subscription_id": sub_id,
                "accounts": accounts,
                "selected_account": account,
                "catalog": [],
                "error": "arm_catalog_query_failed",
                "message": err
            }),
        ),
    }
}

#[derive(Debug, Deserialize)]
struct ModelProvisionPlanRequest {
    auth_mode: Option<String>,
    subscription_id: Option<String>,
    account: Option<String>,
    /// `"t1_all"` | `"t2_all"` | `"both"` | `"selected"`
    tier_scope: String,
    include_partners: Option<bool>,
    selected_families: Option<Vec<String>>,
}

async fn api_settings_models_provision_plan(
    State(_state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<ModelProvisionPlanRequest>,
) -> Response {
    use fdai_http_runtime::model_provisioning::{build_batch_provision_plan, AzureAuthMode};
    use fdai_http_runtime::KeylessAzureAdapter;

    let scope = req.tier_scope.trim().to_ascii_lowercase();
    if !matches!(scope.as_str(), "t1" | "t1_all" | "t2" | "t2_all" | "both" | "all" | "selected") {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_tier_scope",
                "message": "tier_scope는 t1_all, t2_all, both, selected 중 하나여야 합니다."
            }),
        );
    }
    let mode = AzureAuthMode::parse(req.auth_mode.as_deref().unwrap_or("auto"));
    let delegated_bearer = headers
        .get("x-fdai-arm-bearer")
        .or_else(|| headers.get("authorization"))
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let adapter = match KeylessAzureAdapter::try_new(None) {
        Ok(a) => a,
        Err(e) => {
            return settings_json_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({ "error": "adapter_init_failed", "message": e }),
            );
        }
    };
    let preflight = adapter.preflight_auth(mode, delegated_bearer).await;
    let Some(sub_id) = req
        .subscription_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .or_else(|| preflight.subscription_id.clone())
    else {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "subscription_unresolved",
                "message": "활성 Azure 구독을 확인할 수 없습니다."
            }),
        );
    };
    let accounts = match adapter
        .discover_cognitive_accounts(&sub_id, mode, delegated_bearer)
        .await
    {
        Ok(a) => a,
        Err(e) => {
            return settings_json_response(
                StatusCode::BAD_GATEWAY,
                json!({ "error": "arm_accounts_failed", "message": e }),
            );
        }
    };
    let Some(account) = req
        .account
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|w| {
            accounts
                .iter()
                .find(|a| a.name.eq_ignore_ascii_case(w) || a.id.eq_ignore_ascii_case(w))
                .cloned()
        })
        .or_else(|| accounts.first().cloned())
    else {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({ "error": "no_cognitive_account", "message": "대상 AI 계정을 찾을 수 없습니다." }),
        );
    };

    let catalog = match adapter
        .discover_model_catalog(&sub_id, &account, mode, delegated_bearer)
        .await
    {
        Ok(c) => c,
        Err(e) => {
            return settings_json_response(
                StatusCode::BAD_GATEWAY,
                json!({ "error": "arm_catalog_failed", "message": e }),
            );
        }
    };

    let include_partners = req.include_partners.unwrap_or(true);
    let effective_scope = if scope == "selected" { "both" } else { scope.as_str() };
    let specs = build_batch_provision_plan(
        &catalog,
        effective_scope,
        include_partners,
        req.selected_families.as_deref(),
    );
    let total_tpm: u64 = specs.iter().map(|s| s.capacity_tpm).sum();
    let t1_count = specs.iter().filter(|s| s.tier == "T1").count();
    let t2_count = specs.iter().filter(|s| s.tier == "T2").count();
    let partner_count = specs.iter().filter(|s| s.is_partner).count();

    let mut warnings: Vec<String> = Vec::new();
    if include_partners && !account.supports_partner_models {
        warnings.push(format!(
            "선택한 계정('{}', {})은 OpenAI 전용 계정입니다. Anthropic·Mistral·Cohere 등 파트너 모델을 함께 생성하려면 Azure AI Foundry(AIServices) 계정을 선택하세요.",
            account.name, account.kind
        ));
    }
    if specs.is_empty() {
        warnings.push(String::from(
            "현재 리전·계정에서 추가 프로비저닝 가능한 모델(할당량 보유 & 미배포)이 없습니다.",
        ));
    }

    settings_json_response(
        StatusCode::OK,
        json!({
            "source": "azure-arm-dry-run",
            "domain": "settings",
            "panel": "settings-models",
            "execution_authority": false,
            "auth_mode": mode.as_str(),
            "subscription_id": sub_id,
            "account": account,
            "tier_scope": scope,
            "include_partners": include_partners,
            "specs": specs,
            "summary": {
                "total_count": specs.len(),
                "t1_count": t1_count,
                "t2_count": t2_count,
                "partner_count": partner_count,
                "total_capacity_tpm": total_tpm
            },
            "warnings": warnings
        }),
    )
}

#[derive(Debug, Deserialize)]
struct ModelProvisionApplyRequest {
    auth_mode: Option<String>,
    subscription_id: Option<String>,
    account: Option<String>,
    tier_scope: Option<String>,
    include_partners: Option<bool>,
    selected_families: Option<Vec<String>>,
    specs: Option<Vec<fdai_http_runtime::model_provisioning::ArmDeploymentSpec>>,
    approved_by: Option<String>,
    confirmed: Option<bool>,
}

async fn api_settings_models_provision_apply(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<ModelProvisionApplyRequest>,
) -> Response {
    use fdai_http_runtime::model_provisioning::{build_batch_provision_plan, AzureAuthMode};
    use fdai_http_runtime::KeylessAzureAdapter;

    if req.confirmed != Some(true) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "confirmation_required",
                "message": "실제 Azure 모델 배포를 생성하려면 명시적 승인 확인(confirmed=true)이 필요합니다."
            }),
        );
    }

    let mode = AzureAuthMode::parse(req.auth_mode.as_deref().unwrap_or("auto"));
    let delegated_bearer = headers
        .get("x-fdai-arm-bearer")
        .or_else(|| headers.get("authorization"))
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);

    let adapter = match KeylessAzureAdapter::try_new(None) {
        Ok(a) => a,
        Err(e) => {
            return settings_json_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({ "error": "adapter_init_failed", "message": e }),
            );
        }
    };
    let preflight = adapter
        .preflight_auth(mode, delegated_bearer.as_deref())
        .await;
    if !preflight.management_token_ok {
        return settings_json_response(
            StatusCode::UNAUTHORIZED,
            json!({
                "error": "arm_auth_unavailable",
                "message": preflight.detail
            }),
        );
    }

    let Some(sub_id) = req
        .subscription_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .or_else(|| preflight.subscription_id.clone())
    else {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({ "error": "subscription_unresolved", "message": "활성 Azure 구독을 찾을 수 없습니다." }),
        );
    };

    let accounts = match adapter
        .discover_cognitive_accounts(&sub_id, mode, delegated_bearer.as_deref())
        .await
    {
        Ok(a) => a,
        Err(e) => {
            return settings_json_response(
                StatusCode::BAD_GATEWAY,
                json!({ "error": "arm_accounts_failed", "message": e }),
            );
        }
    };
    let Some(account) = req
        .account
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|w| {
            accounts
                .iter()
                .find(|a| a.name.eq_ignore_ascii_case(w) || a.id.eq_ignore_ascii_case(w))
                .cloned()
        })
        .or_else(|| accounts.first().cloned())
    else {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({ "error": "no_cognitive_account", "message": "대상 AI 계정을 찾을 수 없습니다." }),
        );
    };

    let specs = if let Some(explicit) = req.specs.filter(|v| !v.is_empty()) {
        explicit
    } else {
        let catalog = match adapter
            .discover_model_catalog(&sub_id, &account, mode, delegated_bearer.as_deref())
            .await
        {
            Ok(c) => c,
            Err(e) => {
                return settings_json_response(
                    StatusCode::BAD_GATEWAY,
                    json!({ "error": "arm_catalog_failed", "message": e }),
                );
            }
        };
        let scope = req.tier_scope.as_deref().unwrap_or("t1_all");
        let include_partners = req.include_partners.unwrap_or(true);
        build_batch_provision_plan(&catalog, scope, include_partners, req.selected_families.as_deref())
    };

    let approved_by = req
        .approved_by
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .or_else(|| preflight.principal_label.clone())
        .unwrap_or_else(|| String::from("console-v4-owner"));

    match crate::repos::model_provision_executor::start_governed_provision_job(
        state.model_provision_jobs.clone(),
        state.workspace_root.clone(),
        state.db.clone(),
        sub_id,
        account,
        specs,
        mode,
        delegated_bearer,
        approved_by,
    )
    .await
    {
        Ok(job) => settings_json_response(
            StatusCode::ACCEPTED,
            json!({
                "source": "fdai-model-provision-executor",
                "domain": "settings",
                "panel": "settings-models",
                "accepted": true,
                "job": job
            }),
        ),
        Err(err) => settings_json_response(
            StatusCode::CONFLICT,
            json!({ "error": "provision_start_rejected", "message": err }),
        ),
    }
}

async fn api_settings_models_provision_jobs(State(state): State<AppState>) -> Response {
    let jobs = state.model_provision_jobs.list_all();
    settings_json_response(
        StatusCode::OK,
        json!({
            "source": "fdai-model-provision-executor",
            "domain": "settings",
            "panel": "settings-models",
            "jobs": jobs
        }),
    )
}

#[derive(Debug, Deserialize)]
struct ModelProvisionCancelRequest {
    job_id: String,
}

async fn api_settings_models_provision_cancel(
    State(state): State<AppState>,
    Json(req): Json<ModelProvisionCancelRequest>,
) -> Response {
    let ok = state.model_provision_jobs.cancel(req.job_id.trim());
    settings_json_response(
        if ok { StatusCode::OK } else { StatusCode::NOT_FOUND },
        json!({
            "cancelled": ok,
            "job_id": req.job_id.trim()
        }),
    )
}

async fn api_settings_models_t1_probe_get(State(state): State<AppState>) -> Response {
    let config = crate::repos::model_provision_executor::load_t1_probe_config(&state.db).await;
    let snapshot =
        crate::repos::model_provision_executor::load_latest_t1_routing_snapshot(&state.db).await;
    let candidates = crate::repos::model_provision_executor::collect_t1_probe_candidates(
        &state.workspace_root,
        &state.db,
    )
    .await;
    settings_json_response(
        StatusCode::OK,
        json!({
            "source": "core-t1-mini-routing",
            "domain": "settings",
            "panel": "settings-models",
            "execution_authority": false,
            "config": config,
            "candidate_count": candidates.len(),
            "routing": snapshot
        }),
    )
}

#[derive(Debug, Deserialize)]
struct T1ProbeConfigPatchRequest {
    enabled: Option<bool>,
    interval_seconds: Option<u64>,
    auth_mode: Option<String>,
}

async fn api_settings_models_t1_probe_patch(
    State(state): State<AppState>,
    Json(req): Json<T1ProbeConfigPatchRequest>,
) -> Response {
    use fdai_http_runtime::model_provisioning::AzureAuthMode;
    let mut cfg = crate::repos::model_provision_executor::load_t1_probe_config(&state.db).await;
    if let Some(en) = req.enabled {
        cfg.enabled = en;
    }
    if let Some(iv) = req.interval_seconds {
        if !(30..=3600).contains(&iv) {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "invalid_probe_interval",
                    "message": "지연 측정 주기는 30초에서 3600초 사이여야 합니다."
                }),
            );
        }
        cfg.interval_seconds = iv;
    }
    if let Some(ref am) = req.auth_mode {
        cfg.auth_mode = AzureAuthMode::parse(am).as_str().to_string();
    }
    cfg.updated_at_epoch_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let persisted = crate::repos::model_provision_executor::save_t1_probe_config(&state.db, &cfg)
        .await
        .unwrap_or(false);
    settings_json_response(
        StatusCode::OK,
        json!({
            "source": "core-t1-mini-routing",
            "domain": "settings",
            "panel": "settings-models",
            "persisted": persisted,
            "config": cfg
        }),
    )
}

#[derive(Debug, Deserialize, Default)]
struct T1ProbeRunRequest {
    auth_mode: Option<String>,
}

async fn api_settings_models_t1_probe_run(
    State(state): State<AppState>,
    body: Option<Json<T1ProbeRunRequest>>,
) -> Response {
    use fdai_http_runtime::model_provisioning::AzureAuthMode;
    let mode = body
        .and_then(|Json(r)| r.auth_mode)
        .map(|m| AzureAuthMode::parse(&m));
    match crate::repos::model_provision_executor::run_t1_probe_cycle_once(
        &state.workspace_root,
        &state.db,
        mode,
    )
    .await
    {
        Ok(snap) => settings_json_response(
            StatusCode::OK,
            json!({
                "source": "core-t1-mini-routing",
                "domain": "settings",
                "panel": "settings-models",
                "measurement_status": "measured",
                "routing": snap
            }),
        ),
        Err(err) => settings_json_response(
            StatusCode::BAD_GATEWAY,
            json!({ "error": "t1_probe_failed", "message": err }),
        ),
    }
}

async fn api_settings_runtime_get(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let auth = extract_auth(&headers);
    let up = state.upstream.get_json("/runtime/settings", auth).await;
    let locked_invariants = json!({
        "shadow_default_locked": true,
        "no_zero_for_unmeasured_locked": true,
        "silence_means_deny_locked": true,
        "seven_safeguards_required": true
    });
    if up.reachable && up.status == 200 {
        if let Some(mut payload) = up.payload {
            let mut db_enriched = false;
            if state.db.is_configured() {
                if let Some(db_data) = repos::settings::fetch_settings_runtime(&state.db).await {
                    db_enriched = enrich_json_value(&mut payload, &db_data);
                    if db_data
                        .get("has_persisted_runtime_settings")
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
                    {
                        if let (Some(p_obj), Some(d_obj)) =
                            (payload.as_object_mut(), db_data.as_object())
                        {
                            for key in [
                                "revision",
                                "autonomy_profile",
                                "approval_expiry_min",
                                "turn_budget_sec",
                                "batch_concurrency",
                                "availability_policy",
                                "has_persisted_runtime_settings",
                                "updated_at",
                            ] {
                                if let Some(v) = d_obj.get(key) {
                                    if !v.is_null() {
                                        p_obj.insert(key.to_string(), v.clone());
                                        db_enriched = true;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            let mut resp = json!({
                "source": if db_enriched { "operator-service+postgres" } else { "operator-service" },
                "domain": "settings",
                "panel": "settings-runtime",
                "measurement_status": "measured",
                "measurement_state": "measured",
                "locked_invariants": locked_invariants,
                "data": payload
            });
            if state.db.is_configured() {
                if let Some(obj) = resp.as_object_mut() {
                    obj.insert("db_writes_allowed".to_string(), json!(state.db.settings_mutations_allowed()));
                }
            }
            return settings_json_response(StatusCode::OK, resp);
        }
    }

    if state.db.is_configured() {
        if let Some(db_data) = repos::settings::fetch_settings_runtime(&state.db).await {
            return settings_json_response(
                StatusCode::OK,
                json!({
                    "source": "postgres-direct",
                    "domain": "settings",
                    "panel": "settings-runtime",
                    "measurement_status": "measured",
                    "measurement_state": "measured",
                    "locked_invariants": locked_invariants,
                    "db_writes_allowed": state.db.settings_mutations_allowed(),
                    "data": db_data
                }),
            );
        }
    }

    let mut env = state.upstream.not_measured_envelope(
        "settings",
        "/runtime/settings",
        "operator-service offline or unauthenticated",
    );
    if let Some(obj) = env.as_object_mut() {
        obj.insert("measurement_status".to_string(), json!("not-measured"));
        obj.insert("panel".to_string(), json!("settings-runtime"));
        obj.insert("locked_invariants".to_string(), locked_invariants);
    }
    settings_json_response(StatusCode::OK, env)
}

#[derive(Debug, Deserialize)]
struct RuntimePatchRequest {
    revision: Option<u64>,
    autonomy_profile: Option<String>,
    approval_expiry_min: Option<u64>,
    turn_budget_sec: Option<u64>,
    batch_concurrency: Option<u64>,
    availability_policy: Option<Value>,
    risk_acknowledged: Option<bool>,
    shadow_default: Option<bool>,
    no_zero_for_unmeasured: Option<bool>,
    silence_means_deny: Option<bool>,
}

async fn api_settings_runtime_patch(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<RuntimePatchRequest>,
) -> Response {
    // Constitutional invariants cannot be disabled.
    if req.shadow_default == Some(false)
        || req.no_zero_for_unmeasured == Some(false)
        || req.silence_means_deny == Some(false)
    {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invariant_violation",
                "message": "Locked constitutional invariants (shadow_default, no_zero_for_unmeasured, silence_means_deny) cannot be disabled"
            }),
        );
    }

    if let Some(ref profile) = req.autonomy_profile {
        if !ALLOWED_AUTONOMY_PROFILES.contains(&profile.as_str()) {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "invalid_autonomy_profile",
                    "message": "Unsupported autonomy_profile value"
                }),
            );
        }
    }

    if let Some(expiry) = req.approval_expiry_min {
        if !(5..=120).contains(&expiry) {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "invalid_approval_expiry_min",
                    "message": "approval_expiry_min must be within 5..=120"
                }),
            );
        }
    }

    if let Some(budget) = req.turn_budget_sec {
        if !(10..=300).contains(&budget) {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "invalid_turn_budget_sec",
                    "message": "turn_budget_sec must be within 10..=300"
                }),
            );
        }
    }

    if let Some(conc) = req.batch_concurrency {
        if !(1..=16).contains(&conc) {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "invalid_batch_concurrency",
                    "message": "batch_concurrency must be within 1..=16"
                }),
            );
        }
    }

    if let Some(ref policy) = req.availability_policy {
        if let Err(msg) = validate_policy_object(policy) {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "invalid_availability_policy",
                    "message": msg
                }),
            );
        }
    }

    let mut changes = Map::new();
    if let Some(profile) = &req.autonomy_profile {
        changes.insert("autonomy_profile".to_string(), json!(profile));
    }
    if let Some(expiry) = req.approval_expiry_min {
        changes.insert("approval_expiry_min".to_string(), json!(expiry));
    }
    if let Some(budget) = req.turn_budget_sec {
        changes.insert("turn_budget_sec".to_string(), json!(budget));
    }
    if let Some(conc) = req.batch_concurrency {
        changes.insert("batch_concurrency".to_string(), json!(conc));
    }
    if let Some(policy) = &req.availability_policy {
        changes.insert("availability_policy".to_string(), policy.clone());
    }

    if changes.is_empty() {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "empty_runtime_patch",
                "message": "At least one adjustable runtime policy field must be provided"
            }),
        );
    }

    let high_impact_profile = req
        .autonomy_profile
        .as_deref()
        .is_some_and(|p| p != "multi-operator-shadow" && p != "standard-shadow");
    let high_impact_expiry = req.approval_expiry_min.is_some_and(|m| m != 15);
    let high_impact = high_impact_profile || high_impact_expiry;

    if high_impact && req.risk_acknowledged != Some(true) {
        return settings_json_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            json!({
                "error": "risk_acknowledgement_required",
                "message": "High-impact runtime policy changes require explicit risk_acknowledged=true confirmation"
            }),
        );
    }

    let upstream_body = json!({
        "revision": req.revision,
        "changes": changes,
        "risk_acknowledged": req.risk_acknowledged.unwrap_or(false)
    });

    let auth = extract_auth(&headers);
    let up = state
        .upstream
        .patch_json("/runtime/settings", upstream_body.clone(), auth)
        .await;
    if up.reachable && (200..300).contains(&up.status) {
        return settings_json_response(
            StatusCode::OK,
            json!({
                "source": "operator-service",
                "domain": "settings",
                "panel": "settings-runtime",
                "measurement_status": "measured",
                "measurement_state": "measured",
                "validated": true,
                "high_impact": high_impact,
                "seven_safeguards_required": true,
                "persisted": true,
                "persisted_upstream": true,
                "data": up.payload.unwrap_or(upstream_body)
            }),
        );
    }

    if state.db.settings_mutations_allowed() {
        let idem = extract_idempotency_key(&headers, "settings-runtime-patch");
        match state
            .db
            .execute_audited_kv_mutation(
                "settings:runtime:v1",
                &upstream_body.to_string(),
                "console-v4-operator",
                "settings.runtime.patch",
                &idem,
            )
            .await
        {
            Ok(receipt) => {
                return settings_json_response(
                    StatusCode::OK,
                    json!({
                        "source": "postgres-direct",
                        "domain": "settings",
                        "panel": "settings-runtime",
                        "measurement_status": "measured",
                        "measurement_state": "measured",
                        "validated": true,
                        "high_impact": high_impact,
                        "seven_safeguards_required": true,
                        "persisted": true,
                        "persisted_upstream": false,
                        "db_receipt": receipt,
                        "data": upstream_body
                    }),
                );
            }
            Err(err_code) => {
                return settings_persistence_failure("settings-runtime", &err_code);
            }
        }
    }

    let status_label = if state.db.is_configured() {
        "measured"
    } else {
        "not-measured"
    };
    let source_label = if state.db.is_configured() {
        "postgres-direct"
    } else {
        "console-v4-rust"
    };
    settings_json_response(
        StatusCode::OK,
        json!({
            "source": source_label,
            "domain": "settings",
            "panel": "settings-runtime",
            "measurement_status": status_label,
            "measurement_state": status_label,
            "validated": true,
            "high_impact": high_impact,
            "seven_safeguards_required": true,
            "persisted": false,
            "persisted_upstream": false,
            "upstream_status": if up.reachable { Value::from(up.status) } else { Value::Null },
            "reason": if state.db.is_configured() {
                "db_writes_disabled_readonly_mode"
            } else {
                "operator-service offline, unauthenticated, or runtime PATCH route unavailable"
            },
            "normalized": upstream_body
        }),
    )
}

fn build_azure_iam_groups_payload(saved_profile: Option<Value>) -> Value {
    let digest = fdai_contracts::azure_iam_groups::azure_iam_catalog_digest_hex(
        fdai_contracts::azure_iam_groups::EMBEDDED_AZURE_IAM_CATALOG_JSON,
    );
    match fdai_contracts::azure_iam_groups::load_embedded_azure_iam_catalog() {
        Ok(catalog) => {
            let valid = fdai_domain_core::azure_iam_catalog::validate_azure_iam_catalog(&catalog);
            let default_selection = json!({
                "workload_group": catalog.defaults.default_workload_group,
                "binding_mode": catalog.defaults.binding_mode,
                "custom_role_scope": catalog.defaults.custom_role_scope,
                "dev_gateway_executor_group": catalog.defaults.dev_gateway_executor_group,
                "environment": "dev",
                "pim_required": catalog.defaults.pim_required
            });
            let active_selection = saved_profile.unwrap_or(default_selection);
            let tfvars_preview = render_azure_iam_tfvars_preview(&active_selection);
            json!({
                "catalog_id": catalog.catalog_id,
                "schema_version": catalog.schema_version,
                "catalog_digest": digest,
                "catalog_valid": valid.is_ok(),
                "defaults": catalog.defaults,
                "safety_floor": catalog.safety_floor,
                "groups": catalog.groups,
                "no_target_azure_role_agents": catalog.no_target_azure_role_agents,
                "human_admin_groups": catalog.human_admin_groups,
                "active_selection": active_selection,
                "tfvars_preview": tfvars_preview,
                "direct_infra_mutation_blocked": true,
                "execution_authority": false
            })
        }
        Err(err) => json!({
            "catalog_valid": false,
            "error": err,
            "direct_infra_mutation_blocked": true,
            "execution_authority": false
        }),
    }
}

fn render_azure_iam_tfvars_preview(sel: &Value) -> String {
    let binding_mode = sel
        .get("binding_mode")
        .and_then(Value::as_str)
        .unwrap_or("direct");
    let custom_role_scope = sel
        .get("custom_role_scope")
        .and_then(Value::as_str)
        .unwrap_or("subscription");
    let devgw_group = sel
        .get("dev_gateway_executor_group")
        .and_then(Value::as_str)
        .unwrap_or("operator");
    let workload_group = sel
        .get("workload_group")
        .and_then(Value::as_str)
        .unwrap_or("reader");
    let scope_line = if custom_role_scope == "management_group" {
        "fdai_iam_role_definition_scope = \"/providers/Microsoft.Management/managementGroups/<mg-id>\"\n"
    } else {
        "# fdai_iam_role_definition_scope omitted -> defaults to current subscription\n"
    };
    format!(
        "enable_fdai_iam_permission_groups = true\n\
         # selected workload tier: {workload_group} (PIM not required)\n\
         fdai_iam_binding_mode = \"{binding_mode}\"\n\
         dev_gateway_executor_iam_group = \"{devgw_group}\"\n\
         {scope_line}"
    )
}

async fn api_settings_telemetry_governance_get(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let policy = fdai_domain_core::telemetry_governance::load_embedded_telemetry_privacy_policy();
    let has_auth = extract_auth(&headers).is_some();
    if state.db.is_configured() && !has_auth {
        return settings_json_response(
            StatusCode::UNAUTHORIZED,
            json!({
                "error": "authentication_required",
                "direct_infra_mutation_blocked": true,
                "execution_authority": false
            }),
        );
    }

    let mut active_denials: Vec<Value> = Vec::new();
    let mut enrolled_oss: Vec<Value> = Vec::new();
    let mut recipe_candidates: Vec<Value> = Vec::new();
    let mut diagnostic_bindings_total: i64 = 0;
    let mut cached_tables_total: i64 = 0;
    let mut receipts_24h_total: i64 = 0;

    if state.db.is_configured() {
        let tenant_id = std::env::var("AZURE_TENANT_ID")
            .unwrap_or_default()
            .trim()
            .to_string();
        let tenant_lit = fdai_http_runtime::pg_adapter::pg_quote_literal(&tenant_id);
        let denials_sql = format!(
            "SELECT permission_fingerprint, scope_arm_id, target_backend, disposition, \
                    COALESCE(downgraded_mode, ''), decided_by, reason \
             FROM telemetry_permission_decision_ledger \
             WHERE LOWER(tenant_id) = LOWER({tenant_lit}) \
               AND disposition IN ('deny_permanent','deny_until_ttl','deny_with_downgrade','deny_once') \
             ORDER BY updated_at DESC LIMIT 50"
        );
        let oss_sql = format!(
            "SELECT backend_id, backend_kind, pinned_origin, display_name, default_privacy_level \
             FROM telemetry_enrolled_oss_backend \
             WHERE LOWER(tenant_id) = LOWER({tenant_lit}) AND active = TRUE \
             ORDER BY enrolled_at DESC LIMIT 32"
        );
        let cand_sql = format!(
            "SELECT candidate_id, workspace_id, table_name, autonomy_mode, privacy_level, backtest_samples \
             FROM telemetry_recipe_candidate \
             WHERE LOWER(tenant_id) = LOWER({tenant_lit}) \
             ORDER BY updated_at DESC LIMIT 32"
        );
        let counts_sql = format!(
            "SELECT \
               (SELECT COUNT(*) FROM telemetry_diagnostic_binding), \
               (SELECT COUNT(*) FROM telemetry_workspace_schema_cache WHERE expires_at > NOW()), \
               (SELECT COUNT(*) FROM telemetry_query_receipt WHERE LOWER(tenant_id) = LOWER({tenant_lit}) AND recorded_at >= NOW() - INTERVAL '24 hours')"
        );
        let (d_res, o_res, c_res, cnt_res) = tokio::join!(
            state.db.query_single_readonly(&denials_sql),
            state.db.query_single_readonly(&oss_sql),
            state.db.query_single_readonly(&cand_sql),
            state.db.query_single_readonly(&counts_sql),
        );
        if let Ok(tbl) = d_res {
            for row in &tbl.rows {
                let g = |i: usize| row.get(i).and_then(|v| v.as_deref()).unwrap_or("").to_string();
                let safe_reason = fdai_domain_core::telemetry_governance::redact_untrusted_log_payload(&g(6)).sanitized;
                active_denials.push(json!({
                    "permission_fingerprint": g(0),
                    "scope_arm_id": g(1),
                    "target_backend": g(2),
                    "disposition": g(3),
                    "downgraded_mode": g(4),
                    "decided_by": g(5),
                    "reason": safe_reason,
                }));
            }
        }
        if let Ok(tbl) = o_res {
            for row in &tbl.rows {
                let g = |i: usize| row.get(i).and_then(|v| v.as_deref()).unwrap_or("").to_string();
                enrolled_oss.push(json!({
                    "backend_id": g(0),
                    "backend_kind": g(1),
                    "pinned_origin": g(2),
                    "display_name": g(3),
                    "default_privacy_level": g(4),
                }));
            }
        }
        if let Ok(tbl) = c_res {
            for row in &tbl.rows {
                let g = |i: usize| row.get(i).and_then(|v| v.as_deref()).unwrap_or("").to_string();
                recipe_candidates.push(json!({
                    "candidate_id": g(0),
                    "workspace_id": g(1),
                    "table_name": g(2),
                    "autonomy_mode": g(3),
                    "privacy_level": g(4),
                    "backtest_samples": g(5).parse::<u32>().unwrap_or(0),
                }));
            }
        }
        if let Ok(tbl) = cnt_res {
            if let Some(row) = tbl.rows.first() {
                diagnostic_bindings_total = row.first().and_then(|v| v.as_deref()).and_then(|s| s.parse().ok()).unwrap_or(0);
                cached_tables_total = row.get(1).and_then(|v| v.as_deref()).and_then(|s| s.parse().ok()).unwrap_or(0);
                receipts_24h_total = row.get(2).and_then(|v| v.as_deref()).and_then(|s| s.parse().ok()).unwrap_or(0);
            }
        }
    }

    settings_json_response(
        StatusCode::OK,
        json!({
            "source": "embedded-policy-and-live-db",
            "domain": "settings",
            "panel": "settings-iam",
            "direct_infra_mutation_blocked": true,
            "execution_authority": false,
            "privacy_policy": {
                "policy_id": policy.policy_id,
                "policy_revision": policy.policy_revision,
                "default_unknown_source_level": "L3",
                "denied_tables": policy.denied_tables.iter().collect::<Vec<_>>(),
                "l1_approved_tables": policy.l1_approved_table_columns.keys().collect::<Vec<_>>(),
                "l2_approved_dimensions": policy.l2_approved_dimensions.iter().collect::<Vec<_>>(),
            },
            "coverage": {
                "diagnostic_bindings_total": diagnostic_bindings_total,
                "cached_schema_tables_total": cached_tables_total,
                "receipts_24h_total": receipts_24h_total,
            },
            "active_permission_denials": active_denials,
            "enrolled_oss_backends": enrolled_oss,
            "recipe_candidates": recipe_candidates,
        }),
    )
}

async fn api_settings_iam_azure_groups_get(State(state): State<AppState>) -> Response {
    let saved_profile = if state.db.is_configured() {
        repos::settings::fetch_kv_exact(&state.db, "settings:iam:azure-groups:v1")
            .await
            .ok()
            .flatten()
            .map(|(v, _)| v)
    } else {
        None
    };
    let payload = build_azure_iam_groups_payload(saved_profile);
    settings_json_response(
        StatusCode::OK,
        json!({
            "source": "embedded-catalog",
            "domain": "settings",
            "panel": "settings-iam",
            "measurement_status": "measured",
            "measurement_state": "measured",
            "db_writes_allowed": state.db.settings_mutations_allowed(),
            "azure_iam_groups": payload
        }),
    )
}

#[derive(Debug, Deserialize)]
struct AzureIamGroupsPatchRequest {
    workload_group: String,
    binding_mode: String,
    custom_role_scope: String,
    dev_gateway_executor_group: String,
    environment: Option<String>,
}

async fn api_settings_iam_azure_groups_patch(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<AzureIamGroupsPatchRequest>,
) -> Response {
    let workload_group = req.workload_group.trim().to_ascii_lowercase();
    let binding_mode = req.binding_mode.trim().to_ascii_lowercase();
    let custom_role_scope = req.custom_role_scope.trim().to_ascii_lowercase();
    let devgw_group = req.dev_gateway_executor_group.trim().to_ascii_lowercase();
    let env_name = req
        .environment
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("dev")
        .to_ascii_lowercase();

    if !matches!(env_name.as_str(), "dev" | "staging" | "production") {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_environment",
                "message": "environment must be dev, staging, or production"
            }),
        );
    }

    let Ok(catalog) = fdai_contracts::azure_iam_groups::load_embedded_azure_iam_catalog() else {
        return settings_json_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({
                "error": "catalog_unavailable",
                "message": "Canonical Azure IAM permission groups catalog could not be loaded"
            }),
        );
    };

    let selection = fdai_contracts::azure_iam_groups::AzureIamProfileSelection {
        workload_group: workload_group.clone(),
        binding_mode: binding_mode.clone(),
        custom_role_scope: custom_role_scope.clone(),
        dev_gateway_executor_group: devgw_group.clone(),
        pim_required: false,
    };

    if let Err(reason) = fdai_domain_core::azure_iam_catalog::validate_profile_selection(
        &catalog, &selection, &env_name,
    ) {
        return settings_json_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            json!({
                "error": "invalid_azure_iam_profile",
                "message": reason,
                "validated": false,
                "persisted": false,
                "direct_infra_mutation_blocked": true
            }),
        );
    }

    let draft = json!({
        "workload_group": workload_group,
        "binding_mode": binding_mode,
        "custom_role_scope": custom_role_scope,
        "dev_gateway_executor_group": devgw_group,
        "environment": env_name,
        "pim_required": false,
        "authority": "draft_only",
        "execution_authority": false,
        "direct_infra_mutation_blocked": true
    });
    let tfvars_preview = render_azure_iam_tfvars_preview(&draft);

    if state.db.settings_mutations_allowed() {
        let idem = extract_idempotency_key(&headers, "settings-iam-azure-groups");
        match state
            .db
            .execute_audited_kv_mutation(
                "settings:iam:azure-groups:v1",
                &draft.to_string(),
                "console-v4-operator",
                "settings.iam.azure_groups.draft",
                &idem,
            )
            .await
        {
            Ok(receipt) => {
                return settings_json_response(
                    StatusCode::OK,
                    json!({
                        "source": "postgres-direct",
                        "domain": "settings",
                        "panel": "settings-iam",
                        "validated": true,
                        "persisted": true,
                        "direct_infra_mutation_blocked": true,
                        "execution_authority": false,
                        "active_selection": draft,
                        "tfvars_preview": tfvars_preview,
                        "receipt": receipt
                    }),
                )
            }
            Err(error) => return settings_persistence_failure("settings-iam", &error),
        }
    }

    settings_json_response(
        StatusCode::OK,
        json!({
            "source": "local-validator",
            "domain": "settings",
            "panel": "settings-iam",
            "validated": true,
            "persisted": false,
            "direct_infra_mutation_blocked": true,
            "execution_authority": false,
            "active_selection": draft,
            "tfvars_preview": tfvars_preview,
            "reason": "PostgreSQL mutations disabled or offline; validated draft only (zero direct Azure mutation)."
        }),
    )
}

async fn api_settings_iam(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let auth = extract_auth(&headers);
    let (iam_up, self_up) = tokio::join!(
        state.upstream.get_json("/iam", auth),
        state.upstream.get_json("/iam/self", auth),
    );
    let saved_azure_profile = if state.db.is_configured() {
        repos::settings::fetch_kv_exact(&state.db, "settings:iam:azure-groups:v1")
            .await
            .ok()
            .flatten()
            .map(|(v, _)| v)
    } else {
        None
    };
    let azure_iam_groups = build_azure_iam_groups_payload(saved_azure_profile);
    let invariants = json!({
        "approver_ne_executor": true,
        "self_approval_blocked": true,
        "min_review_reason_chars": 20,
        "direct_infra_mutation_blocked": true,
        "pim_required": false
    });
    if iam_up.reachable && iam_up.status == 200 {
        let mut data = json!({
            "iam": iam_up.payload.unwrap_or(Value::Null),
            "self": if self_up.reachable && self_up.status == 200 { self_up.payload.unwrap_or(Value::Null) } else { Value::Null }
        });
        let mut db_enriched = false;
        if state.db.is_configured() {
            if let Some(db_data) = repos::settings::fetch_settings_iam(&state.db).await {
                db_enriched = enrich_json_value(&mut data, &db_data);
            }
        }
        let mut resp = json!({
            "source": if db_enriched { "operator-service+postgres" } else { "operator-service" },
            "domain": "settings",
            "panel": "settings-iam",
            "measurement_status": "measured",
            "measurement_state": "measured",
            "invariants": invariants,
            "azure_iam_groups": azure_iam_groups,
            "data": data
        });
        if state.db.is_configured() {
            if let Some(obj) = resp.as_object_mut() {
                obj.insert("db_writes_allowed".to_string(), json!(state.db.settings_mutations_allowed()));
            }
        }
        return settings_json_response(StatusCode::OK, resp);
    }

    if state.db.is_configured() {
        if let Some(db_data) = repos::settings::fetch_settings_iam(&state.db).await {
            return settings_json_response(
                StatusCode::OK,
                json!({
                    "source": "postgres-direct",
                    "domain": "settings",
                    "panel": "settings-iam",
                    "measurement_status": "measured",
                    "measurement_state": "measured",
                    "invariants": invariants,
                    "azure_iam_groups": azure_iam_groups,
                    "db_writes_allowed": state.db.settings_mutations_allowed(),
                    "data": db_data
                }),
            );
        }
    }

    let mut env = state.upstream.not_measured_envelope(
        "settings",
        "/iam",
        "operator-service offline or unauthenticated",
    );
    if let Some(obj) = env.as_object_mut() {
        obj.insert("measurement_status".to_string(), json!("not-measured"));
        obj.insert("panel".to_string(), json!("settings-iam"));
        obj.insert("invariants".to_string(), invariants);
        obj.insert("azure_iam_groups".to_string(), azure_iam_groups);
    }
    settings_json_response(StatusCode::OK, env)
}

#[derive(Debug, Deserialize)]
struct IamDecisionRequest {
    request_id: String,
    decision: String,
    reason: String,
    actor_subject_id: Option<String>,
    requester_subject_id: Option<String>,
    target_subject_id: Option<String>,
    self_owned: Option<bool>,
}

async fn api_settings_iam_decision(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<IamDecisionRequest>,
) -> Response {
    let req_id = req.request_id.trim();
    if req_id.is_empty() || req_id.len() > MAX_ID_LEN || has_control_chars(req_id) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_request_id",
                "message": "request_id is required and must not contain control characters"
            }),
        );
    }
    if req.decision != "approve" && req.decision != "reject" {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_decision",
                "message": "decision must be 'approve' or 'reject'"
            }),
        );
    }

    let auth = extract_auth(&headers);
    let self_up = state.upstream.get_json("/iam/self", auth).await;
    let verified_actor = self_up
        .payload
        .as_ref()
        .and_then(|p| p.pointer("/principal/subject_id"))
        .and_then(Value::as_str)
        .map(str::to_string);

    let effective_actor = verified_actor
        .as_deref()
        .or(req.actor_subject_id.as_deref())
        .map(str::trim)
        .unwrap_or("");
    let requester = req
        .requester_subject_id
        .as_deref()
        .map(str::trim)
        .unwrap_or("");
    let target = req
        .target_subject_id
        .as_deref()
        .map(str::trim)
        .unwrap_or("");

    if has_control_chars(effective_actor)
        || has_control_chars(requester)
        || has_control_chars(target)
        || effective_actor.len() > MAX_ID_LEN
        || requester.len() > MAX_ID_LEN
        || target.len() > MAX_ID_LEN
    {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_subject_id",
                "message": "Subject identifiers must not contain control characters or exceed 128 chars"
            }),
        );
    }

    let is_self_action = req.self_owned == Some(true)
        || (!effective_actor.is_empty()
            && ((!requester.is_empty() && effective_actor.eq_ignore_ascii_case(requester))
                || (!target.is_empty() && effective_actor.eq_ignore_ascii_case(target))));

    if is_self_action {
        return settings_json_response(
            StatusCode::FORBIDDEN,
            json!({
                "error": "self_approval_blocked",
                "message": "Approver, requester, and target identities must be distinct; self-approval is strictly prohibited",
                "invariants": {
                    "approver_ne_executor": true,
                    "self_approval_blocked": true
                }
            }),
        );
    }

    // Fail-closed: both actor and requester identities must be known so self-approval cannot be bypassed.
    if effective_actor.is_empty() {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "actor_subject_id_required",
                "message": "actor_subject_id (or authenticated /iam/self principal) is required to enforce approver != requester separation"
            }),
        );
    }
    if requester.is_empty() {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "requester_subject_id_required",
                "message": "requester_subject_id is required to enforce approver != requester separation"
            }),
        );
    }

    let trimmed_reason = req.reason.trim();
    if has_control_chars(trimmed_reason) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_reason_characters",
                "message": "Review reason must not contain control characters"
            }),
        );
    }
    let reason_len = trimmed_reason.chars().count();
    if !(20..=MAX_REASON_LEN).contains(&reason_len) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "reason_too_short",
                "message": "Review reason must be between 20 and 1000 characters",
                "min_chars": 20,
                "max_chars": MAX_REASON_LEN,
                "actual_chars": reason_len
            }),
        );
    }

    let decision_record = json!({
        "request_id": req_id,
        "decision": req.decision,
        "reason": trimmed_reason,
        "actor_subject_id": effective_actor,
        "requester_subject_id": requester,
        "target_subject_id": target,
        "authority": "proposal_only",
        "execution_authority": false,
        "self_approval_blocked": true
    });

    let upstream_ok = self_up.reachable && self_up.status == 200;

    if state.db.settings_mutations_allowed() {
        let key_seg = sanitize_kv_segment(req_id);
        let kv_key = format!("settings:iam:decision:{key_seg}");
        let idem = extract_idempotency_key(&headers, "settings-iam-decision");
        let actor_label = if effective_actor.is_empty() {
            "console-v4-operator"
        } else {
            effective_actor
        };
        match state
            .db
            .execute_audited_kv_mutation(
                &kv_key,
                &decision_record.to_string(),
                actor_label,
                "settings.iam.decision",
                &idem,
            )
            .await
        {
            Ok(receipt) => {
                return settings_json_response(
                    StatusCode::OK,
                    json!({
                        "source": if upstream_ok { "operator-service+postgres" } else { "postgres-direct" },
                        "domain": "settings",
                        "panel": "settings-iam",
                        "measurement_status": "measured",
                        "measurement_state": "measured",
                        "request_id": req_id,
                        "decision": req.decision,
                        "authority": "proposal_only",
                        "execution_authority": false,
                        "self_approval_blocked": true,
                        "provider_mutation_required": true,
                        "persisted": true,
                        "db_receipt": receipt
                    }),
                )
            }
            Err(error) => return settings_persistence_failure("settings-iam", &error),
        }
    }

    let status_label = if upstream_ok || state.db.is_configured() {
        "measured"
    } else {
        "not-measured"
    };
    let source_label = if upstream_ok {
        "operator-service"
    } else if state.db.is_configured() {
        "postgres-direct"
    } else {
        "console-v4-rust"
    };
    settings_json_response(
        StatusCode::OK,
        json!({
            "source": source_label,
            "domain": "settings",
            "panel": "settings-iam",
            "measurement_status": status_label,
            "measurement_state": status_label,
            "request_id": req_id,
            "decision": req.decision,
            "authority": "proposal_only",
            "execution_authority": false,
            "self_approval_blocked": true,
            "provider_mutation_required": true,
            "persisted": false
        }),
    )
}

const ASSIGNABLE_IAM_ROLES: [&str; 4] = ["Reader", "Contributor", "Approver", "Owner"];
const PANTHEON_AGENT_NAMES: [&str; 15] = [
    "Odin", "Thor", "Forseti", "Huginn", "Heimdall", "Var", "Vidar", "Bragi", "Saga", "Mimir",
    "Norns", "Muninn", "Njord", "Freyr", "Loki",
];

fn normalize_assignable_role(raw: &str) -> Option<&'static str> {
    let trimmed = raw.trim();
    ASSIGNABLE_IAM_ROLES
        .iter()
        .copied()
        .find(|r| r.eq_ignore_ascii_case(trimmed))
}

fn normalize_pantheon_agent(raw: &str) -> Option<&'static str> {
    let trimmed = raw.trim();
    PANTHEON_AGENT_NAMES
        .iter()
        .copied()
        .find(|a| a.eq_ignore_ascii_case(trimmed))
}

#[derive(Debug, Deserialize)]
struct IamUserAssignRequest {
    subject_id: String,
    display_name: Option<String>,
    principal_kind: Option<String>,
    role: String,
    scope: Option<String>,
    justification: String,
    actor_subject_id: Option<String>,
}

async fn api_settings_iam_user_assign(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<IamUserAssignRequest>,
) -> Response {
    let subject_id = req.subject_id.trim();
    if subject_id.is_empty()
        || subject_id.len() > MAX_ID_LEN
        || has_control_chars(subject_id)
        || subject_id.chars().any(char::is_whitespace)
    {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_subject_id",
                "message": "사용자 또는 그룹 식별자(이메일·오브젝트 ID)를 올바르게 입력하세요."
            }),
        );
    }
    if req.role.trim().eq_ignore_ascii_case("breakglass")
        || req.role.trim().eq_ignore_ascii_case("break-glass")
    {
        return settings_json_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            json!({
                "error": "break_glass_assignment_forbidden",
                "message": "비상 계정(Break-Glass) 역할은 콘솔에서 할당할 수 없습니다."
            }),
        );
    }
    let Some(role) = normalize_assignable_role(&req.role) else {
        return settings_json_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            json!({
                "error": "invalid_iam_role",
                "message": "역할은 Reader, Contributor, Approver, Owner 중 하나여야 합니다."
            }),
        );
    };
    let kind = match req
        .principal_kind
        .as_deref()
        .unwrap_or("user")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "user" | "person" => "user",
        "group" => "group",
        _ => {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "invalid_principal_kind",
                    "message": "주체 유형은 'user' 또는 'group'이어야 합니다."
                }),
            );
        }
    };
    let display_name = req
        .display_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(subject_id);
    if display_name.len() > MAX_ID_LEN || has_control_chars(display_name) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_display_name",
                "message": "표시 이름에 제어 문자가 포함되거나 길이를 초과했습니다."
            }),
        );
    }
    let scope = req
        .scope
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("subscription");
    if scope.len() > MAX_ID_LEN
        || has_control_chars(scope)
        || scope.contains("..")
        || scope.chars().any(char::is_whitespace)
    {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_scope",
                "message": "대상 범위 값이 올바르지 않습니다."
            }),
        );
    }
    let justification = req.justification.trim();
    if has_control_chars(justification) || justification.chars().count() < 10 {
        return settings_json_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            json!({
                "error": "justification_too_short",
                "message": "역할 할당 사유는 최소 10자 이상 입력해야 합니다."
            }),
        );
    }
    if justification.chars().count() > 500 {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "justification_too_long",
                "message": "역할 할당 사유는 500자를 초과할 수 없습니다."
            }),
        );
    }

    let auth = extract_auth(&headers);
    let self_up = state.upstream.get_json("/iam/self", auth).await;
    let verified_actor = self_up
        .payload
        .as_ref()
        .and_then(|p| p.pointer("/principal/subject_id"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let effective_actor = verified_actor
        .as_deref()
        .or(req.actor_subject_id.as_deref())
        .map(str::trim)
        .unwrap_or("");
    if !effective_actor.is_empty()
        && effective_actor.eq_ignore_ascii_case(subject_id)
        && role == "Owner"
    {
        return settings_json_response(
            StatusCode::FORBIDDEN,
            json!({
                "error": "self_escalation_blocked",
                "message": "본인 계정에 소유자(Owner) 역할을 직접 부여할 수 없습니다. 권한 요청을 제출해 다른 소유자의 승인을 받으세요."
            }),
        );
    }

    let assigned_by = if effective_actor.is_empty() {
        "console-v4-operator"
    } else {
        effective_actor
    };
    let record = json!({
        "subject_id": subject_id,
        "display_name": display_name,
        "principal_kind": kind,
        "role": role,
        "scope": scope,
        "justification": justification,
        "assigned_by": assigned_by,
        "authority": "console_iam_assignment",
        "execution_authority": false,
        "direct_infra_mutation_blocked": true
    });

    if state.db.settings_mutations_allowed() {
        let key_seg = sanitize_kv_segment(subject_id);
        let kv_key = format!("settings:iam:user:{key_seg}");
        let idem = extract_idempotency_key(&headers, "settings-iam-user-assign");
        match state
            .db
            .execute_audited_kv_mutation(
                &kv_key,
                &record.to_string(),
                assigned_by,
                "settings.iam.user_assign",
                &idem,
            )
            .await
        {
            Ok(receipt) => {
                return settings_json_response(
                    StatusCode::OK,
                    json!({
                        "source": "postgres-direct",
                        "domain": "settings",
                        "panel": "settings-iam",
                        "measurement_status": "measured",
                        "validated": true,
                        "persisted": true,
                        "user": record,
                        "db_receipt": receipt
                    }),
                )
            }
            Err(error) => return settings_persistence_failure("settings-iam", &error),
        }
    }

    settings_json_response(
        StatusCode::OK,
        json!({
            "source": if state.db.is_configured() { "postgres-direct" } else { "console-v4-rust" },
            "domain": "settings",
            "panel": "settings-iam",
            "measurement_status": if state.db.is_configured() { "measured" } else { "not-measured" },
            "validated": true,
            "persisted": false,
            "db_writes_allowed": state.db.settings_mutations_allowed(),
            "user": record
        }),
    )
}

#[derive(Debug, Deserialize)]
struct IamAccessRequestCreate {
    requester_subject_id: String,
    target_subject_id: Option<String>,
    requested_role: String,
    scope: Option<String>,
    reason: String,
}

async fn api_settings_iam_request_create(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<IamAccessRequestCreate>,
) -> Response {
    let requester = req.requester_subject_id.trim();
    if requester.is_empty() || requester.len() > MAX_ID_LEN || has_control_chars(requester) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_requester_subject_id",
                "message": "요청자 식별자(이메일 또는 계정 ID)를 입력하세요."
            }),
        );
    }
    let target = req
        .target_subject_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(requester);
    if target.len() > MAX_ID_LEN || has_control_chars(target) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_target_subject_id",
                "message": "대상 주체 식별자가 올바르지 않습니다."
            }),
        );
    }
    if req.requested_role.trim().eq_ignore_ascii_case("breakglass")
        || req
            .requested_role
            .trim()
            .eq_ignore_ascii_case("break-glass")
    {
        return settings_json_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            json!({
                "error": "break_glass_request_forbidden",
                "message": "비상 계정(Break-Glass) 역할은 콘솔 권한 요청 대상이 아닙니다."
            }),
        );
    }
    let Some(requested_role) = normalize_assignable_role(&req.requested_role) else {
        return settings_json_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            json!({
                "error": "invalid_iam_role",
                "message": "요청 역할은 Reader, Contributor, Approver, Owner 중 하나여야 합니다."
            }),
        );
    };
    let scope = req
        .scope
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("subscription");
    if scope.len() > MAX_ID_LEN
        || has_control_chars(scope)
        || scope.contains("..")
        || scope.chars().any(char::is_whitespace)
    {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_scope",
                "message": "대상 범위 값이 올바르지 않습니다."
            }),
        );
    }
    let reason = req.reason.trim();
    if has_control_chars(reason) || reason.chars().count() < 20 {
        return settings_json_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            json!({
                "error": "review_reason_too_short",
                "message": "권한 요청 사유는 최소 20자 이상 구체적으로 작성해야 합니다."
            }),
        );
    }
    if reason.chars().count() > 500 {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "review_reason_too_long",
                "message": "권한 요청 사유는 500자를 초과할 수 없습니다."
            }),
        );
    }

    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let request_id = format!("req-iam-{}", now_ms % 100_000_000);
    let record = json!({
        "request_id": request_id,
        "requester_subject_id": requester,
        "target_subject_id": target,
        "requested_role": requested_role,
        "scope": scope,
        "reason": reason,
        "status": "pending",
        "self_approval_blocked": true,
        "execution_authority": false
    });

    if state.db.settings_mutations_allowed() {
        let key_seg = sanitize_kv_segment(&request_id);
        let kv_key = format!("settings:iam:request:{key_seg}");
        let idem = extract_idempotency_key(&headers, "settings-iam-request-create");
        match state
            .db
            .execute_audited_kv_mutation(
                &kv_key,
                &record.to_string(),
                requester,
                "settings.iam.request_create",
                &idem,
            )
            .await
        {
            Ok(receipt) => {
                return settings_json_response(
                    StatusCode::OK,
                    json!({
                        "source": "postgres-direct",
                        "domain": "settings",
                        "panel": "settings-iam",
                        "measurement_status": "measured",
                        "validated": true,
                        "persisted": true,
                        "request": record,
                        "db_receipt": receipt
                    }),
                )
            }
            Err(error) => return settings_persistence_failure("settings-iam", &error),
        }
    }

    settings_json_response(
        StatusCode::OK,
        json!({
            "source": if state.db.is_configured() { "postgres-direct" } else { "console-v4-rust" },
            "domain": "settings",
            "panel": "settings-iam",
            "measurement_status": if state.db.is_configured() { "measured" } else { "not-measured" },
            "validated": true,
            "persisted": false,
            "db_writes_allowed": state.db.settings_mutations_allowed(),
            "request": record
        }),
    )
}

#[derive(Debug, Deserialize)]
struct IamAssignmentUpsertRequest {
    agent: String,
    duty: String,
    assignee_id: String,
    assignee_name: Option<String>,
    role: Option<String>,
    justification: String,
    actor_subject_id: Option<String>,
}

async fn api_settings_iam_assignment_upsert(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<IamAssignmentUpsertRequest>,
) -> Response {
    let Some(agent) = normalize_pantheon_agent(&req.agent) else {
        return settings_json_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            json!({
                "error": "invalid_pantheon_agent",
                "message": "15개 공식 판테온 에이전트 중 하나를 선택해야 합니다."
            }),
        );
    };
    let duty = match req.duty.trim().to_ascii_lowercase().as_str() {
        "primary" => "primary",
        "backup" => "backup",
        "escalation" => "escalation",
        _ => {
            return settings_json_response(
                StatusCode::UNPROCESSABLE_ENTITY,
                json!({
                    "error": "invalid_assignment_duty",
                    "message": "담당 직무는 primary(주 담당), backup(예비), escalation(에스컬레이션) 중 하나여야 합니다."
                }),
            );
        }
    };
    let assignee_id = req.assignee_id.trim();
    if assignee_id.is_empty() || assignee_id.len() > MAX_ID_LEN || has_control_chars(assignee_id) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_assignee_id",
                "message": "담당자 식별자(이메일 또는 계정 ID)를 입력하세요."
            }),
        );
    }
    let assignee_name = req
        .assignee_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(assignee_id);
    if assignee_name.len() > MAX_ID_LEN || has_control_chars(assignee_name) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_assignee_name",
                "message": "담당자 표시 이름이 올바르지 않습니다."
            }),
        );
    }
    let role = match req.role.as_deref() {
        Some(raw) if !raw.trim().is_empty() => match normalize_assignable_role(raw) {
            Some(r) => r,
            None => {
                return settings_json_response(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    json!({
                        "error": "invalid_iam_role",
                        "message": "역할은 Reader, Contributor, Approver, Owner 중 하나여야 합니다."
                    }),
                );
            }
        },
        _ => "Approver",
    };
    let justification = req.justification.trim();
    if has_control_chars(justification) || justification.chars().count() < 10 {
        return settings_json_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            json!({
                "error": "justification_too_short",
                "message": "담당자 배정 사유는 최소 10자 이상 입력해야 합니다."
            }),
        );
    }

    let actor_label = req
        .actor_subject_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !has_control_chars(s))
        .unwrap_or("console-v4-operator");

    let record = json!({
        "agent": agent,
        "duty": duty,
        "assignee_id": assignee_id,
        "assignee_name": assignee_name,
        "role": role,
        "justification": justification,
        "assigned_by": actor_label,
        "authority": "stewardship_assignment_only",
        "execution_authority": false
    });

    if state.db.settings_mutations_allowed() {
        let kv_key = format!(
            "settings:iam:assignment:{}:{}",
            agent.to_ascii_lowercase(),
            duty
        );
        let idem = extract_idempotency_key(&headers, "settings-iam-assignment");
        match state
            .db
            .execute_audited_kv_mutation(
                &kv_key,
                &record.to_string(),
                actor_label,
                "settings.iam.assignment_upsert",
                &idem,
            )
            .await
        {
            Ok(receipt) => {
                return settings_json_response(
                    StatusCode::OK,
                    json!({
                        "source": "postgres-direct",
                        "domain": "settings",
                        "panel": "settings-iam",
                        "measurement_status": "measured",
                        "validated": true,
                        "persisted": true,
                        "assignment": record,
                        "db_receipt": receipt
                    }),
                )
            }
            Err(error) => return settings_persistence_failure("settings-iam", &error),
        }
    }

    settings_json_response(
        StatusCode::OK,
        json!({
            "source": if state.db.is_configured() { "postgres-direct" } else { "console-v4-rust" },
            "domain": "settings",
            "panel": "settings-iam",
            "measurement_status": if state.db.is_configured() { "measured" } else { "not-measured" },
            "validated": true,
            "persisted": false,
            "db_writes_allowed": state.db.settings_mutations_allowed(),
            "assignment": record
        }),
    )
}

async fn api_settings_integrations_get(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let auth = extract_auth(&headers);
    let (rt_up, inbox_up) = tokio::join!(
        state.upstream.get_json("/runtime/settings", auth),
        state.upstream.get_json("/notifications/inbox", auth),
    );
    let email_preview = json!({
        "scripts_blocked": true,
        "boundary": "notification_only",
        "execution_authority": false,
        "measurement_status": "not-measured",
        "subject": Value::Null,
        "text": Value::Null
    });
    let base_channels_boundary = json!({
        "a1_approval": {
            "channel": "microsoft-teams-bidirectional",
            "boundary": "a1_approval_callback",
            "configured": false,
            "status": "not-measured",
            "secrets_exposed": false
        },
        "a2_a4_notifications": []
    });

    if rt_up.reachable && rt_up.status == 200 {
        let mut data = json!({
            "runtime_settings": rt_up.payload.unwrap_or(Value::Null),
            "notifications_inbox": if inbox_up.reachable && inbox_up.status == 200 { inbox_up.payload.unwrap_or(Value::Null) } else { Value::Null }
        });
        let mut channels_boundary = base_channels_boundary.clone();
        let mut resolved_email_preview = email_preview.clone();
        let mut db_enriched = false;
        if state.db.is_configured() {
            if let Some(db_data) = repos::settings::fetch_settings_integrations(&state.db).await {
                let primary_configured = db_data
                    .pointer("/channel_links/primary_transport_configured")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let configured_webhooks = db_data
                    .get("configured_webhooks")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                channels_boundary = json!({
                    "a1_approval": {
                        "channel": "microsoft-teams-bidirectional",
                        "boundary": "a1_approval_callback",
                        "configured": primary_configured,
                        "status": "not-measured",
                        "secrets_exposed": false
                    },
                    "a2_a4_notifications": configured_webhooks
                });
                if let Some(lp) = db_data.get("live_preview") {
                    if lp.get("subject").and_then(Value::as_str).is_some() {
                        resolved_email_preview = json!({
                            "scripts_blocked": true,
                            "boundary": "notification_only",
                            "execution_authority": false,
                            "measurement_status": "measured",
                            "subject": lp.get("subject").cloned().unwrap_or(Value::Null),
                            "scope": lp.get("scope").cloned().unwrap_or(Value::Null),
                            "evidence": lp.get("evidence").cloned().unwrap_or(Value::Null),
                            "text": lp.get("text").cloned().unwrap_or(Value::Null)
                        });
                    }
                }
                db_enriched = enrich_json_value(&mut data, &db_data);
            }
        }
        let mut resp = json!({
            "source": if db_enriched { "operator-service+postgres" } else { "operator-service" },
            "domain": "settings",
            "panel": "settings-integrations",
            "measurement_status": "measured",
            "measurement_state": "measured",
            "secrets_exposed": false,
            "channels_boundary": channels_boundary,
            "email_preview": resolved_email_preview,
            "data": data
        });
        if state.db.is_configured() {
            if let Some(obj) = resp.as_object_mut() {
                obj.insert("db_writes_allowed".to_string(), json!(state.db.settings_mutations_allowed()));
            }
        }
        return settings_json_response(StatusCode::OK, resp);
    }

    if state.db.is_configured() {
        if let Some(db_data) = repos::settings::fetch_settings_integrations(&state.db).await {
            let primary_configured = db_data
                .pointer("/channel_links/primary_transport_configured")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let configured_webhooks = db_data
                .get("configured_webhooks")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let db_channels_boundary = json!({
                "a1_approval": {
                    "channel": "microsoft-teams-bidirectional",
                    "boundary": "a1_approval_callback",
                    "configured": primary_configured,
                    "status": "not-measured",
                    "secrets_exposed": false
                },
                "a2_a4_notifications": configured_webhooks
            });
            let db_email_preview = match db_data.get("live_preview") {
                Some(lp) if lp.get("subject").and_then(Value::as_str).is_some() => json!({
                    "scripts_blocked": true,
                    "boundary": "notification_only",
                    "execution_authority": false,
                    "measurement_status": "measured",
                    "subject": lp.get("subject").cloned().unwrap_or(Value::Null),
                    "scope": lp.get("scope").cloned().unwrap_or(Value::Null),
                    "evidence": lp.get("evidence").cloned().unwrap_or(Value::Null),
                    "text": lp.get("text").cloned().unwrap_or(Value::Null)
                }),
                _ => email_preview.clone(),
            };
            return settings_json_response(
                StatusCode::OK,
                json!({
                    "source": "postgres-direct",
                    "domain": "settings",
                    "panel": "settings-integrations",
                    "measurement_status": "measured",
                    "measurement_state": "measured",
                    "secrets_exposed": false,
                    "channels_boundary": db_channels_boundary,
                    "email_preview": db_email_preview,
                    "db_writes_allowed": state.db.settings_mutations_allowed(),
                    "data": db_data
                }),
            );
        }
    }

    let mut env = state.upstream.not_measured_envelope(
        "settings",
        "/runtime/settings",
        "operator-service offline or unauthenticated",
    );
    if let Some(obj) = env.as_object_mut() {
        obj.insert("measurement_status".to_string(), json!("not-measured"));
        obj.insert("panel".to_string(), json!("settings-integrations"));
        obj.insert("secrets_exposed".to_string(), json!(false));
        obj.insert("channels_boundary".to_string(), base_channels_boundary);
        obj.insert("email_preview".to_string(), email_preview);
    }
    settings_json_response(StatusCode::OK, env)
}

#[derive(Debug, Deserialize)]
struct IntegrationsPatchRequest {
    email_mode: Option<String>,
    custom_email: Option<String>,
    ocr_provider: Option<String>,
}

async fn api_settings_integrations_patch(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<IntegrationsPatchRequest>,
) -> Response {
    let email_mode = req.email_mode.as_deref().map(str::trim);
    let ocr_provider = req.ocr_provider.as_deref().map(str::trim);
    if email_mode.is_none() && ocr_provider.is_none() && req.custom_email.is_none() {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "empty_integrations_patch",
                "message": "At least one non-secret integration preference must be provided"
            }),
        );
    }
    if let Some(mode) = email_mode {
        if mode != "login" && mode != "custom" {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "invalid_email_mode",
                    "message": "email_mode must be 'login' or 'custom'"
                }),
            );
        }
        if mode == "custom" {
            let email = req.custom_email.as_deref().map(str::trim).unwrap_or("");
            if !is_valid_email_addr(email) {
                return settings_json_response(
                    StatusCode::BAD_REQUEST,
                    json!({
                        "error": "invalid_custom_email",
                        "message": "custom_email must be a valid email address when email_mode is 'custom'"
                    }),
                );
            }
        }
    }
    let normalized_ocr = if let Some(ocr) = ocr_provider {
        match ocr {
            "local_rust" | "local_python" => Some("local_rust"),
            "azure_doc_intel" | "azure_document_intelligence" => Some("azure_doc_intel"),
            _ => {
                return settings_json_response(
                    StatusCode::BAD_REQUEST,
                    json!({
                        "error": "invalid_ocr_provider",
                        "message": "ocr_provider must be 'local_rust' or 'azure_doc_intel'"
                    }),
                );
            }
        }
    } else {
        None
    };

    let normalized = json!({
        "email_mode": email_mode.unwrap_or("login"),
        "custom_email": if email_mode == Some("custom") {
            req.custom_email.as_deref().map(str::trim)
        } else {
            None
        },
        "ocr_provider": normalized_ocr.unwrap_or("local_rust"),
        "secrets_exposed": false,
        "execution_authority": false
    });

    if state.db.settings_mutations_allowed() {
        let idem = extract_idempotency_key(&headers, "settings-integrations-patch");
        match state
            .db
            .execute_audited_kv_mutation(
                "settings:integrations:v1",
                &normalized.to_string(),
                "console-v4-operator",
                "settings.integrations.patch",
                &idem,
            )
            .await
        {
            Ok(receipt) => {
                return settings_json_response(
                    StatusCode::OK,
                    json!({
                        "source": "postgres-direct",
                        "domain": "settings",
                        "panel": "settings-integrations",
                        "measurement_status": "measured",
                        "measurement_state": "measured",
                        "validated": true,
                        "persisted": true,
                        "secrets_exposed": false,
                        "db_receipt": receipt,
                        "data": normalized
                    }),
                );
            }
            Err(err_code) => {
                return settings_persistence_failure("settings-integrations", &err_code);
            }
        }
    }

    let status_label = if state.db.is_configured() {
        "measured"
    } else {
        "not-measured"
    };
    settings_json_response(
        StatusCode::OK,
        json!({
            "source": if state.db.is_configured() { "postgres-direct" } else { "console-v4-rust" },
            "domain": "settings",
            "panel": "settings-integrations",
            "measurement_status": status_label,
            "measurement_state": status_label,
            "validated": true,
            "persisted": false,
            "secrets_exposed": false,
            "reason": if state.db.is_configured() {
                "db_writes_disabled_readonly_mode"
            } else {
                "operator-service offline or unauthenticated"
            },
            "normalized": normalized
        }),
    )
}

#[derive(Debug, Deserialize)]
struct IntegrationTestRequest {
    channel: String,
    webhook_url: Option<String>,
    boundary: Option<String>,
}

async fn api_settings_integrations_test(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<IntegrationTestRequest>,
) -> Response {
    let channel = req.channel.trim();
    if channel.is_empty() || channel.len() > MAX_ID_LEN || has_control_chars(channel) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_channel",
                "message": "channel name is required and must not contain control characters"
            }),
        );
    }

    if channel == "document_ocr" {
        let probe = tokio::task::spawn_blocking(|| {
            fdai_http_runtime::local_ocr::probe_local_rust_ocr(
                &fdai_http_runtime::local_ocr::LocalOcrConfig::default(),
            )
        })
        .await
        .unwrap_or_default();
        return settings_json_response(
            StatusCode::OK,
            json!({
                "source": "local-rust-ocr",
                "domain": "settings",
                "panel": "settings-integrations",
                "measurement_status": "measured",
                "measurement_state": "measured",
                "channel": "document_ocr",
                "provider": probe.provider,
                "engine": probe.engine,
                "engine_version": probe.engine_version,
                "available": probe.available,
                "korean_enabled": probe.korean_enabled,
                "english_enabled": probe.english_enabled,
                "languages": probe.languages,
                "pdf_rasterizer": probe.pdf_rasterizer,
                "probe_latency_ms": probe.probe_latency_ms,
                "reason": probe.reason,
                "secrets_exposed": false,
                "execution_authority": false,
                "persisted": false
            }),
        );
    }

    let masked_url = if let Some(ref url) = req.webhook_url {
        if !url.trim().is_empty() && !is_safe_webhook_url(url) {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "unsafe_webhook_url",
                    "message": "webhook_url must use HTTPS without userinfo and cannot target private, loopback, link-local, or internal addresses"
                }),
            );
        }
        Some(mask_webhook_url(url))
    } else {
        None
    };

    let boundary = match req.boundary.as_deref() {
        Some("a1_approval_callback") => "a1_approval_callback",
        _ => "notification_only",
    };

    let auth = extract_auth(&headers);
    let rt_up = state.upstream.get_json("/runtime/settings", auth).await;
    let upstream_ok = rt_up.reachable && rt_up.status == 200;
    let delivery_status = if upstream_ok {
        "verified_boundary"
    } else {
        "not-measured"
    };

    let masked_receipt = json!({
        "channel": channel,
        "boundary": boundary,
        "url_masked": masked_url,
        "secrets_exposed": false,
        "ssrf_guard": "enforced",
        "delivery_status": delivery_status
    });
    if state.db.settings_mutations_allowed() {
        let seg = sanitize_kv_segment(channel);
        let kv_key = format!("settings:integrations:test:{seg}");
        let idem = extract_idempotency_key(&headers, "settings-integrations-test");
        match state
            .db
            .execute_audited_kv_mutation(
                &kv_key,
                &masked_receipt.to_string(),
                "console-v4-operator",
                "settings.integrations.test",
                &idem,
            )
            .await
        {
            Ok(receipt) => {
                return settings_json_response(
                    StatusCode::OK,
                    json!({
                        "source": if upstream_ok { "operator-service+postgres" } else { "postgres-direct" },
                        "domain": "settings",
                        "panel": "settings-integrations",
                        "measurement_status": "measured",
                        "measurement_state": "measured",
                        "channel": channel,
                        "boundary": boundary,
                        "url_masked": masked_url,
                        "secrets_exposed": false,
                        "ssrf_guard": "enforced",
                        "delivery_status": delivery_status,
                        "persisted": true,
                        "db_receipt": receipt,
                        "note": if upstream_ok {
                            "Channel boundary validated against operator-service and masked receipt recorded in PostgreSQL without exposing secrets."
                        } else {
                            "Masked boundary receipt recorded in PostgreSQL; remote webhook delivery remains not-measured while operator-service is offline."
                        }
                    }),
                )
            }
            Err(error) => return settings_persistence_failure("settings-integrations", &error),
        }
    }

    let status_label = if upstream_ok || state.db.is_configured() {
        "measured"
    } else {
        "not-measured"
    };
    let source_label = if upstream_ok {
        "operator-service"
    } else if state.db.is_configured() {
        "postgres-direct"
    } else {
        "console-v4-rust"
    };
    settings_json_response(
        StatusCode::OK,
        json!({
            "source": source_label,
            "domain": "settings",
            "panel": "settings-integrations",
            "measurement_status": status_label,
            "measurement_state": status_label,
            "channel": channel,
            "boundary": boundary,
            "url_masked": masked_url,
            "secrets_exposed": false,
            "ssrf_guard": "enforced",
            "delivery_status": delivery_status,
            "persisted": false,
            "note": if upstream_ok {
                "Channel boundary validated against operator-service runtime configuration without exposing secrets."
            } else {
                "operator-service offline or unauthenticated; webhook delivery is not-measured (never fabricated as sent)."
            }
        }),
    )
}

async fn probe_service_healthz(name: &'static str, port: u16, base_url: &str) -> Value {
    let trimmed = base_url.trim_end_matches('/');
    let url = format!("{trimmed}/healthz");
    let Ok(uri) = url.parse::<Uri>() else {
        return json!({
            "service": name,
            "port": port,
            "healthz_path": "/healthz",
            "status": "not-measured",
            "http_status": Value::Null,
            "latency_ms": Value::Null,
            "measurement_state": "not-measured"
        });
    };

    let http = diagnostic_http_client();

    let Ok(req) = Request::builder()
        .method(Method::GET)
        .uri(uri)
        .header("accept", "application/json")
        .body(Full::new(Bytes::new()))
    else {
        return json!({
            "service": name,
            "port": port,
            "healthz_path": "/healthz",
            "status": "not-measured",
            "http_status": Value::Null,
            "latency_ms": Value::Null,
            "measurement_state": "not-measured"
        });
    };

    let started = Instant::now();
    let res = timeout(Duration::from_millis(300), http.request(req)).await;
    match res {
        Ok(Ok(resp)) => {
            let code = resp.status().as_u16();
            let _ = timeout(Duration::from_millis(150), resp.into_body().collect()).await;
            let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
            json!({
                "service": name,
                "port": port,
                "healthz_path": "/healthz",
                "status": if code == 200 { "healthy" } else { "degraded" },
                "http_status": code,
                "latency_ms": elapsed_ms,
                "measurement_state": "measured"
            })
        }
        _ => json!({
            "service": name,
            "port": port,
            "healthz_path": "/healthz",
            "status": "not-measured",
            "http_status": Value::Null,
            "latency_ms": Value::Null,
            "measurement_state": "not-measured"
        }),
    }
}

async fn api_settings_diagnostics(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Ok(_permit) = diagnostic_semaphore().try_acquire() else {
        return settings_json_response(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({
                "error": "diagnostics_probe_busy",
                "message": "Too many concurrent diagnostic probes; retry shortly"
            }),
        );
    };

    let auth = extract_auth(&headers);
    let op_url = state.operator_url.clone();

    let (s8010, s8011, s8012, s8013, s8014, s8016, ds_up) = tokio::join!(
        probe_service_healthz("fdai-operator-service", 8010, &op_url),
        probe_service_healthz("fdai-document-ingestion-api", 8011, "http://127.0.0.1:8011"),
        probe_service_healthz(
            "fdai-document-processing-worker",
            8012,
            "http://127.0.0.1:8012"
        ),
        probe_service_healthz("fdai-isolated-executor", 8013, "http://127.0.0.1:8013"),
        probe_service_healthz("fdai-core-control-plane", 8014, "http://127.0.0.1:8014"),
        probe_service_healthz(
            "fdai-system-knowledge-service",
            8016,
            "http://127.0.0.1:8016"
        ),
        state.upstream.get_json("/system/data-sources", auth),
    );

    let services = vec![s8010, s8011, s8012, s8013, s8014, s8016];
    let healthy_count = services
        .iter()
        .filter(|s| s.get("status").and_then(Value::as_str) == Some("healthy"))
        .count();
    let measured_count = services
        .iter()
        .filter(|s| s.get("measurement_state").and_then(Value::as_str) == Some("measured"))
        .count();

    let db_infra = if !(ds_up.reachable && ds_up.status == 200) && state.db.is_configured() {
        repos::settings::fetch_settings_diagnostics_db(&state.db).await
    } else {
        None
    };

    let db_measured = db_infra.is_some();
    let infra = if ds_up.reachable && ds_up.status == 200 {
        json!({
            "measurement_status": "measured",
            "measurement_state": "measured",
            "data_sources": ds_up.payload.unwrap_or(Value::Null),
            "optional_runtime_profile": {
                "measurement_status": "not-measured",
                "measurement_state": "not-measured",
                "reason": "on_demand_only_never_fabricated_as_zero"
            }
        })
    } else if let Some(pg_infra) = db_infra {
        pg_infra
    } else {
        json!({
            "measurement_status": "not-measured",
            "measurement_state": "not-measured",
            "components": [
                { "id": "postgres", "name": "PostgreSQL (:5432)", "measurement_status": "not-measured", "measurement_state": "not-measured" },
                { "id": "event-bus", "name": "Event Bus", "measurement_status": "not-measured", "measurement_state": "not-measured" },
                { "id": "ontology-cache", "name": "Ontology Cache", "measurement_status": "not-measured", "measurement_state": "not-measured" },
                { "id": "identity-keyvault", "name": "Key Vault", "measurement_status": "not-measured", "measurement_state": "not-measured" }
            ],
            "optional_runtime_profile": {
                "measurement_status": "not-measured",
                "measurement_state": "not-measured",
                "reason": "on_demand_only_never_fabricated_as_zero"
            }
        })
    };

    let overall_state = if measured_count > 0 || db_measured {
        "measured"
    } else {
        "not-measured"
    };
    let source = if db_measured && measured_count == 0 {
        "postgres-direct"
    } else {
        "console-v4-rust-probe"
    };

    let redacted_summary = json!({
        "engine": "pure-rust-axum",
        "python_processes": 0,
        "services_total": services.len(),
        "services_measured": measured_count,
        "services_healthy": healthy_count,
        "infra_state": infra.get("measurement_state").cloned().unwrap_or(json!("not-measured")),
        "redacted": true,
        "secrets_included": false,
        "dsn_included": false
    });

    settings_json_response(
        StatusCode::OK,
        json!({
            "source": source,
            "domain": "settings",
            "panel": "settings-diagnostics",
            "read_only": true,
            "editable_switches": 0,
            "dirty_bar": false,
            "python_processes": 0,
            "measurement_status": overall_state,
            "measurement_state": overall_state,
            "services_total": services.len(),
            "services_measured": measured_count,
            "services_healthy": healthy_count,
            "services": services,
            "infrastructure": infra,
            "redacted_support_summary": redacted_summary
        }),
    )
}

#[derive(Debug, Deserialize)]
struct MemoryQuery {
    scope: Option<String>,
    q: Option<String>,
}

async fn api_settings_memory(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<MemoryQuery>,
) -> Response {
    let scope_filter = query
        .scope
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("all");
    if !ALLOWED_MEMORY_SCOPES.contains(&scope_filter) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_memory_scope",
                "message": "scope must be one of: all, subscription, resource-group, resource"
            }),
        );
    }

    let search_q = query.q.as_deref().map(str::trim).unwrap_or("");
    if search_q.len() > MAX_QUERY_LEN || has_control_chars(search_q) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_memory_query",
                "message": "q must be <= 256 chars without control characters"
            }),
        );
    }

    let auth = extract_auth(&headers);
    let search_lower = search_q.to_ascii_lowercase();

    let up = state.upstream.get_json("/me/context", auth).await;
    if up.reachable && up.status == 200 {
        let mut items: Vec<Value> = up
            .payload
            .as_ref()
            .and_then(|p| p.get("memories"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|item| {
                let scope_ok = scope_filter == "all"
                    || item
                        .get("scope")
                        .and_then(Value::as_str)
                        .is_some_and(|s| s.eq_ignore_ascii_case(scope_filter));
                let text_ok = search_lower.is_empty()
                    || item.to_string().to_ascii_lowercase().contains(&search_lower);
                scope_ok && text_ok
            })
            .collect();

        let mut db_enriched = false;
        let mut extra_db: Option<Value> = None;
        if state.db.is_configured() {
            if let Some(db_data) =
                repos::settings::fetch_settings_memory(&state.db, scope_filter, search_q).await
            {
                if items.is_empty() {
                    if let Some(db_items) = db_data.get("items").and_then(Value::as_array) {
                        if !db_items.is_empty() {
                            items = db_items.clone();
                            db_enriched = true;
                        }
                    }
                } else if let Some(actions) = db_data.get("recent_actions").and_then(Value::as_array)
                {
                    let mut deleted_ids: std::collections::HashSet<String> =
                        std::collections::HashSet::new();
                    let mut extended_days: std::collections::HashMap<String, i64> =
                        std::collections::HashMap::new();
                    for entry in actions {
                        let Some(act) = entry.get("action") else {
                            continue;
                        };
                        let Some(mem_id) = act
                            .get("memory_id")
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                        else {
                            continue;
                        };
                        match act.get("action").and_then(Value::as_str) {
                            Some("delete")
                                if act.get("confirmed").and_then(Value::as_bool) == Some(true) =>
                            {
                                deleted_ids.insert(mem_id.to_string());
                            }
                            Some("extend") => {
                                if let Some(days) = act.get("extend_days").and_then(Value::as_i64) {
                                    if days > 0 {
                                        extended_days.entry(mem_id.to_string()).or_insert(days);
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                    if !deleted_ids.is_empty() || !extended_days.is_empty() {
                        items.retain(|it| {
                            it.get("memory_id")
                                .and_then(Value::as_str)
                                .map(|id| !deleted_ids.contains(id))
                                .unwrap_or(true)
                        });
                        for it in &mut items {
                            if let Some(mem_id) = it
                                .get("memory_id")
                                .and_then(Value::as_str)
                                .map(str::to_string)
                            {
                                if let Some(&extra) = extended_days.get(&mem_id) {
                                    if let Some(obj) = it.as_object_mut() {
                                        let next_days = obj
                                            .get("expires_days")
                                            .and_then(Value::as_i64)
                                            .map(|base| base + extra)
                                            .unwrap_or(extra);
                                        obj.insert("expires_days".to_string(), json!(next_days));
                                    }
                                }
                            }
                        }
                        db_enriched = true;
                    }
                }
                if db_data
                    .get("retention_policies")
                    .and_then(Value::as_array)
                    .is_some_and(|a| !a.is_empty())
                    || db_data
                        .get("observed_ontology_scopes")
                        .and_then(Value::as_array)
                        .is_some_and(|a| !a.is_empty())
                    || db_data
                        .get("compactions")
                        .and_then(Value::as_array)
                        .is_some_and(|a| !a.is_empty())
                {
                    db_enriched = true;
                }
                extra_db = Some(db_data);
            }
        }

        let mut resp = json!({
            "source": if db_enriched { "operator-service+postgres" } else { "operator-service" },
            "domain": "settings",
            "panel": "settings-memory",
            "measurement_status": "measured",
            "measurement_state": "measured",
            "execution_authority": false,
            "pii_secret_storage_blocked": true,
            "filters": { "scope": scope_filter, "q": search_q },
            "count": items.len(),
            "items": items
        });
        if let Some(db_data) = extra_db {
            if let Some(obj) = resp.as_object_mut() {
                obj.insert("db_writes_allowed".to_string(), json!(state.db.settings_mutations_allowed()));
                obj.insert(
                    "retention_policies".to_string(),
                    db_data.get("retention_policies").cloned().unwrap_or_else(|| json!([])),
                );
                obj.insert(
                    "retention_policy_count".to_string(),
                    db_data.get("retention_policy_count").cloned().unwrap_or(json!(0)),
                );
                obj.insert(
                    "compactions".to_string(),
                    db_data.get("compactions").cloned().unwrap_or_else(|| json!([])),
                );
                obj.insert(
                    "observed_ontology_scopes".to_string(),
                    db_data
                        .get("observed_ontology_scopes")
                        .cloned()
                        .unwrap_or_else(|| json!([])),
                );
                obj.insert(
                    "available_scopes".to_string(),
                    db_data
                        .get("available_scopes")
                        .cloned()
                        .unwrap_or_else(|| json!([])),
                );
                obj.insert(
                    "ontology_resources_count".to_string(),
                    db_data.get("ontology_resources_count").cloned().unwrap_or(json!(0)),
                );
                obj.insert("data".to_string(), db_data);
            }
        }

        return settings_json_response(StatusCode::OK, resp);
    }

    if state.db.is_configured() {
        if let Some(db_data) =
            repos::settings::fetch_settings_memory(&state.db, scope_filter, search_q).await
        {
            let items = db_data.get("items").cloned().unwrap_or_else(|| json!([]));
            let count = db_data.get("count").and_then(Value::as_u64).unwrap_or(0);
            return settings_json_response(
                StatusCode::OK,
                json!({
                    "source": "postgres-direct",
                    "domain": "settings",
                    "panel": "settings-memory",
                    "measurement_status": "measured",
                    "measurement_state": "measured",
                    "execution_authority": false,
                    "pii_secret_storage_blocked": true,
                    "db_writes_allowed": state.db.settings_mutations_allowed(),
                    "filters": { "scope": scope_filter, "q": search_q },
                    "count": count,
                    "items": items,
                    "retention_policies": db_data.get("retention_policies").cloned().unwrap_or_else(|| json!([])),
                    "retention_policy_count": db_data.get("retention_policy_count").cloned().unwrap_or(json!(0)),
                    "compactions": db_data.get("compactions").cloned().unwrap_or_else(|| json!([])),
                    "observed_ontology_scopes": db_data.get("observed_ontology_scopes").cloned().unwrap_or_else(|| json!([])),
                    "ontology_resources_count": db_data.get("ontology_resources_count").cloned().unwrap_or(json!(0)),
                    "data": db_data
                }),
            );
        }
    }

    let mut env = state.upstream.not_measured_envelope(
        "settings",
        "/me/context",
        "operator-service offline or unauthenticated",
    );
    if let Some(obj) = env.as_object_mut() {
        obj.insert("measurement_status".to_string(), json!("not-measured"));
        obj.insert("panel".to_string(), json!("settings-memory"));
        obj.insert("execution_authority".to_string(), json!(false));
        obj.insert("pii_secret_storage_blocked".to_string(), json!(true));
        obj.insert(
            "filters".to_string(),
            json!({ "scope": scope_filter, "q": search_q }),
        );
    }
    settings_json_response(StatusCode::OK, env)
}

#[derive(Debug, Deserialize)]
struct MemoryCreateRequest {
    scope: String,
    scope_ref: String,
    body: String,
    ttl_days: Option<u32>,
}

async fn api_settings_memory_create(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<MemoryCreateRequest>,
) -> Response {
    let scope = req.scope.trim();
    if !matches!(scope, "subscription" | "resource-group" | "resource") {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_memory_scope",
                "message": "메모 범위는 subscription, resource-group, resource 중 하나여야 합니다."
            }),
        );
    }
    let scope_ref = req.scope_ref.trim();
    if scope_ref.is_empty()
        || scope_ref.len() > MAX_ID_LEN
        || has_control_chars(scope_ref)
        || scope_ref.contains("..")
        || scope_ref.chars().any(char::is_whitespace)
    {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_scope_ref",
                "message": "올바른 대상 범위를 선택하세요."
            }),
        );
    }
    let body = req.body.trim();
    if has_control_chars(body) || body.chars().count() < 10 || body.chars().count() > 500 {
        return settings_json_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            json!({
                "error": "invalid_memory_body",
                "message": "운영 메모 내용은 10~500자로 입력해야 합니다."
            }),
        );
    }
    if contains_secret_pattern(body) {
        return settings_json_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            json!({
                "error": "pii_or_secret_blocked",
                "message": "비밀키·토큰·인증 정보는 운영 메모에 저장할 수 없습니다."
            }),
        );
    }
    let ttl_days = req.ttl_days.unwrap_or(30);
    if !(1..=90).contains(&ttl_days) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_ttl_days",
                "message": "보존 기한은 1~90일 사이여야 합니다."
            }),
        );
    }

    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let mem_id = format!("om-{}", now_ms % 100_000_000);
    let record = json!({
        "memory_id": mem_id,
        "scope": scope,
        "scope_ref": scope_ref,
        "category": "operator_note",
        "body": body,
        "expires_days": ttl_days,
        "execution_authority": false,
        "pii_secret_storage_blocked": true
    });

    if state.db.settings_mutations_allowed() {
        let kv_key = format!("settings:memory:item:{}", sanitize_kv_segment(&mem_id));
        let idem = extract_idempotency_key(&headers, "settings-memory-create");
        match state
            .db
            .execute_audited_kv_mutation(
                &kv_key,
                &record.to_string(),
                "console-v4-operator",
                "settings.memory.create",
                &idem,
            )
            .await
        {
            Ok(receipt) => {
                return settings_json_response(
                    StatusCode::OK,
                    json!({
                        "source": "postgres-direct",
                        "domain": "settings",
                        "panel": "settings-memory",
                        "measurement_status": "measured",
                        "measurement_state": "measured",
                        "persisted": true,
                        "execution_authority": false,
                        "db_receipt": receipt,
                        "item": record
                    }),
                );
            }
            Err(error) => return settings_persistence_failure("settings-memory", &error),
        }
    }

    settings_json_response(
        StatusCode::OK,
        json!({
            "source": if state.db.is_configured() { "postgres-direct" } else { "console-v4-rust" },
            "domain": "settings",
            "panel": "settings-memory",
            "measurement_status": if state.db.is_configured() { "measured" } else { "not-measured" },
            "measurement_state": if state.db.is_configured() { "measured" } else { "not-measured" },
            "persisted": false,
            "execution_authority": false,
            "item": record
        }),
    )
}

#[derive(Debug, Deserialize)]
struct MemoryExtendRequest {
    memory_id: String,
    extend_days: Option<u32>,
}

async fn api_settings_memory_extend(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<MemoryExtendRequest>,
) -> Response {
    let mem_id = req.memory_id.trim();
    if mem_id.is_empty() || mem_id.len() > MAX_ID_LEN || has_control_chars(mem_id) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_memory_id",
                "message": "memory_id is required and must not contain control characters"
            }),
        );
    }
    let days = req.extend_days.unwrap_or(14);
    if !(1..=90).contains(&days) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_extend_days",
                "message": "extend_days must be within 1..=90"
            }),
        );
    }

    let auth = extract_auth(&headers);
    let up = state.upstream.get_json("/me/context", auth).await;
    let upstream_ok = up.reachable && up.status == 200;

    if state.db.settings_mutations_allowed() {
        let seg = sanitize_kv_segment(mem_id);
        let kv_key = format!("settings:memory:action:extend:{seg}");
        let idem = extract_idempotency_key(&headers, "settings-memory-extend");
        let rec = json!({
            "action": "extend",
            "memory_id": mem_id,
            "extend_days": days,
            "execution_authority": false
        });
        match state
            .db
            .execute_audited_kv_mutation(
                &kv_key,
                &rec.to_string(),
                "console-v4-operator",
                "settings.memory.extend",
                &idem,
            )
            .await
        {
            Ok(receipt) => {
                return settings_json_response(
                    StatusCode::OK,
                    json!({
                        "source": if upstream_ok { "operator-service+postgres" } else { "postgres-direct" },
                        "domain": "settings",
                        "panel": "settings-memory",
                        "measurement_status": "measured",
                        "measurement_state": "measured",
                        "memory_id": mem_id,
                        "extended_by_days": days,
                        "persisted": true,
                        "db_receipt": receipt,
                        "execution_authority": false
                    }),
                )
            }
            Err(error) => return settings_persistence_failure("settings-memory", &error),
        }
    }

    let status_label = if upstream_ok || state.db.is_configured() {
        "measured"
    } else {
        "not-measured"
    };
    let source_label = if upstream_ok {
        "operator-service"
    } else if state.db.is_configured() {
        "postgres-direct"
    } else {
        "console-v4-rust"
    };
    settings_json_response(
        StatusCode::OK,
        json!({
            "source": source_label,
            "domain": "settings",
            "panel": "settings-memory",
            "measurement_status": status_label,
            "measurement_state": status_label,
            "memory_id": mem_id,
            "extended_by_days": days,
            "persisted": false,
            "execution_authority": false
        }),
    )
}

#[derive(Debug, Deserialize)]
struct MemoryDeleteRequest {
    memory_id: String,
    confirmed: bool,
}

async fn api_settings_memory_delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<MemoryDeleteRequest>,
) -> Response {
    let mem_id = req.memory_id.trim();
    if mem_id.is_empty() || mem_id.len() > MAX_ID_LEN || has_control_chars(mem_id) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_memory_id",
                "message": "memory_id is required and must not contain control characters"
            }),
        );
    }
    if !req.confirmed {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "delete_confirmation_required",
                "message": "Deleting an operational memory requires explicit two-step confirmed=true"
            }),
        );
    }

    let auth = extract_auth(&headers);
    let up = state.upstream.get_json("/me/context", auth).await;
    let upstream_ok = up.reachable && up.status == 200;

    if state.db.settings_mutations_allowed() {
        let seg = sanitize_kv_segment(mem_id);
        let kv_key = format!("settings:memory:action:delete:{seg}");
        let idem = extract_idempotency_key(&headers, "settings-memory-delete");
        let rec = json!({
            "action": "delete",
            "memory_id": mem_id,
            "confirmed": true,
            "execution_authority": false
        });
        match state
            .db
            .execute_audited_kv_mutation(
                &kv_key,
                &rec.to_string(),
                "console-v4-operator",
                "settings.memory.delete",
                &idem,
            )
            .await
        {
            Ok(receipt) => {
                return settings_json_response(
                    StatusCode::OK,
                    json!({
                        "source": if upstream_ok { "operator-service+postgres" } else { "postgres-direct" },
                        "domain": "settings",
                        "panel": "settings-memory",
                        "measurement_status": "measured",
                        "measurement_state": "measured",
                        "memory_id": mem_id,
                        "deleted": true,
                        "persisted": true,
                        "db_receipt": receipt,
                        "execution_authority": false
                    }),
                )
            }
            Err(error) => return settings_persistence_failure("settings-memory", &error),
        }
    }

    let status_label = if upstream_ok || state.db.is_configured() {
        "measured"
    } else {
        "not-measured"
    };
    let source_label = if upstream_ok {
        "operator-service"
    } else if state.db.is_configured() {
        "postgres-direct"
    } else {
        "console-v4-rust"
    };
    settings_json_response(
        StatusCode::OK,
        json!({
            "source": source_label,
            "domain": "settings",
            "panel": "settings-memory",
            "measurement_status": status_label,
            "measurement_state": status_label,
            "memory_id": mem_id,
            "deleted": true,
            "persisted": false,
            "execution_authority": false
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build_router;
    use axum::body::Body;
    use axum::http::Request as HttpRequest;
    use std::path::PathBuf;
    use tower::ServiceExt;

    fn offline_state() -> AppState {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        // Reserved unreachable loopback port for deterministic offline fallback tests.
        AppState::from_repo_root(root, "http://127.0.0.1:59996".to_string())
    }

    async fn read_json(resp: Response) -> Option<Value> {
        let bytes = resp.into_body().collect().await.ok()?.to_bytes();
        serde_json::from_slice::<Value>(&bytes).ok()
    }

    #[tokio::test]
    async fn settings_persistence_failure_is_retryable_and_redacts_database_details() {
        for (error, reason) in [
            ("runtime_5432_write_guard", "runtime_5432_write_guard"),
            ("database transport detail fixture", "database_write_failed"),
        ] {
            let response = settings_persistence_failure("settings-general", error);
            assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
            let body = read_json(response).await;
            assert_eq!(
                body.as_ref().and_then(|v| v.get("persisted")),
                Some(&json!(false))
            );
            assert_eq!(
                body.as_ref().and_then(|v| v.get("error")),
                Some(&json!("settings_persistence_failed"))
            );
            assert_eq!(
                body.as_ref().and_then(|v| v.get("reason")),
                Some(&json!(reason))
            );
        }
    }

    #[test]
    fn settings_iana_timezone_validation_rejects_invalid_and_traversal() {
        assert!(is_valid_iana_timezone("Asia/Seoul"));
        assert!(is_valid_iana_timezone("UTC"));
        assert!(is_valid_iana_timezone("Etc/UTC"));
        assert!(is_valid_iana_timezone("America/New_York"));
        assert!(!is_valid_iana_timezone(""));
        assert!(!is_valid_iana_timezone("KST"));
        assert!(!is_valid_iana_timezone("Foo/Bar"));
        assert!(!is_valid_iana_timezone("../etc/passwd"));
        assert!(!is_valid_iana_timezone("Asia/NotARealCity_XYZ"));
    }

    #[test]
    fn settings_webhook_masking_and_t2_publisher_separation() {
        let masked = mask_webhook_url(
            "https://hooks.slack.com/services/T00SECRET/B00SECRET/supersecret4c10?token=abc",
        );
        assert!(masked.starts_with("https://hooks.slack.com/services/****"));
        assert!(!masked.contains("supersecret"));
        assert!(!masked.contains("token=abc"));

        assert!(has_distinct_t2_publishers(
            "openai:gpt-5-reasoning",
            "anthropic:claude-sonnet-4.5"
        ));
        assert!(!has_distinct_t2_publishers(
            "openai:gpt-5-reasoning",
            "openai:o3-mini-verifier"
        ));
    }

    #[tokio::test]
    async fn settings_all_get_endpoints_return_200_with_safe_fallback() {
        let app = build_router(offline_state());
        for uri in [
            "/settings",
            "/api/v4/settings/summary",
            "/api/v4/settings/overlay",
            "/api/v4/settings/general",
            "/api/v4/settings/environment",
            "/api/v4/settings/models",
            "/api/v4/settings/runtime",
            "/api/v4/settings/iam",
            "/api/v4/settings/integrations",
            "/api/v4/settings/diagnostics",
            "/api/v4/settings/memory?scope=all&q=prod",
        ] {
            let req = HttpRequest::builder().uri(uri).body(Body::empty());
            assert!(req.is_ok(), "failed to build request for {uri}");
            if let Ok(req) = req {
                let Ok(resp) = app.clone().oneshot(req).await;
                assert_eq!(resp.status(), StatusCode::OK, "expected 200 for {uri}");
            }
        }
    }

    #[tokio::test]
    async fn settings_general_patch_validates_iana_timezone_and_briefing_hour() {
        let app = build_router(offline_state());

        let bad_tz = HttpRequest::builder()
            .method("PATCH")
            .uri("/api/v4/settings/general")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({ "timezone": "Invalid/Not_A_Zone", "briefing_hour": 9 }).to_string(),
            ));
        assert!(bad_tz.is_ok());
        if let Ok(req) = bad_tz {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
            let body = read_json(resp).await;
            assert_eq!(
                body.as_ref().and_then(|v| v.get("error")).and_then(Value::as_str),
                Some("invalid_timezone")
            );
        }

        let good = HttpRequest::builder()
            .method("PATCH")
            .uri("/api/v4/settings/general")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "locale": "ko",
                    "answer_detail": "standard",
                    "answer_format": "mixed",
                    "timezone": "Asia/Seoul",
                    "briefing_hour": 9
                })
                .to_string(),
            ));
        assert!(good.is_ok());
        if let Ok(req) = good {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::OK);
            let body = read_json(resp).await;
            assert_eq!(
                body.as_ref().and_then(|v| v.get("validated")).and_then(Value::as_bool),
                Some(true)
            );
        }
    }

    #[tokio::test]
    async fn settings_runtime_patch_enforces_invariants_and_risk_ack() {
        let app = build_router(offline_state());

        // Attempting to disable Shadow invariant must fail with 400.
        let disable_shadow = HttpRequest::builder()
            .method("PATCH")
            .uri("/api/v4/settings/runtime")
            .header("content-type", "application/json")
            .body(Body::from(json!({ "shadow_default": false }).to_string()));
        assert!(disable_shadow.is_ok());
        if let Ok(req) = disable_shadow {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        }

        // High-impact change without risk_acknowledged=true must fail with 422.
        let no_ack = HttpRequest::builder()
            .method("PATCH")
            .uri("/api/v4/settings/runtime")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "autonomy_profile": "single-operator-prod",
                    "risk_acknowledged": false
                })
                .to_string(),
            ));
        assert!(no_ack.is_ok());
        if let Ok(req) = no_ack {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
        }

        // High-impact change with explicit risk_acknowledged=true passes validation.
        let with_ack = HttpRequest::builder()
            .method("PATCH")
            .uri("/api/v4/settings/runtime")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "autonomy_profile": "single-operator-prod",
                    "approval_expiry_min": 30,
                    "turn_budget_sec": 60,
                    "batch_concurrency": 2,
                    "availability_policy": { "enabled": true, "window_sec": 120 },
                    "risk_acknowledged": true
                })
                .to_string(),
            ));
        assert!(with_ack.is_ok());
        if let Ok(req) = with_ack {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::OK);
        }
    }

    #[tokio::test]
    async fn settings_iam_decision_blocks_self_approval_and_short_reason() {
        let app = build_router(offline_state());

        let self_approve = HttpRequest::builder()
            .method("POST")
            .uri("/api/v4/settings/iam/decisions")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "request_id": "req-iam-105",
                    "decision": "approve",
                    "reason": "Self approval must always be blocked by policy.",
                    "actor_subject_id": "ops.owner@org",
                    "requester_subject_id": "ops.owner@org"
                })
                .to_string(),
            ));
        assert!(self_approve.is_ok());
        if let Ok(req) = self_approve {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::FORBIDDEN);
        }

        let short_reason = HttpRequest::builder()
            .method("POST")
            .uri("/api/v4/settings/iam/decisions")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "request_id": "req-iam-104",
                    "decision": "approve",
                    "reason": "too short",
                    "actor_subject_id": "kim.lead@org",
                    "requester_subject_id": "park.sre@org"
                })
                .to_string(),
            ));
        assert!(short_reason.is_ok());
        if let Ok(req) = short_reason {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        }
    }

    #[tokio::test]
    async fn settings_integrations_test_masks_url_and_blocks_ssrf() {
        let app = build_router(offline_state());

        let ssrf = HttpRequest::builder()
            .method("POST")
            .uri("/api/v4/settings/integrations/test")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "channel": "Teams Operations Webhook",
                    "webhook_url": "http://169.254.169.254/latest/meta-data/"
                })
                .to_string(),
            ));
        assert!(ssrf.is_ok());
        if let Ok(req) = ssrf {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        }

        let ok_test = HttpRequest::builder()
            .method("POST")
            .uri("/api/v4/settings/integrations/test")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "channel": "Slack Incident Webhook",
                    "webhook_url": "https://hooks.slack.com/services/T00DEMO/B00DEMO/secret9999"
                })
                .to_string(),
            ));
        assert!(ok_test.is_ok());
        if let Ok(req) = ok_test {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::OK);
            let body = read_json(resp).await;
            let masked = body
                .as_ref()
                .and_then(|v| v.get("url_masked"))
                .and_then(Value::as_str)
                .unwrap_or("");
            assert!(masked.contains("****"));
            assert!(!masked.contains("secret"));
        }
    }

    #[tokio::test]
    async fn settings_diagnostics_is_read_only_with_6_services_and_memory_requires_confirmation() {
        let app = build_router(offline_state());

        let diag_req = HttpRequest::builder()
            .uri("/api/v4/settings/diagnostics")
            .body(Body::empty());
        assert!(diag_req.is_ok());
        if let Ok(req) = diag_req {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::OK);
            let body = read_json(resp).await;
            assert_eq!(
                body.as_ref().and_then(|v| v.get("read_only")).and_then(Value::as_bool),
                Some(true)
            );
            assert_eq!(
                body.as_ref().and_then(|v| v.get("editable_switches")).and_then(Value::as_u64),
                Some(0)
            );
            assert_eq!(
                body.as_ref().and_then(|v| v.get("services_total")).and_then(Value::as_u64),
                Some(6)
            );
        }

        let unconfirmed_del = HttpRequest::builder()
            .method("POST")
            .uri("/api/v4/settings/memory/delete")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({ "memory_id": "om-1", "confirmed": false }).to_string(),
            ));
        assert!(unconfirmed_del.is_ok());
        if let Ok(req) = unconfirmed_del {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        }
    }

    #[tokio::test]
    async fn settings_redteam_security_headers_and_ssrf_and_policy_hardening() {
        let app = build_router(offline_state());

        // 1. Security headers on JSON responses
        let sum_req = HttpRequest::builder()
            .uri("/api/v4/settings/summary")
            .body(Body::empty());
        assert!(sum_req.is_ok());
        if let Ok(req) = sum_req {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(
                resp.headers().get(header::CACHE_CONTROL).and_then(|v| v.to_str().ok()),
                Some("no-store")
            );
            assert_eq!(
                resp.headers()
                    .get(header::X_CONTENT_TYPE_OPTIONS)
                    .and_then(|v| v.to_str().ok()),
                Some("nosniff")
            );
        }

        // 2. Expanded SSRF blocking (private IPv4, IPv6 ULA/mapped, userinfo, .internal)
        for bad_url in [
            "https://172.16.0.10/hook",
            "https://192.168.1.20/hook",
            "https://100.64.0.5/hook",
            "https://[::ffff:127.0.0.1]/hook",
            "https://[fc00::1]/hook",
            "https://[fe80::1]/hook",
            "https://user:secret@hooks.slack.com/services/a/b/c",
            "https://metadata.google.internal/computeMetadata/v1/",
            "https://2130706433/hook",
        ] {
            assert!(!is_safe_webhook_url(bad_url), "SSRF URL must be blocked: {bad_url}");
        }
        let stripped = mask_webhook_url("https://user:pass@hooks.slack.com/services/a/secret1234#frag");
        assert!(!stripped.contains("user"));
        assert!(!stripped.contains("pass"));
        assert!(!stripped.contains("frag"));
        assert!(!stripped.contains("secret"));

        // 3. Policy JSON bomb & prototype pollution blocking
        let proto_req = HttpRequest::builder()
            .method("PATCH")
            .uri("/api/v4/settings/runtime")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({ "availability_policy": { "__proto__": { "admin": true } } }).to_string(),
            ));
        assert!(proto_req.is_ok());
        if let Ok(req) = proto_req {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        }

        // 4. Empty general/runtime PATCH must fail-closed (400)
        for uri in ["/api/v4/settings/general", "/api/v4/settings/runtime"] {
            let empty_req = HttpRequest::builder()
                .method("PATCH")
                .uri(uri)
                .header("content-type", "application/json")
                .body(Body::from("{}"));
            assert!(empty_req.is_ok());
            if let Ok(req) = empty_req {
                let Ok(resp) = app.clone().oneshot(req).await;
                assert_eq!(resp.status(), StatusCode::BAD_REQUEST, "empty PATCH must fail on {uri}");
            }
        }

        // 5. IAM requester_subject_id omission (400), target self-approval (403), and CRLF log forging (400)
        let missing_requester = HttpRequest::builder()
            .method("POST")
            .uri("/api/v4/settings/iam/decisions")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "request_id": "req-iam-201",
                    "decision": "approve",
                    "reason": "Reviewed thoroughly with proper operational justification.",
                    "actor_subject_id": "kim.lead@org"
                })
                .to_string(),
            ));
        assert!(missing_requester.is_ok());
        if let Ok(req) = missing_requester {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        }

        let target_self = HttpRequest::builder()
            .method("POST")
            .uri("/api/v4/settings/iam/decisions")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "request_id": "req-iam-202",
                    "decision": "approve",
                    "reason": "Reviewed thoroughly with proper operational justification.",
                    "actor_subject_id": "kim.lead@org",
                    "requester_subject_id": "park.sre@org",
                    "target_subject_id": "kim.lead@org"
                })
                .to_string(),
            ));
        assert!(target_self.is_ok());
        if let Ok(req) = target_self {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::FORBIDDEN);
        }

        let crlf_reason = HttpRequest::builder()
            .method("POST")
            .uri("/api/v4/settings/iam/decisions")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "request_id": "req-iam-203",
                    "decision": "approve",
                    "reason": "Valid length reason\r\nFAKE_AUDIT_ENTRY=approved",
                    "actor_subject_id": "kim.lead@org",
                    "requester_subject_id": "park.sre@org"
                })
                .to_string(),
            ));
        assert!(crlf_reason.is_ok());
        if let Ok(req) = crlf_reason {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        }

        // 6. T2 publisher separation API
        let same_pub = HttpRequest::builder()
            .method("POST")
            .uri("/api/v4/settings/models/validate-t2")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "primary": "openai:gpt-5-reasoning",
                    "secondary": "openai:o3-mini-verifier"
                })
                .to_string(),
            ));
        assert!(same_pub.is_ok());
        if let Ok(req) = same_pub {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
        }

        let diff_pub = HttpRequest::builder()
            .method("POST")
            .uri("/api/v4/settings/models/validate-t2")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "primary": "openai:gpt-5-reasoning",
                    "secondary": "anthropic:claude-sonnet-4.5"
                })
                .to_string(),
            ));
        assert!(diff_pub.is_ok());
        if let Ok(req) = diff_pub {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::OK);
        }

        // 7. Memory scope whitelist rejection
        let bad_scope = HttpRequest::builder()
            .uri("/api/v4/settings/memory?scope=invalid_scope")
            .body(Body::empty());
        assert!(bad_scope.is_ok());
        if let Ok(req) = bad_scope {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        }
    }

    #[tokio::test]
    async fn settings_integrations_patch_and_readonly_writes_return_safe_persisted_false() {
        let app = build_router(offline_state());

        let bad_email = HttpRequest::builder()
            .method("PATCH")
            .uri("/api/v4/settings/integrations")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "email_mode": "custom",
                    "custom_email": "not-an-email"
                })
                .to_string(),
            ));
        assert!(bad_email.is_ok());
        if let Ok(req) = bad_email {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        }

        let good_int = HttpRequest::builder()
            .method("PATCH")
            .uri("/api/v4/settings/integrations")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "email_mode": "custom",
                    "custom_email": "sre-oncall@org.example",
                    "ocr_provider": "local_rust"
                })
                .to_string(),
            ));
        assert!(good_int.is_ok());
        if let Ok(req) = good_int {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::OK);
            let body = read_json(resp).await;
            assert_eq!(
                body.as_ref().and_then(|v| v.get("validated")).and_then(Value::as_bool),
                Some(true)
            );
            assert_eq!(
                body.as_ref().and_then(|v| v.get("persisted")).and_then(Value::as_bool),
                Some(false)
            );
            assert_eq!(
                body.as_ref().and_then(|v| v.get("secrets_exposed")).and_then(Value::as_bool),
                Some(false)
            );
            assert_eq!(
                body.as_ref().and_then(|v| v.pointer("/normalized/ocr_provider")).and_then(Value::as_str),
                Some("local_rust")
            );
        }

        let legacy_int = HttpRequest::builder()
            .method("PATCH")
            .uri("/api/v4/settings/integrations")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "ocr_provider": "local_python"
                })
                .to_string(),
            ));
        assert!(legacy_int.is_ok());
        if let Ok(req) = legacy_int {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::OK);
            let body = read_json(resp).await;
            assert_eq!(
                body.as_ref().and_then(|v| v.pointer("/normalized/ocr_provider")).and_then(Value::as_str),
                Some("local_rust")
            );
        }

        let ocr_probe = HttpRequest::builder()
            .method("POST")
            .uri("/api/v4/settings/integrations/test")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "channel": "document_ocr"
                })
                .to_string(),
            ));
        assert!(ocr_probe.is_ok());
        if let Ok(req) = ocr_probe {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::OK);
            let body = read_json(resp).await;
            assert_eq!(
                body.as_ref().and_then(|v| v.get("provider")).and_then(Value::as_str),
                Some("local_rust")
            );
            assert_eq!(
                body.as_ref().and_then(|v| v.get("engine")).and_then(Value::as_str),
                Some("rust-tesseract")
            );
        }
    }

    #[tokio::test]
    async fn settings_iam_azure_groups_exposes_three_tiers_and_enforces_recommendations() {
        let app = build_router(offline_state());

        let get_req = HttpRequest::builder()
            .uri("/api/v4/settings/iam/azure-groups")
            .body(Body::empty());
        assert!(get_req.is_ok());
        if let Ok(req) = get_req {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::OK);
            let body = read_json(resp).await;
            let groups = body
                .as_ref()
                .and_then(|v| v.pointer("/azure_iam_groups/groups"))
                .and_then(Value::as_array);
            assert_eq!(groups.map(Vec::len), Some(3));
            assert_eq!(
                body.as_ref()
                    .and_then(|v| v.pointer("/azure_iam_groups/defaults/pim_required"))
                    .and_then(Value::as_bool),
                Some(false)
            );
            assert_eq!(
                body.as_ref()
                    .and_then(|v| v.pointer("/azure_iam_groups/defaults/custom_role_scope"))
                    .and_then(Value::as_str),
                Some("subscription")
            );
            assert_eq!(
                body.as_ref()
                    .and_then(|v| v.pointer("/azure_iam_groups/defaults/dev_gateway_executor_group"))
                    .and_then(Value::as_str),
                Some("operator")
            );
            assert_eq!(
                body.as_ref()
                    .and_then(|v| v.pointer("/azure_iam_groups/human_admin_groups/0/entra_group"))
                    .and_then(Value::as_str),
                Some("fdai-readers")
            );
        }

        let get_tel = HttpRequest::builder()
            .uri("/api/v4/settings/telemetry-governance")
            .body(Body::empty());
        assert!(get_tel.is_ok());
        if let Ok(req) = get_tel {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::OK);
            let body = read_json(resp).await;
            assert_eq!(
                body.as_ref()
                    .and_then(|v| v.pointer("/privacy_policy/policy_id"))
                    .and_then(Value::as_str),
                Some("fdai.telemetry-privacy-policy.v1")
            );
            assert_eq!(
                body.as_ref()
                    .and_then(|v| v.pointer("/direct_infra_mutation_blocked"))
                    .and_then(Value::as_bool),
                Some(true)
            );
        }

        // Reject FDAI Contributor in default production
        let bad_prod = HttpRequest::builder()
            .method("PATCH")
            .uri("/api/v4/settings/iam/azure-groups")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "workload_group": "contributor",
                    "binding_mode": "direct",
                    "custom_role_scope": "subscription",
                    "dev_gateway_executor_group": "operator",
                    "environment": "production"
                })
                .to_string(),
            ));
        assert!(bad_prod.is_ok());
        if let Ok(req) = bad_prod {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
        }

        // Accept recommended production operator profile without PIM
        let good_prod = HttpRequest::builder()
            .method("PATCH")
            .uri("/api/v4/settings/iam/azure-groups")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "workload_group": "operator",
                    "binding_mode": "direct",
                    "custom_role_scope": "subscription",
                    "dev_gateway_executor_group": "operator",
                    "environment": "production"
                })
                .to_string(),
            ));
        assert!(good_prod.is_ok());
        if let Ok(req) = good_prod {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::OK);
            let body = read_json(resp).await;
            assert_eq!(
                body.as_ref().and_then(|v| v.get("validated")).and_then(Value::as_bool),
                Some(true)
            );
            assert_eq!(
                body.as_ref()
                    .and_then(|v| v.get("direct_infra_mutation_blocked"))
                    .and_then(Value::as_bool),
                Some(true)
            );
            assert_eq!(
                body.as_ref().and_then(|v| v.get("persisted")).and_then(Value::as_bool),
                Some(false)
            );
        }
    }

    #[tokio::test]
    async fn settings_critique_hardening_ssrf_t2_iam_and_honest_not_measured() {
        // 1. SSRF bypass attempts: trailing dots, hex/octal IPv4, IPv4-compatible IPv6, empty label
        for bypass_url in [
            "https://localhost./hook",
            "https://service.local./hook",
            "https://metadata.internal./hook",
            "https://0x7f000001/hook",
            "https://0177.0.0.1/hook",
            "https://[::127.0.0.1]/hook",
            "https://a..b.example.com/hook",
        ] {
            assert!(
                !is_safe_webhook_url(bypass_url),
                "SSRF bypass URL must be blocked: {bypass_url}"
            );
        }
        assert!(is_safe_webhook_url("https://hooks.slack.com/services/T00/B00/xyz"));

        // 2. T2 publisher separation rejects malformed specs lacking a non-empty model segment
        assert!(!has_distinct_t2_publishers("openai", "anthropic"));
        assert!(!has_distinct_t2_publishers("openai:", "anthropic:claude-sonnet-4.5"));
        assert!(!has_distinct_t2_publishers("openai:gpt-5.4", "anthropic:"));
        assert!(has_distinct_t2_publishers("openai:gpt-5.4", "anthropic:claude-sonnet-4.5"));

        let app = build_router(offline_state());

        // 3. IAM decision must fail-closed (400) if actor_subject_id is omitted when offline
        let missing_actor = HttpRequest::builder()
            .method("POST")
            .uri("/api/v4/settings/iam/decisions")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "request_id": "req-iam-301",
                    "decision": "approve",
                    "reason": "Reviewed thoroughly with proper operational justification.",
                    "requester_subject_id": "park.sre@org"
                })
                .to_string(),
            ));
        assert!(missing_actor.is_ok());
        if let Ok(req) = missing_actor {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
            let body = read_json(resp).await;
            assert_eq!(
                body.as_ref().and_then(|v| v.get("error")).and_then(Value::as_str),
                Some("actor_subject_id_required")
            );
        }

        // 4. Offline integrations must NEVER fabricate demo webhook URLs or preview subjects
        let int_req = HttpRequest::builder()
            .uri("/api/v4/settings/integrations")
            .body(Body::empty());
        assert!(int_req.is_ok());
        if let Ok(req) = int_req {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::OK);
            let body = read_json(resp).await;
            let webhooks = body
                .as_ref()
                .and_then(|v| v.pointer("/channels_boundary/a2_a4_notifications"))
                .and_then(Value::as_array)
                .map(Vec::len);
            assert_eq!(webhooks, Some(0), "offline integrations must not fabricate webhook URLs");
            assert!(
                body.as_ref()
                    .and_then(|v| v.pointer("/email_preview/subject"))
                    .is_some_and(Value::is_null),
                "offline email_preview.subject must be null"
            );
        }

        // 5. Offline diagnostics must keep read-only invariants and never fabricate 0ms latency
        let diag_req = HttpRequest::builder()
            .uri("/api/v4/settings/diagnostics")
            .body(Body::empty());
        assert!(diag_req.is_ok());
        if let Ok(req) = diag_req {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::OK);
            let body = read_json(resp).await;
            assert_eq!(
                body.as_ref().and_then(|v| v.get("dirty_bar")).and_then(Value::as_bool),
                Some(false)
            );
            if let Some(svcs) = body.as_ref().and_then(|v| v.get("services")).and_then(Value::as_array) {
                for svc in svcs {
                    if svc.get("measurement_state").and_then(Value::as_str) == Some("not-measured") {
                        assert!(
                            svc.get("latency_ms").is_some_and(Value::is_null),
                            "not-measured diagnostic service must not fabricate 0ms latency"
                        );
                    }
                }
            }
        }
    }

    #[tokio::test]
    async fn settings_round2_models_patch_and_template_ux_contracts() {
        let app = build_router(offline_state());

        // 1. Empty models PATCH fails closed (400)
        let empty = HttpRequest::builder()
            .method("PATCH")
            .uri("/api/v4/settings/models")
            .header("content-type", "application/json")
            .body(Body::from("{}"));
        assert!(empty.is_ok());
        if let Ok(req) = empty {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        }

        // 2. T1 narrator + deterministic_first can be saved independently even when T2 verifier is unset
        let t1_only = HttpRequest::builder()
            .method("PATCH")
            .uri("/api/v4/settings/models")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "narrator_deployment": "narrator-gpt-5-4-mini",
                    "deterministic_first": true
                })
                .to_string(),
            ));
        assert!(t1_only.is_ok());
        if let Ok(req) = t1_only {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::OK);
            let body = read_json(resp).await;
            assert_eq!(
                body.as_ref().and_then(|v| v.get("validated")).and_then(Value::as_bool),
                Some(true)
            );
            assert_eq!(
                body.as_ref()
                    .and_then(|v| v.get("execution_authority"))
                    .and_then(Value::as_bool),
                Some(false)
            );
        }

        // 3. Same-publisher T2 pair in PATCH is still blocked (422)
        let bad_t2 = HttpRequest::builder()
            .method("PATCH")
            .uri("/api/v4/settings/models")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "t2_primary": "openai:gpt-5.4",
                    "t2_secondary": "openai:o3-mini"
                })
                .to_string(),
            ));
        assert!(bad_t2.is_ok());
        if let Ok(req) = bad_t2 {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
        }

        // 4. Template UX/A11y/Component-first & Wave 1-9 contracts
        for marker in [
            "id=\"slDeterministicFirstSwitch\"",
            "id=\"slTzPresets\"",
            "class=\"cs-subtabs\"",
            "fdaiV4Prefs",
            "sl-body-wide",
            "cs-sticky-aside",
            "cs-empty-state",
            "sl-env-stack",
            "sl-env-lifecycle-grid",
            "font-variant-numeric: tabular-nums",
            "word-break: keep-all",
            "padding-bottom: 84px",
            "cs-status-inline",
            "cs-subpanel",
            "sl-nav-ro",
            "id=\"slRuntimeJsonDisclosure\"",
            "id=\"slIamTfDisclosure\"",
            "id=\"slCollectorMoreBtn\"",
            "cleanParens(",
            "읽기 전용 모드 · 저장 비활성화됨",
            "AbortController",
            "debounce(",
            "document.hidden",
            "content-visibility: hidden",
            "PANEL_FRESH_TTL_MS",
            "passive: true",
            "data-sortable",
            "aria-sort=\"none\"",
            "id=\"slIamUserSearch\"",
            "id=\"slGeneralDefaultsConfirm\"",
            "IAM_SUBTAB_STORAGE_KEY",
            "diagProbeSeq",
            "defaultCrossJourneyLinks(",
            "syncSettingsChatContext(",
            "ensureFloatDrawerCloseObserver(",
            "closeOpenFloatDrawerSilently(",
            "model-policy:deterministic-first",
            "iam-policy:approver-executor-split",
            "cs-stepper sl-tier-stepper",
            "cs-track-unmeasured",
            "sl-legend-row",
            "sl-a11y-glyph",
            "sl-mini-track",
            "sl-recovery-banner",
            "showPanelRecoveryError(",
            "id=\"slBoundaryRetryBtn\"",
            "data-sl-memory-reset",
            "FDAI_CONSOLE_V4_ALLOW_DB_WRITES=1",
            "@media print",
            ":root[data-theme=\"dark\"]",
            "prefers-reduced-motion: reduce",
            "aria-describedby=",
            "class=\"sl-fieldset\"",
            "max-width: 1280px",
            "max-width: 1024px",
        ] {
            assert!(
                TEMPLATE.contains(marker),
                "settings.html missing UX/layout/perf/interaction/drawer/viz/resilience/a11y contract marker: {marker}"
            );
        }
        assert!(
            !TEMPLATE.contains("font-size: 11.5px"),
            "settings.html must maintain >= 12px minimum font floor"
        );
        assert!(
            !TEMPLATE.contains("border-style: dashed") && !TEMPLATE.contains("1px dashed"),
            "settings.html must use clean solid hairlines without dashed borders"
        );
        assert!(
            !TEMPLATE.contains("데이터 없음 (미수집) ("),
            "settings.html must not contain double-parenthesis status labels"
        );
        assert!(
            !TEMPLATE.contains("Mixed-Model Invariant"),
            "settings.html must use human-friendly Korean labels instead of raw English jargon"
        );
        assert!(
            !TEMPLATE.contains("innerHTML"),
            "settings.html must remain 100% XSS-safe without innerHTML"
        );
    }

    #[test]
    fn settings_wave1_to_10_zero_defect_hardening_contracts() {
        // 1. All 9 settings panels exist with canonical panel IDs
        for panel_id in [
            "settings-general",
            "settings-environment",
            "settings-provision",
            "settings-models",
            "settings-runtime",
            "settings-iam",
            "settings-integrations",
            "settings-diagnostics",
            "settings-memory",
        ] {
            assert!(
                TEMPLATE.contains(&format!("data-panel-id=\"{panel_id}\"")),
                "settings.html missing canonical panel: {panel_id}"
            );
        }

        // 2. Zero XSS sinks, zero dead placeholder hrefs, zero dead legacy hydration fan-out
        for forbidden in [
            "innerHTML",
            "outerHTML",
            "insertAdjacentHTML",
            "document.write(",
            "eval(",
            "href=\"#\"",
            "href='#'",
            "javascript:",
            "function hydrateAllLivePanels",
        ] {
            assert!(
                !TEMPLATE.contains(forbidden),
                "settings.html violates zero-defect guard (forbidden token found): {forbidden}"
            );
        }

        // 3. Zero colored left/top accent border rails on cards/banners/rows
        for line in TEMPLATE.lines() {
            let trimmed = line.trim();
            if (trimmed.contains("border-left:") || trimmed.contains("border-top:"))
                && trimmed.contains("--sig-")
            {
                panic!("settings.html must not use colored left/top accent rail: {trimmed}");
            }
        }

        // 4. Wave 10 final hardening markers (reduced-motion shimmer guard + auto-remask)
        for marker in [
            "function isReducedMotionActive()",
            "function scheduleWebhookAutoRemask()",
            "if (isReducedMotionActive()) return;",
            "data-iam-subtab=\"iam-assignments\"",
            "data-iam-subtab=\"iam-requests\"",
            "id=\"slIamAssignUserBtn\"",
            "id=\"slIamAssignStewardBtn\"",
            "id=\"slIamReqSubmitBtn\"",
            "id=\"slIamStewardTable\"",
        ] {
            assert!(
                TEMPLATE.contains(marker),
                "settings.html missing Wave 10 / IAM B-option contract marker: {marker}"
            );
        }
        assert!(
            !TEMPLATE.contains("data-sl-nav=\"settings-iam\"><span>사용자 · 권한</span><span class=\"sl-nav-ro\">조회</span>"),
            "settings-iam nav item must not be marked read-only now that user/role/steward management is live"
        );
    }

    #[tokio::test]
    async fn settings_iam_b_option_full_user_request_and_assignment_contracts() {
        let app = build_router(offline_state());

        // 1. Break-Glass console role assignment must be rejected (422)
        let bg_req = Request::builder()
            .method("POST")
            .uri("/api/v4/settings/iam/users")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "subject_id": "ops@company.com",
                    "role": "BreakGlass",
                    "justification": "Attempting forbidden break-glass role assignment via console"
                })
                .to_string(),
            ))
            .expect("build breakglass req");
        let resp = app.clone().oneshot(bg_req).await.expect("oneshot");
        assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);

        // 2. Self-escalation to Owner must be blocked (403)
        let self_esc = Request::builder()
            .method("POST")
            .uri("/api/v4/settings/iam/users")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "subject_id": "alice@company.com",
                    "actor_subject_id": "alice@company.com",
                    "role": "Owner",
                    "justification": "Self escalating my own account to owner role"
                })
                .to_string(),
            ))
            .expect("build self-esc req");
        let resp = app.clone().oneshot(self_esc).await.expect("oneshot");
        assert_eq!(resp.status(), StatusCode::FORBIDDEN);

        // 3. Valid user/group role assignment succeeds (200)
        let ok_user = Request::builder()
            .method("POST")
            .uri("/api/v4/settings/iam/users")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "subject_id": "sre.lead@company.com",
                    "display_name": "김운영",
                    "principal_kind": "user",
                    "role": "Approver",
                    "scope": "subscription",
                    "justification": "프로덕션 온콜 교대 승인자 권한 부여 및 감사 기록",
                    "actor_subject_id": "owner@company.com"
                })
                .to_string(),
            ))
            .expect("build ok user req");
        let resp = app.clone().oneshot(ok_user).await.expect("oneshot");
        assert_eq!(resp.status(), StatusCode::OK);

        // 4. Access request with <20 char reason is rejected (422), valid >=20 char succeeds (200)
        let short_req = Request::builder()
            .method("POST")
            .uri("/api/v4/settings/iam/requests")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "requester_subject_id": "park@company.com",
                    "requested_role": "Approver",
                    "reason": "너무 짧음"
                })
                .to_string(),
            ))
            .expect("build short req");
        let resp = app.clone().oneshot(short_req).await.expect("oneshot");
        assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);

        let ok_req = Request::builder()
            .method("POST")
            .uri("/api/v4/settings/iam/requests")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "requester_subject_id": "park@company.com",
                    "target_subject_id": "oncall@company.com",
                    "requested_role": "Approver",
                    "scope": "rg-prod-kr",
                    "reason": "주말 온콜 교대 기간 동안 AKS 복구 조치 승인자 권한이 필요합니다."
                })
                .to_string(),
            ))
            .expect("build ok access req");
        let resp = app.clone().oneshot(ok_req).await.expect("oneshot");
        assert_eq!(resp.status(), StatusCode::OK);

        // 5. Invalid pantheon agent rejected (422); valid 15-pantheon steward assignment succeeds (200)
        let bad_agent = Request::builder()
            .method("POST")
            .uri("/api/v4/settings/iam/assignments")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "agent": "UnknownAgent",
                    "duty": "primary",
                    "assignee_id": "sre@company.com",
                    "justification": "Testing pantheon whitelist guard"
                })
                .to_string(),
            ))
            .expect("build bad agent req");
        let resp = app.clone().oneshot(bad_agent).await.expect("oneshot");
        assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);

        let ok_assign = Request::builder()
            .method("POST")
            .uri("/api/v4/settings/iam/assignments")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "agent": "Thor",
                    "duty": "backup",
                    "assignee_id": "backup.sre@company.com",
                    "assignee_name": "이예비",
                    "role": "Approver",
                    "justification": "Thor 격리 실행기 단일 담당 해소를 위한 예비 담당자 배정"
                })
                .to_string(),
            ))
            .expect("build ok assign req");
        let resp = app.clone().oneshot(ok_assign).await.expect("oneshot");
        assert_eq!(resp.status(), StatusCode::OK);
    }

    #[test]
    fn settings_enrichment_fills_empty_and_zero_upstream_fields_without_overwriting_populated_values()
    {
        // 1. General: upstream zero counts & empty arrays are enriched, while populated fields & bools stay intact.
        let mut general_up = json!({
            "locale": "en",
            "execution_authority": false,
            "briefing_runs": 0,
            "conversations": 0,
            "memories": [],
            "policies": 0
        });
        let general_db = json!({
            "locale": "ko",
            "execution_authority": true,
            "environment": "local-dev",
            "briefing_runs": [{ "timezone": "Asia/Seoul", "subscription_count": 2 }],
            "conversations": [{ "delivery_id": "d-1" }, { "delivery_id": "d-2" }],
            "memories": [{ "memory_id": "m-1", "scope": "resource" }],
            "policies": [{ "policy_id": "p-1" }, { "policy_id": "p-2" }, { "policy_id": "p-3" }]
        });
        assert!(enrich_json_value(&mut general_up, &general_db));
        assert_eq!(general_up.get("locale"), Some(&json!("en")));
        assert_eq!(general_up.get("execution_authority"), Some(&json!(false)));
        assert_eq!(general_up.get("environment"), Some(&json!("local-dev")));
        assert_eq!(general_up.get("briefing_runs"), Some(&json!(1)));
        assert_eq!(general_up.get("conversations"), Some(&json!(2)));
        assert_eq!(
            general_up
                .get("memories")
                .and_then(Value::as_array)
                .map(Vec::len),
            Some(1)
        );
        assert_eq!(general_up.get("policies"), Some(&json!(3)));

        // 2. Models: empty upstream arrays enriched from local resolved-models projection without leaking secrets/endpoints.
        let mut models_up = json!({
            "capabilities": [],
            "endpoint_inventory": [],
            "model_routing": [],
            "narrator": { "effective": null, "candidates": [] }
        });
        let local_models = json!({
            "region": "koreacentral",
            "capabilities": [{ "name": "t1.judge", "family": "gpt-5.4-mini", "status": "resolved" }],
            "endpoint_inventory": [{ "deployment": "narrator-gpt-5-4-mini", "role": "narrator", "status": "available" }],
            "model_routing": [{ "capability": "t1.judge", "status": "resolved" }],
            "narrator": {
                "effective": "narrator-gpt-5-4-mini",
                "candidates": [{ "deployment": "narrator-gpt-5-4-mini", "status": "available" }]
            }
        });
        assert!(models_needs_resolved_enrichment(&models_up));
        assert!(enrich_json_value(&mut models_up, &local_models));
        assert!(!models_needs_resolved_enrichment(&models_up));
        assert_eq!(
            models_up
                .get("capabilities")
                .and_then(Value::as_array)
                .map(Vec::len),
            Some(1)
        );
        assert_eq!(
            models_up.pointer("/narrator/effective").and_then(Value::as_str),
            Some("narrator-gpt-5-4-mini")
        );

        // 3. Populated upstream arrays must never be overwritten by fallback data.
        let mut populated_models = json!({
            "region": "eastus2",
            "capabilities": [{ "name": "upstream-only-cap", "status": "resolved" }],
            "endpoint_inventory": [{ "deployment": "upstream-dep" }],
            "model_routing": [{ "capability": "upstream-only-cap" }],
            "narrator": {
                "effective": "upstream-narrator",
                "candidates": [{ "deployment": "upstream-dep", "status": "available" }]
            }
        });
        assert!(!models_needs_resolved_enrichment(&populated_models));
        assert!(!enrich_json_value(&mut populated_models, &local_models));
        assert_eq!(
            populated_models
                .pointer("/capabilities/0/name")
                .and_then(Value::as_str),
            Some("upstream-only-cap")
        );
    }

    #[test]
    fn loopback_settings_writes_enables_local_only_and_blocks_remote_hosts() {
        let mut local_db = crate::db::DbHandle::from_dsn_opt(
            Some("postgres://fdai:pass@127.0.0.1:5432/fdai"),
            false,
        );
        assert!(!local_db.mutations_allowed());
        assert!(!local_db.settings_mutations_allowed());
        local_db.enable_loopback_settings_writes();
        assert!(!local_db.mutations_allowed());
        assert!(local_db.settings_mutations_allowed());

        let mut remote_db = crate::db::DbHandle::from_dsn_opt(
            Some("postgres://fdai:pass@prod-pg.example.com:5432/fdai"),
            false,
        );
        remote_db.enable_loopback_settings_writes();
        assert!(!remote_db.mutations_allowed());
        assert!(!remote_db.settings_mutations_allowed());
    }

    #[tokio::test]
    async fn settings_models_deployments_and_memory_create_enforce_validation_and_secret_guards() {
        let app = build_router(offline_state());

        // 1. Model deployment registration validates publisher/family/deployment_name/tier/role
        let bad_pub = HttpRequest::builder()
            .method("POST")
            .uri("/api/v4/settings/models/deployments")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "publisher": "unknown_vendor",
                    "family": "foo",
                    "deployment_name": "foo-prod",
                    "tier": "T2",
                    "capability_role": "verifier"
                })
                .to_string(),
            ));
        assert!(bad_pub.is_ok());
        if let Ok(req) = bad_pub {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        }

        let good_dep = HttpRequest::builder()
            .method("POST")
            .uri("/api/v4/settings/models/deployments")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "publisher": "Anthropic",
                    "family": "claude-sonnet-4.5",
                    "deployment_name": "claude-sonnet-45-verify",
                    "tier": "T2",
                    "capability_role": "t2.reasoner.verifier",
                    "sku": "GlobalStandard",
                    "capacity_tpm": 80000
                })
                .to_string(),
            ));
        assert!(good_dep.is_ok());
        if let Ok(req) = good_dep {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::OK);
            let body = read_json(resp).await;
            assert_eq!(
                body.as_ref().and_then(|v| v.get("validated")).and_then(Value::as_bool),
                Some(true)
            );
            assert_eq!(
                body.as_ref()
                    .and_then(|v| v.pointer("/deployment/publisher"))
                    .and_then(Value::as_str),
                Some("Anthropic")
            );
        }

        // 2. Delete deployment rejects invalid id format
        let bad_del = HttpRequest::builder()
            .method("POST")
            .uri("/api/v4/settings/models/deployments/delete")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({ "deployment_id": "bad id with spaces", "confirmed": true }).to_string(),
            ));
        assert!(bad_del.is_ok());
        if let Ok(req) = bad_del {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        }

        // 3. Approved cross-provider catalog ensures T2 verifier always has non-OpenAI candidates
        let mut models_val = json!({
            "models": [
                { "provider": "OpenAI", "family": "gpt-5.4", "deployment_name": "gpt-54", "tier": "T2", "role": "primary" }
            ],
            "capabilities": [],
            "t2_model_policy": { "primary_candidates": [], "secondary_candidates": [] }
        });
        merge_models_catalog_and_verifiers(&mut models_val);
        let secondary_cands = models_val
            .pointer("/t2_model_policy/secondary_candidates")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert!(
            secondary_cands.iter().any(|m| {
                m.get("publisher").and_then(Value::as_str) == Some("Anthropic")
                    && m.get("catalog_status").and_then(Value::as_str) == Some("approved-catalog")
            }),
            "approved cross-provider T2 verifier candidate must be merged"
        );

        // 4. Memory create blocks secrets/tokens and accepts valid operational reference
        let secret_mem = HttpRequest::builder()
            .method("POST")
            .uri("/api/v4/settings/memory")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "scope": "subscription",
                    "scope_ref": "subscription",
                    "body": "API key sk-1234567890abcdefghijklmnop for deployment",
                    "ttl_days": 30
                })
                .to_string(),
            ));
        assert!(secret_mem.is_ok());
        if let Ok(req) = secret_mem {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
        }

        let good_mem = HttpRequest::builder()
            .method("POST")
            .uri("/api/v4/settings/memory")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "scope": "resource-group",
                    "scope_ref": "rg-fdai-ci-workers-wus3",
                    "body": "CI worker pool maintenance runs every Tuesday 03:00 UTC.",
                    "ttl_days": 30
                })
                .to_string(),
            ));
        assert!(good_mem.is_ok());
        if let Ok(req) = good_mem {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::OK);
            let body = read_json(resp).await;
            assert_eq!(
                body.as_ref()
                    .and_then(|v| v.get("execution_authority"))
                    .and_then(Value::as_bool),
                Some(false)
            );
            assert_eq!(
                body.as_ref()
                    .and_then(|v| v.pointer("/item/scope_ref"))
                    .and_then(Value::as_str),
                Some("rg-fdai-ci-workers-wus3")
            );
        }
    }

    #[tokio::test]
    async fn settings_models_arm_provision_and_t1_probe_enforce_governance_bounds() {
        let app = build_router(offline_state());

        // 1. Provision plan rejects invalid tier_scope
        let bad_scope = HttpRequest::builder()
            .method("POST")
            .uri("/api/v4/settings/models/provision/plan")
            .header("content-type", "application/json")
            .body(Body::from(json!({ "tier_scope": "invalid_tier" }).to_string()));
        assert!(bad_scope.is_ok());
        if let Ok(req) = bad_scope {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        }

        // 2. Provision apply requires explicit confirmed=true
        let unconfirmed = HttpRequest::builder()
            .method("POST")
            .uri("/api/v4/settings/models/provision/apply")
            .header("content-type", "application/json")
            .body(Body::from(json!({ "tier_scope": "t1_all", "confirmed": false }).to_string()));
        assert!(unconfirmed.is_ok());
        if let Ok(req) = unconfirmed {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        }

        // 3. T1 probe config enforces 30..=3600s interval bounds
        let bad_iv = HttpRequest::builder()
            .method("PATCH")
            .uri("/api/v4/settings/models/t1-probe")
            .header("content-type", "application/json")
            .body(Body::from(json!({ "enabled": true, "interval_seconds": 5 }).to_string()));
        assert!(bad_iv.is_ok());
        if let Ok(req) = bad_iv {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        }

        let good_iv = HttpRequest::builder()
            .method("PATCH")
            .uri("/api/v4/settings/models/t1-probe")
            .header("content-type", "application/json")
            .body(Body::from(json!({ "enabled": true, "interval_seconds": 180 }).to_string()));
        assert!(good_iv.is_ok());
        if let Ok(req) = good_iv {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::OK);
            let body = read_json(resp).await;
            assert_eq!(
                body.as_ref().and_then(|v| v.pointer("/config/interval_seconds")).and_then(Value::as_u64),
                Some(180)
            );
        }

        // 4. Provision jobs endpoint returns 200
        let jobs_req = HttpRequest::builder()
            .method("GET")
            .uri("/api/v4/settings/models/provision/jobs")
            .body(Body::empty());
        assert!(jobs_req.is_ok());
        if let Ok(req) = jobs_req {
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::OK);
        }
    }

    #[test]
    fn settings_wave8_hardening_invariants() {
        // W8-113: Zero-defect contract remains intact
        for forbidden in [
            "innerHTML",
            "href=\"#\"",
            "href='#'",
            "dashed",
            "function hydrateAllLivePanels",
        ] {
            assert!(
                !TEMPLATE.contains(forbidden),
                "settings template must preserve zero-defect contract (forbidden: {forbidden})"
            );
        }

        // W8-112: Zero em-dash (U+2014) in settings templates/styles/scripts
        assert!(
            !TEMPLATE.contains('\u{2014}'),
            "settings template must not contain em-dash (U+2014); use plain punctuation"
        );

        // W8-111: Every text/search/url/email/number <input> must declare maxlength
        let mut cursor = TEMPLATE;
        while let Some(idx) = cursor.find("<input") {
            let rest = &cursor[idx..];
            let Some(end) = rest.find('>') else {
                break;
            };
            let tag = &rest[..=end];
            let non_text_type = tag.contains("type=\"checkbox\"")
                || tag.contains("type=\"radio\"")
                || tag.contains("type=\"file\"")
                || tag.contains("type=\"hidden\"");
            if !non_text_type {
                assert!(
                    tag.contains("maxlength="),
                    "settings <input> missing maxlength attribute: {tag}"
                );
            }
            cursor = &rest[end + 1..];
        }

        // W8-114..W8-119: Wave 8 shared primitive bindings & small-target height floor
        for marker in [
            "min-height: 28px;",
            "fdaiAnnounce",
            "fdai-copy-chip",
            "data-fdai-nav-row=\"1\"",
            "fdaiUnsavedGuard",
            "data-fdai-reltime",
            "fdai-empty-elegant",
        ] {
            assert!(
                TEMPLATE.contains(marker),
                "settings template missing Wave 8 invariant marker: {marker}"
            );
        }
    }
}
