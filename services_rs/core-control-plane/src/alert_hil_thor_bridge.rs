//! The inbox of real-time alerts, and the client for the isolated executor (`:8013`).
//!
//! An alert here only informs. A change starts from an agent's proposal or an operator's request,
//! because only the agents check the emergency stop, the mode, the approvals, and the audit.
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
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const REALTIME_ALERT_INBOX_KV_KEY: &str = "operator-state:inbox:realtime-alerts";
const MAX_INBOX_ITEMS: usize = 128;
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

#[must_use]
pub fn signal_to_inbox_item(sig: &AdminAlertSignal, recorded_at_s: u64) -> Value {
    let digest = sha256_prefixed_hex(format!("{}:{}", sig.source, sig.dedup_key).as_bytes());
    let alert_id = format!("alert-{}", &digest[7..19]);
    json!({
        "alert_id": alert_id,
        "dedup_key": sig.dedup_key,
        "source": sig.source,
        "steward_agent": steward_agent_for_source(&sig.source),
        "severity": sig.severity,
        "scope": sig.scope,
        "title": sig.title,
        "body": sig.body,
        "recommended_action": sig.recommended_action,
        "requires_hil_approval": sig.requires_hil_approval,
        "approval_status": if sig.requires_hil_approval { "pending" } else { "informational" },
        "recorded_at_s": recorded_at_s,
    })
}

/// Merges newly raised alerts into the inbox.
///
/// A pending alert that is raised again stays the same request with a fresh time. An alert that was
/// already decided becomes a new occurrence, and the earlier decision stays on the item. The size
/// cap removes decided and informational items first, and never a pending approval.
#[must_use]
pub fn merge_inbox_items(existing: Vec<Value>, incoming: Vec<Value>) -> Vec<Value> {
    let key = |item: &Value| {
        item.get("dedup_key")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    let mut merged: Vec<Value> = Vec::with_capacity(existing.len() + incoming.len());
    let mut remaining = existing;
    let mut seen = std::collections::BTreeSet::new();
    for mut item in incoming {
        let dedup_key = key(&item);
        if !dedup_key.is_empty() && !seen.insert(dedup_key.clone()) {
            continue;
        }
        let prior = (!dedup_key.is_empty())
            .then(|| remaining.iter().position(|known| key(known) == dedup_key))
            .flatten()
            .map(|index| remaining.remove(index));
        if let (Some(prior), Some(fields)) = (prior, item.as_object_mut()) {
            let occurrence = occurrence_of(&prior);
            if is_pending(&prior) {
                fields.insert(String::from("occurrence"), json!(occurrence));
            } else {
                fields.insert(String::from("occurrence"), json!(occurrence.saturating_add(1)));
                fields.insert(
                    String::from("previous_decision"),
                    json!({
                        "occurrence": occurrence,
                        "approval_status": prior.get("approval_status"),
                        "approved_by": prior.get("approved_by"),
                        "execution_id": prior.get("execution_id"),
                    }),
                );
            }
        }
        merged.push(item);
    }
    merged.extend(remaining);
    let mut excess = merged.len().saturating_sub(MAX_INBOX_ITEMS);
    while excess > 0 {
        let Some(index) = merged.iter().rposition(|item| !is_pending(item)) else {
            break;
        };
        merged.remove(index);
        excess -= 1;
    }
    merged
}

fn is_pending(item: &Value) -> bool {
    item.get("approval_status").and_then(Value::as_str) == Some("pending")
}

/// Which time this alert was raised after an earlier decision. The first occurrence is 1.
fn occurrence_of(item: &Value) -> u64 {
    item.get("occurrence").and_then(Value::as_u64).unwrap_or(1)
}

fn parse_inbox_document(raw: Option<&str>) -> Result<Vec<Value>, String> {
    let Some(raw) = raw else {
        return Ok(Vec::new());
    };
    serde_json::from_str::<Value>(raw)
        .ok()
        .and_then(|doc| doc.get("items").and_then(Value::as_array).cloned())
        .ok_or_else(|| String::from("alert_inbox_document_invalid"))
}

/// Reads the inbox. A failed read is an error, so a caller never mistakes it for an empty inbox.
pub async fn load_inbox_items_pg(pg: &PgConnectionConfig) -> Result<Vec<Value>, String> {
    let sql = format!(
        "SELECT value::text FROM state_kv WHERE key = {} LIMIT 1;",
        pg_quote_literal(REALTIME_ALERT_INBOX_KV_KEY)
    );
    let rows = PgWireClient::query_once(pg, &sql).await?.rows;
    parse_inbox_document(
        rows.first()
            .and_then(|row| row.first())
            .and_then(|cell| cell.as_deref()),
    )
}

/// Changes the inbox in one transaction. The advisory lock makes concurrent alerts and approvals
/// wait for each other, so none of them overwrites the other.
async fn update_inbox_items_pg(
    pg: &PgConnectionConfig,
    change: impl FnOnce(Vec<Value>) -> Vec<Value>,
) -> Result<(), String> {
    let key = pg_quote_literal(REALTIME_ALERT_INBOX_KV_KEY);
    let mut client = PgWireClient::connect(pg).await?;
    client.simple_query("BEGIN").await?;
    let outcome = async {
        client
            .simple_query(&format!(
                "SELECT pg_advisory_xact_lock(hashtextextended({key}, 0))"
            ))
            .await?;
        let stored = client
            .simple_query(&format!(
                "SELECT value::text FROM state_kv WHERE key = {key} LIMIT 1"
            ))
            .await?;
        let items = change(parse_inbox_document(
            stored
                .rows
                .first()
                .and_then(|row| row.first())
                .and_then(|cell| cell.as_deref()),
        )?);
        let doc = json!({
            "updated_at_s": unix_now_s(),
            "count": items.len(),
            "items": items,
        });
        client
            .simple_query(&format!(
                "INSERT INTO state_kv (key, value, updated_at) VALUES ({key}, {}::jsonb, NOW()) \
                 ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()",
                pg_quote_literal(&doc.to_string()),
            ))
            .await?;
        client.simple_query("COMMIT").await.map(|_| ())
    }
    .await;
    if outcome.is_err() {
        let _ = client.simple_query("ROLLBACK").await;
    }
    let _ = client.terminate().await;
    outcome
}

pub fn spawn_persist_alerts_to_inbox(signals: &[AdminAlertSignal]) {
    if signals.is_empty() || tokio::runtime::Handle::try_current().is_err() {
        return;
    }
    let Some(pg) = pg_config_from_env() else {
        return;
    };
    let now = unix_now_s();
    let incoming: Vec<Value> = signals
        .iter()
        .map(|signal| signal_to_inbox_item(signal, now))
        .collect();
    tokio::spawn(async move {
        for attempt in 1_u64..=4 {
            let raised = incoming.clone();
            match update_inbox_items_pg(&pg, |items| merge_inbox_items(items, raised)).await {
                Ok(()) => return,
                Err(err) if attempt == 4 => {
                    eprintln!("[alert-inbox] {} alerts were not stored: {err}", incoming.len());
                }
                Err(_) => tokio::time::sleep(Duration::from_millis(500 * attempt)).await,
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
    let items = match load_inbox_items_pg(&pg).await {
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
mod tests {
    use super::*;

    #[test]
    fn steward_routing_and_inbox_dedup_merge_preserve_newest_signals() {
        assert_eq!(steward_agent_for_source("azure_inventory_observer"), "Heimdall");
        assert_eq!(steward_agent_for_source("subscription_shield"), "Heimdall");
        assert_eq!(steward_agent_for_source("pantheon_control_loop"), "Forseti");
        assert_eq!(steward_agent_for_source("pg_direct_access_guard"), "Saga");

        let sig = AdminAlertSignal {
            dedup_key: String::from("arm-delta:delete:sub-1/nsg-1"),
            source: String::from("azure_inventory_observer"),
            severity: String::from("critical"),
            scope: String::from("sub-1"),
            title: String::from("NSG deleted"),
            body: String::from("Unexpected deletion"),
            recommended_action: String::from("verify_deletion_change_ticket_and_restore_if_unplanned"),
            requires_hil_approval: true,
        };
        let item1 = signal_to_inbox_item(&sig, 100);
        let item2 = signal_to_inbox_item(&sig, 200);
        assert_eq!(item1["steward_agent"], "Heimdall");
        assert_eq!(item1["approval_status"], "pending");
        let merged = merge_inbox_items(vec![item1], vec![item2]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0]["recorded_at_s"], 200);
        assert_eq!(occurrence_of(&merged[0]), 1);
    }

    #[test]
    fn a_decided_alert_that_returns_is_a_new_request_and_keeps_its_history() {
        let decided = json!({
            "dedup_key": "nsg-1", "approval_status": "dispatched_to_thor",
            "approved_by": "approver-1", "execution_id": "exec-1",
        });
        let raised = json!({"dedup_key": "nsg-1", "approval_status": "pending"});
        let merged = merge_inbox_items(vec![decided], vec![raised]);
        assert_eq!(merged.len(), 1);
        assert_eq!(occurrence_of(&merged[0]), 2);
        assert_eq!(merged[0]["previous_decision"]["execution_id"], "exec-1");
    }

    #[test]
    fn the_size_cap_never_removes_a_pending_approval() {
        let pending = json!({"dedup_key": "old-pending", "approval_status": "pending"});
        let raised = (0..MAX_INBOX_ITEMS + 20)
            .map(|n| json!({"dedup_key": format!("info-{n}"), "approval_status": "informational"}))
            .collect();
        let merged = merge_inbox_items(vec![pending], raised);
        assert_eq!(merged.len(), MAX_INBOX_ITEMS);
        assert!(merged.iter().any(|item| item["dedup_key"] == "old-pending"));
    }

    #[test]
    fn a_damaged_inbox_is_an_error_and_not_an_empty_inbox() {
        assert_eq!(parse_inbox_document(None), Ok(Vec::new()));
        assert!(parse_inbox_document(Some("{}")).is_err());
        assert!(parse_inbox_document(Some("not json")).is_err());
    }
}
