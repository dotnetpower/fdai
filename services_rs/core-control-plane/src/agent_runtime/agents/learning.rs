// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The learning loop: Muninn closes cases, Norns finds patterns, Mimir reviews rule changes.
//!
//! No agent changes a rule alone. Norns proposes, Mimir checks, a person activates, and Forseti
//! then judges with the new knowledge.

use super::*;
use fdai_agents::judge::{judge, ActionPolicy, Grounds, LearnedEffect, Route};
use fdai_agents::learn::{review_candidate, Experience, Outcome, MIN_SETTLED_FORECASTS};
use fdai_agents::promotion;
use fdai_agents::spec::topic;
use fdai_http_runtime::pg_adapter::PgWireClient;
use fdai_http_runtime::serde_json::{self, json};

pub(super) async fn muninn(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    match event.topic.as_str() {
        topic::AUDIT_ENTRY => {
            // A case closes only after its last step is in the audit chain.
            let run = &event.payload["subject"];
            if event.text("topic") != topic::ACTION_RUN {
                return Ok(());
            }
            match Outcome::of_run(text(run, "state")) {
                Some(outcome) => close_case(tx, event, run, outcome).await,
                None => Ok(()),
            }
        }
        topic::CONVERSATION | topic::TURN => {
            let key = format!("conversation:{}", event.correlation_id);
            let mut known = tx.state(&key).await?.unwrap_or_else(|| json!({"turns": 0}));
            if event.topic == topic::TURN {
                known["turns"] = json!(known["turns"].as_u64().unwrap_or(0) + 1);
            }
            known["last_seq"] = json!(event.seq);
            tx.set_state(&key, &known).await
        }
        _ => unexpected(event),
    }
}

async fn close_case(
    tx: &mut AgentTx<'_>,
    event: &AgentEvent,
    run: &Value,
    outcome: Outcome,
) -> Result<(), String> {
    let case_id = short_id("case", text(run, "run_id"));
    let correlation = pg_quote_literal(&event.correlation_id);
    let steps = tx
        .sql(&format!(
            "SELECT jsonb_agg(jsonb_build_object('seq', seq, 'topic', topic, \
               'agent', publisher, 'state', payload->>'state', 'route', payload->>'route') \
               ORDER BY seq)::text \
             FROM (SELECT * FROM agent_event WHERE (correlation_id = {correlation} \
                 OR seq IN (SELECT (payload->'change_signal'->>'seq')::bigint FROM agent_event \
                   WHERE correlation_id = {correlation} AND payload ? 'change_signal')) \
               AND topic <> '{}' ORDER BY seq DESC LIMIT 200) AS step",
            topic::AUDIT_ENTRY
        ))
        .await?;
    let steps: Value = steps
        .first()
        .and_then(|row| serde_json::from_str(cell(row, 0)).ok())
        .unwrap_or(Value::Null);
    let predicted = tx
        .sql(&format!(
            "SELECT payload->>'confidence' FROM agent_event WHERE correlation_id = {correlation} \
               AND topic = '{}' ORDER BY seq DESC LIMIT 1",
            topic::PROSPECTIVE_LINEAGE
        ))
        .await?;
    let predicted = predicted.first().and_then(|row| cell(row, 0).parse::<f64>().ok());
    let case = json!({
        "kind": "case",
        "case_id": case_id,
        "run_id": run["run_id"],
        "outcome": outcome.as_str(),
        "run_state": run["state"],
        "person_decided": !text(run, "approver").is_empty(),
        "predicted_confidence": predicted,
        "rule_id": run["rule_id"],
        "action_type": run["action_type"],
        "severity": run["severity"],
        "resource_ref": run["resource_ref"],
        "resource_type": run["resource_type"],
        "mode": run["mode"],
        "reason": run["reason"],
        "audit_seq": event.payload["audit_seq"],
        "steps": steps,
    });
    let manifest = case.to_string();
    let hash = digest(&manifest);
    let label = pg_quote_literal(outcome.as_str());
    let id = pg_quote_literal(&case_id);
    tx.sql(&format!(
        "WITH added AS ( \
           INSERT INTO case_history (case_id, kind, correlation_id, purpose, \
             access_scope_digest, latest_revision, latest_manifest_digest, state_revision, \
             outcome_label, retention_until, deletion_due_at, legal_hold, \
             deletion_storage_refs, created_at, updated_at, metadata) \
           VALUES ({id}, 'action', {correlation}, 'agent_learning', '{scope}', 1, '{hash}', 1, \
             {label}, now() + interval '400 days', now() + interval '430 days', false, \
             ARRAY[]::text[], now(), now(), {case}::jsonb) \
           ON CONFLICT (case_id) DO NOTHING RETURNING case_id) \
         INSERT INTO case_history_revision (case_id, revision, manifest_digest, \
           source_set_digest, storage_ref, artifact_size, outcome_label, event_time_cutoff, \
           created_by_agent, sealed_at, metadata) \
         SELECT case_id, 1, '{hash}', '{hash}', 'agent-event/' || case_id, {size}, {label}, now(), \
           'Muninn', now(), '{{}}'::jsonb FROM added",
        scope = digest("agent_learning"),
        case = super::super::store::json_literal(&case),
        size = manifest.len(),
    ))
    .await?;
    tx.publish(follow_up(event, topic::CONTEXT_INDEX, format!("case:{case_id}"), case))
        .await
        .map(|_| ())
}

/// Takes one snapshot of the whole system each hour, and removes events that nobody needs.
pub(super) async fn muninn_tick(tx: &mut AgentTx<'_>) -> Result<(), String> {
    super::super::store::delete_expired(tx.client).await?;
    super::run_records::copy(tx).await?;
    super::object_checks::daily(tx).await?;
    let hour = tx.now_s / 3600;
    let last = tx.state("snapshot").await?.and_then(|value| value["hour"].as_i64());
    if last == Some(hour) {
        return Ok(());
    }
    let rows = tx
        .sql(
            "SELECT jsonb_build_object( \
               'open_findings', (SELECT count(*) FROM ontology_finding WHERE state = 'open'), \
               'resources', (SELECT count(*) FROM ontology_resource WHERE object_type = 'Resource'), \
               'open_runs', (SELECT count(*) FROM agent_state WHERE agent = 'Thor' \
                 AND starts_with(key, 'finding:')), \
               'closed_cases', (SELECT count(*) FROM case_history \
                 WHERE purpose = 'agent_learning'), \
               'learned_rules', (SELECT count(*) FROM agent_state WHERE agent = 'Forseti' \
                 AND starts_with(key, 'learned:')))::text",
        )
        .await?;
    let mut snapshot: Value = rows
        .first()
        .and_then(|row| serde_json::from_str(cell(row, 0)).ok())
        .ok_or_else(|| String::from("snapshot_invalid"))?;
    snapshot["hour"] = json!(hour);
    tx.set_state("snapshot", &snapshot).await?;
    let key = format!("snapshot:{hour}");
    tx.publish(NewEvent::new(topic::STATE_SNAPSHOT, "system-state", key, snapshot))
        .await
        .map(|_| ())
}

pub(super) async fn norns(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    match event.topic.as_str() {
        topic::CONTEXT_INDEX => learn_from_case(tx, event).await,
        topic::AUDIT_ENTRY => learn_from_unsolved(tx, event).await,
        topic::FORECAST_OUTCOME => learn_from_forecast(tx, event).await,
        topic::APPROVAL => {
            // A person refused the proposal, so ask again only after twice as much evidence.
            if event.text("subject") != "policy" || event.text("decision") == "approved" {
                return Ok(());
            }
            let key = format!("experience:{}|{}", event.text("rule_id"), event.text("action_type"));
            let Some(mut known) = tx.state(&key).await? else {
                return Ok(());
            };
            let total = known["total"].as_u64().unwrap_or(0);
            known["quiet_until_total"] = json!(total * 2);
            known["proposed"] = Value::Null;
            tx.set_state(&key, &known).await
        }
        topic::POST_TURN_REVIEW => {
            for reason in event.payload["reasons"].as_array().into_iter().flatten() {
                let Some(reason) = reason.as_str() else { continue };
                let key = format!("review:{reason}");
                let count =
                    tx.state(&key).await?.and_then(|v| v["count"].as_u64()).unwrap_or(0) + 1;
                tx.set_state(&key, &json!({"count": count})).await?;
                if matches!(count, 5 | 25 | 125) {
                    let payload = json!({
                        "kind": "conversation_quality", "reason": reason, "count": count,
                    });
                    let id = format!("pattern:review:{reason}:{count}");
                    tx.publish(follow_up(event, topic::PATTERN, id, payload)).await?;
                }
            }
            Ok(())
        }
        _ => unexpected(event),
    }
}

async fn learn_from_case(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    let outcome: Option<Outcome> =
        serde_json::from_value(event.payload["outcome"].clone()).ok();
    let (rule, action) = (event.text("rule_id"), event.text("action_type"));
    let Some(outcome) = outcome.filter(|_| !rule.is_empty() && !action.is_empty()) else {
        return Ok(());
    };
    // A rehearsal tests the undo and not the rule. A missing role tells nothing about the rule either.
    let (reason, no_role) = (event.text("reason"), "_refused:azure_403:");
    if rule == UNDO_REHEARSAL || (outcome == Outcome::Failed && reason.contains(no_role)) {
        return Ok(());
    }
    let key = format!("experience:{rule}|{action}");
    let mut known = tx.state(&key).await?.unwrap_or_else(|| json!({}));
    let mut experience: Experience =
        serde_json::from_value(known["experience"].clone()).unwrap_or_default();
    if !experience.add(outcome, event.text("case_id"), event.flag("person_decided")) {
        return Ok(());
    }
    known["experience"] = json!(experience);
    known["total"] = json!(experience.total());
    let quiet = known["quiet_until_total"].as_u64().unwrap_or(0);
    let effect = experience.proposal().filter(|_| u64::from(experience.total()) >= quiet);
    let Some(effect) = effect.filter(|effect| known["proposed"] != json!(effect)) else {
        return tx.set_state(&key, &known).await;
    };
    known["proposed"] = json!(effect);
    tx.set_state(&key, &known).await?;
    let id = short_id("candidate", &format!("{rule}|{action}|{}", experience.total()));
    let candidate = json!({
        "kind": "adjust_rule", "candidate_id": id, "rule_id": rule, "action_type": action,
        "effect": effect, "severity": event.text("severity"), "experience": experience,
        "reason": format!(
            "{} of {} cases: {} agreed or worked, {} refused, {} failed",
            rule, experience.total(), experience.succeeded + experience.agreed_in_shadow,
            experience.rejected, experience.failed
        ),
    });
    // The rule has its own situation, apart from the last case that completed the evidence.
    for (topic, prefix) in [(topic::PATTERN, "pattern"), (topic::RULE_CANDIDATE, "candidate")] {
        let event = NewEvent::new(topic, id.clone(), format!("{prefix}:{id}"), candidate.clone());
        tx.publish(event).await?;
    }
    Ok(())
}

/// The rule of the changes that only show whether an undo works.
pub(super) const UNDO_REHEARSAL: &str = "signal.undo-rehearsal";
/// The rule of the signals that one kind of forecast sends.
pub(super) const FORECAST_RULE: &str = "signal.forecast.";
const FORECAST_ACCURACY: &str = "forecast_accuracy";

/// The settled forecasts of one kind that are still in the event log, oldest first.
///
/// Heimdall settles a forecast as `prevented` when FDAI changed the resource in between, and such an
/// outcome does not count. Older events say `wrong` for this case, so the query leaves them out.
async fn settled_forecasts(tx: &mut AgentTx<'_>, concept: &str) -> Result<Experience, String> {
    let rows = tx
        .sql(&format!(
            "SELECT settled.payload->>'outcome', settled.idempotency_key FROM agent_event settled \
             WHERE settled.topic = '{outcome}' AND settled.publisher = 'Heimdall' \
               AND settled.payload->>'concept' = {concept} \
               AND NOT (settled.payload->>'outcome' = 'wrong' AND EXISTS ( \
                 SELECT 1 FROM agent_event run WHERE run.topic = '{run}' \
                   AND run.payload->>'state' = 'executed' \
                   AND run.payload->>'resource_ref' = settled.payload->>'resource_ref' \
                   AND run.seq < settled.seq AND run.seq > (SELECT max(made.seq) \
                     FROM agent_event made WHERE made.topic = '{forecast}' \
                       AND made.payload->>'resource_ref' = settled.payload->>'resource_ref' \
                       AND made.payload->>'concept' = {concept} AND made.seq < settled.seq))) \
             ORDER BY settled.seq",
            outcome = topic::FORECAST_OUTCOME,
            run = topic::ACTION_RUN,
            forecast = topic::FORECAST,
            concept = pg_quote_literal(concept),
        ))
        .await?;
    let mut settled = Experience::default();
    for row in &rows {
        let outcome = match cell(row, 0) {
            "correct" => Outcome::Succeeded,
            "wrong" => Outcome::Failed,
            _ => continue,
        };
        settled.add(outcome, cell(row, 1), false);
    }
    Ok(settled)
}

/// Compares the forecasts of one kind with what happened. When too many were wrong, Norns proposes
/// that a person decides about every change that starts from such a forecast.
async fn learn_from_forecast(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    let concept = event.text("concept");
    if concept.is_empty() || event.text("outcome") == "prevented" {
        return Ok(());
    }
    let settled = settled_forecasts(tx, concept).await?;
    let rule = format!("{FORECAST_RULE}{concept}");
    let key = format!("experience:{rule}|");
    let mut known = tx.state(&key).await?.unwrap_or_else(|| json!({}));
    let total = known["total"].as_u64().unwrap_or(0) + 1;
    known["experience"] = json!(settled);
    known["total"] = json!(total);
    known["too_few"] = json!(settled.total() < MIN_SETTLED_FORECASTS);
    let quiet = known["quiet_until_total"].as_u64().unwrap_or(0);
    let effect = settled.forecast_proposal().filter(|_| total >= quiet);
    let Some(effect) = effect.filter(|effect| known["proposed"] != json!(effect)) else {
        return tx.set_state(&key, &known).await;
    };
    known["proposed"] = json!(effect);
    tx.set_state(&key, &known).await?;
    let id = short_id("candidate", &format!("{rule}||{total}"));
    let candidate = json!({
        "kind": FORECAST_ACCURACY, "candidate_id": id, "rule_id": rule, "action_type": "",
        "concept": concept, "effect": effect, "severity": "medium", "experience": settled,
        "reason": format!(
            "{} of {} forecasts of {concept} were wrong", settled.failed, settled.total()
        ),
    });
    for (topic, prefix) in [(topic::PATTERN, "pattern"), (topic::RULE_CANDIDATE, "candidate")] {
        let event = NewEvent::new(topic, id.clone(), format!("{prefix}:{id}"), candidate.clone());
        tx.publish(event).await?;
    }
    Ok(())
}

/// The same signal without any safe action, seen often, needs a new rule.
async fn learn_from_unsolved(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    let verdict = &event.payload["subject"];
    if text(verdict, "kind") == "judgment_self_test" && text(verdict, "cause") != "none" {
        let id = short_id("candidate", &event.correlation_id);
        let candidate = json!({
            "kind": "coherence_alert", "candidate_id": id, "rule_id": verdict["rule_id"],
            "cause": verdict["cause"], "evidence": verdict["examples"],
            "severity": verdict["severity"], "reason": verdict["reason"],
        });
        let event = NewEvent::new(topic::RULE_CANDIDATE, id.clone(), format!("candidate:{id}"), candidate);
        return tx.publish(event).await.map(|_| ());
    }
    if event.text("topic") != topic::VERDICT
        || text(verdict, "kind") != "resource_verdict"
        || text(verdict, "route") != "abstain"
        || !text(verdict, "finding_id").is_empty()
        || !text(verdict, "action_type").is_empty()
    {
        return Ok(());
    }
    let rule = text(verdict, "rule_id");
    let key = format!("unsolved:{rule}");
    let mut known = tx.state(&key).await?.unwrap_or_else(|| json!({"evidence": []}));
    if let Some(evidence) = known["evidence"].as_array_mut() {
        if evidence.len() < 25 && !evidence.iter().any(|id| id == &event.correlation_id) {
            evidence.push(json!(event.correlation_id));
        }
    }
    let enough = known["evidence"].as_array().is_some_and(|evidence| evidence.len() >= 5);
    let propose = enough && known["proposed"] != true;
    if propose {
        known["proposed"] = json!(true);
    }
    tx.set_state(&key, &known).await?;
    if !propose {
        return Ok(());
    }
    let id = short_id("candidate", &key);
    let candidate = json!({
        "kind": "new_rule", "candidate_id": id, "rule_id": rule,
        "severity": verdict["severity"], "resource_type": verdict["resource_type"],
        "evidence": known["evidence"], "reason": "a_repeated_signal_has_no_action",
    });
    let event = NewEvent::new(topic::RULE_CANDIDATE, id.clone(), format!("candidate:{id}"), candidate);
    tx.publish(event).await.map(|_| ())
}

pub(super) async fn mimir(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    match event.topic.as_str() {
        topic::ACTION_RUN => return_to_trial(tx, event).await,
        topic::RULE_CANDIDATE if event.text("kind") == "new_rule" => {
            let key = format!("build:{}", event.text("candidate_id"));
            let request = event.payload.clone();
            tx.publish(follow_up(event, topic::RULE_GENERATION_BUILD_REQUEST, key, request))
                .await
                .map(|_| ())
        }
        // A new release may judge differently. The same release must not, so a person looks.
        topic::RULE_CANDIDATE if event.text("kind") == "coherence_alert" => {
            let explained = event.text("cause") == "new_release";
            let state = if explained { "explained_by_new_release" } else { "needs_investigation" };
            policy(tx, event, state, event.text("reason"), Value::Null).await
        }
        topic::RULE_CANDIDATE => review(tx, event).await,
        topic::RULE_GENERATION_BUILD_REQUEST => {
            // A draft holds only what the evidence shows. A person writes the check and the action.
            let result = json!({
                "candidate_id": event.text("candidate_id"),
                "rule_id": event.text("rule_id"),
                "evidence": event.payload["evidence"],
                "draft": {
                    "id": event.text("rule_id"),
                    "resource_type": event.text("resource_type"),
                    "severity": event.text("severity"),
                    "missing": ["check_logic", "remediates"],
                },
            });
            let key = format!("built:{}", event.text("candidate_id"));
            tx.publish(follow_up(event, topic::RULE_GENERATION_BUILD_RESULT, key, result))
                .await
                .map(|_| ())
        }
        topic::RETRIEVAL_VALIDATION => {
            let state = if event.flag("valid") { "draft_needs_author" } else { "refused" };
            if event.flag("valid") {
                let draft = json!({
                    "rule_id": event.text("rule_id"), "evidence": event.payload["evidence_found"],
                    "resource_type": event.payload["draft"]["resource_type"],
                    "severity": event.payload["draft"]["severity"], "state": "waiting",
                    "created_at": event.emitted_at,
                });
                tx.set_state(&draft_key(event.text("candidate_id")), &draft).await?;
            }
            policy(tx, event, state, "", event.payload["draft"].clone()).await
        }
        topic::APPROVAL => {
            if event.text("subject") != "policy" {
                return Ok(());
            }
            if event.text("decision") != "approved" {
                return policy(tx, event, "rejected", event.text("reason"), Value::Null).await;
            }
            rule(tx, event, "active", &format!("Activated by {}", event.text("approver"))).await
        }
        topic::ISSUE => {
            // Trust that was learned ends with the first failure. A person can grant it again.
            let key = format!("active:{}|{}", event.text("rule_id"), event.text("action_type"));
            let relaxed = tx.state(&key).await?.is_some_and(|value| {
                value["effect"] == json!(LearnedEffect::AllowAuto)
            });
            if relaxed && event.text("cause_topic") == topic::ACTION_RUN {
                return rule(tx, event, "withdrawn", event.text("title")).await;
            }
            Ok(())
        }
        _ => unexpected(event),
    }
}

/// Returns an action to shadow mode at the first sign that one of its real changes went wrong, before
/// the change is undone. An owner can turn it on again, and the same change never takes it back twice.
async fn return_to_trial(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    let Some(cause) = promotion::went_wrong(&event.payload) else {
        return Ok(());
    };
    let (run, action) = (event.text("run_id"), event.text("action_type"));
    let seen = format!("returned:{run}");
    if tx.state(&seen).await?.is_some() {
        return Ok(());
    }
    tx.set_state(&seen, &json!({"at_s": tx.now_s, "action_type": action, "cause": cause})).await?;
    let returned = json!({"cause": cause, "resource_ref": event.text("resource_ref"), "run_id": run});
    let setting = json!({
        "action_type": action, "mode": "shadow", "actor": "FDAI", "reason": "",
        "promotion_kind": promotion::REGRESSION, "returned": returned,
    });
    let changed = tx
        .sql(&format!(
            "UPDATE state_kv SET value = {}::jsonb, updated_at = clock_timestamp() \
             WHERE key = {} AND value->>'mode' = 'enforce' RETURNING key",
            super::super::store::json_literal(&setting),
            pg_quote_literal(&super::forseti::mode_key(action)),
        ))
        .await?;
    if changed.is_empty() {
        return Ok(());
    }
    let state = "action_mode_returned";
    let payload = json!({
        "state": state, "action_kind": format!("governance.{state}"), "action_type": action,
        "mode": "shadow", "promotion_kind": promotion::REGRESSION, "cause": cause,
        "resource_ref": event.text("resource_ref"), "run_id": run,
    });
    tx.publish(follow_up(event, topic::POLICY, format!("returned:{run}"), payload)).await?;
    super::forseti::judge_again(tx.client, action, None, event.text("resource_ref"), &format!("returned-{run}")).await
}

async fn review(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    let experience: Experience = serde_json::from_value(event.payload["experience"].clone())
        .map_err(|_| String::from("candidate_evidence_invalid"))?;
    let effect: LearnedEffect = serde_json::from_value(event.payload["effect"].clone())
        .map_err(|_| String::from("candidate_effect_invalid"))?;
    let ids: Vec<String> = experience.evidence.iter().map(|id| pg_quote_literal(id)).collect();
    let ids = format!("ANY(ARRAY[{}]::text[])", ids.join(", "));
    // Mimir looks at the evidence itself and does not trust the count of Norns.
    let rows = tx
        .sql(&if event.text("kind") == FORECAST_ACCURACY {
            format!(
                "SELECT count(*) FROM agent_event WHERE topic = '{}' AND publisher = 'Heimdall' \
                   AND payload->>'concept' = {} AND idempotency_key = {ids}",
                topic::FORECAST_OUTCOME,
                pg_quote_literal(event.text("concept")),
            )
        } else {
            format!("SELECT count(*) FROM case_history WHERE case_id = {ids}")
        })
        .await?;
    let found = rows.first().and_then(|row| cell(row, 0).parse().ok()).unwrap_or(0);
    if let Err(reason) = review_candidate(effect, event.text("severity"), &experience, found) {
        return policy(tx, event, "refused", reason, Value::Null).await;
    }
    policy(tx, event, "waits_for_a_person", event.text("reason"), Value::Null).await?;
    let mut request = event.payload.clone();
    request["category"] = json!("learning");
    let (rule, action) = (event.text("rule_id"), event.text("action_type"));
    let replay = Replay { learned: Some(effect), action: None };
    request["what_if"] = what_if(tx.client, rule, Some(action).filter(|action| !action.is_empty()), &replay).await?;
    let key = format!("activate:{}", event.text("candidate_id"));
    tx.publish(follow_up(event, topic::POLICY_ACTIVATION_REQUEST, key, request)).await.map(|_| ())
}

pub(crate) fn draft_key(candidate: &str) -> String {
    format!("draft:{candidate}")
}

/// What would be different in a repeated judgment.
pub(crate) struct Replay {
    pub(crate) learned: Option<LearnedEffect>,
    /// Another action for the same problem.
    pub(crate) action: Option<ActionPolicy>,
}

/// Judges the latest verdicts of a rule again as if `replay` had been true. Nothing runs.
pub(crate) async fn what_if(
    client: &mut PgWireClient,
    rule: &str,
    action: Option<&str>,
    replay: &Replay,
) -> Result<Value, String> {
    let only = action.map_or_else(String::new, |action| {
        format!(" AND payload->>'action_type' = {}", pg_quote_literal(action))
    });
    let rows = client
        .simple_query(&format!(
            "SELECT (payload->'grounds')::text FROM agent_event WHERE topic = '{}' \
               AND payload->>'rule_id' = {}{only} AND payload ? 'grounds' \
             ORDER BY seq DESC LIMIT 200",
            topic::VERDICT,
            pg_quote_literal(rule),
        ))
        .await?
        .rows;
    let routes: Vec<Route> = rows
        .iter()
        .filter_map(|row| serde_json::from_str::<Grounds>(cell(row, 0)).ok())
        .map(|grounds| {
            let learned = replay.learned.or(grounds.learned);
            let action = replay.action.clone().or_else(|| grounds.action.clone());
            judge(&Grounds { learned, action, ..grounds }).route
        })
        .collect();
    let count = |route| routes.iter().filter(|known| **known == route).count();
    Ok(json!({
        "verdicts": routes.len(), "without_a_person": count(Route::Auto),
        "not_proposed": count(Route::Abstain) + count(Route::Deny), "with_a_person": count(Route::Hil),
    }))
}

async fn policy(
    tx: &mut AgentTx<'_>,
    event: &AgentEvent,
    state: &str,
    reason: &str,
    draft: Value,
) -> Result<(), String> {
    let id = event.text("candidate_id");
    let payload = json!({
        "candidate_id": id, "rule_id": event.text("rule_id"),
        "action_type": event.text("action_type"), "effect": event.payload["effect"],
        "state": state, "reason": reason, "draft": draft,
    });
    tx.publish(follow_up(event, topic::POLICY, format!("policy:{id}:{state}"), payload))
        .await
        .map(|_| ())
}

async fn rule(
    tx: &mut AgentTx<'_>,
    event: &AgentEvent,
    state: &str,
    reason: &str,
) -> Result<(), String> {
    let (rule, action) = (event.text("rule_id"), event.text("action_type"));
    let key = format!("active:{rule}|{action}");
    let payload = json!({
        "rule_id": rule, "action_type": action, "effect": event.payload["effect"],
        "state": state, "reason": reason, "candidate_id": event.text("candidate_id"),
    });
    if state == "active" {
        tx.set_state(&key, &payload).await?;
    } else {
        tx.delete_state(&key).await?;
    }
    // Ordered by rule, so a withdrawal never overtakes the activation.
    let event = NewEvent::new(
        topic::RULE,
        event.correlation_id.clone(),
        format!("rule:{}:{state}", event.idempotency_key),
        payload,
    )
    .ordered_by(format!("{rule}|{action}"));
    tx.publish(event).await.map(|_| ())
}
