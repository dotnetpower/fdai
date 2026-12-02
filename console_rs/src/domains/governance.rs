//! Domain 4: 거버넌스 (`governance`, 13 panels).
//! Owned by the `governance` domain stream.
//!
//! Pure-Rust Axum handlers bridging the 13 Governance workbench panels with
//! `services_rs/operator-service` while preserving fail-closed, read-only,
//! and `not-measured` (never fabricating `0` when offline/uncollected) semantics.

use axum::{
    extract::{DefaultBodyLimit, Path as AxumPath, RawQuery, State},
    handler::Handler,
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{delete, get, patch, post},
    Json, Router,
};
use serde_json::{json, Value};
use std::sync::{OnceLock, RwLock};
use std::time::Instant;

struct RulesListCacheEntry {
    fetched_at: Instant,
    is_postgres: bool,
    endpoint: String,
    payload: Value,
}

const RULES_LIST_CACHE_TTL_SECS: u64 = 20;
const RULES_LIST_CACHE_MAX_ENTRIES: usize = 32;

static RULES_LIST_CACHE: OnceLock<RwLock<HashMap<String, RulesListCacheEntry>>> = OnceLock::new();
static RULES_LIST_SINGLEFLIGHT: OnceLock<
    tokio::sync::Mutex<HashMap<String, std::sync::Arc<tokio::sync::Mutex<()>>>>,
> = OnceLock::new();

fn rules_list_cache() -> &'static RwLock<HashMap<String, RulesListCacheEntry>> {
    RULES_LIST_CACHE.get_or_init(|| RwLock::new(HashMap::new()))
}

async fn acquire_rules_singleflight_lock(key: &str) -> std::sync::Arc<tokio::sync::Mutex<()>> {
    let map_lock = RULES_LIST_SINGLEFLIGHT.get_or_init(|| tokio::sync::Mutex::new(HashMap::new()));
    let mut map = map_lock.lock().await;
    if map.len() > RULES_LIST_CACHE_MAX_ENTRIES * 2 {
        map.retain(|_, v| std::sync::Arc::strong_count(v) > 1);
    }
    std::sync::Arc::clone(
        map.entry(key.to_string())
            .or_insert_with(|| std::sync::Arc::new(tokio::sync::Mutex::new(()))),
    )
}

fn rules_cache_key(path: &str, auth: Option<&str>) -> String {
    let mut h1: u64 = 0xcbf29ce484222325;
    let mut h2: u64 = 0x9e3779b97f4a7c15;
    let tag: u8 = match auth {
        None => 0,
        Some(_) => 1,
    };
    let len = auth.map_or(0usize, str::len);
    h1 ^= u64::from(tag);
    h1 = h1.wrapping_mul(0x100000001b3);
    h2 ^= len as u64;
    h2 = h2.wrapping_mul(0x94d049bb133111eb);
    if let Some(a) = auth {
        for b in a.as_bytes() {
            h1 ^= u64::from(*b);
            h1 = h1.wrapping_mul(0x100000001b3);
            h2 = h2.rotate_left(7) ^ u64::from(*b);
            h2 = h2.wrapping_mul(0x94d049bb133111eb);
        }
    }
    format!("{path}\u{0}{tag}:{len}:{h1:016x}{h2:016x}")
}

fn evict_stale_rules_list_cache(guard: &mut HashMap<String, RulesListCacheEntry>) {
    guard.retain(|_, entry| entry.fetched_at.elapsed().as_secs() < RULES_LIST_CACHE_TTL_SECS);
    while guard.len() >= RULES_LIST_CACHE_MAX_ENTRIES {
        if let Some(oldest_key) = guard
            .iter()
            .min_by_key(|(_, entry)| entry.fetched_at)
            .map(|(k, _)| k.clone())
        {
            guard.remove(&oldest_key);
        } else {
            break;
        }
    }
}

fn is_exact_loopback_host(origin: &str) -> bool {
    let low = origin.trim().to_ascii_lowercase();
    let rest = if let Some(r) = low.strip_prefix("http://") {
        r
    } else if let Some(r) = low.strip_prefix("https://") {
        r
    } else {
        return false;
    };
    if rest.is_empty() || rest.contains('@') {
        return false;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = if authority.starts_with('[') {
        // IPv6 literal such as [::1] or [::1]:5290
        match authority.find(']') {
            Some(end) => {
                let after = &authority[end + 1..];
                if !after.is_empty()
                    && (!after.starts_with(':')
                        || !after[1..].chars().all(|c| c.is_ascii_digit()))
                {
                    return false;
                }
                &authority[..=end]
            }
            None => return false,
        }
    } else {
        match authority.split_once(':') {
            Some((h, port)) => {
                if port.is_empty() || !port.chars().all(|c| c.is_ascii_digit()) {
                    return false;
                }
                h
            }
            None => authority,
        }
    };
    matches!(host, "127.0.0.1" | "localhost" | "[::1]")
}

fn is_loopback_origin(origin: &str) -> bool {
    is_exact_loopback_host(origin)
}

/// Cross-site CSRF guard for governance mutation routes (`RT-GOV-01`).
fn validate_same_origin_mutation(headers: &HeaderMap) -> Result<(), &'static str> {
    if let Some(sfs) = headers
        .get("sec-fetch-site")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_ascii_lowercase())
    {
        if sfs == "cross-site" {
            return Err("cross-site mutation requests are forbidden");
        }
    }
    if let Some(origin) = headers
        .get(axum::http::header::ORIGIN)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if origin.eq_ignore_ascii_case("null") {
            return Err("null origin mutation requests are forbidden");
        }
        let host_match = headers
            .get(axum::http::header::HOST)
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|h| !h.is_empty())
            .is_some_and(|host| {
                let low = origin.to_ascii_lowercase();
                let h_low = host.to_ascii_lowercase();
                low == format!("http://{h_low}") || low == format!("https://{h_low}")
            });
        if !host_match && !is_loopback_origin(origin) {
            return Err("cross-origin mutation requests are forbidden");
        }
    } else if let Some(referer) = headers
        .get(axum::http::header::REFERER)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let ref_origin = referer
            .split_once("://")
            .map(|(scheme, rest)| {
                let auth = rest.split(['/', '?', '#']).next().unwrap_or("");
                format!("{}://{}", scheme.to_ascii_lowercase(), auth.to_ascii_lowercase())
            })
            .unwrap_or_default();
        let host_match = headers
            .get(axum::http::header::HOST)
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|h| !h.is_empty())
            .is_some_and(|host| {
                let h_low = host.to_ascii_lowercase();
                ref_origin == format!("http://{h_low}") || ref_origin == format!("https://{h_low}")
            });
        if ref_origin.is_empty() || (!host_match && !is_loopback_origin(&ref_origin)) {
            return Err("cross-origin referer mutation requests are forbidden");
        }
    }
    Ok(())
}

fn sanitize_interview_responder(headers: &HeaderMap, raw: Option<&str>) -> String {
    let header_actor = headers
        .get("x-fdai-actor")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let candidate = header_actor.or_else(|| raw.map(str::trim).filter(|s| !s.is_empty()));
    let Some(val) = candidate else {
        return "console-operator".to_string();
    };
    let cleaned: String = val
        .chars()
        .filter(|c| !c.is_control() && (c.is_alphanumeric() || matches!(*c, '-' | '_' | '.' | '@' | ':' | ' ')))
        .take(96)
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "console-operator".to_string()
    } else {
        trimmed.to_string()
    }
}

fn invalidate_rules_list_cache() {
    if let Ok(mut guard) = rules_list_cache().write() {
        guard.clear();
    }
    gov_repo::invalidate_rule_enrichment_cache();
}

const MAX_AUTH_HEADER_BYTES: usize = 4096;
const MAX_RAW_QUERY_BYTES: usize = 2048;
const MAX_QUERY_PAIRS: usize = 16;
const MAX_GOVERNANCE_WRITE_BODY_BYTES: usize = 64 * 1024;
const HEADER_OPERATOR_TOKEN: &str = "x-fdai-operator-token";

fn governance_error_payload(code: &str, message: &str) -> Value {
    json!({
        "code": code,
        "message": message
    })
}

/// Fail-closed authentication check for governance write routes (`GOV-RT-01`).
/// Requires a non-empty validated `Authorization` or `x-fdai-operator-token` header.
fn require_governance_mutation_auth(headers: &HeaderMap) -> Result<String, (StatusCode, Value)> {
    if let Err(msg) = validate_auth_header_strict(headers) {
        return Err((
            StatusCode::BAD_REQUEST,
            governance_error_payload("invalid_authorization_header", msg),
        ));
    }
    let has_bearer = extract_auth(headers).is_some();
    let has_op_token = headers
        .get(HEADER_OPERATOR_TOKEN)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .is_some_and(|s| !s.is_empty() && s.len() <= MAX_AUTH_HEADER_BYTES && !s.chars().any(char::is_control));
    if !has_bearer && !has_op_token {
        return Err((
            StatusCode::UNAUTHORIZED,
            governance_error_payload(
                "unauthorized_mutation_caller",
                "거버넌스 쓰기 작업에는 유효한 Authorization 또는 x-fdai-operator-token 인증 헤더가 필요합니다.",
            ),
        ));
    }
    let actor = headers
        .get("x-fdai-actor")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| {
            !s.is_empty()
                && s.len() <= 120
                && s.chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '@' | ':'))
        })
        .unwrap_or("authenticated-console-operator")
        .to_string();
    Ok(actor)
}

fn should_fetch_live_shield_outcomes(
    params: &HashMap<String, String>,
    rule_id: Option<&str>,
) -> bool {
    if let Some(rid) = rule_id {
        return rid.trim().to_ascii_lowercase().starts_with("sub-shield.")
            || gov_repo::find_subscription_shield_rule(rid).is_some();
    }
    if let Some(cat) = params.get("category") {
        let c = cat.trim().to_ascii_lowercase();
        if !c.is_empty() && c != "all" && c != "security" && c != "보안" {
            return false;
        }
    }
    if let Some(fw) = params.get("framework").or_else(|| params.get("source")) {
        let f = fw.trim().to_ascii_lowercase();
        if !f.is_empty()
            && f != "all"
            && !f.contains("subscription-shield")
            && !f.contains("subscription_shield")
        {
            return false;
        }
    }
    true
}

fn is_mandatory_rule_severity(severity: &str) -> bool {
    let norm = severity.trim().to_ascii_lowercase();
    matches!(
        norm.as_str(),
        "critical" | "high" | "sev1" | "sev2" | "p0" | "p1" | "긴급" | "높음"
    )
}

fn is_safe_rule_id(rule_id: &str) -> bool {
    !rule_id.is_empty()
        && rule_id.len() <= 160
        && rule_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'))
}

fn json_no_store_status(status: StatusCode, payload: Value) -> Response {
    (
        status,
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::REFERRER_POLICY, "no-referrer"),
            (header::VARY, "Authorization"),
        ],
        Json(payload),
    )
        .into_response()
}

fn validate_auth_header_strict(headers: &HeaderMap) -> Result<(), &'static str> {
    if let Some(val) = headers.get(header::AUTHORIZATION) {
        let bytes = val.as_bytes();
        if bytes.len() > MAX_AUTH_HEADER_BYTES {
            return Err("authorization header exceeds maximum length");
        }
        if bytes.iter().any(|&b| b < 0x20 || b == 0x7f) {
            return Err("authorization header contains forbidden control characters");
        }
    }
    Ok(())
}

fn validate_security_cves_query(raw_query: Option<&str>) -> Result<(), &'static str> {
    if let Some(raw) = raw_query {
        if raw.len() > MAX_RAW_QUERY_BYTES {
            return Err("query string exceeds maximum allowed length");
        }
        for pair in raw.split('&').filter(|p| !p.is_empty()) {
            let (key, val) = match pair.split_once('=') {
                Some((k, v)) => (k, Some(v)),
                None => (pair, None),
            };
            if has_forbidden_query_sequence(key, false) {
                return Err("query string contains forbidden control or path traversal sequence");
            }
            let allow_encoded_slash = matches!(
                key,
                "root" | "resource_id" | "target" | "scope" | "resource_type" | "search" | "q"
            );
            if let Some(v) = val {
                if has_forbidden_query_sequence(v, allow_encoded_slash) {
                    return Err("query string contains forbidden control or path traversal sequence");
                }
            }
        }
    }
    Ok(())
}

fn validate_security_filter_enums(params: &HashMap<String, String>) -> Result<(), &'static str> {
    if let Some(sev) = params.get("severity") {
        let s = sev.trim().to_ascii_lowercase();
        if !matches!(s.as_str(), "" | "all" | "critical" | "high" | "medium" | "low") {
            return Err("invalid severity filter value");
        }
    }
    if let Some(exp) = params.get("exploit") {
        let e = exp.trim().to_ascii_lowercase();
        if !matches!(
            e.as_str(),
            "" | "all"
                | "exploited"
                | "publicly_disclosed"
                | "exploitation_more_likely"
                | "exploitation_less_likely"
                | "exploitation_unlikely"
                | "unproven"
        ) {
            return Err("invalid exploit filter value");
        }
    }
    if let Some(pri) = params.get("priority") {
        let p = pri.trim().to_ascii_uppercase();
        if !matches!(p.as_str(), "" | "ALL" | "P0" | "P1" | "P2" | "P3") {
            return Err("invalid priority filter value");
        }
    }
    if let Some(rt) = params.get("runtime_only") {
        let r = rt.trim().to_ascii_lowercase();
        if !matches!(r.as_str(), "" | "0" | "1" | "true" | "false" | "yes" | "no") {
            return Err("invalid runtime_only filter value");
        }
    }
    if let Some(lim) = params.get("limit") {
        let parsed = lim
            .trim()
            .parse::<usize>()
            .map_err(|_| "limit must be a positive integer")?;
        if parsed == 0 || parsed > 300 {
            return Err("limit must be between 1 and 300");
        }
    }
    if let Some(off) = params.get("offset") {
        let parsed = off
            .trim()
            .parse::<usize>()
            .map_err(|_| "offset must be a non-negative integer")?;
        if parsed > 100_000 {
            return Err("offset exceeds maximum bound");
        }
    }
    if let Some(q) = params.get("search").or_else(|| params.get("q")) {
        if q.len() > 200 || q.chars().any(char::is_control) {
            return Err("search query exceeds length bound or contains control characters");
        }
    }
    Ok(())
}

use crate::{
    repos::governance as gov_repo,
    upstream::UpstreamOutcome,
    AppState,
};
use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn percent_decode_component(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0_usize;
    while i < bytes.len() {
        if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
        } else if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                let decoded = (hi << 4) | lo;
                if decoded >= 0x20 && decoded != 0x7f {
                    out.push(decoded);
                }
                i += 3;
                continue;
            }
            out.push(bytes[i]);
            i += 1;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| raw.to_string())
}

fn parse_query_params(raw_query: Option<&str>) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let Some(raw) = raw_query else {
        return map;
    };
    if raw.len() > MAX_RAW_QUERY_BYTES {
        return map;
    }
    for pair in raw.split('&').take(MAX_QUERY_PAIRS) {
        if pair.is_empty() || pair.len() > 512 {
            continue;
        }
        if let Some((k, v)) = pair.split_once('=') {
            let key = k.trim();
            if key.is_empty() || key.len() > 64 {
                continue;
            }
            let decoded = percent_decode_component(v);
            let trimmed = decoded.trim();
            if !trimmed.is_empty() && !trimmed.chars().any(char::is_control) {
                map.insert(key.to_string(), trimmed.chars().take(256).collect());
            }
        }
    }
    map
}

fn query_usize(params: &HashMap<String, String>, key: &str) -> Option<usize> {
    params.get(key).and_then(|s| s.parse::<usize>().ok())
}

fn is_repo_measured(payload: &Value) -> bool {
    payload
        .get("measurement_status")
        .and_then(Value::as_str)
        == Some("measured")
}

fn mutation_idempotency_key(headers: &HeaderMap, prefix: &str) -> String {
    if let Some(raw) = headers
        .get("x-idempotency-key")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 128 && !s.chars().any(char::is_control))
    {
        return raw.to_string();
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{prefix}-{nanos}")
}

#[cfg(test)]
const TEMPLATE: &str = crate::template_loader::EMBEDDED_GOVERNANCE;

const PANELS: [&str; 15] = [
    "rules",
    "trust-routing",
    "ontology",
    "scope",
    "architecture",
    "blast-radius",
    "promotion-gates",
    "change-policies",
    "workflow-builder",
    "automation-blueprints",
    "knowledge",
    "github",
    "gitlab",
    "azure-devops",
    "documents",
];

const API_ENDPOINTS: [&str; 16] = [
    "/api/v4/governance/summary",
    "/api/v4/governance/rules",
    "/api/v4/governance/rules/findings-summary",
    "/api/v4/governance/ontology/graph",
    "/api/v4/governance/ontology/instances",
    "/api/v4/governance/architecture",
    "/api/v4/governance/blast-radius",
    "/api/v4/governance/promotion-gates",
    "/api/v4/governance/workflows",
    "/api/v4/governance/knowledge",
    "/api/v4/governance/documents",
    "/api/v4/governance/trust-routing",
    "/api/v4/governance/scope",
    "/api/v4/governance/security/posture",
    "/api/v4/governance/security/cves",
    "/api/v4/governance/security/unknown-vulns",
];

pub fn panel_ids() -> &'static [&'static str] {
    &PANELS
}

pub fn api_endpoints() -> &'static [&'static str] {
    &API_ENDPOINTS
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/governance", get(page_governance))
        .route("/api/v4/governance/summary", get(api_governance_summary))
        .route("/api/v4/governance/rules", get(api_governance_rules))
        .route(
            "/api/v4/governance/rules/{rule_id}",
            get(api_governance_rule_detail),
        )
        .route(
            "/api/v4/governance/rules/{rule_id}/activation",
            patch(
                api_governance_rule_activation_toggle
                    .layer(DefaultBodyLimit::max(MAX_GOVERNANCE_WRITE_BODY_BYTES)),
            ),
        )
        .route(
            "/api/v4/governance/rules/{rule_id}/request-verify",
            post(
                api_governance_rule_request_verify
                    .layer(DefaultBodyLimit::max(MAX_GOVERNANCE_WRITE_BODY_BYTES)),
            ),
        )
        .route(
            "/api/v4/governance/rules/enforce-mandatory",
            post(
                api_governance_rules_enforce_mandatory
                    .layer(DefaultBodyLimit::max(MAX_GOVERNANCE_WRITE_BODY_BYTES)),
            ),
        )
        .route(
            "/api/v4/governance/rules/findings-summary",
            get(api_governance_rules_findings_summary),
        )
        .route(
            "/api/v4/governance/assessments/interviews",
            get(api_governance_assessment_interviews_list).post(
                api_governance_assessment_interviews_save
                    .layer(DefaultBodyLimit::max(MAX_GOVERNANCE_WRITE_BODY_BYTES)),
            ),
        )
        .route(
            "/api/v4/governance/interviews/queue",
            get(api_governance_interviews_queue),
        )
        .route(
            "/api/v4/governance/exemptions",
            get(api_governance_exemptions_list).post(
                api_governance_exemptions_create
                    .layer(DefaultBodyLimit::max(MAX_GOVERNANCE_WRITE_BODY_BYTES)),
            ),
        )
        .route(
            "/api/v4/governance/exemptions/{exemption_id}",
            delete(api_governance_exemptions_revoke),
        )
        .route(
            "/api/v4/governance/rules/candidates",
            get(api_governance_rule_candidates_list).post(
                api_governance_rule_candidates_register
                    .layer(DefaultBodyLimit::max(MAX_GOVERNANCE_WRITE_BODY_BYTES)),
            ),
        )
        .route(
            "/api/v4/governance/rules/candidates/{candidate_id}/promote",
            post(api_governance_rule_candidates_promote)
                .layer(DefaultBodyLimit::max(MAX_GOVERNANCE_WRITE_BODY_BYTES)),
        )
        .route(
            "/api/v4/governance/ontology/graph",
            get(api_governance_ontology_graph),
        )
        .route(
            "/api/v4/governance/ontology/instances",
            get(api_governance_ontology_instances),
        )
        .route(
            "/api/v4/governance/ontology/instances/states",
            get(api_governance_ontology_instances_states),
        )
        .route(
            "/api/v4/governance/ontology/instances/explore",
            get(api_governance_ontology_instances_explore),
        )
        .route(
            "/api/v4/governance/ontology/lineage",
            get(api_governance_ontology_lineage),
        )
        .route(
            "/api/v4/governance/ontology/lineage/graph",
            get(api_governance_ontology_lineage_graph),
        )
        .route(
            "/api/v4/governance/architecture",
            get(api_governance_architecture),
        )
        .route(
            "/api/v4/governance/blast-radius",
            get(api_governance_blast_radius),
        )
        .route(
            "/api/v4/governance/promotion-gates",
            get(api_governance_promotion_gates),
        )
        .route(
            "/api/v4/governance/workflows",
            get(api_governance_workflows),
        )
        .route(
            "/api/v4/governance/workflows/validate",
            post(
                api_governance_workflows_validate
                    .layer(DefaultBodyLimit::max(64 * 1024)),
            ),
        )
        .route(
            "/api/v4/governance/workflows/drafts",
            post(
                api_governance_workflows_draft_save
                    .layer(DefaultBodyLimit::max(64 * 1024)),
            ),
        )
        .route(
            "/api/v4/governance/workflows/drafts/{draft_id}",
            delete(api_governance_workflows_draft_delete),
        )
        .route(
            "/api/v4/governance/knowledge",
            get(api_governance_knowledge),
        )
        .route(
            "/api/v4/governance/knowledge/{provider}",
            get(api_governance_knowledge_provider),
        )
        .route(
            "/api/v4/governance/documents",
            get(api_governance_documents).post(
                api_governance_documents_save
                    .layer(DefaultBodyLimit::max(2 * 1024 * 1024)),
            ),
        )
        .route(
            "/api/v4/governance/documents/analyze-upload",
            post(
                api_governance_documents_analyze_upload
                    .layer(DefaultBodyLimit::max(6 * 1024 * 1024)),
            ),
        )
        .route(
            "/api/v4/governance/documents/commit-upload",
            post(
                api_governance_documents_commit_upload
                    .layer(DefaultBodyLimit::max(2 * 1024 * 1024)),
            ),
        )
        .route(
            "/api/v4/governance/documents/causal-infer",
            post(
                api_governance_documents_causal_infer
                    .layer(DefaultBodyLimit::max(256 * 1024)),
            ),
        )
        .route(
            "/api/v4/governance/documents/{doc_id}/toggle-active",
            post(
                api_governance_documents_toggle_active
                    .layer(DefaultBodyLimit::max(MAX_GOVERNANCE_WRITE_BODY_BYTES)),
            ),
        )
        .route(
            "/api/v4/governance/documents/{doc_id}/revert",
            post(
                api_governance_documents_revert
                    .layer(DefaultBodyLimit::max(MAX_GOVERNANCE_WRITE_BODY_BYTES)),
            ),
        )
        .route(
            "/api/v4/governance/documents/{doc_id}/distill",
            post(
                api_governance_documents_distill
                    .layer(DefaultBodyLimit::max(MAX_GOVERNANCE_WRITE_BODY_BYTES)),
            ),
        )
        .route(
            "/api/v4/governance/trust-routing",
            get(api_governance_trust_routing),
        )
        .route("/api/v4/governance/scope", get(api_governance_scope))
        .route(
            "/api/v4/governance/frameworks",
            get(api_governance_frameworks),
        )
        .route(
            "/api/v4/governance/security/posture",
            get(api_governance_security_posture),
        )
        .route(
            "/api/v4/governance/security/cves",
            get(api_governance_security_cves),
        )
        .route(
            "/api/v4/governance/security/unknown-vulns",
            get(api_governance_security_unknown_vulns),
        )
        .route(
            "/api/v4/governance/security/subscription-shield",
            get(api_governance_security_subscription_shield),
        )
}

async fn page_governance(State(state): State<AppState>) -> Response {
    let tpl = crate::template_loader::domain_html("governance");
    let html = crate::shell::finalize_v4_html_with_stencil(
        &tpl,
        "governance",
        "rules",
        &state.operator_url,
        json!({
            "panels": PANELS,
            "endpoints": API_ENDPOINTS,
            "execution_authority": false,
            "not_measured_never_zero": true
        }),
        state.stencil_script_tag(),
    );
    crate::shell::html_response_with_stencil_injected(html)
}

fn extract_auth(headers: &HeaderMap) -> Option<&str> {
    let raw = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)?;
    if raw.is_empty() || raw.len() > MAX_AUTH_HEADER_BYTES || raw.chars().any(char::is_control) {
        return None;
    }
    Some(raw)
}

fn has_forbidden_query_sequence(value: &str, allow_encoded_slash: bool) -> bool {
    if value
        .chars()
        .any(|c| c.is_control() || c == ' ' || c == '#' || c == '\\')
    {
        return true;
    }
    let lower = value.to_ascii_lowercase();
    if lower.contains("..")
        || lower.contains("%2e%2e")
        || lower.contains("%2e.")
        || lower.contains(".%2e")
        || lower.contains("%252e")
        || lower.contains("%252f")
        || lower.contains("%255c")
        || (!allow_encoded_slash && lower.contains("%2f"))
        || lower.contains("%5c")
        || lower.contains("%7f")
    {
        return true;
    }
    let bytes = lower.as_bytes();
    let mut i = 0_usize;
    while i + 2 < bytes.len() {
        if bytes[i] == b'%' {
            let hi = bytes[i + 1];
            let lo = bytes[i + 2];
            // Block percent-encoded ASCII control characters (%00-%1f) including CR/LF/NUL.
            if (hi == b'0' || hi == b'1') && lo.is_ascii_hexdigit() {
                return true;
            }
        }
        i += 1;
    }
    false
}

fn sanitize_query_string(raw_query: Option<&str>, allowed_keys: &[&str]) -> String {
    let Some(raw) = raw_query else {
        return String::new();
    };
    if raw.len() > MAX_RAW_QUERY_BYTES {
        return String::new();
    }
    let mut kept = Vec::new();
    for pair in raw.split('&') {
        if kept.len() >= MAX_QUERY_PAIRS {
            break;
        }
        if pair.is_empty() {
            continue;
        }
        let (key, val) = match pair.split_once('=') {
            Some((k, v)) => (k, Some(v)),
            None => (pair, None),
        };
        if !allowed_keys.contains(&key) {
            continue;
        }
        let is_resource_id_key = matches!(key, "root" | "resource_id" | "target" | "scope");
        let max_pair_len = if is_resource_id_key { 640 } else { 256 };
        if pair.len() > max_pair_len {
            continue;
        }
        let is_safe_value = val
            .map(|v| !has_forbidden_query_sequence(v, is_resource_id_key))
            .unwrap_or(true);
        if !is_safe_value {
            continue;
        }
        match val {
            Some(v) => kept.push(format!("{key}={v}")),
            None => kept.push(key.to_string()),
        }
    }
    kept.join("&")
}

fn json_no_store_response(payload: Value) -> Response {
    (
        StatusCode::OK,
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::REFERRER_POLICY, "no-referrer"),
            (header::VARY, "Authorization"),
        ],
        Json(payload),
    )
        .into_response()
}

fn build_upstream_path(base_path: &str, raw_query: Option<&str>, allowed_keys: &[&str]) -> String {
    let filtered = sanitize_query_string(raw_query, allowed_keys);
    if filtered.is_empty() {
        base_path.to_string()
    } else {
        format!("{base_path}?{filtered}")
    }
}

fn reason_for_outcome(outcome: &UpstreamOutcome) -> &'static str {
    if !outcome.reachable {
        "operator-service unreachable"
    } else if outcome.status == 401 || outcome.status == 403 {
        "operator-service authentication or RBAC authorization required"
    } else if outcome.status == 404 || outcome.status == 501 {
        "upstream governance projection endpoint not enabled"
    } else if outcome.status == 503 {
        "upstream governance collector unavailable"
    } else if outcome.status == 200 {
        "upstream returned non-JSON payload"
    } else {
        "operator-service returned non-success status"
    }
}

fn measured_envelope(endpoint: &str, payload: Value, contract: Value) -> Response {
    json_no_store_response(json!({
        "source": "operator-service",
        "domain": "governance",
        "endpoint": endpoint,
        "measurement_state": "measured",
        "measurement_status": "measured",
        "execution_authority": false,
        "auth_mode_supported": ["bearer", "local-session"],
        "no_store": true,
        "contract": contract,
        "data": payload
    }))
}

fn postgres_measured_envelope(endpoint: &str, payload: Value, contract: Value) -> Response {
    json_no_store_response(json!({
        "source": "postgres-direct",
        "domain": "governance",
        "endpoint": endpoint,
        "measurement_state": "measured",
        "measurement_status": "measured",
        "execution_authority": false,
        "auth_mode_supported": ["bearer", "local-session"],
        "no_store": true,
        "contract": contract,
        "data": payload
    }))
}

fn not_measured_response(
    state: &AppState,
    endpoint: &str,
    outcome: &UpstreamOutcome,
    contract: Value,
) -> Response {
    let reason = reason_for_outcome(outcome);
    let mut base = state
        .upstream
        .not_measured_envelope("governance", endpoint, reason);
    if let Some(obj) = base.as_object_mut() {
        obj.insert(
            "measurement_status".to_string(),
            Value::String("not-measured".to_string()),
        );
        obj.insert("execution_authority".to_string(), Value::Bool(false));
        obj.insert(
            "auth_mode_supported".to_string(),
            json!(["bearer", "local-session"]),
        );
        obj.insert("no_store".to_string(), Value::Bool(true));
        obj.insert(
            "upstream_reachable".to_string(),
            Value::Bool(outcome.reachable),
        );
        obj.insert(
            "upstream_status".to_string(),
            Value::from(outcome.status),
        );
        obj.insert("contract".to_string(), contract);
    }
    json_no_store_response(base)
}

fn is_gov_db_meta_key(key: &str) -> bool {
    matches!(
        key,
        "measurement_status"
            | "measurement_state"
            | "source"
            | "domain"
            | "panel"
            | "endpoint"
            | "reason"
    )
}

fn is_gov_enrichable_count_key(key: &str) -> bool {
    matches!(
        key,
        "count"
            | "total"
            | "total_count"
            | "source_count"
            | "catalog_documents"
            | "framework_projection_count"
            | "knowledge_chunks"
            | "link_count"
            | "object_type_count"
            | "total_resources"
            | "total_links"
    )
}

fn merge_gov_db_object(
    target: &mut serde_json::Map<String, Value>,
    db_obj: &serde_json::Map<String, Value>,
    skip_meta: bool,
) {
    for (k, db_v) in db_obj {
        if skip_meta && is_gov_db_meta_key(k) {
            continue;
        }
        if let Some(existing) = target.get_mut(k) {
            match (existing, db_v) {
                (slot @ Value::Null, _) => {
                    *slot = db_v.clone();
                }
                (Value::Array(up_arr), Value::Array(db_arr)) => {
                    if up_arr.is_empty() && !db_arr.is_empty() {
                        *up_arr = db_arr.clone();
                    }
                }
                (Value::Object(up_map), Value::Object(db_map)) => {
                    merge_gov_db_object(up_map, db_map, false);
                }
                (Value::Number(up_num), Value::Number(db_num)) => {
                    if is_gov_enrichable_count_key(k)
                        && up_num.as_i64() == Some(0)
                        && db_num.as_i64().is_some_and(|n| n > 0)
                    {
                        *up_num = db_num.clone();
                    }
                }
                _ => {}
            }
        } else {
            target.insert(k.clone(), db_v.clone());
        }
    }
}

fn enrich_ontology_explore_nodes_from_db(payload: &mut Value, db_payload: &Value) {
    if !is_repo_measured(db_payload) {
        return;
    }
    let mut db_by_id: HashMap<String, &serde_json::Map<String, Value>> = HashMap::new();
    if let Some(arr) = db_payload.get("nodes").and_then(Value::as_array) {
        for item in arr {
            if let Some(obj) = item.as_object() {
                if let Some(id) = obj.get("id").and_then(Value::as_str) {
                    db_by_id.insert(id.to_string(), obj);
                }
            }
        }
    }
    let copy_missing_fields = |dst: &mut serde_json::Map<String, Value>, src: &serde_json::Map<String, Value>| {
        for k in [
            "location",
            "resource_group",
            "subscription",
            "status",
            "operational_state",
            "availability_state",
            "provisioning_state",
            "resource_type_ko",
            "display_name",
            "updated_at",
        ] {
            let needs_fill = match dst.get(k) {
                None | Some(Value::Null) => true,
                Some(Value::String(s)) => s.trim().is_empty(),
                _ => false,
            };
            if needs_fill {
                if let Some(v) = src.get(k) {
                    let non_empty = match v {
                        Value::Null => false,
                        Value::String(s) => !s.trim().is_empty(),
                        _ => true,
                    };
                    if non_empty {
                        dst.insert(k.to_string(), v.clone());
                    }
                }
            }
        }
    };
    if let Some(up_nodes) = payload.get_mut("nodes").and_then(Value::as_array_mut) {
        for node in up_nodes.iter_mut() {
            if let Some(nobj) = node.as_object_mut() {
                if let Some(id) = nobj.get("id").and_then(Value::as_str).map(String::from) {
                    if let Some(db_node) = db_by_id.get(&id) {
                        copy_missing_fields(nobj, db_node);
                    }
                }
            }
        }
    }
    if let (Some(up_root), Some(db_root)) = (
        payload.get_mut("root").and_then(Value::as_object_mut),
        db_payload.get("root").and_then(Value::as_object),
    ) {
        copy_missing_fields(up_root, db_root);
    }
}

fn enrich_gov_payload_with_db(payload: &mut Value, db_payload: &Value) {
    if !is_repo_measured(db_payload) {
        return;
    }
    if let (Some(target), Some(db_obj)) = (payload.as_object_mut(), db_payload.as_object()) {
        merge_gov_db_object(target, db_obj, true);
    }
}

fn normalize_ontology_graph_payload(payload: &mut Value) {
    let Some(obj) = payload.as_object_mut() else {
        return;
    };
    if let Some(nodes) = obj.get_mut("nodes").and_then(Value::as_array_mut) {
        for n in nodes.iter_mut() {
            if let Some(nobj) = n.as_object_mut() {
                if !nobj.contains_key("id") {
                    if let Some(name) = nobj.get("name").and_then(Value::as_str).map(ToOwned::to_owned) {
                        nobj.insert("id".to_string(), Value::String(name));
                    }
                }
            }
        }
    }
    if let Some(edges) = obj.get_mut("edges").and_then(Value::as_array_mut) {
        for e in edges.iter_mut() {
            if let Some(eobj) = e.as_object_mut() {
                if !eobj.contains_key("source") {
                    if let Some(src) = eobj
                        .get("from_type")
                        .or_else(|| eobj.get("from_id"))
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned)
                    {
                        eobj.insert("source".to_string(), Value::String(src));
                    }
                }
                if !eobj.contains_key("target") {
                    if let Some(dst) = eobj
                        .get("to_type")
                        .or_else(|| eobj.get("to_id"))
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned)
                    {
                        eobj.insert("target".to_string(), Value::String(dst));
                    }
                }
                if !eobj.contains_key("link_type") {
                    if let Some(rel) = eobj
                        .get("name")
                        .or_else(|| eobj.get("kind"))
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned)
                    {
                        eobj.insert("link_type".to_string(), Value::String(rel));
                    }
                }
            }
        }
    }
}

fn normalize_ontology_explore_payload(payload: &mut Value) {
    let Some(obj) = payload.as_object_mut() else {
        return;
    };
    if let Some(edges) = obj.get_mut("edges").and_then(Value::as_array_mut) {
        for e in edges.iter_mut() {
            if let Some(eobj) = e.as_object_mut() {
                if !eobj.contains_key("source") {
                    if let Some(src) = eobj
                        .get("from_id")
                        .or_else(|| eobj.get("from_type"))
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned)
                    {
                        eobj.insert("source".to_string(), Value::String(src));
                    }
                }
                if !eobj.contains_key("target") {
                    if let Some(dst) = eobj
                        .get("to_id")
                        .or_else(|| eobj.get("to_type"))
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned)
                    {
                        eobj.insert("target".to_string(), Value::String(dst));
                    }
                }
            }
        }
    }
}

async fn proxy_governance_get_or_db<F, Fut>(
    state: &AppState,
    headers: &HeaderMap,
    upstream_path: &str,
    endpoint_label: &str,
    contract: Value,
    db_fetch: F,
) -> Response
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = Value>,
{
    let auth = extract_auth(headers);
    let outcome = state.upstream.get_json(upstream_path, auth).await;
    if outcome.reachable && outcome.status == 200 {
        if let Some(mut payload) = outcome.payload {
            if state.db.is_configured() {
                let db_payload = db_fetch().await;
                enrich_gov_payload_with_db(&mut payload, &db_payload);
            }
            return measured_envelope(upstream_path, payload, contract);
        }
    }
    if state.db.is_configured() {
        let db_payload = db_fetch().await;
        if is_repo_measured(&db_payload) {
            return postgres_measured_envelope(endpoint_label, db_payload, contract);
        }
    }
    not_measured_response(state, upstream_path, &outcome, contract)
}

async fn proxy_governance_get_with_fallback_or_db<F, Fut>(
    state: &AppState,
    headers: &HeaderMap,
    primary_path: &str,
    fallback_path: &str,
    endpoint_label: &str,
    contract: Value,
    db_fetch: F,
) -> Response
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = Value>,
{
    let auth = extract_auth(headers);
    let primary = state.upstream.get_json(primary_path, auth).await;
    if primary.reachable && primary.status == 200 {
        if let Some(mut payload) = primary.payload {
            if state.db.is_configured() {
                let db_payload = db_fetch().await;
                enrich_gov_payload_with_db(&mut payload, &db_payload);
            }
            return measured_envelope(primary_path, payload, contract);
        }
    }
    let fallback = state.upstream.get_json(fallback_path, auth).await;
    if fallback.reachable && fallback.status == 200 {
        if let Some(mut payload) = fallback.payload {
            if state.db.is_configured() {
                let db_payload = db_fetch().await;
                enrich_gov_payload_with_db(&mut payload, &db_payload);
            }
            return measured_envelope(fallback_path, payload, contract);
        }
    }
    if state.db.is_configured() {
        let db_payload = db_fetch().await;
        if is_repo_measured(&db_payload) {
            return postgres_measured_envelope(endpoint_label, db_payload, contract);
        }
    }
    not_measured_response(state, primary_path, &primary, contract)
}

async fn api_governance_summary(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let auth = extract_auth(&headers);
    let (rules_up, findings_up, instances_up) = tokio::join!(
        state.upstream.get_json("/rules", auth),
        state.upstream.get_json("/rules/findings-summary", auth),
        state.upstream.get_json("/ontology/instances/states", auth),
    );

    let rules_data = if rules_up.reachable && rules_up.status == 200 {
        rules_up.payload.clone()
    } else {
        None
    };
    let findings_data = if findings_up.reachable && findings_up.status == 200 {
        findings_up.payload.clone()
    } else {
        None
    };
    let instances_data = if instances_up.reachable && instances_up.status == 200 {
        instances_up.payload.clone()
    } else {
        None
    };

    let measured_count = usize::from(rules_data.is_some())
        + usize::from(findings_data.is_some())
        + usize::from(instances_data.is_some());

    let contract = json!({
        "panels": PANELS,
        "panel_count": PANELS.len(),
        "endpoints": API_ENDPOINTS,
        "frameworks": ["MCSB", "CAF", "WARA", "MSRC", "BestPractices"],
        "ontology_meaning_only": true,
        "not_measured_never_zero": true
    });

    if measured_count == 0 {
        if state.db.is_configured() {
            let (onto, rules, findings, gates, workflows, trust) = tokio::join!(
                gov_repo::fetch_ontology_summary(&state.db),
                gov_repo::fetch_rules_filtered(&state.db, None, None, None, None, None, None, Some(20), None),
                gov_repo::fetch_rules_findings_summary(&state.db),
                gov_repo::fetch_promotion_gates(&state.db, None, None),
                gov_repo::fetch_workflows(&state.db, None, None),
                gov_repo::fetch_trust_routing(&state.db, None),
            );
            if is_repo_measured(&onto) || is_repo_measured(&rules) {
                return postgres_measured_envelope(
                    "/api/v4/governance/summary",
                    json!({
                        "measurement_status": "measured",
                        "source": "postgres-direct",
                        "ontology": onto,
                        "rules": rules,
                        "findings_summary": findings,
                        "promotion_gates": gates,
                        "workflows": workflows,
                        "trust_routing": trust,
                        "sub_sources": {
                            "ontology": if is_repo_measured(&onto) { "measured" } else { "not-measured" },
                            "rules": if is_repo_measured(&rules) { "measured" } else { "not-measured" },
                            "findings_summary": if is_repo_measured(&findings) { "measured" } else { "not-measured" },
                            "promotion_gates": if is_repo_measured(&gates) { "measured" } else { "not-measured" },
                            "workflows": if is_repo_measured(&workflows) { "measured" } else { "not-measured" },
                            "trust_routing": if is_repo_measured(&trust) { "measured" } else { "not-measured" }
                        }
                    }),
                    contract,
                );
            }
        }
        return not_measured_response(&state, "/rules", &rules_up, contract);
    }

    let measurement_state = if measured_count == 3 {
        "measured"
    } else {
        "partial"
    };

    json_no_store_response(json!({
        "source": "operator-service",
        "domain": "governance",
        "endpoint": "/api/v4/governance/summary",
        "measurement_state": measurement_state,
        "measurement_status": measurement_state,
        "execution_authority": false,
        "auth_mode_supported": ["bearer", "local-session"],
        "no_store": true,
        "contract": contract,
        "data": {
            "rules": rules_data,
            "findings_summary": findings_data,
            "ontology_instances_states": instances_data,
            "sub_sources": {
                "rules": if rules_up.reachable && rules_up.status == 200 { "measured" } else { "not-measured" },
                "findings_summary": if findings_up.reachable && findings_up.status == 200 { "measured" } else { "not-measured" },
                "ontology_instances_states": if instances_up.reachable && instances_up.status == 200 { "measured" } else { "not-measured" }
            }
        }
    }))
}

async fn fetch_live_shield_outcomes(
    state: &AppState,
    headers: &HeaderMap,
) -> Option<std::collections::HashMap<String, gov_repo::SubscriptionShieldLiveRuleOutcome>> {
    let auth = extract_auth(headers);
    let outcome = state
        .upstream
        .get_json("/api/v1/operator/security/subscription-shield/rule-outcomes", auth)
        .await;
    if outcome.reachable && (200..300).contains(&outcome.status) {
        if let Some(payload) = outcome.payload.as_ref() {
            let parsed = gov_repo::parse_operator_shield_outcomes(payload);
            if !parsed.is_empty() {
                return Some(parsed);
            }
        }
    }
    None
}

async fn api_governance_rules(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    if let Err(msg) = validate_auth_header_strict(&headers) {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({ "error": msg }));
    }
    if let Err(msg) = validate_security_cves_query(query.as_deref()) {
        return json_no_store_status(
            StatusCode::BAD_REQUEST,
            json!({ "domain": "governance", "error": governance_error_payload("invalid_query", msg) }),
        );
    }
    let path = build_upstream_path(
        "/rules",
        query.as_deref(),
        &[
            "origin",
            "category",
            "severity",
            "source",
            "mode",
            "search",
            "q",
            "activation_state",
            "offset",
            "limit",
            "framework",
            "view",
        ],
    );
    let params = parse_query_params(query.as_deref());
    let db = state.db.clone();
    let contract = json!({
        "panel": "rules",
        "admin_toggle_supported": true,
        "mandatory_severities": ["critical", "high"],
        "critical_high_cannot_be_disabled": true,
        "frameworks": ["MCSB", "CAF", "WARA", "MSRC", "BestPractices", "Subscription Shield"]
    });
    let auth = extract_auth(&headers);
    let summary_only = params
        .get("view")
        .map(|v| v.eq_ignore_ascii_case("summary"))
        .unwrap_or(false);
    let cache_key = if state.db.is_configured() {
        let key = rules_cache_key(&path, auth);
        if let Ok(guard) = rules_list_cache().read() {
            if let Some(entry) = guard.get(&key) {
                if entry.fetched_at.elapsed().as_secs() < RULES_LIST_CACHE_TTL_SECS {
                    crate::perf_http::record_cache_hit();
                    return if entry.is_postgres {
                        postgres_measured_envelope(&entry.endpoint, entry.payload.clone(), contract)
                    } else {
                        measured_envelope(&entry.endpoint, entry.payload.clone(), contract)
                    };
                }
            }
        }
        Some(key)
    } else {
        None
    };
    let _rules_flight_lock = match cache_key.as_deref() {
        Some(k) => Some(acquire_rules_singleflight_lock(k).await),
        None => None,
    };
    let _rules_flight_guard = match _rules_flight_lock.as_ref() {
        Some(lk) => Some(lk.lock().await),
        None => None,
    };
    if let Some(key) = cache_key.as_deref() {
        if let Ok(guard) = rules_list_cache().read() {
            if let Some(entry) = guard.get(key) {
                if entry.fetched_at.elapsed().as_secs() < RULES_LIST_CACHE_TTL_SECS {
                    crate::perf_http::record_cache_hit();
                    return if entry.is_postgres {
                        postgres_measured_envelope(&entry.endpoint, entry.payload.clone(), contract)
                    } else {
                        measured_envelope(&entry.endpoint, entry.payload.clone(), contract)
                    };
                }
            }
        }
        crate::perf_http::record_cache_miss();
    }
    let fw_param = params
        .get("framework")
        .or_else(|| params.get("source"))
        .map(String::as_str);
    let act_param = params.get("activation_state").map(String::as_str);
    let is_sub_shield_query = fw_param.is_some_and(|v| {
        let low = v.trim().to_ascii_lowercase();
        low == "subscription-shield" || low == "subscription shield"
    }) || act_param.is_some_and(|v| v.eq_ignore_ascii_case("locked_constitutional_floor"));
    if is_sub_shield_query && state.db.is_configured() {
        let search = params
            .get("search")
            .or_else(|| params.get("q"))
            .map(String::as_str);
        let sev = params.get("severity").map(String::as_str);
        let lim = query_usize(&params, "limit");
        let off = query_usize(&params, "offset");
        let live_outcomes = fetch_live_shield_outcomes(&state, &headers).await;
        let db_payload = gov_repo::fetch_subscription_shield_rules_fast(
            &db,
            act_param,
            search,
            sev,
            lim,
            off,
            summary_only,
            live_outcomes.as_ref(),
        )
        .await;
        if is_repo_measured(&db_payload) {
            if let Some(key) = cache_key {
                if let Ok(mut guard) = rules_list_cache().write() {
                    if guard.len() >= RULES_LIST_CACHE_MAX_ENTRIES {
                        evict_stale_rules_list_cache(&mut guard);
                    }
                    guard.insert(
                        key,
                        RulesListCacheEntry {
                            fetched_at: Instant::now(),
                            is_postgres: true,
                            endpoint: "/api/v4/governance/rules".to_string(),
                            payload: db_payload.clone(),
                        },
                    );
                }
            }
            return postgres_measured_envelope("/api/v4/governance/rules", db_payload, contract);
        }
    }
    let outcome = state.upstream.get_json(&path, auth).await;
    if outcome.reachable && outcome.status == 200 {
        if let Some(mut payload) = outcome.payload {
            gov_repo::enrich_upstream_rules_payload(&state.db, &mut payload, summary_only).await;
            if let Some(key) = cache_key {
                if let Ok(mut guard) = rules_list_cache().write() {
                    if guard.len() >= RULES_LIST_CACHE_MAX_ENTRIES {
                        evict_stale_rules_list_cache(&mut guard);
                    }
                    guard.insert(
                        key,
                        RulesListCacheEntry {
                            fetched_at: Instant::now(),
                            is_postgres: false,
                            endpoint: path.clone(),
                            payload: payload.clone(),
                        },
                    );
                }
            }
            return measured_envelope(&path, payload, contract);
        }
    }
    if state.db.is_configured() {
        let search = params
            .get("search")
            .or_else(|| params.get("q"))
            .map(String::as_str);
        let act_state = params.get("activation_state").map(String::as_str);
        let sev = params.get("severity").map(String::as_str);
        let cat = params.get("category").map(String::as_str);
        let orig = params.get("origin").map(String::as_str);
        let fw = params
            .get("framework")
            .or_else(|| params.get("source"))
            .map(String::as_str);
        let lim = query_usize(&params, "limit");
        let off = query_usize(&params, "offset");
        let live_outcomes = if should_fetch_live_shield_outcomes(&params, None) {
            fetch_live_shield_outcomes(&state, &headers).await
        } else {
            None
        };
        let db_payload = gov_repo::fetch_rules_filtered_view_with_outcomes(
            &db,
            act_state,
            search,
            sev,
            cat,
            orig,
            fw,
            lim,
            off,
            summary_only,
            live_outcomes.as_ref(),
        )
        .await;
        if is_repo_measured(&db_payload) {
            if let Some(key) = cache_key {
                if let Ok(mut guard) = rules_list_cache().write() {
                    if guard.len() >= RULES_LIST_CACHE_MAX_ENTRIES {
                        evict_stale_rules_list_cache(&mut guard);
                    }
                    guard.insert(
                        key,
                        RulesListCacheEntry {
                            fetched_at: Instant::now(),
                            is_postgres: true,
                            endpoint: "/api/v4/governance/rules".to_string(),
                            payload: db_payload.clone(),
                        },
                    );
                }
            }
            return postgres_measured_envelope("/api/v4/governance/rules", db_payload, contract);
        }
    }
    not_measured_response(&state, &path, &outcome, contract)
}

async fn api_governance_rule_detail(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(rule_id): AxumPath<String>,
) -> Response {
    if let Err(msg) = validate_auth_header_strict(&headers) {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({"error": msg}));
    }
    let trimmed = rule_id.trim();
    if !is_safe_rule_id(trimmed) {
        return json_no_store_status(
            StatusCode::BAD_REQUEST,
            json!({"error": "유효하지 않은 규칙 ID 형식입니다."}),
        );
    }
    let empty_params = HashMap::new();
    let live_outcomes = if should_fetch_live_shield_outcomes(&empty_params, Some(trimmed)) {
        fetch_live_shield_outcomes(&state, &headers).await
    } else {
        None
    };
    let data =
        gov_repo::fetch_rule_detail_with_outcomes(&state.db, trimmed, live_outcomes.as_ref()).await;
    let mstate = data
        .get("measurement_status")
        .and_then(Value::as_str)
        .unwrap_or("not-measured");
    json_no_store_status(
        StatusCode::OK,
        json!({
            "domain": "governance",
            "endpoint": format!("/api/v4/governance/rules/{trimmed}"),
            "measurement_state": mstate,
            "data": data
        }),
    )
}

async fn sync_exemption_to_core_gateway(
    state: &AppState,
    headers: &HeaderMap,
    sync_payload: Value,
) -> Result<&'static str, (StatusCode, Value)> {
    let auth = extract_auth(headers);
    let op_token = headers
        .get(HEADER_OPERATOR_TOKEN)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let mut extra_hdrs: Vec<(&str, &str)> = Vec::new();
    if let Some(tok) = op_token {
        extra_hdrs.push((HEADER_OPERATOR_TOKEN, tok));
    }

    // Direct Core Control Plane sync when FDAI_CORE_URL is configured; otherwise forward via upstream.
    let sync_outcome = if let Ok(core_base) = std::env::var("FDAI_CORE_URL") {
        let trimmed_base = core_base.trim().trim_end_matches('/');
        if trimmed_base.starts_with("http://") || trimmed_base.starts_with("https://") {
            let core_client = crate::upstream::UpstreamClient::new(trimmed_base.to_string());
            core_client
                .post_json_with_headers(
                    "/api/v1/security/subscription-shield/exemptions/sync",
                    sync_payload,
                    auth,
                    &extra_hdrs,
                )
                .await
        } else {
            state
                .upstream
                .post_json_with_headers(
                    "/api/v1/security/subscription-shield/exemptions/sync",
                    sync_payload,
                    auth,
                    &extra_hdrs,
                )
                .await
        }
    } else {
        state
            .upstream
            .post_json_with_headers(
                "/api/v1/security/subscription-shield/exemptions/sync",
                sync_payload,
                auth,
                &extra_hdrs,
            )
            .await
    };
    if sync_outcome.reachable {
        if (200..300).contains(&sync_outcome.status) {
            return Ok("synced");
        }
        if matches!(sync_outcome.status, 400 | 401 | 403 | 409) {
            let st = StatusCode::from_u16(sync_outcome.status).unwrap_or(StatusCode::CONFLICT);
            return Err((
                st,
                sync_outcome.payload.unwrap_or_else(|| {
                    governance_error_payload(
                        "locked_constitutional_floor",
                        "upstream core-control-plane rejected exemption sync",
                    )
                }),
            ));
        }
    }
    Ok("pending_async_sync")
}

async fn api_governance_exemptions_list(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    if let Err(msg) = validate_auth_header_strict(&headers) {
        return json_no_store_status(
            StatusCode::BAD_REQUEST,
            json!({ "error": governance_error_payload("invalid_authorization_header", msg) }),
        );
    }
    let data = gov_repo::list_governance_exemptions(&state.db).await;
    let mstate = data
        .get("measurement_status")
        .and_then(Value::as_str)
        .unwrap_or("not-measured");
    json_no_store_status(
        StatusCode::OK,
        json!({
            "domain": "governance",
            "endpoint": "/api/v4/governance/exemptions",
            "measurement_state": mstate,
            "data": data
        }),
    )
}

async fn api_governance_exemptions_create(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<gov_repo::GovernanceExemptionCreateReq>,
) -> Response {
    let actor = match require_governance_mutation_auth(&headers) {
        Ok(a) => a,
        Err((status, err_val)) => {
            return json_no_store_status(
                status,
                json!({
                    "domain": "governance",
                    "endpoint": "/api/v4/governance/exemptions",
                    "error": err_val
                }),
            );
        }
    };
    let (_, _, sync_payload) = match gov_repo::validate_governance_exemption_request(&req) {
        Ok(v) => v,
        Err((code, err_val)) => {
            let status = StatusCode::from_u16(code).unwrap_or(StatusCode::BAD_REQUEST);
            return json_no_store_status(
                status,
                json!({
                    "domain": "governance",
                    "endpoint": "/api/v4/governance/exemptions",
                    "error": err_val
                }),
            );
        }
    };
    let core_sync_status = match sync_exemption_to_core_gateway(&state, &headers, sync_payload).await
    {
        Ok(st) => st,
        Err((status, err_val)) => {
            return json_no_store_status(
                status,
                json!({
                    "domain": "governance",
                    "endpoint": "/api/v4/governance/exemptions",
                    "core_sync_status": "upstream_rejected",
                    "error": err_val
                }),
            );
        }
    };
    let idem = mutation_idempotency_key(&headers, &format!("gov-ex-{}", req.exemption_id.trim()));
    match gov_repo::create_governance_exemption(&state.db, &req, &actor, &idem).await {
        Ok(val) => json_no_store_status(
            StatusCode::OK,
            json!({
                "domain": "governance",
                "endpoint": "/api/v4/governance/exemptions",
                "core_synced": core_sync_status == "synced",
                "core_sync_status": core_sync_status,
                "data": val
            }),
        ),
        Err((code, err_val)) => {
            let status = StatusCode::from_u16(code).unwrap_or(StatusCode::BAD_REQUEST);
            json_no_store_status(
                status,
                json!({
                    "domain": "governance",
                    "endpoint": "/api/v4/governance/exemptions",
                    "error": err_val
                }),
            )
        }
    }
}

async fn api_governance_exemptions_revoke(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(exemption_id): AxumPath<String>,
) -> Response {
    let actor = match require_governance_mutation_auth(&headers) {
        Ok(a) => a,
        Err((status, err_val)) => {
            return json_no_store_status(
                status,
                json!({
                    "domain": "governance",
                    "endpoint": format!("/api/v4/governance/exemptions/{}", exemption_id.trim()),
                    "error": err_val
                }),
            );
        }
    };
    let idem = mutation_idempotency_key(&headers, &format!("gov-ex-rev-{}", exemption_id.trim()));
    match gov_repo::revoke_governance_exemption(&state.db, &exemption_id, &actor, &idem).await {
        Ok(val) => json_no_store_status(
            StatusCode::OK,
            json!({
                "domain": "governance",
                "endpoint": format!("/api/v4/governance/exemptions/{}", exemption_id.trim()),
                "data": val
            }),
        ),
        Err((code, err_val)) => {
            let status = StatusCode::from_u16(code).unwrap_or(StatusCode::BAD_REQUEST);
            json_no_store_status(
                status,
                json!({
                    "domain": "governance",
                    "endpoint": format!("/api/v4/governance/exemptions/{}", exemption_id.trim()),
                    "error": err_val
                }),
            )
        }
    }
}

async fn api_governance_rule_candidates_list(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    if let Err(msg) = validate_auth_header_strict(&headers) {
        return json_no_store_status(
            StatusCode::BAD_REQUEST,
            json!({ "error": governance_error_payload("invalid_authorization_header", msg) }),
        );
    }
    let data = gov_repo::list_candidate_rules(&state.db).await;
    let mstate = data
        .get("measurement_status")
        .and_then(Value::as_str)
        .unwrap_or("not-measured");
    json_no_store_status(
        StatusCode::OK,
        json!({
            "domain": "governance",
            "endpoint": "/api/v4/governance/rules/candidates",
            "measurement_state": mstate,
            "data": data
        }),
    )
}

async fn api_governance_rule_candidates_register(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<gov_repo::CandidateRuleCreateReq>,
) -> Response {
    let actor = match require_governance_mutation_auth(&headers) {
        Ok(a) => a,
        Err((status, err_val)) => {
            return json_no_store_status(
                status,
                json!({
                    "domain": "governance",
                    "endpoint": "/api/v4/governance/rules/candidates",
                    "error": err_val
                }),
            );
        }
    };
    let idem = mutation_idempotency_key(&headers, &format!("gov-cand-{}", req.candidate_id.trim()));
    match gov_repo::register_candidate_rule(&state.db, &req, &actor, &idem).await {
        Ok(val) => json_no_store_status(
            StatusCode::CREATED,
            json!({
                "domain": "governance",
                "endpoint": "/api/v4/governance/rules/candidates",
                "data": val
            }),
        ),
        Err((code, err_val)) => {
            let status = StatusCode::from_u16(code).unwrap_or(StatusCode::BAD_REQUEST);
            json_no_store_status(
                status,
                json!({
                    "domain": "governance",
                    "endpoint": "/api/v4/governance/rules/candidates",
                    "error": err_val
                }),
            )
        }
    }
}

async fn api_governance_rule_candidates_promote(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(candidate_id): AxumPath<String>,
    Json(req): Json<gov_repo::CandidateRulePromoteReq>,
) -> Response {
    let actor = match require_governance_mutation_auth(&headers) {
        Ok(a) => a,
        Err((status, err_val)) => {
            return json_no_store_status(
                status,
                json!({
                    "domain": "governance",
                    "endpoint": format!("/api/v4/governance/rules/candidates/{}/promote", candidate_id.trim()),
                    "error": err_val
                }),
            );
        }
    };
    let trimmed = candidate_id.trim();
    if !is_safe_rule_id(trimmed) {
        return json_no_store_status(
            StatusCode::BAD_REQUEST,
            json!({
                "domain": "governance",
                "endpoint": format!("/api/v4/governance/rules/candidates/{trimmed}/promote"),
                "error": governance_error_payload("invalid_candidate_id", "유효하지 않은 후보 규칙 ID입니다.")
            }),
        );
    }
    let idem = mutation_idempotency_key(&headers, &format!("gov-cand-prom-{trimmed}"));
    match gov_repo::promote_candidate_rule(&state.db, trimmed, &req, &actor, &idem).await {
        Ok(val) => {
            invalidate_rules_list_cache();
            json_no_store_status(
                StatusCode::OK,
                json!({
                    "domain": "governance",
                    "endpoint": format!("/api/v4/governance/rules/candidates/{trimmed}/promote"),
                    "data": val
                }),
            )
        }
        Err((code, err_val)) => {
            let status = StatusCode::from_u16(code).unwrap_or(StatusCode::BAD_REQUEST);
            json_no_store_status(
                status,
                json!({
                    "domain": "governance",
                    "endpoint": format!("/api/v4/governance/rules/candidates/{trimmed}/promote"),
                    "error": err_val
                }),
            )
        }
    }
}

async fn api_governance_rule_activation_toggle(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(rule_id): AxumPath<String>,
    Json(body): Json<Value>,
) -> Response {
    if let Err(msg) = validate_auth_header_strict(&headers) {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({ "error": msg }));
    }
    if let Err(msg) = validate_same_origin_mutation(&headers) {
        return json_no_store_status(
            StatusCode::FORBIDDEN,
            json!({ "domain": "governance", "error": governance_error_payload("cross_origin_forbidden", msg) }),
        );
    }
    let trimmed_id = rule_id.trim();
    if !is_safe_rule_id(trimmed_id) {
        return json_no_store_status(
            StatusCode::BAD_REQUEST,
            json!({
                "source": "console-v4-rust",
                "domain": "governance",
                "error": {
                    "code": "invalid_rule_id",
                    "message": "유효하지 않은 규칙 ID 형식입니다."
                }
            }),
        );
    }
    let Some(enabled) = body.get("enabled").and_then(Value::as_bool) else {
        return json_no_store_status(
            StatusCode::BAD_REQUEST,
            json!({
                "source": "console-v4-rust",
                "domain": "governance",
                "error": {
                    "code": "missing_enabled",
                    "message": "boolean 필드 'enabled'가 필요합니다."
                }
            }),
        );
    };
    let severity = body
        .get("severity")
        .and_then(Value::as_str)
        .unwrap_or("medium");
    if (is_mandatory_rule_severity(severity) || gov_repo::is_mandatory_rule_severity(severity))
        && !enabled
    {
        return json_no_store_status(
            StatusCode::BAD_REQUEST,
            json!({
                "source": "console-v4-rust",
                "domain": "governance",
                "rule_id": trimmed_id,
                "severity": severity,
                "mandatory_active": true,
                "can_deactivate": false,
                "error": {
                    "code": "mandatory_severity_locked",
                    "message": "심각도가 Critical 또는 High인 운영 규칙은 필수 활성화 대상이므로 비활성화할 수 없습니다."
                }
            }),
        );
    }

    // Defense-in-depth: Subscription Security Guard rules (sub-shield.*) are constitutional floors
    // and MUST NEVER be deactivated even if caller spoofs severity="low" or DB is unconfigured.
    if !enabled {
        if let Some(shield_rule) = gov_repo::find_subscription_shield_rule(trimmed_id) {
            return json_no_store_status(
                StatusCode::CONFLICT,
                json!({
                    "source": "subscription-security-catalog",
                    "domain": "governance",
                    "rule_id": shield_rule.id,
                    "severity": shield_rule.severity,
                    "mandatory_active": true,
                    "locked_mandatory": shield_rule.locked_mandatory,
                    "can_deactivate": false,
                    "error": {
                        "code": "locked_constitutional_floor",
                        "message": "구독 보안 가드 필수 규칙은 비활성화할 수 없습니다."
                    }
                }),
            );
        }
    }

    // Defense-in-depth: verify actual DB severity when deactivating so callers cannot spoof medium/low.
    if !enabled && state.db.is_configured() {
        if let Some(db_sev) = gov_repo::fetch_rule_severity(&state.db, trimmed_id).await {
            if gov_repo::is_mandatory_rule_severity(&db_sev) {
                return json_no_store_status(
                    StatusCode::CONFLICT,
                    json!({
                        "source": "postgres-direct",
                        "domain": "governance",
                        "rule_id": trimmed_id,
                        "severity": db_sev,
                        "mandatory_active": true,
                        "can_deactivate": false,
                        "error": {
                            "code": "mandatory_severity_locked",
                            "message": "DB 기준 심각도가 Critical 또는 High인 운영 규칙은 필수 활성화 대상이므로 비활성화할 수 없습니다."
                        }
                    }),
                );
            }
        }
    }

    let mode = body
        .get("mode")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| matches!(*s, "Enforce" | "Shadow" | "Advise" | "Disabled"));
    let reason: String = body
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .chars()
        .take(500)
        .collect();

    let upstream_path = format!("/rules/{trimmed_id}/activation");
    let forward_payload = json!({
        "enabled": enabled,
        "mode": mode,
        "severity": severity,
        "reason": reason
    });
    let auth = extract_auth(&headers);
    let outcome = state
        .upstream
        .patch_json(&upstream_path, forward_payload, auth)
        .await;

    if outcome.reachable && outcome.status == 200 {
        if let Some(payload) = outcome.payload {
            invalidate_rules_list_cache();
            return json_no_store_status(
                StatusCode::OK,
                json!({
                    "source": "operator-service",
                    "domain": "governance",
                    "endpoint": upstream_path,
                    "measurement_state": "measured",
                    "measurement_status": "measured",
                    "persisted": payload.get("persisted").and_then(Value::as_bool).unwrap_or(true),
                    "pg_persisted": payload.get("pg_persisted").and_then(Value::as_bool).unwrap_or(false),
                    "rule_id": trimmed_id,
                    "data": payload
                }),
            );
        }
    }

    if outcome.reachable && matches!(outcome.status, 400 | 401 | 403 | 409) {
        let mapped_status =
            StatusCode::from_u16(outcome.status).unwrap_or(StatusCode::CONFLICT);
        let fallback_reason = reason_for_outcome(&outcome);
        let upstream_status = outcome.status;
        return json_no_store_status(
            mapped_status,
            json!({
                "source": "operator-service",
                "domain": "governance",
                "endpoint": upstream_path,
                "rule_id": trimmed_id,
                "upstream_status": upstream_status,
                "error": outcome.payload.unwrap_or_else(|| json!({
                    "code": "upstream_rejected",
                    "message": fallback_reason
                }))
            }),
        );
    }

    if state.db.is_configured() {
        let idem = mutation_idempotency_key(&headers, &format!("rule-act-{trimmed_id}"));
        let actor = "console-v4-operator";
        if state.db.mutations_allowed() {
            match gov_repo::update_rule_activation(
                &state.db, trimmed_id, enabled, severity, actor, &reason, &idem,
            )
            .await
            {
                Ok(val) => {
                    invalidate_rules_list_cache();
                    return json_no_store_status(
                        StatusCode::OK,
                        json!({
                            "source": "postgres-direct",
                            "domain": "governance",
                            "endpoint": upstream_path,
                            "measurement_state": "measured",
                            "measurement_status": "measured",
                            "persisted": true,
                            "pg_persisted": true,
                            "rule_id": trimmed_id,
                            "data": val
                        }),
                    );
                }
                Err((409, val)) => {
                    return json_no_store_status(
                        StatusCode::CONFLICT,
                        json!({
                            "source": "postgres-direct",
                            "domain": "governance",
                            "endpoint": upstream_path,
                            "rule_id": trimmed_id,
                            "mandatory_active": true,
                            "can_deactivate": false,
                            "error": val
                        }),
                    );
                }
                Err((_, val)) => {
                    let guard_reason = val
                        .get("reason")
                        .and_then(Value::as_str)
                        .unwrap_or("db_write_guard");
                    return json_no_store_status(
                        StatusCode::OK,
                        json!({
                            "source": "postgres-direct",
                            "domain": "governance",
                            "endpoint": upstream_path,
                            "measurement_state": "measured",
                            "measurement_status": "measured",
                            "persisted": false,
                            "pg_persisted": false,
                            "read_only_guard": true,
                            "reason": guard_reason,
                            "rule_id": trimmed_id,
                            "data": {
                                "rule_id": trimmed_id,
                                "enabled": enabled,
                                "severity": severity,
                                "mode": mode,
                                "mandatory_active": false,
                                "can_deactivate": true,
                                "persisted": false
                            }
                        }),
                    );
                }
            }
        }
        return json_no_store_status(
            StatusCode::OK,
            json!({
                "source": "postgres-direct",
                "domain": "governance",
                "endpoint": upstream_path,
                "measurement_state": "measured",
                "measurement_status": "measured",
                "persisted": false,
                "pg_persisted": false,
                "read_only_guard": true,
                "reason": "db_writes_disabled",
                "rule_id": trimmed_id,
                "data": {
                    "rule_id": trimmed_id,
                    "enabled": enabled,
                    "severity": severity,
                    "mode": mode,
                    "mandatory_active": false,
                    "can_deactivate": true,
                    "persisted": false
                }
            }),
        );
    }

    json_no_store_status(
        StatusCode::OK,
        json!({
            "source": "console-v4-rust",
            "domain": "governance",
            "endpoint": upstream_path,
            "measurement_state": "not-measured",
            "measurement_status": "not-measured",
            "persisted": false,
            "pg_persisted": false,
            "rule_id": trimmed_id,
            "upstream_reachable": outcome.reachable,
            "upstream_status": outcome.status,
            "reason": reason_for_outcome(&outcome),
            "data": Value::Null
        }),
    )
}

async fn api_governance_rules_enforce_mandatory(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    if let Err(msg) = validate_same_origin_mutation(&headers) {
        return json_no_store_status(
            StatusCode::FORBIDDEN,
            json!({ "domain": "governance", "error": governance_error_payload("cross_origin_forbidden", msg) }),
        );
    }
    let actor = match require_governance_mutation_auth(&headers) {
        Ok(a) => a,
        Err((status, err_val)) => {
            return json_no_store_status(
                status,
                json!({
                    "domain": "governance",
                    "endpoint": "/rules/activation/enforce-mandatory",
                    "persisted": false,
                    "error": err_val
                }),
            );
        }
    };
    let auth = extract_auth(&headers);
    let upstream_path = "/rules/activation/enforce-mandatory";
    let outcome = state
        .upstream
        .post_json(upstream_path, json!({}), auth)
        .await;
    if outcome.reachable && outcome.status == 200 {
        if let Some(payload) = outcome.payload {
            invalidate_rules_list_cache();
            return json_no_store_status(
                StatusCode::OK,
                json!({
                    "source": "operator-service",
                    "domain": "governance",
                    "endpoint": upstream_path,
                    "measurement_state": "measured",
                    "measurement_status": "measured",
                    "persisted": true,
                    "data": payload
                }),
            );
        }
    }

    if state.db.is_configured() {
        let idem = mutation_idempotency_key(&headers, "rule-enforce-mandatory");
        if state.db.mutations_allowed() {
            if let Ok(val) = gov_repo::enforce_mandatory_rules(&state.db, &actor, &idem).await {
                invalidate_rules_list_cache();
                return json_no_store_status(
                    StatusCode::OK,
                    json!({
                        "source": "postgres-direct",
                        "domain": "governance",
                        "endpoint": upstream_path,
                        "measurement_state": "measured",
                        "measurement_status": "measured",
                        "persisted": true,
                        "pg_persisted": true,
                        "data": val
                    }),
                );
            }
        }
        if let Some((mandatory_rule_count, enforced_count)) =
            gov_repo::fetch_mandatory_rule_counts(&state.db).await
        {
            return json_no_store_status(
                StatusCode::OK,
                json!({
                    "source": "postgres-direct",
                    "domain": "governance",
                    "endpoint": upstream_path,
                    "measurement_state": "measured",
                    "measurement_status": "measured",
                    "persisted": false,
                    "pg_persisted": false,
                    "read_only_guard": true,
                    "data": {
                        "mandatory_severities": ["critical", "high"],
                        "mandatory_rule_count": mandatory_rule_count,
                        "enforced_count": enforced_count,
                        "policy_enforced_in_projection": true
                    }
                }),
            );
        }
    }

    json_no_store_status(
        StatusCode::OK,
        json!({
            "source": "console-v4-rust",
            "domain": "governance",
            "endpoint": upstream_path,
            "measurement_state": "not-measured",
            "measurement_status": "not-measured",
            "persisted": false,
            "upstream_reachable": outcome.reachable,
            "upstream_status": outcome.status,
            "reason": reason_for_outcome(&outcome),
            "data": Value::Null
        }),
    )
}

async fn api_governance_rules_findings_summary(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let db = state.db.clone();
    proxy_governance_get_or_db(
        &state,
        &headers,
        "/rules/findings-summary",
        "/api/v4/governance/rules/findings-summary",
        json!({
            "panel": "rules",
            "distinguishes_unevaluated_from_zero": true
        }),
        move || async move { gov_repo::fetch_rules_findings_summary(&db).await },
    )
    .await
}

fn ontology_graph_payload_has_nodes(payload: &Value) -> bool {
    payload
        .get("nodes")
        .and_then(Value::as_array)
        .is_some_and(|arr| !arr.is_empty())
}

fn ontology_instances_payload_has_data(payload: &Value, has_filter: bool) -> bool {
    let has_items = payload
        .get("items")
        .or_else(|| payload.get("resources"))
        .and_then(Value::as_array)
        .is_some_and(|arr| !arr.is_empty());
    let total = payload
        .get("total_count")
        .or_else(|| payload.get("total"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    has_items || (has_filter && total == 0 && payload.get("items").is_some())
}

fn ontology_states_payload_has_data(payload: &Value) -> bool {
    payload
        .get("total_resources")
        .and_then(Value::as_u64)
        .unwrap_or(0)
        > 0
        && payload
            .get("object_type_count")
            .and_then(Value::as_u64)
            .unwrap_or(0)
            > 0
}

fn ontology_explore_payload_has_data(payload: &Value) -> bool {
    let has_center = payload
        .get("center")
        .or_else(|| payload.get("root"))
        .is_some_and(|v| !v.is_null());
    let has_nodes = payload
        .get("nodes")
        .or_else(|| payload.get("neighbors"))
        .and_then(Value::as_array)
        .is_some_and(|arr| !arr.is_empty());
    has_center || has_nodes
}

fn ontology_lineage_payload_has_data(payload: &Value) -> bool {
    let has_snaps = payload
        .get("snapshots")
        .and_then(Value::as_array)
        .is_some_and(|arr| !arr.is_empty());
    let has_obs = payload
        .get("observations")
        .and_then(Value::as_array)
        .is_some_and(|arr| !arr.is_empty());
    let has_audits = payload
        .get("audit_events")
        .and_then(Value::as_array)
        .is_some_and(|arr| !arr.is_empty());
    has_snaps || has_obs || has_audits
}

async fn api_governance_ontology_graph(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let contract = json!({
        "panel": "ontology",
        "views": ["instance", "knowledge", "lineage", "schema", "semantic"],
        "mutation_authority": false,
        "meaning_validation_only": true
    });
    let auth = extract_auth(&headers);
    let outcome = state.upstream.get_json("/ontology/graph", auth).await;
    if outcome.reachable && outcome.status == 200 {
        if let Some(mut payload) = outcome.payload.clone() {
            if !state.db.is_configured() || ontology_graph_payload_has_nodes(&payload) {
                normalize_ontology_graph_payload(&mut payload);
                return measured_envelope("/ontology/graph", payload, contract);
            }
        }
    }
    if state.db.is_configured() {
        let db_payload = gov_repo::fetch_ontology_graph(&state.db).await;
        if is_repo_measured(&db_payload) {
            return postgres_measured_envelope("/api/v4/governance/ontology/graph", db_payload, contract);
        }
    }
    not_measured_response(&state, "/ontology/graph", &outcome, contract)
}

async fn api_governance_ontology_instances(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    if let Err(msg) = validate_auth_header_strict(&headers) {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({ "error": msg }));
    }
    if let Err(msg) = validate_security_cves_query(query.as_deref()) {
        return json_no_store_status(
            StatusCode::BAD_REQUEST,
            json!({ "domain": "governance", "error": governance_error_payload("invalid_query", msg) }),
        );
    }
    let allowed = ["search", "resource_type", "cursor", "limit", "subscription", "offset"];
    let primary = build_upstream_path("/ontology/instances", query.as_deref(), &allowed);
    let fallback = build_upstream_path("/ontology/instances/states", query.as_deref(), &allowed);
    let params = parse_query_params(query.as_deref());
    let has_filter = params.contains_key("search") || params.contains_key("resource_type");
    let contract = json!({
        "panel": "ontology",
        "layout": "3-zone",
        "state_axes": ["operational", "availability", "configuration"],
        "mutation_authority": false
    });
    let auth = extract_auth(&headers);
    let primary_out = state.upstream.get_json(&primary, auth).await;
    if primary_out.reachable && primary_out.status == 200 {
        if let Some(mut payload) = primary_out.payload.clone() {
            if !state.db.is_configured() || ontology_instances_payload_has_data(&payload, has_filter) {
                if state.db.is_configured()
                    && (payload.get("link_count").is_none() || payload.get("object_type_count").is_none())
                {
                    let db_states = gov_repo::fetch_ontology_instances_states(&state.db).await;
                    if is_repo_measured(&db_states) {
                        if let Some(map) = payload.as_object_mut() {
                            if !map.contains_key("link_count") {
                                if let Some(v) = db_states.get("total_links").or_else(|| db_states.get("link_count")) {
                                    map.insert("link_count".to_string(), v.clone());
                                }
                            }
                            if !map.contains_key("object_type_count") {
                                if let Some(v) = db_states.get("object_type_count") {
                                    map.insert("object_type_count".to_string(), v.clone());
                                }
                            }
                        }
                    }
                }
                return measured_envelope(&primary, payload, contract);
            }
        }
    }
    let fallback_out = state.upstream.get_json(&fallback, auth).await;
    if fallback_out.reachable && fallback_out.status == 200 {
        if let Some(payload) = fallback_out.payload {
            if !state.db.is_configured() || ontology_instances_payload_has_data(&payload, has_filter) {
                return measured_envelope(&fallback, payload, contract);
            }
        }
    }
    if state.db.is_configured() {
        let search = params.get("search").map(String::as_str);
        let rtype = params.get("resource_type").map(String::as_str);
        let lim = query_usize(&params, "limit");
        let off = query_usize(&params, "offset");
        let db_payload = gov_repo::fetch_ontology_instances(&state.db, search, rtype, lim, off).await;
        if is_repo_measured(&db_payload) {
            return postgres_measured_envelope(
                "/api/v4/governance/ontology/instances",
                db_payload,
                contract,
            );
        }
    }
    not_measured_response(&state, &primary, &primary_out, contract)
}

async fn api_governance_ontology_instances_states(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let contract = json!({
        "panel": "ontology",
        "integrity_checked": true,
        "mutation_authority": false,
        "meaning_validation_only": true
    });
    let auth = extract_auth(&headers);
    let outcome = state.upstream.get_json("/ontology/instances/states", auth).await;
    if outcome.reachable && outcome.status == 200 {
        if let Some(ref payload) = outcome.payload {
            if !state.db.is_configured() || ontology_states_payload_has_data(payload) {
                return measured_envelope("/ontology/instances/states", payload.clone(), contract);
            }
        }
    }
    if state.db.is_configured() {
        let db_payload = gov_repo::fetch_ontology_instances_states(&state.db).await;
        if is_repo_measured(&db_payload) {
            return postgres_measured_envelope(
                "/api/v4/governance/ontology/instances/states",
                db_payload,
                contract,
            );
        }
    }
    not_measured_response(&state, "/ontology/instances/states", &outcome, contract)
}

async fn api_governance_ontology_instances_explore(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    if let Err(msg) = validate_auth_header_strict(&headers) {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({ "error": msg }));
    }
    if let Err(msg) = validate_security_cves_query(query.as_deref()) {
        return json_no_store_status(
            StatusCode::BAD_REQUEST,
            json!({ "domain": "governance", "error": governance_error_payload("invalid_query", msg) }),
        );
    }
    let allowed = ["root", "depth", "limit", "activity_limit"];
    let primary = build_upstream_path("/ontology/instances/explore", query.as_deref(), &allowed);
    let fallback = build_upstream_path("/ontology/instances", query.as_deref(), &["limit"]);
    let params = parse_query_params(query.as_deref());
    let contract = json!({
        "panel": "ontology",
        "layout": "3-zone",
        "mode": "explore-root",
        "mutation_authority": false
    });
    let auth = extract_auth(&headers);
    let primary_out = state.upstream.get_json(&primary, auth).await;
    if primary_out.reachable && primary_out.status == 200 {
        if let Some(mut payload) = primary_out.payload.clone() {
            if !state.db.is_configured() || ontology_explore_payload_has_data(&payload) {
                normalize_ontology_explore_payload(&mut payload);
                let needs_onto_5p_enrich = payload
                    .get("edges")
                    .and_then(Value::as_array)
                    .map_or(true, Vec::is_empty)
                    || payload.get("recorded_state").is_none()
                    || payload.get("key_properties").is_none()
                    || payload.get("suggested_hubs").is_none();
                if state.db.is_configured() && needs_onto_5p_enrich {
                    let root_from_payload = payload
                        .pointer("/root/id")
                        .and_then(Value::as_str)
                        .map(String::from);
                    let root = params
                        .get("root")
                        .map(String::as_str)
                        .or(root_from_payload.as_deref());
                    let depth = query_usize(&params, "depth");
                    let lim = query_usize(&params, "limit");
                    let db_payload = gov_repo::fetch_ontology_instances_explore(&state.db, root, depth, lim).await;
                    enrich_gov_payload_with_db(&mut payload, &db_payload);
                    enrich_ontology_explore_nodes_from_db(&mut payload, &db_payload);
                }
                return measured_envelope(&primary, payload, contract);
            }
        }
    }
    let fallback_out = state.upstream.get_json(&fallback, auth).await;
    if fallback_out.reachable && fallback_out.status == 200 {
        if let Some(payload) = fallback_out.payload {
            if !state.db.is_configured() || ontology_explore_payload_has_data(&payload) {
                return measured_envelope(&fallback, payload, contract);
            }
        }
    }
    if state.db.is_configured() {
        let root = params.get("root").map(String::as_str);
        let depth = query_usize(&params, "depth");
        let lim = query_usize(&params, "limit");
        let db_payload = gov_repo::fetch_ontology_instances_explore(&state.db, root, depth, lim).await;
        if is_repo_measured(&db_payload) {
            return postgres_measured_envelope(
                "/api/v4/governance/ontology/instances/explore",
                db_payload,
                contract,
            );
        }
    }
    not_measured_response(&state, &primary, &primary_out, contract)
}

async fn api_governance_ontology_lineage(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    if let Err(msg) = validate_auth_header_strict(&headers) {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({ "error": msg }));
    }
    if let Err(msg) = validate_security_cves_query(query.as_deref()) {
        return json_no_store_status(
            StatusCode::BAD_REQUEST,
            json!({ "domain": "governance", "error": governance_error_payload("invalid_query", msg) }),
        );
    }
    let allowed = ["resource_id", "resource_type", "search", "limit", "include_audit"];
    let primary = build_upstream_path("/ontology/instances/lineage", query.as_deref(), &allowed);
    let fallback = build_upstream_path("/ontology/instances", query.as_deref(), &["search", "limit"]);
    let params = parse_query_params(query.as_deref());
    let contract = json!({
        "panel": "ontology",
        "view": "lineage",
        "stages": ["source", "snapshot", "pipeline", "ontology_instance", "audit_events"],
        "mutation_authority": false
    });
    let auth = extract_auth(&headers);
    let primary_out = state.upstream.get_json(&primary, auth).await;
    if primary_out.reachable && primary_out.status == 200 {
        if let Some(ref payload) = primary_out.payload {
            if !state.db.is_configured() || ontology_lineage_payload_has_data(payload) {
                return measured_envelope(&primary, payload.clone(), contract);
            }
        }
    }
    let fallback_out = state.upstream.get_json(&fallback, auth).await;
    if fallback_out.reachable && fallback_out.status == 200 {
        if let Some(payload) = fallback_out.payload {
            if !state.db.is_configured() || ontology_lineage_payload_has_data(&payload) {
                return measured_envelope(&fallback, payload, contract);
            }
        }
    }
    if state.db.is_configured() {
        let rid = params
            .get("resource_id")
            .or_else(|| params.get("search"))
            .map(String::as_str);
        let db_payload = gov_repo::fetch_lineage(&state.db, rid).await;
        if is_repo_measured(&db_payload) {
            return postgres_measured_envelope(
                "/api/v4/governance/ontology/lineage",
                db_payload,
                contract,
            );
        }
    }
    not_measured_response(&state, &primary, &primary_out, contract)
}

async fn api_governance_architecture(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    let allowed = ["scope", "subscription", "vnet", "subnet", "layer"];
    let primary = build_upstream_path("/inventory/graph", query.as_deref(), &allowed);
    let fallback = build_upstream_path("/ontology/instances", query.as_deref(), &allowed);
    let params = parse_query_params(query.as_deref());
    let db = state.db.clone();
    proxy_governance_get_with_fallback_or_db(
        &state,
        &headers,
        &primary,
        &fallback,
        "/api/v4/governance/architecture",
        json!({
            "panel": "architecture",
            "views": ["topo", "netpath"],
            "nested_boundaries": ["subscription", "vnet", "subnet", "resource_group"],
            "dynamic_svg_schema": ["views", "containers", "nodes", "edges", "summary"],
            "read_only": true
        }),
        move || async move {
            let scope = params
                .get("scope")
                .or_else(|| params.get("subscription"))
                .map(String::as_str);
            let layer = params.get("layer").map(String::as_str);
            gov_repo::fetch_architecture(&db, scope, layer).await
        },
    )
    .await
}

async fn api_governance_blast_radius(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    if let Err(msg) = validate_auth_header_strict(&headers) {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({ "error": msg }));
    }
    if let Err(msg) = validate_security_cves_query(query.as_deref()) {
        return json_no_store_status(
            StatusCode::BAD_REQUEST,
            json!({ "domain": "governance", "error": governance_error_payload("invalid_query", msg) }),
        );
    }
    let allowed = ["target", "hop", "risk_class", "subscription"];
    let primary = build_upstream_path("/blast-radius", query.as_deref(), &allowed);
    let params = parse_query_params(query.as_deref());
    let db = state.db.clone();
    proxy_governance_get_or_db(
        &state,
        &headers,
        &primary,
        "/api/v4/governance/blast-radius",
        json!({
            "panel": "blast-radius",
            "simulation_only": true,
            "max_hops": 3,
            "safeguards": [
                "stop_condition",
                "tested_rollback",
                "blast_radius_limit",
                "dry_run",
                "logical_target_lock",
                "idempotency_key",
                "two_phase_audit"
            ]
        }),
        move || async move {
            let target = params.get("target").map(String::as_str);
            let hop = query_usize(&params, "hop");
            gov_repo::fetch_blast_radius(&db, target, hop).await
        },
    )
    .await
}

async fn api_governance_promotion_gates(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    let path = build_upstream_path("/promotion-gates", query.as_deref(), &["state", "action_type"]);
    let params = parse_query_params(query.as_deref());
    let db = state.db.clone();
    proxy_governance_get_or_db(
        &state,
        &headers,
        &path,
        "/api/v4/governance/promotion-gates",
        json!({
            "panel": "promotion-gates",
            "required_evidences": [
                "zero_policy_escapes",
                "dry_run_passed",
                "tested_rollback",
                "minimum_observation_window"
            ],
            "recall_overrides_exception": true
        }),
        move || async move {
            let st = params.get("state").map(String::as_str);
            let at = params.get("action_type").map(String::as_str);
            gov_repo::fetch_promotion_gates(&db, st, at).await
        },
    )
    .await
}

fn validate_workflows_query(raw: Option<&str>) -> Result<(), &'static str> {
    validate_security_cves_query(raw)?;
    let Some(q) = raw else {
        return Ok(());
    };
    for pair in q.split('&').filter(|s| !s.is_empty()) {
        let key = pair.split('=').next().unwrap_or("").trim();
        if !matches!(key, "mode" | "template") {
            return Err("unsupported query parameter for /api/v4/governance/workflows (allowed: mode, template)");
        }
    }
    Ok(())
}

fn merge_local_workflow_drafts_into_response(
    payload: &mut Value,
    drafts: &serde_json::Map<String, Value>,
    mode_filter: Option<&str>,
    template_filter: Option<&str>,
) {
    if drafts.is_empty() {
        return;
    }
    let mode_low = mode_filter.map(|s| s.trim().to_ascii_lowercase()).filter(|s| !s.is_empty());
    let tmpl_low = template_filter.map(|s| s.trim().to_ascii_lowercase()).filter(|s| !s.is_empty());
    let mut existing_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
    let list_key = if payload.get("workflows").and_then(Value::as_array).is_some() {
        "workflows"
    } else if payload.get("items").and_then(Value::as_array).is_some() {
        "items"
    } else {
        "workflows"
    };
    let mut merged: Vec<Value> = payload
        .get(list_key)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for item in &merged {
        if let Some(id) = item.get("definition_id").or_else(|| item.get("draft_id")).and_then(Value::as_str) {
            existing_ids.insert(id.to_string());
        }
    }
    let mut added = 0usize;
    for draft in drafts.values() {
        let did = draft.get("definition_id").or_else(|| draft.get("draft_id")).and_then(Value::as_str).unwrap_or("");
        if did.is_empty() || existing_ids.contains(did) {
            continue;
        }
        let lc = draft.get("lifecycle").and_then(Value::as_str).unwrap_or("shadow").to_ascii_lowercase();
        let nm = draft.get("workflow_name").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
        if let Some(ref mf) = mode_low {
            if lc != *mf {
                continue;
            }
        }
        if let Some(ref tf) = tmpl_low {
            if !nm.contains(tf.as_str()) && !did.to_ascii_lowercase().contains(tf.as_str()) {
                continue;
            }
        }
        merged.insert(added, draft.clone());
        added += 1;
    }
    if added > 0 {
        if let Some(obj) = payload.as_object_mut() {
            obj.insert("total".to_string(), json!(merged.len()));
            obj.insert("user_drafts_count".to_string(), json!(added));
            obj.insert("workflows".to_string(), Value::Array(merged.clone()));
            obj.insert("items".to_string(), Value::Array(merged));
        }
    }
}

async fn api_governance_workflows(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    if let Err(msg) = validate_auth_header_strict(&headers) {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({ "error": msg }));
    }
    if let Err(msg) = validate_workflows_query(query.as_deref()) {
        return json_no_store_status(
            StatusCode::BAD_REQUEST,
            json!({ "domain": "governance", "error": governance_error_payload("invalid_query", msg) }),
        );
    }
    let contract = json!({
        "panel": "workflow-builder",
        "default_mode": "shadow",
        "shadow_locked": true,
        "execution_authority": false,
        "stages": [
            "Heimdall.trigger",
            "Forseti.guard",
            "Var.human_approval",
            "Thor.isolated_execute",
            "Vidar.verify_and_Saga.audit"
        ]
    });
    let params = parse_query_params(query.as_deref());
    let mode_owned = params.get("mode").cloned();
    let tmpl_owned = params.get("template").cloned();
    if state.db.is_configured() {
        let data = gov_repo::fetch_workflows(&state.db, mode_owned.as_deref(), tmpl_owned.as_deref()).await;
        if is_repo_measured(&data) {
            return postgres_measured_envelope("/api/v4/governance/workflows", data, contract);
        }
    }
    let path = build_upstream_path("/views/workflow-apps", query.as_deref(), &["mode", "template"]);
    let auth = extract_auth(&headers);
    let up_out = state.upstream.get_json(&path, auth).await;
    if up_out.reachable && up_out.status == 200 {
        if let Some(mut payload) = up_out.payload {
            if state.db.is_configured() {
                let drafts = gov_repo::load_workflow_drafts_map(&state.db).await;
                merge_local_workflow_drafts_into_response(
                    &mut payload,
                    &drafts,
                    mode_owned.as_deref(),
                    tmpl_owned.as_deref(),
                );
            }
            return measured_envelope(&path, payload, contract);
        }
    }
    if state.db.is_configured() {
        let data = gov_repo::fetch_workflows(&state.db, mode_owned.as_deref(), tmpl_owned.as_deref()).await;
        if is_repo_measured(&data) {
            return postgres_measured_envelope("/api/v4/governance/workflows", data, contract);
        }
    }
    not_measured_response(&state, &path, &up_out, contract)
}

async fn api_governance_workflows_validate(
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let ep = "/api/v4/governance/workflows/validate";
    let _actor = match check_doc_mutation_guards(&headers, ep) {
        Ok(a) => a,
        Err(resp) => return resp,
    };
    let result = gov_repo::validate_workflow_draft_static(&body);
    json_no_store_status(
        StatusCode::OK,
        json!({
            "source": "pure-rust-validator",
            "domain": "governance",
            "endpoint": ep,
            "measurement_state": "measured",
            "execution_authority": false,
            "live_dry_run_executed": false,
            "data": result
        }),
    )
}

async fn api_governance_workflows_draft_save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let ep = "/api/v4/governance/workflows/drafts";
    let actor = match check_doc_mutation_guards(&headers, ep) {
        Ok(a) => a,
        Err(resp) => return resp,
    };
    let idem = mutation_idempotency_key(&headers, "gov-wf-draft-save");
    match gov_repo::save_workflow_draft(&state.db, &body, &actor, &idem).await {
        Ok(val) => json_no_store_status(
            StatusCode::OK,
            json!({
                "source": "postgres-direct",
                "domain": "governance",
                "endpoint": ep,
                "measurement_state": "measured",
                "execution_authority": false,
                "persisted": true,
                "data": val
            }),
        ),
        Err((code, err_val)) => json_no_store_status(
            StatusCode::from_u16(code).unwrap_or(StatusCode::BAD_REQUEST),
            json!({
                "domain": "governance",
                "endpoint": ep,
                "persisted": false,
                "error": err_val
            }),
        ),
    }
}

async fn api_governance_workflows_draft_delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(draft_id): AxumPath<String>,
) -> Response {
    let ep = "/api/v4/governance/workflows/drafts/{draft_id}";
    let actor = match check_doc_mutation_guards(&headers, ep) {
        Ok(a) => a,
        Err(resp) => return resp,
    };
    let idem = mutation_idempotency_key(&headers, &format!("gov-wf-draft-del-{}", draft_id.trim()));
    match gov_repo::delete_workflow_draft(&state.db, &draft_id, &actor, &idem).await {
        Ok(val) => json_no_store_status(
            StatusCode::OK,
            json!({
                "source": "postgres-direct",
                "domain": "governance",
                "endpoint": ep,
                "measurement_state": "measured",
                "execution_authority": false,
                "deleted": true,
                "data": val
            }),
        ),
        Err((code, err_val)) => json_no_store_status(
            StatusCode::from_u16(code).unwrap_or(StatusCode::BAD_REQUEST),
            json!({
                "domain": "governance",
                "endpoint": ep,
                "deleted": false,
                "error": err_val
            }),
        ),
    }
}

async fn api_governance_knowledge(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    let provider_filter = sanitize_query_string(query.as_deref(), &["provider"]);
    let params = parse_query_params(query.as_deref());
    let p_filter = params.get("provider").map(String::as_str);
    handle_governance_knowledge(
        &state,
        &headers,
        "/api/v4/governance/knowledge",
        &provider_filter,
        p_filter,
    )
    .await
}

async fn api_governance_knowledge_provider(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(provider): AxumPath<String>,
) -> Response {
    let norm = provider.trim().to_ascii_lowercase();
    if !matches!(norm.as_str(), "github" | "gitlab" | "azure-devops") {
        return json_no_store_status(
            StatusCode::BAD_REQUEST,
            json!({
                "domain": "governance",
                "error": {
                    "code": "invalid_knowledge_provider",
                    "message": "supported providers are github, gitlab, azure-devops"
                },
                "execution_authority": false,
                "no_store": true
            }),
        );
    }
    let endpoint = format!("/api/v4/governance/knowledge/{norm}");
    let filter_str = format!("provider={norm}");
    handle_governance_knowledge(&state, &headers, &endpoint, &filter_str, Some(norm.as_str())).await
}

async fn handle_governance_knowledge(
    state: &AppState,
    headers: &HeaderMap,
    endpoint: &str,
    provider_filter: &str,
    p_filter: Option<&str>,
) -> Response {
    let auth = extract_auth(headers);
    let (cloud_up, github_up) = tokio::join!(
        state.upstream.get_json("/ingestion/cloud-knowledge", auth),
        state.upstream.get_json("/knowledge/github/sources", auth),
    );

    let cloud_data = if cloud_up.reachable && cloud_up.status == 200 {
        cloud_up.payload.clone()
    } else {
        None
    };
    let github_data = if github_up.reachable && github_up.status == 200 {
        github_up.payload.clone()
    } else {
        None
    };

    let contract = json!({
        "panel": p_filter.unwrap_or("knowledge"),
        "providers": ["documents", "github", "gitlab", "azure-devops"],
        "provider_filter": provider_filter,
        "read_only_retrieval": true,
        "unconnected_never_zero": true
    });

    if cloud_data.is_none() && github_data.is_none() {
        if state.db.is_configured() {
            let db_payload = gov_repo::fetch_knowledge(&state.db, p_filter).await;
            if is_repo_measured(&db_payload) {
                return postgres_measured_envelope(endpoint, db_payload, contract);
            }
        }
        return not_measured_response(state, "/ingestion/cloud-knowledge", &cloud_up, contract);
    }

    let measurement_state = if cloud_data.is_some() && github_data.is_some() {
        "measured"
    } else {
        "partial"
    };

    let mut data_val = json!({
        "cloud_knowledge": cloud_data,
        "github_sources": github_data,
        "provider_states": {
            "github": if github_data.is_some() { "measured" } else { "not-measured" },
            "gitlab": "not-connected",
            "azure_devops": "not-connected"
        }
    });
    if state.db.is_configured() {
        let db_payload = gov_repo::fetch_knowledge(&state.db, p_filter).await;
        enrich_gov_payload_with_db(&mut data_val, &db_payload);
    }

    json_no_store_response(json!({
        "source": "operator-service",
        "domain": "governance",
        "endpoint": endpoint,
        "measurement_state": measurement_state,
        "measurement_status": measurement_state,
        "execution_authority": false,
        "auth_mode_supported": ["bearer", "local-session"],
        "no_store": true,
        "contract": contract,
        "data": data_val
    }))
}

async fn api_governance_documents(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(raw_query): RawQuery,
) -> Response {
    if let Err(msg) = validate_auth_header_strict(&headers) {
        return json_no_store_status(
            StatusCode::BAD_REQUEST,
            json!({
                "domain": "governance",
                "endpoint": "/api/v4/governance/documents",
                "error": governance_error_payload("invalid_authorization_header", msg)
            }),
        );
    }
    if let Err(msg) = validate_security_cves_query(raw_query.as_deref()) {
        return json_no_store_status(
            StatusCode::BAD_REQUEST,
            json!({
                "domain": "governance",
                "endpoint": "/api/v4/governance/documents",
                "error": governance_error_payload("invalid_query", msg)
            }),
        );
    }
    let params = parse_query_params(raw_query.as_deref());
    let contract = json!({
        "panel": "documents",
        "malware_scan_required": "ClamAV",
        "preserves_source_digest": true
    });
    if state.db.is_configured() {
        let col = params.get("collection").map(String::as_str);
        let search = params.get("search").map(String::as_str);
        let lim = query_usize(&params, "limit");
        let data = gov_repo::fetch_operational_documents_unified(&state.db, col, search, lim).await;
        if is_repo_measured(&data) {
            return postgres_measured_envelope("/api/v4/governance/documents", data, contract);
        }
    }
    let path = build_upstream_path(
        "/documents",
        raw_query.as_deref(),
        &["collection", "search", "cursor", "limit"],
    );
    let db = state.db.clone();
    proxy_governance_get_or_db(
        &state,
        &headers,
        &path,
        "/api/v4/governance/documents",
        contract,
        move || async move {
            let col_s = params.get("collection").map(String::as_str);
            let search_s = params.get("search").map(String::as_str);
            let lim_u = query_usize(&params, "limit");
            gov_repo::fetch_operational_documents_unified(&db, col_s, search_s, lim_u).await
        },
    )
    .await
}

fn check_doc_mutation_guards(headers: &HeaderMap, endpoint: &str) -> Result<String, Response> {
    if let Err(msg) = validate_same_origin_mutation(headers) {
        return Err(json_no_store_status(
            StatusCode::FORBIDDEN,
            json!({
                "domain": "governance",
                "endpoint": endpoint,
                "persisted": false,
                "error": governance_error_payload("cross_origin_forbidden", msg)
            }),
        ));
    }
    match require_governance_mutation_auth(headers) {
        Ok(actor) => Ok(actor),
        Err((status, err_val)) => Err(json_no_store_status(
            status,
            json!({
                "domain": "governance",
                "endpoint": endpoint,
                "persisted": false,
                "error": err_val
            }),
        )),
    }
}

async fn api_governance_documents_save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let ep = "/api/v4/governance/documents";
    let actor = match check_doc_mutation_guards(&headers, ep) {
        Ok(a) => a,
        Err(resp) => return resp,
    };
    let doc_id = body.get("doc_id").and_then(Value::as_str);
    let title = body.get("title").and_then(Value::as_str).unwrap_or("");
    let collection = body
        .get("collection")
        .and_then(Value::as_str)
        .unwrap_or("sre-runbooks");
    let blocks: Option<Vec<Value>> = body
        .get("blocks")
        .and_then(Value::as_array)
        .cloned();
    let markdown = body.get("markdown").and_then(Value::as_str);
    let commit_message = body
        .get("commit_message")
        .and_then(Value::as_str)
        .unwrap_or("");
    let active = body.get("active").and_then(Value::as_bool);
    let forked_from = body.get("forked_from").and_then(Value::as_str);
    let idem = mutation_idempotency_key(&headers, "gov-doc-save");

    match gov_repo::save_operational_document(
        &state.db,
        doc_id,
        title,
        collection,
        blocks.as_deref(),
        markdown,
        commit_message,
        active,
        forked_from,
        &actor,
        &idem,
    )
    .await
    {
        Ok(val) => json_no_store_status(
            StatusCode::OK,
            json!({
                "source": "postgres-direct",
                "domain": "governance",
                "endpoint": ep,
                "measurement_state": "measured",
                "execution_authority": false,
                "persisted": true,
                "data": val
            }),
        ),
        Err((code, err)) => json_no_store_status(
            StatusCode::from_u16(code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
            json!({ "domain": "governance", "endpoint": ep, "persisted": false, "error": err }),
        ),
    }
}

async fn api_governance_documents_analyze_upload(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let ep = "/api/v4/governance/documents/analyze-upload";
    let _actor = match check_doc_mutation_guards(&headers, ep) {
        Ok(a) => a,
        Err(resp) => return resp,
    };
    let filename = body.get("filename").and_then(Value::as_str).unwrap_or("");
    let collection = body
        .get("collection")
        .and_then(Value::as_str)
        .unwrap_or("sre-runbooks");
    let content_base64 = body
        .get("content_base64")
        .and_then(Value::as_str)
        .unwrap_or("");
    match gov_repo::analyze_document_upload(&state.db, filename, collection, content_base64).await {
        Ok(val) => json_no_store_status(
            StatusCode::OK,
            json!({
                "source": "pure-rust-extractor",
                "domain": "governance",
                "endpoint": ep,
                "measurement_state": "measured",
                "execution_authority": false,
                "data": val
            }),
        ),
        Err((code, err)) => json_no_store_status(
            StatusCode::from_u16(code).unwrap_or(StatusCode::BAD_REQUEST),
            json!({ "domain": "governance", "endpoint": ep, "error": err }),
        ),
    }
}

async fn api_governance_documents_commit_upload(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let ep = "/api/v4/governance/documents/commit-upload";
    let actor = match check_doc_mutation_guards(&headers, ep) {
        Ok(a) => a,
        Err(resp) => return resp,
    };
    let filename = body.get("filename").and_then(Value::as_str).unwrap_or("uploaded-document");
    let format = body.get("format").and_then(Value::as_str).unwrap_or("md");
    let title = body.get("title").and_then(Value::as_str).unwrap_or(filename);
    let collection = body
        .get("collection")
        .and_then(Value::as_str)
        .unwrap_or("sre-runbooks");
    let target_doc_id = body.get("target_doc_id").and_then(Value::as_str);
    let blocks: Vec<Value> = body
        .get("blocks")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let markdown = body.get("markdown").and_then(Value::as_str).unwrap_or("");
    let artifact_sha = body
        .get("artifact_sha256")
        .and_then(Value::as_str)
        .unwrap_or("");
    let commit_message = body
        .get("commit_message")
        .and_then(Value::as_str)
        .unwrap_or("");
    let idem = mutation_idempotency_key(&headers, "gov-doc-upload");

    match gov_repo::commit_document_upload(
        &state.db,
        filename,
        format,
        title,
        collection,
        target_doc_id,
        &blocks,
        markdown,
        artifact_sha,
        commit_message,
        &actor,
        &idem,
    )
    .await
    {
        Ok(val) => json_no_store_status(
            StatusCode::OK,
            json!({
                "source": "postgres-direct",
                "domain": "governance",
                "endpoint": ep,
                "measurement_state": "measured",
                "execution_authority": false,
                "persisted": true,
                "data": val
            }),
        ),
        Err((code, err)) => json_no_store_status(
            StatusCode::from_u16(code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
            json!({ "domain": "governance", "endpoint": ep, "persisted": false, "error": err }),
        ),
    }
}

async fn api_governance_documents_toggle_active(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(doc_id): AxumPath<String>,
    Json(body): Json<Value>,
) -> Response {
    let ep = "/api/v4/governance/documents/{doc_id}/toggle-active";
    let actor = match check_doc_mutation_guards(&headers, ep) {
        Ok(a) => a,
        Err(resp) => return resp,
    };
    let Some(active) = body.get("active").and_then(Value::as_bool) else {
        return json_no_store_status(
            StatusCode::BAD_REQUEST,
            json!({
                "domain": "governance",
                "endpoint": ep,
                "error": governance_error_payload("missing_active", "boolean 필드 'active'가 필요합니다.")
            }),
        );
    };
    let reason = body.get("reason").and_then(Value::as_str).unwrap_or("");
    let idem = mutation_idempotency_key(&headers, &format!("gov-doc-toggle-{doc_id}"));
    match gov_repo::toggle_operational_document_active(&state.db, &doc_id, active, reason, &actor, &idem).await {
        Ok(val) => json_no_store_status(
            StatusCode::OK,
            json!({
                "source": "postgres-direct",
                "domain": "governance",
                "endpoint": ep,
                "measurement_state": "measured",
                "execution_authority": false,
                "persisted": true,
                "data": val
            }),
        ),
        Err((code, err)) => json_no_store_status(
            StatusCode::from_u16(code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
            json!({ "domain": "governance", "endpoint": ep, "persisted": false, "error": err }),
        ),
    }
}

async fn api_governance_documents_revert(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(doc_id): AxumPath<String>,
    Json(body): Json<Value>,
) -> Response {
    let ep = "/api/v4/governance/documents/{doc_id}/revert";
    let actor = match check_doc_mutation_guards(&headers, ep) {
        Ok(a) => a,
        Err(resp) => return resp,
    };
    let Some(target_version) = body.get("target_version").and_then(Value::as_u64) else {
        return json_no_store_status(
            StatusCode::BAD_REQUEST,
            json!({
                "domain": "governance",
                "endpoint": ep,
                "error": governance_error_payload("missing_target_version", "복원할 'target_version' 정수가 필요합니다.")
            }),
        );
    };
    let idem = mutation_idempotency_key(&headers, &format!("gov-doc-revert-{doc_id}-v{target_version}"));
    match gov_repo::revert_operational_document(&state.db, &doc_id, target_version, &actor, &idem).await {
        Ok(val) => json_no_store_status(
            StatusCode::OK,
            json!({
                "source": "postgres-direct",
                "domain": "governance",
                "endpoint": ep,
                "measurement_state": "measured",
                "execution_authority": false,
                "persisted": true,
                "data": val
            }),
        ),
        Err((code, err)) => json_no_store_status(
            StatusCode::from_u16(code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
            json!({ "domain": "governance", "endpoint": ep, "persisted": false, "error": err }),
        ),
    }
}

async fn api_governance_documents_distill(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(doc_id): AxumPath<String>,
    Json(_body): Json<Value>,
) -> Response {
    let ep = "/api/v4/governance/documents/{doc_id}/distill";
    let actor = match check_doc_mutation_guards(&headers, ep) {
        Ok(a) => a,
        Err(resp) => return resp,
    };
    let idem = mutation_idempotency_key(&headers, &format!("gov-doc-distill-{doc_id}"));
    match gov_repo::distill_operational_document_now(&state.db, &doc_id, &actor, &idem).await {
        Ok(val) => json_no_store_status(
            StatusCode::OK,
            json!({
                "source": "postgres-direct",
                "domain": "governance",
                "endpoint": ep,
                "measurement_state": "measured",
                "execution_authority": false,
                "persisted": true,
                "data": val
            }),
        ),
        Err((code, err)) => json_no_store_status(
            StatusCode::from_u16(code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
            json!({ "domain": "governance", "endpoint": ep, "persisted": false, "error": err }),
        ),
    }
}

async fn api_governance_documents_causal_infer(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let ep = "/api/v4/governance/documents/causal-infer";
    let _actor = match check_doc_mutation_guards(&headers, ep) {
        Ok(a) => a,
        Err(resp) => return resp,
    };
    let scope = body.get("scope").and_then(Value::as_str).unwrap_or("all_active");
    if !matches!(scope, "doc" | "all_active") {
        return json_no_store_status(
            StatusCode::BAD_REQUEST,
            json!({
                "domain": "governance",
                "endpoint": ep,
                "error": governance_error_payload("invalid_scope", "scope는 'doc' 또는 'all_active'만 허용됩니다.")
            }),
        );
    }
    let doc_id = body.get("doc_id").and_then(Value::as_str);
    let treatment = body.get("treatment").and_then(Value::as_str).unwrap_or("");
    let outcome = body.get("outcome").and_then(Value::as_str).unwrap_or("");
    let do_value = body.get("do_value").and_then(Value::as_f64).unwrap_or(1.0);
    if !do_value.is_finite() || !(-100.0..=100.0).contains(&do_value) {
        return json_no_store_status(
            StatusCode::BAD_REQUEST,
            json!({
                "domain": "governance",
                "endpoint": ep,
                "error": governance_error_payload("invalid_do_value", "do_value는 -100..=100 범위의 유한 실수여야 합니다.")
            }),
        );
    }
    let mut observed: std::collections::BTreeMap<String, f64> = std::collections::BTreeMap::new();
    if let Some(obj) = body.get("observed").and_then(Value::as_object) {
        for (k, v) in obj.iter().take(128) {
            if k.is_empty() || k.len() > 96 || k.chars().any(char::is_control) {
                continue;
            }
            if let Some(f) = v.as_f64() {
                if f.is_finite() {
                    observed.insert(k.clone(), f);
                }
            }
        }
    }
    let mut inhibitors: std::collections::BTreeMap<String, Option<bool>> = std::collections::BTreeMap::new();
    if let Some(obj) = body.get("active_inhibitors").and_then(Value::as_object) {
        for (k, v) in obj.iter().take(128) {
            if k.is_empty() || k.len() > 96 || k.chars().any(char::is_control) {
                continue;
            }
            let state_opt = match v {
                Value::Bool(b) => Some(*b),
                Value::Null => None,
                Value::String(s) if s.eq_ignore_ascii_case("true") => Some(true),
                Value::String(s) if s.eq_ignore_ascii_case("false") => Some(false),
                _ => None,
            };
            inhibitors.insert(k.clone(), state_opt);
        }
    }
    let inline_distill = body.get("inline_distillation");

    match gov_repo::infer_document_causal_ontology(
        &state.db,
        scope,
        doc_id,
        treatment,
        outcome,
        do_value,
        &observed,
        &inhibitors,
        inline_distill,
    )
    .await
    {
        Ok(val) => json_no_store_status(
            StatusCode::OK,
            json!({
                "source": "fdai-domain-core::causal_ontology",
                "domain": "governance",
                "endpoint": ep,
                "measurement_state": "measured",
                "execution_authority": false,
                "data": val
            }),
        ),
        Err((code, err)) => json_no_store_status(
            StatusCode::from_u16(code).unwrap_or(StatusCode::UNPROCESSABLE_ENTITY),
            json!({ "domain": "governance", "endpoint": ep, "error": err }),
        ),
    }
}

async fn api_governance_trust_routing(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    let path = build_upstream_path("/trust-routing", query.as_deref(), &["window", "subscription"]);
    let params = parse_query_params(query.as_deref());
    let db = state.db.clone();
    proxy_governance_get_or_db(
        &state,
        &headers,
        &path,
        "/api/v4/governance/trust-routing",
        json!({
            "panel": "trust-routing",
            "tiers": ["T0", "T1", "T2"],
            "deterministic_first": true,
            "verifier_abstain_on_insufficient_evidence": true
        }),
        move || async move {
            let win = params.get("window").map(String::as_str);
            gov_repo::fetch_trust_routing(&db, win).await
        },
    )
    .await
}

async fn api_governance_scope(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    let path = build_upstream_path("/scope", query.as_deref(), &["axis", "subscription"]);
    let params = parse_query_params(query.as_deref());
    let db = state.db.clone();
    proxy_governance_get_or_db(
        &state,
        &headers,
        &path,
        "/api/v4/governance/scope",
        json!({
            "panel": "scope",
            "axes": ["monitoring", "action"],
            "draft_mode": "proposal_only",
            "direct_mutation_forbidden": true
        }),
        move || async move {
            let axis = params.get("axis").map(String::as_str);
            gov_repo::fetch_scope(&db, axis).await
        },
    )
    .await
}

async fn api_governance_frameworks(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    if let Err(msg) = validate_auth_header_strict(&headers) {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({ "error": msg }));
    }
    if let Err(msg) = validate_security_cves_query(query.as_deref()) {
        return json_no_store_status(
            StatusCode::BAD_REQUEST,
            json!({ "domain": "governance", "error": governance_error_payload("invalid_query", msg) }),
        );
    }
    let allowed = ["framework", "search", "q", "limit", "offset"];
    let path = build_upstream_path("/frameworks", query.as_deref(), &allowed);
    let params = parse_query_params(query.as_deref());
    let db = state.db.clone();
    if let Some(csa_key) = params
        .get("framework")
        .and_then(|f| gov_repo::is_csa_assessment_key(f))
    {
        let search = params
            .get("search")
            .or_else(|| params.get("q"))
            .map(String::as_str);
        let lim = query_usize(&params, "limit");
        let off = query_usize(&params, "offset");
        let payload = gov_repo::fetch_csa_assessment(&db, csa_key, search, lim, off).await;
        let contract = json!({
            "panel": "rules",
            "assessment": csa_key,
            "is_csa_assessment": true,
            "not_measured_never_zero": true,
            "execution_authority": false
        });
        if state.db.is_configured() {
            return postgres_measured_envelope("/api/v4/governance/frameworks", payload, contract);
        }
        return json_no_store_status(
            StatusCode::OK,
            json!({
                "source": "official-catalog-offline",
                "domain": "governance",
                "endpoint": "/api/v4/governance/frameworks",
                "measurement_state": "not-measured",
                "measurement_status": "not-measured",
                "contract": contract,
                "data": payload
            }),
        );
    }
    proxy_governance_get_or_db(
        &state,
        &headers,
        &path,
        "/api/v4/governance/frameworks",
        json!({
            "panel": "rules",
            "frameworks": ["mcsb", "caf", "wara", "waf", "msrc", "casa", "alz-review", "golive", "mission-critical", "waf-maturity", "finops", "devops"],
            "real_postgres_projections": true,
            "not_measured_never_zero": true
        }),
        move || async move {
            let fw = params.get("framework").map(String::as_str);
            let search = params
                .get("search")
                .or_else(|| params.get("q"))
                .map(String::as_str);
            let lim = query_usize(&params, "limit");
            let off = query_usize(&params, "offset");
            gov_repo::fetch_frameworks(&db, fw, search, lim, off).await
        },
    )
    .await
}

async fn api_governance_rule_request_verify(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(rule_id): AxumPath<String>,
) -> Response {
    let ep = "/api/v4/governance/rules/{rule_id}/request-verify";
    let actor = match check_doc_mutation_guards(&headers, ep) {
        Ok(a) => a,
        Err(resp) => return resp,
    };
    let trimmed = rule_id.trim();
    if !is_safe_rule_id(trimmed) {
        return json_no_store_status(
            StatusCode::BAD_REQUEST,
            json!({
                "domain": "governance",
                "endpoint": ep,
                "persisted": false,
                "error": governance_error_payload("invalid_rule_id", "유효하지 않은 규칙 ID 형식입니다.")
            }),
        );
    }
    let idem = mutation_idempotency_key(&headers, &format!("gov-rule-verify-{trimmed}"));
    match gov_repo::request_rule_agent_verification(&state.db, trimmed, &actor, &idem).await {
        Ok(val) => json_no_store_status(
            StatusCode::OK,
            json!({
                "source": "postgres-direct",
                "domain": "governance",
                "endpoint": ep,
                "measurement_state": "measured",
                "execution_authority": false,
                "persisted": true,
                "data": val
            }),
        ),
        Err((code, err_val)) => json_no_store_status(
            StatusCode::from_u16(code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
            json!({
                "domain": "governance",
                "endpoint": ep,
                "persisted": false,
                "error": err_val
            }),
        ),
    }
}

const INTERVIEW_QUEUE_CACHE_TTL_SECS: u64 = 30;
static INTERVIEW_QUEUE_CACHE: OnceLock<
    std::sync::Arc<crate::perf_http::SingleflightTtlCache<u64, Value>>,
> = OnceLock::new();

fn interview_queue_cache() -> &'static std::sync::Arc<crate::perf_http::SingleflightTtlCache<u64, Value>>
{
    INTERVIEW_QUEUE_CACHE.get_or_init(|| {
        std::sync::Arc::new(crate::perf_http::SingleflightTtlCache::new(
            std::time::Duration::from_secs(INTERVIEW_QUEUE_CACHE_TTL_SECS),
            8,
        ))
    })
}

fn invalidate_interview_queue_cache() {
    if let Some(cache) = INTERVIEW_QUEUE_CACHE.get() {
        let c = std::sync::Arc::clone(cache);
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                c.invalidate_all().await;
            });
        }
    }
}

async fn api_governance_interviews_queue(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    if let Err(msg) = validate_auth_header_strict(&headers) {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({ "error": msg }));
    }
    let db_scope = state.db.cache_scope_key();
    let db = state.db.clone();
    let loaded = interview_queue_cache()
        .get_or_try_load(db_scope, false, || async move {
            let fresh = gov_repo::fetch_governance_interview_queue(&db).await;
            if is_repo_measured(&fresh) {
                Ok(fresh)
            } else {
                Err(fresh)
            }
        })
        .await;
    let data = match loaded {
        Ok(v) | Err(v) => v,
    };
    let mstate = data
        .get("measurement_status")
        .and_then(Value::as_str)
        .unwrap_or("not-measured");
    json_no_store_status(
        StatusCode::OK,
        json!({
            "source": if state.db.is_configured() { "postgres-direct" } else { "offline" },
            "domain": "governance",
            "endpoint": "/api/v4/governance/interviews/queue",
            "measurement_state": mstate,
            "execution_authority": false,
            "data": data
        }),
    )
}

async fn api_governance_assessment_interviews_list(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    if let Err(msg) = validate_auth_header_strict(&headers) {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({ "error": msg }));
    }
    let responses = gov_repo::load_assessment_interviews(&state.db).await;
    json_no_store_status(
        StatusCode::OK,
        json!({
            "source": if state.db.is_configured() { "postgres-direct" } else { "offline" },
            "domain": "governance",
            "endpoint": "/api/v4/governance/assessments/interviews",
            "measurement_state": if state.db.is_configured() { "measured" } else { "not-measured" },
            "execution_authority": false,
            "data": {
                "response_count": responses.len(),
                "responses": responses
            }
        }),
    )
}

async fn api_governance_assessment_interviews_save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    if let Err(msg) = validate_auth_header_strict(&headers) {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({ "error": msg }));
    }
    if let Err(msg) = validate_same_origin_mutation(&headers) {
        return json_no_store_status(
            StatusCode::FORBIDDEN,
            json!({
                "domain": "governance",
                "endpoint": "/api/v4/governance/assessments/interviews",
                "persisted": false,
                "error": governance_error_payload("cross_origin_forbidden", msg)
            }),
        );
    }
    let assessment_key = body
        .get("assessment_key")
        .or_else(|| body.get("framework"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let control_id = body
        .get("control_id")
        .and_then(Value::as_str)
        .unwrap_or("");
    let selected_choices: Vec<String> = body
        .get("selected_choices")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();
    let note = body.get("note").and_then(Value::as_str).unwrap_or("");
    let evidence_ref = body
        .get("evidence_ref")
        .and_then(Value::as_str)
        .unwrap_or("");
    let responder = sanitize_interview_responder(&headers, body.get("responder").and_then(Value::as_str));
    let idem = mutation_idempotency_key(&headers, &format!("csa-iv-{assessment_key}-{control_id}"));
    match gov_repo::save_assessment_interview(
        &state.db,
        assessment_key,
        control_id,
        &selected_choices,
        note,
        evidence_ref,
        &responder,
        &idem,
    )
    .await
    {
        Ok(val) => {
            invalidate_interview_queue_cache();
            json_no_store_status(
                StatusCode::OK,
                json!({
                    "source": "postgres-direct",
                    "domain": "governance",
                    "endpoint": "/api/v4/governance/assessments/interviews",
                    "measurement_state": "measured",
                    "execution_authority": false,
                    "persisted": true,
                    "data": val
                }),
            )
        }
        Err((code, err_val)) => {
            let status = StatusCode::from_u16(code).unwrap_or(StatusCode::BAD_REQUEST);
            json_no_store_status(
                status,
                json!({
                    "domain": "governance",
                    "endpoint": "/api/v4/governance/assessments/interviews",
                    "persisted": false,
                    "error": err_val
                }),
            )
        }
    }
}

async fn api_governance_security_posture(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    if let Err(msg) = validate_auth_header_strict(&headers) {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({"error": msg}));
    }
    let data = gov_repo::fetch_security_governance_posture(&state.db).await;
    let mstate = data
        .get("measurement_status")
        .and_then(Value::as_str)
        .unwrap_or("measured");
    json_no_store_status(
        StatusCode::OK,
        json!({
            "domain": "governance",
            "endpoint": "/api/v4/governance/security/posture",
            "measurement_state": mstate,
            "data": data
        }),
    )
}

async fn api_governance_security_cves(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(raw_query): RawQuery,
) -> Response {
    if let Err(msg) = validate_auth_header_strict(&headers) {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({"error": msg}));
    }
    if let Err(msg) = validate_security_cves_query(raw_query.as_deref()) {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({"error": msg}));
    }
    let params = parse_query_params(raw_query.as_deref());
    if let Err(msg) = validate_security_filter_enums(&params) {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({"error": msg}));
    }
    let search = params
        .get("search")
        .or_else(|| params.get("q"))
        .map(String::as_str);
    let severity = params.get("severity").map(String::as_str);
    let exploit = params.get("exploit").map(String::as_str);
    let priority = params.get("priority").map(String::as_str);
    let runtime_only = params
        .get("runtime_only")
        .map(|s| matches!(s.as_str(), "1" | "true" | "yes"))
        .unwrap_or(false);
    let lim = query_usize(&params, "limit");
    let off = query_usize(&params, "offset");

    let data = gov_repo::fetch_security_cves(
        &state.db,
        search,
        severity,
        exploit,
        priority,
        runtime_only,
        lim,
        off,
    )
    .await;
    let mstate = data
        .get("measurement_status")
        .and_then(Value::as_str)
        .unwrap_or("measured");
    json_no_store_status(
        StatusCode::OK,
        json!({
            "domain": "governance",
            "endpoint": "/api/v4/governance/security/cves",
            "measurement_state": mstate,
            "data": data
        }),
    )
}

async fn api_governance_security_unknown_vulns(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    if let Err(msg) = validate_auth_header_strict(&headers) {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({"error": msg}));
    }
    let data = gov_repo::fetch_security_unknown_vulns(&state.db).await;
    let mstate = data
        .get("measurement_status")
        .and_then(Value::as_str)
        .unwrap_or("measured");
    json_no_store_status(
        StatusCode::OK,
        json!({
            "domain": "governance",
            "endpoint": "/api/v4/governance/security/unknown-vulns",
            "measurement_state": mstate,
            "data": data
        }),
    )
}

const SHIELD_LIVE_CACHE_TTL_SECS: u64 = 30;
static SUBSCRIPTION_SHIELD_LIVE_CACHE: OnceLock<crate::perf_http::SingleflightTtlCache<u64, Value>> =
    OnceLock::new();

async fn api_governance_security_subscription_shield(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    if let Err(msg) = validate_auth_header_strict(&headers) {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({"error": msg}));
    }
    let auth = extract_auth(&headers);
    let (ov_res, cp_res, al_res) = tokio::join!(
        state
            .upstream
            .get_json("/api/v1/operator/security/subscription-shield/overview", auth),
        state
            .upstream
            .get_json("/api/v1/operator/security/subscription-shield/choke-points", auth),
        state
            .upstream
            .get_json("/api/v1/operator/security/subscription-shield/inbox-alerts", auth),
    );
    if ov_res.reachable && ov_res.status == 200 {
        if let Some(ov_body) = ov_res.payload {
            let is_up_measured = ov_body
                .get("measurement_status")
                .and_then(Value::as_str)
                == Some("measured")
                && ov_body
                    .get("subscriptions")
                    .and_then(Value::as_array)
                    .is_some_and(|a| !a.is_empty());
            if is_up_measured {
                let choke_points = cp_res
                    .payload
                    .as_ref()
                    .and_then(|v| v.get("choke_points").and_then(Value::as_array))
                    .cloned()
                    .unwrap_or_default();
                let alerts = al_res
                    .payload
                    .as_ref()
                    .and_then(|v| v.get("alerts").and_then(Value::as_array))
                    .cloned()
                    .unwrap_or_default();
                let mut merged = ov_body;
                if let Some(obj) = merged.as_object_mut() {
                    obj.insert("choke_points".to_string(), Value::Array(choke_points));
                    obj.insert("alerts".to_string(), Value::Array(alerts));
                }
                return measured_envelope(
                    "/api/v4/governance/security/subscription-shield",
                    merged,
                    json!({ "panel": "rules", "autonomy_mode": "shadow", "requires_hil_approval": true }),
                );
            }
        }
    }

    if state.db.is_configured() {
        let cache = SUBSCRIPTION_SHIELD_LIVE_CACHE.get_or_init(|| {
            crate::perf_http::SingleflightTtlCache::new(
                std::time::Duration::from_secs(SHIELD_LIVE_CACHE_TTL_SECS),
                8,
            )
        });
        let db_scope = state.db.cache_scope_key();
        let db = state.db.clone();
        let loaded = cache
            .get_or_try_load(db_scope, false, || async move {
                let fresh = gov_repo::fetch_live_subscription_shield_projection(&db).await;
                if is_repo_measured(&fresh) {
                    Ok(fresh)
                } else {
                    Err(fresh)
                }
            })
            .await;
        let data = match loaded {
            Ok(v) | Err(v) => v,
        };
        if is_repo_measured(&data) {
            return postgres_measured_envelope(
                "/api/v4/governance/security/subscription-shield",
                data,
                json!({ "panel": "rules", "autonomy_mode": "shadow", "requires_hil_approval": true }),
            );
        }
        return json_no_store_status(
            StatusCode::OK,
            json!({
                "source": "postgres-direct",
                "domain": "governance",
                "endpoint": "/api/v4/governance/security/subscription-shield",
                "measurement_state": "not-measured",
                "execution_authority": false,
                "data": data
            }),
        );
    }

    json_no_store_status(
        StatusCode::OK,
        json!({
            "source": "console-fallback",
            "domain": "governance",
            "endpoint": "/api/v4/governance/security/subscription-shield",
            "measurement_state": "not-measured",
            "execution_authority": false,
            "data": {
                "measurement_status": "not-measured",
                "reason": "operator_and_postgres_unconfigured",
                "subscriptions": [],
                "choke_points": [],
                "alerts": []
            }
        }),
    )
}

async fn api_governance_ontology_lineage_graph(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(raw_query): RawQuery,
) -> Response {
    if let Err(msg) = validate_auth_header_strict(&headers) {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({"error": msg}));
    }
    if let Err(msg) = validate_security_cves_query(raw_query.as_deref()) {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({"error": msg}));
    }
    let params = parse_query_params(raw_query.as_deref());
    let mode = params
        .get("mode")
        .map(String::as_str)
        .unwrap_or("clustered");
    if !matches!(mode, "clustered" | "full") {
        return json_no_store_status(
            StatusCode::BAD_REQUEST,
            json!({"error": "mode must be 'clustered' or 'full'"}),
        );
    }
    let data = gov_repo::fetch_lineage_graph(&state.db, mode).await;
    let mstate = data
        .get("measurement_status")
        .and_then(Value::as_str)
        .unwrap_or("not-measured");
    json_no_store_status(
        StatusCode::OK,
        json!({
            "domain": "governance",
            "endpoint": "/api/v4/governance/ontology/lineage/graph",
            "measurement_state": mstate,
            "data": data
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build_router;
    use axum::{
        body::Body,
        http::{Request, StatusCode},
    };
    use http_body_util::BodyExt;
    use std::path::PathBuf;
    use tower::ServiceExt;

    fn repo_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."))
    }

    fn offline_state() -> AppState {
        // Port 9 (discard) / closed local port + explicitly unconfigured DB guarantees deterministic offline fallback.
        let mut state = AppState::from_repo_root(repo_root(), "http://127.0.0.1:1".to_string());
        state.db = crate::db::DbHandle::from_dsn_opt(None, false);
        state
    }

    async fn read_body_string(resp: Response) -> Result<String, String> {
        let bytes = resp
            .into_body()
            .collect()
            .await
            .map_err(|e| format!("failed to collect response body: {e}"))?
            .to_bytes();
        String::from_utf8(bytes.to_vec()).map_err(|e| format!("invalid utf-8 body: {e}"))
    }

    #[test]
    fn governance_panel_manifest_has_exact_15_panels() {
        let ids = panel_ids();
        assert_eq!(ids.len(), 15);
        for required in [
            "rules",
            "trust-routing",
            "ontology",
            "scope",
            "architecture",
            "blast-radius",
            "promotion-gates",
            "change-policies",
            "workflow-builder",
            "automation-blueprints",
            "knowledge",
            "github",
            "gitlab",
            "azure-devops",
            "documents",
        ] {
            assert!(
                ids.contains(&required),
                "missing required governance panel id: {required}"
            );
        }
        assert_eq!(api_endpoints().len(), 16);
    }

    #[test]
    fn governance_query_sanitizer_keeps_only_allowed_safe_pairs() {
        let out = build_upstream_path(
            "/rules",
            Some("origin=active&severity=critical&evil=1&search=aks&bad=foo%0a"),
            &["origin", "severity", "search"],
        );
        assert_eq!(out, "/rules?origin=active&severity=critical&search=aks");

        let blocked = build_upstream_path(
            "/rules",
            Some("search=hello world&origin=a#frag&limit=50"),
            &["search", "origin", "limit"],
        );
        assert_eq!(blocked, "/rules?limit=50");

        let ontology_root = build_upstream_path(
            "/ontology/instances/explore",
            Some("root=scope-ddcc51d93c16973d%2Fresource-group%2Frg-fdai-dev-wus3&depth=1&limit=150"),
            &["root", "depth", "limit"],
        );
        assert_eq!(
            ontology_root,
            "/ontology/instances/explore?root=scope-ddcc51d93c16973d%2Fresource-group%2Frg-fdai-dev-wus3&depth=1&limit=150"
        );

        let traversal_blocked = build_upstream_path(
            "/ontology/instances/explore",
            Some("root=..%2Fetc%2Fpasswd&origin=foo%2Fbar&depth=1"),
            &["root", "origin", "depth"],
        );
        assert_eq!(traversal_blocked, "/ontology/instances/explore?depth=1");

        // RT-GOV-03: mixed & double-encoded traversal MUST be blocked even on resource-ID keys.
        let mixed_blocked = build_upstream_path(
            "/ontology/instances/explore",
            Some("root=%2e.%2fetc&resource_id=.%2e%2fetc&target=%252e%252e%252fetc&depth=1"),
            &["root", "resource_id", "target", "depth"],
        );
        assert_eq!(mixed_blocked, "/ontology/instances/explore?depth=1");
    }

    #[tokio::test]
    async fn governance_redteam_hardening_guards_block_csrf_traversal_and_bloat() -> Result<(), String> {
        // RT-GOV-08: None vs Some("") MUST produce distinct cache keys.
        assert_ne!(
            rules_cache_key("/rules", None),
            rules_cache_key("/rules", Some(""))
        );
        // RT-GOV-11: responder sanitizer strips control chars.
        let empty_headers = HeaderMap::new();
        assert_eq!(
            sanitize_interview_responder(&empty_headers, Some("ops\r\nadmin")),
            "opsadmin"
        );

        let app = build_router(offline_state());

        // RT-GOV-01: cross-site Origin MUST be blocked with 403 FORBIDDEN on interviews & activation.
        let csrf_iv_req = Request::builder()
            .method("POST")
            .uri("/api/v4/governance/assessments/interviews")
            .header("content-type", "application/json")
            .header("origin", "https://evil.example")
            .body(Body::from(r#"{"assessment_key":"casa","control_id":"CASA-01","note":"x"}"#))
            .map_err(|e| format!("req build error: {e}"))?;
        let Ok(csrf_iv_resp) = app.clone().oneshot(csrf_iv_req).await;
        assert_eq!(csrf_iv_resp.status(), StatusCode::FORBIDDEN);

        let csrf_act_req = Request::builder()
            .method("PATCH")
            .uri("/api/v4/governance/rules/RULE-COST-011/activation")
            .header("content-type", "application/json")
            .header("sec-fetch-site", "cross-site")
            .body(Body::from(r#"{"enabled":false,"severity":"medium"}"#))
            .map_err(|e| format!("req build error: {e}"))?;
        let Ok(csrf_act_resp) = app.clone().oneshot(csrf_act_req).await;
        assert_eq!(csrf_act_resp.status(), StatusCode::FORBIDDEN);

        // RT-GOV-06: spoofed/unknown control_id MUST be rejected with 400 BAD_REQUEST.
        let bad_cid_req = Request::builder()
            .method("POST")
            .uri("/api/v4/governance/assessments/interviews")
            .header("content-type", "application/json")
            .header("origin", "http://127.0.0.1:5290")
            .body(Body::from(r#"{"assessment_key":"casa","control_id":"SPOOFED-BLOAT-9999","note":"x"}"#))
            .map_err(|e| format!("req build error: {e}"))?;
        let Ok(bad_cid_resp) = app.clone().oneshot(bad_cid_req).await;
        assert_eq!(bad_cid_resp.status(), StatusCode::BAD_REQUEST);

        // RT-GOV-10: offline official assessment MUST NOT claim postgres-direct / measured.
        let offline_fw_req = Request::builder()
            .uri("/api/v4/governance/frameworks?framework=casa")
            .body(Body::empty())
            .map_err(|e| format!("req build error: {e}"))?;
        let Ok(offline_fw_resp) = app.oneshot(offline_fw_req).await;
        assert_eq!(offline_fw_resp.status(), StatusCode::OK);
        let offline_fw_body = read_body_string(offline_fw_resp).await?;
        let offline_fw_json: Value = serde_json::from_str(&offline_fw_body)
            .map_err(|e| format!("json parse error: {e}"))?;
        assert_eq!(offline_fw_json["source"], "official-catalog-offline");
        assert_eq!(offline_fw_json["measurement_state"], "not-measured");
        Ok(())
    }

    #[tokio::test]
    async fn governance_page_renders_all_13_panels_and_svg_canvas_assets() -> Result<(), String> {
        let app = build_router(offline_state());
        let req = Request::builder()
            .uri("/governance")
            .body(Body::empty())
            .map_err(|e| format!("request build error: {e}"))?;
        let Ok(resp) = app.oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let html = read_body_string(resp).await?;

        for panel in panel_ids() {
            let marker = format!("data-panel-id=\"{panel}\"");
            assert!(html.contains(&marker), "missing panel marker: {marker}");
        }
        assert!(html.contains("id=\"fdaiOntologyKgCanvas\""));
        assert!(html.contains("/azure-icons/kubernetes-services.svg"));
        assert!(html.contains("window.__FDAI_V4_BOOTSTRAP__"));
        assert!(!html.contains("mockup-governance.html"));
        Ok(())
    }

    #[tokio::test]
    async fn governance_all_13_api_endpoints_return_200_not_measured_when_offline(
    ) -> Result<(), String> {
        let app = build_router(offline_state());
        for endpoint in api_endpoints() {
            let req = Request::builder()
                .uri(*endpoint)
                .body(Body::empty())
                .map_err(|e| format!("request build error for {endpoint}: {e}"))?;
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(
                resp.status(),
                StatusCode::OK,
                "expected 200 OK for {endpoint}"
            );
            let body = read_body_string(resp).await?;
            let parsed: Value = serde_json::from_str(&body)
                .map_err(|e| format!("invalid JSON for {endpoint}: {e}"))?;
            assert_eq!(
                parsed.get("domain").and_then(Value::as_str),
                Some("governance"),
                "wrong domain for {endpoint}"
            );
            if endpoint.starts_with("/api/v4/governance/security/") {
                assert_eq!(
                    parsed.pointer("/data/db_measurement_status").and_then(Value::as_str),
                    Some("not-measured"),
                    "security endpoint must mark DB as not-measured when offline: {endpoint}"
                );
                continue;
            }
            assert_eq!(
                parsed.get("measurement_state").and_then(Value::as_str),
                Some("not-measured"),
                "expected not-measured when upstream offline for {endpoint}"
            );
            assert_eq!(
                parsed.get("execution_authority").and_then(Value::as_bool),
                Some(false),
                "execution_authority must be false for {endpoint}"
            );
            assert!(
                parsed.get("data").map(Value::is_null).unwrap_or(false),
                "data must be null when not-measured for {endpoint}"
            );
        }
        Ok(())
    }

    #[tokio::test]
    async fn governance_endpoints_proxy_measured_upstream_payloads() -> Result<(), String> {
        let mock_upstream = Router::new()
            .route(
                "/rules",
                get(|| async {
                    Json(json!({
                        "total": 2418,
                        "filtered_total": 52,
                        "rules": [{"id": "RULE-SRE-014"}]
                    }))
                }),
            )
            .route(
                "/rules/findings-summary",
                get(|| async { Json(json!({ "evaluated": true, "counts": { "RULE-SRE-014": 18 } })) }),
            )
            .route(
                "/ontology/instances/states",
                get(|| async { Json(json!({ "total_count": 2213, "resources": [] })) }),
            )
            .route(
                "/ontology/graph",
                get(|| async { Json(json!({ "node_count": 40, "edge_count": 68 })) }),
            )
            .route(
                "/ontology/instances",
                get(|| async { Json(json!({ "resources": [{"id": "prod-aks-02"}] })) }),
            )
            .route(
                "/inventory/graph",
                get(|| async { Json(json!({ "subscriptions": 2, "vnets": 2 })) }),
            )
            .route(
                "/blast-radius",
                get(|| async { Json(json!({ "target": "pg-orders-kr", "hop_1": 4 })) }),
            )
            .route(
                "/promotion-gates",
                get(|| async { Json(json!({ "ready": 1, "blocked": 1, "recall": 1 })) }),
            )
            .route(
                "/views/workflow-apps",
                get(|| async { Json(json!({ "items": [{"name": "draft-pg-pool-advisory"}] })) }),
            )
            .route(
                "/ingestion/cloud-knowledge",
                get(|| async { Json(json!({ "available": true, "sources": [] })) }),
            )
            .route(
                "/knowledge/github/sources",
                get(|| async { Json(json!({ "count": 14, "items": [] })) }),
            )
            .route(
                "/documents",
                get(|| async { Json(json!({ "total": 52, "items": [] })) }),
            )
            .route(
                "/trust-routing",
                get(|| async { Json(json!({ "t0_pct": 78.4, "t1_pct": 16.8, "t2_pct": 4.8 })) }),
            )
            .route(
                "/scope",
                get(|| async { Json(json!({ "monitoring_count": 5, "action_count": 2 })) }),
            );

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| format!("bind mock upstream failed: {e}"))?;
        let addr = listener
            .local_addr()
            .map_err(|e| format!("local_addr failed: {e}"))?;
        let server_handle = tokio::spawn(async move {
            let _ = axum::serve(listener, mock_upstream).await;
        });

        let state = AppState::from_repo_root(repo_root(), format!("http://{addr}"));
        let app = build_router(state);

        for endpoint in api_endpoints() {
            let req = Request::builder()
                .uri(*endpoint)
                .body(Body::empty())
                .map_err(|e| format!("request build error for {endpoint}: {e}"))?;
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::OK);
            let body = read_body_string(resp).await?;
            let parsed: Value = serde_json::from_str(&body)
                .map_err(|e| format!("invalid JSON for {endpoint}: {e}"))?;
            assert_eq!(
                parsed.get("measurement_state").and_then(Value::as_str),
                Some("measured"),
                "expected measured state for {endpoint}, got {parsed}"
            );
            if !endpoint.starts_with("/api/v4/governance/security/") {
                assert_eq!(
                    parsed.get("source").and_then(Value::as_str),
                    Some("operator-service"),
                    "expected operator-service source for {endpoint}"
                );
            }
            assert!(
                !parsed.get("data").map(Value::is_null).unwrap_or(true),
                "expected non-null data for {endpoint}"
            );
        }

        server_handle.abort();
        Ok(())
    }

    #[tokio::test]
    async fn governance_partial_summary_and_fallback_and_auth_errors() -> Result<(), String> {
        // 1. Query sanitizer blocks percent-encoded CRLF, NUL, path traversal, and oversize queries.
        let crlf_blocked = build_upstream_path(
            "/rules",
            Some("search=ok%0d%0aX-Inject:1&origin=..%2fetc&severity=high&mode=foo%00bar&source=WARA"),
            &["search", "origin", "severity", "mode", "source"],
        );
        assert_eq!(crlf_blocked, "/rules?severity=high&source=WARA");

        let huge_query = "origin=active&".repeat(300);
        assert_eq!(
            build_upstream_path("/rules", Some(&huge_query), &["origin"]),
            "/rules"
        );

        let too_many = (0..25)
            .map(|i| format!("search=v{i}"))
            .collect::<Vec<_>>()
            .join("&");
        let capped = sanitize_query_string(Some(&too_many), &["search"]);
        assert_eq!(capped.split('&').count(), MAX_QUERY_PAIRS);

        // 2. Authorization header validation rejects oversize values.
        let mut bad_headers = HeaderMap::new();
        let oversized = "Bearer ".to_string() + &"a".repeat(MAX_AUTH_HEADER_BYTES + 10);
        if let Ok(val) = axum::http::HeaderValue::from_str(&oversized) {
            bad_headers.insert(header::AUTHORIZATION, val);
        }
        assert!(extract_auth(&bad_headers).is_none());

        // 3. Mock upstream simulating partial availability, 2nd-stage fallbacks, 401 and 503.
        let mock_upstream = Router::new()
            .route("/rules", get(|| async { Json(json!({ "total": 52 })) }))
            .route(
                "/rules/findings-summary",
                get(|| async { StatusCode::SERVICE_UNAVAILABLE }),
            )
            .route(
                "/ontology/instances",
                get(|| async { StatusCode::NOT_FOUND }),
            )
            .route(
                "/ontology/instances/states",
                get(|| async { Json(json!({ "total_count": 12, "resources": [] })) }),
            )
            .route(
                "/inventory/graph",
                get(|| async { StatusCode::NOT_FOUND }),
            )
            .route("/scope", get(|| async { StatusCode::UNAUTHORIZED }))
            .route(
                "/ingestion/cloud-knowledge",
                get(|| async { StatusCode::SERVICE_UNAVAILABLE }),
            )
            .route(
                "/knowledge/github/sources",
                get(|| async { Json(json!({ "count": 14, "items": [] })) }),
            );

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| format!("bind mock upstream failed: {e}"))?;
        let addr = listener
            .local_addr()
            .map_err(|e| format!("local_addr failed: {e}"))?;
        let server_handle = tokio::spawn(async move {
            let _ = axum::serve(listener, mock_upstream).await;
        });

        let state = AppState::from_repo_root(repo_root(), format!("http://{addr}"));
        let app = build_router(state);

        // 3a. Summary returns partial (rules + instances_states ok, findings 503) with security headers.
        let req = Request::builder()
            .uri("/api/v4/governance/summary")
            .body(Body::empty())
            .map_err(|e| format!("req error: {e}"))?;
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            resp.headers()
                .get(header::CACHE_CONTROL)
                .and_then(|v| v.to_str().ok()),
            Some("no-store")
        );
        assert_eq!(
            resp.headers()
                .get(header::X_CONTENT_TYPE_OPTIONS)
                .and_then(|v| v.to_str().ok()),
            Some("nosniff")
        );
        assert_eq!(
            resp.headers()
                .get(header::VARY)
                .and_then(|v| v.to_str().ok()),
            Some("Authorization")
        );
        let summary: Value = serde_json::from_str(&read_body_string(resp).await?)
            .map_err(|e| format!("json error: {e}"))?;
        assert_eq!(
            summary.get("measurement_state").and_then(Value::as_str),
            Some("partial")
        );

        // 3b. Ontology instances falls back from /ontology/instances (404) -> /ontology/instances/states (200).
        let req_inst = Request::builder()
            .uri("/api/v4/governance/ontology/instances")
            .body(Body::empty())
            .map_err(|e| format!("req error: {e}"))?;
        let Ok(resp_inst) = app.clone().oneshot(req_inst).await;
        let inst: Value = serde_json::from_str(&read_body_string(resp_inst).await?)
            .map_err(|e| format!("json error: {e}"))?;
        assert_eq!(
            inst.get("measurement_state").and_then(Value::as_str),
            Some("measured")
        );
        assert_eq!(
            inst.get("endpoint").and_then(Value::as_str),
            Some("/ontology/instances/states")
        );

        // 3c. Scope returns not-measured with 401 auth reason.
        let req_scope = Request::builder()
            .uri("/api/v4/governance/scope")
            .body(Body::empty())
            .map_err(|e| format!("req error: {e}"))?;
        let Ok(resp_scope) = app.clone().oneshot(req_scope).await;
        let scope: Value = serde_json::from_str(&read_body_string(resp_scope).await?)
            .map_err(|e| format!("json error: {e}"))?;
        assert_eq!(
            scope.get("measurement_state").and_then(Value::as_str),
            Some("not-measured")
        );
        assert_eq!(
            scope.get("upstream_status").and_then(Value::as_u64),
            Some(401)
        );

        // 3d. Knowledge returns partial (github ok, cloud-knowledge 503).
        let req_know = Request::builder()
            .uri("/api/v4/governance/knowledge")
            .body(Body::empty())
            .map_err(|e| format!("req error: {e}"))?;
        let Ok(resp_know) = app.clone().oneshot(req_know).await;
        let know: Value = serde_json::from_str(&read_body_string(resp_know).await?)
            .map_err(|e| format!("json error: {e}"))?;
        assert_eq!(
            know.get("measurement_state").and_then(Value::as_str),
            Some("partial")
        );

        // 3e. Unregistered path returns 404.
        let req_404 = Request::builder()
            .uri("/api/v4/governance/does-not-exist")
            .body(Body::empty())
            .map_err(|e| format!("req error: {e}"))?;
        let Ok(resp_404) = app.clone().oneshot(req_404).await;
        assert_eq!(resp_404.status(), StatusCode::NOT_FOUND);

        server_handle.abort();
        Ok(())
    }

    #[tokio::test]
    async fn governance_rule_activation_enforces_mandatory_critical_high_and_toggles_medium(
    ) -> Result<(), String> {
        // 1. Offline: Critical / High deactivation MUST be blocked immediately with 400.
        let offline_app = build_router(offline_state());
        for (rule_id, sev) in [
            ("RULE-SRE-014", "critical"),
            ("RULE-SEC-041", "High"),
            ("RULE-SRE-022", "긴급"),
            ("RULE-SRE-031", "높음"),
        ] {
            let req = Request::builder()
                .method("PATCH")
                .uri(format!("/api/v4/governance/rules/{rule_id}/activation"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "enabled": false, "severity": sev }).to_string(),
                ))
                .map_err(|e| format!("req error: {e}"))?;
            let Ok(resp) = offline_app.clone().oneshot(req).await;
            assert_eq!(
                resp.status(),
                StatusCode::BAD_REQUEST,
                "expected 400 for mandatory severity {sev}"
            );
            let parsed: Value = serde_json::from_str(&read_body_string(resp).await?)
                .map_err(|e| format!("json error: {e}"))?;
            assert_eq!(
                parsed
                    .get("error")
                    .and_then(|e| e.get("code"))
                    .and_then(Value::as_str),
                Some("mandatory_severity_locked")
            );
        }

        // 2. Offline Medium toggle returns honest not-measured with persisted=false.
        let req_off = Request::builder()
            .method("PATCH")
            .uri("/api/v4/governance/rules/RULE-COST-011/activation")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({ "enabled": false, "severity": "medium" }).to_string(),
            ))
            .map_err(|e| format!("req error: {e}"))?;
        let Ok(resp_off) = offline_app.clone().oneshot(req_off).await;
        assert_eq!(resp_off.status(), StatusCode::OK);
        let off_json: Value = serde_json::from_str(&read_body_string(resp_off).await?)
            .map_err(|e| format!("json error: {e}"))?;
        assert_eq!(
            off_json.get("measurement_state").and_then(Value::as_str),
            Some("not-measured")
        );
        assert_eq!(
            off_json.get("persisted").and_then(Value::as_bool),
            Some(false)
        );

        // 3. Connected mock upstream proxies Medium toggle & enforce-mandatory cleanly.
        let mock_upstream = Router::new()
            .route(
                "/rules/{rule_id}/activation",
                patch(
                    |AxumPath(rid): AxumPath<String>, Json(b): Json<Value>| async move {
                        Json(json!({
                            "status": "applied",
                            "persisted": true,
                            "pg_persisted": true,
                            "activation": {
                                "rule_id": rid,
                                "enabled": b.get("enabled").and_then(Value::as_bool).unwrap_or(true),
                                "mandatory_active": false
                            }
                        }))
                    },
                ),
            )
            .route(
                "/rules/activation/enforce-mandatory",
                post(|| async {
                    Json(json!({
                        "status": "applied",
                        "mandatory_rule_count": 12,
                        "enforced_count": 3,
                        "pg_persisted": true
                    }))
                }),
            );

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| format!("bind failed: {e}"))?;
        let addr = listener
            .local_addr()
            .map_err(|e| format!("local_addr failed: {e}"))?;
        let server_handle = tokio::spawn(async move {
            let _ = axum::serve(listener, mock_upstream).await;
        });

        let live_app = build_router(AppState::from_repo_root(
            repo_root(),
            format!("http://{addr}"),
        ));

        let req_toggle = Request::builder()
            .method("PATCH")
            .uri("/api/v4/governance/rules/RULE-COST-011/activation")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({ "enabled": true, "severity": "medium", "mode": "Enforce" }).to_string(),
            ))
            .map_err(|e| format!("req error: {e}"))?;
        let Ok(resp_toggle) = live_app.clone().oneshot(req_toggle).await;
        assert_eq!(resp_toggle.status(), StatusCode::OK);
        let toggle_json: Value = serde_json::from_str(&read_body_string(resp_toggle).await?)
            .map_err(|e| format!("json error: {e}"))?;
        assert_eq!(
            toggle_json.get("measurement_state").and_then(Value::as_str),
            Some("measured")
        );
        assert_eq!(
            toggle_json.get("pg_persisted").and_then(Value::as_bool),
            Some(true)
        );

        let req_enforce = Request::builder()
            .method("POST")
            .uri("/api/v4/governance/rules/enforce-mandatory")
            .header(header::AUTHORIZATION, "Bearer test-operator-token")
            .body(Body::empty())
            .map_err(|e| format!("req error: {e}"))?;
        let Ok(resp_enforce) = live_app.clone().oneshot(req_enforce).await;
        assert_eq!(resp_enforce.status(), StatusCode::OK);
        let enforce_json: Value = serde_json::from_str(&read_body_string(resp_enforce).await?)
            .map_err(|e| format!("json error: {e}"))?;
        assert_eq!(
            enforce_json.get("measurement_state").and_then(Value::as_str),
            Some("measured")
        );

        server_handle.abort();
        Ok(())
    }

    #[test]
    fn governance_query_param_decoder_and_mandatory_severity_guards() {
        let params = parse_query_params(Some(
            "search=prod%2Faks%20cluster&limit=50&offset=10&bad=a%0Ab",
        ));
        assert_eq!(
            params.get("search").map(String::as_str),
            Some("prod/aks cluster")
        );
        assert_eq!(query_usize(&params, "limit"), Some(50));
        assert_eq!(query_usize(&params, "offset"), Some(10));

        // UTF-8 percent-encoded Korean search decoding ("영역 중복")
        let ko_params = parse_query_params(Some(
            "search=%EC%98%81%EC%97%AD%20%EC%A4%91%EB%B3%B5&framework=wara",
        ));
        assert_eq!(ko_params.get("search").map(String::as_str), Some("영역 중복"));
        assert_eq!(ko_params.get("framework").map(String::as_str), Some("wara"));

        for sev in ["critical", "HIGH", "sev1", "Sev2", "P0", "p1", "긴급", "높음"] {
            assert!(
                gov_repo::is_mandatory_rule_severity(sev),
                "expected mandatory severity for {sev}"
            );
        }
        for sev in ["medium", "low", "info", "보통", "낮음", ""] {
            assert!(
                !gov_repo::is_mandatory_rule_severity(sev),
                "expected non-mandatory severity for {sev}"
            );
        }
    }

    #[tokio::test]
    async fn governance_repo_update_rule_activation_blocks_mandatory_severity() {
        let db = crate::db::DbHandle::from_dsn_opt(None, false);
        let res = gov_repo::update_rule_activation(
            &db,
            "RULE-CRIT-001",
            false,
            "critical",
            "tester",
            "attempt disable",
            "idem-test-1",
        )
        .await;
        assert!(res.is_err());
        if let Err((status, body)) = res {
            assert_eq!(status, 409);
            assert_eq!(
                body.get("mandatory_active").and_then(Value::as_bool),
                Some(true)
            );
            assert_eq!(
                body.get("can_deactivate").and_then(Value::as_bool),
                Some(false)
            );
        }
    }

    #[tokio::test]
    async fn governance_frameworks_endpoint_returns_not_measured_offline_and_proxies_upstream(
    ) -> Result<(), String> {
        let offline_app = build_router(offline_state());
        let req = Request::builder()
            .uri("/api/v4/governance/frameworks?framework=mcsb&limit=50")
            .body(Body::empty())
            .map_err(|e| format!("req error: {e}"))?;
        let Ok(resp) = offline_app.oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let parsed: Value = serde_json::from_str(&read_body_string(resp).await?)
            .map_err(|e| format!("json error: {e}"))?;
        assert_eq!(
            parsed.get("measurement_state").and_then(Value::as_str),
            Some("not-measured")
        );
        assert!(parsed.get("data").map(Value::is_null).unwrap_or(false));

        let mock_upstream = Router::new().route(
            "/frameworks",
            get(|| async {
                Json(json!({
                    "counts": { "mcsb": 86, "caf": 15, "wara": 456, "waf": 59, "msrc": 0 },
                    "controls": [{ "control_id": "AM-1", "title": "Track asset inventory" }]
                }))
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| format!("bind failed: {e}"))?;
        let addr = listener
            .local_addr()
            .map_err(|e| format!("local_addr failed: {e}"))?;
        let server_handle = tokio::spawn(async move {
            let _ = axum::serve(listener, mock_upstream).await;
        });

        let mut st = AppState::from_repo_root(repo_root(), format!("http://{addr}"));
        st.db = crate::db::DbHandle::from_dsn_opt(None, false);
        let live_app = build_router(st);
        let req_live = Request::builder()
            .uri("/api/v4/governance/frameworks?framework=mcsb")
            .body(Body::empty())
            .map_err(|e| format!("req error: {e}"))?;
        let Ok(resp_live) = live_app.oneshot(req_live).await;
        assert_eq!(resp_live.status(), StatusCode::OK);
        let live_json: Value = serde_json::from_str(&read_body_string(resp_live).await?)
            .map_err(|e| format!("json error: {e}"))?;
        assert_eq!(
            live_json.get("measurement_state").and_then(Value::as_str),
            Some("measured")
        );
        assert_eq!(
            live_json
                .get("data")
                .and_then(|d| d.get("counts"))
                .and_then(|c| c.get("mcsb"))
                .and_then(Value::as_u64),
            Some(86)
        );

        server_handle.abort();
        Ok(())
    }

    #[tokio::test]
    async fn governance_ontology_instances_states_and_display_name_normalization() -> Result<(), String>
    {
        // 1. Offline states endpoint returns 200 not-measured (never 404).
        let offline_app = build_router(offline_state());
        let req = Request::builder()
            .uri("/api/v4/governance/ontology/instances/states")
            .body(Body::empty())
            .map_err(|e| format!("req error: {e}"))?;
        let Ok(resp) = offline_app.oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let parsed: Value = serde_json::from_str(&read_body_string(resp).await?)
            .map_err(|e| format!("json error: {e}"))?;
        assert_eq!(
            parsed.get("measurement_state").and_then(Value::as_str),
            Some("not-measured")
        );

        // 2. Nameless ontology_resource display_name normalization eliminates raw hash IDs.
        let bv = gov_repo::resolve_ontology_display_name(
            "benchmark-validation:0122ce51c2f286fd234c4224713c0a56",
            "BenchmarkValidation",
            &json!({ "benchmark_id": "sregym", "mechanism_id": "kubernetes_quota_revert_authority" }),
        );
        assert_eq!(bv, "sregym · kubernetes quota revert authority");

        let prop = gov_repo::resolve_ontology_display_name(
            "property.cache.zones",
            "Property",
            &json!({ "semantic_id": "resilience.availability.zones" }),
        );
        assert_eq!(prop, "cache.zones (resilience.availability.zones)");

        let rt = gov_repo::resolve_ontology_display_name(
            "action-group",
            "ResourceType",
            &json!({ "provider_type": "Microsoft.Insights/actionGroups" }),
        );
        assert_eq!(rt, "action group");

        let rc = gov_repo::resolve_ontology_display_name(
            "review-cf98713f993541d8a5e4db1b948761a9",
            "ReviewCase",
            &json!({ "status": "open" }),
        );
        assert_eq!(rc, "검토 케이스 · cf98713f (open)");
        assert_eq!(gov_repo::ontology_type_label_ko("BenchmarkValidation"), "벤치마크 검증");
        assert_eq!(gov_repo::ontology_type_label_ko("Resource"), "클라우드 리소스");
        Ok(())
    }

    #[tokio::test]
    async fn governance_architecture_forwards_scope_and_returns_dynamic_graph_schema(
    ) -> Result<(), String> {
        let mock_upstream = Router::new().route(
            "/inventory/graph",
            get(|RawQuery(q): RawQuery| async move {
                Json(json!({
                    "active_scope": q.unwrap_or_default(),
                    "views": [{ "id": "all", "label": "전체 실측 스코프", "count": 808 }],
                    "containers": [{ "id": "rg:demo", "kind": "resource_group", "name": "demo", "subtitle": "westus3", "parent_id": null, "resource_count": 2 }],
                    "nodes": [
                        { "id": "n1", "name": "vnet-1", "display_name": "vnet-1", "resource_type": "network.vnet", "container_id": "rg:demo", "status": "observed" },
                        { "id": "n2", "name": "pe-1", "display_name": "pe-1", "resource_type": "network.private-endpoint", "container_id": "rg:demo", "status": "observed" }
                    ],
                    "edges": [
                        { "id": "e1", "source": "n2", "target": "n1", "link_type": "attached_to", "category": "pe" }
                    ],
                    "summary": {
                        "vnet_count": 1,
                        "subnet_count": 0,
                        "private_endpoint_count": 1,
                        "nsg_count": 0,
                        "firewall_count": 0,
                        "peering_count": 0,
                        "route_count": 0,
                        "total_resources": 2,
                        "total_links": 1
                    }
                }))
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| format!("bind failed: {e}"))?;
        let addr = listener
            .local_addr()
            .map_err(|e| format!("local_addr failed: {e}"))?;
        let server_handle = tokio::spawn(async move {
            let _ = axum::serve(listener, mock_upstream).await;
        });

        let mut st = AppState::from_repo_root(repo_root(), format!("http://{addr}"));
        st.db = crate::db::DbHandle::from_dsn_opt(None, false);
        let app = build_router(st);

        let req = Request::builder()
            .uri("/api/v4/governance/architecture?scope=rg:demo")
            .body(Body::empty())
            .map_err(|e| format!("req error: {e}"))?;
        let Ok(resp) = app.oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let parsed: Value = serde_json::from_str(&read_body_string(resp).await?)
            .map_err(|e| format!("json error: {e}"))?;
        assert_eq!(
            parsed.get("measurement_state").and_then(Value::as_str),
            Some("measured")
        );
        let data = parsed.get("data").ok_or("missing data")?;
        assert!(data.get("views").and_then(Value::as_array).is_some());
        assert!(data.get("containers").and_then(Value::as_array).is_some());
        assert_eq!(
            data.get("nodes").and_then(Value::as_array).map(Vec::len),
            Some(2)
        );
        assert_eq!(
            data.get("edges").and_then(Value::as_array).map(Vec::len),
            Some(1)
        );
        assert_eq!(
            data.get("summary")
                .and_then(|s| s.get("private_endpoint_count"))
                .and_then(Value::as_u64),
            Some(1)
        );
        server_handle.abort();
        Ok(())
    }

    #[test]
    fn governance_producer_humanizes_uuids_and_resource_types() {
        assert!(gov_repo::is_uuid_like(
            "4c5696bc-c315-164d-f627-ce5ed0aad5a0"
        ));
        assert!(!gov_repo::is_uuid_like("rg-fdai-dev-wus3"));

        let rbac_props = json!({
            "name": "4c5696bc-c315-164d-f627-ce5ed0aad5a0",
            "resource_type": "authorization.role-assignment"
        });
        let rbac_name = gov_repo::resolve_ontology_display_name(
            "scope-demo/resource-group/rg-demo/providers/microsoft.authorization/roleassignments/4c5696bc-c315-164d-f627-ce5ed0aad5a0",
            "Resource",
            &rbac_props,
        );
        assert!(
            rbac_name.contains("RBAC 역할 할당") && !rbac_name.contains("ce5ed0aad5a0"),
            "bare UUID must be humanized: got {rbac_name}"
        );

        let rg_type_props = json!({ "provider_type": "Microsoft.Resources/resourceGroups" });
        let rg_type_name =
            gov_repo::resolve_ontology_display_name("resource-group", "ResourceType", &rg_type_props);
        assert_eq!(rg_type_name, "리소스 그룹");

        assert_eq!(
            gov_repo::resource_type_label_ko("authorization.role-assignment"),
            "RBAC 역할 할당"
        );
        assert_eq!(
            gov_repo::resource_type_label_ko("anomaly-alert-rule"),
            "이상 탐지 알림 규칙"
        );
        assert_eq!(
            gov_repo::resource_type_label_ko("api-gateway"),
            "API 게이트웨이"
        );
        assert_eq!(
            gov_repo::resource_type_label_ko("compute.vm-scale-set"),
            "가상 머신 확장 집합 (VMSS)"
        );
        assert_eq!(
            gov_repo::humanize_trust_domain_ko("interface"),
            "네트워크 인터페이스 (NIC)"
        );
        assert_eq!(
            gov_repo::collection_label_ko("sre-runbooks"),
            "SRE 운영 런북"
        );
        assert_eq!(
            gov_repo::collection_label_ko("arch-guides"),
            "아키텍처 기준서"
        );
        assert_eq!(
            gov_repo::humanize_governance_doc_title_ko(
                "Require zone-redundant cache",
                "cache.zone-redundant",
                "cache"
            ),
            "캐시 서비스 (Redis) 가용 영역 중복 구성 필수"
        );
    }

    #[tokio::test]
    async fn governance_knowledge_provider_routes_validate_and_fail_closed_offline(
    ) -> Result<(), String> {
        let app = build_router(offline_state());
        for provider in ["github", "gitlab", "azure-devops"] {
            let req = Request::builder()
                .uri(format!("/api/v4/governance/knowledge/{provider}"))
                .body(Body::empty())
                .map_err(|e| format!("req build error: {e}"))?;
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(resp.status(), StatusCode::OK);
            let parsed: Value = serde_json::from_str(&read_body_string(resp).await?)
                .map_err(|e| format!("json error: {e}"))?;
            assert_eq!(
                parsed.get("measurement_state").and_then(Value::as_str),
                Some("not-measured")
            );
        }

        let bad_req = Request::builder()
            .uri("/api/v4/governance/knowledge/unsupported-provider")
            .body(Body::empty())
            .map_err(|e| format!("bad req build error: {e}"))?;
        let Ok(bad_resp) = app.oneshot(bad_req).await;
        assert_eq!(bad_resp.status(), StatusCode::BAD_REQUEST);
        Ok(())
    }

    #[tokio::test]
    async fn governance_template_enforces_humanized_title_zero_dead_links_and_deeplink_hooks(
    ) -> Result<(), String> {
        let app = build_router(offline_state());
        let req = Request::builder()
            .uri("/governance")
            .body(Body::empty())
            .map_err(|e| format!("req build error: {e}"))?;
        let Ok(resp) = app.oneshot(req).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let html = read_body_string(resp).await?;

        assert!(html.contains("<title>FDAI 운영 콘솔 · 거버넌스</title>"));
        assert!(!html.contains("href=\"#\""));
        assert!(!html.contains("Shared Design System"));
        assert!(!html.contains("소속 리소스 그룹"));
        assert!(html.contains("window.fdaiV4Humanize"));
        assert!(html.contains("window.fdaiV4Selection"));
        assert!(html.contains("window.fdaiV4Shimmer"));
        assert!(html.contains("data-resource-id"));
        assert!(html.contains("node-hit-area"));
        // Round 2 UI/UX & XSS-hardening invariants
        assert!(!html.contains("renderLineageStageSvg"), "dead renderLineageStageSvg must be removed");
        assert!(!html.contains("\"font-size\": \"11.5\""), "sub-12px SVG font-size must be 0");
        assert!(!html.contains("font-size: 11.5px"), "sub-12px CSS font-size must be 0");
        assert!(!html.contains(".innerHTML ="), "dynamic innerHTML assignments must be 0");
        assert!(html.contains("cs-connector-empty"), "external connectors must use shared .cs-connector-empty");
        assert!(html.contains("data-float-scrim=\"none\""), "graph panels must enable non-blocking floating inspector");
        assert!(html.contains("cs-status-inline"), "tables must use low-noise .cs-status-inline");
        assert!(html.contains("cs-active-filters"), "filtered tables must provide .cs-active-filters bar");
        assert!(html.contains("data-sortable"), "key tables must enable click-to-sort");
        // Wave 1 (R001-R010) anti-overlap, tooltip, typography & alignment invariants
        assert!(html.contains("data-onto-hide-tree"), "ontology schema/semantic tabs must collapse left tree track cleanly");
        assert!(html.contains("details.lin-acc-group:not([open]) > .lin-acc-body"), "closed lineage accordions must hide body cleanly");
        assert!(html.contains("placedEdgeBoxes"), "architecture SVG must guard edge labels against overlaps");
        assert!(html.contains("resolveLabelY"), "ontology 3-zone SVG must separate edge labels vertically");
        assert!(html.contains("VNet 피어링"), "peered_with links must be humanized to Korean");
        assert!(html.contains("font-variant-numeric: tabular-nums"), "numeric cells must enforce tabular-nums");
        assert!(html.contains("word-break: keep-all"), "Korean headings/descriptions must use word-break: keep-all");
        // Wave 2 (R011-R020) cognitive load diet, grouped filters, flattening & 3-second verdict invariants
        assert!(html.contains("gov-filter-popover"), "secondary graph/workflow filters must be grouped in popovers");
        assert!(html.contains("govPromoVerdictBar"), "promotion-gates must provide a 3-second verdict strip");
        assert!(html.contains("govFwPager"), "framework controls matrix must paginate large lists");
        assert!(html.contains("scopeTablePager"), "scope table must paginate large resource group lists");
        assert!(html.contains("RULES_PAGE_SIZE = 20"), "rules default page size must stay concise at 20");
        assert!(html.contains("cs-disclosure cs-subpanel"), "rules rail glossary must be flattened into collapsible subpanel");
        // Wave 3 (R021-R030) P0 popover overlap fix & human-centered Korean terminology invariants
        assert!(html.contains("details.gov-filter-popover:not([open]) > .gov-filter-popover-menu"), "closed filter popovers must hide menu cleanly to prevent overlap");
        assert!(html.contains("권한 실행 역량"), "AuthorizationCapability must be humanized to Korean");
        assert!(html.contains("아키텍처 제약 조건"), "ArchitectureConstraint must be humanized to Korean");
        assert!(html.contains("관측 허용 (읽기)"), "scope monitoring column must use plain Korean");
        assert!(html.contains("조치 허용 (변경)"), "scope action column must use plain Korean");
        assert!(html.contains("function hShortSub"), "long subscription/UUID IDs must use hShortSub formatter");
        assert!(html.contains("지식 검색 원칙"), "Retrieval Contract must be humanized to Korean");
        // Wave 4 (R031-R040) performance: debounce, AbortController, delegation, lazy ontology tabs, passive/rAF, hidden pause
        assert!(html.contains("function govDebounce"), "search inputs must share unified 220ms govDebounce");
        assert!(html.contains("function govFetchAbortable"), "panel & explore fetches must cancel superseded requests via AbortController");
        assert!(html.contains("function bindDelegatedTableRowClicks"), "table rows must use delegated event listeners");
        assert!(html.contains("async function ensureOntologyTabHydrated"), "inactive ontology tabs must hydrate lazily");
        assert!(html.contains("lastOnto3ZoneSig"), "ontology 3-zone SVG must cache render signature");
        assert!(html.contains("lastOntoKgSig"), "ontology KG SVG must cache render signature");
        assert!(html.contains("document.hidden"), "SSE pulse & WebGL render must pause in background tabs");
        assert!(html.contains("passive: true"), "non-zoom canvas pointer listeners must be passive");
        // Wave 5 (R041-R050) interaction completeness: CSV export, copy feedback, undo, 2-step recall, keyboard nav, seq guards
        assert!(html.contains("data-gov-export-table"), "key governance tables must provide CSV export buttons");
        assert!(html.contains("inFlightRuleToggles"), "rule toggle must guard against concurrent double clicks");
        assert!(html.contains("promoRecallArmKey"), "promotion recall must require 2-step safety confirmation");
        assert!(html.contains("ontoExploreSeq"), "ontology explore must guard against async race conditions");
        assert!(html.contains("govPanelProbeSeq"), "panel probe must guard against async race conditions");
        assert!(html.contains("wireWave5GovernanceInteractions"), "Wave 5 keyboard/CSV/copy/popover controller must be present");
        // Wave 6 (R051-R060) inspector safety, 5-block links, deep-link copy, chat context, sub sync, sticky & popstate
        assert!(html.contains("function setGovInspectorContentSafe"), "safe inline inspector wrapper must delegate to fdaiSetInlineInspectorContent");
        assert!(html.contains("function syncGovernanceChatContext"), "AI chat buttons must receive selected governance item context");
        assert!(html.contains("data-gov-copy-deeplink"), "inspectors must provide 1-click deep-link copy buttons");
        assert!(html.contains("wireWave6GovernanceJourneys"), "Wave 6 cross-journey & focus return controller must be wired");
        assert!(html.contains("position: sticky"), "2-column split inspectors must track scroll cleanly");
        // Wave 7 (R061-R070) visualization polish: unmeasured tracks, KG arrows/dimming, empty-zone cards, 3-way sync, preserveAspectRatio
        assert!(html.contains("cs-track-unmeasured"), "0-event ratio/progress bars must use .cs-track-unmeasured");
        assert!(html.contains("kg-arr-live"), "knowledge graph highlighted edges must render directional arrowheads");
        assert!(html.contains("onto-empty-zone"), "0-link ontology zones must render calm rounded placeholder cards");
        assert!(html.contains("preserveAspectRatio"), "key SVG canvases must preserve crisp aspect ratio");
        assert!(html.contains("data-wf-stage"), "workflow DAG nodes must synchronize 3-way with left tree & inspector");
        // Wave 8 (R071-R080) empty states, unmeasured honesty, aria-busy loading, error/stale recovery & Live/Sample volatile reset
        assert!(html.contains("gov-inline-notice"), "API errors/degraded/stale states must render calm inline recovery banner");
        assert!(html.contains("function mkFilterEmptyTd"), "0-match filtered tables must provide 1-click filter reset CTA");
        assert!(html.contains("function resetGovernanceVolatileState"), "Live/Sample transitions must wipe 5-tab caches & center stacks");
        assert!(html.contains("function checkGovSnapshotFreshness"), "stale snapshots must warn with manual refresh CTA");
        assert!(html.contains("data-gov-retry-panel"), "disconnected connectors must offer 1-click re-check CTA");
        // Wave 9 (R081-R090) responsive 1440/1280/993, dark theme token sync, WCAG focus/aria, reduced motion & print
        assert!(html.contains(":root[data-theme=\"dark\"]"), "governance template must style dark theme tokens explicitly");
        assert!(html.contains("function getGovCanvasThemePalette"), "canvas cards must read live CSS tokens for light/dark sync");
        assert!(html.contains("function govPrefersReducedMotion"), "WebGL/canvas animations must respect reduced motion");
        assert!(html.contains("@media (prefers-reduced-motion: reduce)"), "CSS must honor prefers-reduced-motion");
        assert!(html.contains("@media print"), "governance report views must provide clean print styles");
        // Wave 10 (R091-R100) zero-defect lock: XSS sinks, broken links, authority boundary, SSE watchdog & reduced-motion shimmer
        assert!(!html.contains(".outerHTML ="), "governance template must never assign outerHTML");
        assert!(!html.contains("insertAdjacentHTML("), "governance template must never invoke insertAdjacentHTML");
        assert!(!html.contains("document.write("), "governance template must never invoke document.write");
        assert!(!html.contains("href=\"javascript:"), "governance template must never emit javascript: hrefs");
        assert!(!html.contains("href=\"#\""), "governance template must never leave broken href=\"#\" placeholders");
        assert!(!html.contains("console.log("), "governance template must not ship debug console.log calls");
        assert!(html.contains("실행 권한을 부여하지 않습니다"), "ontology meaning-only authority boundary notice must stay intact");
        assert!(html.contains("mandatory_active"), "Critical/High mandatory rule lock must stay intact");
        assert!(html.contains("function startGovSseWatchdog"), "SSE delay watchdog must be wired for honest sync staleness");
        assert!(html.contains("govPulseReceivedAt"), "SSE pulse receipt timestamp must track staleness cleanly");
        assert!(html.contains("getLineageStableCardSet"), "lineage cards must use pan-invariant world-space stable layout across L1/L2/L3");
        assert!(html.contains("linCardDims"), "lineage L1/L2/L3 nodes must share unified ontology card geometry");
        assert!(html.contains("function isGovEnglishLocale"), "governance frameworks must respect ko/en user locale preference");
        assert!(html.contains("rationale_ko"), "governance frameworks must consume Korean rationale_ko in Korean locale");
        assert!(html.contains("purpose_ko"), "security analysis components must consume Korean purpose_ko in Korean locale");
        Ok(())
    }

    #[tokio::test]
    async fn governance_security_cves_and_unknown_vulns_expose_msrc_catalog_and_10_lenses(
    ) -> Result<(), String> {
        let msrc = gov_repo::load_msrc_csaf_catalog_cached();
        assert!(
            msrc.cves.len() >= 9000,
            "expected >=9000 MSRC CSAF CVEs, got {}",
            msrc.cves.len()
        );
        assert!(msrc.exploited_count >= 100);
        assert!(msrc.publicly_disclosed_count >= 150);
        assert!(msrc.product_mapping_count >= 1800);

        let cs = gov_repo::load_code_security_governance_cached();
        assert_eq!(cs.lenses.len(), 10, "expected 10 off-path LLM lenses");
        assert!(cs.lenses.iter().any(|l| l.id == "memory-safety"));
        assert!(cs.lenses.iter().any(|l| l.id == "missing-authorization"));
        assert!(cs.lens_quorum >= 2);
        assert!(cs.analysis_components.len() >= 6);
        assert!(cs.policy_docs.len() >= 4);

        let app = build_router(offline_state());

        let req_cves = Request::builder()
            .uri("/api/v4/governance/security/cves?exploit=exploited&limit=15")
            .body(Body::empty())
            .map_err(|e| format!("req build error: {e}"))?;
        let Ok(resp_cves) = app.clone().oneshot(req_cves).await;
        assert_eq!(resp_cves.status(), StatusCode::OK);
        let parsed_cves: Value = serde_json::from_str(&read_body_string(resp_cves).await?)
            .map_err(|e| format!("json error: {e}"))?;
        assert_eq!(
            parsed_cves.get("measurement_state").and_then(Value::as_str),
            Some("measured")
        );
        let cve_arr = parsed_cves
            .pointer("/data/cves")
            .and_then(Value::as_array)
            .ok_or_else(|| "missing cves array".to_string())?;
        assert!(!cve_arr.is_empty() && cve_arr.len() <= 15);
        assert!(cve_arr
            .iter()
            .all(|c| c.get("exploit_status").and_then(Value::as_str) == Some("exploited")));
        assert!(cve_arr.iter().all(|c| {
            let t = c.get("title_ko").and_then(Value::as_str).unwrap_or("").trim();
            !t.is_empty() && !t.to_ascii_uppercase().starts_with("CVE-")
        }));

        let req_unk = Request::builder()
            .uri("/api/v4/governance/security/unknown-vulns")
            .body(Body::empty())
            .map_err(|e| format!("req build error: {e}"))?;
        let Ok(resp_unk) = app.clone().oneshot(req_unk).await;
        assert_eq!(resp_unk.status(), StatusCode::OK);
        let parsed_unk: Value = serde_json::from_str(&read_body_string(resp_unk).await?)
            .map_err(|e| format!("json error: {e}"))?;
        assert_eq!(
            parsed_unk
                .pointer("/data/constitutional_invariant/non_mixing_enforced")
                .and_then(Value::as_bool),
            Some(true)
        );
        assert_eq!(
            parsed_unk
                .pointer("/data/summary/lens_count")
                .and_then(Value::as_u64),
            Some(10)
        );

        let req_pos = Request::builder()
            .uri("/api/v4/governance/security/posture")
            .body(Body::empty())
            .map_err(|e| format!("req build error: {e}"))?;
        let Ok(resp_pos) = app.oneshot(req_pos).await;
        assert_eq!(resp_pos.status(), StatusCode::OK);
        let parsed_pos: Value = serde_json::from_str(&read_body_string(resp_pos).await?)
            .map_err(|e| format!("json error: {e}"))?;
        assert!(
            parsed_pos
                .pointer("/data/security_assurance/total_cves")
                .and_then(Value::as_u64)
                .unwrap_or(0)
                >= 9000
        );
        Ok(())
    }

    #[tokio::test]
    async fn governance_security_redteam_blocks_malicious_queries_and_reports_offline_db_honestly(
    ) -> Result<(), String> {
        let app = build_router(offline_state());

        // 1. Block CRLF / path traversal / oversized query strings
        for bad_uri in [
            "/api/v4/governance/security/cves?search=abc%0d%0aX-Injected:1",
            "/api/v4/governance/security/cves?search=../../etc/passwd",
            "/api/v4/governance/security/cves?severity=../../etc",
            "/api/v4/governance/security/cves?exploit=drop_table",
            "/api/v4/governance/security/cves?priority=P99",
            "/api/v4/governance/security/cves?limit=999999",
            "/api/v4/governance/security/cves?runtime_only=maybe",
        ] {
            let req = Request::builder()
                .uri(bad_uri)
                .body(Body::empty())
                .map_err(|e| format!("bad uri req error: {e}"))?;
            let Ok(resp) = app.clone().oneshot(req).await;
            assert_eq!(
                resp.status(),
                StatusCode::BAD_REQUEST,
                "expected 400 BAD_REQUEST for malicious URI: {bad_uri}"
            );
            assert!(
                matches!(
                    resp.headers()
                        .get(header::REFERRER_POLICY)
                        .and_then(|v| v.to_str().ok()),
                    Some("no-referrer" | "strict-origin-when-cross-origin")
                ),
                "expected strict Referrer-Policy header for {bad_uri}"
            );
        }

        // 2. Block oversized Authorization header
        let huge_auth = format!("Bearer {}", "A".repeat(MAX_AUTH_HEADER_BYTES + 16));
        let req_auth = Request::builder()
            .uri("/api/v4/governance/security/posture")
            .header(header::AUTHORIZATION, huge_auth)
            .body(Body::empty())
            .map_err(|e| format!("auth req error: {e}"))?;
        let Ok(resp_auth) = app.clone().oneshot(req_auth).await;
        assert_eq!(resp_auth.status(), StatusCode::BAD_REQUEST);

        // 3. Offline DB must NEVER fabricate 0 for runtime metrics (not-measured != 0)
        let req_unk = Request::builder()
            .uri("/api/v4/governance/security/unknown-vulns")
            .body(Body::empty())
            .map_err(|e| format!("unk req error: {e}"))?;
        let Ok(resp_unk) = app.clone().oneshot(req_unk).await;
        assert_eq!(resp_unk.status(), StatusCode::OK);
        let unk_json: Value = serde_json::from_str(&read_body_string(resp_unk).await?)
            .map_err(|e| format!("json error: {e}"))?;
        assert_eq!(
            unk_json
                .pointer("/data/db_measurement_status")
                .and_then(Value::as_str),
            Some("not-measured")
        );
        assert!(
            unk_json
                .pointer("/data/confidence_ladder/confirmed_or_scanner_total")
                .map(Value::is_null)
                .unwrap_or(false),
            "offline DB must report null instead of fabricating 0"
        );

        let req_pos = Request::builder()
            .uri("/api/v4/governance/security/posture")
            .body(Body::empty())
            .map_err(|e| format!("pos req error: {e}"))?;
        let Ok(resp_pos) = app.clone().oneshot(req_pos).await;
        let pos_json: Value = serde_json::from_str(&read_body_string(resp_pos).await?)
            .map_err(|e| format!("json error: {e}"))?;
        assert_eq!(
            pos_json
                .pointer("/data/db_measurement_status")
                .and_then(Value::as_str),
            Some("not-measured")
        );
        assert!(pos_json
            .pointer("/data/security_rules/security_rules_total")
            .map(Value::is_null)
            .unwrap_or(false));

        // 4. Lineage Graph API validates mode enum (400) and fails closed offline (not-measured)
        let bad_lin = Request::builder()
            .uri("/api/v4/governance/ontology/lineage/graph?mode=invalid")
            .body(Body::empty())
            .map_err(|e| format!("bad lin req: {e}"))?;
        let Ok(resp_bad_lin) = app.clone().oneshot(bad_lin).await;
        assert_eq!(resp_bad_lin.status(), StatusCode::BAD_REQUEST);

        let off_lin = Request::builder()
            .uri("/api/v4/governance/ontology/lineage/graph?mode=full")
            .body(Body::empty())
            .map_err(|e| format!("off lin req: {e}"))?;
        let Ok(resp_off_lin) = app.oneshot(off_lin).await;
        assert_eq!(resp_off_lin.status(), StatusCode::OK);
        let lin_json: Value = serde_json::from_str(&read_body_string(resp_off_lin).await?)
            .map_err(|e| format!("json error: {e}"))?;
        assert_eq!(
            lin_json.get("measurement_state").and_then(Value::as_str),
            Some("not-measured")
        );
        Ok(())
    }

    #[tokio::test]
    async fn subscription_security_35_operational_rules_integrate_with_governance_workbench_and_locked_floor(
    ) -> Result<(), String> {
        let rules = gov_repo::load_subscription_security_operational_rules();
        assert_eq!(rules.len(), 35, "expected 35 subscription security operational rules");

        let repo_root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .ok_or_else(|| String::from("missing repo root"))?
            .to_path_buf();
        let rule_set_yaml = std::fs::read_to_string(
            repo_root.join("rule-catalog/rule-sets/subscription-security-ironclad.yaml"),
        )
        .map_err(|e| e.to_string())?;
        for r in rules {
            assert!(
                rule_set_yaml.contains(&format!("rule_id: {}", r.id)),
                "rule {} missing from subscription-security-ironclad.yaml",
                r.id
            );
            let act_path = repo_root.join(format!("rule-catalog/action-types/{}.yaml", r.remediates));
            assert!(
                act_path.is_file(),
                "action type `{}` for rule `{}` not found",
                r.remediates,
                r.id
            );
        }

        // Verify detail lookup, filtered query, and non-overridable locked floor even with spoofed severity="low"
        let db = crate::db::DbHandle::from_dsn_opt(None, false);
        let detail = gov_repo::fetch_rule_detail(&db, "sub-shield.ap-13").await;
        assert_eq!(
            detail.pointer("/rule/locked_mandatory"),
            Some(&Value::Bool(true))
        );
        assert_eq!(
            detail.pointer("/rule/exemption_allowed"),
            Some(&Value::Bool(false))
        );
        assert_eq!(
            detail.pointer("/rule/can_deactivate"),
            Some(&Value::Bool(false))
        );

        let filtered = gov_repo::fetch_rules_filtered(
            &db,
            Some("mandatory"),
            None,
            None,
            Some("security"),
            None,
            Some("subscription-shield"),
            Some(50),
            Some(0),
        )
        .await;
        assert_eq!(
            filtered.get("filtered_total").and_then(Value::as_u64),
            Some(35)
        );
        assert_eq!(
            filtered
                .get("rules")
                .and_then(Value::as_array)
                .map(Vec::len),
            Some(35)
        );

        let deny = gov_repo::update_rule_activation(
            &db,
            "sub-shield.ap-13",
            false,
            "low",
            "spoofed-actor",
            "attempt bypass",
            "idem-lock-test-1",
        )
        .await;
        let Err((status, body)) = deny else {
            return Err(String::from("expected 409 rejection for locked_mandatory rule"));
        };
        assert_eq!(status, 409);
        assert_eq!(
            body.get("code").and_then(Value::as_str),
            Some("locked_constitutional_floor")
        );

        let posture = gov_repo::fetch_security_governance_posture(&db).await;
        assert_eq!(
            posture
                .pointer("/security_rules/subscription_shield_rules/total")
                .and_then(Value::as_u64),
            Some(35)
        );
        Ok(())
    }

    #[tokio::test]
    async fn governance_closed_loop_all_5_stages_and_5way_parity_gate() -> Result<(), String> {
        let repo_root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .ok_or_else(|| String::from("missing repo root"))?
            .to_path_buf();

        // Stage 1 [P0 UI]: Verify governance.html exposes subscription-shield rail + locked_constitutional_floor filter
        assert!(
            TEMPLATE.contains("data-rule-rail=\"rules-subscription-shield\""),
            "governance.html missing subscription-shield rail button"
        );
        assert!(
            TEMPLATE.contains("value=\"locked_constitutional_floor\""),
            "governance.html missing locked_constitutional_floor filter option"
        );

        // Stage 2 [P0 Live Outcomes]: Mock operator-service rule-outcomes projection flows into rule detail
        let mock_upstream = Router::new()
            .route(
                "/api/v1/operator/security/subscription-shield/rule-outcomes",
                get(|| async {
                    Json(json!({
                        "measurement_status": "measured",
                        "evaluated": true,
                        "total_evaluated_resources": 42,
                        "stale_evidence_abstained": false,
                        "observed_at_ms": 1_760_000_000_000_i64,
                        "outcomes_by_signature": {
                            "AP-01": {
                                "evaluated": true,
                                "violated": 3,
                                "compliant": 39,
                                "abstained": 0,
                                "total_evaluated": 42,
                                "sample_violated_resources": ["aks-prod-01"],
                                "observed_at_ms": 1_760_000_000_000_i64
                            }
                        }
                    }))
                }),
            )
            .route(
                "/api/v1/security/subscription-shield/exemptions/sync",
                post(|| async {
                    Json(json!({
                        "status": "synced",
                        "active_exemptions_for_scope": 1
                    }))
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| format!("bind failed: {e}"))?;
        let addr = listener
            .local_addr()
            .map_err(|e| format!("local_addr failed: {e}"))?;
        tokio::spawn(async move {
            let _ = axum::serve(listener, mock_upstream).await;
        });

        let app = router().with_state(AppState::from_repo_root(
            repo_root.clone(),
            format!("http://{addr}"),
        ));

        // Live rule detail reflects real violated=3, evaluated=true
        let req_live_detail = Request::builder()
            .uri("/api/v4/governance/rules/sub-shield.ap-01")
            .body(Body::empty())
            .map_err(|e| format!("req err: {e}"))?;
        let Ok(resp_live) = app.clone().oneshot(req_live_detail).await;
        assert_eq!(resp_live.status(), StatusCode::OK);
        let live_json: Value = serde_json::from_str(&read_body_string(resp_live).await?)
            .map_err(|e| format!("json err: {e}"))?;
        assert_eq!(
            live_json.pointer("/data/rule/baseline_outcomes/evaluated"),
            Some(&Value::Bool(true))
        );
        assert_eq!(
            live_json.pointer("/data/rule/baseline_outcomes/violated").and_then(Value::as_u64),
            Some(3)
        );
        assert_eq!(
            live_json.pointer("/data/rule/findings_24h").and_then(Value::as_u64),
            Some(3)
        );

        // Offline rule detail honestly returns evaluated=false & findings_24h=null (never fabricates 0)
        let db_off = crate::db::DbHandle::from_dsn_opt(None, false);
        let off_detail = gov_repo::fetch_rule_detail(&db_off, "sub-shield.ap-01").await;
        assert_eq!(
            off_detail.pointer("/rule/baseline_outcomes/evaluated"),
            Some(&Value::Bool(false))
        );
        assert_eq!(off_detail.pointer("/rule/findings_24h"), Some(&Value::Null));

        // Stage 3 [P1 Exemptions + 409 Lock + Red-Team Auth/Wildcard/Revoke Hardening]:
        let now_real_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
        let valid_future_expiry = now_real_ms.saturating_add(7 * 24 * 60 * 60 * 1000);

        // 3.0 GOV-RT-01: Unauthenticated POST MUST return 401 unauthorized_mutation_caller
        let req_ex_unauth = Request::builder()
            .method("POST")
            .uri("/api/v4/governance/exemptions")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({
                    "exemption_id": "ex-unauth",
                    "rule_id": "sub-shield.ap-04",
                    "subscription_id": "sub-prod-01",
                    "target_node_id": "aks-prod-01",
                    "expires_at_ms": valid_future_expiry,
                    "approved_by": "var-owner@corp",
                    "rationale": "Unauthenticated attempt"
                })
                .to_string(),
            ))
            .map_err(|e| format!("req err: {e}"))?;
        let Ok(resp_unauth) = app.clone().oneshot(req_ex_unauth).await;
        assert_eq!(resp_unauth.status(), StatusCode::UNAUTHORIZED);

        // 3a. Locked mandatory rule (`sub-shield.ap-13`) MUST return HTTP 409 locked_constitutional_floor
        let req_ex_locked = Request::builder()
            .method("POST")
            .uri("/api/v4/governance/exemptions")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::AUTHORIZATION, "Bearer test-op-jwt")
            .header("x-fdai-actor", "ops-requester@corp")
            .body(Body::from(
                json!({
                    "exemption_id": "ex-locked-attempt",
                    "rule_id": "sub-shield.ap-13",
                    "subscription_id": "sub-prod-01",
                    "target_node_id": "kv-canary",
                    "expires_at_ms": valid_future_expiry,
                    "approved_by": "var-owner@corp",
                    "rationale": "Attempting to exempt constitutional floor canary"
                })
                .to_string(),
            ))
            .map_err(|e| format!("req err: {e}"))?;
        let Ok(resp_ex_locked) = app.clone().oneshot(req_ex_locked).await;
        assert_eq!(resp_ex_locked.status(), StatusCode::CONFLICT);
        let ex_locked_json: Value = serde_json::from_str(&read_body_string(resp_ex_locked).await?)
            .map_err(|e| format!("json err: {e}"))?;
        assert_eq!(
            ex_locked_json.pointer("/error/code").and_then(Value::as_str),
            Some("locked_constitutional_floor")
        );

        // 3b. Hardening check: spoofed client `now_ms: 0` cannot smuggle an already-expired exemption
        let req_ex_spoof_clock = Request::builder()
            .method("POST")
            .uri("/api/v4/governance/exemptions")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::AUTHORIZATION, "Bearer test-op-jwt")
            .body(Body::from(
                json!({
                    "exemption_id": "ex-spoof-clock",
                    "rule_id": "sub-shield.ap-04",
                    "subscription_id": "sub-prod-01",
                    "target_node_id": "aks-prod-01",
                    "expires_at_ms": 1_000_i64,
                    "approved_by": "var-owner@corp",
                    "rationale": "Spoofed past clock attempt",
                    "now_ms": 0_i64
                })
                .to_string(),
            ))
            .map_err(|e| format!("req err: {e}"))?;
        let Ok(resp_spoof) = app.clone().oneshot(req_ex_spoof_clock).await;
        assert_eq!(resp_spoof.status(), StatusCode::BAD_REQUEST);

        // 3b2. GOV-RT-04: Wildcard subscription or target node MUST be rejected with 400 wildcard_exemption_forbidden
        let req_ex_wc = Request::builder()
            .method("POST")
            .uri("/api/v4/governance/exemptions")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::AUTHORIZATION, "Bearer test-op-jwt")
            .body(Body::from(
                json!({
                    "exemption_id": "ex-wc-attempt",
                    "rule_id": "sub-shield.ap-04",
                    "subscription_id": "*",
                    "target_node_id": "*",
                    "expires_at_ms": valid_future_expiry,
                    "approved_by": "var-owner@corp",
                    "rationale": "Wildcard suppression attempt"
                })
                .to_string(),
            ))
            .map_err(|e| format!("req err: {e}"))?;
        let Ok(resp_wc) = app.clone().oneshot(req_ex_wc).await;
        assert_eq!(resp_wc.status(), StatusCode::BAD_REQUEST);

        // 3c. Exemption-allowed rule (`sub-shield.ap-04`) succeeds & forwards sync to core-control-plane
        let req_ex_ok = Request::builder()
            .method("POST")
            .uri("/api/v4/governance/exemptions")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::AUTHORIZATION, "Bearer test-op-jwt")
            .header("x-fdai-actor", "ops-requester@corp")
            .body(Body::from(
                json!({
                    "exemption_id": "ex-var-ok-04",
                    "rule_id": "sub-shield.ap-04",
                    "subscription_id": "sub-prod-01",
                    "target_node_id": "aks-prod-01",
                    "expires_at_ms": valid_future_expiry,
                    "approved_by": "var-owner@corp",
                    "rationale": "Var-approved temporary maintenance exemption"
                })
                .to_string(),
            ))
            .map_err(|e| format!("req err: {e}"))?;
        let Ok(resp_ex_ok) = app.clone().oneshot(req_ex_ok).await;
        assert_eq!(resp_ex_ok.status(), StatusCode::OK);
        let ex_ok_json: Value = serde_json::from_str(&read_body_string(resp_ex_ok).await?)
            .map_err(|e| format!("json err: {e}"))?;
        assert_eq!(ex_ok_json.get("core_synced"), Some(&Value::Bool(true)));

        // 3d. GOV-RT-17: Emergency kill-switch DELETE /api/v4/governance/exemptions/{id}
        let req_ex_rev = Request::builder()
            .method("DELETE")
            .uri("/api/v4/governance/exemptions/ex-var-ok-04")
            .header(header::AUTHORIZATION, "Bearer test-op-jwt")
            .body(Body::empty())
            .map_err(|e| format!("req err: {e}"))?;
        let Ok(resp_ex_rev) = app.clone().oneshot(req_ex_rev).await;
        assert_eq!(resp_ex_rev.status(), StatusCode::OK);

        // Stage 4 [P1 Self-Evolving Candidate Promotion Closed-Loop]:
        // 4a. Failed backtest rejected with 409
        let req_cand_bad = Request::builder()
            .method("POST")
            .uri("/api/v4/governance/rules/candidates")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::AUTHORIZATION, "Bearer test-op-jwt")
            .body(Body::from(
                json!({
                    "candidate_id": "rc-unknown-bad",
                    "episode_id": "ep-bad",
                    "invariant_id": "INV-01",
                    "structural_pattern": "invariant=INV-01::layers=[network]",
                    "backtest_samples": 10,
                    "backtest_precision_bps": 6500,
                    "backtest_false_positive_bps": 500,
                    "eligible_for_shadow_promotion": false,
                    "reason_ko": "오탐률 초과"
                })
                .to_string(),
            ))
            .map_err(|e| format!("req err: {e}"))?;
        let Ok(resp_cand_bad) = app.clone().oneshot(req_cand_bad).await;
        assert_eq!(resp_cand_bad.status(), StatusCode::CONFLICT);

        // 4b. Passed backtest registered with origin="candidate"
        let req_cand_ok = Request::builder()
            .method("POST")
            .uri("/api/v4/governance/rules/candidates")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::AUTHORIZATION, "Bearer test-op-jwt")
            .body(Body::from(
                json!({
                    "candidate_id": "rc-unknown-ep-2026-01",
                    "episode_id": "ep-2026-01",
                    "invariant_id": "INV-01",
                    "structural_pattern": "invariant=INV-01::layers=[control_plane+identity]",
                    "backtest_samples": 52,
                    "backtest_precision_bps": 9800,
                    "backtest_false_positive_bps": 20,
                    "eligible_for_shadow_promotion": true,
                    "reason_ko": "30일 백테스트 통과"
                })
                .to_string(),
            ))
            .map_err(|e| format!("req err: {e}"))?;
        let Ok(resp_cand_ok) = app.clone().oneshot(req_cand_ok).await;
        assert_eq!(resp_cand_ok.status(), StatusCode::CREATED);

        // 4c. GOV-RT-02: Self-approval (actor == approved_by) MUST be rejected with 403
        let req_prom_self = Request::builder()
            .method("POST")
            .uri("/api/v4/governance/rules/candidates/rc-unknown-ep-2026-01/promote")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::AUTHORIZATION, "Bearer test-op-jwt")
            .header("x-fdai-actor", "var-lead@corp")
            .body(Body::from(
                json!({
                    "approved_by": "var-lead@corp",
                    "var_approval_id": "VAR-2026-001",
                    "target_mode": "enforce",
                    "shadow_verified": true
                })
                .to_string(),
            ))
            .map_err(|e| format!("req err: {e}"))?;
        let Ok(resp_prom_self) = app.clone().oneshot(req_prom_self).await;
        assert_eq!(resp_prom_self.status(), StatusCode::FORBIDDEN);

        // 4d. Direct enforce without shadow_verified rejected with 409; with shadow_verified=true + distinct Var approver succeeds
        let req_prom_deny = Request::builder()
            .method("POST")
            .uri("/api/v4/governance/rules/candidates/rc-unknown-ep-2026-01/promote")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::AUTHORIZATION, "Bearer test-op-jwt")
            .header("x-fdai-actor", "ops-requester@corp")
            .body(Body::from(
                json!({
                    "approved_by": "var-lead@corp",
                    "var_approval_id": "VAR-2026-001",
                    "target_mode": "enforce",
                    "shadow_verified": false
                })
                .to_string(),
            ))
            .map_err(|e| format!("req err: {e}"))?;
        let Ok(resp_prom_deny) = app.clone().oneshot(req_prom_deny).await;
        assert_eq!(resp_prom_deny.status(), StatusCode::CONFLICT);

        let req_prom_ok = Request::builder()
            .method("POST")
            .uri("/api/v4/governance/rules/candidates/rc-unknown-ep-2026-01/promote")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::AUTHORIZATION, "Bearer test-op-jwt")
            .header("x-fdai-actor", "ops-requester@corp")
            .body(Body::from(
                json!({
                    "approved_by": "var-lead@corp",
                    "var_approval_id": "VAR-2026-001",
                    "target_mode": "enforce",
                    "shadow_verified": true
                })
                .to_string(),
            ))
            .map_err(|e| format!("req err: {e}"))?;
        let Ok(resp_prom_ok) = app.oneshot(req_prom_ok).await;
        assert_eq!(resp_prom_ok.status(), StatusCode::OK);

        // Stage 5 [P2 5-Way Parity & Revision Lock Gate]:
        // 1) config/subscription-security-attack-paths.json (14 signatures)
        // 2) rule-catalog/subscription-security/rules.json (35 rules: 16 locked, 19 exemptable)
        // 3) rule-catalog/rule-sets/subscription-security-ironclad.yaml (35 members)
        // 4) rule-catalog/action-types/*.yaml (35 valid action types)
        // 5) rule-catalog/rule-revision-identities.json (35 sub-shield.* SHA-256 digests)
        let attack_paths_json: Value = serde_json::from_str(
            &std::fs::read_to_string(repo_root.join("config/subscription-security-attack-paths.json"))
                .map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        let sigs = attack_paths_json
            .get("signatures")
            .and_then(Value::as_array)
            .ok_or_else(|| String::from("missing signatures array"))?;
        assert_eq!(sigs.len(), 14, "expected 14 attack-path signatures");

        let rules = gov_repo::load_subscription_security_operational_rules();
        assert_eq!(rules.len(), 35);
        assert_eq!(rules.iter().filter(|r| r.locked_mandatory).count(), 16);
        assert_eq!(rules.iter().filter(|r| r.exemption_allowed).count(), 19);
        for sig in sigs {
            let sig_id = sig
                .get("id")
                .and_then(Value::as_str)
                .ok_or_else(|| String::from("missing signature id"))?;
            let sig_sev = sig.get("severity").and_then(Value::as_str).unwrap_or("");
            let matched_rule = rules
                .iter()
                .find(|r| r.signature_id == sig_id)
                .ok_or_else(|| {
                    format!(
                        "attack-path signature `{sig_id}` missing from rule-catalog/subscription-security/rules.json"
                    )
                })?;
            assert!(
                matched_rule.severity.eq_ignore_ascii_case(sig_sev),
                "severity mismatch for `{sig_id}`: catalog=`{sig_sev}` vs rule=`{}`",
                matched_rule.severity
            );
        }

        let rev_reg: Value = serde_json::from_str(
            &std::fs::read_to_string(repo_root.join("rule-catalog/rule-revision-identities.json"))
                .map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        let revisions = rev_reg
            .get("revisions")
            .and_then(Value::as_array)
            .ok_or_else(|| String::from("missing revisions array"))?;
        let rules_live_sha = fdai_domain_core::ontology_catalog::sha256_prefixed(
            &std::fs::read(repo_root.join("rule-catalog/subscription-security/rules.json"))
                .map_err(|e| e.to_string())?,
        );
        let ruleset_live_sha = fdai_domain_core::ontology_catalog::sha256_prefixed(
            &std::fs::read(
                repo_root.join("rule-catalog/rule-sets/subscription-security-ironclad.yaml"),
            )
            .map_err(|e| e.to_string())?,
        );
        for r in rules {
            let rev = revisions
                .iter()
                .find(|entry| entry.get("rule_id").and_then(Value::as_str) == Some(r.id.as_str()))
                .ok_or_else(|| format!("rule `{}` missing from rule-revision-identities.json", r.id))?;
            let rev_digest = rev
                .get("revision_digest")
                .and_then(Value::as_str)
                .unwrap_or("");
            assert!(
                rev_digest.starts_with("sha256:") && rev_digest.len() == 71,
                "invalid revision_digest for `{}`: `{rev_digest}`",
                r.id
            );
            assert_eq!(
                rev.pointer("/artifacts/0/content_digest").and_then(Value::as_str),
                Some(rules_live_sha.as_str()),
                "rules.json SHA-256 drift detected for `{}`",
                r.id
            );
            assert_eq!(
                rev.pointer("/artifacts/1/content_digest").and_then(Value::as_str),
                Some(ruleset_live_sha.as_str()),
                "subscription-security-ironclad.yaml SHA-256 drift detected for `{}`",
                r.id
            );
        }

        Ok(())
    }

    #[test]
    fn governance_wave8_ui_invariants_hold() -> Result<(), String> {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let gov_dir = manifest_dir.join("templates/governance");
        let panels_dir = gov_dir.join("panels");
        let scripts_dir = gov_dir.join("scripts");
        let gov_html = std::fs::read_to_string(manifest_dir.join("templates/governance.html"))
            .map_err(|e| format!("failed to read governance.html: {e}"))?;
        let gov_css = std::fs::read_to_string(gov_dir.join("style.css"))
            .map_err(|e| format!("failed to read governance/style.css: {e}"))?;

        let legacy_terms = [
            "HIL",
            "감사 원장",
            "관측 사각지대",
            "조회 전용 투영",
            "실측 투영",
        ];

        // 1. Panels: every non-boolean/file/range/hidden <input> has maxlength, 0 em-dash, 0 legacy terms.
        let mut all_panels = gov_html.clone();
        for entry in std::fs::read_dir(&panels_dir)
            .map_err(|e| format!("failed to read panels dir: {e}"))?
        {
            let path = entry.map_err(|e| e.to_string())?.path();
            if path.extension().and_then(|s| s.to_str()) != Some("html") {
                continue;
            }
            let name = path.display().to_string();
            let content = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
            all_panels.push_str(&content);

            assert!(
                !content.contains('\u{2014}'),
                "W8-071 violation: em-dash U+2014 remains in {name}"
            );
            for term in legacy_terms {
                assert!(
                    !content.contains(term),
                    "W8-071 violation: legacy term `{term}` remains in {name}"
                );
            }

            let mut rest = content.as_str();
            while let Some(idx) = rest.find("<input") {
                let after = &rest[idx..];
                let end = after.find('>').unwrap_or(after.len());
                let tag = &after[..end];
                let exempt = tag.contains("type=\"checkbox\"")
                    || tag.contains("type=\"file\"")
                    || tag.contains("type=\"range\"")
                    || tag.contains("type=\"hidden\"");
                if !exempt {
                    assert!(
                        tag.contains("maxlength="),
                        "W8-070 violation: missing maxlength in {name}: {tag}"
                    );
                }
                rest = &after[end.min(after.len())..];
            }
        }

        // 2. Scripts: zero `.onclick =` assignments and zero legacy terminology.
        let mut all_scripts = String::new();
        for entry in std::fs::read_dir(&scripts_dir)
            .map_err(|e| format!("failed to read scripts dir: {e}"))?
        {
            let path = entry.map_err(|e| e.to_string())?.path();
            if path.extension().and_then(|s| s.to_str()) != Some("js") {
                continue;
            }
            let name = path.display().to_string();
            let content = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
            all_scripts.push_str(&content);

            assert!(
                !content.contains(".onclick =") && !content.contains(".onclick="),
                "W8-072 violation: `.onclick =` remains in {name}"
            );
            for term in legacy_terms {
                assert!(
                    !content.contains(term),
                    "W8-071 violation: legacy term `{term}` remains in {name}"
                );
            }
        }

        // 3. Wave 8 primitives wired across governance CSS, templates, and scripts.
        assert!(
            gov_css.contains("min-height: 28px;"),
            "W8-073 violation: min-height: 28px missing in governance/style.css"
        );
        assert!(
            all_panels.contains("data-fdai-nav-row=\"1\"")
                && all_scripts.contains("\"data-fdai-nav-row\": \"1\""),
            "W8-074 violation: data-fdai-nav-row missing in governance tables"
        );
        assert!(
            all_panels.contains("fdai-copy-chip") && all_scripts.contains("fdai-copy-chip"),
            "W8-077 violation: .fdai-copy-chip missing in governance views"
        );
        assert!(
            all_panels.contains("data-fdai-reltime") && all_scripts.contains("data-fdai-reltime"),
            "W8-077 violation: data-fdai-reltime missing in governance views"
        );
        assert!(
            all_panels.contains("fdai-empty-elegant")
                && all_scripts.contains("fdai-empty-elegant")
                && all_scripts.contains("fdaiAnnounce"),
            "W8-078 violation: .fdai-empty-elegant or fdaiAnnounce missing"
        );
        assert!(
            all_scripts.contains("pagehide") && all_scripts.contains("govTrackedTimeouts"),
            "W8-079 violation: pagehide timer cleanup missing"
        );

        Ok(())
    }
}
