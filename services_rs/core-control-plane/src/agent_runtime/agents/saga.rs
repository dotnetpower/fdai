// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Saga writes every decision and action to the audit chain, and opens issues for people.

use super::*;
use fdai_agents::promotion::went_wrong;
use fdai_agents::spec::topic;
use fdai_http_runtime::serde_json::json;

pub(super) async fn on_event(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    // Samples are measurements. The agents that judge them publish what is worth keeping.
    if event.text("kind").starts_with("sample.") {
        return Ok(());
    }
    if let Some(done) = super::super::incident_event_already_done_sql(event) {
        if !tx.sql(&done).await?.is_empty() {
            return Ok(());
        }
    }
    let mut entry = event.payload.clone();
    let kind = match event.text("action_kind") {
        "" => event.topic.replace("object.", "agent."),
        given => given.to_string(),
    };
    let actor = match event.text("actor") {
        "" => event.publisher.as_str().to_string(),
        given => given.to_string(),
    };
    let mode = if event.text("mode") == "enforce" { "enforce" } else { "shadow" };
    for (field, value) in [
        ("event_id", event.event_id.as_str()),
        ("correlation_id", &event.correlation_id),
        ("idempotency_key", &event.idempotency_key),
        ("topic", &event.topic),
        ("producer_principal", event.publisher.as_str()),
        ("action_kind", &kind),
        ("actor", &actor),
        ("mode", mode),
        ("recorded_at", &event.emitted_at),
        ("audit_writer", "Saga"),
    ] {
        entry[field] = json!(value);
    }
    let (audit_seq, hash) = crate::pantheon_control_loop::append_chained_audit_entry(
        tx.client,
        &event.event_id,
        &event.correlation_id,
        &actor,
        &kind,
        mode,
        &entry.to_string().replace("\\u0000", ""),
    )
    .await?;
    let receipt = json!({
        "audit_seq": audit_seq,
        "entry_hash": hash,
        "topic": event.topic,
        "resource_ref": event.text("resource_ref"),
        "subject": event.payload,
    });
    tx.publish(follow_up(event, topic::AUDIT_ENTRY, format!("audit:{}", event.seq), receipt))
        .await?;
    if event.topic == topic::ISSUE {
        return Ok(());
    }
    if let Some((title, severity)) = problem(event) {
        let issue = json!({
            "issue_id": short_id("issue", &event.idempotency_key),
            "title": title,
            "severity": severity,
            "cause_topic": event.topic,
            "resource_ref": event.text("resource_ref"),
            "rule_id": event.text("rule_id"),
            "action_type": event.text("action_type"),
            "run_id": event.text("run_id"),
            "detail": event.text("reason"),
        });
        tx.publish(follow_up(event, topic::ISSUE, format!("issue:{}", event.idempotency_key), issue))
            .await?;
    }
    Ok(())
}

const ENTRIES_PER_CHECK: usize = 500;

/// Walks through the audit chain again and again, and compares each entry with its hash.
///
/// Entries from before this agent wrote the chain used other formats, so the walk starts at the
/// first entry with its mark.
pub(super) async fn check_chain(tx: &mut AgentTx<'_>) -> Result<(), String> {
    let cursor = match tx.state("chain-check").await? {
        Some(cursor) => cursor,
        None => {
            if let Some(done) = tx.state("chain-checked").await? {
                if done["at_s"].as_i64().is_some_and(|at| at + 3600 > tx.now_s) {
                    return Ok(());
                }
                check_newest(tx, &done).await?;
            }
            check_oldest(tx).await?;
            json!({"seq": 0, "hash": ""})
        }
    };
    let after = cursor["seq"].as_i64().unwrap_or(0);
    let rows = tx
        .sql(&format!(
            "SELECT seq, event_id, correlation_id, actor, action_kind, mode, entry::text, \
               previous_hash, entry_hash FROM audit_log \
             WHERE seq > GREATEST({after}, COALESCE((SELECT min(seq) FROM audit_log \
               WHERE entry->>'audit_writer' = 'Saga'), 9223372036854775807) - 1) \
             ORDER BY seq LIMIT {ENTRIES_PER_CHECK}"
        ))
        .await?;
    let mut hash = text(&cursor, "hash").to_string();
    let mut seq = after;
    for row in &rows {
        seq = cell(row, 0).parse().map_err(|_| String::from("audit_sequence_invalid"))?;
        let entry: Value = fdai_http_runtime::serde_json::from_str(cell(row, 6))
            .map_err(|_| String::from("audit_entry_invalid"))?;
        let content = format!(
            "{}|{}|{}|{}|{}|{}|{entry}",
            cell(row, 7), cell(row, 1), cell(row, 2), cell(row, 3), cell(row, 4), cell(row, 5)
        );
        let broken = if !hash.is_empty() && cell(row, 7) != hash {
            Some("an_entry_before_it_is_missing_or_changed")
        } else if digest(&content) != cell(row, 8) {
            if has_older_format(row, &entry) {
                end_false_report(tx, seq).await?;
                None
            } else {
                Some("its_content_does_not_match_its_hash")
            }
        } else {
            None
        };
        if let Some(reason) = broken {
            let id = format!("audit-chain:{seq}");
            let issue = json!({
                "issue_id": id, "title": changed_title(seq),
                "severity": "critical", "cause_topic": "audit_chain", "detail": reason,
            });
            tx.publish(NewEvent::new(topic::ISSUE, id.clone(), id, issue)).await?;
        }
        hash = cell(row, 8).to_string();
    }
    if rows.len() == ENTRIES_PER_CHECK {
        return tx.set_state("chain-check", &json!({"seq": seq, "hash": hash})).await;
    }
    tx.delete_state("chain-check").await?;
    let done = json!({"at_s": tx.now_s, "last_seq": seq, "last_hash": hash});
    tx.set_state("chain-checked", &done).await
}

/// The links between entries cannot show that the newest entries were removed, because the next entry
/// then follows an older one. The entry that ended the previous walk must still be there.
async fn check_newest(tx: &mut AgentTx<'_>, done: &Value) -> Result<(), String> {
    let (Some(seq), hash) = (done["last_seq"].as_i64(), text(done, "last_hash")) else { return Ok(()) };
    // A walk of an earlier version stored no hash.
    if hash.is_empty() {
        return Ok(());
    }
    let found = tx
        // fdai-ignore: fdai-ql/rust-sqli-format reason=the number is an integer and the hash is quoted
        .sql(&format!(
            "SELECT 1 FROM audit_log WHERE seq = {seq} AND entry_hash = {}",
            pg_quote_literal(hash)
        ))
        .await?;
    if !found.is_empty() {
        return Ok(());
    }
    let id = format!("audit-chain:removed:{seq}");
    let issue = json!({
        "issue_id": id, "title": format!("Audit entry {seq} was removed after it was written"),
        "severity": "critical", "cause_topic": "audit_chain",
        "detail": "the_newest_entry_of_the_last_check_is_missing",
    });
    tx.publish(NewEvent::new(topic::ISSUE, id.clone(), id, issue)).await.map(|_| ())
}

/// The walk starts at the first entry that is there, so it cannot see that the entries before it were
/// removed. What the last check found at the start must still be there: the oldest entry, the first entry
/// of the walk, and the number of older entries, which the walk does not compare with their hashes.
///
/// The first check only remembers the start, because older history may have ended on purpose.
async fn check_oldest(tx: &mut AgentTx<'_>) -> Result<(), String> {
    let before = tx.state("chain-start").await?;
    let start = tx
        .sql(
            "WITH walk AS (SELECT seq, entry_hash FROM audit_log WHERE entry->>'audit_writer' = 'Saga' ORDER BY seq LIMIT 1), \
               oldest AS (SELECT seq, entry_hash FROM audit_log ORDER BY seq LIMIT 1) \
             SELECT oldest.seq, oldest.entry_hash, walk.seq, walk.entry_hash, \
               (SELECT count(*) FROM audit_log WHERE audit_log.seq < walk.seq) \
             FROM oldest, walk",
        )
        .await?;
    let now = start.first().map(|row| {
        json!({"oldest": [cell(row, 0), cell(row, 1)], "walk": [cell(row, 2), cell(row, 3)], "older": cell(row, 4)})
    });
    if before == now {
        return Ok(());
    }
    if let Some(before) = &before {
        // Nothing left at all, or an entry that is now the first one and was not before.
        let seq = now.as_ref().map_or("0", |now| now["walk"][0].as_str().unwrap_or("0")).to_string();
        let id = format!("audit-chain:oldest-removed:{}:{seq}", text(before, "older"));
        let issue = json!({
            "issue_id": id, "title": OLDEST_REMOVED, "severity": "critical", "cause_topic": "audit_chain",
            "detail": "the_oldest_entries_of_the_last_check_are_missing",
        });
        tx.publish(NewEvent::new(topic::ISSUE, id.clone(), id, issue)).await?;
    }
    match now {
        Some(now) => tx.set_state("chain-start", &now).await,
        None => tx.delete_state("chain-start").await,
    }
}

const OLDEST_REMOVED: &str = "The oldest audit entries were removed after they were written";

/// The title of the issue about an entry, which is also how its alert is found again.
fn changed_title(seq: i64) -> String {
    format!("Audit entry {seq} was changed after it was written")
}

/// Whether an intact entry has the hash that deliberations wrote until 2026-12-26. That hash covers
/// less, but the entry after it still proves its place in the chain.
fn has_older_format(row: &[Option<String>], entry: &Value) -> bool {
    cell(row, 3) == "fdai.pantheon.saga"
        && entry["audit_writer"].is_null()
        && digest(&format!("{}|{}|{entry}", cell(row, 2), cell(row, 4))) == cell(row, 8)
}

/// Ends the alert of an earlier check that did not know the older format.
async fn end_false_report(tx: &mut AgentTx<'_>, seq: i64) -> Result<(), String> {
    let sql = format!(
        "WITH ended AS (UPDATE state_kv SET updated_at = clock_timestamp(), \
             value = value || jsonb_build_object('state', 'resolved', 'resolved_at', \
               to_char(to_timestamp({now}) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')) \
           WHERE key LIKE 'runtime:operational-alert:%' AND value->>'category' = 'agent_issue' \
             AND value->>'vector' = {title} \
             AND value->>'observation' = 'its_content_does_not_match_its_hash' \
             AND COALESCE(value->>'state', 'open') IN ('open', 'acknowledged') \
             AND COALESCE(value->>'disposition', '') <> 'promoted' \
           RETURNING value->>'alert_id' AS id) \
         SELECT pg_notify({channel}, jsonb_build_object('alert_id', id, 'state', 'resolved')::text) FROM ended",
        now = tx.now_s,
        title = pg_quote_literal(&changed_title(seq)),
        channel = pg_quote_literal(crate::operational_alert_dispatcher::OPERATIONAL_ALERT_NOTIFY_CHANNEL),
    );
    tx.sql(&sql).await.map(|_| ())
}

/// The outcomes that need a person although no agent can act on them.
fn problem(event: &AgentEvent) -> Option<(&'static str, &'static str)> {
    if event.topic == topic::RECOVERY_EFFECT_OBSERVATION && event.text("outcome") == "undo_not_observed" {
        return Some(("The inventory does not show that a change was undone", "high"));
    }
    // Mimir returned the action to shadow mode. People get one message about the whole case.
    if event.topic == topic::ACTION_RUN && went_wrong(&event.payload).is_some() {
        let told = match event.text("state") {
            "failed" => Some(("An approved change failed, and its action only observes again", "high")),
            "rolled_back" => {
                Some(("A change did not work and was rolled back, and its action only observes again", "high"))
            }
            "rollback_failed" => {
                Some(("A failed change was not rolled back, and its action only observes again", "critical"))
            }
            "unverified" => {
                Some(("A resource got worse after a change, and its action only observes again", "high"))
            }
            _ => None,
        };
        if told.is_some() {
            return told;
        }
    }
    match (event.topic.as_str(), event.text("state")) {
        (topic::ACTION_RUN, "rollback_failed") => Some(("A failed change was not rolled back", "critical")),
        (topic::ACTION_RUN, "replaced_by_another_change") => {
            Some(("A change was not undone because somebody changed the resource again", "high"))
        }
        (topic::ACTION_RUN, "unverified") if event.text("effect") == "verified" => {
            Some(("A change took effect, but the health of its resource is not known", "medium"))
        }
        (topic::ACTION_RUN, "unverified") => Some(("The effect of a change is unknown", "high")),
        (topic::ACTION_RUN, "failed") if event.text("approver").is_empty() => {
            Some(("A proposed change did not meet its safeguards", "medium"))
        }
        (topic::ACTION_RUN, "failed") => Some(("An approved change failed", "high")),
        (topic::ACTION_RUN, "rolled_back") => Some(("A change did not work and was rolled back", "high")),
        (topic::ACTION_RUN, "expired") if event.text("reason").starts_with("held_too_long") => {
            Some(("A proposed change waited too long for a safeguard", "medium"))
        }
        (topic::ACTION_RUN, "expired") => Some(("Nobody decided on a proposed change", "medium")),
        _ => None,
    }
}
