//! Saga writes every decision and action to the audit chain, and opens issues for people.

use super::*;
use fdai_agents::spec::topic;
use fdai_http_runtime::serde_json::json;

pub(super) async fn on_event(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    // Samples are measurements. The agents that judge them publish what is worth keeping.
    if event.text("kind").starts_with("sample.") {
        return Ok(());
    }
    if let Some(open) = super::super::incident_already_open_sql(event) {
        if !tx.sql(&open).await?.is_empty() {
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

/// The outcomes that need a person although no agent can act on them.
fn problem(event: &AgentEvent) -> Option<(&'static str, &'static str)> {
    match (event.topic.as_str(), event.text("state")) {
        (topic::ACTION_RUN, "rollback_failed") => Some(("A failed change was not rolled back", "critical")),
        (topic::ACTION_RUN, "unverified") => Some(("The effect of a change is unknown", "high")),
        (topic::ACTION_RUN, "failed") => Some(("An approved change failed", "high")),
        (topic::ACTION_RUN, "rolled_back") => Some(("A change had no effect and was rolled back", "high")),
        (topic::ACTION_RUN, "expired") => Some(("Nobody decided on a proposed change", "medium")),
        _ => None,
    }
}
