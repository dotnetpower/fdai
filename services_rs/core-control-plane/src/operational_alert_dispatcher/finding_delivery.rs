// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::{
    alert_mutes, build_channel_breaker_upsert_sql, collect_alert_targets, current_unix_secs,
    evaluate_alert_delta_gate_with_digest, evict_oldest_dedup_key, is_channel_circuit_open, ledger,
    record_channel_outcome, send_timeout, send_to_target, sha256_hex, take_burst_slot, unanswered_alerts,
    AlertDeltaDecision, AlertDispatcherLedger, AlertTarget, OperationalAlertEvent,
    StoredOperationalAlert, WebhookDispatchOutcome, ALERT_COOLDOWN_SECS, MAX_DEDUP_KEYS,
    MAX_RECENT_ALERTS, STEADY_STATE_COOLDOWN_SECS,
};
use fdai_http_runtime::format_utc_rfc3339_now;
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde::{Deserialize, Serialize};
use fdai_http_runtime::serde_json::{self, json};
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const PREFIX: &str = "runtime:alert-delivery:fdg-";
const MAX_ATTEMPTS: u32 = 3;
const MAX_AGE_SECS: u64 = 900;
/// A deferred security alert waits up to a day: a late page is better than none.
const DEFERRED_MAX_AGE_SECS: u64 = 86_400;
const LEASE_SECS: u64 = 30;
const CONFIRMATION_SECS: u64 = 300;

#[derive(Deserialize, Serialize)]
struct Delivery {
    delivery_id: String,
    alert_id: String,
    channel_kind: String,
    binding: String,
    target_digest: String,
    event: OperationalAlertEvent,
    scope_ref: String,
    conversation_id: String,
    created_at: String,
    state: String,
    revision: u64,
    attempt_count: u32,
    next_at: u64,
    expires_at: u64,
    lease_until: u64,
    terminal_at: Option<String>,
    duplicate_risk: bool,
    execution_authority: bool,
    /// Already passed the dispatcher's repeat gate, so only the budget and breaker still apply.
    #[serde(default)]
    admitted: bool,
}

/// Names where a delivery goes, not how it reads: a new wording, language, or Console address must not
/// drop an alert that is already queued.
fn target_digest(target: &AlertTarget) -> String {
    // The next person takes over what still waits when the turn changes.
    if target.1 == unanswered_alerts::ON_CALL {
        return sha256_hex(&target.2);
    }
    let mut place = vec![json!(target.2), target.3["to"].clone(), target.3["connection"].clone()];
    // The address of Telegram names only the bot. Other digests stay as they are in the queue.
    place.extend(target.3.get("chat_id").cloned());
    sha256_hex(&json!(place).to_string())
}

fn prepare_delivery(
    alert_id: &str,
    event: &OperationalAlertEvent,
    target: &AlertTarget,
) -> Delivery {
    let delivery_id = format!("fdg-{}-{}-{alert_id}", target.0, target.1);
    let now = current_unix_secs();
    Delivery {
        delivery_id,
        alert_id: alert_id.to_owned(),
        channel_kind: target.0.to_owned(),
        binding: target.1.to_owned(),
        target_digest: target_digest(target),
        event: event.clone(),
        scope_ref: event.subscription_id.clone(),
        conversation_id: format!("alert:{alert_id}"),
        created_at: format_utc_rfc3339_now(),
        state: "pending".into(),
        revision: 0,
        attempt_count: 0,
        next_at: now,
        expires_at: now + MAX_AGE_SECS,
        lease_until: 0,
        terminal_at: None,
        duplicate_risk: false,
        execution_authority: false,
        admitted: false,
    }
}

/// The alert ID repeats after its cooldown, so each deferral needs its own delivery ID.
fn prepare_deferred(
    alert_id: &str,
    event: &OperationalAlertEvent,
    target: &AlertTarget,
    now: u64,
) -> Delivery {
    let mut delivery = prepare_delivery(alert_id, event, target);
    delivery.delivery_id = format!("{}-{now}", delivery.delivery_id);
    delivery.next_at = now;
    delivery.expires_at = now + DEFERRED_MAX_AGE_SECS;
    delivery.admitted = true;
    delivery
}

fn lacks_recipient(target: &AlertTarget) -> bool {
    target.0 == "email"
        && !target
            .3
            .get("to")
            .and_then(serde_json::Value::as_array)
            .is_some_and(|to| !to.is_empty())
}

fn enqueue_sql(delivery: &Delivery) -> Result<String, &'static str> {
    let key = pg_quote_literal(&format!("runtime:alert-delivery:{}", delivery.delivery_id));
    let value = serde_json::to_string(delivery).map_err(|_| "finding_delivery_encode_failed")?;
    let value = pg_quote_literal(&value);
    Ok(format!(
        "INSERT INTO state_kv (key, value, updated_at) VALUES ({key}, {value}::jsonb, now()) \
         ON CONFLICT (key) DO NOTHING"
    ))
}

pub(crate) async fn enqueue_finding_deliveries(
    pg: &mut PgWireClient,
    alert_id: &str,
    event: &OperationalAlertEvent,
) -> Result<(), &'static str> {
    if alert_mutes::keeps_quiet(pg, alert_id, event).await {
        return Ok(());
    }
    enqueue(pg, alert_id, event, prepare_delivery).await.map(|_| ())
}

/// Queues a message that no repeat gate may drop and that waits up to a day for its channel. Returns the
/// channel and the ID of each delivery.
pub(super) async fn enqueue_notice(
    pg: &mut PgWireClient,
    notice_id: &str,
    event: &OperationalAlertEvent,
) -> Result<Vec<(String, String)>, &'static str> {
    let now = current_unix_secs();
    let queued =
        enqueue(pg, notice_id, event, |id, event, target| prepare_deferred(id, event, target, now)).await?;
    ensure_delivery_worker();
    Ok(queued)
}

async fn enqueue(
    pg: &mut PgWireClient,
    alert_id: &str,
    event: &OperationalAlertEvent,
    prepare: impl Fn(&str, &OperationalAlertEvent, &AlertTarget) -> Delivery,
) -> Result<Vec<(String, String)>, &'static str> {
    let targets = tokio::time::timeout(
        Duration::from_secs(3),
        collect_alert_targets(alert_id, event),
    )
    .await
    .map_err(|_| "finding_delivery_bindings_timeout")?;
    let mut queued = Vec::new();
    for target in &targets {
        if lacks_recipient(target) {
            eprintln!("finding_delivery_email_recipient_unavailable");
            continue;
        }
        let delivery = prepare(alert_id, event, target);
        pg.simple_query(&enqueue_sql(&delivery)?)
            .await
            .map_err(|_| "finding_delivery_enqueue_failed")?;
        queued.push((delivery.channel_kind, delivery.delivery_id));
    }
    Ok(queued)
}

fn delivery_database_url() -> Option<String> {
    ["FDAI_DATABASE_URL", "FDAI_STATE_STORE_DSN"]
        .iter()
        .filter_map(|key| std::env::var(key).ok())
        .map(|dsn| dsn.trim().to_owned())
        .find(|dsn| !dsn.is_empty())
}

/// Starts the delivery worker for deferred alerts even when no Pantheon agent runs here.
pub(crate) fn ensure_delivery_worker() {
    if let Some(dsn) = delivery_database_url() {
        spawn_finding_delivery_worker(&dsn);
    }
}

async fn store_deferred(delivery: &Delivery) -> Result<(), &'static str> {
    let dsn = delivery_database_url().ok_or("finding_delivery_database_unconfigured")?;
    let cfg =
        PgConnectionConfig::from_dsn(&dsn).map_err(|_| "finding_delivery_invalid_database")?;
    let sql = enqueue_sql(delivery)?;
    let store = async {
        let mut pg = PgWireClient::checkout_pooled(&cfg)
            .await
            .map_err(|_| "finding_delivery_database_unavailable")?;
        pg.simple_query(&sql)
            .await
            .map_err(|_| "finding_delivery_enqueue_failed")?;
        PgWireClient::checkin_pooled(&cfg, pg).await;
        Ok(())
    };
    tokio::time::timeout(Duration::from_secs(5), store)
        .await
        .map_err(|_| "finding_delivery_enqueue_timeout")?
}

/// Queues one delivery for the worker; `false` when it could not be stored.
pub(super) async fn defer_delivery(
    alert_id: &str,
    event: &OperationalAlertEvent,
    target: &AlertTarget,
    now: u64,
) -> bool {
    if lacks_recipient(target) {
        eprintln!("finding_delivery_email_recipient_unavailable");
        return true;
    }
    if let Err(code) = store_deferred(&prepare_deferred(alert_id, event, target, now)).await {
        eprintln!("[operational-alert-dispatcher] alert={alert_id} stage=defer code={code}");
        return false;
    }
    ensure_delivery_worker();
    if let Ok(mut guard) = ledger().lock() {
        guard.total_deferred = guard.total_deferred.saturating_add(1);
    }
    true
}

pub(crate) fn record_committed_finding_alert(alert_id: String, event: OperationalAlertEvent) {
    if let Ok(mut guard) = ledger().lock() {
        guard.total_emitted = guard.total_emitted.saturating_add(1);
        if guard.recent.len() >= MAX_RECENT_ALERTS {
            guard.recent.pop_front();
        }
        guard.recent.push_back(StoredOperationalAlert {
            alert_id,
            event,
            decision: "emit_first",
            webhook_dispatched: false,
            acknowledged: false,
            recorded_at: format_utc_rfc3339_now(),
        });
    }
}

/// The most urgent message leaves first. A new one goes before one that was tried already.
fn claim_sql(now: u64) -> String {
    let lease = now + LEASE_SECS;
    format!(
        "WITH candidate AS (SELECT key FROM state_kv \
           WHERE key >= 'runtime:alert-delivery:fdg' AND key < 'runtime:alert-delivery:fdh' \
             AND key LIKE '{PREFIX}%' AND value->>'state' = 'pending' \
             AND (value->>'next_at')::bigint <= {now} AND (value->>'expires_at')::bigint > {now} \
           ORDER BY array_position(ARRAY['critical','high','medium','low'], value->'event'->>'severity') NULLS LAST, \
             COALESCE((value->>'admitted')::boolean, false), updated_at, key \
           LIMIT 1 FOR UPDATE SKIP LOCKED) \
         UPDATE state_kv q SET updated_at = now(), value = q.value || jsonb_build_object(\
           'state', 'sending', 'lease_until', {lease}, 'revision', (q.value->>'revision')::bigint + 1) \
         FROM candidate WHERE q.key = candidate.key RETURNING q.key, q.value::text"
    )
}

fn expire_sql(now: u64) -> String {
    format!(
        "WITH expired AS (SELECT key FROM state_kv \
           WHERE key >= 'runtime:alert-delivery:fdg' AND key < 'runtime:alert-delivery:fdh' \
             AND key LIKE '{PREFIX}%' AND (\
           (value->>'state' = 'pending' AND (value->>'expires_at')::bigint <= {now}) OR \
           (value->>'state' IN ('sending', 'accepted') AND (value->>'lease_until')::bigint <= {now})) \
           ORDER BY updated_at, key LIMIT 32 FOR UPDATE SKIP LOCKED) \
         UPDATE state_kv q SET updated_at = now(), value = q.value || jsonb_build_object(\
           'state', CASE q.value->>'state' WHEN 'pending' THEN 'abandoned' ELSE 'ambiguous' END, \
           'terminal_at', now(), 'duplicate_risk', q.value->>'state' <> 'pending', \
           'attempt_count', (q.value->>'attempt_count')::bigint \
             + CASE q.value->>'state' WHEN 'sending' THEN 1 ELSE 0 END, \
           'last_error_code', CASE q.value->>'state' WHEN 'pending' THEN 'delivery_expired' \
             ELSE 'delivery_unconfirmed' END) FROM expired WHERE q.key = expired.key"
    )
}

fn finish_sql(key: &str, revision: u64, now: u64, change: &serde_json::Value) -> String {
    let key = pg_quote_literal(key);
    let change = pg_quote_literal(&change.to_string());
    format!(
        "UPDATE state_kv SET value = value || {change}::jsonb, updated_at = now() \
         WHERE key = {key} AND value->>'state' = 'sending' \
           AND (value->>'revision')::bigint = {revision} \
           AND (value->>'lease_until')::bigint > {now} RETURNING key"
    )
}

fn retry_state(outcome: &WebhookDispatchOutcome, attempts: u32) -> &'static str {
    if outcome.not_sent {
        return if outcome.permanent_client_error || attempts >= MAX_ATTEMPTS {
            "abandoned"
        } else {
            "pending"
        };
    }
    match (outcome.ok, outcome.http_status) {
        (true, _) => "accepted",
        (false, Some(429)) if attempts < MAX_ATTEMPTS => "pending",
        (false, Some(status)) if (400..500).contains(&status) && status != 408 => "abandoned",
        (false, _) => "ambiguous",
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Admission {
    Permit,
    Defer,
    Suppress,
}

fn admit_delivery(delivery: &Delivery, now: u64) -> Admission {
    ledger().lock().map_or(Admission::Defer, |mut guard| {
        admit_with_ledger(&mut guard, delivery, now)
    })
}

fn admit_with_ledger(
    guard: &mut AlertDispatcherLedger,
    delivery: &Delivery,
    now: u64,
) -> Admission {
    if is_channel_circuit_open(guard, &delivery.channel_kind, now) {
        return Admission::Defer;
    }
    let event = &delivery.event;
    let kind = format!("{}|{}", event.source, event.alert_kind);
    if delivery.admitted {
        return if take_burst_slot(guard, &kind, event.severity, now) {
            Admission::Permit
        } else {
            Admission::Defer
        };
    }
    let dedup_key = format!(
        "{kind}|{}|{}|{}",
        event.resource_id, delivery.channel_kind, delivery.binding
    );
    if delivery.attempt_count == 0
        && evaluate_alert_delta_gate_with_digest(
            guard.last_seen.get(&dedup_key).copied(),
            guard.last_digest.get(&dedup_key).map(String::as_str),
            now,
            event.severity,
            &event.evidence_digest,
            ALERT_COOLDOWN_SECS,
            STEADY_STATE_COOLDOWN_SECS,
        ) == AlertDeltaDecision::SuppressCooldown
    {
        return Admission::Suppress;
    }
    // Share the budget with the existing dispatcher rather than creating a second sender budget.
    if !take_burst_slot(guard, &kind, event.severity, now) {
        return Admission::Defer;
    }
    if guard.last_seen.len() >= MAX_DEDUP_KEYS && !guard.last_seen.contains_key(&dedup_key) {
        if let Some(oldest) = evict_oldest_dedup_key(&mut guard.last_seen) {
            guard.last_digest.remove(&oldest);
        }
    }
    guard
        .last_seen
        .insert(dedup_key.clone(), (now, event.severity));
    guard
        .last_digest
        .insert(dedup_key, event.evidence_digest.clone());
    Admission::Permit
}

async fn run_delivery_tick<Resolve, ResolveFuture, Send, SendFuture>(
    pg: &mut PgWireClient,
    resolve: Resolve,
    send: Send,
) -> Result<(), &'static str>
where
    Resolve: FnOnce(String, OperationalAlertEvent) -> ResolveFuture,
    ResolveFuture: Future<Output = Vec<AlertTarget>>,
    Send: FnOnce(String, serde_json::Value) -> SendFuture,
    SendFuture: Future<Output = WebhookDispatchOutcome>,
{
    let now = current_unix_secs();
    pg.simple_query(&expire_sql(now))
        .await
        .map_err(|_| "finding_delivery_expiry_failed")?;
    let claim = pg
        .simple_query(&claim_sql(now))
        .await
        .map_err(|_| "finding_delivery_claim_failed")?;
    let Some(row) = claim.rows.first() else {
        return Ok(());
    };
    let [Some(key), Some(raw)] = row.as_slice() else {
        return Err("finding_delivery_claim_invalid");
    };
    let delivery: Delivery =
        serde_json::from_str(raw).map_err(|_| "finding_delivery_decode_failed")?;
    let targets = tokio::time::timeout(
        Duration::from_secs(3),
        resolve(delivery.alert_id.clone(), delivery.event.clone()),
    )
    .await
    .map_err(|_| "finding_delivery_bindings_timeout")?;
    let matching = targets.iter().find(|target| {
        target.0 == delivery.channel_kind
            && target.1 == delivery.binding
            && target_digest(target) == delivery.target_digest
    });
    let mut breaker_sql = None;
    // Somebody may have muted it while it waited.
    let is_muted = alert_mutes::keeps_quiet(pg, &delivery.alert_id, &delivery.event).await;
    let change = match matching {
        _ if is_muted => json!({
            "state": "suppressed",
            "terminal_at": format_utc_rfc3339_now(),
            "last_error_code": "alert_muted",
        }),
        None => json!({
            "state": "abandoned",
            "terminal_at": format_utc_rfc3339_now(),
            "last_error_code": "binding_changed",
        }),
        Some(target) => match admit_delivery(&delivery, current_unix_secs()) {
            Admission::Defer => json!({"state": "pending", "next_at": current_unix_secs() + 60}),
            Admission::Suppress => json!({
                "state": "suppressed",
                "terminal_at": format_utc_rfc3339_now(),
                "last_error_code": "finding_delivery_cooldown",
            }),
            Admission::Permit => {
                let send_timeout = send_timeout(&target.2);
                if current_unix_secs().saturating_add(send_timeout.as_secs())
                    >= delivery.lease_until
                {
                    return Err("finding_delivery_lease_too_short");
                }
                let mut outcome = match tokio::time::timeout(
                    send_timeout,
                    send(target.2.clone(), target.3.clone()),
                )
                .await
                {
                    Ok(outcome) => outcome,
                    Err(_) => WebhookDispatchOutcome {
                        ok: false,
                        http_status: None,
                        error_code: Some("finding_delivery_send_timeout".into()),
                        error_detail: None,
                        latency_ms: send_timeout.as_millis() as u64,
                        permanent_client_error: false,
                        not_sent: false,
                    },
                };
                let now = current_unix_secs();
                let now_iso = format_utc_rfc3339_now();
                // Provider-supplied response fields can echo destination credentials.
                outcome.error_detail = None;
                // A request that never left has only our own code, which names what to fix.
                if !outcome.not_sent {
                    outcome.error_code = (!outcome.ok).then(|| {
                        outcome.http_status.map_or_else(
                            || String::from("provider_no_response"),
                            |status| format!("http_{status}"),
                        )
                    });
                }
                let attempts = delivery.attempt_count + 1;
                let state = retry_state(&outcome, attempts);
                if let Ok(mut guard) = ledger().lock() {
                    let (mode, reason) = record_channel_outcome(
                        &mut guard,
                        &delivery.channel_kind,
                        &outcome,
                        now,
                        &now_iso,
                    );
                    breaker_sql = Some(build_channel_breaker_upsert_sql(
                        &delivery.channel_kind,
                        &mode,
                        &reason,
                        &now_iso,
                    ));
                }
                json!({
                    "state": state,
                    "attempt_count": attempts,
                    "next_at": now + 60,
                    "lease_until": now + CONFIRMATION_SECS,
                    "http_status": outcome.http_status,
                    "last_error_code": match &outcome.error_code {
                        _ if outcome.ok => "",
                        Some(code) if outcome.not_sent => code,
                        _ => "provider_not_confirmed",
                    },
                    "duplicate_risk": state == "ambiguous",
                    "terminal_at": matches!(state, "ambiguous" | "abandoned").then_some(now_iso),
                })
            }
        },
    };
    let finish = pg
        .simple_query(&finish_sql(
            key,
            delivery.revision,
            current_unix_secs(),
            &change,
        ))
        .await
        .map_err(|_| "finding_delivery_result_write_failed")?;
    if finish.rows.is_empty() {
        return Err("finding_delivery_lease_lost");
    }
    if change["state"] == "accepted" {
        if let Ok(mut guard) = ledger().lock() {
            if let Some(record) = guard
                .recent
                .iter_mut()
                .find(|r| r.alert_id == delivery.alert_id)
            {
                record.webhook_dispatched = true;
            }
        }
    }
    if let Some(sql) = breaker_sql {
        pg.simple_query(&sql)
            .await
            .map_err(|_| "finding_delivery_breaker_write_failed")?;
    }
    Ok(())
}

pub(crate) fn spawn_finding_delivery_worker(dsn: &str) {
    let Ok(cfg) = PgConnectionConfig::from_dsn(dsn) else {
        eprintln!("finding_delivery_worker_invalid_database");
        return;
    };
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    let (digest, desks) = (cfg.clone(), cfg.clone());
    crate::keep_running::keep_running("alert-desks", move || super::alert_desks::run_worker(desks.clone()));
    crate::keep_running::keep_running("alert-digest", move || super::alert_digest::run_worker(digest.clone()));
    crate::keep_running::keep_running("finding-delivery", move || {
        let cfg = cfg.clone();
        async move {
        let mut ticks = tokio::time::interval(Duration::from_secs(3));
        ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            ticks.tick().await;
            let Ok(mut pg) = PgWireClient::checkout_pooled(&cfg).await else {
                eprintln!("finding_delivery_worker_database_unavailable");
                continue;
            };
            if let Err(code) = super::incident_shares::tick(&mut pg).await {
                eprintln!("{code}");
            }
            if let Err(code) = super::approval_notices::tick(&mut pg).await {
                eprintln!("approval_notices: {code}");
            }
            let result = run_delivery_tick(
                &mut pg,
                |id, event| async move { collect_alert_targets(&id, &event).await },
                |url, payload| async move { send_to_target(&url, &payload).await },
            )
            .await;
            match result {
                Ok(()) => PgWireClient::checkin_pooled(&cfg, pg).await,
                Err(code) => eprintln!("{code}"),
            }
        }
    }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::operational_alert_dispatcher::AlertSeverity;

    fn event() -> OperationalAlertEvent {
        OperationalAlertEvent {
            source: "fixture".into(),
            alert_kind: "fixture_kind".into(),
            severity: AlertSeverity::High,
            subscription_id: "fixture_scope".into(),
            resource_id: "fixture_resource".into(),
            title: "Test finding".into(),
            summary: "Test observation".into(),
            recommended_guard: None,
            evidence_digest: "fixture_digest".into(),
            observed_at: "2026-01-01T00:00:00Z".into(),
        }
    }

    #[test]
    fn finding_notification_outbox_freezes_binding_without_saving_destination() {
        let target = (
            "email",
            "default",
            "https://example.com/fixture-url".into(),
            json!({"to": ["fixture@example.com"]}),
        );
        let delivery = prepare_delivery("finding-alert", &event(), &target);
        let sql = enqueue_sql(&delivery).unwrap();
        assert!(!sql.contains("fixture-url"));
        assert!(!sql.contains("fixture@example.com"));
        assert_eq!(
            delivery.delivery_id,
            prepare_delivery("finding-alert", &event(), &target).delivery_id
        );
        let other_recipient = (
            "email",
            "default",
            String::from("https://example.com/fixture-url"),
            json!({"to": ["different@example.com"]}),
        );
        assert_ne!(delivery.target_digest, target_digest(&other_recipient));
        let other_wording = (
            "email",
            "default",
            other_recipient.2,
            json!({"to": ["fixture@example.com"], "body_html": "new"}),
        );
        assert_eq!(delivery.target_digest, target_digest(&other_wording));
        // What is queued at an update must still find its target.
        assert_eq!(
            delivery.target_digest,
            sha256_hex(&json!(["https://example.com/fixture-url", ["fixture@example.com"], null]).to_string())
        );
        let chat = |id: &str| ("telegram", "default", String::from("https://example.com/bot"), json!({"chat_id": id}));
        assert_ne!(target_digest(&chat("1")), target_digest(&chat("2")));
    }

    #[test]
    fn deferred_security_alert_waits_for_budget_and_is_never_suppressed_as_a_repeat() {
        let target = (
            "teams",
            "ops",
            "https://example.com/fixture-url".into(),
            json!({}),
        );
        let first = prepare_deferred("alert", &event(), &target, 1000);
        // The same alert ID deferred again later must not hit `ON CONFLICT DO NOTHING`.
        let later = prepare_deferred("alert", &event(), &target, 1400);
        assert_ne!(first.delivery_id, later.delivery_id);
        assert!(format!("runtime:alert-delivery:{}", first.delivery_id).starts_with(PREFIX));
        assert_eq!(first.expires_at, 1000 + DEFERRED_MAX_AGE_SECS);
        assert!(!enqueue_sql(&first).unwrap().contains("fixture-url"));

        let mut ledger = AlertDispatcherLedger::default();
        for _ in 0..3 {
            assert_eq!(
                admit_with_ledger(&mut ledger, &first, 1000),
                Admission::Permit
            );
        }
        assert_eq!(
            admit_with_ledger(&mut ledger, &first, 1001),
            Admission::Defer
        );
        assert_eq!(
            admit_with_ledger(&mut ledger, &first, 1061),
            Admission::Permit
        );
        assert_eq!(ledger.total_suppressed, 0);

        // A Finding still passes the repeat gate, and rows written before the field existed parse.
        let finding = prepare_delivery("finding", &event(), &target);
        assert_eq!(
            admit_with_ledger(&mut ledger, &finding, 2000),
            Admission::Permit
        );
        assert_eq!(
            admit_with_ledger(&mut ledger, &finding, 2001),
            Admission::Suppress
        );
        let mut old = serde_json::to_value(&finding).unwrap();
        old.as_object_mut().unwrap().remove("admitted");
        assert!(!serde_json::from_value::<Delivery>(old).unwrap().admitted);
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn the_most_urgent_message_in_the_queue_leaves_first() {
        crate::test_database::with_test_database(|db| async move {
            let mut pg = PgWireClient::connect(&db.cfg).await.expect("connect");
            let target = ("webhook", "fixture", String::from("https://example.com"), json!({}));
            let now = current_unix_secs();
            for (id, severity) in [("m", AlertSeverity::Medium), ("h", AlertSeverity::High), ("c", AlertSeverity::Critical), ("h2", AlertSeverity::High)] {
                let event = OperationalAlertEvent { severity, resource_id: id.into(), ..event() };
                let mut delivery = prepare_deferred(id, &event, &target, now);
                delivery.next_at = now;
                pg.simple_query(&enqueue_sql(&delivery).expect("sql")).await.expect("enqueue");
            }
            let mut order = Vec::new();
            for _ in 0..4 {
                let claimed = pg.simple_query(&claim_sql(now)).await.expect("claim");
                let raw = claimed.rows[0][1].clone().expect("a delivery");
                order.push(serde_json::from_str::<Delivery>(&raw).expect("decode").alert_id);
            }
            assert_eq!(order, ["c", "h", "h2", "m"]);
        })
        .await;
    }

    #[test]
    fn finding_notification_outbox_does_not_retry_uncertain_delivery() {
        let status = |http_status| WebhookDispatchOutcome {
            ok: http_status == Some(202),
            http_status,
            error_code: None,
            error_detail: None,
            latency_ms: 0,
            permanent_client_error: false,
            not_sent: false,
        };
        assert_eq!(retry_state(&status(Some(202)), 1), "accepted");
        assert_eq!(retry_state(&status(Some(429)), 1), "pending");
        assert_eq!(retry_state(&status(Some(429)), MAX_ATTEMPTS), "abandoned");
        assert_eq!(retry_state(&status(Some(401)), 1), "abandoned");
        assert_eq!(retry_state(&status(Some(502)), 1), "ambiguous");
        assert_eq!(retry_state(&status(None), 1), "ambiguous");

        let never_left = |permanent| WebhookDispatchOutcome {
            not_sent: true,
            permanent_client_error: permanent,
            ..status(None)
        };
        assert_eq!(retry_state(&never_left(false), 1), "pending");
        assert_eq!(retry_state(&never_left(false), MAX_ATTEMPTS), "abandoned");
        assert_eq!(retry_state(&never_left(true), 1), "abandoned");
    }
}
