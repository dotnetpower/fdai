//! Pure-Rust Startup Readiness Probe Publisher (`runtime:startup-readiness:latest`).
//!
//! Measures actual infrastructure readiness (event bus / PG outbox round-trip,
//! catalog & retention policy load, identity configuration, and audit_log chain
//! reachability) and persists the measured receipt into PostgreSQL `state_kv`.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_http_runtime::axum::{http::StatusCode, routing::get, Json, Router};
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde_json::{json, Value};
use fdai_http_runtime::OperatorAuthenticator;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const STARTUP_READINESS_KV_KEY: &str = "runtime:startup-readiness:latest";
const EVENT_BUS_HEARTBEAT_KV_KEY: &str = "runtime:event-bus:heartbeat";

fn unix_now_s() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn pg_config_from_env() -> Result<PgConnectionConfig, String> {
    let dsn = std::env::var("FDAI_DATABASE_URL")
        .or_else(|_| std::env::var("FDAI_STATE_STORE_DSN"))
        .map_err(|_| String::from("FDAI_DATABASE_URL is not configured"))?;
    PgConnectionConfig::from_dsn(&dsn)
}

async fn upsert_kv(cfg: &PgConnectionConfig, key: &str, value: &Value) -> Result<(), String> {
    let serialized = fdai_http_runtime::serde_json::to_string(value)
        .map_err(|e| format!("serialize {key} failed: {e}"))?;
    let sql = format!(
        "INSERT INTO state_kv (key, value, updated_at) VALUES ({}, {}::jsonb, NOW()) \
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()",
        pg_quote_literal(key),
        pg_quote_literal(&serialized)
    );
    PgWireClient::query_once(cfg, &sql).await?;
    Ok(())
}

async fn probe_event_bus(pg: Option<&PgConnectionConfig>) -> Value {
    let started = Instant::now();
    let brokers = std::env::var("FDAI_KAFKA_BROKERS")
        .or_else(|_| std::env::var("KAFKA_BOOTSTRAP_SERVERS"))
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty());

    if let Some(broker_list) = brokers {
        let first = broker_list.split(',').next().unwrap_or("").trim().to_string();
        let res = tokio::time::timeout(
            Duration::from_millis(800),
            tokio::net::TcpStream::connect(&first),
        )
        .await;
        let latency_ms = started.elapsed().as_secs_f64() * 1000.0;
        let passed = matches!(res, Ok(Ok(_)));
        return json!({
            "probe_id": "kafka.round-trip",
            "status": if passed { "passed" } else { "failed" },
            "backend": "kafka",
            "endpoint": first,
            "latency_ms": (latency_ms * 10.0).round() / 10.0,
        });
    }

    if let Some(cfg) = pg {
        let hb = json!({"ts_unix_s": unix_now_s(), "backend": "pg-outbox"});
        let ok = upsert_kv(cfg, EVENT_BUS_HEARTBEAT_KV_KEY, &hb).await.is_ok();
        let latency_ms = started.elapsed().as_secs_f64() * 1000.0;
        return json!({
            "probe_id": "kafka.round-trip",
            "status": if ok { "passed" } else { "failed" },
            "backend": "pg-outbox",
            "latency_ms": (latency_ms * 10.0).round() / 10.0,
        });
    }

    json!({
        "probe_id": "kafka.round-trip",
        "status": "not-measured",
        "backend": "none",
        "latency_ms": Value::Null,
    })
}

async fn probe_catalog_load(pg: Option<&PgConnectionConfig>) -> Value {
    let started = Instant::now();
    let Some(cfg) = pg else {
        return json!({
            "probe_id": "catalog.load",
            "status": "not-measured",
            "latency_ms": Value::Null,
        });
    };
    let sql = "SELECT (SELECT count(*) FROM operational_retention_policy), \
               (SELECT coalesce(max(revision), 0) FROM mcp_catalog_state)";
    let ok = PgWireClient::query_once(cfg, sql).await.is_ok();
    let latency_ms = started.elapsed().as_secs_f64() * 1000.0;
    json!({
        "probe_id": "catalog.load",
        "status": if ok { "passed" } else { "failed" },
        "latency_ms": (latency_ms * 10.0).round() / 10.0,
    })
}

fn probe_identity_token() -> Value {
    let started = Instant::now();
    let (status, mode) = match OperatorAuthenticator::from_env() {
        Ok(auth) => {
            let label = auth.mode_label();
            let st = if label == "fail-closed-unconfigured" {
                "not-measured"
            } else {
                "passed"
            };
            (st, label)
        }
        Err(_) => ("failed", "config-error"),
    };
    let latency_ms = started.elapsed().as_secs_f64() * 1000.0;
    json!({
        "probe_id": "identity.token",
        "status": status,
        "auth_mode": mode,
        "latency_ms": (latency_ms * 10.0).round() / 10.0,
    })
}

async fn probe_audit_chain(pg: Option<&PgConnectionConfig>) -> Value {
    let started = Instant::now();
    let Some(cfg) = pg else {
        return json!({
            "probe_id": "audit.chain",
            "status": "not-measured",
            "latency_ms": Value::Null,
        });
    };
    let ok = PgWireClient::query_once(cfg, "SELECT count(*) FROM audit_log")
        .await
        .is_ok();
    let latency_ms = started.elapsed().as_secs_f64() * 1000.0;
    json!({
        "probe_id": "audit.chain",
        "status": if ok { "passed" } else { "failed" },
        "latency_ms": (latency_ms * 10.0).round() / 10.0,
    })
}

#[must_use]
pub fn evaluate_readiness_decision(results: &[Value]) -> &'static str {
    let any_failed = results
        .iter()
        .any(|r| r.get("status").and_then(Value::as_str) == Some("failed"));
    if any_failed {
        return "degraded";
    }
    let all_passed = !results.is_empty()
        && results
            .iter()
            .all(|r| r.get("status").and_then(Value::as_str) == Some("passed"));
    if all_passed {
        "ready"
    } else {
        "partial"
    }
}

pub async fn run_and_publish_startup_readiness() -> Value {
    let pg = pg_config_from_env().ok();
    let (kafka_p, catalog_p, audit_p) = tokio::join!(
        probe_event_bus(pg.as_ref()),
        probe_catalog_load(pg.as_ref()),
        probe_audit_chain(pg.as_ref()),
    );
    let identity_p = probe_identity_token();
    let results = vec![kafka_p, catalog_p, identity_p, audit_p];
    let decision = evaluate_readiness_decision(&results);
    let missing_probe_ids: Vec<String> = results
        .iter()
        .filter(|r| r.get("status").and_then(Value::as_str) != Some("passed"))
        .filter_map(|r| r.get("probe_id").and_then(Value::as_str).map(String::from))
        .collect();
    let receipt = json!({
        "decision": decision,
        "recorded_at_s": unix_now_s(),
        "publisher": "fdai-core-control-plane",
        "missing_probe_ids": missing_probe_ids,
        "results": results,
    });
    if let Some(cfg) = pg.as_ref() {
        let _ = upsert_kv(cfg, STARTUP_READINESS_KV_KEY, &receipt).await;
    }
    receipt
}

pub fn spawn_startup_readiness_publisher() {
    tokio::spawn(async move {
        let _ = run_and_publish_startup_readiness().await;
        let mut interval = tokio::time::interval(Duration::from_secs(60));
        interval.tick().await;
        loop {
            interval.tick().await;
            let _ = run_and_publish_startup_readiness().await;
        }
    });
}

async fn get_readiness_probes() -> (StatusCode, Json<Value>) {
    let receipt = run_and_publish_startup_readiness().await;
    (StatusCode::OK, Json(receipt))
}

pub fn build_startup_readiness_routes() -> Router {
    Router::new().route("/internal/readiness/probes", get(get_readiness_probes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluate_readiness_decision_is_honest_and_fail_closed() {
        let all_pass = vec![
            json!({"probe_id": "kafka.round-trip", "status": "passed"}),
            json!({"probe_id": "catalog.load", "status": "passed"}),
            json!({"probe_id": "identity.token", "status": "passed"}),
            json!({"probe_id": "audit.chain", "status": "passed"}),
        ];
        assert_eq!(evaluate_readiness_decision(&all_pass), "ready");

        let partial = vec![
            json!({"probe_id": "kafka.round-trip", "status": "passed"}),
            json!({"probe_id": "identity.token", "status": "not-measured"}),
        ];
        assert_eq!(evaluate_readiness_decision(&partial), "partial");

        let degraded = vec![
            json!({"probe_id": "kafka.round-trip", "status": "passed"}),
            json!({"probe_id": "audit.chain", "status": "failed"}),
        ];
        assert_eq!(evaluate_readiness_decision(&degraded), "degraded");
    }
}
