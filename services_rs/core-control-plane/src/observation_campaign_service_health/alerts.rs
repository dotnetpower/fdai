// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! One alert per Azure Service Health event, however many subscriptions it affects.
//!
//! The lifecycle records of all scopes say what is active. Each cycle compares them with the open
//! alerts, so a failed write is repaired by the next cycle. People get a message when an event begins
//! or when it reaches another subscription after somebody checked it, and not again while it lasts.

use super::impacted::{ImpactedRead, ImpactedResource, MAX_RESOURCES};
use super::*;
use crate::operational_alert_dispatcher::{dispatch_security_alert, reopen_security_alert};
use crate::standing_alerts::short_name;
use fdai_adapter_cloud::alert_mail::{HealthFacts, ResourceAnswer};
use fdai_domain_core::anti_hallucination::parse_rfc3339_epoch_secs;

/// Core reads every configured scope in each cycle, so a scope this far behind the newest one is no
/// longer configured. The Console uses the same limit.
const ABANDONED_SCOPE_SECS: i64 = 86_400;

/// What one scope recorded before and after this cycle.
#[derive(Clone, Debug, Default)]
pub(super) struct ScopeView {
    pub(super) previous: ServiceHealthState,
    pub(super) current: ServiceHealthState,
}

pub(super) struct Cycle<'a> {
    pub(super) scopes: &'a BTreeMap<String, ScopeView>,
    /// Scopes whose record cannot be read. Nothing about them is concluded.
    pub(super) unreadable: &'a BTreeSet<String>,
    pub(super) reads: &'a [ServiceHealthRead],
    pub(super) impacted: &'a ImpactedRead,
    pub(super) now: &'a str,
}

#[derive(Debug, Default)]
pub(super) struct Outcome {
    /// Events whose alert could not be stored. Their records go back, so the next cycle tries again.
    pub(super) failed: BTreeSet<String>,
    pub(super) failures: BTreeSet<String>,
    /// Alerts that people were told about in this cycle.
    pub(super) sent: Vec<OperationalAlertEvent>,
}

/// Stored with the alert, for the Console.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Affected {
    event_id: String,
    event_type: String,
    title: String,
    start: Option<String>,
    /// Scopes in which the event is active.
    subscriptions: Vec<String>,
    /// Scopes in which it was active and no longer is.
    ended_subscriptions: Vec<String>,
    services: Vec<String>,
    regions: Vec<String>,
    region_count: usize,
    /// `listed`, `none`, `restricted` or `unread`.
    resource_state: String,
    resource_count: usize,
    outside_count: usize,
    resources: Vec<ImpactedResource>,
}

struct OpenAlert {
    key: String,
    kind: String,
    resource_id: String,
    acknowledged: bool,
    detected_at: String,
    began_at: String,
    title: String,
    summary: String,
    affected: Option<Affected>,
}

impl OpenAlert {
    /// `service-health:<scope>:<digest>`
    fn scope(&self) -> &str {
        self.resource_id.split(':').nth(1).unwrap_or_default()
    }

    fn digest(&self) -> &str {
        self.resource_id.rsplit(':').next().unwrap_or_default()
    }
}

fn event_digest(tracking_id: &str) -> String {
    fdai_contracts::digest::sha256_hex_raw(tracking_id.as_bytes())[..12].to_string()
}

fn touched(state: &ServiceHealthState) -> Option<i64> {
    let gap = state.source_gap.as_ref().map(|gap| gap.last_seen_at.as_str());
    [state.last_complete_read_at.as_deref(), gap].into_iter().flatten().filter_map(parse_rfc3339_epoch_secs).max()
}

/// The scopes with an active record of each event, without scopes that are no longer configured.
fn active_events<'a>(
    states: impl Iterator<Item = (&'a String, &'a ServiceHealthState)>,
) -> BTreeMap<&'a str, BTreeMap<&'a str, &'a TrackedServiceHealthEvent>> {
    let states: Vec<_> = states.map(|(scope, state)| (scope, state, touched(state))).collect();
    let newest = states.iter().filter_map(|(_, _, at)| *at).max();
    let mut events: BTreeMap<&str, BTreeMap<&str, &TrackedServiceHealthEvent>> = BTreeMap::new();
    for (scope, state, at) in states {
        if matches!((newest, at), (Some(newest), Some(at)) if newest - at > ABANDONED_SCOPE_SECS) {
            continue;
        }
        for (id, record) in &state.events {
            if record.status == EventStatus::Active {
                events.entry(id).or_default().insert(scope, record);
            }
        }
    }
    events
}

async fn open_alerts(client: &mut PgWireClient) -> Result<Vec<OpenAlert>, String> {
    let sql = format!(
        "SELECT key, value::text FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' \
           AND value->>'source_table' = {} AND value->>'category' LIKE 'service\\_health\\_%' \
           AND COALESCE(value->>'state', 'open') IN ('open', 'acknowledged') ORDER BY key",
        pg_quote_literal(ALERT_SOURCE)
    );
    let answer = client
        .simple_query(&sql)
        .await
        .map_err(|e| format!("alert_read_failed:{}", pg_failure_code(&e)))?;
    Ok(answer
        .rows
        .iter()
        .filter_map(|row| {
            let key = row.first()?.clone()?;
            let record: Value = serde_json::from_str(row.get(1)?.as_deref()?).ok()?;
            let text = |name: &str| record[name].as_str().unwrap_or_default().to_string();
            Some(OpenAlert {
                key,
                kind: text("category"),
                resource_id: text("resource_ref"),
                acknowledged: record["state"] == "acknowledged",
                detected_at: text("detected_at"),
                began_at: text("first_detected_at"),
                title: text("vector"),
                summary: text("observation"),
                affected: serde_json::from_value(record["affected"].clone()).ok(),
            })
        })
        .collect())
}

/// The name of each subscription that the inventory knows, by scope.
pub(crate) async fn subscription_names(client: &mut PgWireClient) -> Result<BTreeMap<String, String>, String> {
    let sql = "SELECT id, properties->>'name' FROM ontology_resource \
               WHERE object_type = 'Resource' AND id LIKE 'scope-%' AND id NOT LIKE '%/%' \
                 AND lower(COALESCE(properties->>'type', '')) = 'subscription' LIMIT 1000";
    let answer = client
        .simple_query(sql)
        .await
        .map_err(|e| format!("subscription_names_read_failed:{}", pg_failure_code(&e)))?;
    Ok(answer
        .rows
        .into_iter()
        .filter_map(|row| {
            let mut cells = row.into_iter();
            let (id, name) = (cells.next()??, cells.next()??);
            (!name.trim().is_empty() && name != id).then(|| (id, bounded(&name, MAX_LABEL_CHARS)))
        })
        .collect())
}

fn union(lists: impl Iterator<Item = String>) -> Vec<String> {
    lists.collect::<BTreeSet<_>>().into_iter().collect()
}

/// The latest text of an event. A subscription in which it is still active knows it best.
fn latest_text<'a>(reads: &'a [ServiceHealthRead], id: &str) -> Option<&'a ObservedServiceHealthEvent> {
    let seen = reads.iter().filter(|read| read.gap.is_none()).flat_map(|read| &read.events);
    seen.filter(|event| event.tracking_id == id)
        .max_by_key(|event| (event.status == EventStatus::Active, event.last_update_time.as_deref()))
}

fn collect_affected(
    cycle: &Cycle<'_>,
    id: &str,
    text: &ObservedServiceHealthEvent,
    active: &BTreeSet<&str>,
    known: Option<&Affected>,
) -> Affected {
    let observed = || {
        cycle.reads.iter().filter(|read| read.gap.is_none()).flat_map(|read| &read.events)
            .filter(|event| event.tracking_id == id && event.status == EventStatus::Active)
    };
    let regions = union(observed().flat_map(|event| event.regions.iter().cloned()));
    let mut affected = Affected {
        event_id: id.to_string(),
        event_type: text.event_type.clone(),
        title: text.title.clone(),
        start: text.impact_start_time.clone(),
        subscriptions: active.iter().map(|scope| (*scope).to_string()).collect(),
        ended_subscriptions: union(
            known
                .into_iter()
                .flat_map(|known| known.subscriptions.iter().chain(&known.ended_subscriptions))
                .filter(|scope| !active.contains(scope.as_str()))
                .cloned(),
        ),
        services: union(observed().flat_map(|event| event.services.iter().cloned())),
        region_count: observed().map(|event| event.region_count).max().unwrap_or(0).max(regions.len()),
        regions: regions.into_iter().take(MAX_REGIONS).collect(),
        ..Affected::default()
    };
    if cycle.impacted.complete && cycle.impacted.asked.contains(id) {
        let mut items: Vec<ImpactedResource> = Vec::new();
        for scope in active {
            if let Some(list) = cycle.impacted.lists.get(&((*scope).to_string(), id.to_string())) {
                affected.resource_count += list.total;
                affected.outside_count += list.outside;
                items.extend(list.items.iter().cloned());
            }
        }
        items.sort();
        items.truncate(MAX_RESOURCES);
        affected.resources = items;
        affected.resource_state = answer(&affected).code().to_string();
    } else if let Some(known) = known {
        // An answer that did not come this time changes nothing that Azure said before.
        affected.resource_state.clone_from(&known.resource_state);
        affected.resource_count = known.resource_count;
        affected.outside_count = known.outside_count;
        affected.resources.clone_from(&known.resources);
    } else {
        affected.resource_state = ResourceAnswer::Unread.code().to_string();
    }
    affected
}

fn answer(affected: &Affected) -> ResourceAnswer {
    if affected.resource_count + affected.outside_count > 0 {
        ResourceAnswer::Listed
    } else if affected.resource_state == ResourceAnswer::Unread.code() {
        ResourceAnswer::Unread
    } else if affected.event_type.eq_ignore_ascii_case("SecurityAdvisory") {
        ResourceAnswer::MayNeedRole
    } else {
        ResourceAnswer::NoneNamed
    }
}

fn facts(affected: &Affected, names: &BTreeMap<String, String>, ids: &BTreeMap<String, &str>) -> HealthFacts {
    let name = |scope: &String| {
        names.get(scope).cloned().unwrap_or_else(|| {
            // Enough to find it in the Azure portal, without the whole ID.
            ids.get(scope).map_or_else(
                || String::from("unnamed subscription"),
                |id| format!("subscription {}", id.chars().take(8).collect::<String>()),
            )
        })
    };
    HealthFacts {
        event_type: affected.event_type.clone(),
        event_id: affected.event_id.clone(),
        title: affected.title.clone(),
        subscriptions: affected.subscriptions.iter().map(name).collect(),
        services: affected.services.clone(),
        regions: affected.regions.clone(),
        region_count: affected.region_count,
        resources: affected.resources.iter().map(|item| short_name(&item.resource_ref)).collect(),
        resource_count: affected.resource_count,
        outside_count: affected.outside_count,
        answer: answer(affected),
    }
}

/// Changes what the alert says. Only the first write of a day counts as a new sighting, so the alert
/// stays near the top of the list without a message.
async fn update(
    client: &mut PgWireClient,
    key: &str,
    event: &OperationalAlertEvent,
    affected: &Affected,
    is_sighting: bool,
) -> Result<(), String> {
    let mut change = json!({ "vector": event.title, "observation": event.summary, "affected": affected });
    if is_sighting {
        change["detected_at"] = json!(event.observed_at);
        change["evidence_digest"] = json!(event.evidence_digest);
    }
    let sql = format!(
        "UPDATE state_kv SET value = value || {}::jsonb{} WHERE key = {} \
           AND COALESCE(value->>'state', 'open') IN ('open', 'acknowledged')",
        pg_quote_literal(&change.to_string()),
        if is_sighting { ", updated_at = NOW()" } else { "" },
        pg_quote_literal(key),
    );
    client.simple_query(&sql).await.map(|_| ()).map_err(|e| format!("alert_write_failed:{}", pg_failure_code(&e)))
}

/// The alert that goes on for an event: the one that already names its subscriptions, then one that a
/// person checked, then the oldest. Before alerts were per event, each subscription had its own.
fn survivor<'a>(alerts: &[&'a OpenAlert]) -> Option<&'a OpenAlert> {
    alerts
        .iter()
        .min_by_key(|alert| (alert.affected.is_none(), !alert.acknowledged, &alert.began_at, &alert.key))
        .copied()
}

pub(super) async fn reconcile(client: &mut PgWireClient, cycle: &Cycle<'_>) -> Outcome {
    let mut out = Outcome::default();
    let before = active_events(cycle.scopes.iter().map(|(scope, view)| (scope, &view.previous)));
    let now = active_events(cycle.scopes.iter().map(|(scope, view)| (scope, &view.current)));
    let open = match open_alerts(client).await {
        Ok(open) => open,
        Err(reason) => {
            out.failures.insert(reason);
            out.failed = now.keys().map(|id| (*id).to_string()).collect();
            return out;
        }
    };
    let names = if now.is_empty() {
        BTreeMap::new()
    } else {
        subscription_names(client).await.unwrap_or_else(|reason| {
            out.failures.insert(reason);
            BTreeMap::new()
        })
    };
    let ids: BTreeMap<String, &str> =
        cycle.reads.iter().map(|read| (scope_for(&read.subscription_id), read.subscription_id.as_str())).collect();
    // Keys of alerts that stay as they are.
    let mut kept: BTreeSet<&str> = BTreeSet::new();
    // Digests of the events that an open alert may no longer stand for.
    let mut settled: BTreeSet<String> = ended_events(cycle, &now);
    for (&id, scopes) in &now {
        let digest = event_digest(id);
        let same_event: Vec<&OpenAlert> = open.iter().filter(|alert| alert.digest() == digest).collect();
        let Some(text) = latest_text(cycle.reads, id) else {
            // Nothing was read about it now. Absence never changes an alert.
            continue;
        };
        let (kind, severity) = service_health_alert_profile(&text.event_type);
        let of_kind: Vec<&OpenAlert> = same_event.iter().copied().filter(|alert| alert.kind == kind).collect();
        let existing = survivor(&of_kind);
        let active: BTreeSet<&str> = scopes.keys().copied().collect();
        let known = same_event.iter().find_map(|alert| alert.affected.as_ref());
        let affected = collect_affected(cycle, id, text, &active, known);
        let facts = facts(&affected, &names, &ids);
        let lead = scopes.iter().min_by_key(|(scope, record)| (&record.first_seen_at, **scope)).map(|(scope, _)| *scope);
        let resource_id = existing.map_or_else(|| node_id(lead.unwrap_or_default(), id), |alert| alert.resource_id.clone());
        let event = alert_event(&facts, kind, severity, &resource_id, cycle.now);
        let joined = existing.is_some_and(|alert| {
            alert.affected.as_ref().is_some_and(|was| {
                active.iter().any(|scope| {
                    !was.subscriptions.iter().chain(&was.ended_subscriptions).any(|known| known == scope)
                })
            })
        });
        let tells_people = match existing {
            Some(alert) => {
                joined && alert.acknowledged
                    && match reopen_security_alert(client, &event, "").await {
                        Ok(reopened) => reopened,
                        Err(code) => {
                            out.failures.insert(code.to_string());
                            // Without the update, the next cycle sees the new subscription again.
                            kept.insert(&alert.key);
                            continue;
                        }
                    }
            }
            // An event that was already active has no alert because somebody removed it.
            None => !before.contains_key(id) || !same_event.is_empty(),
        };
        if existing.is_none() && !tells_people {
            continue;
        }
        if tells_people {
            if let Err(code) = dispatch_security_alert(Some(&mut *client), event.clone(), "").await {
                out.failures.insert(code.to_string());
                out.failed.insert(id.to_string());
                kept.extend(same_event.iter().map(|alert| alert.key.as_str()));
                continue;
            }
            out.sent.push(event.clone());
        }
        let key = existing.map_or_else(
            || format!("runtime:operational-alert:{}", whole_alert_id(ALERT_SOURCE, kind, &resource_id)),
            |alert| alert.key.clone(),
        );
        let is_sighting = existing.is_some_and(|alert| alert.detected_at.get(..10) < cycle.now.get(..10));
        let is_changed = tells_people || existing.is_none_or(|alert| {
            alert.affected.as_ref() != Some(&affected) || alert.title != event.title || alert.summary != event.summary
        });
        if is_changed || is_sighting {
            if let Err(reason) = update(client, &key, &event, &affected, is_sighting).await {
                out.failures.insert(reason);
            }
        }
        kept.extend(existing.map(|alert| alert.key.as_str()));
        settled.insert(digest);
    }
    for alert in &open {
        let unknown = cycle.unreadable.contains(alert.scope())
            || alert.affected.iter().flat_map(|a| &a.subscriptions).any(|scope| cycle.unreadable.contains(scope));
        if unknown || kept.contains(alert.key.as_str()) || !settled.contains(alert.digest()) {
            continue;
        }
        if let Err(error) =
            resolve_persisted_operational_alert(client, ALERT_SOURCE, &alert.kind, &alert.resource_id).await
        {
            // The alert is still open, so the next cycle ends it.
            out.failures.insert(format!("alert_resolve_failed:{}", pg_failure_code(&error)));
        }
    }
    out
}

/// Events that are over in every subscription that is still watched. An event that a read does not
/// mention is not over.
fn ended_events(cycle: &Cycle<'_>, now: &BTreeMap<&str, BTreeMap<&str, &TrackedServiceHealthEvent>>) -> BTreeSet<String> {
    // Every event with a record that is not counted as active is over or belongs to a scope that is
    // no longer configured.
    let recorded = cycle.scopes.values().flat_map(|view| view.current.events.keys());
    // Before lifecycle tracking an event could have an alert and no record.
    let resolved = cycle.reads.iter().filter(|read| read.gap.is_none()).flat_map(|read| {
        read.events.iter().filter(|event| event.status == EventStatus::Resolved).map(|event| &event.tracking_id)
    });
    recorded.chain(resolved).filter(|id| !now.contains_key(id.as_str())).map(|id| event_digest(id)).collect()
}

fn alert_event(
    facts: &HealthFacts,
    alert_kind: &str,
    severity: AlertSeverity,
    resource_id: &str,
    now_iso: &str,
) -> OperationalAlertEvent {
    OperationalAlertEvent {
        source: String::from(ALERT_SOURCE),
        alert_kind: alert_kind.to_string(),
        severity,
        subscription_id: resource_id.split(':').nth(1).unwrap_or_default().to_string(),
        resource_id: resource_id.to_string(),
        title: facts.alert_title(),
        summary: facts.summary(),
        recommended_guard: (alert_kind == OUTAGE_ALERT_KIND)
            .then(|| String::from("azure_health_probe_and_availability_alert")),
        evidence_digest: format!("{}:{}", facts.event_id, now_iso.get(..10).unwrap_or(now_iso)),
        observed_at: now_iso.to_string(),
    }
}
