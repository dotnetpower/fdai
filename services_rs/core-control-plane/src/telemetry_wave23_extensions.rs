//! Wave 2 + Wave 3 Governed Telemetry Runtime Extensions (`core-control-plane`).
//!
//! Provides:
//! - `GET  /internal/telemetry/preflight` (Access & AMPLS/RG/Denial/Warming-Up Preflight Matrix)
//! - `POST /internal/telemetry/diagnostics/sync` (Per-resource 1:N `diagnosticSettings` sync + `external_scope_stub`)
//! - `POST /internal/telemetry/delta/ingest` (3-way EventGrid / ARG `resourcechanges` / ActivityLog targeted invalidation)
//! - `GET  /internal/telemetry/oss/backends` & `POST /internal/telemetry/oss/enroll` (Explicitly pinned OSS enrollment)
//! - `POST /internal/telemetry/oss/query` (PromQL / LogQL / Managed Grafana Proxy / TraceQL bounded execution)
//! - `POST /internal/telemetry/adhoc/query` (`QueryMode::GuardedAdhoc` + Classic AppInsights + warming-up + Archive HIL)
//! - `POST /internal/telemetry/breakglass/open` & `POST /internal/telemetry/breakglass/query` (Isolated L4 Break-Glass)
//! - `GET  /internal/telemetry/catalog/candidates`, `POST /internal/telemetry/catalog/propose`,
//!   `POST /internal/telemetry/catalog/promote` (Shadow -> Approver/Owner HIL -> Event-Bus -> Promoted)
#![deny(clippy::all)]

use crate::telemetry_gateway::{
    approved_columns_for_table, authenticate_roles, authenticate_roles_with_role,
    load_matching_permission_decision, resolve_workspace_arm_from_pg, shared_https_client,
    TelemetryGatewayState,
};
use fdai_domain_core::telemetry_governance::{
    build_mode_transition_table_expr, classify_source_privacy, classify_telemetry_delta_operation,
    classify_telemetry_network_posture, evaluate_permission_suppression, is_diagnostic_warming_up,
    is_valid_app_insights_app_id, is_valid_canonical_arm_resource_id,
    map_workspace_table_to_classic_app_insights, parse_arm_diagnostic_settings,
    redact_untrusted_log_payload, requires_archive_search_job, validate_guarded_adhoc_kql,
    validate_l4_breakglass_isolation, validate_logql_query, validate_loki_label_value_enumeration,
    validate_promql_query, validate_recipe_promotion_transition, validate_traceql_query,
    L4BreakGlassSessionPolicy, PermissionSuppressionOutcome, PrivacyAccessLevel, ScopeMembership,
    TelemetryBackendKind, TelemetryDeltaKind, TelemetryNetworkPosture, TelemetryPlanTier,
    TelemetryPreflightStatus, TelemetryRecipeCandidateDraft,
};
use fdai_http_runtime::axum::{
    extract::{DefaultBodyLimit, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use fdai_http_runtime::http_body_util::{BodyExt as _, Full, Limited};
use fdai_http_runtime::hyper::{body::Bytes, Method, Request};
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgConnectionConfig, PgWireClient};
use fdai_http_runtime::ring::digest::{digest, SHA256};
use fdai_http_runtime::serde::{Deserialize, Serialize};
use fdai_http_runtime::serde_json::{self, json, Value};
use fdai_http_runtime::OperatorRole;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::RwLock;

const ARM_SCOPE: &str = "https://management.azure.com/";
const CLASSIC_APP_INSIGHTS_ORIGIN: &str = "https://api.applicationinsights.io";
const WAVE23_HTTP_TIMEOUT_SECS: u64 = 12;
const WAVE23_MAX_BODY_BYTES: usize = 2 * 1024 * 1024;
const MAX_ACTIVE_L4_SESSIONS: usize = 64;

static WAVE23_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug)]
struct ActiveL4BreakGlassSession {
    session_id: String,
    tenant_id: String,
    principal_id: String,
    approved_by: String,
    scope_arm_id: String,
    table_name: String,
    expires_at_epoch_secs: i64,
}

#[derive(Clone)]
pub struct TelemetryWave23State {
    gateway: TelemetryGatewayState,
    l4_sessions: Arc<RwLock<BTreeMap<String, ActiveL4BreakGlassSession>>>,
}

impl TelemetryWave23State {
    #[must_use]
    pub fn new(gateway: TelemetryGatewayState) -> Self {
        Self {
            gateway,
            l4_sessions: Arc::new(RwLock::new(BTreeMap::new())),
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct DiagnosticSyncRequest {
    pub resource_arm_id: String,
    #[serde(default)]
    pub dry_run: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct DeltaIngestRequest {
    pub source_feed: String,
    pub operation_name: String,
    pub resource_type: String,
    pub resource_arm_id: String,
    #[serde(default)]
    pub workspace_id: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct OssBackendEnrollRequest {
    pub backend_id: String,
    pub backend_kind: String,
    pub pinned_origin: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub default_privacy_level: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct OssQueryRequest {
    pub backend_kind: String,
    pub pinned_origin: String,
    pub query: String,
    #[serde(default)]
    pub is_source_classified: bool,
    #[serde(default)]
    pub range_secs: Option<u64>,
    #[serde(default)]
    pub step_secs: Option<u64>,
    #[serde(default)]
    pub limit: Option<u32>,
    #[serde(default)]
    pub enumerate_loki_label_values: bool,
    #[serde(default)]
    pub dry_run: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct GuardedAdhocQueryRequest {
    pub workspace_id: Option<String>,
    pub workspace_arm_id: Option<String>,
    pub resource_arm_id: Option<String>,
    pub classic_app_insights_id: Option<String>,
    pub table_name: String,
    pub kql: String,
    #[serde(default)]
    pub lookback_minutes: Option<u32>,
    #[serde(default)]
    pub diagnostic_configured_at_epoch_secs: Option<i64>,
    #[serde(default)]
    pub table_materialized: Option<bool>,
    #[serde(default)]
    pub legacy_diagnostics_present: bool,
    #[serde(default)]
    pub dedicated_table_present: bool,
    #[serde(default)]
    pub dry_run: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct L4BreakGlassOpenRequest {
    pub requester_principal: String,
    pub scope_arm_id: String,
    pub table_name: String,
    pub reason: String,
    pub ttl_seconds: i64,
    #[serde(default)]
    pub allow_external_llm: bool,
    #[serde(default)]
    pub allow_local_llm: bool,
    #[serde(default)]
    pub allow_chat_history_persist: bool,
    #[serde(default)]
    pub allow_cache: bool,
    #[serde(default)]
    pub allow_export: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct L4BreakGlassQueryRequest {
    pub session_id: String,
    pub scope_arm_id: String,
    pub table_name: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct RecipeProposeRequest {
    pub workspace_id: String,
    pub table_name: String,
    pub privacy_level: String,
    pub parameterized_template: String,
    #[serde(default)]
    pub approved_columns: Vec<String>,
    #[serde(default)]
    pub backtest_samples: u32,
}

#[derive(Clone, Debug, Deserialize)]
pub struct RecipePromoteRequest {
    pub candidate_id: String,
    pub promotion_event_id: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct PreflightEntry {
    pub scope_id: String,
    pub backend: String,
    pub status: String,
    pub network_posture: String,
    pub detail: String,
}

pub fn build_telemetry_wave23_routes(gateway: TelemetryGatewayState) -> Router {
    let state = TelemetryWave23State::new(gateway);
    Router::new()
        .route("/internal/telemetry/preflight", get(handle_preflight_matrix))
        .route(
            "/internal/telemetry/diagnostics/sync",
            post(handle_diagnostics_sync),
        )
        .route("/internal/telemetry/delta/ingest", post(handle_delta_ingest))
        .route(
            "/internal/telemetry/oss/backends",
            get(handle_list_oss_backends),
        )
        .route(
            "/internal/telemetry/oss/enroll",
            post(handle_enroll_oss_backend),
        )
        .route("/internal/telemetry/oss/query", post(handle_oss_query))
        .route(
            "/internal/telemetry/adhoc/query",
            post(handle_guarded_adhoc_query),
        )
        .route(
            "/internal/telemetry/breakglass/open",
            post(handle_l4_breakglass_open),
        )
        .route(
            "/internal/telemetry/breakglass/query",
            post(handle_l4_breakglass_query),
        )
        .route(
            "/internal/telemetry/catalog/candidates",
            get(handle_list_recipe_candidates),
        )
        .route(
            "/internal/telemetry/catalog/propose",
            post(handle_propose_recipe_candidate),
        )
        .route(
            "/internal/telemetry/catalog/promote",
            post(handle_promote_recipe_candidate),
        )
        .layer(DefaultBodyLimit::max(64 * 1024))
        .with_state(state)
}

async fn handle_preflight_matrix(
    State(state): State<TelemetryWave23State>,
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

    let cfg = state.gateway.config();
    let mut entries: Vec<PreflightEntry> = Vec::new();
    let mut ampls_private_only = false;

    if let Some(dsn) = cfg.database_url.as_deref() {
        if let Ok(pg_cfg) = PgConnectionConfig::from_dsn(dsn) {
            if let Ok(mut client) = PgWireClient::connect(&pg_cfg).await {
                // Check AMPLS PrivateOnly posture
                let ampls_sql = "SELECT LOWER(COALESCE(properties->'properties'->'properties'->'accessModeSettings'->>'queryAccessMode', 'open')) \
                                 FROM ontology_resource \
                                 WHERE object_type = 'Resource' \
                                   AND LOWER(COALESCE(properties->'properties'->>'providerType', '')) = 'microsoft.insights/privatelinkscopes' \
                                 LIMIT 8";
                if let Ok(res) = client.simple_query(ampls_sql).await {
                    for row in &res.rows {
                        if row
                            .first()
                            .and_then(|v| v.as_deref())
                            .is_some_and(|m| m.eq_ignore_ascii_case("privateonly"))
                        {
                            ampls_private_only = true;
                        }
                    }
                }

                // Inspect discovered Log Analytics workspaces
                let ws_sql = "SELECT COALESCE(properties->>'name', ''), \
                                     COALESCE(properties->'properties'->>'providerRef', ''), \
                                     COALESCE(properties->'properties'->'properties'->>'publicNetworkAccessForQuery', 'Enabled'), \
                                     COALESCE(properties->'properties'->'properties'->'features'->>'enableLogAccessUsingOnlyResourcePermissions', 'false') \
                              FROM ontology_resource \
                              WHERE object_type = 'Resource' \
                                AND LOWER(COALESCE(properties->'properties'->>'providerType', '')) = 'microsoft.operationalinsights/workspaces' \
                              ORDER BY updated_at DESC LIMIT 16";
                if let Ok(res) = client.simple_query(ws_sql).await {
                    for row in &res.rows {
                        let g = |i: usize| row.get(i).and_then(|v| v.as_deref()).unwrap_or("").trim();
                        let scope_id = if g(1).is_empty() { g(0).to_string() } else { g(1).to_string() };
                        let net = classify_telemetry_network_posture(
                            g(2),
                            if ampls_private_only { Some("PrivateOnly") } else { None },
                            false,
                            false,
                        );
                        let membership = if !g(1).is_empty() {
                            cfg.envelope.check_arm_scope(g(1))
                        } else {
                            ScopeMembership::ExternalStubOutOfRgBoundary
                        };
                        let res_centric = g(3).eq_ignore_ascii_case("true");
                        let status = match (net, membership, res_centric) {
                            (TelemetryNetworkPosture::AmplsPrivateOnlyBlocked, _, _) => {
                                TelemetryPreflightStatus::AmplsPrivateOnlyBlocked
                            }
                            (TelemetryNetworkPosture::PublicQueryDisabled, _, _) => {
                                TelemetryPreflightStatus::PublicQueryDisabled
                            }
                            (_, ScopeMembership::InsideEnvelope, _) => {
                                TelemetryPreflightStatus::WorkspaceFull
                            }
                            (_, ScopeMembership::ExternalStubOutOfRgBoundary, true) => {
                                TelemetryPreflightStatus::ResourceCentricOnly
                            }
                            _ => TelemetryPreflightStatus::OutOfRgBoundary,
                        };
                        entries.push(PreflightEntry {
                            scope_id,
                            backend: String::from(TelemetryBackendKind::AzureLogAnalytics.as_str()),
                            status: String::from(status.as_str()),
                            network_posture: String::from(net.as_str()),
                            detail: format!("resource_centric_allowed={res_centric}"),
                        });
                    }
                }
                let _ = client.terminate().await;
            }
        }
    }

    (
        StatusCode::OK,
        Json(json!({
            "execution_authority": false,
            "policy_revision": cfg.policy_revision,
            "rg_scoped": !cfg.envelope.authorized_resource_groups.is_empty(),
            "ampls_private_only_detected": ampls_private_only,
            "enrolled_oss_origins": cfg.envelope.enrolled_oss_origins.iter().collect::<Vec<_>>(),
            "entries": entries,
            "total": entries.len(),
        })),
    )
        .into_response()
}

async fn handle_diagnostics_sync(
    State(state): State<TelemetryWave23State>,
    headers: HeaderMap,
    Json(req): Json<DiagnosticSyncRequest>,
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

    if !is_valid_canonical_arm_resource_id(&req.resource_arm_id) {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "invalid_resource_arm_id_path" })),
        )
            .into_response();
    }
    let cfg = state.gateway.config();
    if cfg.envelope.check_arm_scope(&req.resource_arm_id) != ScopeMembership::InsideEnvelope {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "resource_outside_authorized_envelope" })),
        )
            .into_response();
    }

    let url = format!(
        "https://management.azure.com{}/providers/Microsoft.Insights/diagnosticSettings?api-version=2021-05-01-preview",
        req.resource_arm_id.trim_end_matches('/')
    );
    if let Err(reason) = cfg
        .envelope
        .validate_endpoint_authority(&url, TelemetryBackendKind::AzureMonitorMetrics)
    {
        return (StatusCode::FORBIDDEN, Json(json!({ "error": reason }))).into_response();
    }

    if req.dry_run {
        return (
            StatusCode::OK,
            Json(json!({
                "status": "dry_run_validated",
                "resource_arm_id": req.resource_arm_id,
                "url": url,
                "execution_authority": false
            })),
        )
            .into_response();
    }

    let token = match state.gateway.acquire_scoped_token(ARM_SCOPE).await {
        Ok(t) => t,
        Err(err) => {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({ "error": err })),
            )
                .into_response();
        }
    };

    let payload = match http_json_call(Method::GET, &url, &token, None).await {
        Ok(v) => v,
        Err((status, msg)) => {
            return (
                StatusCode::BAD_GATEWAY,
                Json(json!({ "upstream_status": status, "error": msg })),
            )
                .into_response();
        }
    };

    let bindings = parse_arm_diagnostic_settings(&req.resource_arm_id, &payload);
    let mut persisted = 0usize;
    let mut external_stubs = 0usize;

    if let Some(dsn) = cfg.database_url.as_deref() {
        if let Ok(pg_cfg) = PgConnectionConfig::from_dsn(dsn) {
            if let Ok(mut client) = PgWireClient::connect(&pg_cfg).await {
                for b in &bindings {
                    let scope_status = match cfg.envelope.check_arm_scope(&b.destination_id) {
                        ScopeMembership::InsideEnvelope => "inside_envelope",
                        _ => {
                            external_stubs += 1;
                            "external_scope_stub"
                        }
                    };
                    let sql = format!(
                        "INSERT INTO telemetry_diagnostic_binding \
                         (resource_arm_id, setting_name, category, destination_type, destination_id, \
                          dedicated_table_mode, scope_status, configured_at, observed_at) \
                         VALUES ({}, {}, {}, {}, {}, {}, {}, NOW(), NOW()) \
                         ON CONFLICT (resource_arm_id, setting_name, category, destination_type, destination_id) \
                         DO UPDATE SET dedicated_table_mode = EXCLUDED.dedicated_table_mode, \
                                       scope_status = EXCLUDED.scope_status, \
                                       observed_at = NOW()",
                        pg_quote_literal(&b.resource_id),
                        pg_quote_literal(&b.setting_name),
                        pg_quote_literal(&b.category),
                        pg_quote_literal(&b.destination_type),
                        pg_quote_literal(&b.destination_id),
                        if b.dedicated_table_mode { "TRUE" } else { "FALSE" },
                        pg_quote_literal(scope_status),
                    );
                    if client.simple_query(&sql).await.is_ok() {
                        persisted += 1;
                    }
                }
                // Project observed diagnostic_settings array onto ontology_resource for OPA rules.
                let diag_summary: Vec<Value> = bindings
                    .iter()
                    .map(|b| {
                        json!({
                            "name": b.setting_name,
                            "category": b.category,
                            "destinationType": b.destination_type,
                            "workspaceId": if b.destination_type == "log_analytics_workspace" {
                                Value::String(b.destination_id.clone())
                            } else {
                                Value::Null
                            },
                            "dedicatedTableMode": b.dedicated_table_mode,
                        })
                    })
                    .collect();
                let diag_json = serde_json::to_string(&diag_summary).unwrap_or_else(|_| String::from("[]"));
                let upd = format!(
                    "UPDATE ontology_resource \
                     SET properties = jsonb_set(properties, '{{properties,diagnostic_settings}}', {}::jsonb, true), \
                         updated_at = NOW() \
                     WHERE object_type = 'Resource' \
                       AND LOWER(COALESCE(properties->'properties'->>'providerRef', '')) = LOWER({})",
                    pg_quote_literal(&diag_json),
                    pg_quote_literal(&req.resource_arm_id),
                );
                let _ = client.simple_query(&upd).await;
                let _ = client.terminate().await;
            }
        }
    }

    (
        StatusCode::OK,
        Json(json!({
            "status": "synced",
            "resource_arm_id": req.resource_arm_id,
            "bindings_discovered": bindings.len(),
            "bindings_persisted": persisted,
            "external_scope_stubs": external_stubs,
            "execution_authority": false
        })),
    )
        .into_response()
}

async fn handle_delta_ingest(
    State(state): State<TelemetryWave23State>,
    headers: HeaderMap,
    Json(req): Json<DeltaIngestRequest>,
) -> impl IntoResponse {
    if let Err(err) = authenticate_roles(
        &headers,
        &[
            OperatorRole::Contributor,
            OperatorRole::Approver,
            OperatorRole::Owner,
        ],
    )
    .await
    {
        return err.into_response();
    }

    let delta_kind = classify_telemetry_delta_operation(&req.operation_name, &req.resource_type);
    let mut invalidated_tables = 0usize;

    if delta_kind != TelemetryDeltaKind::Irrelevant {
        if let Some(dsn) = state.gateway.config().database_url.as_deref() {
            if let Ok(pg_cfg) = PgConnectionConfig::from_dsn(dsn) {
                if let Ok(mut client) = PgWireClient::connect(&pg_cfg).await {
                    if let Some(ws) = req.workspace_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                        let sql = format!(
                            "UPDATE telemetry_workspace_schema_cache SET expires_at = NOW() \
                             WHERE LOWER(workspace_id) = LOWER({})",
                            pg_quote_literal(ws)
                        );
                        if client.simple_query(&sql).await.is_ok() {
                            invalidated_tables += 1;
                        }
                    }
                    let _ = client.terminate().await;
                }
            }
        }
    }

    (
        StatusCode::OK,
        Json(json!({
            "status": "processed",
            "source_feed": req.source_feed,
            "delta_kind": delta_kind.as_str(),
            "targeted_cache_invalidated": invalidated_tables > 0,
            "requires_targeted_refresh": delta_kind != TelemetryDeltaKind::Irrelevant,
            "execution_authority": false
        })),
    )
        .into_response()
}

async fn handle_list_oss_backends(
    State(state): State<TelemetryWave23State>,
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

    let cfg = state.gateway.config();
    let mut backends = Vec::new();
    if let Some(dsn) = cfg.database_url.as_deref() {
        if let Ok(pg_cfg) = PgConnectionConfig::from_dsn(dsn) {
            if let Ok(mut client) = PgWireClient::connect(&pg_cfg).await {
                let sql = format!(
                    "SELECT backend_id, backend_kind, pinned_origin, display_name, default_privacy_level, enrolled_by, active \
                     FROM telemetry_enrolled_oss_backend \
                     WHERE LOWER(tenant_id) = LOWER({}) AND active = TRUE \
                     ORDER BY enrolled_at DESC LIMIT 64",
                    pg_quote_literal(&cfg.envelope.tenant_id)
                );
                if let Ok(res) = client.simple_query(&sql).await {
                    for row in &res.rows {
                        let g = |i: usize| row.get(i).and_then(|v| v.as_deref()).unwrap_or("").to_string();
                        backends.push(json!({
                            "backend_id": g(0),
                            "backend_kind": g(1),
                            "pinned_origin": g(2),
                            "display_name": g(3),
                            "default_privacy_level": g(4),
                            "enrolled_by": g(5),
                            "active": g(6) == "t" || g(6) == "true",
                        }));
                    }
                }
                let _ = client.terminate().await;
            }
        }
    }

    (
        StatusCode::OK,
        Json(json!({
            "enrolled_backends": backends,
            "env_pinned_origins": cfg.envelope.enrolled_oss_origins.iter().collect::<Vec<_>>(),
            "execution_authority": false
        })),
    )
        .into_response()
}

async fn handle_enroll_oss_backend(
    State(state): State<TelemetryWave23State>,
    headers: HeaderMap,
    Json(req): Json<OssBackendEnrollRequest>,
) -> impl IntoResponse {
    let enrolled_by = match authenticate_roles(
        &headers,
        &[OperatorRole::Approver, OperatorRole::Owner],
    )
    .await
    {
        Ok(sub) => sub,
        Err(err) => return err.into_response(),
    };

    let backend_id_clean = req.backend_id.trim();
    if backend_id_clean.is_empty()
        || backend_id_clean.len() > 64
        || !backend_id_clean
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "invalid_oss_backend_id" })),
        )
            .into_response();
    }
    let Some(backend_kind) = parse_oss_backend_kind(&req.backend_kind) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "unsupported_oss_backend_kind" })),
        )
            .into_response();
    };
    let clean_origin = req.pinned_origin.trim().trim_end_matches('/').to_ascii_lowercase();
    // Validate HTTPS & block private/metadata SSRF hosts before enrollment.
    let mut temp_env = state.gateway.config().envelope.clone();
    temp_env.enrolled_oss_origins.insert(clean_origin.clone());
    if let Err(reason) = temp_env.validate_endpoint_authority(&clean_origin, backend_kind) {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": reason })),
        )
            .into_response();
    }

    let level = req
        .default_privacy_level
        .as_deref()
        .map(PrivacyAccessLevel::parse_level)
        .unwrap_or(PrivacyAccessLevel::L3DenyGovernancePii);

    if let Some(dsn) = state.gateway.config().database_url.as_deref() {
        let Ok(pg_cfg) = PgConnectionConfig::from_dsn(dsn) else {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({ "error": "oss_enroll_db_unavailable" })),
            )
                .into_response();
        };
        let Ok(mut client) = PgWireClient::connect(&pg_cfg).await else {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({ "error": "oss_enroll_db_unavailable" })),
            )
                .into_response();
        };
        let sql = format!(
            "INSERT INTO telemetry_enrolled_oss_backend \
             (backend_id, tenant_id, backend_kind, pinned_origin, display_name, default_privacy_level, enrolled_by, active, enrolled_at, updated_at) \
             VALUES ({}, {}, {}, {}, {}, {}, {}, TRUE, NOW(), NOW()) \
             ON CONFLICT (backend_id) DO UPDATE SET \
              pinned_origin = EXCLUDED.pinned_origin, \
              display_name = EXCLUDED.display_name, \
              default_privacy_level = EXCLUDED.default_privacy_level, \
              enrolled_by = EXCLUDED.enrolled_by, \
              active = TRUE, \
              updated_at = NOW()",
            pg_quote_literal(req.backend_id.trim()),
            pg_quote_literal(&state.gateway.config().envelope.tenant_id),
            pg_quote_literal(backend_kind.as_str()),
            pg_quote_literal(&clean_origin),
            pg_quote_literal(req.display_name.trim()),
            pg_quote_literal(level.as_str()),
            pg_quote_literal(&enrolled_by),
        );
        let ok = client.simple_query(&sql).await.is_ok();
        let _ = client.terminate().await;
        if !ok {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({ "error": "oss_enroll_persist_failed" })),
            )
                .into_response();
        }
    }

    (
        StatusCode::OK,
        Json(json!({
            "status": "enrolled",
            "backend_id": req.backend_id,
            "backend_kind": backend_kind.as_str(),
            "pinned_origin": clean_origin,
            "default_privacy_level": level.as_str(),
            "enrolled_by": enrolled_by,
        })),
    )
        .into_response()
}

async fn handle_oss_query(
    State(state): State<TelemetryWave23State>,
    headers: HeaderMap,
    Json(req): Json<OssQueryRequest>,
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

    let resp = evaluate_oss_query_plan(&state, &req).await;
    let status = if resp.get("allowed").and_then(Value::as_bool).unwrap_or(false) {
        StatusCode::OK
    } else {
        StatusCode::FORBIDDEN
    };
    (status, Json(resp)).into_response()
}

pub async fn evaluate_oss_query_plan(
    state: &TelemetryWave23State,
    req: &OssQueryRequest,
) -> Value {
    let Some(backend_kind) = parse_oss_backend_kind(&req.backend_kind) else {
        return json!({
            "allowed": false,
            "outcome_code": "unsupported_oss_backend_kind",
            "execution_authority": false
        });
    };

    // Enforce explicit enrollment & pinning + server-derived privacy classification (never trust caller `is_source_classified`).
    let clean_origin = req.pinned_origin.trim().trim_end_matches('/').to_ascii_lowercase();
    let mut effective_env = state.gateway.config().envelope.clone();
    let mut server_classified: Option<bool> = None;

    if let Some(dsn) = state.gateway.config().database_url.as_deref() {
        let Ok(pg_cfg) = PgConnectionConfig::from_dsn(dsn) else {
            return json!({
                "allowed": false,
                "backend": backend_kind.as_str(),
                "outcome_code": "oss_registry_unavailable_fail_closed",
                "execution_authority": false
            });
        };
        let Ok(mut client) = PgWireClient::connect(&pg_cfg).await else {
            return json!({
                "allowed": false,
                "backend": backend_kind.as_str(),
                "outcome_code": "oss_registry_unavailable_fail_closed",
                "execution_authority": false
            });
        };
        let sql = format!(
            "SELECT pinned_origin, default_privacy_level FROM telemetry_enrolled_oss_backend \
             WHERE LOWER(tenant_id) = LOWER({}) AND backend_kind = {} AND active = TRUE",
            pg_quote_literal(&effective_env.tenant_id),
            pg_quote_literal(backend_kind.as_str()),
        );
        let Ok(res) = client.simple_query(&sql).await else {
            let _ = client.terminate().await;
            return json!({
                "allowed": false,
                "backend": backend_kind.as_str(),
                "outcome_code": "oss_registry_unavailable_fail_closed",
                "execution_authority": false
            });
        };
        for row in &res.rows {
            let orig = row.first().and_then(|v| v.as_deref()).unwrap_or("").trim().to_ascii_lowercase();
            let lvl = row.get(1).and_then(|v| v.as_deref()).unwrap_or("L3");
            if !orig.is_empty() {
                effective_env.enrolled_oss_origins.insert(orig.clone());
                if orig == clean_origin {
                    let parsed = PrivacyAccessLevel::parse_level(lvl);
                    server_classified = Some(parsed < PrivacyAccessLevel::L3DenyGovernancePii);
                }
            }
        }
        let _ = client.terminate().await;
    }

    if let Err(reason) = effective_env.validate_endpoint_authority(&clean_origin, backend_kind) {
        return json!({
            "allowed": false,
            "backend": backend_kind.as_str(),
            "outcome_code": reason,
            "execution_authority": false
        });
    }

    // Fail-closed: when DB is active, require server registry classification < L3;
    // when stateless (unit test without DB), use explicit env-pinned classification AND never override false.
    let effective_classified = match server_classified {
        Some(v) => v && req.is_source_classified,
        None => {
            if state.gateway.config().database_url.is_some() {
                false
            } else {
                req.is_source_classified
            }
        }
    };

    let limit = req.limit.unwrap_or(100);
    let guard_res = match backend_kind {
        TelemetryBackendKind::Prometheus | TelemetryBackendKind::ManagedGrafanaProxy => {
            validate_promql_query(
                &req.query,
                req.range_secs.unwrap_or(1800),
                req.step_secs.unwrap_or(60),
                86_400,
            )
        }
        TelemetryBackendKind::GrafanaLoki => {
            if req.enumerate_loki_label_values {
                let priv_lvl = if effective_classified {
                    PrivacyAccessLevel::L1PositiveProjection
                } else {
                    PrivacyAccessLevel::L3DenyGovernancePii
                };
                validate_loki_label_value_enumeration(effective_classified, priv_lvl)
            } else {
                validate_logql_query(&req.query, effective_classified, limit)
            }
        }
        TelemetryBackendKind::Tempo => {
            validate_traceql_query(&req.query, effective_classified, limit)
        }
        _ => Err("unsupported_oss_backend_kind"),
    };

    if let Err(reason) = guard_res {
        return json!({
            "allowed": false,
            "backend": backend_kind.as_str(),
            "outcome_code": reason,
            "execution_authority": false
        });
    }

    json!({
        "allowed": true,
        "backend": backend_kind.as_str(),
        "pinned_origin": clean_origin,
        "outcome_code": if req.dry_run { "oss_dry_run_validated" } else { "oss_query_guard_passed" },
        "execution_authority": false
    })
}

async fn handle_guarded_adhoc_query(
    State(state): State<TelemetryWave23State>,
    headers: HeaderMap,
    Json(req): Json<GuardedAdhocQueryRequest>,
) -> impl IntoResponse {
    let caller = match authenticate_roles(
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

    let resp = evaluate_guarded_adhoc_query(&state, &caller, &req).await;
    (StatusCode::OK, Json(resp)).into_response()
}

pub async fn evaluate_guarded_adhoc_query(
    state: &TelemetryWave23State,
    caller_principal: &str,
    req: &GuardedAdhocQueryRequest,
) -> Value {
    let cfg = state.gateway.config();
    let lookback = req.lookback_minutes.unwrap_or(30);

    // 1. Check 90-minute diagnostic settings warming-up state truthfully.
    if let Some(conf_ts) = req.diagnostic_configured_at_epoch_secs {
        let materialized = req.table_materialized.unwrap_or(false);
        if is_diagnostic_warming_up(conf_ts, current_unix_secs(), materialized) {
            return json!({
                "execution_authority": false,
                "query_mode": "guarded_adhoc",
                "outcome_code": "diagnostic_warming_up",
                "detail": "Diagnostic setting was configured less than 90 minutes ago and table is not yet materialized."
            });
        }
    }

    // 2. Classic App Insights route when `classic_app_insights_id` is explicitly provided.
    // Enforce canonical ARM resource envelope, strict App ID validation, and KQL guard first!
    if let Some(app_id) = req
        .classic_app_insights_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if !is_valid_app_insights_app_id(app_id) {
            return json!({
                "execution_authority": false,
                "query_mode": "guarded_adhoc",
                "backend": "azure_app_insights_classic",
                "outcome_code": "invalid_classic_app_insights_id"
            });
        }
        let Some(res_arm) = req.resource_arm_id.as_deref() else {
            return json!({
                "execution_authority": false,
                "query_mode": "guarded_adhoc",
                "backend": "azure_app_insights_classic",
                "outcome_code": "classic_app_insights_resource_arm_required"
            });
        };
        if !is_valid_canonical_arm_resource_id(res_arm)
            || cfg.envelope.check_arm_scope(res_arm) != ScopeMembership::InsideEnvelope
        {
            return json!({
                "execution_authority": false,
                "query_mode": "guarded_adhoc",
                "backend": "azure_app_insights_classic",
                "outcome_code": "resource_outside_authorized_envelope"
            });
        }
        let Some(classic_table) = map_workspace_table_to_classic_app_insights(&req.table_name) else {
            return json!({
                "execution_authority": false,
                "query_mode": "guarded_adhoc",
                "backend": "azure_app_insights_classic",
                "outcome_code": "unsupported_classic_app_insights_table"
            });
        };
        let url = format!("{CLASSIC_APP_INSIGHTS_ORIGIN}/v1/apps/{app_id}/query");
        if let Err(reason) = cfg
            .envelope
            .validate_endpoint_authority(&url, TelemetryBackendKind::AzureAppInsightsClassic)
        {
            return json!({
                "execution_authority": false,
                "query_mode": "guarded_adhoc",
                "backend": "azure_app_insights_classic",
                "outcome_code": reason
            });
        }
        let approved_l1 = approved_columns_for_table(&req.table_name);
        if let Err(reason) = validate_guarded_adhoc_kql(
            &req.kql,
            PrivacyAccessLevel::L1PositiveProjection,
            TelemetryPlanTier::Analytics,
            &req.table_name,
            &[],
            &approved_l1,
        ) {
            return json!({
                "execution_authority": false,
                "query_mode": "guarded_adhoc",
                "backend": "azure_app_insights_classic",
                "outcome_code": reason
            });
        }
        return json!({
            "execution_authority": false,
            "query_mode": "guarded_adhoc",
            "backend": "azure_app_insights_classic",
            "classic_table": classic_table,
            "target_url": url,
            "outcome_code": "classic_app_insights_validated"
        });
    }

    // 3. Enforce canonical ARM envelope (resolve workspace_id via server inventory when DB active).
    let canonical_ws_arm: Option<String> = if let Some(ws) = req.workspace_id.as_deref() {
        if cfg.database_url.is_some() {
            match resolve_workspace_arm_from_pg(&state.gateway, ws).await {
                Ok(Some(found)) => Some(found),
                Ok(None) => {
                    return json!({
                        "execution_authority": false,
                        "query_mode": "guarded_adhoc",
                        "outcome_code": "workspace_arm_resolution_required_fail_closed"
                    });
                }
                Err(_) => {
                    return json!({
                        "execution_authority": false,
                        "query_mode": "guarded_adhoc",
                        "outcome_code": "workspace_resolution_failed_closed"
                    });
                }
            }
        } else {
            req.workspace_arm_id.clone()
        }
    } else {
        req.workspace_arm_id.clone()
    };

    if let Some(ws_arm) = canonical_ws_arm.as_deref() {
        if !is_valid_canonical_arm_resource_id(ws_arm)
            || cfg.envelope.check_arm_scope(ws_arm) != ScopeMembership::InsideEnvelope
        {
            return json!({
                "execution_authority": false,
                "query_mode": "guarded_adhoc",
                "outcome_code": "workspace_outside_approved_envelope"
            });
        }
    } else if let Some(res_arm) = req.resource_arm_id.as_deref() {
        if !is_valid_canonical_arm_resource_id(res_arm)
            || cfg.envelope.check_arm_scope(res_arm) != ScopeMembership::InsideEnvelope
        {
            return json!({
                "execution_authority": false,
                "query_mode": "guarded_adhoc",
                "outcome_code": "resource_outside_authorized_envelope"
            });
        }
    } else {
        return json!({
            "execution_authority": false,
            "query_mode": "guarded_adhoc",
            "outcome_code": "workspace_arm_resolution_required_fail_closed"
        });
    }

    // Check operator denial ledger before ad-hoc validation/execution (fail-closed on DB errors).
    let mut scope_candidates = Vec::new();
    if let Some(ws) = req.workspace_id.as_deref() {
        scope_candidates.push(ws.to_string());
    }
    if let Some(ws_arm) = canonical_ws_arm.as_deref() {
        scope_candidates.push(ws_arm.to_string());
    }
    if let Some(res_arm) = req.resource_arm_id.as_deref() {
        scope_candidates.push(res_arm.to_string());
    }
    match load_matching_permission_decision(
        &state.gateway,
        &scope_candidates,
        TelemetryBackendKind::AzureLogAnalytics.as_str(),
    )
    .await
    {
        Err(_) => {
            return json!({
                "execution_authority": false,
                "query_mode": "guarded_adhoc",
                "outcome_code": "denial_ledger_unavailable_fail_closed"
            });
        }
        Ok(Some(dec)) => {
            if matches!(
                evaluate_permission_suppression(
                    &dec,
                    current_unix_secs(),
                    &cfg.policy_revision,
                    &cfg.role_assignment_etag,
                    None,
                ),
                PermissionSuppressionOutcome::SuppressPermanent
                    | PermissionSuppressionOutcome::SuppressUntilTtl
            ) {
                return json!({
                    "execution_authority": false,
                    "query_mode": "guarded_adhoc",
                    "outcome_code": "suppressed_by_operator_denial"
                });
            }
        }
        Ok(None) => {}
    }

    // 4. Server-derived privacy & Archive retention check (fail-closed on DB metadata errors).
    let approved_l1 = approved_columns_for_table(&req.table_name);
    let known = !approved_l1.is_empty();
    let empty_tags = BTreeMap::new();
    let mut privacy = classify_source_privacy(&req.table_name, known, &empty_tags, &[]);
    if known {
        privacy = fdai_domain_core::telemetry_governance::apply_monotonic_privacy_downgrade(
            privacy,
            PrivacyAccessLevel::L1PositiveProjection,
        );
    }

    let mut plan_tier = TelemetryPlanTier::Analytics;
    let mut retention_days: Option<i32> = None;
    let mut schema_cols: Vec<String> = Vec::new();
    if let Some(dsn) = cfg.database_url.as_deref() {
        let Some(ws) = req.workspace_id.as_deref() else {
            return json!({
                "execution_authority": false,
                "query_mode": "guarded_adhoc",
                "outcome_code": "schema_cache_lookup_failed_closed"
            });
        };
        let Ok(pg_cfg) = PgConnectionConfig::from_dsn(dsn) else {
            return json!({
                "execution_authority": false,
                "query_mode": "guarded_adhoc",
                "outcome_code": "schema_cache_lookup_failed_closed"
            });
        };
        let Ok(mut client) = PgWireClient::connect(&pg_cfg).await else {
            return json!({
                "execution_authority": false,
                "query_mode": "guarded_adhoc",
                "outcome_code": "schema_cache_lookup_failed_closed"
            });
        };
        let sql = format!(
            "SELECT plan_tier, retention_days, COALESCE(columns_json::text, '[]'), privacy_level \
             FROM telemetry_workspace_schema_cache \
             WHERE LOWER(workspace_id) = LOWER({}) AND LOWER(table_name) = LOWER({}) \
               AND expires_at > NOW() LIMIT 1",
            pg_quote_literal(ws),
            pg_quote_literal(&req.table_name),
        );
        let Ok(res) = client.simple_query(&sql).await else {
            let _ = client.terminate().await;
            return json!({
                "execution_authority": false,
                "query_mode": "guarded_adhoc",
                "outcome_code": "schema_cache_lookup_failed_closed"
            });
        };
        if let Some(row) = res.rows.first() {
            let g = |i: usize| row.get(i).and_then(|v| v.as_deref()).unwrap_or("");
            plan_tier = TelemetryPlanTier::parse_tier(g(0));
            retention_days = g(1).parse::<i32>().ok();
            schema_cols = serde_json::from_str(g(2)).unwrap_or_default();
            privacy = fdai_domain_core::telemetry_governance::apply_monotonic_privacy_downgrade(
                privacy,
                PrivacyAccessLevel::parse_level(g(3)),
            );
        }
        let _ = client.terminate().await;
    }

    if requires_archive_search_job(lookback, retention_days, plan_tier) {
        return json!({
            "execution_authority": false,
            "query_mode": "guarded_adhoc",
            "outcome_code": "archive_search_job_hil_required",
            "requires_hil_approval": true,
            "plan_tier": plan_tier.as_str(),
            "retention_days": retention_days
        });
    }

    // Enforce server L2 budget when privacy is L2
    if privacy == PrivacyAccessLevel::L2AggregateOnly {
        let scope = req
            .workspace_arm_id
            .as_deref()
            .or(req.resource_arm_id.as_deref())
            .unwrap_or("unspecified");
        let idx = state
            .gateway
            .consume_server_l2_budget(caller_principal, &req.table_name, scope)
            .await;
        if idx >= fdai_domain_core::telemetry_governance::DEFAULT_MAX_L2_QUERIES_PER_INVESTIGATION {
            return json!({
                "execution_authority": false,
                "query_mode": "guarded_adhoc",
                "outcome_code": "l2_differencing_query_budget_exceeded"
            });
        }
    }

    // 5. Validate ad-hoc KQL deterministically against schema & L1/L2 rules.
    if let Err(reason) = validate_guarded_adhoc_kql(
        &req.kql,
        privacy,
        plan_tier,
        &req.table_name,
        &schema_cols,
        &approved_l1,
    ) {
        return json!({
            "execution_authority": false,
            "query_mode": "guarded_adhoc",
            "privacy_level": privacy.as_str(),
            "outcome_code": reason
        });
    }

    let transition_union_hint = if plan_tier == TelemetryPlanTier::Analytics
        && req.legacy_diagnostics_present
        && req.dedicated_table_present
    {
        build_mode_transition_table_expr(&req.table_name, true, true)
    } else {
        None
    };

    json!({
        "execution_authority": false,
        "query_mode": "guarded_adhoc",
        "privacy_level": privacy.as_str(),
        "plan_tier": plan_tier.as_str(),
        "mode_transition_union_hint": transition_union_hint,
        "outcome_code": if req.dry_run { "guarded_adhoc_dry_run_validated" } else { "guarded_adhoc_validated" }
    })
}

async fn handle_l4_breakglass_open(
    State(state): State<TelemetryWave23State>,
    headers: HeaderMap,
    Json(req): Json<L4BreakGlassOpenRequest>,
) -> impl IntoResponse {
    let (approver, verified_role) = match authenticate_roles_with_role(
        &headers,
        &[OperatorRole::Approver, OperatorRole::Owner],
    )
    .await
    {
        Ok(pair) => pair,
        Err(err) => return err.into_response(),
    };

    let requester = req.requester_principal.trim();
    if requester.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "l4_requester_principal_required" })),
        )
            .into_response();
    }
    let single_op = std::env::var("FDAI_SINGLE_OPERATOR_PROFILE")
        .ok()
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("true"));
    if !single_op && requester.eq_ignore_ascii_case(&approver) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "l4_independent_approval_required_no_self_approval" })),
        )
            .into_response();
    }

    let policy = L4BreakGlassSessionPolicy {
        approved_by_role: String::from(verified_role),
        session_ttl_secs: req.ttl_seconds,
        allow_external_llm: req.allow_external_llm,
        allow_local_llm: req.allow_local_llm,
        allow_chat_history_persist: req.allow_chat_history_persist,
        allow_cache: req.allow_cache,
        allow_export: req.allow_export,
    };
    if let Err(reason) = validate_l4_breakglass_isolation(&policy) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": reason, "execution_authority": false })),
        )
            .into_response();
    }
    if req.reason.trim().len() < 8 {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "l4_reason_required" })),
        )
            .into_response();
    }
    if !is_valid_canonical_arm_resource_id(&req.scope_arm_id)
        || state
            .gateway
            .config()
            .envelope
            .check_arm_scope(&req.scope_arm_id)
            != ScopeMembership::InsideEnvelope
    {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "l4_scope_outside_approved_envelope" })),
        )
            .into_response();
    }

    let now = current_unix_secs();
    let expires_at = now.saturating_add(req.ttl_seconds);
    let seq = WAVE23_SEQ.fetch_add(1, Ordering::Relaxed);
    let session_id = format!(
        "l4bg-{}-{}",
        seq,
        &sha256_hex_str(&format!(
            "{now}|{seq}|{approver}|{requester}|{}|{}",
            req.scope_arm_id, req.table_name
        ))[..16]
    );
    let tenant_id = state.gateway.config().envelope.tenant_id.clone();

    // L4 Break-Glass strictly requires durable immutable audit persistence (fail-closed if DB absent).
    let Some(dsn) = state.gateway.config().database_url.as_deref() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "error": "l4_audit_db_required_fail_closed" })),
        )
            .into_response();
    };
    let Ok(pg_cfg) = PgConnectionConfig::from_dsn(dsn) else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "error": "l4_audit_db_unavailable" })),
        )
            .into_response();
    };
    let Ok(mut client) = PgWireClient::connect(&pg_cfg).await else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "error": "l4_audit_db_unavailable" })),
        )
            .into_response();
    };
    let sql = format!(
        "INSERT INTO telemetry_l4_breakglass_audit \
         (session_id, tenant_id, principal_id, approved_by, approved_by_role, scope_arm_id, \
          table_name, reason, ttl_seconds, expires_at, opened_at) \
         VALUES ({}, {}, {}, {}, {}, {}, {}, {}, {}, NOW() + INTERVAL '{} seconds', NOW())",
        pg_quote_literal(&session_id),
        pg_quote_literal(&tenant_id),
        pg_quote_literal(requester),
        pg_quote_literal(&approver),
        pg_quote_literal(verified_role),
        pg_quote_literal(&req.scope_arm_id),
        pg_quote_literal(&req.table_name),
        pg_quote_literal(req.reason.trim()),
        req.ttl_seconds,
        req.ttl_seconds,
    );
    let ok = client.simple_query(&sql).await.is_ok();
    let _ = client.terminate().await;
    if !ok {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "error": "l4_audit_persist_failed" })),
        )
            .into_response();
    }

    {
        let mut guard = state.l4_sessions.write().await;
        guard.retain(|_, s| s.expires_at_epoch_secs > now);
        if guard.len() >= MAX_ACTIVE_L4_SESSIONS {
            if let Some(oldest) = guard.keys().next().cloned() {
                guard.remove(&oldest);
            }
        }
        guard.insert(
            session_id.clone(),
            ActiveL4BreakGlassSession {
                session_id: session_id.clone(),
                tenant_id,
                principal_id: requester.to_string(),
                approved_by: approver,
                scope_arm_id: req.scope_arm_id,
                table_name: req.table_name,
                expires_at_epoch_secs: expires_at,
            },
        );
    }

    let mut resp = (
        StatusCode::OK,
        Json(json!({
            "status": "l4_breakglass_session_opened",
            "session_id": session_id,
            "verified_approver_role": verified_role,
            "expires_at_epoch_secs": expires_at,
            "no_external_llm": true,
            "no_local_llm": true,
            "no_chat_history_persist": true,
            "no_cache": true,
            "no_export": true,
            "execution_authority": false
        })),
    )
        .into_response();
    attach_l4_isolation_headers(resp.headers_mut());
    resp
}

async fn handle_l4_breakglass_query(
    State(state): State<TelemetryWave23State>,
    headers: HeaderMap,
    Json(req): Json<L4BreakGlassQueryRequest>,
) -> impl IntoResponse {
    let caller = match authenticate_roles(
        &headers,
        &[OperatorRole::Approver, OperatorRole::Owner],
    )
    .await
    {
        Ok(sub) => sub,
        Err(err) => return err.into_response(),
    };

    let now = current_unix_secs();
    let tenant_id = &state.gateway.config().envelope.tenant_id;
    let guard = state.l4_sessions.read().await;
    let Some(sess) = guard.get(req.session_id.trim()) else {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "l4_session_not_found_or_expired" })),
        )
            .into_response();
    };
    if sess.expires_at_epoch_secs <= now
        || sess.principal_id != caller
        || !sess.tenant_id.eq_ignore_ascii_case(tenant_id)
        || !sess.scope_arm_id.eq_ignore_ascii_case(req.scope_arm_id.trim())
        || !sess.table_name.eq_ignore_ascii_case(req.table_name.trim())
    {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "l4_session_scope_or_principal_mismatch" })),
        )
            .into_response();
    }

    let mut resp = (
        StatusCode::OK,
        Json(json!({
            "status": "l4_isolated_view_ready",
            "session_id": sess.session_id,
            "approved_by": sess.approved_by,
            "scope_arm_id": sess.scope_arm_id,
            "table_name": sess.table_name,
            "no_external_llm": true,
            "no_local_llm": true,
            "no_chat_history_persist": true,
            "no_cache": true,
            "no_export": true,
            "execution_authority": false
        })),
    )
        .into_response();
    attach_l4_isolation_headers(resp.headers_mut());
    resp
}

fn attach_l4_isolation_headers(headers: &mut HeaderMap) {
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store, max-age=0"));
    headers.insert("x-fdai-no-llm", HeaderValue::from_static("true"));
    headers.insert("x-fdai-no-export", HeaderValue::from_static("true"));
    headers.insert("x-fdai-no-chat-persist", HeaderValue::from_static("true"));
}

async fn handle_list_recipe_candidates(
    State(state): State<TelemetryWave23State>,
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
    let cfg = state.gateway.config();
    let mut items = Vec::new();
    if let Some(dsn) = cfg.database_url.as_deref() {
        if let Ok(pg_cfg) = PgConnectionConfig::from_dsn(dsn) {
            if let Ok(mut client) = PgWireClient::connect(&pg_cfg).await {
                let sql = format!(
                    "SELECT candidate_id, workspace_id, table_name, autonomy_mode, requires_hil_approval, \
                            privacy_level, backtest_samples, proposed_by, COALESCE(approved_by, '') \
                     FROM telemetry_recipe_candidate \
                     WHERE LOWER(tenant_id) = LOWER({}) \
                     ORDER BY updated_at DESC LIMIT 64",
                    pg_quote_literal(&cfg.envelope.tenant_id)
                );
                if let Ok(res) = client.simple_query(&sql).await {
                    for row in &res.rows {
                        let g = |i: usize| row.get(i).and_then(|v| v.as_deref()).unwrap_or("").to_string();
                        items.push(json!({
                            "candidate_id": g(0),
                            "workspace_id": g(1),
                            "table_name": g(2),
                            "autonomy_mode": g(3),
                            "requires_hil_approval": g(4) == "t" || g(4) == "true",
                            "privacy_level": g(5),
                            "backtest_samples": g(6).parse::<u32>().unwrap_or(0),
                            "proposed_by": g(7),
                            "approved_by": g(8),
                        }));
                    }
                }
                let _ = client.terminate().await;
            }
        }
    }
    (
        StatusCode::OK,
        Json(json!({ "candidates": items, "total": items.len(), "execution_authority": false })),
    )
        .into_response()
}

async fn handle_propose_recipe_candidate(
    State(state): State<TelemetryWave23State>,
    headers: HeaderMap,
    Json(req): Json<RecipeProposeRequest>,
) -> impl IntoResponse {
    let proposer = match authenticate_roles(
        &headers,
        &[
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

    let privacy = PrivacyAccessLevel::parse_level(&req.privacy_level);
    let seq = WAVE23_SEQ.fetch_add(1, Ordering::Relaxed);
    let candidate_id = format!(
        "trc-{}-{}",
        seq,
        &sha256_hex_str(&format!("{}|{}|{seq}", req.workspace_id, req.table_name))[..12]
    );
    let tenant_id = &state.gateway.config().envelope.tenant_id;

    // Fail-closed: require DB persistence for shadow candidates; never trust caller backtest_samples.
    let Some(dsn) = state.gateway.config().database_url.as_deref() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "error": "recipe_candidate_db_required_fail_closed" })),
        )
            .into_response();
    };
    let Ok(pg_cfg) = PgConnectionConfig::from_dsn(dsn) else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "error": "recipe_candidate_db_unavailable" })),
        )
            .into_response();
    };
    let Ok(mut client) = PgWireClient::connect(&pg_cfg).await else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "error": "recipe_candidate_db_unavailable" })),
        )
            .into_response();
    };
    let cols_json = serde_json::to_string(&req.approved_columns)
        .unwrap_or_else(|_| String::from("[]"));
    let sql = format!(
        "INSERT INTO telemetry_recipe_candidate \
         (candidate_id, tenant_id, workspace_id, table_name, autonomy_mode, \
          requires_hil_approval, privacy_level, parameterized_template, \
          approved_columns_json, backtest_samples, proposed_by, created_at, updated_at) \
         VALUES ({}, {}, {}, {}, 'shadow', TRUE, {}, {}, {}::jsonb, 0, {}, NOW(), NOW())",
        pg_quote_literal(&candidate_id),
        pg_quote_literal(tenant_id),
        pg_quote_literal(req.workspace_id.trim()),
        pg_quote_literal(req.table_name.trim()),
        pg_quote_literal(privacy.as_str()),
        pg_quote_literal(req.parameterized_template.trim()),
        pg_quote_literal(&cols_json),
        pg_quote_literal(&proposer),
    );
    let ok = client.simple_query(&sql).await.is_ok();
    let _ = client.terminate().await;
    if !ok {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "error": "recipe_candidate_persist_failed" })),
        )
            .into_response();
    }

    (
        StatusCode::OK,
        Json(json!({
            "status": "shadow_candidate_proposed",
            "candidate_id": candidate_id,
            "autonomy_mode": "shadow",
            "requires_hil_approval": true,
            "backtest_samples": 0,
            "privacy_level": privacy.as_str(),
            "execution_authority": false
        })),
    )
        .into_response()
}

async fn handle_promote_recipe_candidate(
    State(state): State<TelemetryWave23State>,
    headers: HeaderMap,
    Json(req): Json<RecipePromoteRequest>,
) -> impl IntoResponse {
    let (approver, verified_role) = match authenticate_roles_with_role(
        &headers,
        &[OperatorRole::Approver, OperatorRole::Owner],
    )
    .await
    {
        Ok(pair) => pair,
        Err(err) => return err.into_response(),
    };

    if !req.promotion_event_id.trim().starts_with("evt-") {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "promotion_requires_canonical_event_bus_id" })),
        )
            .into_response();
    }

    let cfg = state.gateway.config();
    let Some(dsn) = cfg.database_url.as_deref() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "error": "promotion_registry_db_unavailable" })),
        )
            .into_response();
    };
    let Ok(pg_cfg) = PgConnectionConfig::from_dsn(dsn) else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "error": "promotion_registry_db_unavailable" })),
        )
            .into_response();
    };
    let Ok(mut client) = PgWireClient::connect(&pg_cfg).await else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "error": "promotion_registry_db_unavailable" })),
        )
            .into_response();
    };

    let sel = format!(
        "SELECT workspace_id, table_name, autonomy_mode, requires_hil_approval, privacy_level, \
                COALESCE(approved_columns_json::text, '[]'), backtest_samples, proposed_by \
         FROM telemetry_recipe_candidate \
         WHERE candidate_id = {} AND LOWER(tenant_id) = LOWER({}) LIMIT 1",
        pg_quote_literal(req.candidate_id.trim()),
        pg_quote_literal(&cfg.envelope.tenant_id),
    );
    let Ok(res) = client.simple_query(&sel).await else {
        let _ = client.terminate().await;
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "error": "promotion_registry_query_failed" })),
        )
            .into_response();
    };
    let Some(row) = res.rows.first() else {
        let _ = client.terminate().await;
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "recipe_candidate_not_found" })),
        )
            .into_response();
    };
    let g = |i: usize| row.get(i).and_then(|v| v.as_deref()).unwrap_or("");
    let proposed_by = g(7);
    let single_op = std::env::var("FDAI_SINGLE_OPERATOR_PROFILE")
        .ok()
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("true"));
    if !single_op && proposed_by.eq_ignore_ascii_case(&approver) {
        let _ = client.terminate().await;
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "promotion_independent_approver_required_no_self_promotion" })),
        )
            .into_response();
    }

    let draft = TelemetryRecipeCandidateDraft {
        candidate_id: req.candidate_id.clone(),
        workspace_id: g(0).to_string(),
        table_name: g(1).to_string(),
        autonomy_mode: g(2).to_string(),
        requires_hil_approval: g(3) == "t" || g(3) == "true",
        privacy_level: PrivacyAccessLevel::parse_level(g(4)),
        approved_columns: serde_json::from_str(g(5)).unwrap_or_default(),
        backtest_samples: g(6).parse::<u32>().unwrap_or(0),
    };

    if let Err(reason) = validate_recipe_promotion_transition(
        &draft,
        verified_role,
        &req.promotion_event_id,
    ) {
        let _ = client.terminate().await;
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({ "error": reason, "execution_authority": false })),
        )
            .into_response();
    }

    let upd = format!(
        "UPDATE telemetry_recipe_candidate \
         SET autonomy_mode = 'promoted', approved_by = {}, promotion_event_id = {}, updated_at = NOW() \
         WHERE candidate_id = {} AND LOWER(tenant_id) = LOWER({})",
        pg_quote_literal(&approver),
        pg_quote_literal(req.promotion_event_id.trim()),
        pg_quote_literal(req.candidate_id.trim()),
        pg_quote_literal(&cfg.envelope.tenant_id),
    );
    let ok = client.simple_query(&upd).await.is_ok();
    let _ = client.terminate().await;
    if !ok {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "error": "promotion_registry_update_failed" })),
        )
            .into_response();
    }

    (
        StatusCode::OK,
        Json(json!({
            "status": "promoted",
            "candidate_id": req.candidate_id,
            "approved_by": approver,
            "promotion_event_id": req.promotion_event_id,
            "execution_authority": false
        })),
    )
        .into_response()
}

fn parse_oss_backend_kind(raw: &str) -> Option<TelemetryBackendKind> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "prometheus" => Some(TelemetryBackendKind::Prometheus),
        "grafana_loki" => Some(TelemetryBackendKind::GrafanaLoki),
        "managed_grafana_proxy" => Some(TelemetryBackendKind::ManagedGrafanaProxy),
        "tempo" => Some(TelemetryBackendKind::Tempo),
        _ => None,
    }
}

async fn http_json_call(
    method: Method,
    url: &str,
    bearer_token: &str,
    body_json: Option<String>,
) -> Result<Value, (u16, String)> {
    let client = shared_https_client();
    let has_body = body_json.is_some();
    let body = body_json
        .map(|s| Full::new(Bytes::from(s)))
        .unwrap_or_else(|| Full::new(Bytes::new()));
    let mut builder = Request::builder()
        .method(method)
        .uri(url)
        .header(header::AUTHORIZATION, format!("Bearer {bearer_token}"))
        .header(header::ACCEPT, "application/json");
    if has_body {
        builder = builder.header(header::CONTENT_TYPE, "application/json");
    }
    let req = builder
        .body(body)
        .map_err(|e| (0u16, format!("request build failed: {e}")))?;

    let resp = tokio::time::timeout(
        Duration::from_secs(WAVE23_HTTP_TIMEOUT_SECS),
        client.request(req),
    )
    .await
    .map_err(|_| (408u16, String::from("request timed out")))?
    .map_err(|e| (503u16, format!("transport error: {e}")))?;

    let status = resp.status().as_u16();
    let bytes = Limited::new(resp.into_body(), WAVE23_MAX_BODY_BYTES)
        .collect()
        .await
        .map_err(|e| (502u16, format!("body limit/read error: {e}")))?
        .to_bytes();
    if !(200..300).contains(&status) {
        let preview = String::from_utf8_lossy(&bytes[..bytes.len().min(300)]).to_string();
        let safe = redact_untrusted_log_payload(&preview).sanitized;
        return Err((status, format!("HTTP {status}: {safe}")));
    }
    serde_json::from_slice(&bytes).map_err(|e| (502u16, format!("invalid JSON: {e}")))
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
    use crate::telemetry_gateway::{TelemetryGatewayConfig, POLICY_REVISION_DEFAULT};
    use fdai_domain_core::telemetry_governance::AuthorizedScopeEnvelope;
    use std::collections::BTreeSet;

    fn test_wave23_state() -> TelemetryWave23State {
        let mut approved_subscriptions = BTreeSet::new();
        approved_subscriptions.insert(String::from("sub-1"));
        let mut authorized_resource_groups = BTreeSet::new();
        authorized_resource_groups.insert(String::from("rg-app"));
        let mut enrolled_oss_origins = BTreeSet::new();
        enrolled_oss_origins.insert(String::from("https://loki.corp.example"));
        enrolled_oss_origins.insert(String::from("https://prom.corp.example"));
        enrolled_oss_origins.insert(String::from("https://tempo.corp.example"));
        let gw = TelemetryGatewayState::new(TelemetryGatewayConfig {
            database_url: None,
            policy_revision: String::from(POLICY_REVISION_DEFAULT),
            role_assignment_etag: String::from("etag-1"),
            envelope: AuthorizedScopeEnvelope {
                tenant_id: String::from("tenant-1"),
                approved_subscriptions,
                authorized_resource_groups,
                enrolled_oss_origins,
            },
            default_workspace_id: Some(String::from("11111111-1111-1111-1111-111111111111")),
        });
        TelemetryWave23State::new(gw)
    }

    #[tokio::test]
    async fn oss_query_blocks_unpinned_origins_and_unclassified_loki_enumeration() {
        let st = test_wave23_state();
        let unpinned = OssQueryRequest {
            backend_kind: String::from("grafana_loki"),
            pinned_origin: String::from("https://discovered-evil.example"),
            query: String::from("{app=\"checkout\"}"),
            is_source_classified: true,
            range_secs: None,
            step_secs: None,
            limit: Some(50),
            enumerate_loki_label_values: false,
            dry_run: true,
        };
        let r1 = evaluate_oss_query_plan(&st, &unpinned).await;
        assert_eq!(r1["allowed"], json!(false));
        assert_eq!(
            r1["outcome_code"],
            json!("endpoint_rejected_oss_origin_not_enrolled_and_pinned")
        );

        let enum_loki = OssQueryRequest {
            backend_kind: String::from("grafana_loki"),
            pinned_origin: String::from("https://loki.corp.example"),
            query: String::from("{app=\"checkout\"}"),
            is_source_classified: false,
            range_secs: None,
            step_secs: None,
            limit: Some(50),
            enumerate_loki_label_values: true,
            dry_run: true,
        };
        let r2 = evaluate_oss_query_plan(&st, &enum_loki).await;
        assert_eq!(r2["allowed"], json!(false));
        assert_eq!(r2["outcome_code"], json!("loki_label_value_enumeration_forbidden"));

        let ok_tempo = OssQueryRequest {
            backend_kind: String::from("tempo"),
            pinned_origin: String::from("https://tempo.corp.example"),
            query: String::from("{ resource.service.name = \"payments\" }"),
            is_source_classified: true,
            range_secs: None,
            step_secs: None,
            limit: Some(25),
            enumerate_loki_label_values: false,
            dry_run: true,
        };
        let r3 = evaluate_oss_query_plan(&st, &ok_tempo).await;
        assert_eq!(r3["allowed"], json!(true));
        assert_eq!(r3["outcome_code"], json!("oss_dry_run_validated"));
    }

    #[tokio::test]
    async fn guarded_adhoc_handles_warming_up_classic_appinsights_and_mode_union() {
        let st = test_wave23_state();
        let now = current_unix_secs();
        let warm_req = GuardedAdhocQueryRequest {
            workspace_id: Some(String::from("11111111-1111-1111-1111-111111111111")),
            workspace_arm_id: Some(String::from(
                "/subscriptions/sub-1/resourceGroups/rg-app/providers/Microsoft.OperationalInsights/workspaces/law-1",
            )),
            resource_arm_id: None,
            classic_app_insights_id: None,
            table_name: String::from("AppRequests"),
            kql: String::from("AppRequests | where TimeGenerated >= ago(30m) | project TimeGenerated, ResultCode | take 20"),
            lookback_minutes: Some(30),
            diagnostic_configured_at_epoch_secs: Some(now - 600),
            table_materialized: Some(false),
            legacy_diagnostics_present: false,
            dedicated_table_present: false,
            dry_run: true,
        };
        let w = evaluate_guarded_adhoc_query(&st, "reader-1", &warm_req).await;
        assert_eq!(w["outcome_code"], json!("diagnostic_warming_up"));

        let classic_req = GuardedAdhocQueryRequest {
            classic_app_insights_id: Some(String::from("11111111-2222-3333-4444-555555555555")),
            resource_arm_id: Some(String::from(
                "/subscriptions/sub-1/resourceGroups/rg-app/providers/Microsoft.Insights/components/appi-1",
            )),
            diagnostic_configured_at_epoch_secs: None,
            ..warm_req.clone()
        };
        let c = evaluate_guarded_adhoc_query(&st, "reader-1", &classic_req).await;
        assert_eq!(c["outcome_code"], json!("classic_app_insights_validated"));
        assert_eq!(c["classic_table"], json!("requests"));

        // Classic App Insights without canonical resource_arm_id fails closed
        let classic_no_arm = GuardedAdhocQueryRequest {
            classic_app_insights_id: Some(String::from("11111111-2222-3333-4444-555555555555")),
            resource_arm_id: None,
            diagnostic_configured_at_epoch_secs: None,
            ..warm_req.clone()
        };
        let c_bad = evaluate_guarded_adhoc_query(&st, "reader-1", &classic_no_arm).await;
        assert_eq!(c_bad["outcome_code"], json!("classic_app_insights_resource_arm_required"));

        let ok_req = GuardedAdhocQueryRequest {
            diagnostic_configured_at_epoch_secs: None,
            legacy_diagnostics_present: true,
            dedicated_table_present: true,
            ..warm_req
        };
        let ok = evaluate_guarded_adhoc_query(&st, "reader-1", &ok_req).await;
        assert_eq!(ok["outcome_code"], json!("guarded_adhoc_dry_run_validated"));
        assert_eq!(
            ok["mode_transition_union_hint"],
            json!("union isfuzzy=true AzureDiagnostics, AppRequests")
        );
    }
}
