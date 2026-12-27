//! SRP submodule `part1_ruleslistcacheentry` split from `governance`.

#[allow(unused_imports)]
use super::*;

pub(super) struct RulesListCacheEntry {
    pub(super) fetched_at: Instant,
    pub(super) is_postgres: bool,
    pub(super) endpoint: String,
    pub(super) payload: Value,
}

pub(super) const RULES_LIST_CACHE_TTL_SECS: u64 = 30;
pub(super) const RULES_LIST_CACHE_MAX_ENTRIES: usize = 64;

pub(super) static RULES_LIST_CACHE: OnceLock<RwLock<HashMap<String, RulesListCacheEntry>>> =
    OnceLock::new();
pub(super) static RULES_LIST_SINGLEFLIGHT: OnceLock<
    tokio::sync::Mutex<HashMap<String, std::sync::Arc<tokio::sync::Mutex<()>>>>,
> = OnceLock::new();

pub(super) fn rules_list_cache() -> &'static RwLock<HashMap<String, RulesListCacheEntry>> {
    RULES_LIST_CACHE.get_or_init(|| RwLock::new(HashMap::new()))
}

pub(super) async fn acquire_rules_singleflight_lock(
    key: &str,
) -> std::sync::Arc<tokio::sync::Mutex<()>> {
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

pub(super) fn rules_cache_key(path: &str, auth: Option<&str>) -> String {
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

pub(super) fn evict_stale_rules_list_cache(guard: &mut HashMap<String, RulesListCacheEntry>) {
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

pub(super) fn is_exact_loopback_host(origin: &str) -> bool {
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
                    && (!after.starts_with(':') || !after[1..].chars().all(|c| c.is_ascii_digit()))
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

pub(super) fn is_loopback_origin(origin: &str) -> bool {
    is_exact_loopback_host(origin)
}

fn origin_matches_host_or_forwarded(origin_low: &str, headers: &HeaderMap) -> bool {
    let mut hosts = Vec::with_capacity(2);
    if let Some(h) = headers
        .get(axum::http::header::HOST)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|h| !h.is_empty())
    {
        hosts.push(h.to_ascii_lowercase());
    }
    if let Some(xfh) = headers
        .get("x-forwarded-host")
        .and_then(|v| v.to_str().ok())
        .and_then(|raw| raw.split(',').next())
        .map(str::trim)
        .filter(|h| !h.is_empty() && !h.chars().any(char::is_control))
    {
        hosts.push(xfh.to_ascii_lowercase());
    }
    hosts
        .iter()
        .any(|h_low| origin_low == format!("http://{h_low}") || origin_low == format!("https://{h_low}"))
}

/// Cross-site CSRF guard for governance mutation routes (`RT-GOV-01`).
pub(super) fn validate_same_origin_mutation(headers: &HeaderMap) -> Result<(), &'static str> {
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
        let low = origin.to_ascii_lowercase();
        let host_match = origin_matches_host_or_forwarded(&low, headers);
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
                format!(
                    "{}://{}",
                    scheme.to_ascii_lowercase(),
                    auth.to_ascii_lowercase()
                )
            })
            .unwrap_or_default();
        let host_match = origin_matches_host_or_forwarded(&ref_origin, headers);
        if ref_origin.is_empty() || (!host_match && !is_loopback_origin(&ref_origin)) {
            return Err("cross-origin referer mutation requests are forbidden");
        }
    }
    Ok(())
}

pub(super) fn sanitize_interview_responder(headers: &HeaderMap, raw: Option<&str>) -> String {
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
        .filter(|c| {
            !c.is_control()
                && (c.is_alphanumeric() || matches!(*c, '-' | '_' | '.' | '@' | ':' | ' '))
        })
        .take(96)
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "console-operator".to_string()
    } else {
        trimmed.to_string()
    }
}

pub(super) fn invalidate_rules_list_cache() {
    if let Ok(mut guard) = rules_list_cache().write() {
        guard.clear();
    }
    gov_repo::invalidate_rule_enrichment_cache();
}

pub(super) const MAX_AUTH_HEADER_BYTES: usize = 4096;
pub(super) const MAX_RAW_QUERY_BYTES: usize = 2048;
pub(super) const MAX_QUERY_PAIRS: usize = 16;
pub(super) const MAX_GOVERNANCE_WRITE_BODY_BYTES: usize = 64 * 1024;
pub(super) const HEADER_OPERATOR_TOKEN: &str = "x-fdai-operator-token";

pub(super) fn governance_error_payload(code: &str, message: &str) -> Value {
    crate::i18n::localized_error_value(code, message)
}

/// Fail-closed cryptographic authentication check for governance write routes (`GOV-RT-01`).
/// Delegates directly to the shared `mutation_auth` single source of truth.
pub(super) async fn verify_governance_mutation_auth_with_config(
    headers: &HeaderMap,
    db_configured: bool,
    expected_control_token: Option<&str>,
    policy: crate::mutation_auth::MutationAuthPolicy,
) -> Result<String, (StatusCode, Value)> {
    let has_valid_control_tok = expected_control_token.is_some_and(|t| t.len() >= 16);
    if db_configured
        || has_valid_control_tok
        || crate::mutation_auth::has_env_authenticator_configured()
    {
        return crate::mutation_auth::verify_mutation_auth_with_token(
            headers,
            db_configured,
            expected_control_token,
            policy,
        )
        .await
        .map_err(|(status, code)| {
            let message = match code {
                "invalid_authorization_header" => "Invalid Authorization header syntax.",
                "invalid_operator_control_token" => {
                    "Invalid operator control token for governance mutation."
                }
                "cross_origin_mutation_denied" => "Cross-origin governance mutation denied.",
                "signed_in_person_required" => {
                    "A signed-in Approver or Owner must do this. The shared control token isn't enough."
                }
                "insufficient_operator_role" if !policy.allow_contributor => {
                    "This decision requires the Approver or Owner role."
                }
                "insufficient_operator_role" | "owner_role_required" => {
                    "Governance mutations require Contributor, Approver, or Owner role."
                }
                "operator_authenticator_unconfigured" => {
                    "Governance mutation authentication is not configured (fail-closed)."
                }
                _ => "Governance mutations require a valid Authorization or x-fdai-operator-token credential.",
            };
            (status, governance_error_payload(code, message))
        });
    }

    // Pure offline dry-run contract (GOV-RT-01): DB and authenticators are all absent.
    let explicit_auth = match crate::mutation_auth::validate_authorization_header_syntax(headers) {
        Ok(hdr) => hdr,
        Err(code) => {
            return Err((
                StatusCode::BAD_REQUEST,
                governance_error_payload(code, "Invalid Authorization header syntax."),
            ));
        }
    };
    if headers
        .get(HEADER_OPERATOR_TOKEN)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .is_some_and(|s| !s.is_empty())
    {
        return Err((
            StatusCode::FORBIDDEN,
            governance_error_payload(
                "invalid_operator_control_token",
                "Invalid operator control token for governance mutation.",
            ),
        ));
    }
    if crate::mutation_auth::has_non_loopback_browser_origin(headers) {
        return Err((
            StatusCode::FORBIDDEN,
            governance_error_payload(
                "cross_origin_mutation_denied",
                "Cross-origin governance mutation denied.",
            ),
        ));
    }
    if explicit_auth.is_none() {
        return Err((
            StatusCode::UNAUTHORIZED,
            governance_error_payload(
                "unauthorized_mutation_caller",
                "Governance mutations require a valid Authorization or x-fdai-operator-token credential.",
            ),
        ));
    }
    Ok(crate::mutation_auth::sanitized_actor_header(
        headers,
        "authenticated-console-operator",
    ))
}

pub(super) async fn require_governance_mutation_auth(
    headers: &HeaderMap,
    db_configured: bool,
) -> Result<String, (StatusCode, Value)> {
    let policy = crate::mutation_auth::MutationAuthPolicy::strict_contributor();
    require_governance_policy(headers, db_configured, policy).await
}

/// The signed-in Approver or Owner who grants or ends an exemption, or promotes a rule.
pub(super) async fn require_governance_approver(
    headers: &HeaderMap,
    db_configured: bool,
) -> Result<String, (StatusCode, Value)> {
    let policy = crate::mutation_auth::MutationAuthPolicy::deciding_approver();
    require_governance_policy(headers, db_configured, policy).await
}

async fn require_governance_policy(
    headers: &HeaderMap,
    db_configured: bool,
    policy: crate::mutation_auth::MutationAuthPolicy,
) -> Result<String, (StatusCode, Value)> {
    let expected_tok = std::env::var("FDAI_OPERATOR_CONTROL_TOKEN")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| s.len() >= 16);
    verify_governance_mutation_auth_with_config(headers, db_configured, expected_tok.as_deref(), policy).await
}

pub(super) fn should_fetch_live_shield_outcomes(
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

pub(super) fn is_mandatory_rule_severity(severity: &str) -> bool {
    let norm = severity.trim().to_ascii_lowercase();
    matches!(
        norm.as_str(),
        "critical" | "high" | "sev1" | "sev2" | "p0" | "p1" | "긴급" | "높음"
    )
}

pub(super) fn is_safe_rule_id(rule_id: &str) -> bool {
    !rule_id.is_empty()
        && rule_id.len() <= 160
        && rule_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'))
}

pub(super) fn json_no_store_status(status: StatusCode, payload: Value) -> Response {
    fdai_http_runtime::json_no_store(status, payload)
}

pub(super) fn validate_auth_header_strict(headers: &HeaderMap) -> Result<(), &'static str> {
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

pub(super) fn validate_security_cves_query(raw_query: Option<&str>) -> Result<(), &'static str> {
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
                    return Err(
                        "query string contains forbidden control or path traversal sequence",
                    );
                }
            }
        }
    }
    Ok(())
}

pub(super) fn validate_security_filter_enums(
    params: &HashMap<String, String>,
) -> Result<(), &'static str> {
    if let Some(sev) = params.get("severity") {
        let s = sev.trim().to_ascii_lowercase();
        if !matches!(
            s.as_str(),
            "" | "all" | "critical" | "high" | "medium" | "low"
        ) {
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

pub(super) fn hex_val(b: u8) -> Option<u8> {
    fdai_contracts::digest::hex_nibble(b)
}

pub(super) fn percent_decode_component(raw: &str) -> String {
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

pub(super) fn parse_query_params(raw_query: Option<&str>) -> HashMap<String, String> {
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

pub(super) fn query_usize(params: &HashMap<String, String>, key: &str) -> Option<usize> {
    params.get(key).and_then(|s| s.parse::<usize>().ok())
}

pub(super) fn is_repo_measured(payload: &Value) -> bool {
    payload.get("measurement_status").and_then(Value::as_str) == Some("measured")
}

pub(super) fn mutation_idempotency_key(headers: &HeaderMap, prefix: &str) -> String {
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
pub(super) const TEMPLATE: &str = crate::template_loader::EMBEDDED_GOVERNANCE;

pub(super) const PANELS: [&str; 15] = [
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

pub(super) const API_ENDPOINTS: [&str; 16] = [
    "/api/v1/governance/summary",
    "/api/v1/governance/rules",
    "/api/v1/governance/rules/findings-summary",
    "/api/v1/governance/ontology/graph",
    "/api/v1/governance/ontology/instances",
    "/api/v1/governance/architecture",
    "/api/v1/governance/blast-radius",
    "/api/v1/governance/promotion-gates",
    "/api/v1/governance/workflows",
    "/api/v1/governance/knowledge",
    "/api/v1/governance/documents",
    "/api/v1/governance/trust-routing",
    "/api/v1/governance/scope",
    "/api/v1/governance/security/posture",
    "/api/v1/governance/security/cves",
    "/api/v1/governance/security/unknown-vulns",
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
        .route("/api/v1/governance/summary", get(api_governance_summary))
        .route("/api/v1/governance/rules", get(api_governance_rules))
        .route(
            "/api/v1/governance/rules/{rule_id}",
            get(api_governance_rule_detail),
        )
        .route(
            "/api/v1/governance/rules/{rule_id}/activation",
            patch(
                api_governance_rule_activation_toggle
                    .layer(DefaultBodyLimit::max(MAX_GOVERNANCE_WRITE_BODY_BYTES)),
            ),
        )
        .route(
            "/api/v1/governance/rules/{rule_id}/request-verify",
            post(
                api_governance_rule_request_verify
                    .layer(DefaultBodyLimit::max(MAX_GOVERNANCE_WRITE_BODY_BYTES)),
            ),
        )
        .route(
            "/api/v1/governance/rules/enforce-mandatory",
            post(
                api_governance_rules_enforce_mandatory
                    .layer(DefaultBodyLimit::max(MAX_GOVERNANCE_WRITE_BODY_BYTES)),
            ),
        )
        .route(
            "/api/v1/governance/rules/findings-summary",
            get(api_governance_rules_findings_summary),
        )
        .route(
            "/api/v1/governance/assessments/interviews",
            get(api_governance_assessment_interviews_list).post(
                api_governance_assessment_interviews_save
                    .layer(DefaultBodyLimit::max(MAX_GOVERNANCE_WRITE_BODY_BYTES)),
            ),
        )
        .route(
            "/api/v1/governance/interviews/queue",
            get(api_governance_interviews_queue),
        )
        .route(
            "/api/v1/governance/exemptions",
            get(api_governance_exemptions_list).post(
                api_governance_exemptions_create
                    .layer(DefaultBodyLimit::max(MAX_GOVERNANCE_WRITE_BODY_BYTES)),
            ),
        )
        .route(
            "/api/v1/governance/exemptions/{exemption_id}",
            delete(api_governance_exemptions_revoke),
        )
        .route(
            "/api/v1/governance/rules/candidates",
            get(api_governance_rule_candidates_list).post(
                api_governance_rule_candidates_register
                    .layer(DefaultBodyLimit::max(MAX_GOVERNANCE_WRITE_BODY_BYTES)),
            ),
        )
        .route(
            "/api/v1/governance/rules/candidates/{candidate_id}/promote",
            post(api_governance_rule_candidates_promote)
                .layer(DefaultBodyLimit::max(MAX_GOVERNANCE_WRITE_BODY_BYTES)),
        )
        .route(
            "/api/v1/governance/ontology/graph",
            get(api_governance_ontology_graph),
        )
        .route(
            "/api/v1/governance/ontology/instances",
            get(api_governance_ontology_instances),
        )
        .route(
            "/api/v1/governance/ontology/instances/states",
            get(api_governance_ontology_instances_states),
        )
        .route(
            "/api/v1/governance/ontology/instances/explore",
            get(api_governance_ontology_instances_explore),
        )
        .route(
            "/api/v1/governance/ontology/lineage",
            get(api_governance_ontology_lineage),
        )
        .route(
            "/api/v1/governance/ontology/lineage/graph",
            get(api_governance_ontology_lineage_graph),
        )
        .route(
            "/api/v1/governance/architecture",
            get(api_governance_architecture),
        )
        .route(
            "/api/v1/governance/blast-radius",
            get(api_governance_blast_radius),
        )
        .route(
            "/api/v1/governance/promotion-gates",
            get(api_governance_promotion_gates),
        )
        .route(
            "/api/v1/governance/workflows",
            get(api_governance_workflows),
        )
        .route(
            "/api/v1/governance/workflows/validate",
            post(api_governance_workflows_validate.layer(DefaultBodyLimit::max(64 * 1024))),
        )
        .route(
            "/api/v1/governance/workflows/drafts",
            post(api_governance_workflows_draft_save.layer(DefaultBodyLimit::max(64 * 1024))),
        )
        .route(
            "/api/v1/governance/workflows/drafts/{draft_id}",
            delete(api_governance_workflows_draft_delete),
        )
        .route(
            "/api/v1/governance/knowledge",
            get(api_governance_knowledge),
        )
        .route(
            "/api/v1/governance/knowledge/{provider}",
            get(api_governance_knowledge_provider),
        )
        .route(
            "/api/v1/governance/documents",
            get(api_governance_documents)
                .post(api_governance_documents_save.layer(DefaultBodyLimit::max(2 * 1024 * 1024))),
        )
        .route(
            "/api/v1/governance/documents/analyze-upload",
            post(
                api_governance_documents_analyze_upload
                    .layer(DefaultBodyLimit::max(6 * 1024 * 1024)),
            ),
        )
        .route(
            "/api/v1/governance/documents/commit-upload",
            post(
                api_governance_documents_commit_upload
                    .layer(DefaultBodyLimit::max(2 * 1024 * 1024)),
            ),
        )
        .route(
            "/api/v1/governance/documents/causal-infer",
            post(api_governance_documents_causal_infer.layer(DefaultBodyLimit::max(256 * 1024))),
        )
        .route(
            "/api/v1/governance/documents/{doc_id}/toggle-active",
            post(
                api_governance_documents_toggle_active
                    .layer(DefaultBodyLimit::max(MAX_GOVERNANCE_WRITE_BODY_BYTES)),
            ),
        )
        .route(
            "/api/v1/governance/documents/{doc_id}/revert",
            post(
                api_governance_documents_revert
                    .layer(DefaultBodyLimit::max(MAX_GOVERNANCE_WRITE_BODY_BYTES)),
            ),
        )
        .route(
            "/api/v1/governance/documents/reconcile",
            post(
                api_governance_documents_reconcile
                    .layer(DefaultBodyLimit::max(MAX_GOVERNANCE_WRITE_BODY_BYTES)),
            ),
        )
        .route(
            "/api/v1/governance/documents/{doc_id}/distill",
            post(
                api_governance_documents_distill
                    .layer(DefaultBodyLimit::max(MAX_GOVERNANCE_WRITE_BODY_BYTES)),
            ),
        )
        .route(
            "/api/v1/governance/documents/{doc_id}",
            axum::routing::delete(api_governance_documents_delete),
        )
        .route(
            "/api/v1/governance/trust-routing",
            get(api_governance_trust_routing),
        )
        .route("/api/v1/governance/scope", get(api_governance_scope))
        .route(
            "/api/v1/governance/mandatory-controls",
            get(api_governance_mandatory_controls),
        )
        .route(
            "/api/v1/governance/frameworks",
            get(api_governance_frameworks),
        )
        .route(
            "/api/v1/governance/frameworks/summary",
            get(api_governance_frameworks_summary),
        )
        .route(
            "/api/v1/governance/security/posture",
            get(api_governance_security_posture),
        )
        .route(
            "/api/v1/governance/security/cves",
            get(api_governance_security_cves),
        )
        .route(
            "/api/v1/governance/security/cves/sync",
            post(
                api_governance_security_cves_sync
                    .layer(DefaultBodyLimit::max(MAX_GOVERNANCE_WRITE_BODY_BYTES)),
            ),
        )
        .route(
            "/api/v1/governance/security/unknown-vulns",
            get(api_governance_security_unknown_vulns),
        )
        .route(
            "/api/v1/governance/security/subscription-shield",
            get(api_governance_security_subscription_shield),
        )
}

pub(super) async fn page_governance(State(state): State<AppState>) -> Response {
    let tpl = crate::template_loader::domain_html("governance");
    let html = crate::shell::finalize_v1_html_with_stencil(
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

pub(super) fn extract_auth(headers: &HeaderMap) -> Option<&str> {
    let raw = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)?;
    if raw.is_empty() || raw.len() > MAX_AUTH_HEADER_BYTES || raw.chars().any(char::is_control) {
        return None;
    }
    Some(raw)
}

pub(super) fn has_forbidden_query_sequence(value: &str, allow_encoded_slash: bool) -> bool {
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

pub(super) fn sanitize_query_string(raw_query: Option<&str>, allowed_keys: &[&str]) -> String {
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

pub(super) fn json_no_store_response(payload: Value) -> Response {
    fdai_http_runtime::json_no_store(StatusCode::OK, payload)
}

pub(super) fn build_upstream_path(
    base_path: &str,
    raw_query: Option<&str>,
    allowed_keys: &[&str],
) -> String {
    let filtered = sanitize_query_string(raw_query, allowed_keys);
    if filtered.is_empty() {
        base_path.to_string()
    } else {
        format!("{base_path}?{filtered}")
    }
}

pub(super) fn reason_for_outcome(outcome: &UpstreamOutcome) -> &'static str {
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

pub(super) fn measured_envelope(endpoint: &str, payload: Value, contract: Value) -> Response {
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

pub(super) fn postgres_measured_envelope(
    endpoint: &str,
    payload: Value,
    contract: Value,
) -> Response {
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

pub(super) fn not_measured_response(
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
        obj.insert("upstream_status".to_string(), Value::from(outcome.status));
        obj.insert("contract".to_string(), contract);
    }
    json_no_store_response(base)
}

pub(super) fn is_gov_db_meta_key(key: &str) -> bool {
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

pub(super) fn is_gov_enrichable_count_key(key: &str) -> bool {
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

pub(super) fn merge_gov_db_object(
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
                (Value::Number(up_num), Value::Number(db_num))
                    if is_gov_enrichable_count_key(k)
                        && up_num.as_i64() == Some(0)
                        && db_num.as_i64().is_some_and(|n| n > 0) =>
                {
                    *up_num = db_num.clone();
                }
                _ => {}
            }
        } else {
            target.insert(k.clone(), db_v.clone());
        }
    }
}

pub(super) fn enrich_ontology_explore_nodes_from_db(payload: &mut Value, db_payload: &Value) {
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
    let copy_missing_fields = |dst: &mut serde_json::Map<String, Value>,
                               src: &serde_json::Map<String, Value>| {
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

pub(super) fn enrich_gov_payload_with_db(payload: &mut Value, db_payload: &Value) {
    if !is_repo_measured(db_payload) {
        return;
    }
    if let (Some(target), Some(db_obj)) = (payload.as_object_mut(), db_payload.as_object()) {
        merge_gov_db_object(target, db_obj, true);
    }
}

pub(super) fn normalize_ontology_graph_payload(payload: &mut Value) {
    let Some(obj) = payload.as_object_mut() else {
        return;
    };
    if let Some(nodes) = obj.get_mut("nodes").and_then(Value::as_array_mut) {
        for n in nodes.iter_mut() {
            if let Some(nobj) = n.as_object_mut() {
                if !nobj.contains_key("id") {
                    if let Some(name) = nobj
                        .get("name")
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned)
                    {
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

pub(super) fn normalize_ontology_explore_payload(payload: &mut Value) {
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

pub(super) async fn proxy_governance_get_or_db<F, Fut>(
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
        let cacheable = !endpoint_label.contains("documents") && !endpoint_label.contains("knowledge");
        let db_payload = if cacheable {
            static GOV_PROXY_DB_CACHE: std::sync::OnceLock<
                crate::perf_http::SingleflightTtlCache<String, Value>,
            > = std::sync::OnceLock::new();
            let cache = GOV_PROXY_DB_CACHE.get_or_init(|| {
                crate::perf_http::SingleflightTtlCache::new(std::time::Duration::from_secs(8), 64)
            });
            let cache_key = format!(
                "{}::{}::{}",
                state.db.cache_scope_key(),
                endpoint_label,
                upstream_path
            );
            match cache
                .get_or_try_load(cache_key, false, || async move {
                    let v = db_fetch().await;
                    if is_repo_measured(&v) {
                        Ok(v)
                    } else {
                        Err(v)
                    }
                })
                .await
            {
                Ok(v) | Err(v) => v,
            }
        } else {
            db_fetch().await
        };
        if is_repo_measured(&db_payload) {
            return postgres_measured_envelope(endpoint_label, db_payload, contract);
        }
    }
    not_measured_response(state, upstream_path, &outcome, contract)
}

pub(super) async fn proxy_governance_get_with_fallback_or_db<F, Fut>(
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

pub(super) async fn api_governance_summary(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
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
                gov_repo::fetch_rules_filtered(
                    &state.db,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    Some(20),
                    None
                ),
                gov_repo::fetch_rules_findings_summary(&state.db),
                gov_repo::fetch_promotion_gates(&state.db, None, None),
                gov_repo::fetch_workflows(&state.db, None, None),
                gov_repo::fetch_trust_routing(&state.db, None),
            );
            if is_repo_measured(&onto) || is_repo_measured(&rules) {
                return postgres_measured_envelope(
                    "/api/v1/governance/summary",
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
        "endpoint": "/api/v1/governance/summary",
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

pub(super) async fn fetch_live_shield_outcomes(
    state: &AppState,
    headers: &HeaderMap,
) -> Option<std::collections::HashMap<String, gov_repo::SubscriptionShieldLiveRuleOutcome>> {
    let auth = extract_auth(headers);
    let outcome = state
        .upstream
        .get_json(
            "/api/v1/operator/security/subscription-shield/rule-outcomes",
            auth,
        )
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

/// Joins the activation and mode filters into the one filter the rule list reads.
fn combined_activation_filter(
    activation: Option<&str>,
    mode: Option<&str>,
    observe_only: bool,
) -> Option<String> {
    let given = |v: Option<&str>| {
        v.map(|raw| raw.trim().to_string())
            .filter(|t| !t.is_empty() && !t.eq_ignore_ascii_case("all"))
    };
    let mode = given(mode).map(|m| {
        observe_only
            .then(|| gov_repo::observe_only_activation_filter(&m))
            .flatten()
            .map_or_else(|| format!("mode:{m}"), str::to_string)
    });
    match (given(activation), mode) {
        (Some(a), Some(m)) => Some(format!("{a}|{m}")),
        (a, m) => a.or(m),
    }
}

pub(super) async fn api_governance_rules(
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
    let orig_param = params.get("origin").map(String::as_str);
    let fw_param = params
        .get("framework")
        .or_else(|| params.get("source"))
        .map(String::as_str);
    let act_param = params.get("activation_state").map(String::as_str);
    let mode_param = params.get("mode").map(String::as_str);
    let observe_only = state.stencil.is_watermark_free_lite();
    let is_sub_shield_query = orig_param.is_some_and(|v| {
        let low = v.trim().to_ascii_lowercase();
        low == "subscription-shield" || low == "subscription shield"
    }) || fw_param.is_some_and(|v| {
        let low = v.trim().to_ascii_lowercase();
        low == "subscription-shield" || low == "subscription shield"
    }) || act_param
        .is_some_and(|v| v.eq_ignore_ascii_case("locked_constitutional_floor"));
    let requires_pg_local_filter = act_param.is_some_and(|v| {
        let low = v.trim().to_ascii_lowercase();
        !low.is_empty() && low != "all"
    }) || mode_param.is_some_and(|v| {
        let low = v.trim().to_ascii_lowercase();
        !low.is_empty() && low != "all"
    });
    if is_sub_shield_query && state.db.is_configured() {
        let search = params
            .get("search")
            .or_else(|| params.get("q"))
            .map(String::as_str);
        let sev = params.get("severity").map(String::as_str);
        let lim = query_usize(&params, "limit");
        let off = query_usize(&params, "offset");
        let live_outcomes = fetch_live_shield_outcomes(&state, &headers).await;
        let combined_act = combined_activation_filter(act_param, mode_param, observe_only);
        let mut db_payload = gov_repo::fetch_subscription_shield_rules_fast(
            &db,
            combined_act.as_deref(),
            search,
            sev,
            lim,
            off,
            summary_only,
            live_outcomes.as_ref(),
        )
        .await;
        if observe_only {
            gov_repo::apply_observe_only_modes(&mut db_payload);
        }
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
                            endpoint: "/api/v1/governance/rules".to_string(),
                            payload: db_payload.clone(),
                        },
                    );
                }
            }
            return postgres_measured_envelope("/api/v1/governance/rules", db_payload, contract);
        }
    }
    let _ = requires_pg_local_filter;
    let outcome = if state.db.is_configured() {
        crate::upstream::UpstreamOutcome {
            reachable: false,
            status: 0,
            payload: None,
        }
    } else {
        state.upstream.get_json(&path, auth).await
    };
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
        let act_state_raw = params.get("activation_state").map(String::as_str);
        let mode_raw = params.get("mode").map(String::as_str);
        let combined_act = combined_activation_filter(act_state_raw, mode_raw, observe_only);
        let sev = params.get("severity").map(String::as_str);
        let cat = params.get("category").map(String::as_str);
        let orig = params.get("origin").map(String::as_str);
        let fw = params
            .get("framework")
            .or_else(|| params.get("source"))
            .map(String::as_str);
        let lim = query_usize(&params, "limit");
        let off = query_usize(&params, "offset");
        let live_outcomes = None;
        let mut db_payload = gov_repo::fetch_rules_filtered_view_with_outcomes(
            &db,
            combined_act.as_deref(),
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
        if observe_only {
            gov_repo::apply_observe_only_modes(&mut db_payload);
        }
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
                            endpoint: "/api/v1/governance/rules".to_string(),
                            payload: db_payload.clone(),
                        },
                    );
                }
            }
            return postgres_measured_envelope("/api/v1/governance/rules", db_payload, contract);
        }
    }
    not_measured_response(&state, &path, &outcome, contract)
}

#[cfg(test)]
mod governance_auth_tests {
    use super::*;

    #[test]
    fn a_mode_filter_joins_the_activation_filter_and_follows_the_edition() {
        let join = |a, m, lite| combined_activation_filter(a, m, lite);
        assert_eq!(join(Some("all"), Some("all"), false), None);
        assert_eq!(join(Some("mandatory"), None, false).as_deref(), Some("mandatory"));
        assert_eq!(
            join(Some("mandatory"), Some("enforce"), false).as_deref(),
            Some("mandatory|mode:enforce")
        );
        assert_eq!(join(None, Some("Shadow"), true).as_deref(), Some("enabled"));
        assert_eq!(join(None, Some("Enforce"), true).as_deref(), Some("enabled|disabled"));
        assert_eq!(join(None, Some("Disabled"), true).as_deref(), Some("mode:Disabled"));
    }

    #[tokio::test]
    async fn governance_mutation_auth_fails_closed_cryptographically_and_uses_english_errors() {
        let mut forged = HeaderMap::new();
        forged.insert(
            header::AUTHORIZATION,
            axum::http::HeaderValue::from_static("Bearer forged-jwt"),
        );
        let expected = "gov-mutation-control-token-2026";
        let contributor = crate::mutation_auth::MutationAuthPolicy::strict_contributor();
        let approver = crate::mutation_auth::MutationAuthPolicy::deciding_approver();

        let Err(err_forged) =
            verify_governance_mutation_auth_with_config(&forged, true, Some(expected), contributor).await
        else {
            panic!("forged bearer token must fail closed when control token is configured");
        };
        assert_eq!(err_forged.0, StatusCode::UNAUTHORIZED);
        let msg = err_forged
            .1
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("");
        assert!(msg.is_ascii(), "runtime error must be canonical English: {msg}");

        let mut wrong_tok = HeaderMap::new();
        wrong_tok.insert(
            HEADER_OPERATOR_TOKEN,
            axum::http::HeaderValue::from_static("wrong-control-token-0000"),
        );
        let Err(err_wrong) =
            verify_governance_mutation_auth_with_config(&wrong_tok, true, Some(expected), contributor).await
        else {
            panic!("wrong control token must return 403");
        };
        assert_eq!(err_wrong.0, StatusCode::FORBIDDEN);

        let mut valid_tok = HeaderMap::new();
        valid_tok.insert(
            HEADER_OPERATOR_TOKEN,
            axum::http::HeaderValue::from_static(expected),
        );
        valid_tok.insert("x-fdai-actor", axum::http::HeaderValue::from_static("ops-lead@corp"));
        let Ok(actor) =
            verify_governance_mutation_auth_with_config(&valid_tok, true, Some(expected), contributor).await
        else {
            panic!("valid constant-time control token must succeed");
        };
        assert_eq!(actor, "service:ops-lead@corp");
        let Err(err_approver) =
            verify_governance_mutation_auth_with_config(&valid_tok, true, Some(expected), approver).await
        else {
            panic!("the shared token must not grant an exemption or promote a rule");
        };
        assert_eq!(err_approver.0, StatusCode::FORBIDDEN);

        let Err(err_unconfigured) =
            verify_governance_mutation_auth_with_config(&forged, true, None, contributor).await
        else {
            panic!("DB-configured governance mutation without authenticator must fail closed");
        };
        assert!(matches!(
            err_unconfigured.0,
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN | StatusCode::SERVICE_UNAVAILABLE
        ));
    }
}
