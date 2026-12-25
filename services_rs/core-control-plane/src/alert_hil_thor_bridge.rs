//! Real-Time Alert Inbox Persistence, Agent Stewardship Routing, and HIL-Approval -> Thor (:8013)
//! Closed-Loop Dispatch Bridge (`core-control-plane`, Constitution Principles 7 & 8).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use crate::realtime_admin_alert_bridge::AdminAlertSignal;
use fdai_contracts::digest::sha256_prefixed_hex;
use fdai_http_runtime::axum::{
    http::StatusCode,
    Extension,
    routing::{get, post},
    Json, Router,
};
use fdai_http_runtime::http_body_util::{BodyExt as _, Full};
use fdai_http_runtime::hyper::{body::Bytes, header, Method, Request};
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde_json::{self, json, Value};
use fdai_http_runtime::VerifiedOperatorIdentity;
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

/// Identity Thor records as the executor. It is fixed here so a request cannot choose an identity
/// that makes approver and executor look separate.
const THOR_EXECUTOR_ID: &str = "thor-isolated-executor";

type ApprovalRejection = (StatusCode, &'static str);

const DEFAULT_APPROVAL_EXPIRY_MIN: u64 = 15;

/// Limits that the runtime policy screen puts on approvals.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ApprovalPolicy {
    /// The strict read-only profile blocks every change, even an approved one.
    read_only: bool,
    expiry_min: u64,
}

impl ApprovalPolicy {
    fn from_saved_settings() -> Self {
        use fdai_contracts::runtime_settings::{menu_value, MENU_RUNTIME_KEY};
        Self::new(
            menu_value(MENU_RUNTIME_KEY, "/changes/autonomy_profile").as_ref(),
            menu_value(MENU_RUNTIME_KEY, "/changes/approval_expiry_min").as_ref(),
        )
    }

    fn new(profile: Option<&Value>, expiry_min: Option<&Value>) -> Self {
        Self {
            read_only: profile.and_then(Value::as_str) == Some("strict-readonly"),
            expiry_min: expiry_min
                .and_then(Value::as_u64)
                .filter(|minutes| (5..=120).contains(minutes))
                .unwrap_or(DEFAULT_APPROVAL_EXPIRY_MIN),
        }
    }

    /// An alert that is raised again gets a new record time, so an ongoing problem stays approvable.
    fn check(self, alert: &Value, now_s: u64) -> Result<(), ApprovalRejection> {
        if self.read_only {
            return Err((StatusCode::FORBIDDEN, "runtime_policy_is_read_only"));
        }
        let recorded_at_s = alert.get("recorded_at_s").and_then(Value::as_u64).unwrap_or(0);
        if now_s.saturating_sub(recorded_at_s) > self.expiry_min * 60 {
            return Err((StatusCode::CONFLICT, "approval_request_expired"));
        }
        Ok(())
    }
}

/// What an approval may dispatch. Every field comes from the recorded alert.
#[derive(Debug, PartialEq, Eq)]
struct ApprovedDispatch {
    logical_target: String,
    action_type: String,
    occurrence: u64,
}

/// Decides whether the recorded alert `alert_id` can be approved, and for which target and action.
///
/// The approver only confirms what was raised. A body that names another target or action is
/// refused instead of being dispatched.
fn resolve_alert_approval(
    items: &[Value],
    alert_id: &str,
    body: &Value,
    policy: ApprovalPolicy,
    now_s: u64,
) -> Result<ApprovedDispatch, ApprovalRejection> {
    let text = |value: &Value, key: &str| -> String {
        value
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("")
            .to_string()
    };
    let alert = items
        .iter()
        .find(|item| item.get("alert_id").and_then(Value::as_str) == Some(alert_id))
        .ok_or((StatusCode::NOT_FOUND, "alert_not_found"))?;
    if alert.get("requires_hil_approval").and_then(Value::as_bool) != Some(true)
        || text(alert, "approval_status") != "pending"
    {
        return Err((StatusCode::CONFLICT, "alert_not_pending_approval"));
    }
    policy.check(alert, now_s)?;
    let logical_target = text(alert, "scope");
    let action_type = text(alert, "recommended_action");
    if logical_target.is_empty() || action_type.is_empty() {
        return Err((StatusCode::CONFLICT, "alert_has_no_dispatchable_action"));
    }
    let requested_target = text(body, "logical_target");
    let requested_action = text(body, "action_type");
    if (!requested_target.is_empty() && requested_target != logical_target)
        || (!requested_action.is_empty() && requested_action != action_type)
    {
        return Err((StatusCode::CONFLICT, "approval_does_not_match_alert"));
    }
    Ok(ApprovedDispatch {
        logical_target,
        action_type,
        occurrence: occurrence_of(alert),
    })
}

/// The approver is the signed-in caller. Only a caller holding the service credential (the
/// Console, which verified the session itself) may name the approver in the body.
fn resolve_approver_id(identity: Option<&VerifiedOperatorIdentity>, body: &Value) -> String {
    identity.map_or_else(
        || {
            body.get("approver_id")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("")
                .to_string()
        },
        |verified| verified.principal.subject_id.clone(),
    )
}

async fn post_approve_alert_to_thor(
    identity: Option<Extension<VerifiedOperatorIdentity>>,
    Json(body): Json<Value>,
) -> (StatusCode, Json<Value>) {
    let alert_id = body
        .get("alert_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    let approver = resolve_approver_id(identity.as_ref().map(|ext| &ext.0), &body);
    let approver_id = approver.as_str();
    let executor_id = THOR_EXECUTOR_ID;

    if alert_id.is_empty() || approver_id.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "missing_alert_or_approver_id"})),
        );
    }
    if approver_id.eq_ignore_ascii_case(executor_id) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({
                "error": "identity_separation_violated",
                "message": "approver_id and executor_id MUST be distinct identities",
            })),
        );
    }

    // Without the recorded alert there is nothing to approve, so a missing store refuses.
    let Some(pg) = pg_config_from_env() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"error": "alert_inbox_unavailable"})),
        );
    };
    // An operator can switch to read-only at any moment, so read the policy now. Without it, refuse.
    if fdai_http_runtime::runtime_settings_store::refresh(&pg).await.is_err() {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"error": "runtime_policy_unavailable"})),
        );
    }
    let Ok(recorded_alerts) = load_inbox_items_pg(&pg).await else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"error": "alert_inbox_unavailable"})),
        );
    };
    let ApprovedDispatch {
        logical_target,
        action_type,
        occurrence,
    } = match resolve_alert_approval(
        &recorded_alerts,
        alert_id,
        &body,
        ApprovalPolicy::from_saved_settings(),
        unix_now_s(),
    ) {
        Ok(dispatch) => dispatch,
        Err((status, code)) => return (status, Json(json!({"error": code}))),
    };

    let stop_condition = body
        .get("stop_condition")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("abort_on_slo_or_health_regression");
    let rollback_plan = body
        .get("rollback_plan")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("restore_prior_arm_configuration_snapshot");
    // One alert covers one target, so the request cannot widen the blast radius.
    let blast_radius_limit = 1;
    // The executor needs a tested rollback, and only the approver can say so. Ask before the
    // dispatch, because a refusal by the executor closes the alert.
    if body.get("rollback_tested").and_then(Value::as_bool) != Some(true) {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({
                "error": "rollback_confirmation_required",
                "message": "Set rollback_tested to true after you test the rollback plan."
            })),
        );
    }

    let dry_run_req = json!({
        "logical_target": logical_target,
        "action_type": action_type,
        "stop_condition": stop_condition,
        "rollback_plan": rollback_plan,
        "affected_resources": 1,
        "blast_radius_limit": blast_radius_limit,
    });
    let (dr_status, dr_json) = match post_thor_json("/internal/executor/dry-run", &dry_run_req).await {
        Ok(v) => v,
        Err(err) => {
            return (
                StatusCode::BAD_GATEWAY,
                Json(json!({"error": "thor_dry_run_unreachable", "detail": err})),
            );
        }
    };
    if dr_status != 200 || dr_json.get("passed").and_then(Value::as_bool) != Some(true) {
        return (
            StatusCode::BAD_GATEWAY,
            Json(json!({
                "error": "thor_dry_run_rejected",
                "http_status": dr_status,
                "thor_response": dr_json,
            })),
        );
    }

    let dry_run_id = dr_json
        .get("dry_run_id")
        .and_then(Value::as_str)
        .unwrap_or("");
    let dry_run_digest = dr_json
        .get("dry_run_digest")
        .and_then(Value::as_str)
        .unwrap_or("");
    // Both ids stay the same for a retry, so an approval that timed out finds its own execution.
    let approval_id = format!("hil-{alert_id}-{occurrence}");
    let idempotency_key =
        format!("hil-dispatch:{alert_id}:{occurrence}:{logical_target}:{action_type}");
    let exec_req = json!({
        "approval_id": approval_id,
        "approver_id": approver_id,
        "executor_id": executor_id,
        "logical_target": logical_target,
        "action_type": action_type,
        "stop_condition": stop_condition,
        "rollback_plan": rollback_plan,
        "rollback_tested": true,
        "affected_resources": 1,
        "blast_radius_limit": blast_radius_limit,
        "dry_run_id": dry_run_id,
        "dry_run_digest": dry_run_digest,
        "idempotency_key": idempotency_key,
    });
    let mut asked = 0;
    let (ex_status, ex_json) = loop {
        match post_thor_json("/internal/executor/execute", &exec_req).await {
            // Azure still works on it. The same request asks how far it is and never starts it again.
            Ok((202, _)) if asked < 4 => {
                asked += 1;
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
            Ok(answer) => break answer,
            Err(err) => {
                return (
                    StatusCode::BAD_GATEWAY,
                    Json(json!({"error": "thor_execute_unreachable", "detail": err})),
                );
            }
        }
    };
    let approval_status = final_status(ex_status, &ex_json);
    let mut decision_recorded = false;
    if let Some(approval_status) = approval_status {
        let execution_id = ex_json.get("execution_id").cloned().unwrap_or(Value::Null);
        decision_recorded = update_inbox_items_pg(&pg, |mut items| {
            for item in &mut items {
                if item.get("alert_id").and_then(Value::as_str) != Some(alert_id)
                    || occurrence_of(item) != occurrence
                {
                    continue;
                }
                if let Some(fields) = item.as_object_mut() {
                    fields.insert(String::from("approval_status"), json!(approval_status));
                    fields.insert(String::from("approved_by"), json!(approver_id));
                    fields.insert(String::from("execution_id"), execution_id.clone());
                }
            }
            items
        })
        .await
        .is_ok();
    }

    let http_status = StatusCode::from_u16(ex_status).unwrap_or(StatusCode::BAD_GATEWAY);
    (
        http_status,
        Json(json!({
            "alert_id": alert_id,
            "approval_id": approval_id,
            "approval_status": approval_status.unwrap_or("pending"),
            "decision_recorded": decision_recorded,
            "thor_dry_run": dr_json,
            "thor_execution": ex_json,
        })),
    )
}

/// How an executor answer closes the alert, or `None` when the alert stays pending: Azure still
/// works, the target is busy, the installation is not activated, or the server failed.
fn final_status(status: u16, answer: &Value) -> Option<&'static str> {
    let error = answer["error"].as_str().unwrap_or("");
    match status {
        200 if answer["provider_effect_applied"] == true => Some("dispatched_to_thor"),
        200 => Some("recorded_without_provider_effect"),
        403 if error.starts_with("typed_mutation_entitlement_") => None,
        409 if error == "logical_target_locked" => None,
        400 | 403 | 409 => Some("thor_rejected"),
        _ => None,
    }
}

pub fn build_alert_hil_thor_routes() -> Router {
    Router::new()
        .route("/internal/alerts/inbox", get(get_alert_inbox))
        .route("/internal/alerts/inbox/approve", post(post_approve_alert_to_thor))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_final_answer_of_the_executor_closes_an_alert() {
        for (status, answer, closes) in [
            (200, json!({"provider_effect_applied": true}), Some("dispatched_to_thor")),
            (200, json!({}), Some("recorded_without_provider_effect")),
            (202, json!({"status": "dispatching"}), None),
            (403, json!({"error": "typed_mutation_entitlement_required"}), None),
            (403, json!({"error": "not_approved"}), Some("thor_rejected")),
            (409, json!({"error": "logical_target_locked"}), None),
            (409, json!({"error": "other"}), Some("thor_rejected")),
            (503, json!({}), None),
        ] {
            assert_eq!(final_status(status, &answer), closes, "{status} {answer}");
        }
    }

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

    fn recorded_alert(status: &str) -> Vec<Value> {
        vec![json!({
            "alert_id": "alert-1",
            "scope": "sub-1/nsg-1",
            "recommended_action": "restore_if_unplanned",
            "requires_hil_approval": status != "informational",
            "approval_status": status,
            "recorded_at_s": NOW_S - 60,
        })]
    }

    const NOW_S: u64 = 1_800_000_000;

    fn resolve(items: &[Value], alert_id: &str, body: &Value) -> Result<ApprovedDispatch, ApprovalRejection> {
        resolve_alert_approval(items, alert_id, body, ApprovalPolicy::new(None, None), NOW_S)
    }

    #[test]
    fn the_runtime_policy_limits_approvals() {
        let items = recorded_alert("pending");
        let resolve_with = |policy, now_s| {
            resolve_alert_approval(&items, "alert-1", &json!({}), policy, now_s).map(|_| ())
        };
        let read_only = ApprovalPolicy::new(Some(&json!("strict-readonly")), None);
        assert_eq!(
            resolve_with(read_only, NOW_S),
            Err((StatusCode::FORBIDDEN, "runtime_policy_is_read_only"))
        );
        let recorded_at_s = NOW_S - 60;
        let ten_minutes = ApprovalPolicy::new(None, Some(&json!(10)));
        assert_eq!(resolve_with(ten_minutes, recorded_at_s + 600), Ok(()));
        assert_eq!(
            resolve_with(ten_minutes, recorded_at_s + 601),
            Err((StatusCode::CONFLICT, "approval_request_expired"))
        );
        let out_of_range = ApprovalPolicy::new(None, Some(&json!(9_999)));
        assert_eq!(out_of_range.expiry_min, DEFAULT_APPROVAL_EXPIRY_MIN);
    }

    #[test]
    fn approval_dispatches_only_what_the_alert_recorded() {
        let items = recorded_alert("pending");
        let approved = resolve(&items, "alert-1", &json!({})).expect("pending");
        assert_eq!(approved.logical_target, "sub-1/nsg-1");
        assert_eq!(approved.action_type, "restore_if_unplanned");

        for body in [
            json!({"logical_target": "sub-2/prod-db"}),
            json!({"action_type": "delete_resource_group"}),
        ] {
            assert_eq!(
                resolve(&items, "alert-1", &body),
                Err((StatusCode::CONFLICT, "approval_does_not_match_alert"))
            );
        }
    }

    #[test]
    fn unknown_or_already_decided_alerts_cannot_be_approved() {
        assert_eq!(
            resolve(&recorded_alert("pending"), "alert-forged", &json!({})),
            Err((StatusCode::NOT_FOUND, "alert_not_found"))
        );
        for status in ["dispatched_to_thor", "thor_rejected", "informational"] {
            assert_eq!(
                resolve(&recorded_alert(status), "alert-1", &json!({})),
                Err((StatusCode::CONFLICT, "alert_not_pending_approval"))
            );
        }
    }
}
