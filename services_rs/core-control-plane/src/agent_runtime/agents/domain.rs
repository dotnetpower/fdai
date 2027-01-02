// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The specialists: Njord for cost, Freyr for capacity, Loki for resilience. Odin arbitrates.

use super::*;
use fdai_agents::change::{self, DRILL_ALLOWED, DRILL_TAG, REHEARSAL_TAG};
use fdai_agents::safeguard::{DRILL_ACTION, UNDO_NOT_TESTED};
use fdai_agents::workload::{home, Workload};
use fdai_agents::{detect, judge, spec::topic};
use fdai_http_runtime::serde_json::json;

pub(super) fn numbers(event: &AgentEvent) -> Vec<f64> {
    event.payload["values"]
        .as_array()
        .map(|values| values.iter().filter_map(Value::as_f64).collect())
        .unwrap_or_default()
}

/// The part of the daily cost of a scope that a change must reach before anyone hears of it.
const MATERIAL_SHARE: f64 = 0.05;

pub(super) async fn njord(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    if event.topic != topic::EVENT {
        return unexpected(event);
    }
    if event.text("kind") != "sample.cost" {
        return Ok(());
    }
    let Some(found) = detect::unusual_latest(&numbers(event), 0.3) else {
        return Ok(());
    };
    let rising = found.score > 0.0;
    // A change of a few cents is no news, and neither is a charge that came back.
    let scope_amount = event.payload["scope_amount"].as_f64().unwrap_or(0.0);
    let earlier: Vec<f64> = numbers(event).into_iter().rev().skip(1).collect();
    let highest = earlier.iter().copied().fold(0.0, f64::max);
    let lowest = earlier.iter().copied().fold(f64::MAX, f64::min);
    // A service that someone removed days ago costs nothing every day, and that is no news either.
    let known = if rising { found.latest <= highest * 1.1 } else { found.latest >= lowest * 0.9 };
    if known || (found.latest - found.expected).abs() < scope_amount * MATERIAL_SHARE {
        return Ok(());
    }
    // Twice almost nothing is still almost nothing, so a small rise is kept as a record only.
    let policy = shared_setting(tx, fdai_agents::promotion::RUNTIME_POLICY_KEY).await?;
    let alert_min = fdai_agents::promotion::cost_alert_min(policy.as_ref(), event.text("currency"));
    let small = rising && found.latest - found.expected < alert_min as f64;
    let reason = format!(
        "{} cost {:.2} {}, usually {:.2}",
        event.text("service"), found.latest, event.text("currency"), found.expected
    );
    let payload = json!({
        "resource_ref": event.text("scope"),
        "scope": event.text("scope"),
        "service": event.text("service"),
        "currency": event.text("currency"),
        "day": event.text("day"),
        "direction": if rising { "increase" } else { "decrease" },
        "amount": found.latest,
        "expected_amount": found.expected,
        "score": found.score,
        // A lower bill is worth a record, not a discussion.
        "severity": match () {
            () if !rising || small => "low",
            () if found.latest > found.expected * 2.0 => "high",
            () => "medium",
        },
        "alert_min": alert_min,
        "below_alert_min": small,
        "reason": if small {
            format!("{reason}. Below the alert minimum of {alert_min} {} a day", event.text("currency"))
        } else {
            reason
        },
    });
    let key = format!("cost-anomaly:{}", event.idempotency_key);
    tx.publish(follow_up(event, topic::COST_ANOMALY, key, payload)).await.map(|_| ())
}

/// Metrics that report how full a resource is, in percent.
pub(super) fn is_capacity(concept: &str) -> bool {
    let concept = concept.to_ascii_lowercase();
    ["percent", "pct", "utilization"].iter().any(|word| concept.contains(word))
        && ["cpu", "memory", "disk", "storage", "dtu", "connection"]
            .iter()
            .any(|word| concept.contains(word))
}

const FULL_PERCENT: f64 = 90.0;
const IDLE_PERCENT: f64 = 5.0;

pub(super) async fn freyr(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    if event.topic == topic::COST_ANOMALY {
        // A cost peak makes an idle resource in the same scope worth a proposal.
        if event.text("direction") != "increase" || event.text("scope").is_empty() {
            return Ok(());
        }
        for (key, idle) in tx.states("idle:", 500).await? {
            let resource = text(&idle, "resource_ref").to_string();
            if !resource.starts_with(event.text("scope")) {
                continue;
            }
            let payload = json!({
                "resource_ref": resource, "resource_type": idle["resource_type"],
                "direction": "down", "severity": "low", "concept": idle["concept"],
                "reason": format!("{} stayed below {IDLE_PERCENT}% while cost rose", text(&idle, "concept")),
            });
            let key = format!("graduation:{key}:{}", event.idempotency_key);
            tx.publish(follow_up(event, topic::CAPACITY_GRADUATION, key, payload)).await?;
        }
        return Ok(());
    }
    if event.topic != topic::EVENT {
        return unexpected(event);
    }
    let wanted = event.text("kind") == "sample.metric" && !event.flag("late");
    if !wanted || !is_capacity(event.text("concept")) {
        return Ok(());
    }
    let values = numbers(event);
    let resource = event.text("resource_ref");
    let concept = event.text("concept");
    let idle_key = format!("idle:{resource}|{concept}");
    let is_idle = values.len() >= 48 && values.iter().all(|value| *value < IDLE_PERCENT);
    if is_idle {
        let idle = json!({"resource_ref": resource, "concept": concept,
            "resource_type": event.text("resource_type")});
        tx.set_state(&idle_key, &idle).await?;
    } else {
        tx.delete_state(&idle_key).await?;
    }
    let warned_key = format!("full:{resource}|{concept}");
    let Some(crossing) = detect::steps_until(&values, FULL_PERCENT, 72.0) else {
        return tx.delete_state(&warned_key).await;
    };
    // Warn once for each approach to the limit, and escalate once when it lasts three days.
    let warned = tx.state(&warned_key).await?;
    let since = warned.as_ref().and_then(|w| w["since_s"].as_i64()).unwrap_or(event.emitted_at_s);
    let payload = json!({
        "resource_ref": resource, "resource_type": event.text("resource_type"),
        "concept": concept, "limit_percent": FULL_PERCENT, "direction": "up",
        "hours_to_limit": crossing.steps, "trend_fit": crossing.fit,
        "severity": if crossing.steps <= 24.0 { "high" } else { "medium" },
        "reason": format!("{concept} reaches {FULL_PERCENT}% in {:.0} hours", crossing.steps),
    });
    if warned.is_none() {
        let key = format!("capacity:{resource}|{concept}|{}", event.text("hour"));
        tx.publish(follow_up(event, topic::CAPACITY_FORECAST, key, payload)).await?;
        tx.set_state(&warned_key, &json!({"since_s": since})).await?;
    } else if tx.now_s - since > 3 * 86_400 {
        let key = format!("graduation:{resource}|{concept}|{since}");
        tx.publish(follow_up(event, topic::CAPACITY_GRADUATION, key, payload)).await?;
    }
    Ok(())
}

pub(super) async fn loki(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    let (field, resource) = match event.topic.as_str() {
        topic::EVENT if event.text("kind") == "signal.symptom" => ("incidents", event.text("resource_ref")),
        topic::EVENT => return Ok(()),
        topic::ACTION_RUN => match event.text("state") {
            "held" | "awaiting_approval" => return want_rehearsal(tx, event).await,
            // Nothing changed, for example because a safeguard or a role was missing.
            "failed" if event.text("execution_id").is_empty() => return ask_sooner(tx, event).await,
            "succeeded" if event.number("anomalies_in_drill").unwrap_or(0.0) > 0.0 => {
                ("failed", event.text("resource_ref"))
            }
            "succeeded" => ("succeeded", event.text("resource_ref")),
            "failed" | "rolled_back" | "rollback_failed" => ("failed", event.text("resource_ref")),
            _ => return Ok(()),
        },
        _ => return unexpected(event),
    };
    if resource.is_empty() {
        return Ok(());
    }
    let key = format!("resilience:{resource}");
    let mut record = tx.state(&key).await?.unwrap_or_else(|| json!({}));
    let count = |record: &Value, name: &str| {
        u32::try_from(record[name].as_u64().unwrap_or(0)).unwrap_or(u32::MAX)
    };
    record[field] = json!(count(&record, field) + 1);
    let score = detect::resilience_score(
        count(&record, "succeeded"),
        count(&record, "failed"),
        count(&record, "incidents"),
    );
    let Some(score) = score else {
        return tx.set_state(&key, &record).await;
    };
    let previous = record["score"].as_u64();
    record["score"] = json!(score);
    let weak = score < 50;
    // A drill that no executor can run on this resource would only leave a question without an effect.
    let propose = weak && can_drill(resource) && record["experiment_proposed"].as_bool() != Some(true);
    if propose {
        record["experiment_proposed"] = json!(true);
    } else if !weak {
        record["experiment_proposed"] = json!(false);
    }
    tx.set_state(&key, &record).await?;
    if previous.is_some_and(|previous| previous.abs_diff(u64::from(score)) < 10) && !propose {
        return Ok(());
    }
    let mut payload = json!({
        "resource_ref": resource, "resource_type": event.text("resource_type"), "score": score,
        "severity": "medium", "reason": format!("Resilience score {score} of 100"),
    });
    let id = format!("resilience:{resource}:{}", event.seq);
    tx.publish(follow_up(event, topic::RESILIENCE_SCORE, id, payload.clone())).await?;
    if propose {
        payload["state"] = json!("proposed");
        payload["allowed_by_owner"] = json!(drill_targets(tx).await?.contains(&resource.to_string()));
        payload["hypothesis"] = json!("The resource recovers without help when one dependency fails.");
        let id = format!("experiment:{resource}:{}", event.seq);
        tx.publish(follow_up(event, topic::CHAOS_EXPERIMENT, id, payload)).await?;
    }
    Ok(())
}

const DRILL_EVERY_S: i64 = 7 * 24 * 3600;
const REHEARSAL_EVERY_S: i64 = 30 * 24 * 3600;
const TRY_AGAIN_S: i64 = 3600;
const SCALE_OUT: &str = "ops.scale-out";
/// A change that waits longer than this has ended.
const WANTED_FOR_S: i64 = 30 * 24 * 3600;

/// Whether an executor can run a drill on this resource.
fn can_drill(resource: &str) -> bool {
    matches!(change::plan(DRILL_ACTION, resource, &json!({})), Ok(Some(_)))
}

/// The resources whose owner allows drills with a tag.
async fn drill_targets(tx: &mut AgentTx<'_>) -> Result<Vec<String>, String> {
    let rows = tx
        .sql(&format!(
            "SELECT id FROM ontology_resource WHERE object_type = 'Resource' \
               AND properties->'properties'->'tags'->>'{DRILL_TAG}' = '{DRILL_ALLOWED}' \
             ORDER BY id LIMIT 500"
        ))
        .await?;
    Ok(rows.iter().map(|row| cell(row, 0).to_string()).collect())
}

/// Whether the work named `key` is due. The first period starts when the agent first runs.
pub(super) async fn is_due(tx: &mut AgentTx<'_>, key: &str, every_s: i64) -> Result<bool, String> {
    let last = tx.state(key).await?.and_then(|value| value["at_s"].as_i64());
    if last.is_some_and(|at| at + every_s > tx.now_s) {
        return Ok(false);
    }
    tx.set_state(key, &json!({"at_s": tx.now_s})).await?;
    Ok(last.is_some())
}

/// A test of an undo that could not start says nothing about the undo. As soon as the role is there, people
/// expect the next try, and until then the dry run fails before anybody is asked.
async fn ask_sooner(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    let kind = text(&event.payload["undo"], "kind");
    if event.payload["drill"] != true || kind.is_empty() {
        return Ok(());
    }
    let key = format!("wanted:{kind}");
    let Some(mut record) = tx.state(&key).await? else {
        return Ok(());
    };
    record["proposed_s"] = json!(tx.now_s - DRILL_EVERY_S + TRY_AGAIN_S);
    tx.set_state(&key, &record).await
}

/// Remembers which kind of undo a waiting change needs, until a run shows that it was tested.
async fn want_rehearsal(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    let undo = &event.payload["undo"];
    let kind = text(undo, "kind");
    if kind.is_empty() {
        return Ok(());
    }
    let key = format!("wanted:{kind}");
    if undo["tested_at_s"].is_i64() {
        return tx.delete_state(&key).await;
    }
    if event.text("state") != "held" || event.text("hold_reason") != UNDO_NOT_TESTED {
        return Ok(());
    }
    let known = tx.state(&key).await?.unwrap_or(Value::Null);
    let wanted = json!({
        "action_type": event.payload["action_type"], "parameters": event.payload["parameters"],
        "resource_ref": event.payload["resource_ref"], "wanted_s": tx.now_s, "proposed_s": known["proposed_s"],
    });
    tx.set_state(&key, &wanted).await
}

/// Proposes to test the undo that a change waits for, on a resource whose owner allows drills and
/// where the same kind of change really changes something. A person approves the test.
async fn propose_wanted(tx: &mut AgentTx<'_>) -> Result<(), String> {
    let wanted = tx.states("wanted:", 50).await?;
    if wanted.is_empty() {
        return Ok(());
    }
    let allowed = drill_targets(tx).await?;
    for (key, mut record) in wanted {
        let kind = key.trim_start_matches("wanted:").to_string();
        if record["wanted_s"].as_i64().unwrap_or(0) + WANTED_FOR_S < tx.now_s {
            tx.delete_state(&key).await?;
            continue;
        }
        if record["proposed_s"].as_i64().unwrap_or(0) + DRILL_EVERY_S > tx.now_s {
            continue;
        }
        let action = text(&record, "action_type").to_string();
        let parameters = if kind == "tag" {
            json!({"tag_name": REHEARSAL_TAG, "tag_value": format!("day-{}", tx.now_s / 86_400)})
        } else {
            record["parameters"].clone()
        };
        // The inventory does not list the apps in a cluster. The app that waits is tested itself, when
        // the owner of its cluster allows drills there.
        let app = Some(text(&record, "resource_ref").to_string()).filter(|id| Workload::of(id).is_some());
        let app = app.filter(|id| allowed.iter().any(|cluster| cluster == home(id)));
        for resource in allowed.iter().chain(&app) {
            let planned = change::plan(&action, resource, &parameters);
            let Some(change) = planned.ok().flatten() else {
                continue;
            };
            if change.undo_kind(resource).as_deref() != Some(kind.as_str()) {
                continue;
            }
            let now = super::cost::seen(tx, resource).await?.and_then(|row| change.observed(&row));
            if !now.is_some_and(|now| change.outlook(&now) == Ok(true)) {
                continue;
            }
            let payload = json!({
                "kind": "undo_rehearsal", "resource_ref": resource, "severity": "low",
                "state": "proposed", "trigger": "undo_not_tested", "allowed_by_owner": true,
                "action_type": action, "parameters": parameters,
                "reason": format!("Another change waits until somebody has seen this undo work: {}",
                    change.subject()),
            });
            let id = format!("rehearsal:{kind}:{}", tx.now_s);
            let event = NewEvent::new(topic::CHAOS_EXPERIMENT, id.clone(), id, payload);
            tx.publish(event.ordered_by(resource)).await?;
            record["proposed_s"] = json!(tx.now_s);
            tx.set_state(&key, &record).await?;
            break;
        }
    }
    Ok(())
}

/// Proposes a weekly drill and a monthly rehearsal of the undo step. A person approves each one.
pub(super) async fn loki_tick(tx: &mut AgentTx<'_>) -> Result<(), String> {
    if is_due(tx, "drill", DRILL_EVERY_S).await? {
        propose_drill(tx).await?;
    }
    if is_due(tx, "rehearsal", REHEARSAL_EVERY_S).await? {
        propose_rehearsal(tx).await?;
    }
    propose_wanted(tx).await
}

async fn propose_drill(tx: &mut AgentTx<'_>) -> Result<(), String> {
    let allowed = drill_targets(tx).await?;
    let mut records: Vec<(String, Value)> = tx
        .states("resilience:", 1000)
        .await?
        .into_iter()
        .map(|(key, record)| (key.trim_start_matches("resilience:").to_string(), record))
        .filter(|(_, record)| record["experiment_proposed"] != true)
        .collect();
    if !allowed.is_empty() {
        // A drill that can really run is worth more than one on paper.
        records.retain(|(resource, _)| allowed.contains(resource));
        for resource in &allowed {
            if !records.iter().any(|(known, _)| known == resource) {
                records.push((resource.clone(), json!({})));
            }
        }
    }
    records.retain(|(resource, _)| can_drill(resource));
    let weakest = records.iter().min_by_key(|(_, record)| record["score"].as_u64().unwrap_or(100));
    let Some((resource, record)) = weakest else {
        return Ok(());
    };
    let payload = json!({
        "resource_ref": resource, "score": record["score"], "severity": "low",
        "state": "proposed", "trigger": "weekly_drill",
        "allowed_by_owner": allowed.contains(resource),
        "hypothesis": "The resource recovers without help when one dependency fails.",
        "reason": "Weekly drill for the resource with the lowest resilience score",
    });
    let id = format!("drill:{}", tx.now_s / DRILL_EVERY_S);
    let event = NewEvent::new(topic::CHAOS_EXPERIMENT, id.clone(), id, payload);
    tx.publish(event.ordered_by(resource)).await.map(|_| ())
}

/// Makes a small change and undoes it, to prove that a real change can be undone. Each round takes
/// the next resource, and after all of them the next kind of change that fits the resource.
async fn propose_rehearsal(tx: &mut AgentTx<'_>) -> Result<(), String> {
    let round = tx.now_s / REHEARSAL_EVERY_S;
    let allowed = drill_targets(tx).await?;
    let Some(resource) = usize::try_from(round).ok().and_then(|n| allowed.get(n % allowed.len().max(1)))
    else {
        return Ok(());
    };
    let scales = matches!(change::plan(SCALE_OUT, resource, &Value::Null), Ok(Some(_)));
    let cycle = round / i64::try_from(allowed.len()).unwrap_or(1).max(1);
    let (action, parameters, what) = if scales && cycle % 2 == 1 {
        (SCALE_OUT, Value::Null, "adds one instance")
    } else {
        let tag = json!({"tag_name": REHEARSAL_TAG, "tag_value": format!("round-{round}")});
        ("remediate.tag-add", tag, "adds one tag")
    };
    let payload = json!({
        "kind": "undo_rehearsal", "resource_ref": resource, "severity": "low",
        "state": "proposed", "trigger": "monthly_undo_rehearsal", "allowed_by_owner": true,
        "action_type": action, "parameters": parameters,
        "reason": format!("Monthly proof that a change can be undone. It {what} and removes it again"),
    });
    let id = format!("rehearsal:{round}");
    let event = NewEvent::new(topic::CHAOS_EXPERIMENT, id.clone(), id, payload);
    tx.publish(event.ordered_by(resource)).await.map(|_| ())
}

pub(super) async fn odin(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    match event.topic.as_str() {
        topic::ARBITRATION_REQUEST => {
            let side = |name: &str| {
                let proposal = &event.payload[name];
                (text(proposal, "goal"), judge::severity_rank(text(proposal, "severity")))
            };
            let result = judge::arbitrate(side("first"), side("second"));
            let winner = result.winner.map(|index| if index == 0 { "first" } else { "second" });
            let payload = json!({
                "request_id": event.text("request_id"),
                "resource_ref": event.text("resource_ref"),
                "winner": winner,
                "decision": if winner.is_some() { "decided" } else { "needs_a_person" },
                "reason": result.reason,
                "first": event.payload["first"],
                "second": event.payload["second"],
                "first_key": event.payload["first_key"],
            });
            let key = format!("arbitration:{}", event.text("request_id"));
            tx.publish(follow_up(event, topic::ARBITRATION_DECISION, key, payload)).await.map(|_| ())
        }
        topic::VERDICT | topic::AGENT_HEALTH => {
            // For the weekly review: which agents are down.
            let mut portfolio = tx.state("portfolio").await?.unwrap_or_else(|| json!({}));
            if event.topic == topic::AGENT_HEALTH {
                portfolio["agents"][event.text("agent")] = json!(event.text("state"));
                tx.set_state("portfolio", &portfolio).await?;
            }
            Ok(())
        }
        _ => unexpected(event),
    }
}
