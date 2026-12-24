//! Pure-Rust Startup Readiness Probe Publisher (`runtime:startup-readiness:latest`).
//!
//! Measures actual infrastructure readiness (event bus / PG outbox round-trip,
//! runtime table reads, identity configuration, and the newest `audit_log` hash
//! links) and persists the measured receipt into PostgreSQL `state_kv`. Every probe
//! carries a `check` field that names what it verified.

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

pub fn resolve_kafka_bootstrap_from_values(
    fdai_bootstrap: Option<&str>,
    fdai_brokers: Option<&str>,
    kafka_bootstrap: Option<&str>,
) -> Option<String> {
    [fdai_bootstrap, fdai_brokers, kafka_bootstrap]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|s| !s.is_empty())
        .map(String::from)
}

fn resolve_kafka_bootstrap_env() -> Option<String> {
    let a = std::env::var("FDAI_KAFKA_BOOTSTRAP_SERVERS").ok();
    let b = std::env::var("FDAI_KAFKA_BROKERS").ok();
    let c = std::env::var("KAFKA_BOOTSTRAP_SERVERS").ok();
    resolve_kafka_bootstrap_from_values(a.as_deref(), b.as_deref(), c.as_deref())
}

async fn probe_event_bus(pg: Option<&PgConnectionConfig>) -> Value {
    let started = Instant::now();
    let brokers = resolve_kafka_bootstrap_env();

    if let Some(broker_list) = brokers {
        let first = broker_list.split(',').next().unwrap_or("").trim().to_string();
        let probe_topic = std::env::var("FDAI_READINESS_KAFKA_TOPIC")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| String::from("fdai.startup.probes"));
        let broker_cfg = fdai_adapter_kafka::KafkaBrokerConfig {
            broker_addr: first.clone(),
            client_id: String::from("fdai-core-readiness-probe"),
            dlq_topic: String::from("fdai.dlq"),
            use_tls: false,
        };
        let wire_res: Result<(i16, i64), String> = tokio::time::timeout(
            Duration::from_millis(1500),
            async {
                let mut client = fdai_adapter_kafka::KafkaWireClient::connect(&broker_cfg).await?;
                let api_code = client.api_versions().await?;
                let probe_payload = format!("{{\"probe\":\"startup_readiness\",\"ts\":{}}}", unix_now_s());
                let _ = client
                    .produce_v0(&probe_topic, 0, b"readiness", probe_payload.as_bytes())
                    .await?;
                let latest_offset = client.list_offsets_v0(&probe_topic, 0, -1).await?;
                Ok((api_code, latest_offset))
            },
        )
        .await
        .map_err(|_| String::from("kafka wire round-trip timeout"))
        .and_then(|r| r);
        let latency_ms = started.elapsed().as_secs_f64() * 1000.0;
        let (passed, mode_detail, latest_offset) = match wire_res {
            Ok((_api, off)) => (true, "wire_produce_offset_verified", Some(off)),
            Err(_) => (false, "wire_round_trip_failed", None),
        };
        return json!({
            "probe_id": "kafka.round-trip",
            "status": if passed { "passed" } else { "failed" },
            "backend": "kafka",
            "check": "bus_round_trip",
            "protocol": mode_detail,
            "topic": probe_topic,
            "latest_offset": latest_offset,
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
            "check": "postgres_write",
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
        "check": "runtime_tables_readable",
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
        "check": "auth_config_resolved",
        "auth_mode": mode,
        "latency_ms": (latency_ms * 10.0).round() / 10.0,
    })
}

/// Newest audit records whose hash links one probe follows.
const AUDIT_LINK_WINDOW: i64 = 200;

/// Follows `previous_hash -> entry_hash` from the newest audit record, bounded by
/// [`AUDIT_LINK_WINDOW`]. Each step is one lookup on the unique `entry_hash` index. It proves the
/// links only: record contents are not hashed again.
fn audit_link_window_sql() -> String {
    format!(
        "WITH RECURSIVE walk(seq, previous_hash, depth) AS (\
           (SELECT seq, previous_hash, 1 FROM audit_log ORDER BY seq DESC LIMIT 1) \
           UNION ALL \
           SELECT parent.seq, parent.previous_hash, walk.depth + 1 FROM walk \
           JOIN audit_log parent ON parent.entry_hash = walk.previous_hash AND parent.seq < walk.seq \
           WHERE walk.depth < {AUDIT_LINK_WINDOW}\
         ) \
         SELECT depth::text, coalesce(previous_hash, '') FROM walk ORDER BY walk.depth DESC LIMIT 1"
    )
}

/// Turns the last link the walk reached into the probe result. `last` is `None` for an empty table.
fn audit_link_result(last: Option<(i64, &str)>) -> (&'static str, i64, Option<&'static str>) {
    let Some((checked, previous_hash)) = last else {
        return ("not-measured", 0, Some("audit_log_empty"));
    };
    let hash = previous_hash.trim();
    let genesis = hash.eq_ignore_ascii_case("genesis") || hash.bytes().all(|b| b == b'0');
    if checked >= AUDIT_LINK_WINDOW || genesis {
        ("passed", checked, None)
    } else {
        ("failed", checked, Some("audit_link_broken"))
    }
}

async fn probe_audit_chain(pg: Option<&PgConnectionConfig>) -> Value {
    let started = Instant::now();
    let Some(cfg) = pg else {
        return json!({
            "probe_id": "audit.chain",
            "status": "not-measured",
            "check": "hash_links",
            "latency_ms": Value::Null,
        });
    };
    let (status, checked, failure_class) =
        match PgWireClient::query_once(cfg, &audit_link_window_sql()).await {
            Ok(res) => {
                let cell = |idx: usize| {
                    res.rows
                        .first()
                        .and_then(|row| row.get(idx))
                        .and_then(Option::as_deref)
                };
                audit_link_result(
                    cell(0)
                        .and_then(|depth| depth.parse::<i64>().ok())
                        .map(|depth| (depth, cell(1).unwrap_or(""))),
                )
            }
            Err(_) => ("failed", 0, Some("audit_log_unreadable")),
        };
    let latency_ms = started.elapsed().as_secs_f64() * 1000.0;
    json!({
        "probe_id": "audit.chain",
        "status": status,
        "check": "hash_links",
        "records_checked": checked,
        "failure_class": failure_class,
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

    #[test]
    fn audit_link_result_reports_only_what_the_walk_covered() {
        let genesis = "0".repeat(64);
        assert_eq!(audit_link_result(None), ("not-measured", 0, Some("audit_log_empty")));
        assert_eq!(audit_link_result(Some((3, &genesis))), ("passed", 3, None));
        assert_eq!(
            audit_link_result(Some((AUDIT_LINK_WINDOW, "abc"))),
            ("passed", AUDIT_LINK_WINDOW, None)
        );
        // The parent of the third record is missing, so the chain is broken there.
        assert_eq!(audit_link_result(Some((3, "abc"))), ("failed", 3, Some("audit_link_broken")));
    }

    #[test]
    fn resolve_kafka_bootstrap_prefers_canonical_fdai_bootstrap_env() {
        assert_eq!(
            resolve_kafka_bootstrap_from_values(
                Some("127.0.0.1:19092"),
                Some("127.0.0.1:9092"),
                Some("127.0.0.1:29092"),
            ),
            Some(String::from("127.0.0.1:19092"))
        );
        assert_eq!(
            resolve_kafka_bootstrap_from_values(None, Some("127.0.0.1:9092"), Some("127.0.0.1:29092")),
            Some(String::from("127.0.0.1:9092"))
        );
        assert_eq!(
            resolve_kafka_bootstrap_from_values(Some("   "), None, Some("127.0.0.1:29092")),
            Some(String::from("127.0.0.1:29092"))
        );
        assert_eq!(resolve_kafka_bootstrap_from_values(None, None, None), None);
    }
}
