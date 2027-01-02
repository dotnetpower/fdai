// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Var asks people for decisions. Bragi tells people what the agents cannot solve.

use super::*;
use super::thor::{FREEZE_BEGAN, WORK_BEGAN};
use crate::operational_alert_dispatcher::{
    build_operational_alert_persist_sql, enqueue_finding_deliveries, AlertSeverity,
    OperationalAlertEvent,
};
use fdai_agents::judge::severity_rank;
use fdai_agents::judge::can_roll_back;
use fdai_agents::learn::Outcome;
use fdai_agents::promotion::{own_approval, OWN_RESTART_APPROVAL, RUNTIME_POLICY_KEY};
use fdai_agents::risk::Decision;
use fdai_agents::spec::topic;
use fdai_domain_core::change_freeze::{administrator_of, is_only_work};
use fdai_http_runtime::serde_json::{self, json};

/// More open questions than this would hide the important ones.
const MAX_OPEN_REQUESTS: usize = 20;
const REQUEST_LIFETIME_S: i64 = 72 * 3600;
const DECISION_KEY: &str = "console_v1:operations:hil_decision:";
const LAUNCHPAD: &str = "incident-action-launchpad";
/// What `checks` says on the request of an operator. The safeguards and the dry run of a real change
/// come before the question, so one approval is enough.
const CHECKS_RUN: &str = "running";
const CHECKS_READY: &str = "ready";
/// A practice question has no dry run, and a denied change needs none.
const CHECKS_NOT_NEEDED: &str = "none";

/// Queues one question. Var asks it when there is room, the most severe question first. A question
/// of rank 0 or 1 also finds room when less severe questions fill the list.
async fn queue(tx: &mut AgentTx<'_>, id: &str, request: Value) -> Result<(), String> {
    // A person planned the task for this moment, so it does not wait behind the findings.
    let planned = text(&request, "action_type") == fdai_agents::python_task::ACTION;
    // A setting that breaks a rule can wait a day. A resource that has a problem now cannot.
    // What the agents learned from such problems is only a proposal, and that can wait too.
    let happens_now = text(&request, "subject") == "run"
        && ["signal.anomaly.", "signal.security.", "signal.forecast."]
            .iter()
            .any(|signal| text(&request, "rule_id").starts_with(signal));
    // A real change waits for this answer. The questions of the shadow mode only teach the agents, and
    // a list full of them must not hide it.
    let real = text(&request, "mode") == "enforce";
    let rank = if planned || happens_now || real { 0 } else { severity_rank(text(&request, "severity")) };
    tx.set_state(&format!("ask:{id}"), &json!({"rank": rank, "request": request})).await
}

/// The id of the question about a run. A run that must ask again gets a new one, so an answer to the
/// earlier question can never count for the later one. The first question about the request of an
/// operator is that request itself.
fn question_id(run: &Value) -> String {
    let id = text(run, "run_id");
    match run["ask_round"].as_u64() {
        Some(round) if round > 0 => format!("agent-{id}-{round}"),
        _ if !text(run, "operator_request_id").is_empty() => {
            text(run, "operator_request_id").to_string()
        }
        _ => format!("agent-{id}"),
    }
}

pub(super) async fn var(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    match event.topic.as_str() {
        topic::ACTION_RUN => {
            let id = question_id(&event.payload);
            if event.text("state") == "awaiting_approval" {
                let mut request = event.payload.clone();
                request["subject"] = json!("run");
                return queue(tx, &id, request).await;
            }
            // A recommendation needs no answer, and its earlier question closes.
            let recommended = event.text("state") == "recommended";
            if recommended || Outcome::of_run(event.text("state")).is_some() {
                tx.delete_state(&format!("ask:{id}")).await?;
                let checked = event.text("operator_request_id") == id;
                if checked || tx.state(&format!("open:{id}")).await?.is_some() {
                    tx.delete_state(&format!("open:{id}")).await?;
                    close_request(tx, &id, "cancelled").await?;
                }
            } else if event.text("state") == "held"
                && event.text("approver").is_empty()
                && event.text("operator_request_id") == id
            {
                let waits = json!({"checks_wait_for": event.payload["hold_reason"]});
                note_on_question(tx, &id, &waits).await?;
            }
            Ok(())
        }
        topic::POLICY_ACTIVATION_REQUEST => {
            let mut request = event.payload.clone();
            request["subject"] = json!("policy");
            request["correlation_id"] = json!(event.correlation_id);
            queue(tx, &format!("agent-{}", event.text("candidate_id")), request).await
        }
        _ => unexpected(event),
    }
}

async fn close_request(tx: &mut AgentTx<'_>, id: &str, status: &str) -> Result<(), String> {
    tx.sql(&format!(
        "UPDATE state_kv SET value = value || jsonb_build_object('status', {}::text), \
         updated_at = clock_timestamp() \
         WHERE key = {} AND COALESCE(value->>'status', 'pending') = 'pending'",
        pg_quote_literal(status),
        pg_quote_literal(&format!("hil_park:{id}"))
    ))
    .await
    .map(|_| ())
}

pub(super) async fn var_tick(tx: &mut AgentTx<'_>) -> Result<(), String> {
    let open = tx.states("open:", MAX_OPEN_REQUESTS * 2).await?;
    let mut still_open = open.len();
    for (key, request) in open {
        let id = key.trim_start_matches("open:");
        let decision = shared_setting(tx, &format!("{DECISION_KEY}{id}")).await?;
        let expires_s = request["expires_s"].as_i64().unwrap_or(0);
        let Some(answer) = answer_of(tx, id, &request, decision, expires_s).await? else {
            continue;
        };
        decided(tx, id, &request, &answer).await?;
        tx.delete_state(&key).await?;
        still_open -= 1;
    }
    record_own_approval_choice(tx).await?;
    // What is not asked yet waits until the edition has the approval queue.
    if !people_can_answer(tx).await? {
        return Ok(());
    }
    let room = MAX_OPEN_REQUESTS.saturating_sub(still_open);
    let severe = (MAX_OPEN_REQUESTS * 3 / 2).saturating_sub(still_open);
    let urgent = (MAX_OPEN_REQUESTS * 2).saturating_sub(still_open);
    let waiting = tx
        .sql(&format!(
            "SELECT key, request FROM (SELECT key, (value->'request')::text AS request, \
               (value->>'rank')::int AS rank, \
               row_number() OVER (ORDER BY (value->>'rank')::int, updated_at, key) AS place \
               FROM agent_state WHERE agent = 'Var' AND starts_with(key, 'ask:')) waiting \
             WHERE place <= CASE rank WHEN 0 THEN {urgent} WHEN 1 THEN {severe} ELSE {room} END ORDER BY place"
        ))
        .await?;
    for row in waiting {
        let id = cell(&row, 0).trim_start_matches("ask:").to_string();
        let request: Value =
            serde_json::from_str(cell(&row, 1)).map_err(|_| String::from("request_invalid"))?;
        ask(tx, &id, request).await?;
        tx.delete_state(cell(&row, 0)).await?;
    }
    adopt_operator_requests(tx).await
}

/// The people who asked for a change. Nobody may approve what they asked for, except a restart while
/// [`own_approval`] allows it.
fn asked_for(request: &Value, person: &str) -> bool {
    let is = |value: &Value| value.as_str().is_some_and(|known| known.eq_ignore_ascii_case(person));
    is(&request["requested_by"])
        || request["requested_by"].as_array().is_some_and(|people| people.iter().any(is))
}

/// What people decided about a question, or `None` while it still waits.
///
/// An approval counts only from another person than the one who asked, in time, and once for each
/// person. For a restart an owner can also let the person who asked approve it. One that does not count leaves the question open for somebody else.
async fn answer_of(
    tx: &mut AgentTx<'_>,
    id: &str,
    request: &Value,
    decision: Option<Value>,
    expires_s: i64,
) -> Result<Option<Value>, String> {
    let expired = || Ok(Some(json!({"decision": "expired"})));
    let Some(mut decision) = decision else {
        return if expires_s <= tx.now_s { expired() } else { Ok(None) };
    };
    let decided_s = decision["observed_unix_ms"].as_i64().map_or(tx.now_s, |at| at / 1000);
    if decided_s >= expires_s {
        return expired();
    }
    match text(&decision, "decision").to_ascii_lowercase().as_str() {
        "approve" | "approved" => {}
        "reject" | "rejected" | "deny" | "denied" => return Ok(Some(decision)),
        _ => return ask_again(tx, id, &decision, "This decision is not known.").await,
    }
    let approver = text(&decision, "actor").to_string();
    let administrator = administrator_of(&decision).map(String::from);
    let policy = shared_setting(tx, RUNTIME_POLICY_KEY).await?;
    let own = own_approval(policy.as_ref(), text(request, "action_type"));
    if approver.is_empty() || (asked_for(request, &approver) && own.is_none()) {
        let note = "Another person than the one who asked must approve.";
        return ask_again(tx, id, &decision, note).await;
    }
    let park = shared_setting(tx, &format!("hil_park:{id}")).await?.unwrap_or(Value::Null);
    let mut approvers: Vec<String> =
        serde_json::from_value(park["approved_by"].clone()).unwrap_or_default();
    // The owner may have taken the permission back since then.
    approvers.retain(|known| own.is_some() || !asked_for(request, known));
    let needed = usize::try_from(request["quorum_required"].as_u64().unwrap_or(1)).unwrap_or(1);
    // Somebody may have become an administrator since the first answer, and answers once more.
    let news = administrator.is_some() && !park["administrator"].is_string();
    // Only for the reader. The id above is what counts.
    let name = if news { &decision["actor_name"] } else { &park["administrator_name"] }.clone();
    let administrator = administrator.or_else(|| park["administrator"].as_str().map(String::from));
    // A question about a real resource must have an administrator's answer during a freeze
    // and while somebody works on that resource.
    let freezes = if text(request, "mode") == "enforce" && text(request, "subject") != "policy" {
        active_holds(tx, text(request, "resource_ref")).await?
    } else {
        Vec::new()
    };
    let let_through = freezes.is_empty() || administrator.is_some();
    let again = approvers.iter().any(|known| known.eq_ignore_ascii_case(&approver));
    if again && !news && let_through && approvers.len() < needed {
        return ask_again(tx, id, &decision, "Another person must approve too.").await;
    }
    if !again {
        approvers.push(approver);
    }
    if approvers.len() < needed || !let_through {
        let known = json!({"approved_by": approvers, "administrator": administrator,
            "administrator_name": name});
        note_on_question(tx, id, &known).await?;
        let note = if let_through {
            format!("{} of {needed} people approved. Another person must approve.", approvers.len())
        } else if is_only_work(&freezes) {
            String::from("Somebody works on this resource. An administrator must approve too.")
        } else {
            String::from("A freeze period is active. An administrator must approve too.")
        };
        return ask_again(tx, id, &decision, &note).await;
    }
    let own = own.filter(|_| approvers.iter().any(|known| asked_for(request, known)));
    decision["own_approval"] = json!(own);
    decision["approvers"] = json!(approvers);
    decision["administrator"] = json!(administrator);
    decision["administrator_name"] = name;
    decision["during_freeze"] = json!(freezes);
    Ok(Some(decision))
}

/// Records in the audit log when an owner lets people approve their own restarts or takes it back.
async fn record_own_approval_choice(tx: &mut AgentTx<'_>) -> Result<(), String> {
    let policy = shared_setting(tx, RUNTIME_POLICY_KEY).await?.unwrap_or(Value::Null);
    let chosen = &policy["changes"][OWN_RESTART_APPROVAL];
    if chosen.is_null() || tx.state(OWN_RESTART_APPROVAL).await?.as_ref() == Some(chosen) {
        return Ok(());
    }
    let (switched, reason) = if chosen["enabled"] == true {
        ("on", "People may now approve a restart that they asked for.")
    } else {
        ("off", "Nobody may approve an own request any more.")
    };
    let payload = json!({
        "action_kind": format!("hil.own_restart_{switched}"), "subject": "approval_setting",
        "decision": switched, "approver": chosen["by"], "reason": reason,
        "own_request_allowed_by": chosen,
    });
    let key = format!("own-restart-approval:{}", &digest(&chosen.to_string())[..16]);
    tx.publish(NewEvent::new(topic::APPROVAL, OWN_RESTART_APPROVAL, key, payload)).await?;
    tx.set_state(OWN_RESTART_APPROVAL, chosen).await
}

async fn note_on_question(tx: &mut AgentTx<'_>, id: &str, known: &Value) -> Result<(), String> {
    tx.sql(&format!(
        "UPDATE state_kv SET value = value || {}::jsonb WHERE key = {}",
        super::super::store::json_literal(known),
        pg_quote_literal(&format!("hil_park:{id}"))
    ))
    .await
    .map(|_| ())
}

/// Opens a question again after a decision that did not settle it, and says why.
async fn ask_again(
    tx: &mut AgentTx<'_>,
    id: &str,
    decision: &Value,
    note: &str,
) -> Result<Option<Value>, String> {
    tx.sql(&format!(
        "DELETE FROM state_kv WHERE key = {}; \
         UPDATE state_kv SET value = jsonb_set(value, '{{approval_context}}', \
           COALESCE(value->'approval_context', '{{}}') || jsonb_build_object('note', {note}::text, \
             'question', COALESCE(value->'approval_context'->>'question', \
               value->'approval_context'->>'summary', ''), \
             'summary', {note}::text || ' ' || COALESCE(value->'approval_context'->>'question', \
               value->'approval_context'->>'summary', ''))) WHERE key = {}",
        pg_quote_literal(&format!("{DECISION_KEY}{id}")),
        pg_quote_literal(&format!("hil_park:{id}")),
        note = pg_quote_literal(note),
    ))
    .await?;
    let payload = json!({
        "action_kind": "hil.still_open", "approval_id": id, "subject": "approval_request",
        "decision": "still_open", "approver": decision["actor"], "reason": note,
    });
    let key = format!("approval-still-open:{id}:{}", &digest(&decision.to_string())[..16]);
    tx.publish(NewEvent::new(topic::APPROVAL, id, key, payload)).await?;
    Ok(None)
}

/// What the dry run and the safeguards say about the change, for the person who decides.
fn checked(request: &Value) -> String {
    let expected = &request["dry_run"]["expected_change"];
    if text(request, "mode") != "enforce" || expected.is_null() {
        return String::new();
    }
    // The executor reports the state that it compares. A person reads what the state means.
    let change = fdai_agents::change::plan(
        text(request, "action_type"), text(request, "resource_ref"), &request["parameters"],
    );
    let change = change.ok().flatten();
    let words = |value: &Value| match &change {
        Some(change) if value.is_object() => change.in_words(value),
        _ => value.clone(),
    };
    let mut parts = vec![super::cost::describe_change(
        text(expected, "subject"), &words(&expected["value_before"]), &words(&expected["value_after"]),
    )];
    if request["undo"]["untested_rehearsal"] == true {
        parts.push(String::from(
            "Nobody has seen the undo of this kind of change work yet. Your approval accepts that, \
             and this run is the test",
        ));
    }
    match text(request, "asks_again") {
        "" => {}
        fdai_agents::safeguard::VALUE_CHANGED => parts.push(String::from(
            "FDAI asks again, because the resource or what depends on it changed after the last \
             approval",
        )),
        FREEZE_BEGAN => parts.push(String::from(
            "FDAI asks again, because a freeze period began after the last approval",
        )),
        WORK_BEGAN => parts.push(String::from(
            "FDAI asks again, because somebody began to work on this resource after the last approval",
        )),
        _ => parts.push(String::from(
            "FDAI asks again, because the last approval came before this dry run",
        )),
    }
    format!(" The dry run shows: {}.", parts.join(". "))
}

fn impact_summary(request: &Value) -> String {
    let impact = &request["impact"];
    let Some(affected) = impact["affected"].as_u64() else {
        return String::from("Not known yet");
    };
    let watched = impact["dependents"].as_array().map_or(0, Vec::len);
    let more = if impact["more_dependents"] == true { "more than " } else { "" };
    let dependents = match watched {
        0 => String::from("No other resource depends on it"),
        _ => format!("{more}{watched} resources depend on it"),
    };
    format!("It affects {affected} of at most {} resources. {dependents}", impact["limit"])
}

/// Shows a question in the console's approval queue.
async fn ask(tx: &mut AgentTx<'_>, id: &str, mut request: Value) -> Result<(), String> {
    let policy = text(&request, "subject") == "policy";
    let mode = if text(&request, "mode") == "enforce" { "enforce" } else { "shadow" };
    let title = if policy {
        format!("Change rule {}: {}", text(&request, "rule_id"), text(&request, "effect"))
    } else {
        format!("{} on {}", text(&request, "action_type"), text(&request, "resource_ref"))
    };
    let summary = if policy {
        if text(&request, "effect") == "allow_auto" {
            "Activates what the agents learned from closed cases. It applies in shadow mode only: a \
             person still approves each change of a real resource."
        } else if text(&request, "kind") == "forecast_accuracy" {
            "Activates what the agents learned from settled forecasts: a person decides about every \
             change that starts from this kind of forecast."
        } else {
            "Activates what the agents learned from closed cases."
        }
    } else if mode == "shadow" {
        "Shadow mode: your answer teaches the agents, and no resource changes."
    } else if request["drill"] == true {
        "A drill: changes one resource after your approval and restores it afterwards."
    } else {
        "Changes one resource after your approval."
    };
    let change = super::cost::describe(&request["change"]);
    let replay = &request["what_if"];
    let replay = match replay["verdicts"].as_u64() {
        Some(count) if count > 0 => format!(
            " With this rule, {} of {count} earlier verdicts need no person in shadow mode and {} \
             are not proposed.",
            replay["without_a_person"], replay["not_proposed"]
        ),
        _ => String::new(),
    };
    let rival = match text(&request, "rival") {
        "" => "",
        _ => " Another open question proposes the opposite. Your approval withdraws that one.",
    };
    let quorum = request["quorum_required"].as_u64().unwrap_or(1);
    let people = if quorum > 1 {
        format!(" Nobody can undo this change, so {quorum} different people must approve.")
    } else if !policy && mode == "enforce" && !can_roll_back(text(&request, "rollback_contract")) {
        String::from(" Nobody can undo this change.")
    } else {
        String::new()
    };
    let checked = checked(&request);
    let known = super::background::describe(&request);
    let summary = format!("{summary}{change}{checked}{known}{replay}{rival}{people}");
    let conditions = match text(&request, "stop_condition_text") {
        "" => String::from("a high or critical anomaly on the resource"),
        known => known.to_string(),
    };
    let stop = if can_roll_back(text(&request, "rollback_contract")) {
        format!("FDAI stops and restores the resource after: {conditions}")
    } else {
        format!("FDAI stops and tells people after: {conditions}. It cannot restore the resource")
    };
    let target = if policy { &request["rule_id"] } else { &request["resource_ref"] };
    let record = json!({
        "approval_id": id,
        "correlation_id": request["correlation_id"],
        "status": "pending",
        "severity": request["severity"],
        "rule_id": request["rule_id"],
        "category": request["category"],
        "action_type": if policy { json!("governance.retire-rule") } else { request["action_type"].clone() },
        "submitter_oid": if policy { "Mimir" } else { "Thor" },
        "effective_quorum_required": quorum.to_string(),
        "idempotency_key": id,
        "action": {
            "mode": mode,
            "target_resource_ref": target,
            "rollback_ref": request["rollback_contract"],
            "stop_condition": {"summary": stop, "conditions": request["stop_condition"]},
            "blast_radius": {"summary": impact_summary(&request), "impact": request["impact"]},
            "expected_change": request["dry_run"]["expected_change"],
            "undo": request["undo"],
            "change": request["change"], "cost_impact": request["cost_impact"],
        },
        "approval_context": {
            "title": title, "summary": summary, "reason": request["reason"], "origin": "agent",
        },
    });
    let policy = shared_setting(tx, RUNTIME_POLICY_KEY).await?;
    let expires = tx.now_s + fdai_agents::promotion::question_lifetime_s(policy.as_ref());
    if text(&request, "operator_request_id") == id {
        complete_request(tx, id, &record, expires).await?;
    }
    tx.sql(&format!(
        "INSERT INTO state_kv (key, value, updated_at) \
         VALUES ({}, jsonb_set({}::jsonb, '{{approval_context,expires_at}}', \
           to_jsonb(to_char(to_timestamp({expires}) AT TIME ZONE 'UTC', \
             'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'))), clock_timestamp()) \
         ON CONFLICT (key) DO NOTHING",
        pg_quote_literal(&format!("hil_park:{id}")),
        super::super::store::json_literal(&record),
    ))
    .await?;
    request["expires_s"] = json!(expires);
    tx.set_state(&format!("open:{id}"), &request).await?;
    let asked = json!({
        "action_kind": "hil.requested", "approval_id": id, "subject": "approval_request",
        "decision": "requested", "about": request["subject"], "run_id": request["run_id"],
        "rule_id": request["rule_id"], "action_type": request["action_type"], "mode": mode,
        "severity": request["severity"], "resource_ref": request["resource_ref"],
    });
    let correlation = correlation_of(id, &request).to_string();
    let event = NewEvent::new(topic::APPROVAL, correlation, format!("approval-request:{id}"), asked);
    tx.publish(event).await.map(|_| ())
}

/// Adds what the checks found to the request of an operator, and opens it for the decision. An
/// approval from before does not count, because nobody had seen the dry run then.
async fn complete_request(
    tx: &mut AgentTx<'_>,
    id: &str,
    record: &Value,
    expires_s: i64,
) -> Result<(), String> {
    let found = json!({
        "checks": CHECKS_READY, "effective_quorum_required": record["effective_quorum_required"],
    });
    let context = json!({
        "summary": record["approval_context"]["summary"], "expires_unix": expires_s,
    });
    tx.sql(&format!(
        "DELETE FROM state_kv WHERE key = {} \
           AND lower(value->>'decision') IN ('approve', 'approved'); \
         UPDATE state_kv SET value = (value - 'checks_wait_for') || {}::jsonb || jsonb_build_object( \
             'action', COALESCE(value->'action', '{{}}') || {}::jsonb, \
             'approval_context', (COALESCE(value->'approval_context', '{{}}') - 'note' - 'question') \
               || {}::jsonb || jsonb_build_object('expires_at', to_char(to_timestamp({expires_s}) \
                 AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'))), \
           updated_at = clock_timestamp() WHERE key = {} AND value->>'status' = 'pending'",
        pg_quote_literal(&format!("{DECISION_KEY}{id}")),
        super::super::store::json_literal(&found),
        super::super::store::json_literal(&record["action"]),
        super::super::store::json_literal(&context),
        pg_quote_literal(&format!("hil_park:{id}")),
    ))
    .await
    .map(|_| ())
}

/// Lets Thor check the change that an operator asked for, before anybody has to decide about it.
async fn check_first(tx: &mut AgentTx<'_>, id: &str, request: &Value) -> Result<(), String> {
    note_on_question(tx, id, &json!({"checks": CHECKS_RUN})).await?;
    let payload = json!({
        "action_kind": "hil.checks_started", "approval_id": id, "subject": "operator_request",
        "decision": "check_first", "action_type": request["action_type"], "mode": request["mode"],
        "severity": request["severity"], "resource_ref": request["resource_ref"], "request": request,
    });
    let correlation = correlation_of(id, request).to_string();
    let event = NewEvent::new(topic::APPROVAL, correlation, format!("approval-checks:{id}"), payload);
    tx.publish(event.ordered_by(text(request, "resource_ref"))).await.map(|_| ())
}

fn correlation_of<'a>(id: &'a str, request: &'a Value) -> &'a str {
    match text(request, "correlation_id") {
        "" => id,
        known => known,
    }
}

/// Publishes a decision. A person who asked for a change cannot approve it, unless [`answer_of`] found
/// the owner's permission for it.
async fn decided(
    tx: &mut AgentTx<'_>,
    id: &str,
    request: &Value,
    answer: &Value,
) -> Result<(), String> {
    let approver = text(answer, "actor");
    let mut reason = text(answer, "reason").to_string();
    let decision = match text(answer, "decision").to_ascii_lowercase().as_str() {
        "approve" | "approved"
            if approver.is_empty()
                || (asked_for(request, approver) && !answer["own_approval"].is_object()) =>
        {
            reason = String::from("the_approver_must_be_another_known_person");
            "rejected"
        }
        "approve" | "approved" if request["denied_by_risk_table"] == true => {
            reason = String::from("risk_table_denies");
            "rejected"
        }
        "approve" | "approved" => "approved",
        "reject" | "rejected" | "deny" | "denied" => "rejected",
        "expired" => "expired",
        _ => return Err(String::from("unknown_approval_decision")),
    };
    close_request(tx, id, decision).await?;
    if decision == "approved" && answer["during_freeze"].as_array().is_some_and(|all| !all.is_empty()) {
        let passed = json!({"during_freeze": answer["during_freeze"],
            "administrator": answer["administrator"],
            "administrator_name": answer["administrator_name"]});
        note_on_question(tx, id, &passed).await?;
    }
    let resource = text(request, "resource_ref");
    let kind = if decision == "expired" { "timeout" } else { decision };
    let payload = json!({
        "action_kind": format!("hil.{kind}"),
        "approval_id": id,
        "subject": request["subject"],
        "decision": decision,
        "approver": approver,
        "approvers": answer["approvers"],
        // During a freeze, this administrator let the change through.
        "administrator": answer["administrator"],
        "during_freeze": answer["during_freeze"],
        // Somebody who asked for the restart approved it too, and this owner's choice allowed that.
        "own_request": decision == "approved" && answer["own_approval"].is_object(),
        "own_request_allowed_by": answer["own_approval"],
        "reason": reason,
        "run_id": request["run_id"],
        "candidate_id": request["candidate_id"],
        "rule_id": request["rule_id"],
        "action_type": request["action_type"],
        "parameters": request["parameters"],
        // The executor accepts the approval only for exactly this dry run.
        "dry_run_evidence": request["dry_run"]["evidence_digest"],
        "expected_change": request["dry_run"]["expected_change"],
        "accepts_untested_undo":
            decision == "approved" && request["undo"]["untested_rehearsal"] == true,
        "mode": request["mode"],
        "effect": request["effect"],
        "severity": request["severity"],
        "resource_ref": resource,
        "request": if text(request, "subject") == "operator_request" { request.clone() } else { Value::Null },
    });
    let correlation = correlation_of(id, request);
    let event = NewEvent::new(topic::APPROVAL, correlation, format!("approval:{id}"), payload);
    let event = if resource.is_empty() { event } else { event.ordered_by(resource) };
    tx.publish(event).await.map(|_| ())
}

/// Takes over the requests that an operator made in the chat or from an incident in the console. The
/// checks of a real change start at once. [`ask`] opens the request when they are done, and from then on
/// it is an open question like any other. A request that somebody decided before Var saw it goes on
/// with that decision, and Thor asks again after the dry run.
async fn adopt_operator_requests(tx: &mut AgentTx<'_>) -> Result<(), String> {
    let rows = tx
        .sql(&format!(
            "SELECT park, decision, expires_s FROM (SELECT park.value::text AS park, \
                 decision.value::text AS decision, (CASE \
                   WHEN park.value->'approval_context'->>'expires_at' ~ '^\\d{{4}}-\\d{{2}}-\\d{{2}}T' \
                   THEN extract(epoch FROM (park.value->'approval_context'->>'expires_at')::timestamptz) \
                   ELSE extract(epoch FROM park.updated_at) + {REQUEST_LIFETIME_S} END)::bigint \
                   AS expires_s \
               FROM state_kv park LEFT JOIN state_kv decision \
                 ON decision.key = '{DECISION_KEY}' || (park.value->>'approval_id') \
               WHERE park.key LIKE 'hil_park:%' AND park.value->>'status' = 'pending' \
                 AND park.value->'approval_context'->>'origin' = '{LAUNCHPAD}' \
                 AND COALESCE(park.value->>'checks', '') <> '{CHECKS_READY}') asked \
             WHERE decision IS NOT NULL OR expires_s <= {} OR NOT park::jsonb ? 'checks' \
             ORDER BY expires_s LIMIT 20",
            tx.now_s
        ))
        .await?;
    for row in rows {
        let parse = |index| {
            serde_json::from_str::<Value>(cell(&row, index))
                .map_err(|_| String::from("operator_request_invalid"))
        };
        let park = parse(0)?;
        let decision = if cell(&row, 1).is_empty() { None } else { Some(parse(1)?) };
        let expires_s = cell(&row, 2).parse().map_err(|_| String::from("operator_request_invalid"))?;
        let policy = super::forseti::action_policy(tx, text(&park, "action_type"), "t0").await?;
        let target = text(&park["action"], "target_resource_ref");
        let risk = super::forseti::assess(tx, text(&park, "action_type"), target, None).await?;
        let quorum = policy.as_ref().map_or(2, |known| known.quorum());
        let asked_at = fdai_domain_core::anti_hallucination::parse_rfc3339_epoch_secs(text(&park, "parked_at"));
        let parameters = &park["action"]["parameters"];
        // Without a known time of the request, the plan of a restart refuses it.
        let parameters =
            fdai_agents::change::dated(text(&park, "action_type"), parameters, asked_at.unwrap_or(0));
        let request = json!({
            "subject": "operator_request",
            "requested_by": park["submitter_oid"],
            "correlation_id": park["correlation_id"],
            "resource_ref": park["action"]["target_resource_ref"],
            "action_type": park["action_type"],
            "parameters": parameters,
            "drill": text(&park, "action_type") == super::heimdall::DRILL_ACTION,
            "rule_id": park["rule_id"],
            "severity": park["severity"],
            "category": park["category"],
            "reason": park["approval_context"]["reason"],
            "quorum_required": quorum.max(risk.as_ref().map_or(2, |known| known.quorum)),
            "denied_by_risk_table": risk.is_some_and(|known| known.decision == Decision::Deny),
            "rollback_contract": policy.map_or_else(String::new, |known| known.rollback_contract),
            // An operator's request cannot promote an action type, so it follows the catalog.
            "mode": super::forseti::mode_of(tx, text(&park, "action_type")).await?,
        });
        let id = text(&park, "approval_id");
        let checks = text(&park, "checks");
        if decision.is_none() && checks.is_empty() && expires_s > tx.now_s {
            if text(&request, "mode") == "enforce" && request["denied_by_risk_table"] != true {
                check_first(tx, id, &request).await?;
            } else {
                note_on_question(tx, id, &json!({"checks": CHECKS_NOT_NEEDED})).await?;
            }
            continue;
        }
        let approves = decision.as_ref().is_some_and(|known| {
            matches!(text(known, "decision").to_ascii_lowercase().as_str(), "approve" | "approved")
        });
        if checks == CHECKS_RUN && approves && expires_s > tx.now_s {
            let known = decision.unwrap_or(Value::Null);
            ask_again(tx, id, &known, "The checks before the approval are not done yet.").await?;
            continue;
        }
        if let Some(answer) = answer_of(tx, id, &request, decision, expires_s).await? {
            decided(tx, id, &request, &answer).await?;
        }
    }
    Ok(())
}

/// Stores an alert for the console and the configured channels, and records the handoff.
async fn tell_people(
    tx: &mut AgentTx<'_>,
    event: &AgentEvent,
    severity: &str,
    title: String,
    detail: &str,
) -> Result<String, String> {
    let resource = event.text("resource_ref");
    let alert = OperationalAlertEvent {
        source: String::from("agents"),
        alert_kind: event.topic.replace("object.", "agent_").replace('-', "_"),
        severity: AlertSeverity::parse_lossy(severity),
        subscription_id: resource.split('/').next().unwrap_or("agents").to_string(),
        resource_id: resource.to_string(),
        title: title.clone(),
        summary: detail.to_string(),
        recommended_guard: None,
        evidence_digest: format!("agent-event:{}", event.seq),
        observed_at: event.emitted_at.clone(),
    };
    let alert_id = digest(&format!("agent-alert:{}", event.idempotency_key))[..16].to_string();
    tx.sql(&build_operational_alert_persist_sql(&alert_id, &alert)).await?;
    enqueue_finding_deliveries(tx.client, &alert_id, &alert).await.map_err(String::from)?;
    let payload = json!({
        "alert_id": alert_id, "title": title, "severity": severity, "reason": detail,
        "resource_ref": resource, "cause_topic": event.topic,
    });
    let key = format!("handoff:{}:{}", event.topic, event.idempotency_key);
    tx.publish(follow_up(event, topic::HANDOFF_ESCALATION, key, payload)).await?;
    Ok(alert_id)
}

/// Adds a repeated event to the message that people already have.
async fn count_on_alert(tx: &mut AgentTx<'_>, alert_id: &str, count: i64) -> Result<(), String> {
    tx.sql(&format!(
        "UPDATE state_kv SET value = value || jsonb_build_object('occurrences', {count}), \
         updated_at = clock_timestamp() WHERE key = {}",
        pg_quote_literal(&format!("runtime:operational-alert:{alert_id}"))
    ))
    .await
    .map(|_| ())
}

/// Whether an alert is still open that is at least as severe.
async fn has_open_alert(tx: &mut AgentTx<'_>, alert_id: &str, severity: &str) -> Result<bool, String> {
    let open = tx
        .sql(&format!(
            "SELECT 1 FROM state_kv WHERE key = {} AND value->>'severity' IN ({}, 'critical') \
               AND COALESCE(value->>'state', 'open') IN ('open', 'acknowledged')",
            pg_quote_literal(&format!("runtime:operational-alert:{alert_id}")),
            pg_quote_literal(severity),
        ))
        .await?;
    Ok(!open.is_empty())
}

/// The titles of the alerts about an objective that an owner set, with the records that Heimdall keeps.
const MISSED_OBJECTIVES: [(&str, &str); 4] = [
    ("The newest backup is older than the objective", "rpo:"),
    ("A service answers slower than its objective", "lat:"),
    ("A service has more errors than its objective allows", "slo:"),
    ("An incident lasts longer than its objective", "rto:"),
];

fn missed_objective(rule_id: &str) -> Option<(&'static str, &'static str)> {
    let symptom = rule_id.strip_prefix("signal.anomaly.")?;
    if symptom == "recovery_point_too_old" {
        return Some(MISSED_OBJECTIVES[0]);
    }
    if symptom == "recovery_takes_too_long" {
        return Some(MISSED_OBJECTIVES[3]);
    }
    let metric = symptom.strip_suffix("_slo_burn").or_else(|| symptom.strip_suffix("_slo_used_up"))?;
    let slow = fdai_agents::objective::RESPONSE_TIMES.contains(&metric);
    Some(MISSED_OBJECTIVES[if slow { 1 } else { 2 }])
}

/// People hear of a missed objective once. While their alert is open, only a more severe miss is news.
async fn tell_missed_objective(tx: &mut AgentTx<'_>, event: &AgentEvent, title: &str) -> Result<(), String> {
    let severity = event.text("severity");
    let open = tx
        .sql(&format!(
            "SELECT value->>'alert_id', COALESCE(value->>'occurrences', '1') FROM state_kv \
             WHERE key LIKE 'runtime:operational-alert:%' AND value->>'category' = 'agent_verdict' \
               AND value->>'vector' = {} AND value->>'resource' = {} \
               AND value->>'severity' IN ({}, 'high', 'critical') \
               AND COALESCE(value->>'state', 'open') IN ('open', 'acknowledged') LIMIT 1",
            pg_quote_literal(title),
            pg_quote_literal(event.text("resource_ref")),
            pg_quote_literal(severity),
        ))
        .await?;
    if let Some(row) = open.first() {
        let count = cell(row, 1).parse::<i64>().unwrap_or(1) + 1;
        return count_on_alert(tx, cell(row, 0), count).await;
    }
    tell_people(tx, event, severity, title.to_string(), event.text("reason")).await.map(|_| ())
}

/// The condition in SQL that ends the alert about an objective: the owner removed the objective, or it is
/// met again. Without a measurement, nobody knows, so the alert stays.
fn objective_is_over_sql() -> String {
    let titles: Vec<String> = MISSED_OBJECTIVES
        .iter()
        .map(|(title, prefix)| format!("WHEN {} THEN '{prefix}'", pg_quote_literal(title)))
        .collect();
    let prefix = format!("CASE alert.value->>'vector' {} END", titles.join(" "));
    format!(
        "(alert.value->>'category' = 'agent_verdict' AND {prefix} IS NOT NULL AND NOT EXISTS ( \
           SELECT 1 FROM agent_state known JOIN state_kv goal ON goal.key = 'agents:' || known.key \
           WHERE known.agent = 'Heimdall' AND known.key = {prefix} || (alert.value->>'resource') \
             AND known.value->>'state' <> 'kept'))"
    )
}

/// Closes the messages about a signal, because the agents can act on it now.
async fn close_alerts(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    for (key, told) in tx.states(&format!("told:{}|", event.text("rule_id")), 200).await? {
        let resolve = crate::operational_alert_dispatcher::build_operational_alert_resolve_sql(
            text(&told, "alert_id"),
            &event.emitted_at,
        );
        if let Some(resolve) = resolve {
            tx.sql(&resolve).await?;
        }
        tx.delete_state(&key).await?;
    }
    Ok(())
}

/// Ends the alerts about the earlier state of an agent.
async fn end_health_alerts(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    let about = pg_quote_literal(&format!("Agent {} is ", event.text("agent")));
    let open = tx
        .sql(&format!(
            "SELECT value->>'alert_id' FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' \
               AND value->>'category' = 'agent_agent_health' AND starts_with(value->>'vector', {about}) \
               AND COALESCE(value->>'state', 'open') <> 'resolved'"
        ))
        .await?;
    for row in &open {
        let resolve = crate::operational_alert_dispatcher::build_operational_alert_resolve_sql(
            cell(row, 0),
            &event.emitted_at,
        );
        if let Some(resolve) = resolve {
            tx.sql(&resolve).await?;
        }
    }
    Ok(())
}

/// True while the collector that measured this problem has an open alert about it. A second message
/// about the same problem says nothing new. When the collector could not store its alert, there is
/// none, and the agents tell people.
async fn collector_told_people(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<bool, String> {
    let alert_kind = match event.text("rule_id").strip_prefix("signal.anomaly.") {
        Some(super::super::LOG_ERROR_BURST) => "log_error_burst",
        Some(super::super::METRIC_STRESS) => "metric_stress_critical",
        _ => return Ok(false),
    };
    let open = tx
        .sql(&format!(
            "SELECT 1 FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' \
               AND value->>'surface' = 'azure_log_observer' AND value->>'category' = '{alert_kind}' \
               AND value->>'resource' = {} \
               AND COALESCE(value->>'state', 'open') IN ('open', 'acknowledged') LIMIT 1",
            pg_quote_literal(event.text("resource_ref"))
        ))
        .await?;
    Ok(!open.is_empty())
}

/// Ends the alerts whose subject is over: the finding is closed or went away with its resource, or
/// the agent works again or has another state now.
///
/// Alerts of an older version name no finding. Such an alert ends only when its rule and resource
/// have a closed finding and no open one, or when the resource is gone.
///
/// The collectors see nothing more of a deleted resource, so its alert about a state that lasts ends
/// after a day outside the inventory. A new resource can be missing there for some minutes.
///
/// An alert that a person promoted belongs to its incident, which ends on its own evidence.
async fn end_settled_alerts(tx: &mut AgentTx<'_>) -> Result<(), String> {
    let sql = format!(
        "WITH ended AS (UPDATE state_kv AS alert SET updated_at = clock_timestamp(), \
             value = alert.value || jsonb_build_object('state', 'resolved', 'resolved_at', \
               to_char(to_timestamp({now}) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')) \
           WHERE alert.key LIKE 'runtime:operational-alert:%' \
             AND COALESCE(alert.value->>'state', 'open') IN ('open', 'acknowledged') \
             AND COALESCE(alert.value->>'disposition', '') <> 'promoted' \
             AND ((starts_with(alert.value->>'evidence_digest', 'finding:') \
                 AND substr(alert.value->>'evidence_digest', 9) NOT IN ( \
                   SELECT found.id::text FROM ontology_finding found WHERE found.state = 'open')) \
               OR (alert.value->>'evidence_digest' ~ '^(posture|opa):' \
                 AND NOT EXISTS (SELECT 1 FROM ontology_finding found \
                   WHERE found.resource_ref = alert.value->>'resource' \
                     AND found.rule_id = alert.value->>'recommended_guard' AND found.state = 'open') \
                 AND (EXISTS (SELECT 1 FROM ontology_finding found \
                     WHERE found.resource_ref = alert.value->>'resource' \
                       AND found.rule_id = alert.value->>'recommended_guard') \
                   OR NOT EXISTS (SELECT 1 FROM ontology_resource known \
                     WHERE known.id = alert.value->>'resource'))) \
               OR (alert.value->>'category' IN ('metric_stress_critical', 'resource_health_unavailable', 'resource_health_degraded') \
                 AND alert.value->>'surface' IN ('azure_log_observer', 'observation_campaign_collectors') \
                 AND alert.value->>'resource' NOT LIKE '%/resource-health/%' \
                 AND alert.updated_at < to_timestamp({now}) - interval '1 day' \
                 AND NOT EXISTS (SELECT 1 FROM ontology_resource known \
                   WHERE known.id = alert.value->>'resource')) \
               OR (alert.value->>'category' = 'agent_agent_health' \
                 AND NOT EXISTS (SELECT 1 FROM agent_state health \
                   WHERE health.agent = 'Heimdall' AND starts_with(health.key, 'health:') \
                     AND health.value->>'state' <> 'active' \
                     AND alert.value->>'vector' = \
                       'Agent ' || substr(health.key, 8) || ' is ' || (health.value->>'state'))) \
               OR {objective_is_over}) \
           RETURNING alert.value->>'alert_id' AS id) \
         SELECT pg_notify({channel}, jsonb_build_object('alert_id', id, 'state', 'resolved')::text) FROM ended",
        now = tx.now_s,
        objective_is_over = objective_is_over_sql(),
        channel = pg_quote_literal(crate::operational_alert_dispatcher::OPERATIONAL_ALERT_NOTIFY_CHANNEL),
    );
    tx.sql(&sql).await.map(|_| ())
}

/// Announces a severe new finding once. A finding that is judged again is not news.
async fn announce_finding(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    let severity = AlertSeverity::parse_lossy(event.text("severity"));
    if event.text("kind") != "resource_verdict"
        || !event.text("round").is_empty()
        || severity < AlertSeverity::High
    {
        return Ok(());
    }
    let (resource, rule) = (event.text("resource_ref"), event.text("rule_id"));
    let title = match event.text("rule_title") {
        "" => rule,
        title => title,
    };
    let alert = OperationalAlertEvent {
        source: match event.text("source_provider") {
            "" => String::from("pantheon_forseti_opa"),
            provider => provider.to_string(),
        },
        alert_kind: match event.text("alert_kind") {
            "" => String::from("forseti_opa_violation"),
            kind => kind.to_string(),
        },
        severity,
        subscription_id: resource.split('/').next().unwrap_or("agents").to_string(),
        resource_id: resource.to_string(),
        title: title.to_string(),
        summary: event.text("observation").to_string(),
        recommended_guard: Some(rule.to_string()),
        evidence_digest: format!("finding:{}", event.text("finding_id")),
        observed_at: event.emitted_at.clone(),
    };
    let alert_id = digest(&format!("forseti-finding:{}", event.text("finding_id")))[..16].to_string();
    tx.sql(&build_operational_alert_persist_sql(&alert_id, &alert)).await?;
    enqueue_finding_deliveries(tx.client, &alert_id, &alert).await.map_err(String::from)?;
    crate::operational_alert_dispatcher::record_committed_finding_alert(alert_id, alert);
    Ok(())
}

pub(super) async fn bragi(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    match event.topic.as_str() {
        topic::VERDICT => {
            if !event.text("finding_id").is_empty() {
                return announce_finding(tx, event).await;
            }
            if event.text("kind") == "handover_review" {
                // Somebody asked for this review, so every result is an answer.
                let title = format!("Handover review: {}", event.text("result"));
                let severity = event.text("severity");
                return tell_people(tx, event, severity, title, event.text("reason")).await.map(|_| ());
            }
            // An owner who sets an objective asks to be told, however severe the miss is.
            if let Some((title, _)) = missed_objective(event.text("rule_id")) {
                return tell_missed_objective(tx, event, title).await;
            }
            let unresolved = event.text("route") == "abstain";
            if !unresolved || !matches!(event.text("severity"), "critical" | "high") {
                return Ok(());
            }
            if collector_told_people(tx, event).await? {
                return Ok(());
            }
            // One message for each problem and hour, and for each person whose actions raise
            // security events. The audit chain still has every event.
            let who = event.text("initiator");
            let about = if who.is_empty() { event.text("resource_ref") } else { who };
            let told = if who.is_empty() {
                format!("told:{}|{about}", event.text("rule_id"))
            } else {
                format!("told:{}|{about}", event.text("severity"))
            };
            if let Some(mut last) = tx.state(&told).await? {
                // A problem of a resource is told again only after people closed its alert, or when it got worse.
                let is_open = who.is_empty() && has_open_alert(tx, text(&last, "alert_id"), event.text("severity")).await?;
                if is_open || last["at_s"].as_i64().unwrap_or(0) + 3600 > tx.now_s {
                    let count = last["count"].as_i64().unwrap_or(1) + 1;
                    last["count"] = json!(count);
                    tx.set_state(&told, &last).await?;
                    return count_on_alert(tx, text(&last, "alert_id"), count).await;
                }
            }
            let title = match who {
                "" => format!("The agents need help: {}", event.text("rule_id")),
                who => format!("Security events by {who}: {}", event.text("rule_id")),
            };
            let alert_id =
                tell_people(tx, event, event.text("severity"), title, event.text("reason")).await?;
            let told_now = json!({"at_s": tx.now_s, "count": 1, "alert_id": alert_id});
            tx.set_state(&told, &told_now).await
        }
        topic::AGENT_HEALTH => {
            // An agent has one state at a time, so the alert about its last one is over.
            end_health_alerts(tx, event).await?;
            if event.text("state") == "active" {
                return Ok(());
            }
            let title = format!("Agent {} is {}", event.text("agent"), event.text("state"));
            let severity =
                if event.text("state") == "slower_than_usual" { "medium" } else { "high" };
            tell_people(tx, event, severity, title, event.text("reason")).await.map(|_| ())
        }
        topic::ISSUE => {
            let title = event.text("title").to_string();
            tell_people(tx, event, event.text("severity"), title, event.text("detail"))
                .await
                .map(|_| ())
        }
        topic::PORTFOLIO_REVIEW => {
            let title = String::from("Weekly review of the agents");
            tell_people(tx, event, "low", title, event.text("reason")).await.map(|_| ())
        }
        topic::RULE => {
            let title = if event.text("state") == "withdrawn" && !event.text("actor").is_empty() {
                format!("{} turned off the learned rule {}", event.text("actor"), event.text("rule_id"))
            } else if event.text("kind") == "signal_action" {
                close_alerts(tx, event).await?;
                format!("{} now proposes {}", event.text("rule_id"), event.text("action_type"))
            } else {
                format!("Learned rule {} is {}", event.text("rule_id"), event.text("state"))
            };
            tell_people(tx, event, "low", title, event.text("reason")).await.map(|_| ())
        }
        _ => unexpected(event),
    }
}

/// Reports finished conversation turns to the learning agents. It never copies what people wrote.
pub(super) async fn bragi_tick(tx: &mut AgentTx<'_>) -> Result<(), String> {
    end_settled_alerts(tx).await?;
    super::settled_signals::end_settled_signals(tx).await?;
    let cursor = tx.state("turn-cursor").await?;
    let after = cursor.as_ref().map_or("", |cursor| text(cursor, "at")).to_string();
    if after.is_empty() {
        let now = tx.sql("SELECT clock_timestamp()::text").await?;
        let now = now.first().map_or("", |row| cell(row, 0)).to_string();
        return tx.set_state("turn-cursor", &json!({"at": now})).await;
    }
    let turns = tx
        .sql(&format!(
            "SELECT recorded_at::text, md5(principal_id || '|' || conversation_id), turn_id, \
               turn_index, role FROM conversation_turn \
             WHERE recorded_at > {}::timestamptz ORDER BY recorded_at, turn_id LIMIT 200",
            pg_quote_literal(&after)
        ))
        .await?;
    for row in &turns {
        let conversation = cell(row, 1);
        let base = json!({"conversation_ref": conversation, "at": cell(row, 0)});
        if cell(row, 3) == "0" {
            let key = format!("conversation:{conversation}");
            tx.publish(NewEvent::new(topic::CONVERSATION, conversation, key, base.clone())).await?;
        }
        let mut turn = base;
        turn["role"] = json!(cell(row, 4));
        turn["turn_index"] = json!(cell(row, 3).parse::<i64>().unwrap_or(0));
        let key = format!("turn:{conversation}:{}", cell(row, 2));
        tx.publish(NewEvent::new(topic::TURN, conversation, key, turn)).await?;
    }
    if let Some(row) = turns.last() {
        tx.set_state("turn-cursor", &json!({"at": cell(row, 0)})).await?;
    }
    let reviews = tx
        .sql(&format!(
            "SELECT review_id, state, array_to_json(reasons)::text, COALESCE(proposal_kind, '') \
             FROM post_turn_review WHERE updated_at > {}::timestamptz - interval '1 minute' \
             ORDER BY updated_at LIMIT 200",
            pg_quote_literal(&after)
        ))
        .await?;
    for row in &reviews {
        let id = digest(cell(row, 0));
        let payload = json!({
            "review_ref": id, "state": cell(row, 1), "proposal_kind": cell(row, 3),
            "reasons": serde_json::from_str::<Value>(cell(row, 2)).unwrap_or(Value::Null),
        });
        let key = format!("review:{id}:{}", cell(row, 1));
        tx.publish(NewEvent::new(topic::POST_TURN_REVIEW, id, key, payload)).await?;
    }
    Ok(())
}
