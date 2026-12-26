//! Thor carries an approved change through the isolated executor. Vidar prepares its rollback.
//!
//! An action run moves through these states:
//! `planned` -> `awaiting_approval` -> (`held` or `queued`) -> `executing` -> `executed` ->
//! `succeeded`. Without an effect it goes through `effect_missing` and `rolling_back` instead. It
//! goes through `stopped` when the resource got worse after the change.
//! A drill always ends with `drill_observed` and a rollback, because it only tests the system.
//! In shadow mode a run ends as `recorded`, and no resource changes.

use super::*;
use fdai_agents::change::APPROVAL_LASTS_S;
use fdai_agents::judge::can_roll_back;
use fdai_agents::learn::Outcome;
pub(crate) use fdai_agents::promotion::KILL_SWITCH_KEY;
use fdai_agents::promotion::{self, KILL_SWITCH_ON, READ_ONLY_POLICY};
use fdai_agents::spec::{topic, SPECS};
use fdai_http_runtime::serde_json::json;

pub(super) const EXECUTOR_ID: &str = "thor-isolated-executor";
/// A waiting run rests this long between two attempts.
const REST_S: i64 = 10;
/// Heimdall checks this after the change. Vidar then restores the resource.
const STOP_CONDITION: &str = "a_high_or_critical_anomaly_on_the_resource_after_the_change";

async fn save(tx: &mut AgentTx<'_>, run: &mut Value, state: &str) -> Result<(), String> {
    let revision = run["revision"].as_i64().unwrap_or(0) + 1;
    run["revision"] = json!(revision);
    run["state"] = json!(state);
    run["action_kind"] = json!(format!("agent.action_run.{state}"));
    let id = text(run, "run_id").to_string();
    tx.set_state(&format!("run:{id}"), run).await?;
    let waits = matches!(state, "held" | "queued" | "executing" | "rolling_back");
    let waiting = format!("waiting:{id}");
    if waits {
        tx.set_state(&waiting, &json!({"run_id": id, "restores": state == "rolling_back"})).await?;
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

/// Withdraws a proposal that did not start yet, because another one took its place.
async fn withdraw(tx: &mut AgentTx<'_>, run_id: &str, reason: &str) -> Result<(), String> {
    if run_id.is_empty() {
        return Ok(());
    }
    if let Some(mut run) = load(tx, run_id).await?.filter(waits_for_start) {
        run["reason"] = json!(reason);
        save(tx, &mut run, "superseded").await?;
    }
    Ok(())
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
        "parameters", "drill", "cost_impact", "change", "schedule_id", "quorum_required",
        "requested_by", "arbitration",
    ] {
        run[field] = event.payload[field].clone();
    }
    let run_of = |verdict: &str| match verdict {
        "" => String::new(),
        key => short_id("run", key),
    };
    withdraw(tx, &run_of(event.text("replaces_verdict")), "a_more_important_goal_won").await?;
    let rival = run_of(event.text("rival_verdict"));
    if !rival.is_empty() {
        if let Some(mut other) = load(tx, &rival).await?.filter(waits_for_start) {
            other["rival"] = json!(run_id);
            tx.set_state(&format!("run:{rival}"), &other).await?;
            run["rival"] = json!(rival);
        }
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
    let schedule = event.text("schedule_id");
    if !schedule.is_empty() {
        // Nobody answered about the last time, so only the newest time still waits.
        let key = format!("schedule:{schedule}");
        if let Some(earlier) = tx.state(&key).await? {
            if let Some(mut earlier) = load(tx, text(&earlier, "run_id")).await? {
                if waits_for_start(&earlier) {
                    save(tx, &mut earlier, "superseded").await?;
                }
            }
        }
        tx.set_state(&key, &json!({"run_id": run_id})).await?;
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
        ("requested", "effect_missing" | "stopped" | "drill_observed") => {
            run["restores"] = json!(text(&run, "state"));
            restore(tx, run).await
        }
        ("impossible", state @ ("effect_missing" | "stopped")) => {
            run["reason"] = json!(if state == "stopped" {
                format!("no_rollback_exists_and_the_resource_got_worse:{}", text(&run, "reason"))
            } else {
                String::from("effect_not_observed_and_no_rollback_exists")
            });
            let outcome = text(&run, "effect").to_string();
            close_execution(tx, &run, &outcome).await?;
            save(tx, &mut run, "failed").await
        }
        _ => Ok(()),
    }
}

/// Asks the executor to restore the earlier state, again and again until it is done.
async fn restore(tx: &mut AgentTx<'_>, mut run: Value) -> Result<(), String> {
    let body = json!({"execution_id": run["execution_id"], "reason": run["restores"]});
    let answer = tx.ports.clone().executor.call("/internal/executor/rollback", &body).await;
    let (status, answer) = match answer {
        Ok((status, answer)) if status == 200 || matches!(status, 400..=499 | 501) => {
            (status, answer)
        }
        // Azure still works on it, or the executor is not reachable.
        _ if text(&run, "state") == "rolling_back" => return Ok(()),
        _ => return save(tx, &mut run, "rolling_back").await,
    };
    run["rollback_answer"] = json!({"status": status, "body": answer});
    // The executor keeps a value that somebody else set after our change.
    let state = match (status, text(&run["rollback_answer"]["body"], "status"), text(&run, "restores")) {
        (200, "rolled_back", "drill_observed") => "succeeded",
        (200, "rolled_back", _) => "rolled_back",
        (200, "replaced_by_another_change", _) => {
            run["reason"] = json!("somebody_changed_the_resource_again_and_that_value_stays");
            "replaced_by_another_change"
        }
        _ => "rollback_failed",
    };
    save(tx, &mut run, state).await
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
        "approved" => {
            let rival = text(&run, "rival").to_string();
            withdraw(tx, &rival, "a_person_approved_the_opposite_change").await?;
            start(tx, run).await
        }
        "rejected" => save(tx, &mut run, "rejected").await,
        _ => save(tx, &mut run, "expired").await,
    }
}

/// Whether a person stopped every change, with the switch or with a read-only policy.
async fn stopped(tx: &mut AgentTx<'_>) -> Result<Option<&'static str>, String> {
    let switch = shared_setting(tx, KILL_SWITCH_KEY).await?;
    let policy = shared_setting(tx, promotion::RUNTIME_POLICY_KEY).await?;
    Ok(promotion::stopped(switch.as_ref(), policy.as_ref()))
}

/// Why no change may start now, or `None` when it may.
async fn hold_reason(tx: &mut AgentTx<'_>) -> Result<Option<String>, String> {
    if let Some(reason) = stopped(tx).await? {
        return Ok(Some(String::from(reason)));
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
    let approved_s = run["approved_s"].as_i64().unwrap_or(tx.now_s);
    run["approved_s"] = json!(approved_s);
    if approved_s + APPROVAL_LASTS_S < tx.now_s {
        run["reason"] = json!("the_approval_is_too_old");
        return save(tx, &mut run, "expired").await;
    }
    if super::forseti::mode_of(tx, text(&run, "action_type")).await? != "enforce" {
        run["reason"] = json!("the_action_type_went_back_to_shadow_mode");
        return save(tx, &mut run, "superseded").await;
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
    let (status, dry_run) = match ports.executor.call("/internal/executor/dry-run", &request).await {
        Ok((status, answer)) if status < 500 => (status, answer),
        _ => return hold(tx, run, "executor_not_available").await,
    };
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
    run["request"] = request;
    execute(tx, run).await
}

/// Sends the change. The same request also asks how far it is, because its key never changes.
async fn execute(tx: &mut AgentTx<'_>, mut run: Value) -> Result<(), String> {
    let ports = tx.ports.clone();
    let (status, answer) =
        match ports.executor.call("/internal/executor/execute", &run["request"]).await {
            Ok((status, answer)) if status != 202 && status < 500 => (status, answer),
            // Nobody knows yet whether the change happened, so it must not start over.
            _ if text(&run, "state") == "executing" => return Ok(()),
            _ => return save(tx, &mut run, "executing").await,
        };
    run["execution_id"] = answer["execution_id"].clone();
    // The output can hold anything, so only the exit code leaves the executor.
    run["exit_code"] = answer["report"]["exit_code"].clone();
    match status {
        200 if answer["status"] == "task_failed" => {
            run["reason"] = json!("the_task_failed");
            save(tx, &mut run, "failed").await
        }
        200 if answer["provider_effect_applied"] == true => {
            run["value_before"] = answer["value_before"].clone();
            run["value_after"] = answer["value_after"].clone();
            save(tx, &mut run, "executed").await
        }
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
        // Nothing was tried, so this is no failure. The change starts when FDAI is activated.
        403 if text(&answer, "error").starts_with("typed_mutation_entitlement_") => {
            if text(&run, "state") == "executing" {
                return Ok(());
            }
            hold(tx, run, "installation_not_activated").await
        }
        // Somebody stopped all changes a moment ago. The executor did nothing.
        403 if [KILL_SWITCH_ON, READ_ONLY_POLICY].contains(&text(&answer, "error")) => {
            if text(&run, "state") == "executing" {
                return Ok(());
            }
            hold(tx, run, text(&answer, "error")).await
        }
        _ => {
            // Azure's own code tells a person what to fix, for example a missing role.
            let reason = match text(&answer, "error") {
                "provider_refused" => text(&answer, "message"),
                error => error,
            };
            run["reason"] = json!(format!("executor_refused:{reason}"));
            save(tx, &mut run, "failed").await
        }
    }
}

/// Closes the execution, so that the executor lets the next change reach this target.
async fn close_execution(tx: &mut AgentTx<'_>, run: &Value, outcome: &str) -> Result<(), String> {
    let body = json!({"execution_id": run["execution_id"], "outcome": outcome});
    let ports = tx.ports.clone();
    let (status, answer) = ports.executor.call("/internal/executor/verify-effect", &body).await?;
    // An executor that does not know this execution holds no target for it.
    if matches!(status, 200 | 404) {
        return Ok(());
    }
    Err(format!("executor_did_not_close:{status}:{}", text(&answer, "error")))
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
        // The drill is over, so Vidar restores the resource.
        "verified" | "not_measurable" if run["drill"] == true => {
            run["anomalies_in_drill"] = event.payload["anomalies_in_drill"].clone();
            save(tx, &mut run, "drill_observed").await
        }
        outcome @ ("verified" | "not_measurable") => {
            close_execution(tx, &run, outcome).await?;
            let state = if outcome == "verified" { "succeeded" } else { "unverified" };
            save(tx, &mut run, state).await
        }
        "not_observed" => save(tx, &mut run, "effect_missing").await,
        "got_worse" => {
            run["reason"] = event.payload["reason"].clone();
            save(tx, &mut run, "stopped").await
        }
        _ => save(tx, &mut run, "unverified").await,
    }
}

/// Continues a run that waits for a healthy system, another change, or the executor.
async fn proceed(tx: &mut AgentTx<'_>, run: Value) -> Result<(), String> {
    match text(&run, "state") {
        "rolling_back" => restore(tx, run).await,
        "executing" if stopped(tx).await?.is_some() => Ok(()),
        "executing" => execute(tx, run).await,
        _ => start(tx, run).await,
    }
}

/// Moves on one waiting run, a rollback before everything else. Returns zero while more of them
/// wait, so each run has its own transaction and many runs still go on quickly.
pub(super) async fn on_tick(tx: &mut AgentTx<'_>) -> Result<u64, String> {
    let due = tx
        .sql(&format!(
            "SELECT key, value::text, count(*) OVER () FROM agent_state \
             WHERE agent = 'Thor' AND starts_with(key, 'waiting:') \
               AND updated_at <= clock_timestamp() - interval '{REST_S} seconds' \
             ORDER BY COALESCE(value->>'restores', 'false') DESC, updated_at, key LIMIT 1"
        ))
        .await?;
    let Some(row) = due.first() else {
        return Ok(TICK_S);
    };
    let waiting: Value = fdai_http_runtime::serde_json::from_str(cell(row, 1))
        .map_err(|_| String::from("waiting_run_invalid"))?;
    // Move to the end, so one blocked run does not hide the others.
    tx.set_state(cell(row, 0), &waiting).await?;
    let run_id = text(&waiting, "run_id").to_string();
    let Some(run) = load(tx, &run_id).await? else {
        tx.delete_state(cell(row, 0)).await?;
        return Ok(0);
    };
    tx.begin_part().await?;
    let went_on = proceed(tx, run).await;
    if let Some(error) = tx.end_part(went_on).await? {
        eprintln!("[agents] Thor tries a waiting change again later: {error}");
        return Ok(TICK_S);
    }
    // Without an executor, every other run would only wait for the same timeout.
    let unavailable = load(tx, &run_id)
        .await?
        .is_some_and(|run| text(&run, "hold_reason") == "executor_not_available" && text(&run, "state") == "held");
    Ok(if unavailable || cell(row, 2) == "1" { TICK_S } else { 0 })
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
        ("effect_missing" | "stopped" | "drill_observed", true) => "requested",
        ("effect_missing" | "stopped", false) => "impossible",
        _ => return Ok(()),
    };
    let payload = json!({
        "run_id": event.text("run_id"),
        "resource_ref": event.text("resource_ref"),
        "action_type": event.text("action_type"),
        "contract": event.text("rollback_contract"),
        "execution_id": event.payload["execution_id"],
        "mode": event.text("mode"),
        "drill": event.payload["drill"],
        "state": state,
        "restores": if state == "rehearsed" { dry_run.clone() } else { Value::Null },
    });
    let key = format!("rollback:{}:{state}", event.text("run_id"));
    tx.publish(follow_up(event, topic::ROLLBACK, key, payload)).await.map(|_| ())
}
