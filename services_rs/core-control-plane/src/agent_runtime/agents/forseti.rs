//! Forseti judges findings and signals. It decides what may happen, and never does it.

use super::*;
use fdai_agents::judge::{are_opposed, judge, ActionPolicy, LearnedEffect, Route};
use fdai_agents::spec::topic;
use fdai_http_runtime::serde_json::{self, json};

const FINDINGS_PER_TICK: usize = 50;
const CATALOG_KEY: &str = crate::catalog_materializer::ACTION_TYPE_LIST_KEY;
/// A proposal can conflict with another one for this long.
const PROPOSAL_LIFETIME_S: i64 = 24 * 3600;

pub(crate) fn mode_key(action_type: &str) -> String {
    format!("governance:action-type-mode:{action_type}")
}

/// `enforce` only after an operator promoted the action type.
pub(super) async fn mode_of(tx: &mut AgentTx<'_>, action: &str) -> Result<&'static str, String> {
    let promoted = shared_setting(tx, &mode_key(action)).await?;
    Ok(if promoted.is_some_and(|value| value["mode"] == "enforce") { "enforce" } else { "shadow" })
}

async fn action_policy(tx: &mut AgentTx<'_>, name: &str) -> Result<Option<ActionPolicy>, String> {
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
    let Some(row) = rows.first() else {
        return Ok(None);
    };
    let entry: Value =
        serde_json::from_str(cell(row, 0)).map_err(|_| String::from("action_type_invalid"))?;
    let enforced = mode_of(tx, name).await? == "enforce";
    Ok(ActionPolicy::from_catalog(&entry, enforced))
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
    let waiting = tx.states("judge:", FINDINGS_PER_TICK).await?;
    for (key, finding) in &waiting {
        judge_finding(tx, finding).await?;
        tx.delete_state(key).await?;
    }
    Ok(if waiting.len() == FINDINGS_PER_TICK { 0 } else { TICK_S })
}

async fn judge_finding(tx: &mut AgentTx<'_>, finding: &Value) -> Result<(), String> {
    let id = text(finding, "finding_id");
    let open_key = format!("open:{id}");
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
/// `round` names that change, so repeating the request judges each finding only once.
pub(crate) async fn judge_again(
    client: &mut fdai_http_runtime::pg_adapter::PgWireClient,
    action_type: &str,
    rule: Option<&str>,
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
               AND value->>'action_type' = {}{only} ON CONFLICT DO NOTHING; \
             UPDATE agent_runtime SET next_tick_at = clock_timestamp() WHERE agent = 'Forseti'",
            pg_quote_literal(action_type)
        ))
        .await
        .map(|_| ())
}

/// Judges one problem. `problem` names the rule, the resource, and the action that would fix it.
async fn decide(
    tx: &mut AgentTx<'_>,
    correlation: &str,
    key: &str,
    problem: Value,
) -> Result<(), String> {
    let (rule, resource) = (text(&problem, "rule_id"), text(&problem, "resource_ref"));
    let (action, severity) = (text(&problem, "action_type"), text(&problem, "severity"));
    let goal = match text(&problem, "goal") {
        "" => goal_of(text(&problem, "category")),
        given => given,
    };
    let policy = action_policy(tx, action).await?;
    let learned = tx
        .state(&format!("learned:{rule}|{action}"))
        .await?
        .and_then(|value| serde_json::from_value::<LearnedEffect>(value["effect"].clone()).ok());
    let disputed = tx
        .state(&format!("disputed:{resource}|{action}"))
        .await?
        .is_some_and(|value| value["until_s"].as_i64().unwrap_or(0) > tx.now_s);
    let judgment = judge(severity, policy.as_ref(), learned, disputed);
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
    let mut payload = problem.clone();
    for (field, value) in [
        ("kind", json!("resource_verdict")),
        ("action_kind", json!("control_loop.t0_evaluate")),
        ("route", json!(route.as_str())),
        ("gate_route", json!(route.as_str())),
        ("base_gate_route", json!(judgment.route.as_str())),
        ("route_reasons", json!(judgment.reasons)),
        ("mode", json!(judgment.mode)),
        ("goal", json!(goal)),
        ("tier", json!("t0")),
        ("rollback_contract", json!(policy.as_ref().map_or("", |p| p.rollback_contract.as_str()))),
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
                "second": payload, "correlation_id": correlation,
                "reason": "two_goals_need_opposite_changes",
            });
            let event = NewEvent::new(topic::ARBITRATION_REQUEST, correlation, id, request);
            return tx.publish(event.ordered_by(resource)).await.map(|_| ());
        }
        let proposal = json!({"at_s": tx.now_s, "verdict": payload});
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
            let key = format!("dirty:{}", event.text("resource_ref"));
            return tx.set_state(&key, &json!({"seq": event.seq})).await;
        }
        topic::EVENT if event.text("kind") == "signal.security" => {
            let mut security = event.payload.clone();
            security["severity"] = json!("high");
            let key = format!("security:{}", event.idempotency_key);
            tx.publish(follow_up(event, topic::SECURITY_EVENT, key, security)).await?;
            (format!("signal.security.{}", event.text("symptom")), "", "security")
        }
        // Heimdall and the specialists turn symptoms and samples into findings.
        topic::EVENT => return Ok(()),
        topic::ANOMALY => {
            let concept = event.text("symptom");
            let action = if concept == "metric_stress_critical" { "ops.scale-out" } else { "" };
            (format!("signal.anomaly.{concept}"), action, "reliability")
        }
        topic::DRIFT => (String::from("signal.drift"), "", "reliability"),
        topic::FORECAST => (format!("signal.forecast.{}", event.text("concept")), "", "reliability"),
        topic::COST_ANOMALY => (String::from("signal.cost-anomaly"), "", "cost"),
        topic::CAPACITY_FORECAST => (String::from("signal.capacity"), "ops.scale-out", "capacity"),
        topic::CAPACITY_GRADUATION if event.text("direction") == "down" => {
            (String::from("signal.idle-capacity"), "remediate.right-size", "cost")
        }
        topic::CAPACITY_GRADUATION => {
            (String::from("signal.lasting-capacity"), "ops.scale-out", "capacity")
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
            if event.text("state") == "requested" {
                dispute(tx, event.text("resource_ref"), event.text("action_type")).await?;
            }
            return Ok(());
        }
        topic::RULE => return on_rule(tx, event).await,
        topic::CONTEXT_INDEX => return on_case(tx, event).await,
        _ => return unexpected(event),
    };
    let problem = json!({
        "rule_id": rule, "action_type": action, "goal": goal,
        "resource_ref": event.text("resource_ref"), "resource_type": event.text("resource_type"),
        "severity": match event.text("severity") {
            "" if goal == "security" => "high",
            "" => "medium",
            known => known,
        },
        "reason": event.text("reason"), "signal_topic": event.topic,
    });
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
    }
    verdict["arbitration"] = json!(event.text("reason"));
    let proposal = json!({"at_s": tx.now_s, "verdict": verdict});
    tx.set_state(&format!("proposal:{}", event.text("resource_ref")), &proposal).await?;
    let key = format!("verdict:{}", event.idempotency_key);
    publish_verdict(tx, &event.correlation_id, &key, verdict).await
}

async fn on_rule(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    let key = format!("learned:{}|{}", event.text("rule_id"), event.text("action_type"));
    if event.text("state") == "active" {
        tx.set_state(&key, &event.payload).await?;
    } else {
        tx.delete_state(&key).await?;
    }
    let (action, rule) = (event.text("action_type"), event.text("rule_id"));
    judge_again(tx.client, action, Some(rule), &format!("rule-{}", event.seq)).await
}

/// Compares the prediction with what happened, so later verdicts know how reliable it was.
async fn on_case(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    let resource = event.text("resource_ref");
    tx.delete_state(&format!("proposal:{resource}")).await?;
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
        drift = (predicted - hit).abs(),
    ))
    .await
    .map(|_| ())
}
