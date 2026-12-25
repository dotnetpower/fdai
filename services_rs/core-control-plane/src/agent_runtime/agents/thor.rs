//! Thor carries an approved change through the isolated executor. Vidar prepares its rollback.
//!
//! An action run moves through these states:
//! `planned` -> `awaiting_approval` -> (`held` or `queued`) -> `executed` -> `succeeded`.
//! In shadow mode a run ends as `recorded`, and no resource changes.

use super::*;
use fdai_agents::judge::can_roll_back;
use fdai_agents::learn::Outcome;
use fdai_agents::spec::{topic, SPECS};
use fdai_http_runtime::serde_json::json;

/// Set by an operator to stop every new change at once.
pub(crate) const KILL_SWITCH_KEY: &str = "governance:agent-execution:kill-switch";
pub(super) const EXECUTOR_ID: &str = "thor-isolated-executor";
const STOP_CONDITION: &str = "abort_on_slo_or_health_regression";

async fn save(tx: &mut AgentTx<'_>, run: &mut Value, state: &str) -> Result<(), String> {
    let revision = run["revision"].as_i64().unwrap_or(0) + 1;
    run["revision"] = json!(revision);
    run["state"] = json!(state);
    run["action_kind"] = json!(format!("agent.action_run.{state}"));
    let id = text(run, "run_id").to_string();
    tx.set_state(&format!("run:{id}"), run).await?;
    let waits = matches!(state, "held" | "queued");
    let waiting = format!("waiting:{id}");
    if waits {
        tx.set_state(&waiting, &json!({"run_id": id})).await?;
    } else {
        tx.delete_state(&waiting).await?;
    }
    if Outcome::of_run(state).is_some() {
        let lock = format!("lock:{}", text(run, "resource_ref"));
        if tx.state(&lock).await?.is_some_and(|holder| text(&holder, "run_id") == id) {
            tx.delete_state(&lock).await?;
        }
        tx.delete_state(&format!("finding:{}", text(run, "finding_id"))).await?;
    }
    let event = NewEvent::new(
        topic::ACTION_RUN,
        text(run, "correlation_id"),
        format!("run:{id}:{revision}"),
        run.clone(),
    )
    .ordered_by(text(run, "resource_ref"));
    tx.publish(event).await.map(|_| ())
}

fn waits_for_start(run: &Value) -> bool {
    matches!(text(run, "state"), "planned" | "awaiting_approval" | "held" | "queued")
}

async fn load(tx: &mut AgentTx<'_>, run_id: &str) -> Result<Option<Value>, String> {
    tx.state(&format!("run:{run_id}")).await
}

pub(super) async fn on_event(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    match event.topic.as_str() {
        topic::VERDICT => on_verdict(tx, event).await,
        topic::ROLLBACK => on_rollback(tx, event).await,
        topic::APPROVAL => on_approval(tx, event).await,
        topic::RECOVERY_EFFECT_OBSERVATION => on_effect(tx, event).await,
        _ => unexpected(event),
    }
}

async fn on_verdict(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    let finding = format!("finding:{}", event.text("finding_id"));
    if event.text("kind") == "finding_resolved" {
        let Some(open) = tx.state(&finding).await? else {
            return Ok(());
        };
        if let Some(mut run) = load(tx, text(&open, "run_id")).await? {
            // Heimdall reports the effect of a change that already ran.
            if waits_for_start(&run) {
                save(tx, &mut run, "superseded").await?;
            }
        }
        return Ok(());
    }
    let route = event.text("route");
    if event.text("kind") != "resource_verdict"
        || !matches!(route, "auto" | "hil")
        || event.text("action_type").is_empty()
        || event.text("resource_ref").is_empty()
    {
        return Ok(());
    }
    let run_id = short_id("run", &event.idempotency_key);
    if load(tx, &run_id).await?.is_some() {
        return Ok(());
    }
    let mut run = json!({
        "run_id": run_id, "correlation_id": event.correlation_id, "approver": "",
        "route": route, "revision": 0,
    });
    for field in [
        "finding_id", "rule_id", "resource_ref", "resource_type", "resource_name", "severity",
        "category", "goal", "action_type", "mode", "rollback_contract", "reason", "tier",
        "parameters",
    ] {
        run[field] = event.payload[field].clone();
    }
    if !event.text("finding_id").is_empty() {
        // A finding that is judged again replaces the proposal that still waits.
        if let Some(earlier) = tx.state(&finding).await? {
            if let Some(mut earlier) = load(tx, text(&earlier, "run_id")).await? {
                if !waits_for_start(&earlier) {
                    return Ok(());
                }
                save(tx, &mut earlier, "superseded").await?;
            }
        }
        tx.set_state(&finding, &json!({"run_id": run_id})).await?;
    }
    save(tx, &mut run, "planned").await
}

async fn on_rollback(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    let Some(mut run) = load(tx, event.text("run_id")).await? else {
        return Ok(());
    };
    match (event.text("state"), text(&run, "state")) {
        (prepared @ ("prepared" | "unavailable"), "planned") => {
            run["rollback"] = json!(prepared);
            if prepared == "unavailable" && text(&run, "route") == "auto" {
                run["route"] = json!("hil");
            }
            if text(&run, "route") == "hil" {
                save(tx, &mut run, "awaiting_approval").await
            } else {
                start(tx, run).await
            }
        }
        ("requested", "effect_missing") => {
            let body = json!({
                "execution_id": run["execution_id"],
                "reason": "effect_not_observed",
            });
            let (status, answer) =
                tx.ports.clone().executor.call("/internal/executor/rollback", &body).await?;
            run["rollback_answer"] = json!({"status": status, "body": answer});
            match status {
                200 => save(tx, &mut run, "rolled_back").await,
                400..=499 | 501 => save(tx, &mut run, "rollback_failed").await,
                _ => Err(format!("executor_rollback_unavailable:{status}")),
            }
        }
        ("impossible", "effect_missing") => {
            run["reason"] = json!("effect_not_observed_and_no_rollback_exists");
            save(tx, &mut run, "failed").await
        }
        _ => Ok(()),
    }
}

async fn on_approval(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    match event.text("subject") {
        "run" => {}
        "operator_request" if event.text("decision") == "approved" => {
            let run_id = short_id("run", event.text("approval_id"));
            if load(tx, &run_id).await?.is_some() {
                return Ok(());
            }
            let mut run = event.payload["request"].clone();
            for (field, value) in [
                ("run_id", run_id.as_str()),
                ("correlation_id", &event.correlation_id),
                ("approver", event.text("approver")),
                ("approval_id", event.text("approval_id")),
                ("route", "approved"),
            ] {
                run[field] = json!(value);
            }
            return save(tx, &mut run, "planned").await;
        }
        _ => return Ok(()),
    }
    let Some(mut run) = load(tx, event.text("run_id")).await? else {
        return Ok(());
    };
    if text(&run, "state") != "awaiting_approval" {
        return Ok(());
    }
    run["approval_id"] = json!(event.text("approval_id"));
    run["approver"] = json!(event.text("approver"));
    run["approval_reason"] = json!(event.text("reason"));
    match event.text("decision") {
        "approved" => start(tx, run).await,
        "rejected" => save(tx, &mut run, "rejected").await,
        _ => save(tx, &mut run, "expired").await,
    }
}

/// Why no change may start now, or `None` when it may.
async fn hold_reason(tx: &mut AgentTx<'_>) -> Result<Option<String>, String> {
    if shared_setting(tx, KILL_SWITCH_KEY).await?.is_some_and(|value| value["stopped"] != false) {
        return Ok(Some(String::from("kill_switch_is_on")));
    }
    let needed: Vec<String> = SPECS
        .iter()
        .filter(|spec| spec.mutation_dependency)
        .map(|spec| format!("('{}')", spec.name))
        .collect();
    let rows = tx
        .sql(&format!(
            "SELECT needed.agent FROM (VALUES {}) AS needed(agent) \
             LEFT JOIN agent_runtime r ON r.agent = needed.agent \
             WHERE r.last_seen_at IS NULL \
               OR r.last_seen_at < clock_timestamp() - interval '{} seconds' \
               OR EXISTS (SELECT 1 FROM agent_event_delivery d \
                 WHERE d.agent = needed.agent AND d.state = 'dead') LIMIT 1",
            needed.join(", "),
            super::super::STALE_AFTER_S
        ))
        .await?;
    Ok(rows.first().map(|row| format!("agent_not_healthy:{}", cell(row, 0))))
}

async fn hold(tx: &mut AgentTx<'_>, mut run: Value, reason: &str) -> Result<(), String> {
    if text(&run, "state") == "held" && text(&run, "hold_reason") == reason {
        return Ok(());
    }
    run["hold_reason"] = json!(reason);
    save(tx, &mut run, "held").await
}

/// Starts a run that has every approval it needs.
async fn start(tx: &mut AgentTx<'_>, mut run: Value) -> Result<(), String> {
    let request = json!({
        "logical_target": run["resource_ref"],
        "action_type": run["action_type"],
        "stop_condition": STOP_CONDITION,
        "rollback_plan": run["rollback_contract"],
        "affected_resources": 1,
        "blast_radius_limit": 1,
        "parameters": run["parameters"],
    });
    let ports = tx.ports.clone();
    if text(&run, "mode") != "enforce" {
        // Shadow mode asks the executor what it would do. Its absence does not fail the judgment.
        run["dry_run"] = match ports.executor.call("/internal/executor/dry-run", &request).await {
            Ok((status, answer)) => json!({
                "status": status, "passed": answer["passed"], "error": answer["error"],
                "simulated": answer["simulated"], "expected_change": answer["expected_change"],
            }),
            Err(_) => json!({"status": "unavailable"}),
        };
        return save(tx, &mut run, "recorded").await;
    }
    // Policy alone never changes a resource. A person approves each change in enforce mode.
    if text(&run, "approver").is_empty() {
        run["route"] = json!("hil");
        return save(tx, &mut run, "awaiting_approval").await;
    }
    if let Some(reason) = hold_reason(tx).await? {
        return hold(tx, run, &reason).await;
    }
    let run_id = text(&run, "run_id").to_string();
    let lock = format!("lock:{}", text(&run, "resource_ref"));
    if tx.state(&lock).await?.is_some_and(|holder| text(&holder, "run_id") != run_id) {
        return if text(&run, "state") == "queued" {
            Ok(())
        } else {
            save(tx, &mut run, "queued").await
        };
    }
    tx.set_state(&lock, &json!({"run_id": run_id})).await?;
    let (status, dry_run) = ports.executor.call("/internal/executor/dry-run", &request).await?;
    if status >= 500 {
        return Err(format!("executor_dry_run_unavailable:{status}"));
    }
    if status != 200 || dry_run["passed"] != true {
        run["reason"] = json!(format!("dry_run_refused:{}", text(&dry_run, "error")));
        return save(tx, &mut run, "failed").await;
    }
    let mut request = request;
    for (field, value) in [
        ("approval_id", run["approval_id"].clone()),
        ("approver_id", run["approver"].clone()),
        ("executor_id", json!(EXECUTOR_ID)),
        ("rollback_tested", json!(text(&run, "rollback") == "prepared")),
        ("dry_run_id", dry_run["dry_run_id"].clone()),
        ("dry_run_digest", dry_run["dry_run_digest"].clone()),
        // The same key on every attempt, so a lost answer never repeats the change.
        ("idempotency_key", json!(format!("agent-run:{run_id}"))),
    ] {
        request[field] = value;
    }
    let (status, answer) = ports.executor.call("/internal/executor/execute", &request).await?;
    run["execution_id"] = answer["execution_id"].clone();
    match status {
        200 if answer["provider_effect_applied"] == true => save(tx, &mut run, "executed").await,
        200 if answer["status"] == "no_change_needed" => {
            run["reason"] = json!("the_resource_already_has_a_value");
            save(tx, &mut run, "superseded").await
        }
        200 => {
            run["reason"] = json!("executor_has_no_adapter_for_this_action");
            save(tx, &mut run, "recorded").await
        }
        409 if text(&answer, "error") == "logical_target_locked" => {
            hold(tx, run, "executor_target_locked").await
        }
        400..=499 => {
            run["reason"] = json!(format!("executor_refused:{}", text(&answer, "error")));
            save(tx, &mut run, "failed").await
        }
        _ => Err(format!("executor_unavailable:{status}")),
    }
}

async fn on_effect(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    let Some(mut run) = load(tx, event.text("run_id")).await? else {
        return Ok(());
    };
    if text(&run, "state") != "executed" {
        return Ok(());
    }
    run["effect"] = event.payload["outcome"].clone();
    match event.text("outcome") {
        outcome @ ("verified" | "not_measurable") => {
            // Closes the execution, so that the executor lets the next change reach this target.
            let body = json!({"execution_id": run["execution_id"], "outcome": outcome});
            let (status, answer) = tx
                .ports
                .clone()
                .executor
                .call("/internal/executor/verify-effect", &body)
                .await?;
            // An executor that does not know this execution holds no target for it.
            if !matches!(status, 200 | 404) {
                return Err(format!("executor_did_not_close:{status}:{}", text(&answer, "error")));
            }
            let state = if outcome == "verified" { "succeeded" } else { "unverified" };
            save(tx, &mut run, state).await
        }
        "not_observed" => save(tx, &mut run, "effect_missing").await,
        _ => save(tx, &mut run, "unverified").await,
    }
}

/// Retries the runs that wait for a healthy system or for another change to finish.
pub(super) async fn on_tick(tx: &mut AgentTx<'_>) -> Result<(), String> {
    if let Some((_, waiting)) = tx.states("waiting:", 1).await?.first() {
        if let Some(run) = load(tx, text(waiting, "run_id")).await? {
            // Move to the end, so one blocked run does not hide the others.
            tx.set_state(&format!("waiting:{}", text(waiting, "run_id")), waiting).await?;
            tx.sql("SAVEPOINT before_start").await?;
            if let Err(error) = start(tx, run).await {
                tx.sql("ROLLBACK TO SAVEPOINT before_start").await?;
                eprintln!("[agents] Thor tries a waiting change again later: {error}");
            }
        }
    }
    Ok(())
}

pub(super) async fn vidar(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    if event.topic != topic::ACTION_RUN {
        return unexpected(event);
    }
    let reversible = can_roll_back(event.text("rollback_contract"));
    let dry_run = &event.payload["dry_run"]["expected_change"];
    let state = match (event.text("state"), reversible) {
        // The dry run read the real value, so the undo step is known although nothing changed.
        ("recorded", true) if dry_run["would_change"] == true => "rehearsed",
        ("planned", true) => "prepared",
        ("planned", false) => "unavailable",
        ("effect_missing", true) => "requested",
        ("effect_missing", false) => "impossible",
        _ => return Ok(()),
    };
    let payload = json!({
        "run_id": event.text("run_id"),
        "resource_ref": event.text("resource_ref"),
        "action_type": event.text("action_type"),
        "contract": event.text("rollback_contract"),
        "execution_id": event.payload["execution_id"],
        "mode": event.text("mode"),
        "state": state,
        "restores": if state == "rehearsed" { dry_run.clone() } else { Value::Null },
    });
    let key = format!("rollback:{}:{state}", event.text("run_id"));
    tx.publish(follow_up(event, topic::ROLLBACK, key, payload)).await.map(|_| ())
}
