//! Single Credential-Holding Governed Telemetry Query Gateway (`core-control-plane`).
//!
//! Enforces Wave 1 invariants before any provider I/O:
//! - Approved tenant/subscription/RG envelope + fixed official host allowlist (Discovery != Authority)
//! - Persistent operator denial ledger (`telemetry_permission_decision_ledger`), strictly separating
//!   human denials from transient HTTP 401/429/5xx failures
//! - Pre-query L0-L4 privacy governance (positive L1 projection, k-anonymity L2, fail-closed L3)
//! - Deterministic `QueryMode::ReviewedRecipe` & `QueryMode::SchemaAst` KQL compilation/validation
//! - HTTP 200 `PartialError` detection, post-read `UntrustedLogPayload` redaction, and durable
//!   `telemetry_query_receipt` persistence (no raw PII stored).
#![deny(clippy::all)]

use fdai_domain_core::telemetry_governance::{
    apply_monotonic_privacy_downgrade, classify_source_privacy, compile_schema_ast_kql,
    compute_permission_fingerprint, evaluate_permission_suppression,
    is_transient_non_denial_http_status, is_valid_canonical_arm_resource_id,
    load_embedded_telemetry_privacy_policy, parse_log_analytics_response_health_with_limit,
    pseudonymize_with_session_key, redact_untrusted_log_payload, resolve_cross_rg_query_route,
    suppress_small_cohorts, AuthorizedScopeEnvelope, CrossRgQueryRoute, DenialDisposition,
    PermissionDecisionRecord, PermissionSuppressionOutcome, PrivacyAccessLevel, QueryMode,
    SchemaAstKqlSpec, ScopeMembership, TelemetryBackendKind, TelemetryPlanTier,
};
use fdai_http_runtime::axum::{
    extract::{DefaultBodyLimit, State},
    http::{header, HeaderMap, StatusCode},
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use fdai_http_runtime::http_body_util::{BodyExt as _, Full, Limited};
use fdai_http_runtime::hyper::{body::Bytes, Method, Request};
use fdai_http_runtime::hyper_rustls::{HttpsConnector, HttpsConnectorBuilder};
use fdai_http_runtime::hyper_util::{
    client::legacy::{connect::HttpConnector, Client},
    rt::TokioExecutor,
};
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgConnectionConfig, PgWireClient};
use fdai_http_runtime::ring::digest::{digest, SHA256};
use fdai_http_runtime::serde::{Deserialize, Serialize};
use fdai_http_runtime::serde_json::{self, json, Value};
use fdai_http_runtime::{
    format_utc_rfc3339_now, AuthError, KeylessAzureAdapter, OperatorAuthenticator, OperatorRole,
};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::{RwLock, Semaphore};

static RECEIPT_SEQ: AtomicU64 = AtomicU64::new(1);
static SHARED_HTTPS_CLIENT: OnceLock<Client<HttpsConnector<HttpConnector>, Full<Bytes>>> =
    OnceLock::new();

pub const POLICY_REVISION_DEFAULT: &str = "2026-12-01.1";
const LOG_ANALYTICS_API_ORIGIN: &str = "https://api.loganalytics.io";
const LOG_ANALYTICS_SCOPE: &str = "https://api.loganalytics.io/";
const GATEWAY_HTTP_TIMEOUT_SECS: u64 = 12;
const GATEWAY_MAX_RESPONSE_BYTES: usize = 2 * 1024 * 1024;
const TOKEN_CACHE_TTL: Duration = Duration::from_secs(25 * 60);
const TOKEN_EXPIRY_SAFETY_MARGIN_SECS: i64 = 120;
const MAX_L2_BUDGET_TRACKER_ENTRIES: usize = 4_096;
const MAX_CONCURRENT_QUERIES_PER_WORKSPACE: usize = 4;

pub(crate) fn shared_https_client() -> &'static Client<HttpsConnector<HttpConnector>, Full<Bytes>> {
    SHARED_HTTPS_CLIENT.get_or_init(|| {
        let https = HttpsConnectorBuilder::new()
            .with_webpki_roots()
            .https_only()
            .enable_http1()
            .build();
        Client::builder(TokioExecutor::new()).build::<_, Full<Bytes>>(https)
    })
}

#[derive(Clone, Debug)]
pub struct TelemetryGatewayConfig {
    pub database_url: Option<String>,
    pub policy_revision: String,
    pub role_assignment_etag: String,
    pub envelope: AuthorizedScopeEnvelope,
    pub default_workspace_id: Option<String>,
}

impl TelemetryGatewayConfig {
    #[must_use]
    pub fn from_env() -> Self {
        let database_url = std::env::var("FDAI_DATABASE_URL")
            .ok()
            .or_else(|| std::env::var("FDAI_STATE_STORE_DSN").ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        let policy_revision = std::env::var("FDAI_TELEMETRY_POLICY_REVISION")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| String::from(POLICY_REVISION_DEFAULT));

        let role_assignment_etag = std::env::var("FDAI_AZURE_ROLE_ASSIGNMENT_ETAG")
            .ok()
            .map(|s| s.trim().to_string())
            .unwrap_or_default();

        let tenant_id = std::env::var("AZURE_TENANT_ID")
            .ok()
            .map(|s| s.trim().to_string())
            .unwrap_or_default();

        let mut approved_subscriptions = BTreeSet::new();
        for key in [
            "FDAI_AZURE_SUBSCRIPTION_IDS",
            "FDAI_AZURE_SUBSCRIPTION_ID",
            "AZURE_SUBSCRIPTION_ID",
            "FDAI_AZURE_READER_SUBSCRIPTION_ID",
        ] {
            if let Ok(raw) = std::env::var(key) {
                for tok in raw.split([',', ';', ' ']) {
                    let clean = tok.trim();
                    if !clean.is_empty() {
                        approved_subscriptions.insert(clean.to_ascii_lowercase());
                    }
                }
            }
        }

        let mut authorized_resource_groups = BTreeSet::new();
        if let Ok(raw) = std::env::var("FDAI_AZURE_RESOURCE_GROUP_SCOPES") {
            for tok in raw.split([',', ';']) {
                let clean = tok.trim();
                if !clean.is_empty() {
                    authorized_resource_groups.insert(clean.to_ascii_lowercase());
                }
            }
        }

        let mut enrolled_oss_origins = BTreeSet::new();
        if let Ok(raw) = std::env::var("FDAI_ENROLLED_OSS_ORIGINS") {
            for tok in raw.split([',', ';']) {
                let clean = tok.trim().trim_end_matches('/');
                if clean.starts_with("https://") {
                    enrolled_oss_origins.insert(clean.to_ascii_lowercase());
                }
            }
        }

        let default_workspace_id = std::env::var("FDAI_MONITOR_WORKSPACE_ID")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        Self {
            database_url,
            policy_revision,
            role_assignment_etag,
            envelope: AuthorizedScopeEnvelope {
                tenant_id,
                approved_subscriptions,
                authorized_resource_groups,
                enrolled_oss_origins,
            },
            default_workspace_id,
        }
    }
}

#[derive(Clone, Debug)]
struct CachedToken {
    token: String,
    expires_at: Instant,
}

#[derive(Clone)]
pub struct TelemetryGatewayState {
    config: Arc<TelemetryGatewayConfig>,
    token_cache: Arc<RwLock<Option<CachedToken>>>,
    /// Server-enforced L2 aggregate query budget per `(principal, table, scope)` within a 1h window.
    l2_budget_tracker: Arc<RwLock<BTreeMap<String, (u32, Instant)>>>,
    /// Per-workspace bounded concurrency semaphores (max 4 concurrent queries per workspace).
    workspace_semaphores: Arc<RwLock<BTreeMap<String, Arc<Semaphore>>>>,
    /// Ephemeral process-scoped session HMAC key for L1 pseudonymization (never persisted).
    session_hmac_key: Arc<[u8; 32]>,
}

impl TelemetryGatewayState {
    #[must_use]
    pub fn from_env() -> Self {
        Self::new(TelemetryGatewayConfig::from_env())
    }

    #[must_use]
    pub fn new(config: TelemetryGatewayConfig) -> Self {
        let seed = format!(
            "fdai-session-hmac|{}|{}|{}",
            std::process::id(),
            current_unix_secs(),
            config.policy_revision
        );
        let d = digest(&SHA256, seed.as_bytes());
        let mut key = [0u8; 32];
        key.copy_from_slice(d.as_ref());
        Self {
            config: Arc::new(config),
            token_cache: Arc::new(RwLock::new(None)),
            l2_budget_tracker: Arc::new(RwLock::new(BTreeMap::new())),
            workspace_semaphores: Arc::new(RwLock::new(BTreeMap::new())),
            session_hmac_key: Arc::new(key),
        }
    }

    #[must_use]
    pub(crate) fn config(&self) -> &TelemetryGatewayConfig {
        &self.config
    }

    pub(crate) async fn acquire_scoped_token(&self, scope: &str) -> Result<String, String> {
        let adapter = KeylessAzureAdapter::try_new(None).map_err(String::from)?;
        let imds_override = std::env::var("FDAI_AZURE_IMDS_ENDPOINT").ok();
        adapter
            .acquire_bearer_token(scope, imds_override.as_deref())
            .await
            .map_err(|e| format!("azure scoped token unavailable ({scope}): {e}"))
    }

    pub(crate) async fn consume_server_l2_budget(
        &self,
        principal: &str,
        table_name: &str,
        target_scope: &str,
    ) -> u32 {
        let key = format!(
            "{}|{}|{}",
            principal.trim().to_ascii_lowercase(),
            table_name.trim().to_ascii_lowercase(),
            target_scope.trim().to_ascii_lowercase()
        );
        let now = Instant::now();
        let mut map = self.l2_budget_tracker.write().await;
        map.retain(|_, (_, started)| now.duration_since(*started) < Duration::from_secs(3600));
        if map.len() >= MAX_L2_BUDGET_TRACKER_ENTRIES && !map.contains_key(&key) {
            if let Some(oldest_k) = map
                .iter()
                .min_by_key(|(_, (_, ts))| *ts)
                .map(|(k, _)| k.clone())
            {
                map.remove(&oldest_k);
            }
        }
        let entry = map.entry(key).or_insert((0, now));
        let idx = entry.0;
        entry.0 = entry.0.saturating_add(1);
        idx
    }

    async fn workspace_semaphore(&self, ws_key: &str) -> Arc<Semaphore> {
        let norm = ws_key.trim().to_ascii_lowercase();
        if let Some(sem) = self.workspace_semaphores.read().await.get(&norm).cloned() {
            return sem;
        }
        let mut guard = self.workspace_semaphores.write().await;
        Arc::clone(
            guard
                .entry(norm)
                .or_insert_with(|| Arc::new(tokio::sync::Semaphore::new(MAX_CONCURRENT_QUERIES_PER_WORKSPACE))),
        )
    }

    async fn acquire_log_analytics_token(&self, force_refresh: bool) -> Result<String, String> {
        if !force_refresh {
            let guard = self.token_cache.read().await;
            if let Some(cached) = guard.as_ref() {
                if Instant::now() < cached.expires_at {
                    return Ok(cached.token.clone());
                }
            }
        } else {
            *self.token_cache.write().await = None;
        }
        let adapter = KeylessAzureAdapter::try_new(None).map_err(String::from)?;
        let imds_override = std::env::var("FDAI_AZURE_IMDS_ENDPOINT").ok();
        let token = adapter
            .acquire_bearer_token(LOG_ANALYTICS_SCOPE, imds_override.as_deref())
            .await
            .map_err(|e| format!("log analytics token unavailable: {e}"))?;
        let ttl = compute_jwt_cache_ttl(&token, current_unix_secs());
        if !ttl.is_zero() {
            let mut guard = self.token_cache.write().await;
            *guard = Some(CachedToken {
                token: token.clone(),
                expires_at: Instant::now() + ttl,
            });
        }
        Ok(token)
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct TelemetryQueryRequest {
    pub query_mode: String,
    pub workspace_id: Option<String>,
    pub workspace_arm_id: Option<String>,
    pub resource_arm_id: Option<String>,
    pub table_name: String,
    #[serde(default)]
    pub is_catalog_known: bool,
    #[serde(default)]
    pub plan_tier: Option<String>,
    #[serde(default)]
    pub lookback_minutes: Option<u32>,
    #[serde(default)]
    pub project_columns: Vec<String>,
    #[serde(default)]
    pub aggregate_by_dimensions: Vec<String>,
    #[serde(default)]
    pub time_bin_minutes: Option<u32>,
    #[serde(default)]
    pub limit_rows: Option<u32>,
    #[serde(default)]
    pub resource_tags: BTreeMap<String, String>,
    #[serde(default)]
    pub column_names: Vec<String>,
    #[serde(default)]
    pub workspace_requires_workspace_permissions: bool,
    #[serde(default)]
    pub incident_id: Option<String>,
    #[serde(default)]
    pub investigation_l2_query_index: u32,
    #[serde(default)]
    pub dry_run: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct TelemetryQueryResponse {
    pub execution_authority: bool,
    pub receipt_id: String,
    pub query_mode: String,
    pub backend: String,
    pub privacy_level: String,
    pub outcome_code: String,
    pub compiled_kql: Option<String>,
    pub row_count: usize,
    pub partial_error: bool,
    pub truncated: bool,
    pub redactions_applied: usize,
    pub cohorts_suppressed_k_anonymity: bool,
    pub retry_after_secs: Option<u64>,
    pub unredactable_routed_to_hil: bool,
    pub duration_ms: u64,
    pub rows: Vec<Value>,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct PermissionDecisionRequest {
    pub principal_id: String,
    pub scope_arm_id: String,
    pub target_backend: String,
    #[serde(default)]
    pub actions: Vec<String>,
    #[serde(default)]
    pub data_classification: Option<String>,
    pub disposition: String,
    #[serde(default)]
    pub downgraded_mode: Option<String>,
    #[serde(default)]
    pub block_narrower_requests: bool,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub incident_id: Option<String>,
    #[serde(default)]
    pub ttl_seconds: Option<i64>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct PermissionRevokeRequest {
    pub permission_fingerprint: String,
    #[serde(default)]
    pub reason: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct SchemaRefreshRequest {
    pub workspace_id: String,
}

pub fn build_telemetry_gateway_routes(state: TelemetryGatewayState) -> Router {
    Router::new()
        .route("/internal/telemetry/gateway/status", get(handle_gateway_status))
        .route("/internal/telemetry/query", post(handle_governed_query))
        .route(
            "/internal/telemetry/permissions/decisions",
            get(handle_list_permission_decisions),
        )
        .route(
            "/internal/telemetry/permissions/decide",
            post(handle_record_permission_decision),
        )
        .route(
            "/internal/telemetry/permissions/revoke",
            post(handle_revoke_permission_decision),
        )
        .route(
            "/internal/telemetry/schema/refresh",
            post(handle_schema_refresh),
        )
        .layer(DefaultBodyLimit::max(64 * 1024))
        .with_state(state)
}

pub(crate) async fn authenticate_roles(
    headers: &HeaderMap,
    required: &[OperatorRole],
) -> Result<String, (StatusCode, Json<Value>)> {
    authenticate_roles_with_role(headers, required)
        .await
        .map(|(sub, _)| sub)
}

pub(crate) async fn authenticate_roles_with_role(
    headers: &HeaderMap,
    required: &[OperatorRole],
) -> Result<(String, &'static str), (StatusCode, Json<Value>)> {
    let auth = OperatorAuthenticator::from_env().map_err(|err| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({
                "status": "auth_unavailable",
                "execution_authority": false,
                "error": err
            })),
        )
    })?;
    let auth_header = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok());
    let verified = auth.require_any(auth_header, required).await.map_err(|err| {
        let status = match err {
            AuthError::Unauthenticated(_) => StatusCode::UNAUTHORIZED,
            AuthError::Forbidden(_) => StatusCode::FORBIDDEN,
        };
        (
            status,
            Json(json!({
                "status": "denied",
                "execution_authority": false,
                "error": err.message()
            })),
        )
    })?;
    let role_str = if verified.principal.roles.contains(&OperatorRole::Owner) {
        "owner"
    } else if verified.principal.roles.contains(&OperatorRole::Approver) {
        "approver"
    } else if verified.principal.roles.contains(&OperatorRole::Contributor) {
        "contributor"
    } else {
        "reader"
    };
    Ok((verified.principal.subject_id, role_str))
}

async fn handle_gateway_status(
    State(state): State<TelemetryGatewayState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    if let Err(err) = authenticate_roles(
        &headers,
        &[
            OperatorRole::Reader,
            OperatorRole::Contributor,
            OperatorRole::Approver,
            OperatorRole::Owner,
        ],
    )
    .await
    {
        return err.into_response();
    }
    let mut cached_tables = 0i64;
    let mut active_denials = 0i64;
    let mut recent_receipts = 0i64;

    if let Some(dsn) = state.config.database_url.as_deref() {
        if let Ok(cfg) = PgConnectionConfig::from_dsn(dsn) {
            if let Ok(mut client) = PgWireClient::connect(&cfg).await {
                if let Ok(res) = client
                    .simple_query(
                        "SELECT \
                         (SELECT COUNT(*) FROM telemetry_workspace_schema_cache WHERE expires_at > NOW()), \
                         (SELECT COUNT(*) FROM telemetry_permission_decision_ledger WHERE disposition IN ('deny_permanent','deny_until_ttl','deny_with_downgrade','deny_once')), \
                         (SELECT COUNT(*) FROM telemetry_query_receipt WHERE recorded_at >= NOW() - INTERVAL '24 hours')",
                    )
                    .await
                {
                    if let Some(row) = res.rows.first() {
                        cached_tables = row.first().and_then(|v| v.as_deref()).and_then(|s| s.parse().ok()).unwrap_or(0);
                        active_denials = row.get(1).and_then(|v| v.as_deref()).and_then(|s| s.parse().ok()).unwrap_or(0);
                        recent_receipts = row.get(2).and_then(|v| v.as_deref()).and_then(|s| s.parse().ok()).unwrap_or(0);
                    }
                }
                let _ = client.terminate().await;
            }
        }
    }

    (
        StatusCode::OK,
        Json(json!({
            "status": "ready",
            "execution_authority": false,
            "policy_revision": state.config.policy_revision,
            "approved_subscription_count": state.config.envelope.approved_subscriptions.len(),
            "rg_scoped": !state.config.envelope.authorized_resource_groups.is_empty(),
            "authorized_rg_count": state.config.envelope.authorized_resource_groups.len(),
            "enrolled_oss_origin_count": state.config.envelope.enrolled_oss_origins.len(),
            "default_workspace_configured": state.config.default_workspace_id.is_some(),
            "cached_schema_tables": cached_tables,
            "active_permission_denials": active_denials,
            "receipts_24h": recent_receipts,
            "supported_query_modes": ["reviewed_recipe", "schema_ast"],
            "deferred_query_modes": ["guarded_adhoc"]
        })),
    )
        .into_response()
}

async fn handle_governed_query(
    State(state): State<TelemetryGatewayState>,
    headers: HeaderMap,
    Json(req): Json<TelemetryQueryRequest>,
) -> impl IntoResponse {
    let caller_principal = match authenticate_roles(
        &headers,
        &[
            OperatorRole::Reader,
            OperatorRole::Contributor,
            OperatorRole::Approver,
            OperatorRole::Owner,
        ],
    )
    .await
    {
        Ok(sub) => sub,
        Err(err) => return err.into_response(),
    };
    let resp = execute_governed_query(&state, &caller_principal, &req).await;
    (StatusCode::OK, Json(resp)).into_response()
}

#[allow(clippy::too_many_arguments)]
fn empty_gateway_response(
    receipt_id: String,
    query_mode: &str,
    backend: &str,
    privacy_level: &str,
    outcome_code: &str,
    compiled_kql: Option<String>,
    duration_ms: u64,
    retry_after_secs: Option<u64>,
    detail: Option<String>,
) -> TelemetryQueryResponse {
    TelemetryQueryResponse {
        execution_authority: false,
        receipt_id,
        query_mode: query_mode.to_string(),
        backend: backend.to_string(),
        privacy_level: privacy_level.to_string(),
        outcome_code: outcome_code.to_string(),
        compiled_kql,
        row_count: 0,
        partial_error: false,
        truncated: false,
        redactions_applied: 0,
        cohorts_suppressed_k_anonymity: false,
        retry_after_secs,
        unredactable_routed_to_hil: false,
        duration_ms,
        rows: Vec::new(),
        detail,
    }
}

pub async fn execute_governed_query(
    state: &TelemetryGatewayState,
    caller_principal: &str,
    req: &TelemetryQueryRequest,
) -> TelemetryQueryResponse {
    let started = Instant::now();
    let seq = RECEIPT_SEQ.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let receipt_id = format!(
        "tqr-{}-{}",
        seq,
        &sha256_hex_str(&format!(
            "{nanos}|{seq}|{caller_principal}|{}|{}",
            req.table_name,
            req.workspace_id.as_deref().unwrap_or("")
        ))[..16]
    );
    let lookback_req = req.lookback_minutes.unwrap_or(30);

    let mode = match req.query_mode.trim().to_ascii_lowercase().as_str() {
        "reviewed_recipe" => {
            if !is_reviewed_recipe_allowed(&req.table_name) {
                return record_and_return(
                    state,
                    caller_principal,
                    empty_gateway_response(
                        receipt_id,
                        "reviewed_recipe",
                        TelemetryBackendKind::AzureLogAnalytics.as_str(),
                        "L3",
                        "reviewed_recipe_not_in_allowlist",
                        None,
                        started.elapsed().as_millis() as u64,
                        None,
                        Some(String::from("Table is not in the reviewed recipe allowlist.")),
                    ),
                    "unspecified",
                    lookback_req,
                )
                .await;
            }
            QueryMode::ReviewedRecipe
        }
        "schema_ast" => QueryMode::SchemaAst,
        "guarded_adhoc" => {
            return record_and_return(
                state,
                caller_principal,
                empty_gateway_response(
                    receipt_id,
                    "guarded_adhoc",
                    TelemetryBackendKind::AzureLogAnalytics.as_str(),
                    "L3",
                    "guarded_adhoc_deferred_to_wave3",
                    None,
                    started.elapsed().as_millis() as u64,
                    None,
                    Some(String::from(
                        "Wave 1 permits reviewed_recipe and schema_ast only; guarded_adhoc ships in Wave 3.",
                    )),
                ),
                req.workspace_arm_id
                    .as_deref()
                    .or(req.resource_arm_id.as_deref())
                    .unwrap_or("unspecified"),
                lookback_req,
            )
            .await;
        }
        _ => {
            return record_and_return(
                state,
                caller_principal,
                empty_gateway_response(
                    receipt_id,
                    &req.query_mode,
                    TelemetryBackendKind::AzureLogAnalytics.as_str(),
                    "L3",
                    "unsupported_query_mode",
                    None,
                    started.elapsed().as_millis() as u64,
                    None,
                    Some(String::from("Unknown query_mode rejected fail-closed.")),
                ),
                "unspecified",
                lookback_req,
            )
            .await;
        }
    };

    // 1. Validate workspace_id and canonical resource_arm_id formats strictly.
    let resolved_ws_id = req
        .workspace_id
        .as_deref()
        .or(state.config.default_workspace_id.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(ws) = resolved_ws_id {
        if !is_valid_workspace_id(ws) {
            return record_and_return(
                state,
                caller_principal,
                empty_gateway_response(
                    receipt_id,
                    mode.as_str(),
                    TelemetryBackendKind::AzureLogAnalytics.as_str(),
                    "L3",
                    "invalid_workspace_id",
                    None,
                    started.elapsed().as_millis() as u64,
                    None,
                    Some(String::from("Malformed workspace_id rejected fail-closed.")),
                ),
                ws,
                lookback_req,
            )
            .await;
        }
    }
    if let Some(res_arm) = req.resource_arm_id.as_deref() {
        if !is_valid_canonical_arm_resource_id(res_arm) {
            return record_and_return(
                state,
                caller_principal,
                empty_gateway_response(
                    receipt_id,
                    mode.as_str(),
                    TelemetryBackendKind::AzureLogAnalytics.as_str(),
                    "L3",
                    "invalid_resource_arm_id_path",
                    None,
                    started.elapsed().as_millis() as u64,
                    None,
                    Some(String::from(
                        "resource_arm_id failed canonical ARM resource ID validation.",
                    )),
                ),
                "invalid_resource_arm_id",
                lookback_req,
            )
            .await;
        }
    }

    // Resolve canonical workspace ARM ID from server inventory when DB is configured.
    // Fail-closed if DB is active and workspace_id cannot be mapped to a canonical ARM ID.
    let canonical_ws_arm: Option<String> = if let Some(ws) = resolved_ws_id {
        if state.config.database_url.is_some() {
            match resolve_workspace_arm_from_pg(state, ws).await {
                Ok(Some(found)) => Some(found),
                Ok(None) => {
                    return record_and_return(
                        state,
                        caller_principal,
                        empty_gateway_response(
                            receipt_id,
                            mode.as_str(),
                            TelemetryBackendKind::AzureLogAnalytics.as_str(),
                            "L3",
                            "workspace_arm_resolution_required_fail_closed",
                            None,
                            started.elapsed().as_millis() as u64,
                            None,
                            Some(String::from(
                                "Workspace customerId could not be resolved to an observed ARM resource ID.",
                            )),
                        ),
                        ws,
                        lookback_req,
                    )
                    .await;
                }
                Err(err) => {
                    return record_and_return(
                        state,
                        caller_principal,
                        empty_gateway_response(
                            receipt_id,
                            mode.as_str(),
                            TelemetryBackendKind::AzureLogAnalytics.as_str(),
                            "L3",
                            "workspace_resolution_failed_closed",
                            None,
                            started.elapsed().as_millis() as u64,
                            None,
                            Some(err),
                        ),
                        ws,
                        lookback_req,
                    )
                    .await;
                }
            }
        } else {
            // In stateless unit tests without PG, require an explicit canonical ARM ID (never bypass).
            req.workspace_arm_id
                .as_deref()
                .filter(|s| is_valid_canonical_arm_resource_id(s))
                .map(ToOwned::to_owned)
        }
    } else {
        None
    };

    // Fail-closed when neither canonical workspace ARM ID nor canonical resource ARM ID is present.
    if canonical_ws_arm.is_none() && req.resource_arm_id.is_none() {
        return record_and_return(
            state,
            caller_principal,
            empty_gateway_response(
                receipt_id,
                mode.as_str(),
                TelemetryBackendKind::AzureLogAnalytics.as_str(),
                "L3",
                "workspace_arm_resolution_required_fail_closed",
                None,
                started.elapsed().as_millis() as u64,
                None,
                Some(String::from(
                    "Canonical workspace or resource ARM ID is required for envelope authorization.",
                )),
            ),
            resolved_ws_id.unwrap_or("unspecified"),
            lookback_req,
        )
        .await;
    }

    // Server-derived workspace access-control mode (never trust caller downgrade to false).
    let server_ws_perm_required = if let Some(ws) = resolved_ws_id {
        if state.config.database_url.is_some() {
            match resolve_workspace_requires_ws_perm_from_pg(state, ws).await {
                Ok(v) => v || req.workspace_requires_workspace_permissions,
                Err(err) => {
                    return record_and_return(
                        state,
                        caller_principal,
                        empty_gateway_response(
                            receipt_id,
                            mode.as_str(),
                            TelemetryBackendKind::AzureLogAnalytics.as_str(),
                            "L3",
                            "workspace_resolution_failed_closed",
                            None,
                            started.elapsed().as_millis() as u64,
                            None,
                            Some(err),
                        ),
                        ws,
                        lookback_req,
                    )
                    .await;
                }
            }
        } else {
            req.workspace_requires_workspace_permissions
        }
    } else {
        true
    };

    let mut backend = TelemetryBackendKind::AzureLogAnalytics;
    let target_scope = canonical_ws_arm
        .as_deref()
        .or(req.resource_arm_id.as_deref())
        .or(resolved_ws_id)
        .unwrap_or("unspecified")
        .to_string();

    if let (Some(res_arm), Some(ws_arm)) = (req.resource_arm_id.as_deref(), canonical_ws_arm.as_deref()) {
        match resolve_cross_rg_query_route(
            res_arm,
            ws_arm,
            &state.config.envelope,
            server_ws_perm_required,
        ) {
            CrossRgQueryRoute::WorkspaceDirect => {}
            CrossRgQueryRoute::ResourceCentricFallback => {
                backend = TelemetryBackendKind::AzureResourceCentricLogs;
            }
            CrossRgQueryRoute::CrossRgWorkspacePermissionRequired => {
                return record_and_return(
                    state,
                    caller_principal,
                    empty_gateway_response(
                        receipt_id,
                        mode.as_str(),
                        backend.as_str(),
                        "L3",
                        "cross_rg_workspace_permission_required",
                        None,
                        started.elapsed().as_millis() as u64,
                        None,
                        Some(String::from(
                            "Target Log Analytics workspace is outside authorized RG scope and requires workspace permissions.",
                        )),
                    ),
                    &target_scope,
                    lookback_req,
                )
                .await;
            }
            CrossRgQueryRoute::ResourceOutsideAuthorizedRgBoundary => {
                return record_and_return(
                    state,
                    caller_principal,
                    empty_gateway_response(
                        receipt_id,
                        mode.as_str(),
                        backend.as_str(),
                        "L3",
                        "resource_outside_authorized_rg_boundary",
                        None,
                        started.elapsed().as_millis() as u64,
                        None,
                        Some(String::from(
                            "Target resource is outside the authorized RG scope envelope.",
                        )),
                    ),
                    &target_scope,
                    lookback_req,
                )
                .await;
            }
            CrossRgQueryRoute::OutsideApprovedSubscription => {
                return record_and_return(
                    state,
                    caller_principal,
                    empty_gateway_response(
                        receipt_id,
                        mode.as_str(),
                        backend.as_str(),
                        "L3",
                        "outside_approved_subscription_envelope",
                        None,
                        started.elapsed().as_millis() as u64,
                        None,
                        Some(String::from(
                            "Target resource is outside the approved subscription envelope.",
                        )),
                    ),
                    &target_scope,
                    lookback_req,
                )
                .await;
            }
        }
    } else if let Some(ws_arm) = canonical_ws_arm.as_deref() {
        if state.config.envelope.check_arm_scope(ws_arm) != ScopeMembership::InsideEnvelope {
            return record_and_return(
                state,
                caller_principal,
                empty_gateway_response(
                    receipt_id,
                    mode.as_str(),
                    backend.as_str(),
                    "L3",
                    "workspace_outside_approved_envelope",
                    None,
                    started.elapsed().as_millis() as u64,
                    None,
                    Some(String::from(
                        "Workspace ARM ID is outside the approved tenant/subscription/RG envelope.",
                    )),
                ),
                ws_arm,
                lookback_req,
            )
            .await;
        }
    } else if let Some(res_arm) = req.resource_arm_id.as_deref() {
        if state.config.envelope.check_arm_scope(res_arm) != ScopeMembership::InsideEnvelope {
            return record_and_return(
                state,
                caller_principal,
                empty_gateway_response(
                    receipt_id,
                    mode.as_str(),
                    backend.as_str(),
                    "L3",
                    "outside_approved_subscription_envelope",
                    None,
                    started.elapsed().as_millis() as u64,
                    None,
                    Some(String::from("Resource is outside the approved envelope.")),
                ),
                res_arm,
                lookback_req,
            )
            .await;
        }
    }

    // 2. Server-derived privacy classification & plan tier (fail-closed on DB metadata errors).
    let approved_cols = approved_columns_for_table(&req.table_name);
    let server_catalog_known = !approved_cols.is_empty();
    let cached_meta = if let Some(ws) = resolved_ws_id {
        match load_cached_table_metadata_from_pg(state, ws, &req.table_name).await {
            Ok(meta) => meta,
            Err(err) => {
                return record_and_return(
                    state,
                    caller_principal,
                    empty_gateway_response(
                        receipt_id,
                        mode.as_str(),
                        backend.as_str(),
                        "L3",
                        "schema_cache_lookup_failed_closed",
                        None,
                        started.elapsed().as_millis() as u64,
                        None,
                        Some(err),
                    ),
                    &target_scope,
                    lookback_req,
                )
                .await;
            }
        }
    } else {
        None
    };

    let mut effective_tags = req.resource_tags.clone();
    if let Some(res_arm) = req.resource_arm_id.as_deref() {
        match load_resource_tags_from_pg(state, res_arm).await {
            Ok(server_tags) => {
                // Server tags always override caller-supplied tags for governance classification.
                for (k, v) in server_tags {
                    effective_tags.insert(k, v);
                }
            }
            Err(err) => {
                return record_and_return(
                    state,
                    caller_principal,
                    empty_gateway_response(
                        receipt_id,
                        mode.as_str(),
                        backend.as_str(),
                        "L3",
                        "schema_cache_lookup_failed_closed",
                        None,
                        started.elapsed().as_millis() as u64,
                        None,
                        Some(err),
                    ),
                    &target_scope,
                    lookback_req,
                )
                .await;
            }
        }
    }

    let mut effective_columns = req.column_names.clone();
    if let Some(ref meta) = cached_meta {
        effective_columns.extend(meta.columns.iter().cloned());
    }

    let mut privacy = classify_source_privacy(
        &req.table_name,
        server_catalog_known,
        &effective_tags,
        &effective_columns,
    );
    if server_catalog_known && table_requires_positive_projection(&req.table_name) {
        privacy = apply_monotonic_privacy_downgrade(
            privacy,
            PrivacyAccessLevel::L1PositiveProjection,
        );
    }
    if let Some(ref meta) = cached_meta {
        privacy = apply_monotonic_privacy_downgrade(privacy, meta.privacy_level);
    }

    // 3. Check persistent operator denial ledger across all canonical scope aliases (fail-closed on DB error).
    let mut scope_candidates = Vec::new();
    if let Some(ws) = resolved_ws_id {
        scope_candidates.push(ws.to_string());
    }
    if let Some(ws_arm) = canonical_ws_arm.as_deref() {
        scope_candidates.push(ws_arm.to_string());
    }
    if let Some(res_arm) = req.resource_arm_id.as_deref() {
        scope_candidates.push(res_arm.to_string());
    }
    match load_matching_permission_decision(state, &scope_candidates, backend.as_str()).await {
        Err(db_err) => {
            return record_and_return(
                state,
                caller_principal,
                empty_gateway_response(
                    receipt_id,
                    mode.as_str(),
                    backend.as_str(),
                    privacy.as_str(),
                    "denial_ledger_unavailable_fail_closed",
                    None,
                    started.elapsed().as_millis() as u64,
                    None,
                    Some(db_err),
                ),
                &target_scope,
                lookback_req,
            )
            .await;
        }
        Ok(Some(decision)) => {
            match evaluate_permission_suppression(
                &decision,
                current_unix_secs(),
                &state.config.policy_revision,
                &state.config.role_assignment_etag,
                req.incident_id.as_deref(),
            ) {
                PermissionSuppressionOutcome::SuppressPermanent
                | PermissionSuppressionOutcome::SuppressUntilTtl
                | PermissionSuppressionOutcome::SuppressForIncident => {
                    return record_and_return(
                        state,
                        caller_principal,
                        empty_gateway_response(
                            receipt_id,
                            mode.as_str(),
                            backend.as_str(),
                            privacy.as_str(),
                            "suppressed_by_operator_denial",
                            None,
                            started.elapsed().as_millis() as u64,
                            None,
                            Some(format!(
                                "Suppressed by recorded operator decision ({}). No network probe or re-request issued.",
                                decision.disposition.as_str()
                            )),
                        ),
                        &target_scope,
                        lookback_req,
                    )
                    .await;
                }
                PermissionSuppressionOutcome::DowngradeTo(downgraded) => {
                    let low = downgraded.to_ascii_lowercase();
                    if low.contains("l2") || low.contains("aggregate") {
                        privacy = apply_monotonic_privacy_downgrade(
                            privacy,
                            PrivacyAccessLevel::L2AggregateOnly,
                        );
                    } else if low.contains("resource") {
                        backend = TelemetryBackendKind::AzureResourceCentricLogs;
                    }
                }
                PermissionSuppressionOutcome::AllowRequestOrProbe
                | PermissionSuppressionOutcome::ReevaluateRevisionChanged => {}
            }
        }
        Ok(None) => {}
    }

    // 4. Enforce server-derived plan_tier, unbypassable server L2 budget, and SchemaAst compilation.
    let plan_tier = cached_meta
        .as_ref()
        .map(|m| m.plan_tier)
        .unwrap_or_else(|| {
            req.plan_tier
                .as_deref()
                .map(TelemetryPlanTier::parse_tier)
                .unwrap_or(TelemetryPlanTier::Analytics)
        });

    let l2_query_index = if privacy == PrivacyAccessLevel::L2AggregateOnly {
        let server_idx = state
            .consume_server_l2_budget(caller_principal, &req.table_name, &target_scope)
            .await;
        server_idx.max(req.investigation_l2_query_index)
    } else {
        0
    };

    let spec = SchemaAstKqlSpec {
        table_name: req.table_name.clone(),
        lookback_minutes: lookback_req,
        resource_arm_id_filter: req.resource_arm_id.clone(),
        project_columns: req.project_columns.clone(),
        aggregate_by_dimensions: req.aggregate_by_dimensions.clone(),
        time_bin_minutes: req.time_bin_minutes,
        limit_rows: req.limit_rows.unwrap_or(100),
        investigation_l2_query_index: l2_query_index,
    };

    let compiled_kql = match compile_schema_ast_kql(&spec, privacy, plan_tier, &approved_cols, &[]) {
        Ok(kql) => kql,
        Err(reason) => {
            return record_and_return(
                state,
                caller_principal,
                empty_gateway_response(
                    receipt_id,
                    mode.as_str(),
                    backend.as_str(),
                    privacy.as_str(),
                    reason,
                    None,
                    started.elapsed().as_millis() as u64,
                    None,
                    Some(format!("Blocked pre-query by governance policy: {reason}")),
                ),
                &target_scope,
                spec.lookback_minutes,
            )
            .await;
        }
    };

    // 5. Build and validate target URL strictly against official Azure host allowlist.
    let target_url = match backend {
        TelemetryBackendKind::AzureResourceCentricLogs => {
            let Some(rid) = req.resource_arm_id.as_deref() else {
                return record_and_return(
                    state,
                    caller_principal,
                    empty_gateway_response(
                        receipt_id,
                        mode.as_str(),
                        backend.as_str(),
                        privacy.as_str(),
                        "missing_resource_arm_id",
                        Some(compiled_kql),
                        started.elapsed().as_millis() as u64,
                        None,
                        None,
                    ),
                    &target_scope,
                    spec.lookback_minutes,
                )
                .await;
            };
            format!(
                "{LOG_ANALYTICS_API_ORIGIN}/v1/resources/{}/query",
                rid.trim_start_matches('/')
            )
        }
        _ => {
            let Some(ws_id) = resolved_ws_id else {
                return record_and_return(
                    state,
                    caller_principal,
                    empty_gateway_response(
                        receipt_id,
                        mode.as_str(),
                        backend.as_str(),
                        privacy.as_str(),
                        "workspace_id_not_configured",
                        Some(compiled_kql),
                        started.elapsed().as_millis() as u64,
                        None,
                        None,
                    ),
                    &target_scope,
                    spec.lookback_minutes,
                )
                .await;
            };
            format!("{LOG_ANALYTICS_API_ORIGIN}/v1/workspaces/{ws_id}/query")
        }
    };

    if let Err(reason) = state
        .config
        .envelope
        .validate_endpoint_authority(&target_url, backend)
    {
        return record_and_return(
            state,
            caller_principal,
            empty_gateway_response(
                receipt_id,
                mode.as_str(),
                backend.as_str(),
                privacy.as_str(),
                reason,
                Some(compiled_kql),
                started.elapsed().as_millis() as u64,
                None,
                Some(String::from("Endpoint rejected by host allowlist guard.")),
            ),
            &target_scope,
            spec.lookback_minutes,
        )
        .await;
    }

    if req.dry_run {
        return record_and_return(
            state,
            caller_principal,
            empty_gateway_response(
                receipt_id,
                mode.as_str(),
                backend.as_str(),
                privacy.as_str(),
                "dry_run_validated",
                Some(compiled_kql),
                started.elapsed().as_millis() as u64,
                None,
                Some(String::from("Validated pre-query without upstream network I/O.")),
            ),
            &target_scope,
            spec.lookback_minutes,
        )
        .await;
    }

    // 6. Execute bounded query under per-workspace concurrency semaphore with 401 refresh retry.
    let sem = state.workspace_semaphore(&target_scope).await;
    let Ok(_permit) = sem.try_acquire() else {
        return record_and_return(
            state,
            caller_principal,
            empty_gateway_response(
                receipt_id,
                mode.as_str(),
                backend.as_str(),
                privacy.as_str(),
                "workspace_concurrency_limit_reached",
                Some(compiled_kql),
                started.elapsed().as_millis() as u64,
                Some(5),
                Some(String::from("Per-workspace concurrent query cap (4) reached.")),
            ),
            &target_scope,
            spec.lookback_minutes,
        )
        .await;
    };

    let token = match state.acquire_log_analytics_token(false).await {
        Ok(t) => t,
        Err(err) => {
            return record_and_return(
                state,
                caller_principal,
                empty_gateway_response(
                    receipt_id,
                    mode.as_str(),
                    backend.as_str(),
                    privacy.as_str(),
                    "transient_auth_unavailable",
                    Some(compiled_kql),
                    started.elapsed().as_millis() as u64,
                    None,
                    Some(err),
                ),
                &target_scope,
                spec.lookback_minutes,
            )
            .await;
        }
    };

    let body = json!({
        "query": compiled_kql,
        "timespan": format!("PT{}M", spec.lookback_minutes)
    })
    .to_string();

    let mut resp = http_post_log_analytics(&target_url, &token, &body).await;
    if let Err((401, _, _)) = resp {
        if let Ok(refreshed) = state.acquire_log_analytics_token(true).await {
            resp = http_post_log_analytics(&target_url, &refreshed, &body).await;
        }
    }
    let duration_ms = started.elapsed().as_millis() as u64;

    match resp {
        Ok(payload) => {
            let health =
                parse_log_analytics_response_health_with_limit(&payload, spec.limit_rows as usize);
            let (rows, redactions, cohorts_suppressed, unredactable) = sanitize_log_analytics_rows(
                &payload,
                privacy,
                state.session_hmac_key.as_slice(),
            );
            let outcome_code = if unredactable {
                String::from("hil_privacy_routing_required")
            } else if health.has_partial_error {
                String::from("partial_result")
            } else if privacy == PrivacyAccessLevel::L2AggregateOnly {
                String::from("governance_aggregate_only")
            } else if privacy == PrivacyAccessLevel::L1PositiveProjection {
                String::from("pii_columns_projected")
            } else {
                String::from("observed_ok")
            };
            let safe_rows = if unredactable { Vec::new() } else { rows };
            record_and_return(
                state,
                caller_principal,
                TelemetryQueryResponse {
                    execution_authority: false,
                    receipt_id,
                    query_mode: String::from(mode.as_str()),
                    backend: String::from(backend.as_str()),
                    privacy_level: String::from(privacy.as_str()),
                    outcome_code,
                    compiled_kql: Some(compiled_kql),
                    row_count: safe_rows.len(),
                    partial_error: health.has_partial_error,
                    truncated: health.truncated,
                    redactions_applied: redactions,
                    cohorts_suppressed_k_anonymity: cohorts_suppressed,
                    retry_after_secs: None,
                    unredactable_routed_to_hil: unredactable,
                    duration_ms,
                    rows: safe_rows,
                    detail: health.error_message,
                },
                &target_scope,
                spec.lookback_minutes,
            )
            .await
        }
        Err((status_code, err_msg, retry_after)) => {
            let outcome_code = if is_transient_non_denial_http_status(status_code) {
                format!("transient_http_{status_code}")
            } else if status_code == 403 {
                String::from("forbidden_403")
            } else {
                format!("upstream_http_{status_code}")
            };
            record_and_return(
                state,
                caller_principal,
                empty_gateway_response(
                    receipt_id,
                    mode.as_str(),
                    backend.as_str(),
                    privacy.as_str(),
                    &outcome_code,
                    Some(compiled_kql),
                    duration_ms,
                    retry_after,
                    Some(err_msg),
                ),
                &target_scope,
                spec.lookback_minutes,
            )
            .await
        }
    }
}

async fn handle_list_permission_decisions(
    State(state): State<TelemetryGatewayState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    if let Err(err) = authenticate_roles(
        &headers,
        &[
            OperatorRole::Reader,
            OperatorRole::Contributor,
            OperatorRole::Approver,
            OperatorRole::Owner,
        ],
    )
    .await
    {
        return err.into_response();
    }
    let Some(dsn) = state.config.database_url.as_deref() else {
        return (StatusCode::OK, Json(json!({ "decisions": [], "total": 0 }))).into_response();
    };
    let Ok(cfg) = PgConnectionConfig::from_dsn(dsn) else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "error": "permission_decisions_db_unavailable" })),
        )
            .into_response();
    };
    let Ok(mut client) = PgWireClient::connect(&cfg).await else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "error": "permission_decisions_db_unavailable" })),
        )
            .into_response();
    };
    let sql = format!(
        "SELECT permission_fingerprint, principal_id, scope_arm_id, target_backend, \
                data_classification, policy_revision, disposition, COALESCE(downgraded_mode, ''), \
                decided_by, reason, COALESCE(to_char(expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') \
         FROM telemetry_permission_decision_ledger \
         WHERE LOWER(tenant_id) = LOWER({}) \
         ORDER BY updated_at DESC LIMIT 100",
        pg_quote_literal(&state.config.envelope.tenant_id)
    );
    let res = match client.simple_query(&sql).await {
        Ok(r) => r,
        Err(_) => {
            let _ = client.terminate().await;
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({ "error": "permission_decisions_db_unavailable" })),
            )
                .into_response();
        }
    };
    let mut decisions = Vec::new();
    for row in &res.rows {
        let g = |i: usize| row.get(i).and_then(|v| v.as_deref()).unwrap_or("").to_string();
        decisions.push(json!({
            "permission_fingerprint": g(0),
            "principal_id": g(1),
            "scope_arm_id": g(2),
            "target_backend": g(3),
            "data_classification": g(4),
            "policy_revision": g(5),
            "disposition": g(6),
            "downgraded_mode": g(7),
            "decided_by": g(8),
            "reason": g(9),
            "expires_at": g(10),
        }));
    }
    let _ = client.terminate().await;
    let total = decisions.len();
    (StatusCode::OK, Json(json!({ "decisions": decisions, "total": total }))).into_response()
}

async fn handle_record_permission_decision(
    State(state): State<TelemetryGatewayState>,
    headers: HeaderMap,
    Json(req): Json<PermissionDecisionRequest>,
) -> impl IntoResponse {
    let decided_by = match authenticate_roles(
        &headers,
        &[OperatorRole::Approver, OperatorRole::Owner],
    )
    .await
    {
        Ok(sub) => sub,
        Err(err) => return err.into_response(),
    };

    let Some(disp) = DenialDisposition::parse_disposition(&req.disposition) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "invalid_disposition" })),
        )
            .into_response();
    };
    let classification = req
        .data_classification
        .as_deref()
        .map(PrivacyAccessLevel::parse_level)
        .unwrap_or(PrivacyAccessLevel::L3DenyGovernancePii);
    let fp = compute_permission_fingerprint(
        &req.principal_id,
        &state.config.envelope.tenant_id,
        &req.scope_arm_id,
        &req.actions,
        &req.target_backend,
        classification.as_str(),
        &state.config.policy_revision,
        &state.config.role_assignment_etag,
    );

    if let Some(dsn) = state.config.database_url.as_deref() {
        let cfg = match PgConnectionConfig::from_dsn(dsn) {
            Ok(c) => c,
            Err(_) => {
                return (
                    StatusCode::SERVICE_UNAVAILABLE,
                    Json(json!({ "error": "denial_ledger_persist_failed" })),
                )
                    .into_response();
            }
        };
        let mut client = match PgWireClient::connect(&cfg).await {
            Ok(c) => c,
            Err(_) => {
                return (
                    StatusCode::SERVICE_UNAVAILABLE,
                    Json(json!({ "error": "denial_ledger_persist_failed" })),
                )
                    .into_response();
            }
        };
        let actions_json = serde_json::to_string(&req.actions).unwrap_or_else(|_| String::from("[]"));
        let downgrade_sql = req
            .downgraded_mode
            .as_deref()
            .map(pg_quote_literal)
            .unwrap_or_else(|| String::from("NULL"));
        let inc_sql = req
            .incident_id
            .as_deref()
            .map(pg_quote_literal)
            .unwrap_or_else(|| String::from("NULL"));
        let expires_sql = req
            .ttl_seconds
            .filter(|s| *s > 0)
            .map(|s| format!("NOW() + INTERVAL '{} seconds'", s.min(365 * 86_400)))
            .unwrap_or_else(|| String::from("NULL"));
        let sql = format!(
            "INSERT INTO telemetry_permission_decision_ledger \
             (permission_fingerprint, principal_id, tenant_id, scope_arm_id, target_backend, \
              data_classification, actions_json, policy_revision, role_assignment_etag, \
              disposition, downgraded_mode, block_narrower_requests, decided_by, reason, \
              incident_id, expires_at, decided_at, updated_at) \
             VALUES ({}, {}, {}, {}, {}, {}, {}::jsonb, {}, {}, {}, {}, {}, {}, {}, {}, {}, NOW(), NOW()) \
             ON CONFLICT (permission_fingerprint) DO UPDATE SET \
              disposition = EXCLUDED.disposition, \
              downgraded_mode = EXCLUDED.downgraded_mode, \
              block_narrower_requests = EXCLUDED.block_narrower_requests, \
              decided_by = EXCLUDED.decided_by, \
              reason = EXCLUDED.reason, \
              expires_at = EXCLUDED.expires_at, \
              updated_at = NOW()",
            pg_quote_literal(&fp),
            pg_quote_literal(&req.principal_id),
            pg_quote_literal(&state.config.envelope.tenant_id),
            pg_quote_literal(&req.scope_arm_id),
            pg_quote_literal(&req.target_backend),
            pg_quote_literal(classification.as_str()),
            pg_quote_literal(&actions_json),
            pg_quote_literal(&state.config.policy_revision),
            pg_quote_literal(&state.config.role_assignment_etag),
            pg_quote_literal(disp.as_str()),
            downgrade_sql,
            if req.block_narrower_requests { "TRUE" } else { "FALSE" },
            pg_quote_literal(&decided_by),
            pg_quote_literal(&req.reason),
            inc_sql,
            expires_sql,
        );
        let write_ok = client.simple_query(&sql).await.is_ok();
        let _ = client.terminate().await;
        if !write_ok {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({ "error": "denial_ledger_persist_failed" })),
            )
                .into_response();
        }
    }

    (
        StatusCode::OK,
        Json(json!({
            "status": "recorded",
            "permission_fingerprint": fp,
            "disposition": disp.as_str(),
            "policy_revision": state.config.policy_revision,
            "decided_by": decided_by
        })),
    )
        .into_response()
}

async fn handle_revoke_permission_decision(
    State(state): State<TelemetryGatewayState>,
    headers: HeaderMap,
    Json(req): Json<PermissionRevokeRequest>,
) -> impl IntoResponse {
    let decided_by = match authenticate_roles(
        &headers,
        &[OperatorRole::Approver, OperatorRole::Owner],
    )
    .await
    {
        Ok(sub) => sub,
        Err(err) => return err.into_response(),
    };

    if let Some(dsn) = state.config.database_url.as_deref() {
        let cfg = match PgConnectionConfig::from_dsn(dsn) {
            Ok(c) => c,
            Err(_) => {
                return (
                    StatusCode::SERVICE_UNAVAILABLE,
                    Json(json!({ "error": "denial_ledger_persist_failed" })),
                )
                    .into_response();
            }
        };
        let mut client = match PgWireClient::connect(&cfg).await {
            Ok(c) => c,
            Err(_) => {
                return (
                    StatusCode::SERVICE_UNAVAILABLE,
                    Json(json!({ "error": "denial_ledger_persist_failed" })),
                )
                    .into_response();
            }
        };
        let sql = format!(
            "UPDATE telemetry_permission_decision_ledger \
             SET disposition = 'revoked', decided_by = {}, reason = {}, updated_at = NOW() \
             WHERE permission_fingerprint = {} \
               AND LOWER(tenant_id) = LOWER({})",
            pg_quote_literal(&decided_by),
            pg_quote_literal(&req.reason),
            pg_quote_literal(&req.permission_fingerprint),
            pg_quote_literal(&state.config.envelope.tenant_id),
        );
        let write_ok = client.simple_query(&sql).await.is_ok();
        let _ = client.terminate().await;
        if !write_ok {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({ "error": "denial_ledger_persist_failed" })),
            )
                .into_response();
        }
    }

    (
        StatusCode::OK,
        Json(json!({
            "status": "revoked",
            "permission_fingerprint": req.permission_fingerprint,
            "decided_by": decided_by
        })),
    )
        .into_response()
}

async fn handle_schema_refresh(
    State(state): State<TelemetryGatewayState>,
    headers: HeaderMap,
    Json(req): Json<SchemaRefreshRequest>,
) -> impl IntoResponse {
    if let Err(err) = authenticate_roles(
        &headers,
        &[
            OperatorRole::Reader,
            OperatorRole::Contributor,
            OperatorRole::Approver,
            OperatorRole::Owner,
        ],
    )
    .await
    {
        return err.into_response();
    }

    let ws_id = req.workspace_id.trim();
    if !is_valid_workspace_id(ws_id) {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "invalid_workspace_id" })),
        )
            .into_response();
    }
    // Enforce approved envelope & denial ledger before schema refresh network I/O.
    let canonical_ws_arm = match resolve_workspace_arm_from_pg(&state, ws_id).await {
        Ok(Some(found)) => found,
        Ok(None) => {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "error": "workspace_arm_resolution_required_fail_closed" })),
            )
                .into_response();
        }
        Err(err) => {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({ "error": err })),
            )
                .into_response();
        }
    };
    if state.config.envelope.check_arm_scope(&canonical_ws_arm) != ScopeMembership::InsideEnvelope {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "workspace_outside_approved_envelope" })),
        )
            .into_response();
    }
    let scope_candidates = vec![ws_id.to_string(), canonical_ws_arm.clone()];
    match load_matching_permission_decision(
        &state,
        &scope_candidates,
        TelemetryBackendKind::AzureLogAnalytics.as_str(),
    )
    .await
    {
        Err(err) => {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({ "error": err })),
            )
                .into_response();
        }
        Ok(Some(dec)) => {
            if matches!(
                evaluate_permission_suppression(
                    &dec,
                    current_unix_secs(),
                    &state.config.policy_revision,
                    &state.config.role_assignment_etag,
                    None,
                ),
                PermissionSuppressionOutcome::SuppressPermanent
                    | PermissionSuppressionOutcome::SuppressUntilTtl
            ) {
                return (
                    StatusCode::FORBIDDEN,
                    Json(json!({ "error": "suppressed_by_operator_denial" })),
                )
                    .into_response();
            }
        }
        Ok(None) => {}
    }

    let url = format!("{LOG_ANALYTICS_API_ORIGIN}/v1/workspaces/{ws_id}/metadata");
    if let Err(reason) = state
        .config
        .envelope
        .validate_endpoint_authority(&url, TelemetryBackendKind::AzureLogAnalytics)
    {
        return (StatusCode::FORBIDDEN, Json(json!({ "error": reason }))).into_response();
    }

    let token = match state.acquire_log_analytics_token(false).await {
        Ok(t) => t,
        Err(err) => {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({ "error": err })),
            )
                .into_response();
        }
    };

    let mut meta_resp = http_get_log_analytics(&url, &token).await;
    if let Err((401, _, _)) = meta_resp {
        if let Ok(refreshed) = state.acquire_log_analytics_token(true).await {
            meta_resp = http_get_log_analytics(&url, &refreshed).await;
        }
    }
    match meta_resp {
        Ok(payload) => {
            let discovered = parse_metadata_tables(&payload);
            // Enrich plan_tier & retention from ARM `/tables` when ARM token is available.
            let mut plan_map: BTreeMap<String, (String, Option<i32>, Option<i32>)> = BTreeMap::new();
            let arm_tables_url = format!(
                "https://management.azure.com{}/tables?api-version=2022-10-01",
                canonical_ws_arm.trim_end_matches('/')
            );
            if state
                .config
                .envelope
                .validate_endpoint_authority(&arm_tables_url, TelemetryBackendKind::AzureMonitorMetrics)
                .is_ok()
            {
                if let Ok(arm_tok) = state.acquire_scoped_token("https://management.azure.com/").await {
                    if let Ok(arm_payload) = http_get_log_analytics(&arm_tables_url, &arm_tok).await {
                        for tinfo in fdai_domain_core::telemetry_governance::parse_arm_workspace_tables(&arm_payload) {
                            plan_map.insert(
                                tinfo.table_name.to_ascii_lowercase(),
                                (
                                    tinfo.plan_tier.as_str().to_string(),
                                    tinfo.retention_days,
                                    tinfo.total_retention_days,
                                ),
                            );
                        }
                    }
                }
            }
            let mut persisted = 0usize;
            if let Some(dsn) = state.config.database_url.as_deref() {
                if let Ok(cfg) = PgConnectionConfig::from_dsn(dsn) {
                    if let Ok(mut client) = PgWireClient::connect(&cfg).await {
                        let empty_tags = BTreeMap::new();
                        for (table_name, cols) in &discovered {
                            let known = !approved_columns_for_table(table_name).is_empty();
                            let level = classify_source_privacy(table_name, known, &empty_tags, cols);
                            let pii_flag = level >= PrivacyAccessLevel::L1PositiveProjection;
                            let cols_json = serde_json::to_string(cols).unwrap_or_else(|_| String::from("[]"));
                            let (plan_tier_str, ret_opt, tot_opt) = plan_map
                                .get(&table_name.to_ascii_lowercase())
                                .cloned()
                                .unwrap_or_else(|| (String::from("Analytics"), None, None));
                            let ret_sql = ret_opt.map(|d| d.to_string()).unwrap_or_else(|| String::from("NULL"));
                            let tot_sql = tot_opt.map(|d| d.to_string()).unwrap_or_else(|| String::from("NULL"));
                            let sql = format!(
                                "INSERT INTO telemetry_workspace_schema_cache \
                                 (workspace_id, table_name, plan_tier, retention_days, total_retention_days, \
                                  columns_json, privacy_level, pii_heuristic_flagged, policy_revision, observed_at, expires_at) \
                                 VALUES ({}, {}, {}, {}, {}, {}::jsonb, {}, {}, {}, NOW(), NOW() + INTERVAL '6 hours') \
                                 ON CONFLICT (workspace_id, table_name) DO UPDATE SET \
                                  plan_tier = EXCLUDED.plan_tier, \
                                  retention_days = EXCLUDED.retention_days, \
                                  total_retention_days = EXCLUDED.total_retention_days, \
                                  columns_json = EXCLUDED.columns_json, \
                                  privacy_level = EXCLUDED.privacy_level, \
                                  pii_heuristic_flagged = EXCLUDED.pii_heuristic_flagged, \
                                  policy_revision = EXCLUDED.policy_revision, \
                                  observed_at = NOW(), \
                                  expires_at = NOW() + INTERVAL '6 hours'",
                                pg_quote_literal(ws_id),
                                pg_quote_literal(table_name),
                                pg_quote_literal(&plan_tier_str),
                                ret_sql,
                                tot_sql,
                                pg_quote_literal(&cols_json),
                                pg_quote_literal(level.as_str()),
                                if pii_flag { "TRUE" } else { "FALSE" },
                                pg_quote_literal(&state.config.policy_revision),
                            );
                            if client.simple_query(&sql).await.is_ok() {
                                persisted += 1;
                            }
                        }
                        let _ = client.terminate().await;
                    }
                }
            }
            (
                StatusCode::OK,
                Json(json!({
                    "status": "refreshed",
                    "workspace_id": ws_id,
                    "tables_discovered": discovered.len(),
                    "tables_persisted": persisted,
                    "zero_row_metadata_only": true
                })),
            )
                .into_response()
        }
        Err((status, err, retry_after)) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({
                "error": err,
                "upstream_status": status,
                "retry_after_secs": retry_after,
                "transient": is_transient_non_denial_http_status(status)
            })),
        )
            .into_response(),
    }
}

fn is_valid_workspace_id(ws_id: &str) -> bool {
    let trimmed = ws_id.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 128
        && trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn is_reviewed_recipe_allowed(table_name: &str) -> bool {
    !approved_columns_for_table(table_name).is_empty()
}

fn table_requires_positive_projection(table_name: &str) -> bool {
    matches!(
        table_name.trim().to_ascii_lowercase().as_str(),
        "azureactivity"
            | "azurediagnostics"
            | "apprequests"
            | "appexceptions"
            | "appdependencies"
            | "apptraces"
            | "containerlogv2"
            | "kubeevents"
    )
}

#[derive(Clone, Debug)]
struct CachedTableMetadata {
    privacy_level: PrivacyAccessLevel,
    plan_tier: TelemetryPlanTier,
    columns: Vec<String>,
}

pub(crate) async fn resolve_workspace_arm_from_pg(
    state: &TelemetryGatewayState,
    ws_id: &str,
) -> Result<Option<String>, String> {
    let Some(dsn) = state.config.database_url.as_deref() else {
        return Ok(None);
    };
    let cfg = PgConnectionConfig::from_dsn(dsn)
        .map_err(|e| format!("invalid database dsn: {e}"))?;
    let mut client = PgWireClient::connect(&cfg)
        .await
        .map_err(|e| format!("workspace lookup db connect failed: {e}"))?;
    let sql = format!(
        "SELECT COALESCE(\
            NULLIF(properties->'properties'->>'providerRef', ''), \
            CASE WHEN NULLIF(properties->'properties'->>'subscriptionId', '') IS NOT NULL \
                  AND NULLIF(properties->'properties'->>'resourceGroup', '') IS NOT NULL \
                  AND NULLIF(properties->>'name', '') IS NOT NULL \
                 THEN '/subscriptions/' || (properties->'properties'->>'subscriptionId') \
                   || '/resourceGroups/' || (properties->'properties'->>'resourceGroup') \
                   || '/providers/Microsoft.OperationalInsights/workspaces/' || (properties->>'name') \
                 ELSE '' END\
         ) \
         FROM ontology_resource \
         WHERE object_type = 'Resource' \
           AND LOWER(COALESCE(properties->'properties'->>'providerType', '')) = 'microsoft.operationalinsights/workspaces' \
           AND LOWER(COALESCE(properties->'properties'->'properties'->>'customerId', '')) = LOWER({}) \
         LIMIT 1",
        pg_quote_literal(ws_id)
    );
    let res = client
        .simple_query(&sql)
        .await
        .map_err(|e| format!("workspace lookup query failed: {e}"))?;
    let found = res
        .rows
        .first()
        .and_then(|r| r.first())
        .and_then(|v| v.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let _ = client.terminate().await;
    Ok(found)
}

async fn resolve_workspace_requires_ws_perm_from_pg(
    state: &TelemetryGatewayState,
    ws_id: &str,
) -> Result<bool, String> {
    let Some(dsn) = state.config.database_url.as_deref() else {
        return Ok(false);
    };
    let cfg = PgConnectionConfig::from_dsn(dsn)
        .map_err(|e| format!("workspace perm lookup dsn error: {e}"))?;
    let mut client = PgWireClient::connect(&cfg)
        .await
        .map_err(|e| format!("workspace perm lookup connect error: {e}"))?;
    let sql = format!(
        "SELECT COALESCE(properties->'properties'->'properties'->'features'->>'enableLogAccessUsingOnlyResourcePermissions', 'false') \
         FROM ontology_resource \
         WHERE object_type = 'Resource' \
           AND LOWER(COALESCE(properties->'properties'->>'providerType', '')) = 'microsoft.operationalinsights/workspaces' \
           AND LOWER(COALESCE(properties->'properties'->'properties'->>'customerId', '')) = LOWER({}) \
         LIMIT 1",
        pg_quote_literal(ws_id)
    );
    let res = client
        .simple_query(&sql)
        .await
        .map_err(|e| format!("workspace perm lookup query error: {e}"))?;
    let allow_resource_only = res
        .rows
        .first()
        .and_then(|r| r.first())
        .and_then(|v| v.as_deref())
        .is_some_and(|s| s.trim().eq_ignore_ascii_case("true"));
    let _ = client.terminate().await;
    // Fail-closed: if allow_resource_only is not explicitly true, assume workspace permissions required.
    Ok(!allow_resource_only)
}

async fn load_cached_table_metadata_from_pg(
    state: &TelemetryGatewayState,
    ws_id: &str,
    table_name: &str,
) -> Result<Option<CachedTableMetadata>, String> {
    let Some(dsn) = state.config.database_url.as_deref() else {
        return Ok(None);
    };
    let cfg = PgConnectionConfig::from_dsn(dsn)
        .map_err(|e| format!("schema_cache_lookup_failed_closed: {e}"))?;
    let mut client = PgWireClient::connect(&cfg)
        .await
        .map_err(|e| format!("schema_cache_lookup_failed_closed: {e}"))?;
    let sql = format!(
        "SELECT privacy_level, plan_tier, COALESCE(columns_json::text, '[]') \
         FROM telemetry_workspace_schema_cache \
         WHERE LOWER(workspace_id) = LOWER({}) AND LOWER(table_name) = LOWER({}) \
           AND expires_at > NOW() LIMIT 1",
        pg_quote_literal(ws_id),
        pg_quote_literal(table_name),
    );
    let res = match client.simple_query(&sql).await {
        Ok(r) => r,
        Err(e) => {
            let _ = client.terminate().await;
            return Err(format!("schema_cache_lookup_failed_closed: {e}"));
        }
    };
    let out = res.rows.first().map(|row| {
        let g = |i: usize| row.get(i).and_then(|v| v.as_deref()).unwrap_or("");
        let cols: Vec<String> = serde_json::from_str(g(2)).unwrap_or_default();
        CachedTableMetadata {
            privacy_level: PrivacyAccessLevel::parse_level(g(0)),
            plan_tier: TelemetryPlanTier::parse_tier(g(1)),
            columns: cols,
        }
    });
    let _ = client.terminate().await;
    Ok(out)
}

async fn load_resource_tags_from_pg(
    state: &TelemetryGatewayState,
    resource_arm_id: &str,
) -> Result<BTreeMap<String, String>, String> {
    let Some(dsn) = state.config.database_url.as_deref() else {
        return Ok(BTreeMap::new());
    };
    let cfg = PgConnectionConfig::from_dsn(dsn)
        .map_err(|e| format!("resource_tags_lookup_failed_closed: {e}"))?;
    let mut client = PgWireClient::connect(&cfg)
        .await
        .map_err(|e| format!("resource_tags_lookup_failed_closed: {e}"))?;
    let sql = format!(
        "SELECT COALESCE(properties->'properties'->'tags', '{{}}'::jsonb)::text \
         FROM ontology_resource \
         WHERE object_type = 'Resource' \
           AND LOWER(COALESCE(properties->'properties'->>'providerRef', '')) = LOWER({}) \
         LIMIT 1",
        pg_quote_literal(resource_arm_id)
    );
    let res = match client.simple_query(&sql).await {
        Ok(r) => r,
        Err(e) => {
            let _ = client.terminate().await;
            return Err(format!("resource_tags_lookup_failed_closed: {e}"));
        }
    };
    let mut tags = BTreeMap::new();
    if let Some(raw) = res.rows.first().and_then(|r| r.first()).and_then(|v| v.as_deref()) {
        if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(raw) {
            for (k, v) in map {
                if let Some(s) = v.as_str() {
                    tags.insert(k, s.to_string());
                }
            }
        }
    }
    let _ = client.terminate().await;
    Ok(tags)
}

pub(crate) async fn load_matching_permission_decision(
    state: &TelemetryGatewayState,
    scope_candidates: &[String],
    backend: &str,
) -> Result<Option<PermissionDecisionRecord>, String> {
    let Some(dsn) = state.config.database_url.as_deref() else {
        return Ok(None);
    };
    let clean_scopes: Vec<String> = scope_candidates
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    if clean_scopes.is_empty() {
        return Ok(None);
    }
    let cfg = PgConnectionConfig::from_dsn(dsn)
        .map_err(|e| format!("denial ledger dsn error: {e}"))?;
    let mut client = PgWireClient::connect(&cfg)
        .await
        .map_err(|e| format!("denial ledger connect error: {e}"))?;
    let in_list = clean_scopes
        .iter()
        .map(|s| pg_quote_literal(s))
        .collect::<Vec<_>>()
        .join(", ");
    // Active deny_permanent always takes precedence over any other row so a revoked row on another
    // alias can never shadow an active permanent denial.
    let sql = format!(
        "SELECT permission_fingerprint, disposition, COALESCE(downgraded_mode, ''), \
                policy_revision, role_assignment_etag, COALESCE(incident_id, ''), \
                COALESCE(EXTRACT(EPOCH FROM expires_at)::bigint, 0) \
         FROM telemetry_permission_decision_ledger \
         WHERE LOWER(tenant_id) = LOWER({}) \
           AND LOWER(scope_arm_id) IN ({in_list}) \
           AND LOWER(target_backend) = LOWER({}) \
         ORDER BY CASE disposition WHEN 'deny_permanent' THEN 1 \
                                   WHEN 'deny_until_ttl' THEN 2 \
                                   WHEN 'deny_with_downgrade' THEN 3 \
                                   WHEN 'deny_once' THEN 4 \
                                   ELSE 9 END ASC, \
                  updated_at DESC \
         LIMIT 1",
        pg_quote_literal(&state.config.envelope.tenant_id),
        pg_quote_literal(backend),
    );
    let res = client
        .simple_query(&sql)
        .await
        .map_err(|e| format!("denial ledger query error: {e}"))?;
    let mut out = None;
    if let Some(row) = res.rows.first() {
        let g = |i: usize| row.get(i).and_then(|v| v.as_deref()).unwrap_or("");
        if let Some(disp) = DenialDisposition::parse_disposition(g(1)) {
            let downgraded = g(2).trim();
            let inc = g(5).trim();
            let exp_raw: i64 = g(6).parse().unwrap_or(0);
            out = Some(PermissionDecisionRecord {
                permission_fingerprint: g(0).to_string(),
                disposition: disp,
                downgraded_mode: if downgraded.is_empty() {
                    None
                } else {
                    Some(downgraded.to_string())
                },
                policy_revision: g(3).to_string(),
                role_assignment_etag: g(4).to_string(),
                incident_id: if inc.is_empty() {
                    None
                } else {
                    Some(inc.to_string())
                },
                expires_at_epoch_secs: if exp_raw > 0 { Some(exp_raw) } else { None },
            });
        }
    }
    let _ = client.terminate().await;
    Ok(out)
}

async fn record_and_return(
    state: &TelemetryGatewayState,
    caller_principal: &str,
    mut resp: TelemetryQueryResponse,
    target_scope: &str,
    lookback_minutes: u32,
) -> TelemetryQueryResponse {
    if let Some(dsn) = state.config.database_url.as_deref() {
        let mut persisted = false;
        if let Ok(cfg) = PgConnectionConfig::from_dsn(dsn) {
            if let Ok(mut client) = PgWireClient::connect(&cfg).await {
                let digest_hex = resp
                    .compiled_kql
                    .as_deref()
                    .map(sha256_hex_str)
                    .unwrap_or_else(|| String::from("none"));
                let safe_detail = resp
                    .detail
                    .as_deref()
                    .map(|d| redact_untrusted_log_payload(d).sanitized);
                let detail_json = json!({
                    "detail": safe_detail,
                    "cohorts_suppressed_k_anonymity": resp.cohorts_suppressed_k_anonymity,
                    "unredactable_routed_to_hil": resp.unredactable_routed_to_hil,
                    "recorded_at": format_utc_rfc3339_now(),
                })
                .to_string();
                let sql = format!(
                    "INSERT INTO telemetry_query_receipt \
                     (receipt_id, principal_id, tenant_id, query_mode, backend, target_scope, \
                      privacy_level, outcome_code, query_digest, timespan, row_count, \
                      partial_error, truncated, redactions_applied, duration_ms, detail_json, recorded_at) \
                     VALUES ({}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}::jsonb, NOW())",
                    pg_quote_literal(&resp.receipt_id),
                    pg_quote_literal(caller_principal),
                    pg_quote_literal(&state.config.envelope.tenant_id),
                    pg_quote_literal(&resp.query_mode),
                    pg_quote_literal(&resp.backend),
                    pg_quote_literal(target_scope),
                    pg_quote_literal(&resp.privacy_level),
                    pg_quote_literal(&resp.outcome_code),
                    pg_quote_literal(&digest_hex),
                    pg_quote_literal(&format!("PT{}M", lookback_minutes)),
                    resp.row_count,
                    if resp.partial_error { "TRUE" } else { "FALSE" },
                    if resp.truncated { "TRUE" } else { "FALSE" },
                    resp.redactions_applied,
                    resp.duration_ms,
                    pg_quote_literal(&detail_json),
                );
                if client.simple_query(&sql).await.is_ok() {
                    persisted = true;
                }
                let _ = client.terminate().await;
            }
        }
        // Fail-closed: never return unaudited live telemetry rows if durable receipt persistence failed.
        if !persisted && !resp.rows.is_empty() {
            resp.rows.clear();
            resp.row_count = 0;
            resp.outcome_code = String::from("receipt_persistence_failed");
            resp.detail = Some(String::from(
                "Telemetry rows withheld because durable audit receipt persistence failed.",
            ));
        }
    }
    resp
}

#[must_use]
pub fn approved_columns_for_table(table_name: &str) -> Vec<String> {
    let pol = load_embedded_telemetry_privacy_policy();
    let key = table_name.trim().to_ascii_lowercase();
    if let Some(cols) = pol.l1_approved_table_columns.get(&key) {
        if !cols.is_empty() {
            return cols.clone();
        }
    }
    Vec::new()
}

fn is_l1_pseudonymized_column(col_name: &str) -> bool {
    matches!(
        col_name.trim().to_ascii_lowercase().as_str(),
        "operationid" | "problemid" | "podname" | "target" | "caller"
    )
}

fn sanitize_log_analytics_rows(
    payload: &Value,
    privacy: PrivacyAccessLevel,
    session_hmac_key: &[u8],
) -> (Vec<Value>, usize, bool, bool) {
    let mut rows_out = Vec::new();
    let mut total_redactions = 0usize;
    let mut unredactable = false;

    let Some(first_table) = payload
        .get("tables")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
    else {
        return (rows_out, 0, false, false);
    };
    let col_names: Vec<String> = first_table
        .get("columns")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|c| c.get("name").and_then(Value::as_str).unwrap_or("col").to_string())
                .collect()
        })
        .unwrap_or_default();
    let Some(raw_rows) = first_table.get("rows").and_then(Value::as_array) else {
        return (rows_out, 0, false, false);
    };

    if privacy == PrivacyAccessLevel::L2AggregateOnly {
        let count_col_idx = col_names.iter().position(|c| c.eq_ignore_ascii_case("cohort_count"))
            .unwrap_or_else(|| col_names.len().saturating_sub(1));
        let mut buckets = Vec::new();
        for row in raw_rows {
            if let Some(arr) = row.as_array() {
                let raw_label = arr
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| *i != count_col_idx)
                    .map(|(_, v)| v.to_string())
                    .collect::<Vec<_>>()
                    .join("|");
                let red_label = redact_untrusted_log_payload(&raw_label);
                total_redactions += red_label.redactions_applied;
                if red_label.unredactable_sensitive_detected {
                    unredactable = true;
                }
                let count = arr
                    .get(count_col_idx)
                    .and_then(Value::as_i64)
                    .map(|n| if n < 0 { 0 } else { n as u64 })
                    .unwrap_or(0);
                buckets.push((red_label.sanitized, count));
            }
        }
        let (kept, dropped) = suppress_small_cohorts(&buckets, 5);
        for (label, count) in kept {
            rows_out.push(json!({
                "cohort": label,
                "count": count
            }));
        }
        return (rows_out, total_redactions, dropped > 0, unredactable);
    }

    for row in raw_rows.iter().take(500) {
        let Some(arr) = row.as_array() else {
            continue;
        };
        let mut obj = serde_json::Map::new();
        for (idx, cell) in arr.iter().enumerate() {
            let key = col_names
                .get(idx)
                .cloned()
                .unwrap_or_else(|| format!("col_{idx}"));
            match cell {
                Value::String(s) => {
                    let red = redact_untrusted_log_payload(s);
                    total_redactions += red.redactions_applied;
                    if red.unredactable_sensitive_detected {
                        unredactable = true;
                    }
                    let final_val = if privacy == PrivacyAccessLevel::L1PositiveProjection
                        && is_l1_pseudonymized_column(&key)
                        && !red.sanitized.is_empty()
                    {
                        pseudonymize_with_session_key(session_hmac_key, &red.sanitized)
                    } else {
                        red.sanitized
                    };
                    obj.insert(key, Value::String(final_val));
                }
                other => {
                    obj.insert(key, other.clone());
                }
            }
        }
        rows_out.push(Value::Object(obj));
    }

    (rows_out, total_redactions, false, unredactable)
}

#[must_use]
pub fn parse_metadata_tables(payload: &Value) -> Vec<(String, Vec<String>)> {
    let mut out = Vec::new();
    let Some(tables) = payload.get("tables").and_then(Value::as_array) else {
        return out;
    };
    for tbl in tables {
        let Some(name) = tbl.get("name").and_then(Value::as_str) else {
            continue;
        };
        let cols: Vec<String> = tbl
            .get("columns")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|c| c.get("name").and_then(Value::as_str).map(ToOwned::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        out.push((name.to_string(), cols));
    }
    out
}

async fn http_post_log_analytics(
    url: &str,
    bearer_token: &str,
    body_json: &str,
) -> Result<Value, (u16, String, Option<u64>)> {
    let client = shared_https_client();
    let req = Request::builder()
        .method(Method::POST)
        .uri(url)
        .header(header::AUTHORIZATION, format!("Bearer {bearer_token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ACCEPT, "application/json")
        .header("Prefer", "wait=10")
        .body(Full::new(Bytes::from(body_json.to_string())))
        .map_err(|e| (0u16, format!("request build failed: {e}"), None))?;

    let resp = tokio::time::timeout(
        Duration::from_secs(GATEWAY_HTTP_TIMEOUT_SECS),
        client.request(req),
    )
    .await
    .map_err(|_| (408u16, String::from("log analytics request timed out"), None))?
    .map_err(|e| (503u16, format!("log analytics transport error: {e}"), None))?;

    let status = resp.status().as_u16();
    let retry_after = resp
        .headers()
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok());
    let collected = Limited::new(resp.into_body(), GATEWAY_MAX_RESPONSE_BYTES)
        .collect()
        .await
        .map_err(|e| (502u16, format!("response body limit/read error: {e}"), retry_after))?;
    let bytes = collected.to_bytes();
    if !(200..300).contains(&status) {
        let preview = String::from_utf8_lossy(&bytes[..bytes.len().min(300)]).to_string();
        let redacted = redact_untrusted_log_payload(&preview).sanitized;
        return Err((status, format!("HTTP {status}: {redacted}"), retry_after));
    }
    serde_json::from_slice(&bytes)
        .map_err(|e| (502u16, format!("invalid JSON from Log Analytics: {e}"), retry_after))
}

async fn http_get_log_analytics(
    url: &str,
    bearer_token: &str,
) -> Result<Value, (u16, String, Option<u64>)> {
    let client = shared_https_client();
    let req = Request::builder()
        .method(Method::GET)
        .uri(url)
        .header(header::AUTHORIZATION, format!("Bearer {bearer_token}"))
        .header(header::ACCEPT, "application/json")
        .body(Full::new(Bytes::new()))
        .map_err(|e| (0u16, format!("request build failed: {e}"), None))?;

    let resp = tokio::time::timeout(
        Duration::from_secs(GATEWAY_HTTP_TIMEOUT_SECS),
        client.request(req),
    )
    .await
    .map_err(|_| (408u16, String::from("log analytics metadata request timed out"), None))?
    .map_err(|e| (503u16, format!("log analytics metadata transport error: {e}"), None))?;

    let status = resp.status().as_u16();
    let retry_after = resp
        .headers()
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok());
    let collected = Limited::new(resp.into_body(), GATEWAY_MAX_RESPONSE_BYTES)
        .collect()
        .await
        .map_err(|e| (502u16, format!("metadata body limit/read error: {e}"), retry_after))?;
    let bytes = collected.to_bytes();
    if !(200..300).contains(&status) {
        let preview = String::from_utf8_lossy(&bytes[..bytes.len().min(300)]).to_string();
        let redacted = redact_untrusted_log_payload(&preview).sanitized;
        return Err((status, format!("HTTP {status}: {redacted}"), retry_after));
    }
    serde_json::from_slice(&bytes)
        .map_err(|e| (502u16, format!("invalid JSON from metadata API: {e}"), retry_after))
}

fn compute_jwt_cache_ttl(token: &str, now_secs: i64) -> Duration {
    let Some(payload_b64) = token.split('.').nth(1) else {
        return TOKEN_CACHE_TTL;
    };
    let decoded = decode_base64url_no_pad(payload_b64);
    let Ok(val) = serde_json::from_slice::<Value>(&decoded) else {
        return TOKEN_CACHE_TTL;
    };
    let Some(exp) = val.get("exp").and_then(Value::as_i64) else {
        return TOKEN_CACHE_TTL;
    };
    let remaining = exp.saturating_sub(now_secs).saturating_sub(TOKEN_EXPIRY_SAFETY_MARGIN_SECS);
    if remaining <= 0 {
        Duration::ZERO
    } else {
        Duration::from_secs((remaining as u64).min(TOKEN_CACHE_TTL.as_secs()))
    }
}

fn decode_base64url_no_pad(input: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut buf = 0u32;
    let mut bits = 0u8;
    for b in input.bytes() {
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            b'=' => break,
            _ => continue,
        };
        buf = (buf << 6) | u32::from(val);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    out
}

fn sha256_hex_str(raw: &str) -> String {
    let d = digest(&SHA256, raw.as_bytes());
    let mut s = String::with_capacity(64);
    for b in d.as_ref() {
        let _ = write!(s, "{b:02x}");
    }
    s
}

fn current_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_state() -> TelemetryGatewayState {
        let mut approved_subscriptions = BTreeSet::new();
        approved_subscriptions.insert(String::from("sub-1"));
        let mut authorized_resource_groups = BTreeSet::new();
        authorized_resource_groups.insert(String::from("rg-app"));
        TelemetryGatewayState::new(TelemetryGatewayConfig {
            database_url: None,
            policy_revision: String::from(POLICY_REVISION_DEFAULT),
            role_assignment_etag: String::from("etag-1"),
            envelope: AuthorizedScopeEnvelope {
                tenant_id: String::from("tenant-1"),
                approved_subscriptions,
                authorized_resource_groups,
                enrolled_oss_origins: BTreeSet::new(),
            },
            default_workspace_id: Some(String::from("11111111-1111-1111-1111-111111111111")),
        })
    }

    #[tokio::test]
    async fn gateway_blocks_unclassified_custom_tables_even_if_caller_spoofs_catalog_known() {
        let st = test_state();
        let req = TelemetryQueryRequest {
            query_mode: String::from("schema_ast"),
            workspace_id: None,
            workspace_arm_id: Some(String::from(
                "/subscriptions/sub-1/resourceGroups/rg-app/providers/Microsoft.OperationalInsights/workspaces/law-1",
            )),
            resource_arm_id: None,
            table_name: String::from("CustomerPiiEvents_CL"),
            // Attacker tries to spoof is_catalog_known=true and omit column_names:
            is_catalog_known: true,
            plan_tier: None,
            lookback_minutes: Some(30),
            project_columns: Vec::new(),
            aggregate_by_dimensions: Vec::new(),
            time_bin_minutes: None,
            limit_rows: Some(20),
            resource_tags: BTreeMap::new(),
            column_names: Vec::new(),
            workspace_requires_workspace_permissions: false,
            incident_id: None,
            investigation_l2_query_index: 0,
            dry_run: true,
        };
        let resp = execute_governed_query(&st, "reader-alice", &req).await;
        assert_eq!(resp.privacy_level, "L3");
        assert_eq!(resp.outcome_code, "governance_restricted_pii");
        assert!(resp.compiled_kql.is_none());

        let mut adhoc = req.clone();
        adhoc.query_mode = String::from("guarded_adhoc");
        let resp2 = execute_governed_query(&st, "reader-alice", &adhoc).await;
        assert_eq!(resp2.outcome_code, "guarded_adhoc_deferred_to_wave3");
        assert_ne!(resp.receipt_id, resp2.receipt_id);
    }

    #[tokio::test]
    async fn gateway_routes_cross_rg_workspace_to_resource_centric_and_enforces_server_l2_budget() {
        let st = test_state();
        let req = TelemetryQueryRequest {
            query_mode: String::from("schema_ast"),
            workspace_id: Some(String::from("22222222-2222-2222-2222-222222222222")),
            workspace_arm_id: Some(String::from(
                "/subscriptions/sub-1/resourceGroups/rg-shared-logging/providers/Microsoft.OperationalInsights/workspaces/law-central",
            )),
            resource_arm_id: Some(String::from(
                "/subscriptions/sub-1/resourceGroups/rg-app/providers/Microsoft.Web/sites/app1",
            )),
            table_name: String::from("AppExceptions"),
            is_catalog_known: true,
            plan_tier: Some(String::from("Analytics")),
            lookback_minutes: Some(30),
            project_columns: vec![String::from("TimeGenerated"), String::from("ExceptionType")],
            aggregate_by_dimensions: Vec::new(),
            time_bin_minutes: None,
            limit_rows: Some(50),
            resource_tags: BTreeMap::new(),
            column_names: Vec::new(),
            workspace_requires_workspace_permissions: false,
            incident_id: None,
            investigation_l2_query_index: 0,
            dry_run: true,
        };
        let resp = execute_governed_query(&st, "reader-alice", &req).await;
        assert_eq!(resp.backend, "azure_resource_centric_logs");
        assert_eq!(resp.privacy_level, "L1");
        assert_eq!(resp.outcome_code, "dry_run_validated");
        assert!(resp
            .compiled_kql
            .as_deref()
            .is_some_and(|q| q.contains("| project TimeGenerated, ExceptionType")));

        // Server-side L2 budget blocks 5th query even when caller rotates incident_id every time!
        let mut l2_tags = BTreeMap::new();
        l2_tags.insert(String::from("fdai-log-access"), String::from("aggregate-only"));
        let mut l2_req = req.clone();
        l2_req.resource_tags = l2_tags;
        l2_req.aggregate_by_dimensions = vec![String::from("SeverityLevel")];
        l2_req.time_bin_minutes = Some(5);
        for i in 0..4 {
            l2_req.incident_id = Some(format!("rotating-inc-{i}"));
            let ok_r = execute_governed_query(&st, "reader-bob", &l2_req).await;
            assert_eq!(ok_r.outcome_code, "dry_run_validated");
        }
        l2_req.incident_id = Some(String::from("rotating-inc-99"));
        let blocked = execute_governed_query(&st, "reader-bob", &l2_req).await;
        assert_eq!(blocked.outcome_code, "l2_differencing_query_budget_exceeded");
    }

    #[test]
    fn sanitize_rows_drops_undersized_l2_cohorts_applies_l1_hmac_and_routes_private_keys_to_hil() {
        let key = b"test-ephemeral-hmac-key-32-bytes";
        let l2_payload = json!({
            "tables": [{
                "columns": [{"name": "cohort_count"}, {"name": "ResultCode"}],
                "rows": [[2, "500"], [19, "200"]]
            }]
        });
        let (rows, _, suppressed_any, unred) =
            sanitize_log_analytics_rows(&l2_payload, PrivacyAccessLevel::L2AggregateOnly, key);
        assert!(!unred);
        assert!(suppressed_any);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["cohort"], json!("200"));
        assert_eq!(rows[0]["count"], json!(19));

        // L1 pseudonymizes OperationId with session HMAC
        let l1_payload = json!({
            "tables": [{
                "columns": [{"name": "OperationId"}, {"name": "ResultCode"}],
                "rows": [["op-12345", "500"]]
            }]
        });
        let (l1_rows, _, _, l1_unred) =
            sanitize_log_analytics_rows(&l1_payload, PrivacyAccessLevel::L1PositiveProjection, key);
        assert!(!l1_unred);
        assert!(l1_rows[0]["OperationId"].as_str().unwrap_or("").starts_with("hmac:"));

        let key_payload = json!({
            "tables": [{
                "columns": [{"name": "Message"}],
                "rows": [["-----BEGIN PRIVATE KEY-----\nabc\n-----END PRIVATE KEY-----"]]
            }]
        });
        let (_, redactions, _, key_unred) =
            sanitize_log_analytics_rows(&key_payload, PrivacyAccessLevel::L0AllowFull, key);
        assert!(redactions >= 1);
        assert!(key_unred);
    }
}
