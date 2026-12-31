// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Alerts about a condition that lasts, such as a resource that is down or a backup that fails.
//!
//! Every condition has an alert of its own, and people hear about it once: when it begins, when it
//! begins again, when it gets more severe, and when something new happens after a person checked it.
//! The stored alert decides this, so neither time nor a restart of Core sends a message again.
//!
//! Alerts of the same kind and severity that begin in the same cycle go out as one message for each
//! subscription, which lists them all. The message leaves in that cycle, so nothing waits for others.

use crate::observation_campaign_service_health::alerts::subscription_names;
use crate::operational_alert_dispatcher::{
    alert_id, forget_sent_alert, record_security_alert, reopen_security_alert, resolve_open_alerts,
    send_security_alert, AlertSeverity, OperationalAlertEvent,
};
use crate::realtime_admin_alert_bridge::AdminAlertSignal;
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgWireClient};
use fdai_http_runtime::serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

/// Text of a message with several alerts. Teams takes 28 KB with everything around the text.
const MAX_WEBHOOK_LIST_CHARS: usize = 12_000;
/// Telegram takes 4,096 characters.
const MAX_CHAT_LIST_CHARS: usize = 3_000;

/// One condition that lasts now.
pub(crate) struct Standing {
    pub event: OperationalAlertEvent,
    /// Tells apart several conditions of one resource. Empty when there is only one.
    pub part: String,
    /// When it last happened, for a condition that happens again and again, such as a failed job.
    pub occurrence: Option<String>,
    /// What it exposes, such as ports. Something new in here is news, something less is not.
    pub reach: Vec<String>,
    /// Title of a message about several of these, without the count.
    pub group_title: &'static str,
    /// The condition as one line of such a message.
    pub line: String,
}

/// An alert that people get now, with its ID.
#[derive(Clone)]
pub(crate) struct Sent {
    pub id: String,
    pub event: OperationalAlertEvent,
    group_title: &'static str,
    line: String,
}

struct Record {
    state: String,
    severity: String,
    occurrence: Option<String>,
    reach: BTreeSet<String>,
}

/// `<evidence>#<reach>@<occurrence>`
fn stored_evidence(standing: &Standing) -> String {
    let mut evidence = standing.event.evidence_digest.clone();
    if !standing.reach.is_empty() {
        evidence.push_str(&format!("#{}", standing.reach.join(",")));
    }
    if let Some(time) = &standing.occurrence {
        evidence.push_str(&format!("@{time}"));
    }
    evidence
}

/// Whether people have to hear about a condition that already has a record.
fn is_news(record: &Record, standing: &Standing) -> bool {
    let rank = |severity: &str| ["low", "medium", "high", "critical"].iter().position(|s| severity.eq_ignore_ascii_case(s));
    let worse = rank(standing.event.severity.as_str()) > rank(&record.severity);
    let again = matches!((&record.occurrence, &standing.occurrence), (Some(before), Some(now)) if now > before);
    let wider = standing.reach.iter().any(|part| !record.reach.contains(part));
    record.state == "resolved" || worse || wider || (again && record.state == "acknowledged")
}

async fn records(client: &mut PgWireClient, ids: &BTreeSet<String>) -> Result<BTreeMap<String, Record>, String> {
    if ids.is_empty() {
        return Ok(BTreeMap::new());
    }
    let keys: Vec<String> = ids.iter().map(|id| pg_quote_literal(&format!("runtime:operational-alert:{id}"))).collect();
    let found = client
        .simple_query(&format!(
            "SELECT value->>'alert_id', COALESCE(value->>'state', 'open'), value->>'severity', value->>'evidence_digest' \
             FROM state_kv WHERE key IN ({})",
            keys.join(",")
        ))
        .await?;
    let cell = |row: &Vec<Option<String>>, column: usize| row.get(column).cloned().flatten().unwrap_or_default();
    Ok(found
        .rows
        .iter()
        .map(|row| {
            let evidence = cell(row, 3);
            let (known, occurrence) = evidence.split_once('@').map_or((evidence.as_str(), None), |(known, time)| (known, Some(time.to_string())));
            let reach = known.split_once('#').map(|(_, reach)| reach.split(',').map(String::from).collect()).unwrap_or_default();
            (cell(row, 0), Record { state: cell(row, 1), severity: cell(row, 2), occurrence, reach })
        })
        .collect())
}

/// Keeps the text, severity and time of a known alert current. Nobody gets a message.
async fn refresh(client: &mut PgWireClient, id: &str, standing: &Standing) -> Result<(), String> {
    let event = &standing.event;
    let facts = json!({
        "vector": event.title,
        "observation": event.summary,
        "severity": event.severity.as_str(),
        "evidence_digest": stored_evidence(standing),
    });
    let facts = pg_quote_literal(&facts.to_string());
    let sql = format!(
        "UPDATE state_kv SET value = value || {facts}::jsonb || jsonb_build_object('detected_at', {}::text), updated_at = NOW() \
         WHERE key = {} AND COALESCE(value->>'state', 'open') IN ('open', 'acknowledged') \
           AND (NOT value @> {facts}::jsonb OR updated_at < NOW() - interval '6 hours')",
        pg_quote_literal(&event.observed_at),
        pg_quote_literal(&format!("runtime:operational-alert:{id}")),
    );
    client.simple_query(&sql).await.map(|_| ())
}

/// IDs of the open alerts of `kinds` whose resource was deleted after the alert last saw it. Two records
/// have to agree: Azure reported the deletion of exactly this resource, and the inventory does not hold
/// it. A resource that is only missing proves nothing, because the inventory does not cover every type.
pub(crate) async fn alerts_of_deleted_resources(
    client: &mut PgWireClient,
    source: &str,
    kinds: &[&str],
) -> Result<BTreeSet<String>, String> {
    let kinds: Vec<String> = kinds.iter().map(|kind| pg_quote_literal(kind)).collect();
    let found = client
        .simple_query(&format!(
            "WITH open AS MATERIALIZED ( \
                SELECT value->>'alert_id' AS id, lower(value->>'resource') AS resource, value->>'detected_at' AS seen \
                FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' \
                  AND value->>'surface' = {} AND value->>'category' IN ({}) \
                  AND COALESCE(value->>'state', 'open') IN ('open', 'acknowledged')), \
              gone AS MATERIALIZED (SELECT * FROM open WHERE NOT EXISTS ( \
                SELECT 1 FROM ontology_resource r WHERE r.object_type <> 'Change' AND lower(r.id) = open.resource)) \
             SELECT gone.id FROM gone WHERE EXISTS ( \
                SELECT 1 FROM ontology_resource c WHERE c.object_type = 'Change' \
                  AND 'arm.resourcechange.delete' IN (c.properties->>'type', c.properties->>'change_kind') \
                  AND lower(COALESCE(NULLIF(c.properties->>'target_resource_id', ''), c.properties->>'target_ref')) = gone.resource \
                  AND COALESCE(NULLIF(c.properties->>'effective_at', ''), \
                        to_char(c.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')) >= gone.seen)",
            pg_quote_literal(source),
            kinds.join(",")
        ))
        .await?;
    Ok(found.rows.into_iter().filter_map(|row| row.into_iter().next().flatten()).collect())
}

/// Raises, refreshes and ends the alerts of `kinds`, and returns the alerts that people get now.
/// `is_over` gets the alert ID and the evidence of an open alert whose condition is not in `standing`.
pub(crate) async fn keep_standing_alerts(
    client: &mut PgWireClient,
    source: &str,
    kinds: &[&str],
    standing: Vec<Standing>,
    is_over: impl Fn(&str, &str) -> bool,
) -> Result<Vec<Sent>, String> {
    let id_of = |s: &Standing| alert_id(&s.event, &s.part);
    let lasting: BTreeSet<String> = standing.iter().map(id_of).collect();
    for kind in kinds {
        resolve_open_alerts(client, source, kind, |id, evidence| !lasting.contains(id) && is_over(id, evidence)).await?;
    }
    let known = records(client, &lasting).await?;
    let (mut stored, mut untold) = (Vec::new(), Vec::new());
    let mut done = BTreeSet::new();
    for item in standing {
        let id = id_of(&item);
        if !done.insert(id.clone()) {
            continue;
        }
        if let Some(record) = known.get(&id) {
            if !is_news(record, &item) {
                if let Err(error) = refresh(client, &id, &item).await {
                    eprintln!("[standing-alerts] alert={id} not refreshed: {error}");
                }
                continue;
            }
        }
        let mut event = item.event.clone();
        event.evidence_digest = stored_evidence(&item);
        if known.contains_key(&id) {
            // One alert that cannot be written must not hold up the others. The next cycle tries again.
            if let Err(code) = reopen_security_alert(client, &event, &item.part).await {
                eprintln!("[standing-alerts] alert={id} not opened again: {code}");
                continue;
            }
            forget_sent_alert(&event, &item.part);
        }
        let recorded = record_security_alert(client, &event, &item.part).await;
        if recorded.is_muted {
            continue;
        }
        let sent = Sent { id, event, group_title: item.group_title, line: item.line };
        // The message leaves even when the alert cannot be stored. The next cycle then only stores it.
        if recorded.is_untold {
            untold.push(sent.clone());
        }
        match recorded.stored {
            Ok(()) => stored.push(sent),
            Err(code) => eprintln!("[standing-alerts] alert={} not stored: {code}", sent.id),
        }
    }
    if !untold.is_empty() {
        let names = subscription_names(client).await.unwrap_or_default();
        for (id, event) in messages(&untold, &names, MAX_WEBHOOK_LIST_CHARS) {
            send_security_alert(client, &id, &event).await;
        }
    }
    Ok(stored)
}

/// One message for each subscription, kind and severity, the most urgent first and otherwise in the order
/// of the alerts. A single alert is its own message. The ID is that of the first alert, which the link in the message opens.
fn messages(sent: &[Sent], names: &BTreeMap<String, String>, max_chars: usize) -> Vec<(String, OperationalAlertEvent)> {
    let mut groups: Vec<Vec<&Sent>> = Vec::new();
    let mut places = BTreeMap::new();
    for one in sent {
        let event = &one.event;
        let place = *places.entry((&event.subscription_id, &event.alert_kind, event.severity.as_str())).or_insert(groups.len());
        if place == groups.len() {
            groups.push(Vec::new());
        }
        groups[place].push(one);
    }
    groups.sort_by_key(|group| std::cmp::Reverse(group[0].event.severity));
    groups
        .into_iter()
        .map(|group| {
            let first = group[0];
            let mut event = first.event.clone();
            if group.len() > 1 {
                let subscription = names.get(&event.subscription_id).unwrap_or(&event.subscription_id).clone();
                event.title = format!("{} ({})", first.group_title, group.len());
                event.summary = list(&group, &subscription, max_chars);
                if group.iter().any(|one| one.event.resource_id != first.event.resource_id) {
                    event.resource_id = subscription;
                }
            }
            (first.id.clone(), event)
        })
        .collect()
}

/// The subscription and one line for each alert. Lines that do not fit are counted.
fn list(group: &[&Sent], subscription: &str, max_chars: usize) -> String {
    let mut text = format!("Subscription: {subscription}");
    let mut length = text.chars().count();
    for (at, one) in group.iter().enumerate() {
        length += one.line.chars().count() + 3;
        if length > max_chars && at > 0 {
            text.push_str(&format!("\n- and {} more in the Console", group.len() - at));
            break;
        }
        text.push_str(&format!("\n- {}", one.line));
    }
    text
}

/// The messages for the chat apps that the alert dispatcher does not reach itself. Each names its
/// resources and its subscription.
pub(crate) fn chat_signals(
    sent: &[Sent],
    subscription_names: &BTreeMap<String, String>,
    next_step: &str,
) -> Vec<AdminAlertSignal> {
    let urgent: Vec<Sent> = sent.iter().filter(|sent| sent.event.severity >= AlertSeverity::High).cloned().collect();
    messages(&urgent, subscription_names, MAX_CHAT_LIST_CHARS)
        .into_iter()
        .map(|(id, event)| {
            let body = if event.summary.starts_with("Subscription: ") {
                event.summary
            } else {
                let subscription = subscription_names.get(&event.subscription_id).unwrap_or(&event.subscription_id);
                format!("{}\nResource: {}\nSubscription: {subscription}", event.summary, short_name(&event.resource_id))
            };
            AdminAlertSignal {
                // The stored alerts already decided that this is news.
                dedup_key: format!("campaign:{}:{id}:{}", event.alert_kind, event.observed_at),
                source: format!("observation_campaign:{}", event.alert_kind),
                severity: event.severity.as_str().to_string(),
                scope: event.subscription_id,
                title: event.title,
                body,
                korean: None,
                recommended_action: next_step.to_string(),
                target: String::new(),
                requires_hil_approval: false,
            }
        })
        .collect()
}

/// `vm-example (rg-example)`
pub(crate) fn short_name(resource_ref: &str) -> String {
    let parts: Vec<&str> = resource_ref.split('/').collect();
    let name = parts.last().copied().unwrap_or(resource_ref);
    match parts.iter().position(|part| *part == "resource-group").and_then(|at| parts.get(at + 1)) {
        Some(group) if parts.len() > 3 => format!("{name} ({group})"),
        _ => name.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sent(name: &str, scope: &str, kind: &str, severity: AlertSeverity) -> Sent {
        let event = OperationalAlertEvent {
            source: String::from("test"),
            alert_kind: kind.to_string(),
            severity,
            subscription_id: scope.to_string(),
            resource_id: format!("{scope}/resource-group/rg-example/vm/{name}"),
            title: format!("Down: {name}"),
            summary: format!("{name} is down."),
            recommended_guard: None,
            evidence_digest: String::new(),
            observed_at: String::from("2026-12-30T09:00:00Z"),
        };
        Sent { id: name.to_string(), event, group_title: "Resources down", line: name.to_string() }
    }

    #[test]
    fn alerts_share_a_message_only_with_their_subscription_kind_and_severity() {
        let names = BTreeMap::from([(String::from("scope-1"), String::from("Example"))]);
        let all = [
            sent("z", "scope-1", "slow", AlertSeverity::Low),
            sent("a", "scope-1", "down", AlertSeverity::High),
            sent("b", "scope-2", "down", AlertSeverity::High),
            sent("c", "scope-1", "down", AlertSeverity::High),
            sent("d", "scope-1", "slow", AlertSeverity::High),
            sent("e", "scope-1", "down", AlertSeverity::Critical),
        ];
        let out = messages(&all, &names, 1000);
        assert_eq!(out.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>(), ["e", "a", "b", "d", "z"]);
        assert_eq!((out[1].1.title.as_str(), out[1].1.summary.as_str()), ("Resources down (2)", "Subscription: Example\n- a\n- c"));
        assert_eq!(out[1].1.resource_id, "Example");
        // An alert alone keeps its own words and its resource.
        assert_eq!((out[2].1.title.as_str(), out[2].1.resource_id.as_str()), ("Down: b", all[2].event.resource_id.as_str()));
        assert_eq!(chat_signals(&all, &names, "next").len(), 4, "the chat apps get no minor alert");
    }

    #[test]
    fn a_list_that_does_not_fit_counts_the_rest() {
        let all: Vec<Sent> = (0..500).map(|n| sent(&format!("vm-example-{n:03}"), "scope-1", "down", AlertSeverity::High)).collect();
        let signals = chat_signals(&all, &BTreeMap::new(), "next");
        assert_eq!(signals.len(), 1);
        let body = &signals[0].body;
        assert!(body.chars().count() <= MAX_CHAT_LIST_CHARS + 40);
        let listed = body.lines().filter(|line| line.starts_with("- vm-example")).count();
        assert!(body.ends_with(&format!("- and {} more in the Console", 500 - listed)), "{body}");
        assert_eq!(messages(&all, &BTreeMap::new(), MAX_WEBHOOK_LIST_CHARS)[0].1.summary.lines().count(), 501);
    }
}
