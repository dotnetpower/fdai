// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The records of real-time alerts, and the client for the isolated executor (`:8013`).
//!
//! An alert here only informs. A change starts from an agent's proposal or an operator's request,
//! because only the agents check the emergency stop, the mode, the approvals, and the audit. The
//! requests that wait for a person are `hil_park:` records, and nothing here touches them.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use crate::realtime_admin_alert_bridge::AdminAlertSignal;
use fdai_contracts::digest::sha256_prefixed_hex;
use fdai_http_runtime::axum::{
    http::StatusCode,
    routing::get,
    Json, Router,
};
use fdai_http_runtime::http_body_util::{BodyExt as _, Full};
use fdai_http_runtime::hyper::{body::Bytes, header, Method, Request};
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde_json::{self, json, Value};
use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// One document with every alert that an older version raised. It is only read.
pub const REALTIME_ALERT_INBOX_KV_KEY: &str = "operator-state:inbox:realtime-alerts";
/// One record for each alert.
const ALERT_PREFIX: &str = "operator-state:realtime-alert:";
const ALERT_KEPT_DAYS: u32 = 30;
const MAX_KEPT_ALERTS: usize = 5_000;
const CLEAN_EVERY_S: u64 = 3_600;
/// A finding is raised again while it lasts. After a pause this long it is news again.
const QUIET_S: u64 = 24 * 3_600;
/// Longer than the provider calls that one executor request can make.
const THOR_DISPATCH_TIMEOUT: Duration = Duration::from_secs(25);

fn unix_now_s() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn pg_config_from_env() -> Option<PgConnectionConfig> {
    let dsn = std::env::var("FDAI_DATABASE_URL")
        .or_else(|_| std::env::var("FDAI_STATE_STORE_DSN"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())?;
    PgConnectionConfig::from_dsn(&dsn).ok()
}

#[must_use]
pub fn steward_agent_for_source(source: &str) -> &'static str {
    let low = source.to_ascii_lowercase();
    if low.contains("inventory") || low.contains("log") || low.contains("observer") {
        "Heimdall"
    } else if low.contains("shield") || low.contains("security") || low.contains("threat") {
        "Heimdall"
    } else if low.contains("pantheon") || low.contains("policy") || low.contains("opa") {
        "Forseti"
    } else if low.contains("pg_direct") || low.contains("audit") {
        "Saga"
    } else {
        "Huginn"
    }
}

/// `has_alert` says that the same finding is also stored as an alert. The inbox of the Console leaves such
/// a record out, so nobody reads it twice.
#[must_use]
fn alert_record(sig: &AdminAlertSignal, has_alert: bool, recorded_at_s: u64) -> Value {
    let digest = sha256_prefixed_hex(format!("{}:{}", sig.source, sig.dedup_key).as_bytes());
    let alert_id = format!("alert-{}", &digest[7..19]);
    let mut record = json!({
        "alert_id": alert_id,
        "has_alert": has_alert,
        "news_at_s": recorded_at_s,
        "dedup_key": sig.dedup_key,
        "source": sig.source,
        "steward_agent": steward_agent_for_source(&sig.source),
        "severity": sig.severity,
        "scope": sig.scope,
        "title": sig.title,
        "body": sig.body,
        "recommended_action": sig.recommended_action,
        "requires_hil_approval": sig.requires_hil_approval,
        "approval_status": "informational",
        "recorded_at_s": recorded_at_s,
    });
    if !sig.target.is_empty() {
        record["target"] = json!(sig.target);
    }
    if let Some((title, body)) = &sig.korean {
        record["title_ko"] = json!(title);
        record["body_ko"] = json!(body);
    }
    record
}

fn parse_older_alerts(raw: Option<&str>) -> Result<Vec<Value>, String> {
    let Some(raw) = raw else {
        return Ok(Vec::new());
    };
    serde_json::from_str::<Value>(raw)
        .ok()
        .and_then(|doc| doc.get("items").and_then(Value::as_array).cloned())
        .ok_or_else(|| String::from("alert_inbox_document_invalid"))
}

/// The newest alerts first, and then those that an older version recorded. A failed read is an error, so a
/// caller never mistakes it for no alert.
async fn load_alerts(pg: &PgConnectionConfig) -> Result<Vec<Value>, String> {
    let mut client = PgWireClient::checkout_pooled(pg).await?;
    let read = async {
        let kept = client
            .simple_query(&format!(
                "SELECT value::text FROM state_kv WHERE starts_with(key, {}) ORDER BY updated_at DESC, key",
                pg_quote_literal(ALERT_PREFIX)
            ))
            .await?;
        let older = client
            .simple_query(&format!(
                "SELECT value::text FROM state_kv WHERE key = {}",
                pg_quote_literal(REALTIME_ALERT_INBOX_KV_KEY)
            ))
            .await?;
        Ok::<_, String>((kept.rows, older.rows))
    }
    .await;
    PgWireClient::checkin_pooled(pg, client).await;
    let (kept, older) = read?;
    let mut alerts: Vec<Value> = kept
        .iter()
        .filter_map(|row| serde_json::from_str(row.first()?.as_deref()?).ok())
        .collect();
    let known: HashSet<String> = alerts.iter().map(alert_key).collect();
    let older = parse_older_alerts(older.first().and_then(|row| row.first()).and_then(Option::as_deref))?;
    alerts.extend(older.into_iter().filter(|item| !known.contains(&alert_key(item))));
    Ok(alerts)
}

/// The same for every time that an alert is raised.
fn alert_key(item: &Value) -> String {
    let text = |name: &str| item[name].as_str().unwrap_or_default();
    let id = format!("{}:{}", text("source"), text("dedup_key"));
    format!("{ALERT_PREFIX}{}", &sha256_prefixed_hex(id.as_bytes())[7..39])
}

/// Writes only the records of these alerts, however many others there are.
async fn store_alerts(pg: &PgConnectionConfig, raised: &[Value]) -> Result<(), String> {
    // Sorted, so that two writers never wait for each other.
    let rows: BTreeMap<String, &Value> = raised.iter().map(|item| (alert_key(item), item)).collect();
    let values: Vec<String> = rows
        .iter()
        .map(|(key, item)| format!("({}, {}::jsonb, NOW())", pg_quote_literal(key), pg_quote_literal(&item.to_string())))
        .collect();
    if values.is_empty() {
        return Ok(());
    }
    let sql = format!(
        "INSERT INTO state_kv (key, value, updated_at) VALUES {} ON CONFLICT (key) DO UPDATE SET \
           value = EXCLUDED.value || jsonb_build_object( \
             'first_recorded_at_s', COALESCE(state_kv.value->'first_recorded_at_s', state_kv.value->'recorded_at_s'), \
             'times', COALESCE((state_kv.value->>'times')::bigint, 1) + 1, \
             'news_at_s', CASE WHEN (state_kv.value->>'recorded_at_s')::bigint + {QUIET_S} > (EXCLUDED.value->>'recorded_at_s')::bigint \
                 AND NOT (EXCLUDED.value->>'severity' = 'critical' AND state_kv.value->>'severity' <> 'critical') \
               THEN COALESCE(state_kv.value->'news_at_s', state_kv.value->'recorded_at_s') \
               ELSE EXCLUDED.value->'news_at_s' END), \
           updated_at = NOW()",
        values.join(", ")
    );
    run(pg, &sql).await
}

/// Removes old alerts. No request for an approval is among them, because those have keys of their own.
async fn remove_old_alerts(pg: &PgConnectionConfig, days: u32, most: usize) -> Result<(), String> {
    let prefix = pg_quote_literal(ALERT_PREFIX);
    let sql = format!(
        "DELETE FROM state_kv WHERE starts_with(key, {prefix}) AND (updated_at < NOW() - INTERVAL '{days} days' \
           OR key IN (SELECT key FROM state_kv WHERE starts_with(key, {prefix}) \
             ORDER BY updated_at DESC, key OFFSET {most}))"
    );
    run(pg, &sql).await
}

async fn run(pg: &PgConnectionConfig, sql: &str) -> Result<(), String> {
    let mut client = PgWireClient::checkout_pooled(pg).await?;
    let done = client.simple_query(sql).await.map(|_| ());
    PgWireClient::checkin_pooled(pg, client).await;
    done
}

/// Whether the hourly removal is due. Only one caller gets `true`.
fn is_cleaning_due(now_s: u64) -> bool {
    static CLEANED_AT_S: AtomicU64 = AtomicU64::new(0);
    let last = CLEANED_AT_S.load(Ordering::Relaxed);
    now_s.saturating_sub(last) >= CLEAN_EVERY_S
        && CLEANED_AT_S.compare_exchange(last, now_s, Ordering::Relaxed, Ordering::Relaxed).is_ok()
}

/// Records alerts for later, whether or not a channel is set up.
pub fn spawn_record_alerts(signals: &[AdminAlertSignal], has_alerts: bool) {
    if signals.is_empty() || tokio::runtime::Handle::try_current().is_err() {
        return;
    }
    let Some(pg) = pg_config_from_env() else {
        return;
    };
    let now = unix_now_s();
    let raised: Vec<Value> = signals.iter().map(|signal| alert_record(signal, has_alerts, now)).collect();
    tokio::spawn(async move {
        for attempt in 1_u64..=4 {
            match store_alerts(&pg, &raised).await {
                Ok(()) => break,
                Err(err) if attempt == 4 => {
                    eprintln!("[alert-inbox] {} alerts were not stored: {err}", raised.len());
                }
                Err(_) => tokio::time::sleep(Duration::from_millis(500 * attempt)).await,
            }
        }
        if is_cleaning_due(now) {
            if let Err(err) = remove_old_alerts(&pg, ALERT_KEPT_DAYS, MAX_KEPT_ALERTS).await {
                eprintln!("[alert-inbox] old alerts were not removed: {err}");
            }
        }
    });
}

pub(crate) async fn post_thor_json(path: &str, payload: &Value) -> Result<(u16, Value), String> {
    let thor_base = std::env::var("FDAI_EXECUTOR_URL")
        .ok()
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| String::from("http://127.0.0.1:8013"));
    let url = format!("{thor_base}{path}");
    let body_bytes = serde_json::to_vec(payload).map_err(|e| e.to_string())?;
    let mut req_builder = Request::builder()
        .method(Method::POST)
        .uri(&url)
        .header(header::CONTENT_TYPE, "application/json");
    if let Ok(tok) = std::env::var("FDAI_EXECUTOR_DISPATCH_TOKEN") {
        let t = tok.trim();
        if !t.is_empty() {
            req_builder = req_builder.header("x-fdai-executor-token", t);
        }
    }
    let req = req_builder
        .body(Full::new(Bytes::from(body_bytes)))
        .map_err(|e| e.to_string())?;
    let client = fdai_http_runtime::build_service_http_client::<Full<Bytes>>(
        Duration::from_millis(1_500),
        16,
        Duration::from_secs(60),
    );
    let resp = tokio::time::timeout(THOR_DISPATCH_TIMEOUT, client.request(req))
        .await
        .map_err(|_| String::from("thor_dispatch_timeout"))?
        .map_err(|e| e.to_string())?;
    let status = resp.status().as_u16();
    let bytes = resp
        .into_body()
        .collect()
        .await
        .map_err(|e| e.to_string())?
        .to_bytes();
    let parsed = serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null);
    Ok((status, parsed))
}

async fn get_alert_inbox() -> (StatusCode, Json<Value>) {
    let Some(pg) = pg_config_from_env() else {
        return (
            StatusCode::OK,
            Json(json!({"items": [], "count": 0, "persisted_pg": false})),
        );
    };
    let items = match load_alerts(&pg).await {
        Ok(items) => items,
        Err(_) => {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({"error": "alert_inbox_unavailable"})),
            );
        }
    };
    (
        StatusCode::OK,
        Json(json!({
            "items": items,
            "count": items.len(),
            "persisted_pg": true,
        })),
    )
}

pub fn build_alert_hil_thor_routes() -> Router {
    Router::new()
        .route("/internal/alerts/inbox", get(get_alert_inbox))
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;
    use crate::test_database::with_test_database;

    #[test]
    fn every_alert_has_a_steward_and_one_record() {
        assert_eq!(steward_agent_for_source("azure_inventory_observer"), "Heimdall");
        assert_eq!(steward_agent_for_source("subscription_shield"), "Heimdall");
        assert_eq!(steward_agent_for_source("pantheon_control_loop"), "Forseti");
        assert_eq!(steward_agent_for_source("pg_direct_access_guard"), "Saga");

        let first = alert_record(&alert("nsg-1", true), false, 100);
        assert_eq!((&first["steward_agent"], &first["approval_status"]), (&json!("Heimdall"), &json!("informational")));
        assert_eq!(alert_key(&first), alert_key(&alert_record(&alert("nsg-1", false), false, 200)));
        assert_ne!(alert_key(&first), alert_key(&alert_record(&alert("nsg-2", true), false, 100)));
    }

    fn alert(name: &str, requires_hil_approval: bool) -> AdminAlertSignal {
        AdminAlertSignal {
            dedup_key: format!("arm-delta:delete:sub-1/{name}"),
            source: String::from("azure_inventory_observer"),
            severity: String::from("critical"),
            scope: String::from("sub-1"),
            title: String::from("NSG deleted"),
            body: String::from("Unexpected deletion"),
            korean: None,
            recommended_action: String::from("verify_deletion_change_ticket_and_restore_if_unplanned"),
            target: String::new(),
            requires_hil_approval,
        }
    }

    #[test]
    fn the_removal_runs_once_an_hour() {
        let now = 10 * CLEAN_EVERY_S;
        assert!(is_cleaning_due(now) && !is_cleaning_due(now) && !is_cleaning_due(now + CLEAN_EVERY_S - 1));
        assert!(is_cleaning_due(now + CLEAN_EVERY_S));
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn alerts_have_a_record_each_and_the_removal_touches_nothing_else() {
        with_test_database(|db| async move {
            let old = json!({ "items": [alert_record(&alert("nsg-1", true), false, 50), alert_record(&alert("nsg-old", true), false, 40)] });
            db.query(&format!(
                "INSERT INTO state_kv (key, value, updated_at) VALUES \
                 ('{REALTIME_ALERT_INBOX_KV_KEY}', '{old}'::jsonb, NOW() - INTERVAL '90 days'), \
                 ('hil_park:waits', '{{\"status\": \"pending\"}}'::jsonb, NOW() - INTERVAL '90 days')"
            ))
            .await;
            let others = format!("SELECT md5(string_agg(key || value::text || updated_at::text, ' ' ORDER BY key)) \
                FROM state_kv WHERE NOT starts_with(key, '{ALERT_PREFIX}')");
            let before = db.scalar(&others).await;

            let twice = [alert_record(&alert("nsg-1", true), false, 100), alert_record(&alert("nsg-2", true), false, 100), alert_record(&alert("nsg-2", true), false, 100)];
            store_alerts(&db.cfg, &twice).await.expect("stored");
            store_alerts(&db.cfg, &[alert_record(&alert("nsg-1", true), false, 200)]).await.expect("stored again");
            let alerts = load_alerts(&db.cfg).await.expect("alerts");
            let shown: Vec<_> = alerts.iter().map(|one| (one["dedup_key"].as_str().unwrap_or_default().rsplit('/').next().unwrap_or_default(), one["recorded_at_s"].as_u64())).collect();
            assert_eq!(shown, [("nsg-1", Some(200)), ("nsg-2", Some(100)), ("nsg-old", Some(40))]);
            assert_eq!((&alerts[0]["first_recorded_at_s"], &alerts[0]["times"]), (&json!(100), &json!(2)));
            assert_eq!(alerts[0]["news_at_s"], json!(100), "the same finding goes on");
            let later = 200 + QUIET_S;
            store_alerts(&db.cfg, &[alert_record(&alert("nsg-1", true), false, later)]).await.expect("stored after a pause");
            assert_eq!(load_alerts(&db.cfg).await.expect("alerts")[0]["news_at_s"], json!(later), "news again");

            let many: Vec<Value> = (0..20).map(|n| alert_record(&alert(&format!("many-{n}"), true), false, 300)).collect();
            store_alerts(&db.cfg, &many).await.expect("many");
            db.query(&format!("UPDATE state_kv SET updated_at = NOW() - INTERVAL '31 days' WHERE key = '{}'", alert_key(&many[0]))).await;
            let count = format!("SELECT count(*)::text FROM state_kv WHERE starts_with(key, '{ALERT_PREFIX}')");
            for (most, left) in [(5_000, "21"), (8, "8")] {
                remove_old_alerts(&db.cfg, ALERT_KEPT_DAYS, most).await.expect("removed");
                assert_eq!(db.scalar(&count).await, left);
            }
            assert_eq!(db.scalar(&others).await, before, "the requests and the older alerts stay as they were");
        })
        .await;
    }

    #[test]
    fn a_damaged_inbox_is_an_error_and_not_an_empty_inbox() {
        assert_eq!(parse_older_alerts(None), Ok(Vec::new()));
        assert!(parse_older_alerts(Some("{}")).is_err());
        assert!(parse_older_alerts(Some("not json")).is_err());
    }
}
