//! Heimdall watches resources and agents, and checks whether a change had its effect.

use super::domain::{is_capacity, numbers};
use super::*;
use fdai_agents::change::{self, Change};
use fdai_agents::{detect, spec::topic};
use fdai_contracts::digest::sha256_prefixed_hex;
use fdai_http_runtime::pg_adapter::effect_observation_pg::{
    build_insert_independent_effect_observation_sql, IndependentEffectObservationRecord,
    IndependentEffectOutcome,
};
use fdai_http_runtime::serde_json::json;

const HOUR_S: i64 = 3600;
pub(super) const DRILL_ACTION: &str = "tool.run-chaos-experiment";
/// How long an executed change has to show its effect.
const EFFECT_DEADLINE_S: i64 = 45 * 60;
/// A drill lasts at least this long, so that problems have time to show up.
const DRILL_S: i64 = 10 * 60;
/// A change that can disturb a running resource is watched at least this long.
const WATCH_S: i64 = 10 * 60;
const CHANGES_THAT_MEAN_DRIFT: i64 = 10;
const SECURITY_EVENTS_THAT_MEAN_ATTACK: i64 = 3;
const REPEATED_SECURITY_EVENTS: &str = "repeated_security_events";

/// Counts events with the same key within one hour. Returns the count.
async fn count_in_hour(tx: &mut AgentTx<'_>, key: &str) -> Result<i64, String> {
    let now = tx.now_s;
    let known = tx.state(key).await?.filter(|w| w["since_s"].as_i64().unwrap_or(0) + HOUR_S > now);
    let count = known.as_ref().and_then(|w| w["count"].as_i64()).unwrap_or(0) + 1;
    let since = known.as_ref().and_then(|w| w["since_s"].as_i64()).unwrap_or(now);
    tx.set_state(key, &json!({"count": count, "since_s": since})).await?;
    Ok(count)
}

pub(super) async fn on_event(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    let resource = event.text("resource_ref");
    match event.topic.as_str() {
        topic::EVENT => match event.text("kind") {
            "sample.metric" => on_sample(tx, event).await,
            "signal.symptom" => {
                let symptom = event.text("symptom");
                // One anomaly for each symptom and hour. More of the same is not news.
                if count_in_hour(tx, &format!("symptom:{resource}|{symptom}")).await? > 1 {
                    return Ok(());
                }
                anomaly(tx, event, symptom, "high", format!("{symptom} on {resource}")).await
            }
            _ => Ok(()),
        },
        topic::CHANGE => {
            if resource == "*" || resource.is_empty() {
                return Ok(());
            }
            let count = count_in_hour(tx, &format!("changes:{resource}")).await?;
            if count != CHANGES_THAT_MEAN_DRIFT {
                return Ok(());
            }
            let payload = json!({
                "resource_ref": resource, "resource_type": event.text("resource_type"),
                "severity": "medium", "changes_in_hour": count,
                "reason": format!("{count} configuration changes within one hour"),
            });
            let key = format!("drift:{}", event.idempotency_key);
            tx.publish(follow_up(event, topic::DRIFT, key, payload)).await.map(|_| ())
        }
        topic::SECURITY_EVENT => {
            // The same person on many resources is one story, so count the person when known.
            let who = event.text("initiator");
            let subject = if who.is_empty() { resource } else { who };
            let count = count_in_hour(tx, &format!("security:{subject}")).await?;
            if count != SECURITY_EVENTS_THAT_MEAN_ATTACK {
                return Ok(());
            }
            let reason = format!("{count} security events within one hour for {subject}");
            anomaly(tx, event, REPEATED_SECURITY_EVENTS, "critical", reason).await
        }
        topic::ACTION_RUN => on_run(tx, event).await,
        topic::RULE_GENERATION_BUILD_RESULT => validate_build(tx, event).await,
        _ => unexpected(event),
    }
}

async fn anomaly(
    tx: &mut AgentTx<'_>,
    event: &AgentEvent,
    symptom: &str,
    severity: &str,
    reason: String,
) -> Result<(), String> {
    let resource = event.text("resource_ref");
    let drill_key = format!("experiment:{resource}");
    let drill = tx.state(&drill_key).await?;
    let experiment =
        drill.as_ref().is_some_and(|value| value["until_s"].as_i64().unwrap_or(0) > tx.now_s);
    if let Some(mut drill) = drill.filter(|_| experiment) {
        drill["anomalies"] = json!(drill["anomalies"].as_i64().unwrap_or(0) + 1);
        tx.set_state(&drill_key, &drill).await?;
    }
    let payload = json!({
        "resource_ref": resource, "resource_type": event.text("resource_type"),
        "symptom": symptom, "severity": if experiment { "low" } else { severity },
        "during_experiment": experiment, "reason": reason, "initiator": event.text("initiator"),
    });
    let key = format!("anomaly:{symptom}:{}", event.idempotency_key);
    tx.publish(follow_up(event, topic::ANOMALY, key, payload)).await.map(|_| ())
}

async fn on_sample(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    let (resource, concept) = (event.text("resource_ref"), event.text("concept"));
    let values = numbers(event);
    let Some(latest) = values.last().copied() else {
        return Ok(());
    };
    // An hour that arrived late shows a problem, but says nothing about the time after now.
    let late = event.flag("late");
    let forecast_key = format!("forecast:{resource}|{concept}");
    let open = tx.state(&forecast_key).await?.filter(|_| !late);
    if let Some(forecast) = &open {
        // Settle the earlier forecast when its hour has come or its limit was reached.
        let limit = forecast["limit"].as_f64().unwrap_or(f64::MAX);
        let reached = latest >= limit;
        if reached || event.emitted_at_s >= forecast["due_s"].as_i64().unwrap_or(0) {
            let payload = json!({
                "resource_ref": resource, "concept": concept, "limit": limit, "value": latest,
                "outcome": if reached { "correct" } else { "wrong" },
            });
            let key = format!("forecast-outcome:{}", event.idempotency_key);
            tx.publish(follow_up(event, topic::FORECAST_OUTCOME, key, payload)).await?;
            tx.delete_state(&forecast_key).await?;
        }
    }
    let bad_key = format!("bad:{resource}|{concept}");
    let bad = tx.state(&bad_key).await?;
    if let Some(found) = detect::unusually_bad(concept, &values) {
        let reason =
            format!("{concept} is {:.1}, usually {:.1}", found.latest, found.expected);
        // A problem that lasts is reported once a day, not every hour.
        let reported = bad.as_ref().and_then(|value| value["at_s"].as_i64()).unwrap_or(0);
        if reported + 24 * HOUR_S <= tx.now_s {
            tx.set_state(&bad_key, &json!({"at_s": tx.now_s})).await?;
            anomaly(tx, event, concept, "medium", reason).await?;
        }
        return Ok(());
    }
    if late {
        return Ok(());
    }
    if bad.is_some() {
        tx.delete_state(&bad_key).await?;
    }
    // Freyr forecasts capacity. Heimdall looks for errors and latency that keep growing.
    let grows = detect::worse_when(concept) == detect::Worse::Up;
    if open.is_some() || !grows || is_capacity(concept) {
        return Ok(());
    }
    let limit = 2.0 * values.iter().sum::<f64>() / values.len() as f64;
    if let Some(crossing) = detect::steps_until(&values, limit, 24.0).filter(|c| c.steps > 0.0) {
        let due = event.emitted_at_s + (crossing.steps.ceil() as i64 + 2) * HOUR_S;
        tx.set_state(&forecast_key, &json!({"limit": limit, "due_s": due})).await?;
        let payload = json!({
            "resource_ref": resource, "resource_type": event.text("resource_type"),
            "concept": concept, "limit": limit, "hours_to_limit": crossing.steps,
            "severity": "medium",
            "reason": format!("{concept} doubles in about {:.0} hours", crossing.steps),
        });
        let key = format!("forecast:{}", event.idempotency_key);
        tx.publish(follow_up(event, topic::FORECAST, key, payload)).await?;
    }
    Ok(())
}

async fn on_run(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    let resource = event.text("resource_ref");
    let pair = format!("fixed:{resource}|{}", event.text("rule_id"));
    match event.text("state") {
        "executed" => {
            if event.text("action_type") == DRILL_ACTION {
                let until = json!({"until_s": tx.now_s + HOUR_S});
                tx.set_state(&format!("experiment:{resource}"), &until).await?;
            }
            let mut watch = event.payload.clone();
            watch["executed_s"] = json!(tx.now_s);
            watch["deadline_s"] = json!(tx.now_s + EFFECT_DEADLINE_S);
            watch["correlation_id"] = json!(event.correlation_id);
            tx.set_state(&format!("effect:{}", event.text("run_id")), &watch).await
        }
        "succeeded" => tx.set_state(&pair, &json!({"at_s": tx.now_s})).await,
        // The same problem right after a verified fix means that one of the two is wrong.
        "planned" => {
            let fixed = tx.state(&pair).await?;
            let recent = fixed
                .is_some_and(|value| value["at_s"].as_i64().unwrap_or(0) + 24 * HOUR_S > tx.now_s);
            if !recent {
                return Ok(());
            }
            tx.delete_state(&pair).await?;
            let payload = json!({
                "resource_ref": resource, "rule_id": event.text("rule_id"),
                "action_type": event.text("action_type"), "severity": "high",
                "reason": "the_problem_returned_after_a_verified_fix",
            });
            let key = format!("conflict:{}", event.text("run_id"));
            tx.publish(follow_up(event, topic::EVIDENCE_CONFLICT, key, payload)).await.map(|_| ())
        }
        _ => Ok(()),
    }
}

/// Checks that the cases behind a drafted rule exist in the event log.
async fn validate_build(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    let refs: Vec<String> = event.payload["evidence"]
        .as_array()
        .map(|refs| refs.iter().filter_map(Value::as_str).map(pg_quote_literal).collect())
        .unwrap_or_default();
    let found = if refs.is_empty() {
        0
    } else {
        let rows = tx
            // fdai-ignore: fdai-ql/rust-sql-unquoted-value reason=pg_quote_literal quotes each reference where the list is made
            .sql(&format!(
                "SELECT count(DISTINCT correlation_id) FROM agent_event \
                 WHERE correlation_id IN ({})",
                refs.join(", ")
            ))
            .await?;
        rows.first().and_then(|row| cell(row, 0).parse().ok()).unwrap_or(0)
    };
    let payload = json!({
        "candidate_id": event.text("candidate_id"), "rule_id": event.text("rule_id"),
        "evidence_expected": refs.len(), "evidence_found": found,
        "valid": !refs.is_empty() && found == refs.len(),
        "draft": event.payload["draft"],
    });
    let key = format!("validation:{}", event.text("candidate_id"));
    tx.publish(follow_up(event, topic::RETRIEVAL_VALIDATION, key, payload)).await.map(|_| ())
}

pub(super) async fn on_tick(tx: &mut AgentTx<'_>) -> Result<(), String> {
    check_detection(tx).await?;
    super::readiness::check_resources(tx).await?;
    check_effects(tx).await?;
    super::readiness::measure_agents(tx).await?;
    check_agents(tx).await
}

/// Reports when the resource check starts or stops working. Without it, no effect can be seen.
async fn check_detection(tx: &mut AgentTx<'_>) -> Result<(), String> {
    let observed = shared_setting(tx, crate::azure_inventory_observer::OBSERVER_STATUS_KV_KEY).await?;
    let age_s = observed
        .as_ref()
        .and_then(|value| value["synced_epoch_ms"].as_i64())
        .map(|at| tx.now_s - at / 1000);
    let interval = observed
        .iter()
        .flat_map(|value| [&value["fast_interval_secs"], &value["interval_secs"]])
        .filter_map(Value::as_i64)
        .filter(|seconds| *seconds > 0)
        .min()
        .unwrap_or(0);
    let (state, reason) = match age_s {
        None => ("unknown", String::from("The resource check has not run yet")),
        Some(age) if age > (3 * interval).max(900) => {
            ("stale", format!("The last resource check was {} minutes ago", age / 60))
        }
        Some(_) => ("ready", String::new()),
    };
    let known = tx.state("detection").await?;
    let before = known.as_ref().map_or("", |value| text(value, "state")).to_string();
    if before == state {
        return Ok(());
    }
    let change = known.as_ref().and_then(|value| value["change"].as_i64()).unwrap_or(0) + 1;
    tx.set_state("detection", &json!({"state": state, "change": change})).await?;
    let payload = json!({
        "kind": "detection_readiness", "state": state, "previous_state": before,
        "severity": if state == "ready" { "low" } else { "high" }, "reason": reason,
    });
    let key = format!("detection:{change}");
    tx.publish(NewEvent::new(topic::DRIFT, "detection", key, payload)).await.map(|_| ())
}

/// Whether an independent observation shows the change, or `None` when nothing watches it.
///
/// The rule that found the problem decides. Without one, the inventory must show the new value.
async fn effect_is_visible(tx: &mut AgentTx<'_>, run: &Value) -> Result<Option<bool>, String> {
    let finding = text(run, "finding_id");
    let resource = text(run, "resource_ref");
    let planned = change::plan(text(run, "action_type"), resource, &run["parameters"]);
    if !finding.is_empty() {
        let sql = "SELECT state, COALESCE(details->>'resolved_reason', '') FROM ontology_finding \
                   WHERE id::text = ";
        let rows = tx.sql(&format!("{sql}{}", pg_quote_literal(finding))).await?;
        let Some(row) = rows.first() else {
            return Ok(None);
        };
        let resolved = cell(row, 0) == "resolved";
        // Nobody checks a rule that is turned off, so only the new value itself can prove the change.
        if resolved && cell(row, 1) == crate::pantheon_control_loop::RULE_TURNED_OFF {
            return value_is_visible(tx, run, planned).await;
        }
        if let (false, Ok(Some(change))) = (resolved, planned) {
            // The finding stays open when the setting could not be read, so it proves nothing.
            let row = super::cost::inventory_row(tx, resource).await?;
            if row.is_some_and(|(row, _)| !change.is_in(&row)) {
                return Ok(None);
            }
        }
        return Ok(Some(resolved));
    }
    value_is_visible(tx, run, planned).await
}

/// Whether the inventory shows the value that the executor wrote.
async fn value_is_visible(
    tx: &mut AgentTx<'_>,
    run: &Value,
    planned: Result<Option<Change>, &'static str>,
) -> Result<Option<bool>, String> {
    let resource = text(run, "resource_ref");
    let (Ok(Some(change)), false) = (planned, run["value_after"].is_null()) else {
        return Ok(None);
    };
    let Some((row, _)) = super::cost::inventory_row(tx, resource).await? else {
        return Ok(None);
    };
    Ok(change.observed(&row).map(|value| Change::shows(&value, &run["value_after"])))
}

/// The first serious anomaly on the resource after its change, if there is one. A security event is
/// no health problem, and undoing the change would not help against it.
async fn got_worse(tx: &mut AgentTx<'_>, run: &Value) -> Result<Option<String>, String> {
    let rows = tx
        .sql(&format!(
            "SELECT payload->>'reason' FROM agent_event WHERE topic = '{}' \
               AND payload->>'resource_ref' = {} AND payload->>'severity' IN ('high', 'critical') \
               AND payload->>'symptom' <> '{REPEATED_SECURITY_EVENTS}' \
               AND emitted_at >= to_timestamp({}) ORDER BY seq LIMIT 1",
            topic::ANOMALY,
            pg_quote_literal(text(run, "resource_ref")),
            run["executed_s"].as_i64().unwrap_or(tx.now_s),
        ))
        .await?;
    Ok(rows.first().map(|row| cell(row, 0).to_string()))
}

/// Compares every executed change with a later, independent observation.
async fn check_effects(tx: &mut AgentTx<'_>) -> Result<(), String> {
    let sees = tx.state("detection").await?.is_some_and(|value| value["state"] == "ready");
    for (key, run) in tx.states("effect:", 200).await? {
        let late = run["deadline_s"].as_i64().unwrap_or(0) <= tx.now_s;
        let mut anomalies = Value::Null;
        if text(&run, "action_type") == DRILL_ACTION {
            if run["executed_s"].as_i64().unwrap_or(0) + DRILL_S > tx.now_s {
                continue;
            }
            let drill = tx.state(&format!("experiment:{}", text(&run, "resource_ref"))).await?;
            anomalies = json!(drill.map_or(0, |drill| drill["anomalies"].as_i64().unwrap_or(0)));
        }
        let planned =
            change::plan(text(&run, "action_type"), text(&run, "resource_ref"), &run["parameters"]);
        let mut reason = Value::Null;
        // A tag cannot disturb a resource. A drill disturbs it on purpose.
        let harmless = matches!(planned, Ok(Some(Change::Tag { .. })));
        if !harmless && anomalies.is_null() {
            if let Some(worse) = got_worse(tx, &run).await? {
                reason = json!(worse);
            } else if !matches!(planned, Ok(Some(Change::Task { .. })))
                && run["executed_s"].as_i64().unwrap_or(0) + WATCH_S > tx.now_s {
                continue;
            }
        }
        // The inventory never shows what a program did, so waiting for it proves nothing.
        let late = late || matches!(planned, Ok(Some(change)) if !change.leaves_a_trace());
        let outcome = match (effect_is_visible(tx, &run).await?, late) {
            _ if !reason.is_null() => "got_worse",
            (Some(true), _) => "verified",
            // An old inventory proves nothing, so a good change is not undone because of it.
            (Some(false), true) if sees => "not_observed",
            (_, true) => "not_measurable",
            _ => continue,
        };
        let id = text(&run, "run_id");
        let payload = json!({
            "run_id": id, "execution_id": run["execution_id"], "outcome": outcome,
            "resource_ref": run["resource_ref"], "action_type": run["action_type"],
            "rule_id": run["rule_id"], "observer": "inventory_policy_check", "mode": run["mode"],
            "anomalies_in_drill": anomalies, "reason": reason,
        });
        let event = NewEvent::new(
            topic::RECOVERY_EFFECT_OBSERVATION,
            text(&run, "correlation_id"),
            format!("effect:{id}"),
            payload,
        );
        record_observation(tx, id, outcome, &event.payload).await?;
        tx.publish(event.ordered_by(text(&run, "resource_ref"))).await?;
        tx.delete_state(&key).await?;
    }
    Ok(())
}

/// Keeps the observation where the learning workers and the console read independent evidence.
async fn record_observation(
    tx: &mut AgentTx<'_>,
    run_id: &str,
    outcome: &str,
    receipt: &Value,
) -> Result<(), String> {
    let hash = |part: &str| sha256_prefixed_hex(format!("{part}|{run_id}|{receipt}").as_bytes());
    let record = IndependentEffectObservationRecord {
        evidence_identity_digest: sha256_prefixed_hex(format!("agent-effect|{run_id}").as_bytes()),
        sequence: 1,
        observation_id: run_id.to_string(),
        receipt_digest: hash("receipt"),
        prior_receipt_digest: None,
        safeguard_bundle_digest: hash("safeguards"),
        outcome: match outcome {
            "verified" => IndependentEffectOutcome::Verified,
            "not_observed" | "got_worse" => IndependentEffectOutcome::Failed,
            _ => IndependentEffectOutcome::Unavailable,
        },
        observer_instance_id: String::from("heimdall-inventory-observer"),
        executor_instance_id: String::from(super::thor::EXECUTOR_ID),
        source_instance_id: String::from("azure-resource-graph"),
        receipt_json: receipt.to_string(),
    };
    let sql = build_insert_independent_effect_observation_sql(&record).map_err(String::from)?;
    tx.sql(&sql).await.map(|_| ())
}

/// Reports an agent once when it stops or fails, and once when it works again.
async fn check_agents(tx: &mut AgentTx<'_>) -> Result<(), String> {
    let rows = tx
        .sql(&format!(
            "SELECT r.agent, CASE \
               WHEN r.last_seen_at < clock_timestamp() - interval '{} seconds' THEN 'stopped' \
               WHEN EXISTS (SELECT 1 FROM agent_event_delivery d \
                 WHERE d.agent = r.agent AND d.state = 'dead') THEN 'degraded' \
               WHEN EXISTS (SELECT 1 FROM agent_event_delivery d \
                 WHERE d.agent = r.agent AND d.state = 'pending' \
                   AND (d.attempts >= {} \
                     OR d.next_attempt_at < clock_timestamp() - interval '15 minutes')) \
                 THEN 'degraded' \
               ELSE 'active' END, COALESCE(r.last_error, '') \
             FROM agent_runtime r WHERE r.last_seen_at IS NOT NULL ORDER BY r.agent",
            super::super::STALE_AFTER_S,
            super::super::store::TELL_AFTER_ATTEMPTS
        ))
        .await?;
    for row in &rows {
        let agent = cell(row, 0);
        let worse = tx.state(&format!("kpi:{agent}")).await?;
        let worse = worse.as_ref().map_or("", |kpi| text(kpi, "worse"));
        let (state, reason) = match cell(row, 1) {
            "active" if !worse.is_empty() => ("slower_than_usual", worse),
            "active" => ("active", ""),
            known => (known, cell(row, 2)),
        };
        let key = format!("health:{agent}");
        let known = tx.state(&key).await?;
        let before = known.as_ref().map_or("active", |value| text(value, "state")).to_string();
        if before == state {
            continue;
        }
        let change = known.as_ref().and_then(|value| value["change"].as_i64()).unwrap_or(0) + 1;
        tx.set_state(&key, &json!({"state": state, "change": change})).await?;
        let payload = json!({
            "agent": agent, "state": state, "previous_state": before,
            "reason": reason,
        });
        let event = NewEvent::new(
            topic::AGENT_HEALTH,
            format!("agent:{agent}"),
            format!("health:{agent}:{change}"),
            payload,
        );
        tx.publish(event).await?;
    }
    Ok(())
}
