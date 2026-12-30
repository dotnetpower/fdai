// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust Telemetry Series Collector (`azure_telemetry_series`) & Hot/Warm/Cold Storage
//! Compaction Service (`GET /ontology/storage/tiers`, `POST /ontology/telemetry/ingest`,
//! `POST /ontology/storage/compact`, and periodic background compaction loop).
//!
//! Enforces fail-closed `OperatorAuthenticator` RBAC, bounded batch caps, finite numeric
//! invariants, and advisory-locked Hot -> Warm -> Cold compaction so storage never grows unbounded.

#![deny(clippy::all)]

use fdai_domain_core::anti_hallucination::bind_as_of_cutoff;
use fdai_domain_core::ontology_storage_tier::StorageTierPolicy;
use fdai_http_runtime::axum::{
    extract::DefaultBodyLimit,
    http::{header, HeaderMap, StatusCode},
    response::Response,
    routing::{get, post},
    Json, Router,
};
use fdai_http_runtime::pg_adapter::retention_pg::{
    run_retention_sweep, DEFAULT_PURGE_AFTER_DAYS, DEFAULT_RETENTION_BATCH_LIMIT,
};
use fdai_http_runtime::pg_adapter::temporal_causal_pg::{
    build_fetch_storage_tier_policy_sql, build_insert_azure_telemetry_point_sql,
    run_ontology_hot_cold_compaction, HotColdCompactionConfig, HotColdCompactionReceipt,
    TelemetrySeriesInsertRecord,
};
use fdai_http_runtime::pg_adapter::{PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde_json::{json, Value};
use fdai_http_runtime::{format_utc_rfc3339_now, AuthError, OperatorAuthenticator, OperatorRole};
use std::sync::OnceLock;
use std::time::Duration;
use tokio::sync::RwLock;

const MAX_INGEST_POINTS_PER_REQUEST: usize = 256;
const DEFAULT_COMPACT_INTERVAL_SECS: u64 = 6 * 3600;
const MIN_COMPACT_INTERVAL_SECS: u64 = 300;
/// The first cleanup follows soon after the start: a service that restarts often would never reach a
/// long interval, and the tables would grow until the disk is full.
const FIRST_COMPACT_DELAY_SECS: u64 = 600;
/// How soon the next run follows while rows are still due.
const BACKLOG_COMPACT_DELAY_SECS: u64 = 300;

pub const TEMPORAL_CAUSAL_SCHEMA_SQL: &str =
    include_str!("../../../migrations/0002_temporal_causal_ontology.sql");
pub const HOT_COLD_STORAGE_SCHEMA_SQL: &str =
    include_str!("../../../migrations/0004_temporal_ontology_hot_cold.sql");
pub const HOT_CALIBRATION_SCHEMA_SQL: &str =
    include_str!("../../../migrations/0007_hot_calibration_and_runtime_observation.sql");

/// Idempotently bootstraps bitemporal causal ontology, Hot/Warm/Cold storage, and HOT
/// domain calibration tables (`0002`, `0004`, `0007`) on startup.
pub async fn ensure_temporal_causal_schema(cfg: &PgConnectionConfig) -> Result<(), String> {
    let mut client = PgWireClient::connect(cfg).await?;
    for (label, sql) in [
        ("0002_temporal_causal_ontology", TEMPORAL_CAUSAL_SCHEMA_SQL),
        (
            "0004_temporal_ontology_hot_cold",
            HOT_COLD_STORAGE_SCHEMA_SQL,
        ),
        (
            "0007_hot_calibration_and_runtime_observation",
            HOT_CALIBRATION_SCHEMA_SQL,
        ),
    ] {
        if let Err(err) = client.simple_query(sql).await {
            let _ = client.terminate().await;
            return Err(format!("schema bootstrap failed ({label}): {err}"));
        }
    }
    let _ = client.terminate().await;
    Ok(())
}

pub fn spawn_temporal_causal_schema_bootstrap() {
    tokio::spawn(async move {
        let Ok(cfg) = pg_config_from_env() else {
            return;
        };
        if let Err(err) = ensure_temporal_causal_schema(&cfg).await {
            eprintln!(
                "[telemetry-series-collector] temporal causal schema bootstrap warning: {err}"
            );
        }
    });
}

static LAST_COMPACTION_TELEMETRY: OnceLock<RwLock<Option<Value>>> = OnceLock::new();

fn compaction_telemetry_store() -> &'static RwLock<Option<Value>> {
    LAST_COMPACTION_TELEMETRY.get_or_init(|| RwLock::new(None))
}

async fn record_compaction_telemetry(status: &str, detail: Value) {
    let entry = json!({
        "recorded_at": format_utc_rfc3339_now(),
        "status": status,
        "detail": detail
    });
    let mut guard = compaction_telemetry_store().write().await;
    *guard = Some(entry);
}

async fn authenticate_roles(
    headers: &HeaderMap,
    required: &[OperatorRole],
) -> Result<(), Response> {
    let auth = OperatorAuthenticator::from_env_for_request().await.map_err(|err| {
        fdai_http_runtime::json_no_store(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({
                "status": "auth_unavailable",
                "execution_authority": false,
                "error": err
            }),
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
            fdai_http_runtime::json_no_store(
                status,
                json!({
                    "status": "denied",
                    "execution_authority": false,
                    "error": err.message()
                }),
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
        fdai_contracts::runtime_settings::var(key)
            .ok()
            .and_then(|v| v.trim().parse::<u32>().ok())
            .unwrap_or(fallback)
    };
    let parse_u64 = |key: &str, fallback: u64| -> u64 {
        fdai_contracts::runtime_settings::var(key)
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

pub async fn load_effective_compaction_config(cfg: &PgConnectionConfig) -> HotColdCompactionConfig {
    let fallback = compaction_config_from_env();
    let Ok(sql) = build_fetch_storage_tier_policy_sql("default") else {
        return fallback;
    };
    let Ok(res) = PgWireClient::query_once(cfg, &sql).await else {
        return fallback;
    };
    let Some(row) = res.rows.first() else {
        return fallback;
    };
    let get_u32 = |idx: usize, fb: u32| -> u32 {
        row.get(idx)
            .and_then(|c| c.as_deref())
            .and_then(|s| s.trim().parse::<u32>().ok())
            .unwrap_or(fb)
    };
    let get_u64 = |idx: usize, fb: u64| -> u64 {
        row.get(idx)
            .and_then(|c| c.as_deref())
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(fb)
    };
    let candidate = StorageTierPolicy {
        hot_retention_days: get_u32(0, fallback.hot_retention_days),
        warm_retention_days: get_u32(1, fallback.warm_retention_days),
        cold_retention_days: get_u32(2, fallback.cold_retention_days),
        closed_topology_hot_days: get_u32(3, fallback.closed_topology_hot_days),
        max_hot_rows_per_scope: get_u64(4, fallback.max_hot_rows_per_scope),
    };
    if candidate.validate().is_ok() {
        HotColdCompactionConfig {
            hot_retention_days: candidate.hot_retention_days,
            warm_retention_days: candidate.warm_retention_days,
            cold_retention_days: candidate.cold_retention_days,
            closed_topology_hot_days: candidate.closed_topology_hot_days,
            max_hot_rows_per_scope: candidate.max_hot_rows_per_scope,
        }
    } else {
        fallback
    }
}

pub async fn compact_ontology_storage_from_env() -> Result<HotColdCompactionReceipt, String> {
    let cfg = pg_config_from_env()?;
    let policy = load_effective_compaction_config(&cfg).await;
    run_ontology_hot_cold_compaction(&cfg, policy).await
}

pub async fn sweep_operator_retention_from_env(
) -> Result<fdai_http_runtime::pg_adapter::retention_pg::RetentionSweepReceipt, String> {
    let cfg = pg_config_from_env()?;
    run_retention_sweep(
        &cfg,
        DEFAULT_RETENTION_BATCH_LIMIT,
        DEFAULT_PURGE_AFTER_DAYS,
    )
    .await
}

pub fn spawn_background_compaction_loop() {
    let interval_secs = fdai_contracts::runtime_settings::var("FDAI_ONTOLOGY_COMPACT_INTERVAL_SECS")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(DEFAULT_COMPACT_INTERVAL_SECS)
        .max(MIN_COMPACT_INTERVAL_SECS);
    crate::keep_running::keep_running("storage-cleanup", move || {
        async move {
        let mut wait = FIRST_COMPACT_DELAY_SECS.min(interval_secs);
        loop {
            tokio::time::sleep(Duration::from_secs(wait)).await;
            wait = interval_secs;
            match sweep_operator_retention_from_env().await {
                Ok(receipt) => {
                    record_compaction_telemetry(
                        "retention_ok",
                        json!({
                            "blueprints_expired": receipt.blueprints_expired,
                            "deliveries_purged": receipt.deliveries_purged,
                            "anchors_expired": receipt.anchors_expired,
                            "anchors_purged": receipt.anchors_purged,
                            "inventory_observations_purged": receipt.inventory_observations_purged
                        }),
                    )
                    .await;
                }
                Err(err) => {
                    record_compaction_telemetry("retention_error", json!({"error": err})).await;
                }
            }
            match compact_ontology_storage_from_env().await {
                Ok(receipt) => {
                    if receipt.more_due {
                        wait = BACKLOG_COMPACT_DELAY_SECS.min(interval_secs);
                    }
                    if !receipt.failures.is_empty() {
                        eprintln!("[telemetry-series-collector] storage cleanup is incomplete: {}", receipt.failures.join("; "));
                    }
                    record_compaction_telemetry(
                        if receipt.failures.is_empty() { "ok" } else { "incomplete" },
                        json!({
                            "failures": receipt.failures,
                            "hot_rows_moved": receipt.hot_rows_moved,
                            "more_due": receipt.more_due,
                            "skipped": receipt.skipped,
                            "hot_to_warm_batches_run": receipt.hot_to_warm_batches_run,
                            "hot_cap_trim_run": receipt.hot_cap_trim_run,
                            "warm_to_cold_run": receipt.warm_to_cold_run,
                            "bitemporal_to_cold_run": receipt.bitemporal_to_cold_run,
                            "cold_expired_run": receipt.cold_expired_run
                        }),
                    )
                    .await;
                }
                Err(err) => {
                    eprintln!("[telemetry-series-collector] storage cleanup failed: {err}");
                    record_compaction_telemetry("error", json!({"error": err})).await;
                }
            }
        }
    }
    });
}

async fn handle_ingest_telemetry(
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> Response {
    const INGEST_ROLES: &[OperatorRole] = &[
        OperatorRole::Contributor,
        OperatorRole::Approver,
        OperatorRole::Owner,
    ];
    if let Err(resp) = authenticate_roles(&headers, INGEST_ROLES).await {
        return resp;
    }
    let Some(points) = payload.get("points").and_then(Value::as_array) else {
        return fdai_http_runtime::json_no_store(
            StatusCode::BAD_REQUEST,
            json!({
                "status": "invalid_payload",
                "execution_authority": false,
                "error": "missing points array"
            }),
        );
    };
    if points.is_empty() || points.len() > MAX_INGEST_POINTS_PER_REQUEST {
        return fdai_http_runtime::json_no_store(
            StatusCode::BAD_REQUEST,
            json!({
                "status": "invalid_payload",
                "execution_authority": false,
                "error": "points array must contain 1..=256 items"
            }),
        );
    }

    let now_iso = format_utc_rfc3339_now();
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
        if !bind_as_of_cutoff(&rec.valid_at_iso, &now_iso, 300)
            .map(|b| b.accepted)
            .unwrap_or(false)
        {
            return fdai_http_runtime::json_no_store(
                StatusCode::BAD_REQUEST,
                json!({
                    "status": "invalid_point",
                    "code": "future_telemetry_timestamp_rejected",
                    "execution_authority": false,
                    "error": "valid_at must be a valid RFC-3339 timestamp <= now + 300s"
                }),
            );
        }
        match build_insert_azure_telemetry_point_sql(&rec) {
            Ok(sql) => sqls.push(sql),
            Err(err) => {
                return fdai_http_runtime::json_no_store(
                    StatusCode::BAD_REQUEST,
                    json!({
                        "status": "invalid_point",
                        "execution_authority": false,
                        "error": err
                    }),
                );
            }
        }
    }

    let cfg = match pg_config_from_env() {
        Ok(c) => c,
        Err(err) => {
            return fdai_http_runtime::json_no_store(
                StatusCode::SERVICE_UNAVAILABLE,
                json!({
                    "status": "store_unavailable",
                    "execution_authority": false,
                    "error": err
                }),
            );
        }
    };
    let mut client = match PgWireClient::connect(&cfg).await {
        Ok(c) => c,
        Err(err) => {
            return fdai_http_runtime::json_no_store(
                StatusCode::SERVICE_UNAVAILABLE,
                json!({
                    "status": "store_unavailable",
                    "execution_authority": false,
                    "error": err
                }),
            );
        }
    };
    if let Err(err) = client.simple_query("BEGIN").await {
        let _ = client.terminate().await;
        return fdai_http_runtime::json_no_store(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({"status": "tx_failed", "execution_authority": false, "error": err}),
        );
    }
    for sql in &sqls {
        if let Err(err) = client.simple_query(sql).await {
            let _ = client.simple_query("ROLLBACK").await;
            let _ = client.terminate().await;
            return fdai_http_runtime::json_no_store(
                StatusCode::UNPROCESSABLE_ENTITY,
                json!({"status": "ingest_failed", "execution_authority": false, "error": err}),
            );
        }
    }
    if let Err(err) = client.simple_query("COMMIT").await {
        let _ = client.terminate().await;
        return fdai_http_runtime::json_no_store(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({"status": "commit_failed", "execution_authority": false, "error": err}),
        );
    }
    let _ = client.terminate().await;
    fdai_http_runtime::json_no_store(
        StatusCode::OK,
        json!({
            "status": "ingested",
            "tier": "hot",
            "points_ingested": sqls.len(),
            "execution_authority": false
        }),
    )
}

async fn handle_compact_storage(headers: HeaderMap) -> Response {
    const COMPACT_ROLES: &[OperatorRole] = &[OperatorRole::Approver, OperatorRole::Owner];
    if let Err(resp) = authenticate_roles(&headers, COMPACT_ROLES).await {
        return resp;
    }
    let policy = compaction_config_from_env();
    match compact_ontology_storage_from_env().await {
        Ok(receipt) => fdai_http_runtime::json_no_store(
            StatusCode::OK,
            json!({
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
                "hot_rows_moved": receipt.hot_rows_moved,
                "more_due": receipt.more_due,
                "failures": receipt.failures,
                "hot_cap_trim_run": receipt.hot_cap_trim_run,
                "warm_to_cold_run": receipt.warm_to_cold_run,
                "bitemporal_to_cold_run": receipt.bitemporal_to_cold_run,
                "cold_expired_run": receipt.cold_expired_run
            }),
        ),
        Err(err) => fdai_http_runtime::json_no_store(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({
                "status": "compaction_failed",
                "execution_authority": false,
                "error": err
            }),
        ),
    }
}

async fn handle_storage_tiers_status(headers: HeaderMap) -> Response {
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
            return fdai_http_runtime::json_no_store(
                StatusCode::SERVICE_UNAVAILABLE,
                json!({"status": "store_unavailable", "execution_authority": false, "error": err}),
            );
        }
    };
    let sql = "SELECT \
        (SELECT count(*) FROM azure_telemetry_series), \
        (SELECT count(*) FROM azure_telemetry_rollup_hourly), \
        (SELECT count(*) FROM ontology_cold_archive_manifest), \
        (SELECT count(*) FROM ontology_topology_bitemporal WHERE valid_to IS NULL), \
        (SELECT count(*) FROM ontology_topology_bitemporal WHERE valid_to IS NOT NULL), \
        (SELECT count(*) FROM causal_edge_evidence), \
        (SELECT count(*) FROM preventive_guard_gaps WHERE resolved_at IS NULL), \
        (SELECT count(*) FROM hot_domain_calibration_state), \
        (SELECT count(*) FROM hot_forecast_ticket WHERE settlement_status = 'open')";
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
            let last_bg = compaction_telemetry_store().read().await.clone();
            fdai_http_runtime::json_no_store(
                StatusCode::OK,
                json!({
                    "status": "measured",
                    "execution_authority": false,
                    "schema_bootstrapped": true,
                    "tiers": {
                        "hot_telemetry_rows": parse_u64(0),
                        "warm_rollup_hourly_rows": parse_u64(1),
                        "cold_archive_manifests": parse_u64(2),
                        "bitemporal_open_edges": parse_u64(3),
                        "bitemporal_closed_edges": parse_u64(4),
                        "causal_edge_evidence_rows": parse_u64(5),
                        "open_preventive_guard_gaps": parse_u64(6),
                        "hot_calibration_domains": parse_u64(7),
                        "open_hot_forecast_tickets": parse_u64(8)
                    },
                    "last_background_compaction": last_bg,
                    "policy": {
                        "hot_retention_days": policy.hot_retention_days,
                        "warm_retention_days": policy.warm_retention_days,
                        "cold_retention_days": policy.cold_retention_days,
                        "closed_topology_hot_days": policy.closed_topology_hot_days,
                        "max_hot_rows_per_scope": policy.max_hot_rows_per_scope
                    }
                }),
            )
        }
        Err(err) => fdai_http_runtime::json_no_store(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({
                "status": "store_unavailable",
                "execution_authority": false,
                "error": err
            }),
        ),
    }
}

pub fn build_telemetry_and_storage_routes() -> Router {
    Router::new()
        .route("/ontology/telemetry/ingest", post(handle_ingest_telemetry))
        .route("/ontology/storage/compact", post(handle_compact_storage))
        .route("/ontology/storage/tiers", get(handle_storage_tiers_status))
        .layer(DefaultBodyLimit::max(64 * 1024))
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
