// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part1_shared_https_client` split from `telemetry_gateway`.

#[allow(unused_imports)]
use super::*;


pub(super) static RECEIPT_SEQ: AtomicU64 = AtomicU64::new(1);
pub(super) static SHARED_HTTPS_CLIENT: OnceLock<Client<HttpsConnector<HttpConnector>, Full<Bytes>>> =
    OnceLock::new();

pub const POLICY_REVISION_DEFAULT: &str = "2026-12-01.1";
pub(super) const LOG_ANALYTICS_API_ORIGIN: &str = "https://api.loganalytics.io";
pub(super) const LOG_ANALYTICS_SCOPE: &str = "https://api.loganalytics.io/";
pub(super) const GATEWAY_HTTP_TIMEOUT_SECS: u64 = 12;
pub(super) const GATEWAY_MAX_RESPONSE_BYTES: usize = 2 * 1024 * 1024;
pub(super) const TOKEN_CACHE_TTL: Duration = Duration::from_secs(25 * 60);
pub(super) const TOKEN_EXPIRY_SAFETY_MARGIN_SECS: i64 = 120;
pub(super) const MAX_L2_BUDGET_TRACKER_ENTRIES: usize = 4_096;
pub(super) const MAX_CONCURRENT_QUERIES_PER_WORKSPACE: usize = 4;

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
        if let Ok(raw) = fdai_contracts::runtime_settings::var("FDAI_ENROLLED_OSS_ORIGINS") {
            for tok in raw.split([',', ';']) {
                let clean = tok.trim().trim_end_matches('/');
                if clean.starts_with("https://") {
                    enrolled_oss_origins.insert(clean.to_ascii_lowercase());
                }
            }
        }

        let default_workspace_id = fdai_contracts::runtime_settings::var("FDAI_MONITOR_WORKSPACE_ID")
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
pub(super) struct CachedToken {
    pub(super) token: String,
    pub(super) expires_at: Instant,
}

#[derive(Clone)]
pub struct TelemetryGatewayState {
    pub(super) config: Arc<TelemetryGatewayConfig>,
    pub(super) token_cache: Arc<RwLock<Option<CachedToken>>>,
    /// Server-enforced L2 aggregate query budget per `(principal, table, scope)` within a 1h window.
    pub(super) l2_budget_tracker: Arc<RwLock<BTreeMap<String, (u32, Instant)>>>,
    /// Per-workspace bounded concurrency semaphores (max 4 concurrent queries per workspace).
    pub(super) workspace_semaphores: Arc<RwLock<BTreeMap<String, Arc<Semaphore>>>>,
    /// Ephemeral process-scoped session HMAC key for L1 pseudonymization (never persisted).
    pub(super) session_hmac_key: Arc<[u8; 32]>,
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
        let key = fdai_contracts::digest::sha256_bytes(seed.as_bytes());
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

    pub(super) async fn effective_envelope(&self) -> AuthorizedScopeEnvelope {
        let mut env = self.config.envelope.clone();
        let Some(dsn) = self.config.database_url.as_deref() else {
            return env;
        };
        let Ok(pg_cfg) = PgConnectionConfig::from_dsn(dsn) else {
            return env;
        };
        let Ok(mut client) = PgWireClient::connect(&pg_cfg).await else {
            return env;
        };
        if let Ok(q) = client
            .simple_query(
                "SELECT value::text FROM state_kv WHERE key = 'settings:onboarding:azure-scope:v1' LIMIT 1",
            )
            .await
        {
            if let Some(raw) = q
                .rows
                .first()
                .and_then(|r| r.first())
                .and_then(|v| v.as_deref())
            {
                for sub in crate::azure_inventory_observer::parse_saved_azure_scope_subscription_ids(raw) {
                    env.approved_subscriptions.insert(sub.to_ascii_lowercase());
                }
            }
        }
        let _ = client.terminate().await;
        env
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

    pub(super) async fn workspace_semaphore(&self, ws_key: &str) -> Arc<Semaphore> {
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

    pub(super) async fn acquire_log_analytics_token(&self, force_refresh: bool) -> Result<String, String> {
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
    let auth = OperatorAuthenticator::from_env_for_request().await.map_err(|err| {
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

pub(super) async fn handle_gateway_status(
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

    let eff_env = state.effective_envelope().await;
    (
        StatusCode::OK,
        Json(json!({
            "status": "ready",
            "execution_authority": false,
            "policy_revision": state.config.policy_revision,
            "approved_subscription_count": eff_env.approved_subscriptions.len(),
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

pub(super) async fn handle_governed_query(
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
pub(super) fn empty_gateway_response(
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
        let eff_env = state.effective_envelope().await;
        if eff_env.check_arm_scope(ws_arm) != ScopeMembership::InsideEnvelope {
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
        let eff_env = state.effective_envelope().await;
        if eff_env.check_arm_scope(res_arm) != ScopeMembership::InsideEnvelope {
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

pub(super) async fn handle_list_permission_decisions(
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

pub(super) async fn handle_record_permission_decision(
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
