// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Heimdall watches resources and agents, and checks whether a change had its effect.

use super::domain::{is_capacity, numbers};
use super::*;
use fdai_agents::change::{self, Change};
use fdai_agents::safeguard::{self, StopCondition, UNDO_VERIFIED};
use fdai_agents::workload::{self, Workload};
use fdai_agents::{detect, spec::topic};
use fdai_contracts::digest::{canonical_json_string, sha256_prefixed_hex};
use fdai_http_runtime::pg_adapter::effect_observation_pg::{
    build_insert_independent_effect_observation_sql, IndependentEffectObservationRecord,
    IndependentEffectOutcome,
};
use fdai_http_runtime::serde_json::{self, json};

const HOUR_S: i64 = 3600;
pub(super) const DRILL_ACTION: &str = safeguard::DRILL_ACTION;
/// How long an executed change has to show its effect.
const EFFECT_DEADLINE_S: i64 = 45 * 60;
/// A drill lasts this long when its catalog entry sets no time box.
const DRILL_S: i64 = 10 * 60;
/// How long the inventory has to show the earlier value after an undo.
const UNDO_DEADLINE_S: i64 = 2 * 3600;
/// Azure reports this symptom only at a critical level.
const CRITICAL_SYMPTOM: &str = "metric_stress_critical";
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
                let reason = match event.text("reason") {
                    "" => format!("{symptom} on {resource}"),
                    measured => measured.to_string(),
                };
                anomaly(tx, event, symptom, "high", reason).await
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
    let (resource, kind) = (event.text("resource_ref"), event.text("resource_type"));
    let initiator = event.text("initiator");
    let payload = anomaly_payload(tx, resource, kind, symptom, severity, &reason, initiator).await?;
    let key = format!("anomaly:{symptom}:{}", event.idempotency_key);
    tx.publish(follow_up(event, topic::ANOMALY, key, payload)).await.map(|_| ())
}

pub(super) async fn anomaly_payload(
    tx: &mut AgentTx<'_>,
    resource: &str,
    resource_type: &str,
    symptom: &str,
    severity: &str,
    reason: &str,
    initiator: &str,
) -> Result<Value, String> {
    let drill_key = format!("experiment:{resource}");
    let drill = tx.state(&drill_key).await?;
    let experiment =
        drill.as_ref().is_some_and(|value| value["until_s"].as_i64().unwrap_or(0) > tx.now_s);
    if let Some(mut drill) = drill.filter(|_| experiment) {
        drill["anomalies"] = json!(drill["anomalies"].as_i64().unwrap_or(0) + 1);
        tx.set_state(&drill_key, &drill).await?;
    }
    // A drill disturbs its target on purpose, so its anomaly is no incident. The measured severity
    // stays in the event, because the stop condition of the drill needs it.
    let measured = if symptom == CRITICAL_SYMPTOM { "critical" } else { severity };
    Ok(json!({
        "resource_ref": resource, "resource_type": resource_type,
        "symptom": symptom, "severity": if experiment { "low" } else { severity },
        "measured_severity": measured,
        "during_experiment": experiment, "reason": reason, "initiator": initiator,
    }))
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
            // A forecast says what happens when nobody acts. After a change by FDAI, a limit that was
            // not reached says nothing about the forecast.
            let outcome = match (reached, forecast["changed"] == true) {
                (true, _) => "correct",
                (false, true) => "prevented",
                (false, false) => "wrong",
            };
            let payload = json!({
                "resource_ref": resource, "concept": concept, "limit": limit, "value": latest,
                "outcome": outcome,
            });
            let key = format!("forecast-outcome:{}", event.idempotency_key);
            tx.publish(follow_up(event, topic::FORECAST_OUTCOME, key, payload)).await?;
            tx.delete_state(&forecast_key).await?;
        }
    }
    let bad_key = format!("bad:{resource}|{concept}");
    let bad = tx.state(&bad_key).await?;
    if let Some(found) = detect::unusually_bad(concept, &values) {
        let (latest, usual) = (detect::reading(found.latest), detect::reading(found.expected));
        let reason = format!("{concept} is {latest}, usually {usual}");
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
                // A symptom is reported once an hour. During the drill, each one counts again.
                for watched in std::iter::once(resource).chain(dependents(&event.payload)) {
                    for (key, _) in tx.states(&format!("symptom:{watched}|"), 50).await? {
                        tx.delete_state(&key).await?;
                    }
                }
            }
            for (key, mut forecast) in tx.states(&format!("forecast:{resource}|"), 50).await? {
                forecast["changed"] = json!(true);
                tx.set_state(&key, &forecast).await?;
            }
            let mut watch = event.payload.clone();
            watch["executed_s"] = json!(tx.now_s);
            watch["deadline_s"] = json!(tx.now_s + EFFECT_DEADLINE_S);
            watch["correlation_id"] = json!(event.correlation_id);
            tx.set_state(&format!("effect:{}", event.text("run_id")), &watch).await
        }
        "succeeded" | "rolled_back" | "unverified" if undone(&event.payload) => {
            watch_undo(tx, event).await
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
    super::objectives::check(tx).await?;
    super::readiness::check_resources(tx).await?;
    check_effects(tx).await?;
    check_undos(tx).await?;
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
        use crate::pantheon_control_loop::{RULE_DOES_NOT_APPLY, RULE_TURNED_OFF};
        if resolved && [RULE_TURNED_OFF, RULE_DOES_NOT_APPLY].contains(&cell(row, 1)) {
            return value_is_visible(tx, run, planned).await;
        }
        if let (false, Ok(Some(change))) = (resolved, planned) {
            // The finding stays open when the setting could not be read, so it proves nothing.
            let row = super::cost::seen(tx, resource).await?;
            if row.is_some_and(|row| !change.is_in(&row)) {
                return Ok(None);
            }
        }
        return Ok(Some(resolved));
    }
    value_is_visible(tx, run, planned).await
}

/// When the inventory was read completely the last time, in Unix seconds, or 0.
async fn inventory_read_s(tx: &mut AgentTx<'_>) -> Result<i64, String> {
    let observed = shared_setting(tx, crate::azure_inventory_observer::OBSERVER_STATUS_KV_KEY).await?;
    Ok(observed.and_then(|value| value["synced_epoch_ms"].as_i64()).unwrap_or(0) / 1000)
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
    let inventory_read_s = inventory_read_s(tx).await?;
    let Some(row) = super::cost::seen(tx, resource).await? else {
        // For a deleted resource, a newer inventory without it is the proof.
        let since = run["executed_s"].as_i64().unwrap_or(tx.now_s);
        let gone = change.when_gone().filter(|_| inventory_read_s > since);
        return Ok(gone.map(|value| Change::shows(&value, &run["value_after"])));
    };
    Ok(change.observed(&row).map(|value| Change::shows(&value, &run["value_after"])))
}

/// The resources that Thor found behind the target when it checked the impact.
fn dependents(run: &Value) -> impl Iterator<Item = &str> {
    run["impact"]["dependents"].as_array().into_iter().flatten().filter_map(Value::as_str)
}

/// Why the change must stop, or `None` while the health of the resources allows it. A security event
/// is no health problem, and undoing the change would not help against it.
async fn got_worse(
    tx: &mut AgentTx<'_>,
    run: &Value,
    stop: &StopCondition,
) -> Result<Option<String>, String> {
    // The executor met a condition itself, for example too many failed calls.
    if let Some(met) = run["stopped_by"].as_str() {
        return Ok(Some(met.to_string()));
    }
    let target = text(run, "resource_ref");
    let watched: Vec<String> =
        std::iter::once(target).chain(dependents(run)).map(pg_quote_literal).collect();
    let rows = tx
        .sql(&format!(
            "SELECT payload->>'resource_ref', payload->>'symptom', \
               COALESCE(payload->>'measured_severity', payload->>'severity'), payload->>'reason' \
             FROM agent_event WHERE topic = '{}' AND payload->>'resource_ref' IN ({}) \
               AND COALESCE(payload->>'measured_severity', payload->>'severity') \
                 IN ('high', 'critical') \
               AND payload->>'symptom' <> '{REPEATED_SECURITY_EVENTS}' \
               AND emitted_at >= to_timestamp({}) ORDER BY seq LIMIT 200",
            topic::ANOMALY,
            watched.join(", "),
            run["executed_s"].as_i64().unwrap_or(tx.now_s),
        ))
        .await?;
    let anomaly = |row: &Vec<Option<String>>| safeguard::Anomaly {
        symptom: cell(row, 1).to_string(),
        severity: cell(row, 2).to_string(),
        reason: cell(row, 3).to_string(),
    };
    let (own, others): (Vec<_>, Vec<_>) = rows.iter().partition(|row| cell(row, 0) == target);
    let own: Vec<_> = own.into_iter().map(anomaly).collect();
    let others: Vec<_> = others.into_iter().map(anomaly).collect();
    Ok(stop.met_by_health(text(run, "action_type") == DRILL_ACTION, &own, &others))
}

/// What the metrics after the change say about the resource.
struct Health {
    state: &'static str,
    reason: String,
    /// Metrics exist from before the change, so new ones can still arrive.
    usually_measured: bool,
}

/// Compares the metrics after the change with the usual ones of the same resource. No metric means
/// that nobody knows the health. It never means that the resource is well.
async fn health(tx: &mut AgentTx<'_>, run: &Value) -> Result<Health, String> {
    if Workload::of(text(run, "resource_ref")).is_some() {
        // Kubernetes itself checks every copy of an app, and the metrics only know the whole cluster.
        let app = super::cost::seen(tx, text(run, "resource_ref")).await?;
        let (state, reason) = match app.as_ref().map(workload::has_rolled_out) {
            Some(true) => ("healthy", "Every copy of the app is available"),
            Some(false) => ("degraded", "Not every copy of the app is available"),
            None => ("unknown", "The cluster of the app could not be read"),
        };
        return Ok(Health { state, reason: reason.into(), usually_measured: true });
    }
    let executed = run["executed_s"].as_i64().unwrap_or(tx.now_s);
    let rows = tx
        .sql(&format!(
            "WITH points AS ( \
               SELECT metric_or_change_concept AS concept, value, 1 AS samples, \
                 CASE WHEN valid_at >= to_timestamp({executed}) THEN NULL \
                   ELSE date_trunc('hour', valid_at) END AS hour \
               FROM azure_telemetry_series WHERE resource_id = {resource} \
                 AND valid_at >= to_timestamp({executed}) - interval '72 hours' \
                 AND metric_or_change_concept !~ '^(activity|arm_change|domain|cost)_' \
               UNION ALL \
               SELECT metric_or_change_concept, avg_val, sample_count, bucket_hour \
               FROM azure_telemetry_rollup_hourly WHERE resource_id = {resource} \
                 AND bucket_hour >= to_timestamp({executed}) - interval '72 hours' \
                 AND bucket_hour < date_trunc('hour', to_timestamp({executed})) \
                 AND metric_or_change_concept !~ '^(activity|arm_change|domain|cost)_'), \
             hours AS (SELECT concept, hour, sum(value * samples) / sum(samples) AS value \
               FROM points GROUP BY concept, hour) \
             SELECT concept, jsonb_agg(value ORDER BY hour NULLS LAST)::text, \
               bool_or(hour IS NULL) FROM hours GROUP BY concept ORDER BY concept LIMIT 200",
            resource = pg_quote_literal(text(run, "resource_ref")),
        ))
        .await?;
    let measured: Vec<_> = rows.iter().filter(|row| cell(row, 2) == "t").collect();
    let mut worse = Vec::new();
    for row in &measured {
        let values: Vec<f64> = serde_json::from_str(cell(row, 1)).unwrap_or_default();
        if let Some(found) = detect::unusually_bad(cell(row, 0), &values) {
            worse.push(format!(
                "{} is {}, usually {}", cell(row, 0), detect::reading(found.latest),
                detect::reading(found.expected)
            ));
        }
    }
    let (state, reason) = match (measured.len(), worse.is_empty()) {
        (0, _) => ("unknown", String::from("No metric arrived after the change")),
        (count, true) => ("healthy", format!("{count} metrics after the change look as usual")),
        _ => ("degraded", worse.join(". ")),
    };
    // Azure Resource Health is stored only while something is wrong, so no new value of it may come.
    let usually_measured = rows.iter().any(|row| !cell(row, 0).starts_with("resource_health_"));
    Ok(Health { state, reason, usually_measured })
}

/// Compares every executed change with a later, independent observation. The stop condition is
/// checked every time, also during a drill, so an undo starts as soon as it is met.
async fn check_effects(tx: &mut AgentTx<'_>) -> Result<(), String> {
    let sees = tx.state("detection").await?.is_some_and(|value| value["state"] == "ready");
    for (key, run) in tx.states("effect:", 200).await? {
        let executed = run["executed_s"].as_i64().unwrap_or(0);
        let late = run["deadline_s"].as_i64().unwrap_or(0) <= tx.now_s;
        let drill = text(&run, "action_type") == DRILL_ACTION;
        let stop = StopCondition::parse(&run["stop_condition"])
            .unwrap_or_else(|_| StopCondition::of_an_older_run());
        let planned =
            change::plan(text(&run, "action_type"), text(&run, "resource_ref"), &run["parameters"]);
        let (disturbs, is_task) = match &planned {
            Ok(Some(change)) => (change.can_disturb(), matches!(change, Change::Task { .. })),
            _ => (true, false),
        };
        let reason = if disturbs || run["stopped_by"].is_string() {
            got_worse(tx, &run, &stop).await?
        } else {
            None
        };
        let (mut state, mut why) = ("not_affected", String::new());
        if disturbs && reason.is_none() {
            // The drill ends with its time box, and other changes after the usual watch.
            let watch_s = match stop.time_box_s().and_then(|limit| i64::try_from(limit).ok()) {
                Some(limit) if drill => limit,
                _ if drill => DRILL_S,
                _ if is_task => 0,
                _ => WATCH_S,
            };
            if executed + watch_s > tx.now_s {
                continue;
            }
            let found = health(tx, &run).await?;
            if found.state == "unknown" && found.usually_measured && !drill && !is_task && !late {
                continue;
            }
            (state, why) = (found.state, found.reason);
        }
        let mut anomalies = Value::Null;
        if drill {
            let known = tx.state(&format!("experiment:{}", text(&run, "resource_ref"))).await?;
            anomalies = json!(known.map_or(0, |known| known["anomalies"].as_i64().unwrap_or(0)));
        }
        // The inventory never shows what a program did, so waiting for it proves nothing.
        let late = late || matches!(planned, Ok(Some(change)) if !change.leaves_a_trace());
        let visible = effect_is_visible(tx, &run).await?;
        let outcome = match (visible, late) {
            _ if reason.is_some() => "got_worse",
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
            "health": if reason.is_some() { "degraded" } else { state }, "health_reason": why,
            "changed_value_seen": visible == Some(true),
        });
        let event = NewEvent::new(
            topic::RECOVERY_EFFECT_OBSERVATION,
            text(&run, "correlation_id"),
            format!("effect:{id}"),
            payload,
        );
        record_observation(tx, &run, outcome, &event.payload).await?;
        tx.publish(event.ordered_by(text(&run, "resource_ref"))).await?;
        tx.delete_state(&key).await?;
    }
    Ok(())
}

/// Whether the executor restored the resource of this run.
fn undone(run: &Value) -> bool {
    text(&run["rollback_answer"]["body"], "status") == "rolled_back"
}

/// Watches for the earlier value after an undo. An undo proves something only when Heimdall saw the
/// changed value before. Otherwise an old inventory would look like a restored resource.
async fn watch_undo(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    if !event.flag("changed_value_seen") {
        return Ok(());
    }
    let mut watch = event.payload.clone();
    watch["undone_s"] = json!(event.emitted_at_s);
    watch["correlation_id"] = json!(event.correlation_id);
    tx.set_state(&format!("undo:{}", event.text("run_id")), &watch).await
}

/// Publishes for each undo whether a later inventory shows the earlier value again. Thor and the
/// executor accept only this as evidence that the same kind of change can be undone.
async fn check_undos(tx: &mut AgentTx<'_>) -> Result<(), String> {
    let watches = tx.states("undo:", 200).await?;
    if watches.is_empty() {
        return Ok(());
    }
    let synced_s = inventory_read_s(tx).await?;
    for (key, run) in watches {
        let undone_s = run["undone_s"].as_i64().unwrap_or(0);
        let resource = text(&run, "resource_ref").to_string();
        let planned = change::plan(text(&run, "action_type"), &resource, &run["parameters"]);
        let (Ok(Some(change)), true) = (planned, synced_s != 0) else {
            tx.delete_state(&key).await?;
            continue;
        };
        let value = super::cost::seen(tx, &resource).await?.and_then(|row| change.observed(&row));
        // The cluster is asked now, and the inventory was read some time ago.
        let synced_s = if Workload::of(&resource).is_some() { tx.now_s } else { synced_s };
        let wanted = change.shown_when_restored(&run["value_before"]);
        let restored =
            synced_s > undone_s && value.is_some_and(|value| Change::shows(&value, &wanted));
        let outcome = if restored {
            UNDO_VERIFIED
        } else if undone_s + UNDO_DEADLINE_S <= tx.now_s {
            "undo_not_observed"
        } else {
            continue;
        };
        let payload = json!({
            "run_id": run["run_id"], "execution_id": run["execution_id"], "outcome": outcome,
            "undo_kind": change.undo_kind(&resource), "resource_ref": resource,
            "action_type": run["action_type"], "observer": "inventory_policy_check",
            "restored_value": wanted, "inventory_at_s": synced_s,
        });
        let event = NewEvent::new(
            topic::RECOVERY_EFFECT_OBSERVATION,
            text(&run, "correlation_id"),
            format!("undo:{}", text(&run, "run_id")),
            payload,
        );
        tx.publish(event.ordered_by(resource)).await?;
        tx.delete_state(&key).await?;
    }
    Ok(())
}

/// Keeps the observation where the learning workers and the console read independent evidence.
async fn record_observation(
    tx: &mut AgentTx<'_>,
    run: &Value,
    outcome: &str,
    receipt: &Value,
) -> Result<(), String> {
    let run_id = text(run, "run_id");
    // The digest names the safeguards that this run really had. A run of an older version stored
    // none, and the digest then says so.
    let safeguards = json!({
        "run_id": run_id, "execution_id": run["execution_id"], "safeguards": run["safeguards"],
        "request": run["request"], "stopped_by": run["stopped_by"],
    });
    let record = IndependentEffectObservationRecord {
        evidence_identity_digest: sha256_prefixed_hex(format!("agent-effect|{run_id}").as_bytes()),
        sequence: 1,
        observation_id: run_id.to_string(),
        receipt_digest: sha256_prefixed_hex(format!("receipt|{run_id}|{receipt}").as_bytes()),
        prior_receipt_digest: None,
        safeguard_bundle_digest: sha256_prefixed_hex(canonical_json_string(&safeguards).as_bytes()),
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

/// `true` for a while after Heimdall itself did not run, for example after a restart. All agents were
/// away then, so an old sign of life says nothing about one of them.
async fn watch_was_interrupted(tx: &mut AgentTx<'_>) -> Result<bool, String> {
    let limit = super::super::STALE_AFTER_S;
    let away = tx
        .sql(&format!(
            "SELECT 1 FROM agent_runtime WHERE agent = 'Heimdall' \
               AND last_seen_at < statement_timestamp() - interval '{limit} seconds'"
        ))
        .await?;
    if !away.is_empty() {
        tx.set_state("watch-back", &json!({"at_s": tx.now_s})).await?;
        return Ok(true);
    }
    let back = tx.state("watch-back").await?;
    Ok(back.and_then(|value| value["at_s"].as_i64()).is_some_and(|at| tx.now_s - at < limit))
}

/// Reports an agent once when it stops or fails, and once when it works again.
async fn check_agents(tx: &mut AgentTx<'_>) -> Result<(), String> {
    let just_back = watch_was_interrupted(tx).await?;
    let rows = tx
        .sql(&format!(
            "SELECT r.agent, CASE \
               WHEN r.last_seen_at < statement_timestamp() - interval '{} seconds' THEN 'stopped' \
               WHEN EXISTS (SELECT 1 FROM agent_event_delivery d \
                 WHERE d.agent = r.agent AND d.state = 'dead') THEN 'degraded' \
               WHEN EXISTS (SELECT 1 FROM agent_event_delivery d \
                 WHERE d.agent = r.agent AND d.state = 'pending' \
                   AND (d.attempts >= {} \
                     OR d.next_attempt_at < statement_timestamp() - interval '15 minutes')) \
                 THEN 'degraded' \
               ELSE 'active' END, \
               CASE WHEN r.last_seen_at < statement_timestamp() - interval '{} seconds' \
                 AND r.last_error_at < r.last_seen_at THEN '' ELSE COALESCE(r.last_error, '') END \
             FROM agent_runtime r WHERE r.last_seen_at IS NOT NULL ORDER BY r.agent",
            super::super::STALE_AFTER_S,
            super::super::store::TELL_AFTER_ATTEMPTS,
            // An agent that worked after its last error did not stop because of it.
            super::super::STALE_AFTER_S
        ))
        .await?;
    for row in &rows {
        let agent = cell(row, 0);
        if just_back && cell(row, 1) == "stopped" {
            continue;
        }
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
