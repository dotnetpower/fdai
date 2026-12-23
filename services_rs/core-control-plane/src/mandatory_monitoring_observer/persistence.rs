//! PostgreSQL Durability Bridge for Mandatory 35-Control Observer Snapshots & Baselines (Wave 4 / P3).
//!
//! Persists generation-to-generation `ArgSecuritySnapshot` state and 14-day off-hours baseline
//! metadata so rolling restarts or container reschedules never lose `pq-02` diff history or
//! long-stopped App Service sets (`pq-01a` / `al-05`).
//! Gracefully falls back to in-memory storage when PostgreSQL is not configured.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde_json;

use super::arg_and_kudu::ArgSecuritySnapshot;

/// Idempotent DDL ensuring observer snapshot & baseline durability tables exist.
pub const MANDATORY_OBSERVER_DDL_SQL: &str = "\
CREATE TABLE IF NOT EXISTS mandatory_monitoring_arg_snapshots (\
    subscription_id TEXT PRIMARY KEY,\
    updated_at_ms BIGINT NOT NULL,\
    snapshot_json JSONB NOT NULL\
);\
CREATE TABLE IF NOT EXISTS mandatory_monitoring_baselines (\
    resource_id TEXT NOT NULL,\
    metric_name TEXT NOT NULL,\
    kst_hour SMALLINT NOT NULL,\
    sample_days INTEGER NOT NULL,\
    avg_15m DOUBLE PRECISION NOT NULL,\
    updated_at_ms BIGINT NOT NULL,\
    PRIMARY KEY (resource_id, metric_name, kst_hour)\
);";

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
}

impl MandatoryObserverPersistence {
    #[must_use]
    pub fn from_env() -> Self {
        let dsn = std::env::var("FDAI_MANDATORY_OBSERVER_PG_DSN")
            .ok()
            .or_else(|| std::env::var("DATABASE_URL").ok());
        let pg_config = dsn
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .and_then(|url| PgConnectionConfig::from_dsn(url).ok());
        Self { pg_config }
    }

    #[must_use]
    pub fn is_pg_configured(&self) -> bool {
        self.pg_config.is_some()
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
        client
            .simple_query(MANDATORY_OBSERVER_DDL_SQL)
            .await
            .map_err(|e| format!("pg_ddl_failed: {e}"))?;
        client
            .simple_query(&sql)
            .await
            .map_err(|e| format!("pg_upsert_failed: {e}"))?;
        Ok(true)
    }
}
