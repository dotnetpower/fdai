//! Pure-Rust Telemetry Series Collector (`azure_telemetry_series`) & Hot/Warm/Cold Storage
//! Compaction Service (`GET /ontology/storage/tiers`, `POST /ontology/telemetry/ingest`,
//! `POST /ontology/storage/compact`, and periodic background compaction loop).
//!
//! Enforces fail-closed `OperatorAuthenticator` RBAC, bounded batch caps, finite numeric
//! invariants, and advisory-locked Hot -> Warm -> Cold compaction so storage never grows unbounded.

#![deny(clippy::all)]

use fdai_domain_core::ontology_storage_tier::StorageTierPolicy;
use fdai_http_runtime::axum::{
    http::{header, HeaderMap, StatusCode},
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use fdai_http_runtime::pg_adapter::temporal_causal_pg::{
    build_insert_azure_telemetry_point_sql, run_ontology_hot_cold_compaction,
    HotColdCompactionConfig, HotColdCompactionReceipt, TelemetrySeriesInsertRecord,
};
use fdai_http_runtime::pg_adapter::{PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde_json::{json, Value};
use fdai_http_runtime::{AuthError, OperatorAuthenticator, OperatorRole};
use std::time::Duration;

const MAX_INGEST_POINTS_PER_REQUEST: usize = 256;
const DEFAULT_COMPACT_INTERVAL_SECS: u64 = 6 * 3600;
const MIN_COMPACT_INTERVAL_SECS: u64 = 300;

async fn authenticate_roles(
    headers: &HeaderMap,
    required: &[OperatorRole],
) -> Result<(), (StatusCode, Json<Value>)> {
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
    auth.require_any(auth_header, required)
        .await
        .map(|_| ())
        .map_err(|err| {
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
        })
}

fn pg_config_from_env() -> Result<PgConnectionConfig, String> {
    let dsn = std::env::var("FDAI_DATABASE_URL")
        .or_else(|_| std::env::var("FDAI_STATE_STORE_DSN"))
        .map_err(|_| String::from("FDAI_DATABASE_URL is not configured"))?;
    PgConnectionConfig::from_dsn(&dsn)
}

#[must_use]
pub fn compaction_config_from_env() -> HotColdCompactionConfig {
    let def = StorageTierPolicy::default();
    let parse_u32 = |key: &str, fallback: u32| -> u32 {
        std::env::var(key)
            .ok()
            .and_then(|v| v.trim().parse::<u32>().ok())
            .unwrap_or(fallback)
    };
    let parse_u64 = |key: &str, fallback: u64| -> u64 {
        std::env::var(key)
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .unwrap_or(fallback)
    };
    let mut pol = StorageTierPolicy {
        hot_retention_days: parse_u32("FDAI_ONTOLOGY_HOT_DAYS", def.hot_retention_days),
        warm_retention_days: parse_u32("FDAI_ONTOLOGY_WARM_DAYS", def.warm_retention_days),
        cold_retention_days: parse_u32("FDAI_ONTOLOGY_COLD_DAYS", def.cold_retention_days),
        closed_topology_hot_days: parse_u32(
            "FDAI_ONTOLOGY_CLOSED_TOPO_HOT_DAYS",
            def.closed_topology_hot_days,
        ),
        max_hot_rows_per_scope: parse_u64(
            "FDAI_ONTOLOGY_MAX_HOT_ROWS_PER_SCOPE",
            def.max_hot_rows_per_scope,
        ),
    };
    if pol.validate().is_err() {
        pol = def;
    }
    HotColdCompactionConfig {
        hot_retention_days: pol.hot_retention_days,
        warm_retention_days: pol.warm_retention_days,
        cold_retention_days: pol.cold_retention_days,
        closed_topology_hot_days: pol.closed_topology_hot_days,
        max_hot_rows_per_scope: pol.max_hot_rows_per_scope,
    }
}

pub async fn compact_ontology_storage_from_env() -> Result<HotColdCompactionReceipt, String> {
    let cfg = pg_config_from_env()?;
    let policy = compaction_config_from_env();
    run_ontology_hot_cold_compaction(&cfg, policy).await
}

pub fn spawn_background_compaction_loop() {
    let interval_secs = std::env::var("FDAI_ONTOLOGY_COMPACT_INTERVAL_SECS")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(DEFAULT_COMPACT_INTERVAL_SECS)
        .max(MIN_COMPACT_INTERVAL_SECS);
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(interval_secs));
        ticker.tick().await;
        loop {
            ticker.tick().await;
            let _ = compact_ontology_storage_from_env().await;
        }
    });
}

async fn handle_ingest_telemetry(
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> impl IntoResponse {
    const INGEST_ROLES: &[OperatorRole] = &[
        OperatorRole::Contributor,
        OperatorRole::Approver,
        OperatorRole::Owner,
    ];
    if let Err(resp) = authenticate_roles(&headers, INGEST_ROLES).await {
        return resp;
    }
    let Some(points) = payload.get("points").and_then(Value::as_array) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({
                "status": "invalid_payload",
                "execution_authority": false,
                "error": "missing points array"
            })),
        );
    };
    if points.is_empty() || points.len() > MAX_INGEST_POINTS_PER_REQUEST {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({
                "status": "invalid_payload",
                "execution_authority": false,
                "error": "points array must contain 1..=256 items"
            })),
        );
    }

    let mut sqls = Vec::with_capacity(points.len());
    for pt in points {
        let rec = TelemetrySeriesInsertRecord {
            subscription_id: pt
                .get("subscription_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            resource_id: pt
                .get("resource_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            resource_type: pt
                .get("resource_type")
                .and_then(Value::as_str)
                .unwrap_or("resource")
                .to_string(),
            metric_or_change_concept: pt
                .get("concept")
                .or_else(|| pt.get("metric_or_change_concept"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            valid_at_iso: pt
                .get("valid_at")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            value: pt.get("value").and_then(Value::as_f64).unwrap_or(f64::NAN),
            status_tag: pt
                .get("status_tag")
                .and_then(Value::as_str)
                .unwrap_or("ok")
                .to_string(),
            change_digest: pt
                .get("change_digest")
                .and_then(Value::as_str)
                .map(String::from),
        };
        match build_insert_azure_telemetry_point_sql(&rec) {
            Ok(sql) => sqls.push(sql),
            Err(err) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({
                        "status": "invalid_point",
                        "execution_authority": false,
                        "error": err
                    })),
                );
            }
        }
    }

    let cfg = match pg_config_from_env() {
        Ok(c) => c,
        Err(err) => {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({
                    "status": "store_unavailable",
                    "execution_authority": false,
                    "error": err
                })),
            );
        }
    };
    let mut client = match PgWireClient::connect(&cfg).await {
        Ok(c) => c,
        Err(err) => {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({
                    "status": "store_unavailable",
                    "execution_authority": false,
                    "error": err
                })),
            );
        }
    };
    if let Err(err) = client.simple_query("BEGIN").await {
        let _ = client.terminate().await;
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"status": "tx_failed", "execution_authority": false, "error": err})),
        );
    }
    for sql in &sqls {
        if let Err(err) = client.simple_query(sql).await {
            let _ = client.simple_query("ROLLBACK").await;
            let _ = client.terminate().await;
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(json!({"status": "ingest_failed", "execution_authority": false, "error": err})),
            );
        }
    }
    if let Err(err) = client.simple_query("COMMIT").await {
        let _ = client.terminate().await;
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"status": "commit_failed", "execution_authority": false, "error": err})),
        );
    }
    let _ = client.terminate().await;
    (
        StatusCode::OK,
        Json(json!({
            "status": "ingested",
            "tier": "hot",
            "points_ingested": sqls.len(),
            "execution_authority": false
        })),
    )
}

async fn handle_compact_storage(headers: HeaderMap) -> impl IntoResponse {
    const COMPACT_ROLES: &[OperatorRole] = &[OperatorRole::Approver, OperatorRole::Owner];
    if let Err(resp) = authenticate_roles(&headers, COMPACT_ROLES).await {
        return resp;
    }
    let policy = compaction_config_from_env();
    match compact_ontology_storage_from_env().await {
        Ok(receipt) => (
            StatusCode::OK,
            Json(json!({
                "status": "compacted",
                "execution_authority": false,
                "policy": {
                    "hot_retention_days": policy.hot_retention_days,
                    "warm_retention_days": policy.warm_retention_days,
                    "cold_retention_days": policy.cold_retention_days,
                    "closed_topology_hot_days": policy.closed_topology_hot_days,
                    "max_hot_rows_per_scope": policy.max_hot_rows_per_scope
                },
                "hot_to_warm_batches_run": receipt.hot_to_warm_batches_run,
                "hot_cap_trim_run": receipt.hot_cap_trim_run,
                "warm_to_cold_run": receipt.warm_to_cold_run,
                "bitemporal_to_cold_run": receipt.bitemporal_to_cold_run,
                "cold_expired_run": receipt.cold_expired_run
            })),
        ),
        Err(err) => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({
                "status": "compaction_failed",
                "execution_authority": false,
                "error": err
            })),
        ),
    }
}

async fn handle_storage_tiers_status(headers: HeaderMap) -> impl IntoResponse {
    const READ_ROLES: &[OperatorRole] = &[
        OperatorRole::Reader,
        OperatorRole::Contributor,
        OperatorRole::Approver,
        OperatorRole::Owner,
    ];
    if let Err(resp) = authenticate_roles(&headers, READ_ROLES).await {
        return resp;
    }
    let policy = compaction_config_from_env();
    let cfg = match pg_config_from_env() {
        Ok(c) => c,
        Err(err) => {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({"status": "store_unavailable", "execution_authority": false, "error": err})),
            );
        }
    };
    let sql = "SELECT \
        (SELECT count(*) FROM azure_telemetry_series), \
        (SELECT count(*) FROM azure_telemetry_rollup_hourly), \
        (SELECT count(*) FROM ontology_cold_archive_manifest), \
        (SELECT count(*) FROM ontology_topology_bitemporal WHERE valid_to IS NULL), \
        (SELECT count(*) FROM ontology_topology_bitemporal WHERE valid_to IS NOT NULL)";
    match PgWireClient::query_once(&cfg, sql).await {
        Ok(res) => {
            let parse_u64 = |idx: usize| -> u64 {
                res.rows
                    .first()
                    .and_then(|r| r.get(idx))
                    .and_then(|c| c.as_deref())
                    .and_then(|s| s.trim().parse::<u64>().ok())
                    .unwrap_or(0)
            };
            (
                StatusCode::OK,
                Json(json!({
                    "status": "measured",
                    "execution_authority": false,
                    "tiers": {
                        "hot_telemetry_rows": parse_u64(0),
                        "warm_rollup_hourly_rows": parse_u64(1),
                        "cold_archive_manifests": parse_u64(2),
                        "bitemporal_open_edges": parse_u64(3),
                        "bitemporal_closed_edges": parse_u64(4)
                    },
                    "policy": {
                        "hot_retention_days": policy.hot_retention_days,
                        "warm_retention_days": policy.warm_retention_days,
                        "cold_retention_days": policy.cold_retention_days,
                        "closed_topology_hot_days": policy.closed_topology_hot_days,
                        "max_hot_rows_per_scope": policy.max_hot_rows_per_scope
                    }
                })),
            )
        }
        Err(err) => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({
                "status": "store_unavailable",
                "execution_authority": false,
                "error": err
            })),
        ),
    }
}

pub fn build_telemetry_and_storage_routes() -> Router {
    Router::new()
        .route("/ontology/telemetry/ingest", post(handle_ingest_telemetry))
        .route("/ontology/storage/compact", post(handle_compact_storage))
        .route("/ontology/storage/tiers", get(handle_storage_tiers_status))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_compaction_config_respects_bounded_policy() {
        let cfg = compaction_config_from_env();
        assert!((1..=30).contains(&cfg.hot_retention_days));
        assert!(cfg.warm_retention_days >= cfg.hot_retention_days);
        assert!(cfg.cold_retention_days >= cfg.warm_retention_days);
        assert!(cfg.max_hot_rows_per_scope >= 1_000);
    }
}
