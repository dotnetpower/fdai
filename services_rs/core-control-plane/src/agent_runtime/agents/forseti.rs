// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Forseti judges findings and signals. It decides what may happen, and never does it.

use super::*;
use fdai_agents::judge::{are_opposed, cost_direction, judge, ActionPolicy, Grounds, LearnedEffect, Route};
use fdai_agents::learn::with_forecast_trust;
use fdai_agents::readiness::Readiness;
use fdai_agents::risk::{self, RiskMatch, RiskTable};
use fdai_agents::similar::{solution, Case, Solution};
use fdai_agents::spec::topic;
use fdai_http_runtime::serde_json::{self, json};

const FINDINGS_PER_TICK: usize = 50;
/// A finding that cannot be judged this often waits for a person.
const ATTEMPTS_PER_FINDING: i64 = 5;
const CATALOG_KEY: &str = crate::catalog_materializer::ACTION_TYPE_LIST_KEY;
/// A proposal can conflict with another one for this long.
const PROPOSAL_LIFETIME_S: i64 = 24 * 3600;
const DAY_S: i64 = 24 * 3600;
/// The latest unusual cost of a scope counts for this long.
const COST_PEAK_LIFETIME_S: i64 = 7 * DAY_S;
const VERDICTS_PER_SELF_TEST: usize = 500;

pub(crate) fn mode_key(action_type: &str) -> String {
    format!("{}{action_type}", fdai_agents::promotion::MODE_KEY_PREFIX)
}

/// `enforce` only after an operator promoted the action type.
pub(super) async fn mode_of(tx: &mut AgentTx<'_>, action: &str) -> Result<&'static str, String> {
    let promoted = shared_setting(tx, &mode_key(action)).await?;
    Ok(if promoted.is_some_and(|value| value["mode"] == "enforce") { "enforce" } else { "shadow" })
}

/// What the catalog declares for an action type.
pub(super) async fn catalog_entry(
    tx: &mut AgentTx<'_>,
    name: &str,
) -> Result<Option<Value>, String> {
    if name.is_empty() {
        return Ok(None);
    }
    let rows = tx
        .sql(&format!(
            "SELECT entry::text FROM state_kv, \
               jsonb_array_elements(value->'action_types') AS entry \
             WHERE key = '{CATALOG_KEY}' AND entry->>'name' = {} LIMIT 1",
            pg_quote_literal(name)
        ))
        .await?;
    let read = |row: &Vec<Option<String>>| {
        serde_json::from_str(cell(row, 0)).map_err(|_| String::from("action_type_invalid"))
    };
    rows.first().map(read).transpose()
}

pub(super) async fn action_policy(
    tx: &mut AgentTx<'_>,
    name: &str,
    tier: &str,
) -> Result<Option<ActionPolicy>, String> {
    let Some(entry) = catalog_entry(tx, name).await? else {
        return Ok(None);
    };
    let enforced = mode_of(tx, name).await? == "enforce";
    Ok(ActionPolicy::from_catalog(&entry, enforced, tier))
}

const RISK_TABLE: &str = include_str!("../../../../../rule-catalog/risk-classification.yaml");

/// The risk table of this release.
fn risk_table() -> &'static Result<RiskTable, String> {
    static TABLE: std::sync::OnceLock<Result<RiskTable, String>> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        let table = crate::catalog_yaml::parse(RISK_TABLE).and_then(|table| RiskTable::from_catalog(&table));
        if let Err(error) = &table {
            eprintln!("[agents] The risk table is not usable, so two people decide every change: {error}");
        }
        table
    })
}

/// What the risk table says about this action on this resource, or `None` without a known action.
pub(super) async fn assess(
    tx: &mut AgentTx<'_>,
    action: &str,
    resource: &str,
    monthly_usd: Option<f64>,
) -> Result<Option<RiskMatch>, String> {
    let Some(entry) = catalog_entry(tx, action).await? else {
        return Ok(None);
    };
    // The tag of the resource group tells the environment. A resource that is no part of a group
    // counts as production.
    let group = resource.split_once("/providers/").map_or(resource, |(group, _)| group);
    let rows = tx
        .sql(&format!(
            "SELECT COALESCE(NULLIF(tags->>'fdai:env', ''), NULLIF(tags->>'environment', ''), \
               tags->>'Environment', '') \
             FROM (SELECT properties->'properties'->'tags' AS tags FROM ontology_resource \
               WHERE id = {} AND object_type = 'Resource') known",
            pg_quote_literal(group)
        ))
        .await?;
    let tag = rows.first().map_or("", |row| cell(row, 0));
    let facts = risk::facts(&entry, tag, monthly_usd);
    Ok(Some(match risk_table() {
        Ok(table) => table.classify(facts),
        Err(_) => RiskMatch::without_table(facts),
    }))
}

fn goal_of(category: &str) -> &'static str {
    match category {
        "reliability" | "resilience" | "backup" => "reliability",
        "cost" | "finops" => "cost",
        "capacity" | "performance" => "capacity",
        _ => "security",
    }
}

/// Remembers new and resolved findings in the transaction that stores them, so a restart cannot
/// separate a finding from its verdict. [`on_tick`] judges them.
pub(crate) async fn remember_findings(
    client: &mut fdai_http_runtime::pg_adapter::PgWireClient,
    findings: &[Value],
) -> Result<(), String> {
    for batch in findings.chunks(200) {
        let rows: Vec<String> = batch
            .iter()
            .map(|finding| {
                let key = format!("judge:{}:{}", text(finding, "finding_id"), text(finding, "change"));
                format!(
                    "('Forseti', {}, {}::jsonb)",
                    pg_quote_literal(&key),
                    super::super::store::json_literal(finding)
                )
            })
            .collect();
        client
            .simple_query(&format!(
                "INSERT INTO agent_state (agent, key, value) VALUES {} ON CONFLICT DO NOTHING",
                rows.join(", ")
            ))
            .await?;
    }
    if !findings.is_empty() {
        client
            .simple_query(
                "UPDATE agent_runtime SET next_tick_at = clock_timestamp() WHERE agent = 'Forseti'",
            )
            .await?;
    }
    Ok(())
}

pub(super) async fn on_tick(tx: &mut AgentTx<'_>) -> Result<u64, String> {
    super::log_destination::follow(tx).await?;
    let waiting = tx.states("judge:", FINDINGS_PER_TICK).await?;
    for (key, finding) in &waiting {
        tx.begin_part().await?;
        let judged = judge_finding(tx, finding).await;
        match tx.end_part(judged).await? {
            None => tx.delete_state(key).await?,
            Some(error) => not_judged(tx, key, finding, &error).await?,
        }
    }
    use_advice(tx).await?;
    test_own_judgment(tx).await?;
    let ended = end_findings_of_deleted_resources(tx).await?;
    Ok(if ended || waiting.len() == FINDINGS_PER_TICK { 0 } else { TICK_S })
}

/// The inventory removes the findings of a deleted resource without a word. Without this, the
/// change proposed for such a finding would wait for a person forever. Returns whether some ended.
async fn end_findings_of_deleted_resources(tx: &mut AgentTx<'_>) -> Result<bool, String> {
    let ended = tx
        .sql(&format!(
            "INSERT INTO agent_state (agent, key, value) \
             SELECT agent, 'judge:' || substr(key, 6) || ':resolved', value || \
               '{{\"change\": \"resolved\", \"severity\": \"low\", \"reason\": \"the_resource_was_deleted\"}}' \
             FROM agent_state WHERE agent = 'Forseti' AND starts_with(key, 'open:') \
               AND NOT EXISTS (SELECT 1 FROM ontology_finding f WHERE f.id::text = substr(key, 6)) \
             ORDER BY key LIMIT {FINDINGS_PER_TICK} ON CONFLICT DO NOTHING RETURNING key"
        ))
        .await?;
    Ok(!ended.is_empty())
}

/// Tries a finding again later, so that it does not stop the judgment of the others. After the last
/// attempt a person is told, and [`super::super::store::redrive`] can return it to the queue.
async fn not_judged(
    tx: &mut AgentTx<'_>,
    key: &str,
    finding: &Value,
    error: &str,
) -> Result<(), String> {
    let mut finding = finding.clone();
    let attempts = finding["attempts"].as_i64().unwrap_or(0) + 1;
    eprintln!("[agents] Forseti could not judge a finding ({attempts}): {error}");
    finding["attempts"] = json!(attempts);
    if attempts < ATTEMPTS_PER_FINDING {
        return tx.set_state(key, &finding).await;
    }
    tx.delete_state(key).await?;
    tx.set_state(&format!("un{key}"), &finding).await?;
    let payload = json!({
        "kind": "finding_not_judged", "rule_id": "signal.finding-not-judged", "route": "abstain",
        "severity": "high", "resource_ref": finding["resource_ref"],
        "reason": format!("{} could not be judged: {error}", text(&finding, "rule_id")),
    });
    let id = format!("not-judged:{key}:{}", tx.now_s);
    publish_verdict(tx, &id, &id, payload).await
}

/// Repeats the judgments of the last day once a day. The same grounds must give the same route.
async fn test_own_judgment(tx: &mut AgentTx<'_>) -> Result<(), String> {
    let last = tx.state("self-test").await?.and_then(|value| value["at_s"].as_i64());
    if last.is_some_and(|at| at + DAY_S > tx.now_s) {
        return Ok(());
    }
    tx.set_state("self-test", &json!({"at_s": tx.now_s})).await?;
    let rows = tx
        .sql(&format!(
            "SELECT payload->>'base_gate_route', (payload->'grounds')::text, idempotency_key, \
               payload->>'judged_by' \
             FROM agent_event WHERE topic = '{}' AND payload ? 'grounds' \
               AND emitted_at > statement_timestamp() - interval '1 day' \
             ORDER BY seq DESC LIMIT {VERDICTS_PER_SELF_TEST}",
            topic::VERDICT
        ))
        .await?;
    if rows.is_empty() {
        return Ok(());
    }
    let differs = |row: &Vec<Option<String>>| {
        serde_json::from_str::<Grounds>(cell(row, 1))
            .map_or(true, |grounds| judge(&grounds).route.as_str() != cell(row, 0))
    };
    let different: Vec<_> = rows.iter().filter(|row| differs(row)).collect();
    // Another version of the judging code may decide otherwise. The same version must not.
    let cause = match different.iter().any(|row| cell(row, 3) == judged_by()) {
        _ if different.is_empty() => "none",
        true => "not_reproducible",
        false => "new_release",
    };
    let payload = json!({
        "kind": "judgment_self_test", "rule_id": "signal.judgment-changed",
        "route": if different.is_empty() { "compliant" } else { "abstain" },
        "severity": match cause { "none" => "low", "new_release" => "medium", _ => "high" },
        "repeated": rows.len(), "different": different.len(), "cause": cause,
        "examples": different.iter().take(10).map(|row| cell(row, 2)).collect::<Vec<_>>(),
        "reason": format!("{} of {} verdicts would be different now", different.len(), rows.len()),
    });
    let id = format!("self-test:{}", tx.now_s / DAY_S);
    publish_verdict(tx, &id, &id, payload).await
}

/// The version of the judging code.
fn judged_by() -> String {
    let parts = [fdai_agents::judge::SOURCE, risk::SOURCE, RISK_TABLE];
    digest(&parts.concat())[..12].to_string()
}

/// Rights and backups that matter to the team that takes a scope over. Returns what is severe and
/// what a person should look at.
async fn handover_gaps(tx: &mut AgentTx<'_>, scope: &str) -> Result<(Vec<String>, Vec<String>), String> {
    let quoted = pg_quote_literal(scope);
    let rows = tx
        .sql(&format!(
            "WITH part AS (SELECT properties->>'type' AS type, \
                 properties#>'{{properties,properties}}' AS raw, \
                 properties#>'{{properties,properties,fdaiObservedSettings}}' AS seen \
               FROM ontology_resource WHERE object_type = 'Resource' \
                 AND (id = {quoted} OR starts_with(id, {quoted} || '/'))), \
             grants AS (SELECT raw->>'principalType' AS who, seen->>'role_name' = 'Owner' \
                 OR seen->'role_actions' ? '*' AS wide \
               FROM part WHERE type = 'authorization.role-assignment') \
             SELECT (SELECT count(*) FROM grants WHERE wide AND who = 'ServicePrincipal'), \
               (SELECT count(*) FROM grants WHERE wide AND who = 'ForeignGroup'), \
               (SELECT count(*) FROM grants WHERE wide AND who = 'User'), \
               (SELECT count(*) FROM part WHERE seen->>'snapshot_policy_present' = 'false'), \
               (SELECT count(*) FROM part WHERE seen->>'blob_soft_delete_enabled' = 'false'), \
               (SELECT count(*) FROM part WHERE type = 'authorization.role-assignment' \
                 AND seen->>'role_name' IS NULL)"
        ))
        .await?;
    let row = rows.first().ok_or_else(|| String::from("handover_scope_not_readable"))?;
    let list = |entries: &[(usize, &str)]| {
        let entries = entries.iter().filter(|(index, _)| !matches!(cell(row, *index), "0" | ""));
        entries.map(|(index, what)| format!("{} {what}", cell(row, *index))).collect()
    };
    Ok((
        list(&[
            (0, "workload identities with full control"),
            (1, "groups of another organization with full control"),
        ]),
        list(&[
            (2, "people with full control outside a group"),
            (3, "disks without a backup"),
            (4, "storage accounts that delete data at once"),
            (5, "roles whose rights are not known"),
        ]),
    ))
}

/// Reviews a scope before another team takes it over. It never changes anything.
async fn review_handover(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    let scope = event.text("resource_ref");
    let quoted = pg_quote_literal(scope);
    let rows = tx
        .sql(&format!(
            "SELECT count(*) FILTER (WHERE severity IN ('critical', 'high')), count(*) \
             FROM ontology_finding WHERE state = 'open' \
               AND (resource_ref = {quoted} OR starts_with(resource_ref, {quoted} || '/'))"
        ))
        .await?;
    let count = |index| rows.first().and_then(|row| cell(row, index).parse::<i64>().ok());
    let (Some(severe), Some(open)) = (count(0), count(1)) else {
        return Err(String::from("open_findings_not_readable"));
    };
    let watched = detection_is_ready(tx).await?;
    let (blocking, gaps) = handover_gaps(tx, scope).await?;
    let result = if severe > 0 || !blocking.is_empty() {
        "blocked"
    } else if open == 0 && watched && gaps.is_empty() {
        "clear"
    } else {
        "needs_review"
    };
    let gaps = [blocking, gaps].concat();
    let more = if gaps.is_empty() { String::new() } else { format!(". Also {}", gaps.join(", ")) };
    let payload = json!({
        "kind": "handover_review", "rule_id": "signal.handover", "result": result,
        "route": if result == "clear" { "compliant" } else { "abstain" },
        "severity": match result { "clear" => "low", "needs_review" => "medium", _ => "high" },
        "resource_ref": scope, "open_findings": open, "severe_findings": severe,
        "detection_ready": watched, "gaps": gaps,
        "reason": format!("Handover {result}: {open} open findings, {severe} of them severe{more}"),
    });
    let key = format!("handover:{}", event.idempotency_key);
    publish_verdict(tx, &event.correlation_id, &key, payload).await
}

/// Heimdall reports whether it can see changes. Without a report, nobody knows, so the answer is no.
async fn detection_is_ready(tx: &mut AgentTx<'_>) -> Result<bool, String> {
    Ok(tx.state("detection").await?.is_some_and(|value| value["state"] == "ready"))
}

/// Whether the agents see enough of this resource to change it for this goal without a person.
async fn resource_is_ready(tx: &mut AgentTx<'_>, resource: &str, goal: &str) -> Result<bool, String> {
    let known = tx.state(&format!("readiness:{resource}")).await?;
    let readiness = known.and_then(|value| serde_json::from_value::<Readiness>(value["readiness"].clone()).ok());
    Ok(readiness.is_some_and(|readiness| readiness.allows_auto(goal)))
}

/// Remembers the readiness that Heimdall decided for a group of resources.
async fn on_readiness(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    for (resource, decision) in event.payload["resources"].as_object().into_iter().flatten() {
        let key = format!("readiness:{resource}");
        if decision.is_null() {
            tx.delete_state(&key).await?;
        } else {
            tx.set_state(&key, decision).await?;
        }
    }
    Ok(())
}

async fn on_detection(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    tx.set_state("detection", &event.payload).await?;
    if event.text("state") == "ready" || event.text("previous_state") != "ready" {
        return Ok(());
    }
    let payload = json!({
        "kind": "detection_readiness", "rule_id": "signal.detection-not-ready",
        "route": "abstain", "severity": "high", "reason": event.text("reason"),
    });
    let key = format!("verdict:{}", event.idempotency_key);
    publish_verdict(tx, &event.correlation_id, &key, payload).await
}

async fn cost_is_rising(tx: &mut AgentTx<'_>, resource: &str) -> Result<bool, String> {
    let peaks = tx.states("cost-peak:", 500).await?;
    Ok(peaks.iter().any(|(key, peak)| {
        resource.starts_with(key.trim_start_matches("cost-peak:"))
            && peak["at_s"].as_i64().unwrap_or(0) + COST_PEAK_LIFETIME_S > tx.now_s
    }))
}

async fn judge_finding(tx: &mut AgentTx<'_>, finding: &Value) -> Result<(), String> {
    let id = text(finding, "finding_id");
    let open_key = format!("open:{id}");
    // The finding has its own trace. This names the change that led to it.
    let mut finding = finding.clone();
    let change = tx.state(&format!("changed:{}", text(&finding, "resource_ref"))).await?;
    if let Some(change) = change.filter(|c| c["at_s"].as_i64().unwrap_or(0) + 3_600 > tx.now_s) {
        finding["change_signal"] = change;
    }
    let finding = &finding;
    if text(finding, "change") == "resolved" {
        tx.delete_state(&open_key).await?;
        let mut payload = finding.clone();
        payload["kind"] = json!("finding_resolved");
        payload["action_kind"] = json!("control_loop.compliant");
        payload["route"] = json!("compliant");
        payload["gate_route"] = json!("compliant");
        payload["tier"] = json!("t0");
        let event = NewEvent::new(
            topic::VERDICT,
            format!("finding:{id}"),
            format!("verdict:{id}:resolved"),
            payload,
        );
        return tx.publish(event.ordered_by(text(finding, "resource_ref"))).await.map(|_| ());
    }
    tx.set_state(&open_key, finding).await?;
    let round = text(finding, "round");
    decide(tx, &format!("finding:{id}"), &format!("verdict:{id}:opened{round}"), finding.clone()).await
}

/// Judges the open findings of an action type again, after its mode or a learned rule changed.
/// `round` names that change, so repeating the request judges each finding only once. Findings of the
/// resource `except` stay as they are, because a change of it is still being finished.
pub(crate) async fn judge_again(
    client: &mut fdai_http_runtime::pg_adapter::PgWireClient,
    action_type: &str,
    rule: Option<&str>,
    except: &str,
    round: &str,
) -> Result<(), String> {
    let round = pg_quote_literal(&format!(":{round}"));
    let only = rule.map_or_else(String::new, |rule| {
        format!(" AND value->>'rule_id' = {}", pg_quote_literal(rule))
    });
    client
        .simple_query(&format!(
            "INSERT INTO agent_state (agent, key, value) \
             SELECT agent, 'judge:' || substr(key, 6) || ':opened' || {round}, \
               value || jsonb_build_object('round', {round}::text) \
             FROM agent_state WHERE agent = 'Forseti' AND starts_with(key, 'open:') \
               AND value->>'action_type' = {}{only} \
               AND COALESCE(value->>'resource_ref', '') <> {} ON CONFLICT DO NOTHING; \
             UPDATE agent_runtime SET next_tick_at = clock_timestamp() WHERE agent = 'Forseti'",
            pg_quote_literal(action_type),
            // A finding without a resource is judged too.
            pg_quote_literal(if except.is_empty() { "-" } else { except })
        ))
        .await
        .map(|_| ())
}

/// What a person activated for this rule and action.
async fn learned_effect(
    tx: &mut AgentTx<'_>,
    rule: &str,
    action: &str,
) -> Result<Option<LearnedEffect>, String> {
    let known = tx.state(&format!("learned:{rule}|{action}")).await?;
    Ok(known.and_then(|value| serde_json::from_value(value["effect"].clone()).ok()))
}

/// Judges one problem. `problem` names the rule, the resource, and the action that would fix it.
async fn decide(
    tx: &mut AgentTx<'_>,
    correlation: &str,
    key: &str,
    mut problem: Value,
) -> Result<(), String> {
    super::background::add(tx, &mut problem).await?;
    super::log_destination::add(tx, &mut problem).await?;
    super::role_rights::add(tx, &mut problem).await?;
    let (rule, resource) = (text(&problem, "rule_id"), text(&problem, "resource_ref"));
    let severity = text(&problem, "severity");
    // A person can choose the action for a signal that had none.
    let chosen = match text(&problem, "action_type") {
        "" => tx.state(&format!("action-for:{rule}")).await?.unwrap_or(Value::Null),
        _ => Value::Null,
    };
    let action = match text(&chosen, "action_type") {
        "" => text(&problem, "action_type"),
        chosen => chosen,
    };
    let mut tier = if problem["advice"].is_object() { "t2" } else { "t0" };
    let similar = if action.is_empty() && rule.starts_with("signal.") {
        similar_solution(tx, rule, text(&problem, "resource_type")).await?
    } else {
        None
    };
    let action = similar.as_ref().map_or(action, |found| {
        tier = "t1";
        found.action_type.as_str()
    });
    if action.is_empty() && rule.starts_with("signal.") && severity != "low" {
        ask_the_agents(tx, correlation, &problem).await?;
    }
    let goal = match text(&problem, "goal") {
        "" => goal_of(text(&problem, "category")),
        given => given,
    };
    let mut policy = action_policy(tx, action, tier).await?;
    // One action can hold a setting that Azure takes back and one that it does not.
    let planned = fdai_agents::change::plan(action, resource, &problem["parameters"]);
    if let (Some(policy), Ok(Some(change))) = (policy.as_mut(), planned) {
        if change.is_forward_only() {
            policy.rollback_contract = String::from("state_forward_only");
        }
    }
    let mut learned = learned_effect(tx, rule, action).await?;
    if rule.starts_with(super::learning::FORECAST_RULE) {
        learned = with_forecast_trust(learned, learned_effect(tx, rule, "").await?);
    }
    let disputed = tx
        .state(&format!("disputed:{resource}|{action}"))
        .await?
        .is_some_and(|value| value["until_s"].as_i64().unwrap_or(0) > tx.now_s);
    let cost = cost_direction(action);
    let preview = super::cost::preview(tx, action, resource, &problem["parameters"]).await?;
    let monthly_usd = preview["monthly_usd"].as_f64().or(match cost {
        "none" | "decrease" => Some(0.0),
        _ => None,
    });
    let grounds = Grounds {
        risk: assess(tx, action, resource, monthly_usd).await?,
        severity: severity.to_string(),
        action: policy.clone(),
        learned,
        disputed,
        raises_a_rising_cost: cost == "increase" && cost_is_rising(tx, resource).await?,
        detection_ready: detection_is_ready(tx).await?
            && resource_is_ready(tx, resource, goal).await?,
    };
    let mut judgment = judge(&grounds);
    match tier {
        "t1" => judgment.reasons.push("worked_for_similar_signals"),
        "t2" => judgment.reasons.push("two_models_chose_it_after_a_discussion"),
        _ => {}
    }
    let calibration = calibration_of(tx, rule).await?;
    let (gated, hot, adjustment) = crate::pantheon_control_loop::evaluate_forseti_verdict_hot(
        rule,
        resource,
        judgment.route.as_str(),
        3,
        calibration,
        1,
    );
    // The confidence gate can only make a verdict stricter.
    let route = match gated.as_str() {
        "auto" => judgment.route,
        "hil" => judgment.route.min(Route::Hil),
        "deny" => Route::Deny,
        _ => judgment.route.min(Route::Abstain),
    };
    // What worked elsewhere, or what a model says, never replaces a person.
    let route = if tier == "t0" { route } else { route.min(Route::Hil) };
    let mut payload = problem.clone();
    for (field, value) in [
        ("kind", json!("resource_verdict")),
        ("action_kind", json!(format!("control_loop.{tier}_evaluate"))),
        ("route", json!(route.as_str())),
        ("gate_route", json!(route.as_str())),
        ("base_gate_route", json!(judgment.route.as_str())),
        ("route_reasons", json!(judgment.reasons)),
        ("mode", json!(if problem["shadow_only"] == true { "shadow" } else { judgment.mode })),
        ("goal", json!(goal)),
        ("grounds", json!(grounds)),
        ("cost_impact", json!({
            "direction": cost,
            "amount": preview.get("monthly_usd").filter(|usd| usd.is_number())
                .cloned().unwrap_or_else(|| json!("not_measured")),
            "currency": "USD", "period": "month",
            "cost_already_rising": grounds.raises_a_rising_cost,
        })),
        ("change", preview),
        ("action_type", json!(action)),
        ("judged_by", json!(judged_by())),
        ("tier", json!(tier)),
        ("similar_cases", json!(similar.as_ref().map(|found| &found.cases))),
        ("rollback_contract", json!(policy.as_ref().map_or("", |p| p.rollback_contract.as_str()))),
        ("quorum_required", json!(grounds.quorum())),
        ("confidence", json!(adjustment.folded_confidence)),
        ("confidence_receipt", json!(hot.receipt_digest)),
        ("target_resource_ref", json!(resource)),
    ] {
        payload[field] = value;
    }
    let actionable = matches!(route, Route::Auto | Route::Hil) && !resource.is_empty();
    if actionable {
        let proposal_key = format!("proposal:{resource}");
        let other = tx.state(&proposal_key).await?.filter(|other| {
            other["at_s"].as_i64().unwrap_or(0) + PROPOSAL_LIFETIME_S > tx.now_s
                && are_opposed(text(&other["verdict"], "action_type"), action)
        });
        if let Some(other) = other {
            let id = short_id("arbitration", key);
            let request = json!({
                "request_id": id, "resource_ref": resource, "first": other["verdict"],
                "second": payload, "first_key": other["key"], "second_key": key,
                "correlation_id": correlation,
                "reason": "two_goals_need_opposite_changes",
            });
            let event = NewEvent::new(topic::ARBITRATION_REQUEST, correlation, id, request);
            return tx.publish(event.ordered_by(resource)).await.map(|_| ());
        }
        let proposal = json!({"at_s": tx.now_s, "verdict": payload, "key": key});
        tx.set_state(&proposal_key, &proposal).await?;
    }
    publish_verdict(tx, correlation, key, payload).await
}

async fn publish_verdict(
    tx: &mut AgentTx<'_>,
    correlation: &str,
    key: &str,
    payload: Value,
) -> Result<(), String> {
    let resource = match text(&payload, "resource_ref") {
        "" => correlation.to_string(),
        known => known.to_string(),
    };
    if matches!(text(&payload, "route"), "auto" | "hil") {
        // Written before the change, so nobody can adjust the prediction to the result.
        let lineage = json!({
            "resource_ref": payload["resource_ref"], "rule_id": payload["rule_id"],
            "action_type": payload["action_type"], "predicted_outcome": "succeeded",
            "confidence": payload["confidence"], "verdict_key": key,
        });
        let event =
            NewEvent::new(topic::PROSPECTIVE_LINEAGE, correlation, format!("lineage:{key}"), lineage);
        tx.publish(event.ordered_by(resource.clone())).await?;
    }
    let event = NewEvent::new(topic::VERDICT, correlation, key, payload);
    tx.publish(event.ordered_by(resource)).await.map(|_| ())
}

/// Looks for an action that solved a similar signal on the same type of resource.
async fn similar_solution(
    tx: &mut AgentTx<'_>,
    rule: &str,
    resource_type: &str,
) -> Result<Option<Solution>, String> {
    let rows = tx
        .sql(&format!(
            "SELECT case_id, metadata->>'rule_id', metadata->>'action_type', outcome_label \
             FROM case_history WHERE purpose = 'agent_learning' \
               AND outcome_label IN ('succeeded', 'failed') \
               AND metadata->>'resource_type' = {} AND starts_with(metadata->>'rule_id', 'signal.') \
             ORDER BY created_at DESC LIMIT 500",
            pg_quote_literal(resource_type)
        ))
        .await?;
    let cases: Vec<Case> = rows
        .iter()
        .map(|row| Case {
            id: cell(row, 0).to_string(),
            rule_id: cell(row, 1).to_string(),
            action_type: cell(row, 2).to_string(),
            worked: cell(row, 3) == "succeeded",
        })
        .collect();
    Ok(solution(rule, &cases))
}

/// The same question rests this long after the agents answered it.
const ANSWER_LIFETIME_S: i64 = 7 * 86_400;
/// Nobody needs an answer about a signal that is older than this.
const QUESTION_LIFETIME_S: i64 = 2 * 86_400;
const OPEN_QUESTIONS_KEPT: usize = 1_000;

/// Asks for one discussion of a signal without any action. The same question rests for a week.
async fn ask_the_agents(
    tx: &mut AgentTx<'_>,
    correlation: &str,
    problem: &Value,
) -> Result<(), String> {
    let rule = format!("advice:{}|", text(problem, "rule_id"));
    let subject = format!("{}|{}", text(problem, "resource_ref"), text(problem, "service"));
    let key = format!("{rule}{}", short_id("on", &subject));
    if tx.state(&key).await?.is_some() {
        return Ok(());
    }
    // One cause can raise the same signal on many resources, so a few of them stand for all.
    let same = tx.states(&rule, OPEN_QUESTIONS_KEPT).await?;
    if same.iter().filter(|(_, known)| known["state"] == "wanted").count() >= 3 {
        return Ok(());
    }
    let question = json!({
        "state": "wanted", "rule_id": problem["rule_id"], "problem": problem,
        "correlation_id": correlation, "at_s": tx.now_s,
    });
    tx.set_state(&key, &question).await
}

/// Judges what the agents concluded in a discussion. A person still decides, and nothing changes.
async fn use_advice(tx: &mut AgentTx<'_>) -> Result<(), String> {
    for (key, mut known) in tx.states("advice:", OPEN_QUESTIONS_KEPT).await? {
        let open = known["state"] == "wanted";
        let lifetime = if open { QUESTION_LIFETIME_S } else { ANSWER_LIFETIME_S };
        if known["at_s"].as_i64().unwrap_or(0) + lifetime < tx.now_s {
            tx.delete_state(&key).await?;
            continue;
        }
        if known["state"] != "answered" {
            continue;
        }
        let advice = known["advice"].clone();
        let action = text(&advice, "action_type").to_string();
        known["state"] = json!(if action.is_empty() { "no_action_found" } else { "judged" });
        tx.set_state(&key, &known).await?;
        if action.is_empty() {
            continue;
        }
        let mut problem = known["problem"].clone();
        problem["action_type"] = json!(action);
        problem["shadow_only"] = json!(true);
        problem["advice"] = advice;
        let id = format!("verdict:{key}:{}", known["at_s"]);
        decide(tx, text(&known, "correlation_id"), &id, problem).await?;
    }
    Ok(())
}

async fn calibration_of(tx: &mut AgentTx<'_>, rule: &str) -> Result<f64, String> {
    let rows = tx
        .sql(&format!(
            "SELECT rolling_brier_ema FROM hot_domain_calibration_state WHERE domain_slug = {}",
            pg_quote_literal(rule)
        ))
        .await?;
    Ok(rows.first().and_then(|row| cell(row, 0).parse().ok()).unwrap_or(0.12))
}

pub(super) async fn on_event(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    let (rule, action, goal): (String, &str, &str) = match event.topic.as_str() {
        topic::CHANGE => {
            // The policy check reads these marks, so many changes lead to one check.
            let signal = json!({
                "seq": event.seq, "correlation_id": event.correlation_id,
                "change_kind": event.text("change_kind"), "at_s": tx.now_s,
            });
            let resource = event.text("resource_ref");
            tx.set_state(&format!("dirty:{resource}"), &signal).await?;
            return tx.set_state(&format!("changed:{resource}"), &signal).await;
        }
        topic::EVENT if event.text("kind") == "signal.security" => {
            let mut security = event.payload.clone();
            security["severity"] = json!("high");
            let key = format!("security:{}", event.idempotency_key);
            tx.publish(follow_up(event, topic::SECURITY_EVENT, key, security)).await?;
            (format!("signal.security.{}", event.text("symptom")), "", "security")
        }
        topic::EVENT if event.text("kind") == "signal.handover" => {
            return review_handover(tx, event).await
        }
        topic::EVENT if event.text("kind") == "signal.schedule" => (
            format!("schedule.{}", event.text("schedule_id")),
            fdai_agents::python_task::ACTION,
            "reliability",
        ),
        // Heimdall and the specialists turn symptoms and samples into findings.
        topic::EVENT => return Ok(()),
        topic::ANOMALY => {
            let concept = event.text("symptom");
            let action = if concept == "metric_stress_critical" { "ops.scale-out" } else { "" };
            (format!("signal.anomaly.{concept}"), action, "reliability")
        }
        topic::DRIFT if event.text("kind") == "detection_readiness" => {
            return on_detection(tx, event).await
        }
        topic::DRIFT if event.text("kind") == "resource_readiness" => {
            return on_readiness(tx, event).await
        }
        topic::DRIFT => (String::from("signal.drift"), "", "reliability"),
        topic::FORECAST => (format!("signal.forecast.{}", event.text("concept")), "", "reliability"),
        topic::COST_ANOMALY => {
            if event.text("direction") == "increase" && !event.text("scope").is_empty() {
                let key = format!("cost-peak:{}", event.text("scope"));
                tx.set_state(&key, &json!({"at_s": tx.now_s})).await?;
            }
            let rule = if event.text("kind") == "budget" { "signal.budget" } else { "signal.cost-anomaly" };
            (String::from(rule), "", "cost")
        }
        topic::CAPACITY_FORECAST => (String::from("signal.capacity"), "ops.scale-out", "capacity"),
        topic::CAPACITY_GRADUATION if event.text("direction") == "down" => {
            (String::from("signal.idle-capacity"), "remediate.right-size", "cost")
        }
        topic::CAPACITY_GRADUATION => {
            (String::from("signal.lasting-capacity"), "ops.scale-out", "capacity")
        }
        topic::CHAOS_EXPERIMENT if event.text("kind") == "undo_rehearsal" => {
            (String::from(super::learning::UNDO_REHEARSAL), event.text("action_type"), "reliability")
        }
        topic::CHAOS_EXPERIMENT => {
            (String::from("signal.resilience"), "tool.run-chaos-experiment", "reliability")
        }
        // Loki proposes an experiment for a low score. That proposal is judged, not the score.
        topic::RESILIENCE_SCORE => {
            return tx
                .set_state(&format!("resilience:{}", event.text("resource_ref")), &event.payload)
                .await
        }
        topic::ARBITRATION_DECISION => return on_arbitration(tx, event).await,
        topic::EVIDENCE_CONFLICT => {
            return dispute(tx, event.text("resource_ref"), event.text("action_type")).await
        }
        topic::ROLLBACK => {
            if event.text("state") == "requested" && !event.flag("drill") {
                dispute(tx, event.text("resource_ref"), event.text("action_type")).await?;
            }
            return Ok(());
        }
        topic::RULE => return on_rule(tx, event).await,
        topic::CONTEXT_INDEX => return on_case(tx, event).await,
        _ => return unexpected(event),
    };
    let mut problem = json!({
        "rule_id": rule, "action_type": action, "goal": goal,
        "resource_ref": event.text("resource_ref"), "resource_type": event.text("resource_type"),
        "severity": match event.text("severity") {
            "" if goal == "security" => "high",
            "" => "medium",
            known => known,
        },
        "reason": event.text("reason"), "signal_topic": event.topic,
        "service": event.text("service"),
        "initiator": event.text("initiator"),
    });
    if event.topic == topic::CHAOS_EXPERIMENT {
        problem["drill"] = json!(true);
        problem["parameters"] = event.payload["parameters"].clone();
        problem["shadow_only"] = json!(!event.flag("allowed_by_owner"));
    }
    if event.text("kind") == "signal.schedule" {
        problem["schedule_id"] = event.payload["schedule_id"].clone();
        problem["requested_by"] = event.payload["requested_by"].clone();
        problem["parameters"] = event.payload["parameters"].clone();
    }
    let key = format!("verdict:{}:{}", event.topic, event.idempotency_key);
    decide(tx, &event.correlation_id, &key, problem).await
}

/// After contradicting evidence, a person decides about this change for a day.
async fn dispute(tx: &mut AgentTx<'_>, resource: &str, action: &str) -> Result<(), String> {
    let until = tx.now_s + PROPOSAL_LIFETIME_S;
    tx.set_state(&format!("disputed:{resource}|{action}"), &json!({"until_s": until})).await
}

async fn on_arbitration(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    let mut verdict = match event.text("winner") {
        // The first proposal already has its verdict, so it simply continues.
        "first" => return Ok(()),
        _ => event.payload["second"].clone(),
    };
    if event.text("winner").is_empty() {
        verdict["route"] = json!("hil");
        verdict["gate_route"] = json!("hil");
        // Both questions stay open. The approval of one of them withdraws the other.
        verdict["rival_verdict"] = event.payload["first_key"].clone();
    } else {
        verdict["replaces_verdict"] = event.payload["first_key"].clone();
    }
    verdict["arbitration"] = json!(event.text("reason"));
    let key = format!("verdict:{}", event.idempotency_key);
    let proposal = json!({"at_s": tx.now_s, "verdict": verdict, "key": key});
    tx.set_state(&format!("proposal:{}", event.text("resource_ref")), &proposal).await?;
    publish_verdict(tx, &event.correlation_id, &key, verdict).await
}

async fn on_rule(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    if event.text("kind") == "signal_action" {
        let key = format!("action-for:{}", event.text("rule_id"));
        return if event.text("state") == "active" {
            tx.set_state(&key, &event.payload).await
        } else {
            tx.delete_state(&key).await
        };
    }
    let key = format!("learned:{}|{}", event.text("rule_id"), event.text("action_type"));
    if event.text("state") == "active" {
        tx.set_state(&key, &event.payload).await?;
    } else {
        tx.delete_state(&key).await?;
    }
    let (action, rule) = (event.text("action_type"), event.text("rule_id"));
    judge_again(tx.client, action, Some(rule), "", &format!("rule-{}", event.seq)).await
}

/// Compares the prediction with what happened, so later verdicts know how reliable it was.
async fn on_case(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    let proposal = format!("proposal:{}", event.text("resource_ref"));
    // The case of a withdrawn proposal must not remove the one that replaced it.
    let same = tx.state(&proposal).await?.is_some_and(|open| {
        ["rule_id", "action_type"].iter().all(|field| text(&open["verdict"], field) == event.text(field))
    });
    if same {
        tx.delete_state(&proposal).await?;
    }
    let hit = match event.text("outcome") {
        "succeeded" => 1.0,
        "agreed_in_shadow" if event.flag("person_decided") => 1.0,
        "rejected" | "failed" | "rolled_back" => 0.0,
        _ => return Ok(()),
    };
    let rule = event.text("rule_id");
    if rule.is_empty() {
        return Ok(());
    }
    let predicted = event.number("predicted_confidence").unwrap_or(0.5).clamp(0.0, 1.0);
    let error = (predicted - hit) * (predicted - hit);
    let drift: f64 = (predicted - hit).abs();
    tx.sql(&format!(
        "INSERT INTO hot_domain_calibration_state (domain_slug, rolling_brier_ema, \
           last_calibration_drift, total_settlements, total_hot_vetoes, zero_gain_streak, \
           blind_repeat_streak, updated_at) \
         VALUES ({}, 0.9 * 0.12 + 0.1 * {error}, {drift}, 1, 0, 0, 0, clock_timestamp()) \
         ON CONFLICT (domain_slug) DO UPDATE SET \
           rolling_brier_ema = 0.9 * hot_domain_calibration_state.rolling_brier_ema + 0.1 * {error}, \
           last_calibration_drift = {drift}, \
           total_settlements = hot_domain_calibration_state.total_settlements + 1, \
           updated_at = clock_timestamp()",
        pg_quote_literal(rule),
    ))
    .await
    .map(|_| ())
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;
    use fdai_agents::risk::Decision;

    #[test]
    fn the_risk_table_of_this_release_is_usable() {
        let table = risk_table().as_ref().expect("a table without mistakes");
        let entry = |bucket: &str| json!({"operation": "tag", "irreversible": false,
            "rollback_contract": "snapshot_restore", "interfaces": ["ControlPlane"],
            "blast_radius": {"computation": "static_enum", "static_bucket": bucket}});
        let decide = |bucket: &str, tag: &str, usd| {
            let found = table.classify(risk::facts(&entry(bucket), tag, usd));
            (found.decision, found.rule)
        };
        assert_eq!(decide("resource", "dev", Some(0.0)), (Decision::Auto, "auto-low-risk".into()));
        assert_eq!(decide("resource", "dev", None), (Decision::Hil, "default-hil".into()));
        assert_eq!(decide("resource", "", Some(0.0)), (Decision::Hil, "hil-prod".into()));
        assert_eq!(decide("resource_group", "dev", Some(0.0)).1, "hil-resource-group-blast");
        assert_eq!(decide("subscription", "dev", Some(0.0)).0, Decision::Deny);
    }
}
