// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Thor carries an approved change through the isolated executor. Vidar prepares its rollback.
//!
//! An action run moves through these states:
//! `planned` -> `awaiting_approval` -> (`held` or `queued`) -> `executing` -> `executed` ->
//! `succeeded`. In enforce mode the safeguards and the dry run come before the question, so a run
//! can also be `held` first. A person approves exactly what the dry run showed. When the dry run
//! right before the change shows something else, the run asks again.
//! Without an effect a run goes through `effect_missing` and `rolling_back`, and through `stopped`
//! when a stop condition was met. A change whose resource nobody measures ends as `unverified`.
//! A drill always ends with `drill_observed` and a rollback, because it only tests the system.
//! In shadow mode a run ends as `recorded`, and no resource changes.
//! In an edition without the approval queue a run that needs a person stays `recommended`, until the
//! problem is gone or a newer verdict replaces it. It becomes a question when the edition gets one.
//! A change that no executor can make stays `recommended` too, with `by_hand`, in every edition.

use super::*;
use super::safeguards::{self, Blocked};
use fdai_agents::arguments;
use fdai_agents::change::{self, APPROVAL_LASTS_S};
use fdai_agents::judge::can_roll_back;
use fdai_agents::learn::Outcome;
pub(crate) use fdai_agents::promotion::KILL_SWITCH_KEY;
use fdai_agents::promotion::{self, KILL_SWITCH_ON, READ_ONLY_POLICY};
use fdai_agents::safeguard::{UNDO_NOT_TESTED, UNDO_VERIFIED, VALUE_CHANGED};
use fdai_agents::spec::{topic, SPECS};
use fdai_domain_core::change_freeze::is_only_work;
use fdai_http_runtime::serde_json::json;

pub(super) const EXECUTOR_ID: &str = "thor-isolated-executor";
/// A waiting run rests this long between two attempts.
const REST_S: i64 = 10;
/// A run that waits for evidence looks again after this time, or when the evidence arrives.
const LONG_REST_S: i64 = 15 * 60;
/// A run that nobody could ask about for this long ends.
const HELD_FOR_AT_MOST_S: i64 = 30 * 24 * 3600;
/// Someone approved something else than what would happen now, or nobody checked it.
const OLDER_CHECKS: &str = "unknown_stop_condition";

async fn release_lock(tx: &mut AgentTx<'_>, run: &Value) -> Result<(), String> {
    let lock = format!("lock:{}", text(run, "resource_ref"));
    if tx.state(&lock).await?.is_some_and(|holder| holder["run_id"] == run["run_id"]) {
        tx.delete_state(&lock).await?;
    }
    Ok(())
}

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
        release_lock(tx, run).await?;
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
    matches!(text(run, "state"), "planned" | "awaiting_approval" | "recommended" | "held" | "queued")
}

async fn load(tx: &mut AgentTx<'_>, run_id: &str) -> Result<Option<Value>, String> {
    tx.state(&format!("run:{run_id}")).await
}

/// Whether a person has to make this change, because no executor can. Missing or wrong values do not
/// count: with other values the executor could make it.
fn only_by_hand(run: &Value) -> bool {
    matches!(change::plan(text(run, "action_type"), text(run, "resource_ref"), &run["parameters"]), Ok(None))
}

/// Where a run belongs that needs a person.
fn place(run: &Value, answers: bool) -> &'static str {
    if answers && !only_by_hand(run) { "awaiting_approval" } else { "recommended" }
}

/// Leaves the decision to a person: as a question, or as a recommendation when nobody could answer
/// or when an answer could start nothing.
async fn ask_people(tx: &mut AgentTx<'_>, run: &mut Value) -> Result<(), String> {
    run["by_hand"] = if only_by_hand(run) { json!(true) } else { Value::Null };
    let state = place(run, people_can_answer(tx).await?);
    save(tx, run, state).await
}

/// Runs that one tick moves when the edition or the executor changed.
const MOVED_PER_TICK: usize = 20;

/// After a change of the edition, or a release whose executor can do more or less, open questions
/// become recommendations and the other way round. Returns whether more of them wait.
async fn follow_edition(tx: &mut AgentTx<'_>) -> Result<bool, String> {
    let answers = people_can_answer(tx).await?;
    let now = json!({"available": answers, "abilities": change::abilities()});
    if tx.state("approval_queue").await?.as_ref() == Some(&now) {
        return Ok(false);
    }
    let waiting = tx
        .sql(
            "SELECT value::text FROM agent_state WHERE agent = 'Thor' AND starts_with(key, 'run:') \
               AND value->>'state' IN ('recommended', 'awaiting_approval') ORDER BY key",
        )
        .await?;
    let mut runs = Vec::new();
    for row in &waiting {
        let run: Value = fdai_http_runtime::serde_json::from_str(cell(row, 0))
            .map_err(|_| String::from("waiting_run_invalid"))?;
        if text(&run, "state") != place(&run, answers) {
            runs.push(run);
        }
    }
    let more = runs.len() > MOVED_PER_TICK;
    for mut run in runs.into_iter().take(MOVED_PER_TICK) {
        // The answer to an earlier question can never count for the new one. A withdrawal keeps the
        // round, because Var finds the open question by it.
        if text(&run, "state") == "recommended" {
            run["ask_round"] = json!(run["ask_round"].as_u64().unwrap_or(0) + 1);
        }
        ask_people(tx, &mut run).await?;
    }
    if more {
        return Ok(true);
    }
    tx.set_state("approval_queue", &now).await.map(|()| false)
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

/// Withdraws changes that wait for a resource which was deleted meanwhile. A finding ends with its
/// resource, but a signal such as a low resilience does not, so its question would wait forever. Two
/// records have to agree: Azure reported the deletion, and the inventory does not hold the resource.
/// Returns whether more of them may wait.
async fn withdraw_for_deleted_resources(tx: &mut AgentTx<'_>) -> Result<bool, String> {
    let gone = tx
        .sql(&format!(
            "WITH waiting AS MATERIALIZED ( \
               SELECT value->>'run_id' AS run_id, updated_at, \
                 lower(regexp_replace(value->>'resource_ref', '^resource:', '')) AS resource \
               FROM agent_state WHERE agent = 'Thor' AND starts_with(key, 'run:') \
                 AND value->>'state' IN ('planned', 'awaiting_approval', 'recommended', 'held', 'queued')), \
             gone AS MATERIALIZED (SELECT * FROM waiting WHERE NOT EXISTS ( \
               SELECT 1 FROM ontology_resource r WHERE r.object_type <> 'Change' AND lower(r.id) = waiting.resource)) \
             SELECT run_id FROM gone WHERE EXISTS ( \
               SELECT 1 FROM ontology_resource c WHERE c.object_type = 'Change' \
                 AND 'arm.resourcechange.delete' IN (c.properties->>'type', c.properties->>'change_kind') \
                 AND lower(COALESCE(NULLIF(c.properties->>'target_resource_id', ''), c.properties->>'target_ref')) = gone.resource \
                 AND (gone.updated_at < statement_timestamp() - interval '1 day' \
                   OR COALESCE(NULLIF(c.properties->>'effective_at', ''), \
                        to_char(c.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')) \
                      >= to_char(gone.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'))) \
             ORDER BY run_id LIMIT {MOVED_PER_TICK}"
        ))
        .await?;
    for row in &gone {
        withdraw(tx, cell(row, 0), "the_resource_was_deleted").await?;
    }
    Ok(gone.len() == MOVED_PER_TICK)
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
        "requested_by", "arbitration", "likely_causes", "fixed_before",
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
            // In shadow mode the answer only teaches the agents, so it needs no dry run.
            if text(&run, "route") == "hil" && text(&run, "mode") != "enforce" {
                ask_people(tx, &mut run).await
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
    let (status, mut answer) = match answer {
        Ok((status, answer)) if status == 200 || matches!(status, 400..=499 | 501) => {
            (status, answer)
        }
        // Azure still works on it, or the executor is not reachable.
        _ if text(&run, "state") == "rolling_back" => return Ok(()),
        _ => return save(tx, &mut run, "rolling_back").await,
    };
    // The signed address where the executor follows Azure's work stays with the executor.
    if let Some(answer) = answer.as_object_mut() {
        answer.remove("work");
    }
    run["rollback_answer"] = json!({"status": status, "body": answer});
    // The executor keeps a value that somebody else set after our change.
    let state = match (status, text(&run["rollback_answer"]["body"], "status"), text(&run, "restores")) {
        // The undo worked, but a drill without measurements says nothing about the resource.
        (200, "rolled_back", "drill_observed") if text(&run, "health") == "unknown" => {
            run["reason"] = json!(HEALTH_UNKNOWN);
            "unverified"
        }
        (200, "rolled_back", "drill_observed") => "succeeded",
        (200, "rolled_back", _) => "rolled_back",
        (200, "replaced_by_another_change", _) => {
            run["reason"] = json!("somebody_changed_the_resource_again_and_that_value_stays");
            "replaced_by_another_change"
        }
        _ => {
            // Whatever proved this undo before, it does not work now.
            let kind = text(&run["undo"], "kind").to_string();
            tx.delete_state(&safeguards::proof_key(&kind)).await?;
            // People need to read why the undo failed, and not why the change was made.
            let body = &run["rollback_answer"]["body"];
            let why = [text(body, "message"), text(body, "error"), "no_reason"].into_iter().find(|why| !why.is_empty());
            run["reason"] = json!(format!("rollback_refused:{}", why.unwrap_or_default()));
            "rollback_failed"
        }
    };
    save(tx, &mut run, state).await
}

async fn on_approval(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    match event.text("subject") {
        "run" => {}
        "operator_request" => {
            let run_id = short_id("run", event.text("approval_id"));
            let approved = event.text("decision") == "approved";
            let known = load(tx, &run_id).await?;
            if !approved && event.text("decision") != "check_first" {
                // Nobody was asked yet, and the answer or the end of the request came already.
                let unasked = |run: &Value| waits_for_start(run) && text(run, "approver").is_empty();
                return match known.filter(unasked) {
                    Some(mut run) => {
                        run["approval_reason"] = json!(event.text("reason"));
                        let state =
                            if event.text("decision") == "expired" { "expired" } else { "rejected" };
                        save(tx, &mut run, state).await
                    }
                    None => Ok(()),
                };
            }
            if known.is_some() {
                return Ok(());
            }
            let mut run = event.payload["request"].clone();
            for (field, value) in [
                ("run_id", run_id.as_str()),
                ("correlation_id", &event.correlation_id),
                ("approver", event.text("approver")),
                ("approval_id", event.text("approval_id")),
                ("route", if approved { "approved" } else { "hil" }),
            ] {
                run[field] = json!(value);
            }
            if approved {
                run["approved"] = json!({"administrator": event.payload["administrator"]});
            } else {
                // The question about this run is the request itself, now with the dry run.
                run["operator_request_id"] = json!(event.text("approval_id"));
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
    run["approved"] = json!({
        "evidence": event.payload["dry_run_evidence"],
        "untested_undo": event.payload["accepts_untested_undo"],
        "administrator": event.payload["administrator"],
    });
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
               OR r.last_seen_at < statement_timestamp() - interval '{} seconds' \
               OR EXISTS (SELECT 1 FROM agent_event_delivery d \
                 WHERE d.agent = needed.agent AND d.state = 'dead') LIMIT 1",
            needed.join(", "),
            super::super::STALE_AFTER_S
        ))
        .await?;
    Ok(rows.first().map(|row| format!("agent_not_healthy:{}", cell(row, 0))))
}

/// Whether a change of this action went wrong and Mimir has not handled that yet, for example because
/// the delivery fails or was set aside. The action is still on then, and only Mimir may return it.
async fn return_is_late(tx: &mut AgentTx<'_>, action: &str) -> Result<bool, String> {
    let rows = tx
        .sql(&format!(
            "SELECT e.payload::text FROM agent_event_delivery d JOIN agent_event e USING (seq) \
             WHERE d.agent = 'Mimir' AND d.state <> 'done' AND e.topic = '{}' \
               AND e.payload->>'action_type' = {} \
               AND NOT EXISTS (SELECT 1 FROM agent_state s WHERE s.agent = 'Mimir' \
                 AND s.key = 'returned:' || (e.payload->>'run_id'))",
            topic::ACTION_RUN,
            pg_quote_literal(action),
        ))
        .await?;
    for row in &rows {
        if promotion::went_wrong(&super::super::store::parse_json(cell(row, 0))?).is_some() {
            return Ok(true);
        }
    }
    Ok(false)
}

async fn hold(tx: &mut AgentTx<'_>, mut run: Value, reason: &str) -> Result<(), String> {
    let first = run["first_held_s"].as_i64().unwrap_or(tx.now_s);
    run["first_held_s"] = json!(first);
    // With an approval, the age of that approval is the limit.
    if text(&run, "approver").is_empty() && first + HELD_FOR_AT_MOST_S < tx.now_s {
        run["reason"] = json!(format!("held_too_long:{reason}"));
        return save(tx, &mut run, "expired").await;
    }
    if text(&run, "state") != "held" || text(&run, "hold_reason") != reason {
        run["hold_reason"] = json!(reason);
        save(tx, &mut run, "held").await?;
    }
    if reason == UNDO_NOT_TESTED {
        // The rehearsal that this run waits for may need the same resource.
        release_lock(tx, &run).await?;
    }
    if matches!(reason, UNDO_NOT_TESTED | EXECUTOR_IS_OLDER) {
        let id = text(&run, "run_id");
        let waiting = json!({"run_id": id, "restores": false, "hold_reason": reason,
            "not_before_s": tx.now_s + LONG_REST_S});
        tx.set_state(&format!("waiting:{id}"), &waiting).await?;
    }
    Ok(())
}

const RETURN_IS_LATE: &str = "a_change_that_went_wrong_is_not_handled_yet";
const EXECUTOR_IS_OLDER: &str = "the_executor_needs_an_update";
pub(super) const FREEZE_BEGAN: &str = "a_freeze_began_after_the_approval";
pub(super) const WORK_BEGAN: &str = "somebody_began_to_work_on_it_after_the_approval";
const HEALTH_UNKNOWN: &str = "nothing_measured_the_health_after_the_change";

async fn end(tx: &mut AgentTx<'_>, mut run: Value, state: &str, reason: &str) -> Result<(), String> {
    run["reason"] = json!(reason);
    save(tx, &mut run, state).await
}

/// Forgets an approval that does not cover the change any more. The next question has a new id, so
/// an answer to the earlier one can never count for it.
async fn forget_approval(tx: &mut AgentTx<'_>, run: &mut Value, why: &str) -> Result<(), String> {
    for field in ["approver", "approval_id", "approval_reason"] {
        run[field] = json!("");
    }
    for field in ["approved", "approved_s", "request", "safeguards"] {
        run[field] = Value::Null;
    }
    run["route"] = json!("hil");
    run["ask_round"] = json!(run["ask_round"].as_u64().unwrap_or(0) + 1);
    run["asks_again"] = json!(why);
    release_lock(tx, run).await
}

/// What the executor gets for the dry run, and later for the change itself.
fn request_of(run: &Value) -> Value {
    json!({
        "logical_target": run["resource_ref"],
        "action_type": run["action_type"],
        "stop_condition": run["stop_condition"],
        "rollback_plan": run["rollback_contract"],
        "affected_resources": run["impact"]["affected"],
        "blast_radius_limit": run["impact"]["limit"],
        "parameters": run["parameters"],
        "rehearsal": run["undo"]["untested_rehearsal"] == true,
    })
}

/// Shadow mode asks the executor what it would do. A missing answer does not fail the judgment.
async fn record(tx: &mut AgentTx<'_>, mut run: Value) -> Result<(), String> {
    let (action, resource) = (text(&run, "action_type"), text(&run, "resource_ref"));
    run["dry_run"] = match safeguards::check(tx, action, resource).await? {
        Err(Blocked::Wait(reason)) => json!({"status": "not_asked", "error": reason}),
        Err(Blocked::Refuse(reason)) => json!({"status": "not_asked", "error": reason}),
        Ok(checked) => {
            run["stop_condition"] = checked.stop.to_value();
            run["impact"] = checked.impact;
            let ports = tx.ports.clone();
            match ports.executor.call("/internal/executor/dry-run", &request_of(&run)).await {
                Ok((status, answer)) => json!({
                    "status": status, "passed": answer["passed"], "error": answer["error"],
                    "simulated": answer["simulated"], "expected_change": answer["expected_change"],
                }),
                Err(_) => json!({"status": "unavailable"}),
            }
        }
    };
    save(tx, &mut run, "recorded").await
}

/// Collects the safeguards of the run and its dry run. Returns `None` when the run ended or waits
/// because one of them is missing.
async fn prepare(tx: &mut AgentTx<'_>, mut run: Value) -> Result<Option<Value>, String> {
    let (action, resource) = (text(&run, "action_type"), text(&run, "resource_ref"));
    let change = match change::plan(action, resource, &run["parameters"]) {
        Ok(Some(change)) => change,
        Ok(None) if text(&run, "approver").is_empty() => {
            return ask_people(tx, &mut run).await.map(|()| None);
        }
        Ok(None) => {
            let reason = "executor_has_no_adapter_for_this_action";
            return end(tx, run, "recorded", reason).await.map(|()| None);
        }
        Err(code) => {
            return end(tx, run, "failed", &format!("dry_run_refused:{code}")).await.map(|()| None)
        }
    };
    let declared = super::forseti::catalog_entry(tx, action).await?.unwrap_or(Value::Null);
    if let Some(code) = arguments::problem(&declared["argument_schema"], &run["parameters"]) {
        return end(tx, run, "failed", &format!("dry_run_refused:{code}")).await.map(|()| None);
    }
    let checked = match safeguards::check(tx, action, resource).await? {
        Ok(checked) => match safeguards::undo(tx, &run, &change).await? {
            Ok(undo) => Ok((checked, undo)),
            Err(blocked) => Err(blocked),
        },
        Err(blocked) => Err(blocked),
    };
    let (checked, undo) = match checked {
        Ok(known) => known,
        Err(Blocked::Wait(reason)) => {
            // A change that the executor will refuse in any case must not wait for a rehearsal first.
            // While another change works on the resource, what it shows now says nothing about later.
            let at_rest = tx.state(&format!("lock:{resource}")).await?.is_none_or(|holder| holder["run_id"] == run["run_id"]);
            let now = super::cost::seen(tx, resource).await?.filter(|_| at_rest).and_then(|row| change.observed(&row));
            match now.map(|now| change.outlook(&now)) {
                Some(Err(code)) if reason == UNDO_NOT_TESTED => {
                    return end(tx, run, "failed", &format!("dry_run_refused:{code}")).await.map(|()| None);
                }
                // Loki proposes no rehearsal where nothing would change, so the wait would never end.
                Some(Ok(false)) if reason == UNDO_NOT_TESTED => {
                    return end(tx, run, "superseded", "the_resource_already_has_a_value").await.map(|()| None);
                }
                _ => {}
            }
            // Loki reads this and proposes a rehearsal of the same kind.
            run["undo"] = json!({"kind": change.undo_kind(text(&run, "resource_ref"))});
            return hold(tx, run, reason).await.map(|()| None);
        }
        Err(Blocked::Refuse(reason)) => {
            return end(tx, run, "failed", &format!("safeguard_missing:{reason}")).await.map(|()| None)
        }
    };
    run["stop_condition"] = checked.stop.to_value();
    run["stop_condition_text"] = json!(checked.stop.describe());
    run["impact"] = checked.impact;
    run["undo"] = undo;
    // Before the question nobody holds the resource. What a dry run finds while another change works on
    // it is soon over, such as a database without its second server or the value of a rehearsal.
    let holder = tx.state(&format!("lock:{}", text(&run, "resource_ref"))).await?;
    if holder.is_some_and(|holder| holder["run_id"] != run["run_id"]) {
        return hold(tx, run, "another_change_works_on_it").await.map(|()| None);
    }
    let ports = tx.ports.clone();
    let answer = ports.executor.call("/internal/executor/dry-run", &request_of(&run)).await;
    let (status, dry_run) = match answer {
        Ok((status, answer)) if status < 500 => (status, answer),
        _ => return hold(tx, run, "executor_not_available").await.map(|()| None),
    };
    if status != 200 || dry_run["passed"] != true {
        let reason = match text(&dry_run, "error") {
            // An older executor reads the condition as a text and does not find one.
            "missing_stop_condition" => {
                return hold(tx, run, EXECUTOR_IS_OLDER).await.map(|()| None)
            }
            "provider_refused" => text(&dry_run, "message"),
            error => error,
        };
        return end(tx, run, "failed", &format!("dry_run_refused:{reason}")).await.map(|()| None);
    }
    let expected = &dry_run["expected_change"];
    if expected.is_null() {
        let reason = "executor_has_no_adapter_for_this_action";
        return end(tx, run, "recorded", reason).await.map(|()| None);
    }
    if expected["would_change"] != true {
        return end(tx, run, "superseded", "the_resource_already_has_a_value").await.map(|()| None);
    }
    if text(&dry_run, "evidence_digest").is_empty() {
        return hold(tx, run, EXECUTOR_IS_OLDER).await.map(|()| None);
    }
    run["dry_run"] = json!({
        "status": status, "passed": true, "simulated": true, "expected_change": expected,
        "evidence_digest": dry_run["evidence_digest"], "dry_run_id": dry_run["dry_run_id"],
        "dry_run_digest": dry_run["dry_run_digest"], "at_s": tx.now_s,
    });
    Ok(Some(run))
}

/// Moves a planned run on: a dry run and a question first, and the change after the approval.
async fn start(tx: &mut AgentTx<'_>, mut run: Value) -> Result<(), String> {
    if text(&run, "mode") != "enforce" {
        return record(tx, run).await;
    }
    // Policy alone never changes a resource. A person approves each change in enforce mode, and
    // sees before that what the change does.
    if text(&run, "approver").is_empty() {
        run["route"] = json!("hil");
        let Some(mut run) = prepare(tx, run).await? else {
            return Ok(());
        };
        return ask_people(tx, &mut run).await;
    }
    let approved_s = run["approved_s"].as_i64().unwrap_or(tx.now_s);
    run["approved_s"] = json!(approved_s);
    if approved_s + APPROVAL_LASTS_S < tx.now_s {
        return end(tx, run, "expired", "the_approval_is_too_old").await;
    }
    if super::forseti::mode_of(tx, text(&run, "action_type")).await? != "enforce" {
        return end(tx, run, "superseded", "the_action_type_went_back_to_shadow_mode").await;
    }
    if return_is_late(tx, text(&run, "action_type")).await? {
        return hold(tx, run, RETURN_IS_LATE).await;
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
    let Some(mut run) = prepare(tx, run).await? else {
        return Ok(());
    };
    let untested = run["undo"]["untested_rehearsal"] == true;
    let same = run["approved"]["evidence"] == run["dry_run"]["evidence_digest"];
    let freezes = active_holds(tx, text(&run, "resource_ref")).await?;
    let frozen = !freezes.is_empty() && !run["approved"]["administrator"].is_string();
    if !same || frozen || (untested && run["approved"]["untested_undo"] != true) {
        // An operator's request and an approval of an older version come without a dry run.
        let why = if same && frozen {
            if is_only_work(&freezes) { WORK_BEGAN } else { FREEZE_BEGAN }
        } else if run["approved"]["evidence"].is_string() {
            VALUE_CHANGED
        } else {
            "the_approval_came_before_the_dry_run"
        };
        forget_approval(tx, &mut run, why).await?;
        return ask_people(tx, &mut run).await;
    }
    let mut request = request_of(&run);
    for (field, value) in [
        ("approval_id", run["approval_id"].clone()),
        ("approver_id", run["approver"].clone()),
        ("executor_id", json!(EXECUTOR_ID)),
        ("rollback_tested", json!(run["undo"]["tested_at_s"].is_i64())),
        ("dry_run_id", run["dry_run"]["dry_run_id"].clone()),
        ("dry_run_digest", run["dry_run"]["dry_run_digest"].clone()),
        // The same key on every attempt, so a lost answer never repeats the change.
        ("idempotency_key", json!(format!("agent-run:{run_id}"))),
    ] {
        request[field] = value;
    }
    // Heimdall hashes exactly this into the receipt of the effect.
    run["safeguards"] = json!({
        "stop_condition": run["stop_condition"], "impact": run["impact"],
        "rollback": {"contract": run["rollback_contract"], "undo": run["undo"]},
        "dry_run": run["dry_run"], "locked_target": run["resource_ref"],
        "idempotency_key": request["idempotency_key"],
        "approval": {"approval_id": run["approval_id"], "approver": run["approver"],
            "accepted": run["approved"], "during_freeze": freezes},
    });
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
            // The executor met a stop condition while Azure worked. Heimdall confirms the stop.
            run["stopped_by"] = answer["stopped_by"].clone();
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
        // Nothing changed. The person must see the present value, or the checks that were missing.
        403 if [VALUE_CHANGED, OLDER_CHECKS].contains(&text(&answer, "message")) => {
            let why = text(&answer, "message").to_string();
            forget_approval(tx, &mut run, &why).await?;
            hold(tx, run, &why).await
        }
        // The executor reads the evidence itself. Without it, a rehearsal has to come first.
        403 if text(&answer, "error") == UNDO_NOT_TESTED => {
            let kind = text(&run["undo"], "kind").to_string();
            tx.delete_state(&safeguards::proof_key(&kind)).await?;
            hold(tx, run, UNDO_NOT_TESTED).await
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

/// Remembers that an undo was seen to work, and lets the runs that waited for it go on.
async fn on_undo(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    let key = safeguards::proof_key(event.text("undo_kind"));
    if event.text("outcome") != UNDO_VERIFIED {
        return tx.delete_state(&key).await;
    }
    let proof = json!({"at_s": event.emitted_at_s, "run_id": event.text("run_id"),
        "resource_ref": event.text("resource_ref")});
    tx.set_state(&key, &proof).await?;
    tx.sql(&format!(
        "UPDATE agent_state SET value = value - 'not_before_s' WHERE agent = 'Thor' \
           AND starts_with(key, 'waiting:') AND value->>'hold_reason' = '{UNDO_NOT_TESTED}'"
    ))
    .await
    .map(|_| ())
}

async fn on_effect(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    if !event.text("undo_kind").is_empty() {
        return on_undo(tx, event).await;
    }
    let Some(mut run) = load(tx, event.text("run_id")).await? else {
        return Ok(());
    };
    if text(&run, "state") != "executed" {
        return Ok(());
    }
    run["effect"] = event.payload["outcome"].clone();
    // That the setting is right and that the resource is well are two different facts.
    run["health"] = event.payload["health"].clone();
    run["health_reason"] = event.payload["health_reason"].clone();
    run["changed_value_seen"] = event.payload["changed_value_seen"].clone();
    match event.text("outcome") {
        // The drill is over, so Vidar restores the resource.
        "verified" | "not_measurable" if run["drill"] == true => {
            run["anomalies_in_drill"] = event.payload["anomalies_in_drill"].clone();
            save(tx, &mut run, "drill_observed").await
        }
        outcome @ ("verified" | "not_measurable") => {
            close_execution(tx, &run, outcome).await?;
            let well = matches!(event.text("health"), "healthy" | "not_affected");
            if outcome == "verified" && well {
                return save(tx, &mut run, "succeeded").await;
            }
            if outcome == "verified" {
                run["reason"] = json!(match event.text("health") {
                    "degraded" => "the_resource_looks_worse_than_usual_after_the_change",
                    _ => HEALTH_UNKNOWN,
                });
            }
            save(tx, &mut run, "unverified").await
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
    if follow_edition(tx).await? || withdraw_for_deleted_resources(tx).await? {
        return Ok(0);
    }
    let due = tx
        .sql(&format!(
            "SELECT key, value::text, count(*) OVER () FROM agent_state \
             WHERE agent = 'Thor' AND starts_with(key, 'waiting:') \
               AND updated_at <= statement_timestamp() - interval '{REST_S} seconds' \
               AND COALESCE((value->>'not_before_s')::bigint, 0) <= {now} \
             ORDER BY COALESCE(value->>'restores', 'false') DESC, updated_at, key LIMIT 1",
            now = tx.now_s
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
