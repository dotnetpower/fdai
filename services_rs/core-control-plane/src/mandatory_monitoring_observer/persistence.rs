// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! PostgreSQL Durability Bridge for Mandatory 35-Control Observer Snapshots & Baselines (Wave 4 / P3 + Audit BUG-03).
//!
//! Persists and hydrates generation-to-generation `ArgSecuritySnapshot` state and 14-day off-hours
//! baseline metadata so rolling restarts or container reschedules never lose `pq-02` diff history or
//! long-stopped App Service sets (`pq-01a` / `al-05`).
//! Resolves canonical FDAI DSN variables (`FDAI_MANDATORY_OBSERVER_PG_DSN` -> `FDAI_STATE_STORE_DSN`
//! -> `FDAI_DATABASE_URL` -> `DATABASE_URL`) and gracefully falls back to in-memory storage when
//! PostgreSQL is not configured.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use fdai_domain_core::subscription_security_shield::mandatory_monitoring::TelemetryTableHealth;
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde_json::{self, Value};

use super::arg_and_kudu::ArgSecuritySnapshot;

/// Parses `state_kv` key `observation-campaign:source:logs` (written by `azure_log_observer`)
/// into `(TelemetryTableHealth, Option<observer_error>)` for the telemetry watchdog (GAP-7 / P3-07).
///
/// Important window semantics (`P3-07`):
/// - `azure_log_observer` queries a 30-minute window (`ago(30m)`). A table with `rows > 0` in 30m
///   is guaranteed active over 24h, whereas `rows == 0` in 30m is normal for low-volume tables
///   (`AuditLogs`, `AppServiceAuditLogs`, `AADServicePrincipalSignInLogs`) and MUST NOT be
///   fabricated into a false 24h silence Blocker unless the payload explicitly covers `>= 24h`
///   (`window_hours >= 24` or per-entry `rows_24h`).
#[must_use]
pub fn parse_log_observer_state_kv_status(
    val: &Value,
) -> (Vec<TelemetryTableHealth>, Option<String>) {
    let observer_error = val
        .get("error")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .or_else(|| {
            let status = val
                .get("status")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            if status.eq_ignore_ascii_case("error") || status.eq_ignore_ascii_case("unavailable") {
                Some(format!("azure_log_observer_status={status}"))
            } else {
                None
            }
        });

    let Some(tables) = val.get("tables").and_then(Value::as_array) else {
        return (Vec::new(), observer_error);
    };
    let sub_id = val
        .get("subscription_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
        .to_string();
    let payload_is_24h = val
        .get("window_hours")
        .and_then(Value::as_u64)
        .is_some_and(|h| h >= 24);

    let mut out = Vec::with_capacity(tables.len());
    for entry in tables {
        let name = entry
            .get("table")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        if name.is_empty() {
            continue;
        }
        if let Some(rows_24h) = entry.get("rows_24h").and_then(Value::as_u64) {
            out.push(TelemetryTableHealth {
                table_name: name.to_string(),
                subscription_id: sub_id.clone(),
                row_count_24h: rows_24h,
            });
            continue;
        }
        let rows = entry.get("rows").and_then(Value::as_u64).unwrap_or(0);
        // Only treat `rows == 0` as 24h silence when the source window is explicitly >= 24h;
        // for 30m snapshots, only record confirmed active (`rows > 0`) tables.
        if rows > 0 || payload_is_24h {
            out.push(TelemetryTableHealth {
                table_name: name.to_string(),
                subscription_id: sub_id.clone(),
                row_count_24h: rows,
            });
        }
    }
    (out, observer_error)
}

/// Backward-compatible wrapper returning parsed `TelemetryTableHealth` rows from `state_kv`.
#[must_use]
pub fn parse_log_observer_state_kv_table_health(val: &Value) -> Vec<TelemetryTableHealth> {
    parse_log_observer_state_kv_status(val).0
}

/// Observer durability tables, created by `migrations/services/0168_*_core_mandatory_monitoring_state.sql`.
/// The least-privilege runtime role cannot create tables, so the observer only checks for them.
pub const MANDATORY_OBSERVER_TABLES: [&str; 3] = [
    "mandatory_monitoring_arg_snapshots",
    "mandatory_monitoring_baselines",
    "mandatory_monitoring_state_blobs",
];

/// Lists the observer tables missing from the current `search_path` (no rows when all exist).
pub(crate) fn build_missing_tables_sql() -> String {
    let names = MANDATORY_OBSERVER_TABLES.map(pg_quote_literal).join(", ");
    format!("SELECT t FROM unnest(ARRAY[{names}]) AS t WHERE to_regclass(t) IS NULL ORDER BY t;")
}

/// State-blob key for the rolling 65-minute ARM correlation ring (`ex-03` / `al-*` history).
pub const ARM_RING_BLOB_KEY: &str = "arm_ring";
/// Blob key of alerts already sent and alerts still due.
pub const DISPATCH_LOG_BLOB_KEY: &str = "dispatch_log";
/// Blob key of the read position of every telemetry source.
pub const SOURCE_POSITIONS_BLOB_KEY: &str = "source_positions";
/// Blob key of Activity Log events that were already judged.
pub const SEEN_EVENTS_BLOB_KEY: &str = "seen_events";
/// Blob key of the one search for alerts that an earlier version lost.
pub const MISSED_ALERTS_BLOB_KEY: &str = "missed_alerts";
/// Blob key of the settings that writes left behind.
pub const KNOWN_SETTINGS_BLOB_KEY: &str = "known_settings";
/// Blob key of the time since when an app has been stopped.
pub const STOPPED_SINCE_BLOB_KEY: &str = "stopped_since";
/// Blob key of the ways to the internet: one small row per network, no traffic.
pub const EGRESS_PATHS_BLOB_KEY: &str = "egress_paths";
/// Blob key of the facts of an investigation: one per act and day, no log records.
pub const INVESTIGATION_FACTS_BLOB_KEY: &str = "investigation_facts";
/// Blob key of the cases and their verdicts.
pub const INVESTIGATION_CASES_BLOB_KEY: &str = "investigation_cases";
/// State-blob key for learned 14-day identity baselines (`ex-08` / `ex-09` / `ex-10` / `al-04`).
pub const LEARNED_IDENTITIES_BLOB_KEY: &str = "learned_identities";
/// State-blob key prefix for per-app Kudu known artifact sets (`pq-03` ③ new-since-last-snapshot).
pub const KUDU_KNOWN_BLOB_PREFIX: &str = "kudu_known:";
/// State-blob key for the latest per-subscription Activity Log workspace coverage snapshot.
pub const ACTIVITY_LOG_COVERAGE_BLOB_KEY: &str = "activity_log_coverage";

fn validate_blob_key(key: &str) -> Result<&str, &'static str> {
    let k = key.trim();
    if k.is_empty() || k.len() > 640 || k.chars().any(char::is_control) {
        return Err("invalid_state_blob_key");
    }
    Ok(k)
}

/// Builds an injection-safe upsert for a JSON state blob with optional absolute expiry.
pub fn build_upsert_state_blob_sql(
    key: &str,
    blob: &Value,
    updated_at_ms: i64,
    expires_at_ms: Option<i64>,
) -> Result<String, &'static str> {
    let k = validate_blob_key(key)?;
    let payload = serde_json::to_string(blob).map_err(|_| "state_blob_serialization_failed")?;
    let key_q = pg_quote_literal(k);
    let json_q = pg_quote_literal(&payload);
    let exp = expires_at_ms.map_or_else(|| String::from("NULL"), |v| v.to_string());
    Ok(format!(
        "INSERT INTO mandatory_monitoring_state_blobs (blob_key, updated_at_ms, expires_at_ms, blob_json) \
         VALUES ({key_q}, {updated_at_ms}, {exp}, {json_q}::jsonb) \
         ON CONFLICT (blob_key) DO UPDATE SET \
           updated_at_ms = EXCLUDED.updated_at_ms, \
           expires_at_ms = EXCLUDED.expires_at_ms, \
           blob_json = EXCLUDED.blob_json;"
    ))
}

/// Builds an upsert for a 14-day KST same-hour series including per-day buckets (G4).
pub fn build_upsert_baseline_series_sql(
    resource_id: &str,
    metric_name: &str,
    kst_hour: u8,
    sample_days: u16,
    avg_15m: f64,
    day_buckets: &Value,
    updated_at_ms: i64,
) -> Result<String, &'static str> {
    let base = build_upsert_baseline_sql(
        resource_id,
        metric_name,
        kst_hour,
        sample_days,
        avg_15m,
        updated_at_ms,
    )?;
    let payload = serde_json::to_string(day_buckets).map_err(|_| "baseline_serialization_failed")?;
    let json_q = pg_quote_literal(&payload);
    let res_q = pg_quote_literal(&resource_id.trim().to_ascii_lowercase());
    let met_q = pg_quote_literal(metric_name.trim());
    Ok(format!(
        "{base} UPDATE mandatory_monitoring_baselines SET day_buckets_json = {json_q}::jsonb \
         WHERE resource_id = {res_q} AND metric_name = {met_q} AND kst_hour = {kst_hour};"
    ))
}

/// Builds a safe, injection-proof SQL `INSERT ... ON CONFLICT DO UPDATE` statement for an ARG snapshot.
pub fn build_upsert_arg_snapshot_sql(
    snapshot: &ArgSecuritySnapshot,
    updated_at_ms: i64,
) -> Result<String, &'static str> {
    let sub = snapshot.subscription_id.trim();
    if sub.is_empty()
        || sub.len() > 128
        || sub.chars().any(|c| c.is_control() || matches!(c, '\'' | ';' | '\\'))
    {
        return Err("invalid_subscription_id_for_snapshot_persistence");
    }
    let payload = serde_json::to_string(snapshot).map_err(|_| "snapshot_serialization_failed")?;
    let sub_q = pg_quote_literal(&sub.to_ascii_lowercase());
    let json_q = pg_quote_literal(&payload);
    Ok(format!(
        "INSERT INTO mandatory_monitoring_arg_snapshots (subscription_id, updated_at_ms, snapshot_json) \
         VALUES ({sub_q}, {updated_at_ms}, {json_q}::jsonb) \
         ON CONFLICT (subscription_id) DO UPDATE SET \
           updated_at_ms = EXCLUDED.updated_at_ms, \
           snapshot_json = EXCLUDED.snapshot_json;"
    ))
}

/// Builds a safe SQL upsert statement for a 14-day KST same-hour 15m baseline bucket.
pub fn build_upsert_baseline_sql(
    resource_id: &str,
    metric_name: &str,
    kst_hour: u8,
    sample_days: u16,
    avg_15m: f64,
    updated_at_ms: i64,
) -> Result<String, &'static str> {
    let res = resource_id.trim();
    let met = metric_name.trim();
    if res.is_empty()
        || res.len() > 512
        || met.is_empty()
        || met.len() > 64
        || kst_hour > 23
        || !avg_15m.is_finite()
        || avg_15m < 0.0
    {
        return Err("invalid_baseline_record_fields");
    }
    let res_q = pg_quote_literal(&res.to_ascii_lowercase());
    let met_q = pg_quote_literal(met);
    Ok(format!(
        "INSERT INTO mandatory_monitoring_baselines (resource_id, metric_name, kst_hour, sample_days, avg_15m, updated_at_ms) \
         VALUES ({res_q}, {met_q}, {kst_hour}, {sample_days}, {avg_15m}, {updated_at_ms}) \
         ON CONFLICT (resource_id, metric_name, kst_hour) DO UPDATE SET \
           sample_days = EXCLUDED.sample_days, \
           avg_15m = EXCLUDED.avg_15m, \
           updated_at_ms = EXCLUDED.updated_at_ms;"
    ))
}

/// Optional PostgreSQL persistence handle used by `MandatoryMonitoringObserverState`.
#[derive(Clone, Debug, Default)]
pub struct MandatoryObserverPersistence {
    pg_config: Option<PgConnectionConfig>,
    dsn_config_error: Option<String>,
    schema_initialized: Arc<AtomicBool>,
}

impl MandatoryObserverPersistence {
    #[must_use]
    pub fn from_env() -> Self {
        let found = [
            "FDAI_MANDATORY_OBSERVER_PG_DSN",
            "FDAI_STATE_STORE_DSN",
            "FDAI_DATABASE_URL",
            "DATABASE_URL",
        ]
        .iter()
        .find_map(|key| {
            std::env::var(key)
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
                .map(|v| (*key, v))
        });
        match found {
            Some((env_key, url)) => Self::from_dsn_str(env_key, &url),
            None => Self::default(),
        }
    }

    /// Parses a PostgreSQL DSN string without ever echoing credentials into error messages (P5-05).
    #[must_use]
    pub fn from_dsn_str(source_key: &str, dsn: &str) -> Self {
        match PgConnectionConfig::from_dsn(dsn) {
            Ok(cfg) => Self {
                pg_config: Some(cfg),
                dsn_config_error: None,
                schema_initialized: Arc::new(AtomicBool::new(false)),
            },
            Err(err) => Self {
                pg_config: None,
                dsn_config_error: Some(format!("invalid_pg_dsn({source_key}): {err}")),
                schema_initialized: Arc::new(AtomicBool::new(false)),
            },
        }
    }

    #[cfg(test)]
    pub(crate) fn for_test(cfg: PgConnectionConfig) -> Self {
        Self { pg_config: Some(cfg), ..Self::default() }
    }

    #[must_use]
    pub fn is_pg_configured(&self) -> bool {
        self.pg_config.is_some()
    }

    /// Parsed PostgreSQL config (workspace discovery reuse); never exposes the raw DSN.
    #[must_use]
    pub(crate) fn pg_config(&self) -> Option<&PgConnectionConfig> {
        self.pg_config.as_ref()
    }

    #[must_use]
    pub fn dsn_config_error(&self) -> Option<&str> {
        self.dsn_config_error.as_deref()
    }

    /// Checks out a pooled PostgreSQL client when configured (used by alert dispatcher & persistence).
    pub async fn checkout_client(&self) -> Option<PgWireClient> {
        let cfg = self.pg_config.as_ref()?;
        PgWireClient::checkout_pooled(cfg).await.ok()
    }

    async fn ensure_schema(&self, client: &mut PgWireClient) -> Result<(), String> {
        if self.schema_initialized.load(Ordering::Acquire) {
            return Ok(());
        }
        let missing: Vec<String> = client
            .simple_query(&build_missing_tables_sql())
            .await
            .map_err(|e| format!("pg_schema_check_failed: {e}"))?
            .rows
            .into_iter()
            .filter_map(|row| row.into_iter().next().flatten())
            .collect();
        if !missing.is_empty() {
            return Err(format!(
                "pg_schema_missing: {} (apply the core-control-plane database migrations)",
                missing.join(", ")
            ));
        }
        self.schema_initialized.store(true, Ordering::Release);
        Ok(())
    }

    /// Hydrates all previously persisted subscription ARG snapshots from PostgreSQL on startup.
    pub async fn load_arg_snapshots(&self) -> Result<BTreeMap<String, ArgSecuritySnapshot>, String> {
        let Some(cfg) = &self.pg_config else {
            return Ok(BTreeMap::new());
        };
        let mut client = PgWireClient::checkout_pooled(cfg)
            .await
            .map_err(|e| format!("pg_connect_failed: {e}"))?;
        self.ensure_schema(&mut client).await?;
        let res = client
            .simple_query(
                "SELECT subscription_id, snapshot_json::text FROM mandatory_monitoring_arg_snapshots;",
            )
            .await
            .map_err(|e| format!("pg_load_snapshots_failed: {e}"))?;

        let mut loaded = BTreeMap::new();
        for row in res.rows {
            let sub = row
                .first()
                .and_then(|v| v.as_deref())
                .map(|s| s.trim().to_ascii_lowercase())
                .unwrap_or_default();
            let raw = row.get(1).and_then(|v| v.as_deref()).unwrap_or("");
            if sub.is_empty() || raw.is_empty() {
                continue;
            }
            if let Ok(snap) = serde_json::from_str::<ArgSecuritySnapshot>(raw) {
                loaded.insert(sub, snap);
            }
        }
        Ok(loaded)
    }

    /// Best-effort durable upsert of the latest ARG snapshot into PostgreSQL when configured.
    pub async fn persist_arg_snapshot(
        &self,
        snapshot: &ArgSecuritySnapshot,
        updated_at_ms: i64,
    ) -> Result<bool, String> {
        let Some(cfg) = &self.pg_config else {
            return Ok(false);
        };
        let sql = build_upsert_arg_snapshot_sql(snapshot, updated_at_ms)
            .map_err(str::to_string)?;
        let mut client = PgWireClient::checkout_pooled(cfg)
            .await
            .map_err(|e| format!("pg_connect_failed: {e}"))?;
        self.ensure_schema(&mut client).await?;
        client
            .simple_query(&sql)
            .await
            .map_err(|e| format!("pg_upsert_failed: {e}"))?;
        Ok(true)
    }

    /// Best-effort durable upsert of a 14-day KST same-hour 15m baseline bucket into PostgreSQL.
    pub async fn persist_baseline(
        &self,
        resource_id: &str,
        metric_name: &str,
        kst_hour: u8,
        sample_days: u16,
        avg_15m: f64,
        updated_at_ms: i64,
    ) -> Result<bool, String> {
        let Some(cfg) = &self.pg_config else {
            return Ok(false);
        };
        let sql = build_upsert_baseline_sql(
            resource_id,
            metric_name,
            kst_hour,
            sample_days,
            avg_15m,
            updated_at_ms,
        )
        .map_err(str::to_string)?;
        let mut client = PgWireClient::checkout_pooled(cfg)
            .await
            .map_err(|e| format!("pg_connect_failed: {e}"))?;
        self.ensure_schema(&mut client).await?;
        client
            .simple_query(&sql)
            .await
            .map_err(|e| format!("pg_baseline_upsert_failed: {e}"))?;
        Ok(true)
    }

    /// Executes pre-built, validated upsert statements in bounded batches (best effort).
    pub async fn execute_upserts(&self, statements: &[String]) -> Result<bool, String> {
        let Some(cfg) = &self.pg_config else {
            return Ok(false);
        };
        if statements.is_empty() {
            return Ok(true);
        }
        let mut client = PgWireClient::checkout_pooled(cfg)
            .await
            .map_err(|e| format!("pg_connect_failed: {e}"))?;
        self.ensure_schema(&mut client).await?;
        for chunk in statements.chunks(50) {
            client
                .simple_query(&chunk.join(" "))
                .await
                .map_err(|e| format!("pg_batch_upsert_failed: {e}"))?;
        }
        Ok(true)
    }

    /// Best-effort durable upsert of a JSON state blob (ARM ring, learned identities, Kudu sets).
    pub async fn persist_state_blob(
        &self,
        key: &str,
        blob: &Value,
        updated_at_ms: i64,
        expires_at_ms: Option<i64>,
    ) -> Result<bool, String> {
        if self.pg_config.is_none() {
            return Ok(false);
        }
        let sql = build_upsert_state_blob_sql(key, blob, updated_at_ms, expires_at_ms)
            .map_err(str::to_string)?;
        self.execute_upserts(&[sql]).await
    }

    /// Loads non-expired state blobs whose key equals `key` or (when `prefix`) starts with it.
    pub async fn load_state_blobs(
        &self,
        key: &str,
        prefix: bool,
        now_ms: i64,
    ) -> Result<Vec<(String, Value)>, String> {
        let Some(cfg) = &self.pg_config else {
            return Ok(Vec::new());
        };
        let k = validate_blob_key(key).map_err(str::to_string)?;
        let mut client = PgWireClient::checkout_pooled(cfg)
            .await
            .map_err(|e| format!("pg_connect_failed: {e}"))?;
        self.ensure_schema(&mut client).await?;
        let cond = if prefix {
            format!("left(blob_key, {}) = {}", k.chars().count(), pg_quote_literal(k))
        } else {
            format!("blob_key = {}", pg_quote_literal(k))
        };
        let res = client
            .simple_query(&format!(
                "SELECT blob_key, blob_json::text FROM mandatory_monitoring_state_blobs \
                 WHERE {cond} AND (expires_at_ms IS NULL OR expires_at_ms > {now_ms}) LIMIT 5000;"
            ))
            .await
            .map_err(|e| format!("pg_load_state_blobs_failed: {e}"))?;
        let mut out = Vec::new();
        for row in res.rows {
            let key = row.first().and_then(|v| v.as_deref()).unwrap_or("").to_string();
            let raw = row.get(1).and_then(|v| v.as_deref()).unwrap_or("");
            if key.is_empty() || raw.is_empty() {
                continue;
            }
            if let Ok(val) = serde_json::from_str::<Value>(raw) {
                out.push((key, val));
            }
        }
        Ok(out)
    }

    /// Loads persisted 14-day KST same-hour series `(resource, metric, hour, day_buckets_json)`.
    pub async fn load_baseline_series(&self) -> Result<Vec<(String, String, u8, Value)>, String> {
        let Some(cfg) = &self.pg_config else {
            return Ok(Vec::new());
        };
        let mut client = PgWireClient::checkout_pooled(cfg)
            .await
            .map_err(|e| format!("pg_connect_failed: {e}"))?;
        self.ensure_schema(&mut client).await?;
        let res = client
            .simple_query(
                "SELECT resource_id, metric_name, kst_hour::text, day_buckets_json::text \
                 FROM mandatory_monitoring_baselines WHERE day_buckets_json IS NOT NULL LIMIT 8192;",
            )
            .await
            .map_err(|e| format!("pg_load_baselines_failed: {e}"))?;
        let mut out = Vec::new();
        for row in res.rows {
            let get = |i: usize| row.get(i).and_then(|v| v.as_deref()).unwrap_or("").to_string();
            let Ok(hour) = get(2).trim().parse::<u8>() else {
                continue;
            };
            let Ok(val) = serde_json::from_str::<Value>(&get(3)) else {
                continue;
            };
            out.push((get(0), get(1), hour, val));
        }
        Ok(out)
    }

    /// Reads live Log Analytics table row counts and observer error status from `state_kv`
    /// (`observation-campaign:source:logs`) written by `azure_log_observer` (GAP-7 / P3-07).
    pub async fn load_live_log_table_health_with_status(
        &self,
    ) -> Result<(Vec<TelemetryTableHealth>, Option<String>), String> {
        let Some(cfg) = &self.pg_config else {
            return Ok((Vec::new(), None));
        };
        let mut client = PgWireClient::checkout_pooled(cfg)
            .await
            .map_err(|e| format!("pg_connect_failed: {e}"))?;
        let res = client
            .simple_query(
                "SELECT value::text FROM state_kv WHERE key = 'observation-campaign:source:logs' LIMIT 1;",
            )
            .await
            .map_err(|e| format!("pg_load_table_health_failed: {e}"))?;
        let Some(raw) = res
            .rows
            .first()
            .and_then(|r| r.first())
            .and_then(|v| v.as_deref())
        else {
            return Ok((Vec::new(), None));
        };
        let parsed = serde_json::from_str::<Value>(raw)
            .map_err(|e| format!("pg_parse_table_health_failed: {e}"))?;
        Ok(parse_log_observer_state_kv_status(&parsed))
    }

    /// Reads live Log Analytics table row counts from `state_kv` (`observation-campaign:source:logs`).
    pub async fn load_live_log_table_health(&self) -> Result<Vec<TelemetryTableHealth>, String> {
        self.load_live_log_table_health_with_status()
            .await
            .map(|(tables, _)| tables)
    }
}

#[cfg(test)]
#[path = "persistence_pg_tests.rs"]
mod pg_tests;
