//! Saga writes every decision and action to the audit chain, and opens issues for people.

use super::*;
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
            let last = tx.state("chain-checked").await?.and_then(|done| done["at_s"].as_i64());
            if last.is_some_and(|at| at + 3600 > tx.now_s) {
                return Ok(());
            }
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
            Some("its_content_does_not_match_its_hash")
        } else {
            None
        };
        if let Some(reason) = broken {
            let id = format!("audit-chain:{seq}");
            let issue = json!({
                "issue_id": id, "title": format!("Audit entry {seq} was changed after it was written"),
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
    let done = json!({"at_s": tx.now_s, "last_seq": seq});
    tx.set_state("chain-checked", &done).await
}

/// The outcomes that need a person although no agent can act on them.
fn problem(event: &AgentEvent) -> Option<(&'static str, &'static str)> {
    if event.topic == topic::RECOVERY_EFFECT_OBSERVATION && event.text("outcome") == "undo_not_observed" {
        return Some(("The inventory does not show that a change was undone", "high"));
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
