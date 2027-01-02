// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What an operator can control: stop all changes, promote an action type, choose an action for a
//! drafted rule, turn off a learned rule, set a monthly budget, ask what a rule would have done, and retry failed events.
//!
//! Every accepted request becomes an `object.policy` event, so Saga audits who asked for it.

use super::agents::{cost, forseti, learning, objectives, recovery_points, recovery_times, response_times, thor};
use super::store::{self, cell, json_literal};
use super::AgentRuntime;
use fdai_agents::judge::{ActionPolicy, LearnedEffect};
use fdai_agents::promotion::{self, Evidence};
use fdai_agents::{spec::topic, AgentName, NewEvent};
use fdai_http_runtime::axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::{get, post},
    Json, Router,
};
use fdai_http_runtime::json_no_store;
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgWireClient};
use fdai_http_runtime::serde_json::{self, json, Value};

pub(super) type Runtime = State<Option<AgentRuntime>>;

/// A refusal has a stable code and a sentence that tells the operator what to do.
pub(super) type Refusal = (StatusCode, &'static str, String);

pub(super) fn routes(runtime: Option<AgentRuntime>) -> Router {
    Router::new()
        .route("/internal/agents/controls", get(get_controls))
        .route("/internal/agents/rule-draft", post(post_rule_draft))
        .route("/internal/agents/rule-withdraw", post(post_rule_withdraw))
        .route("/internal/agents/what-if", post(post_what_if))
        .route("/internal/agents/budget", post(post_budget))
        .route("/internal/agents/objective", post(post_objective))
        .route("/internal/agents/redrive", post(post_redrive))
        .route("/internal/agents/kill-switch", post(post_kill_switch))
        .route("/internal/agents/action-mode", post(post_action_mode))
        .merge(super::tasks::routes())
        .with_state(runtime)
}

pub(super) fn respond(result: Result<Value, Refusal>) -> Response {
    match result {
        Ok(body) => json_no_store(StatusCode::OK, body),
        Err((status, code, message)) => {
            json_no_store(status, json!({"error": code, "message": message}))
        }
    }
}

pub(super) fn unavailable<E>(_: E) -> Refusal {
    let message = String::from("The agents' database is not available. Try again.");
    (StatusCode::SERVICE_UNAVAILABLE, "agent_runtime_unavailable", message)
}

pub(super) fn invalid(message: &str) -> Refusal {
    (StatusCode::BAD_REQUEST, "invalid_request", message.to_string())
}

/// Who asks, and why when that person wrote it. Both go to the audit chain.
pub(super) fn requester(body: &Value) -> Result<(String, String), Refusal> {
    let field = |name: &str| body[name].as_str().map(str::trim).unwrap_or("").to_string();
    let (actor, reason) = (field("actor"), field("reason"));
    if actor.is_empty() || actor.len() > 200 || reason.chars().count() > 1000 {
        return Err(invalid("Send the actor, and a reason of at most 1000 characters."));
    }
    Ok((actor, reason))
}

pub(super) use crate::effect_observation_gateway::{
    require_internal_control_operator as operator_request,
    require_internal_control_owner as owner_request,
};

async fn get_controls(State(runtime): Runtime, headers: HeaderMap) -> Response {
    if let Err(response) = operator_request(&headers).await {
        return response;
    }
    respond(match runtime {
        Some(runtime) => runtime.controls().await.map_err(unavailable),
        None => Err(unavailable(())),
    })
}

async fn post_redrive(State(runtime): Runtime, headers: HeaderMap) -> Response {
    if let Err(response) = operator_request(&headers).await {
        return response;
    }
    let redriven = async {
        let runtime = runtime.ok_or_else(|| String::from("agent_runtime_not_configured"))?;
        let mut client = PgWireClient::checkout_pooled(&runtime.cfg).await?;
        let count = store::redrive(&mut client, None).await?;
        PgWireClient::checkin_pooled(&runtime.cfg, client).await;
        runtime.wake.notify_waiters();
        Ok::<usize, String>(count)
    };
    respond(redriven.await.map(|count| json!({"redriven": count})).map_err(unavailable))
}

async fn post_what_if(State(runtime): Runtime, headers: HeaderMap, Json(body): Json<Value>) -> Response {
    if let Err(response) = operator_request(&headers).await {
        return response;
    }
    respond(match runtime {
        Some(runtime) => runtime.what_if(&body).await,
        None => Err(unavailable(())),
    })
}

async fn post_kill_switch(State(runtime): Runtime, headers: HeaderMap, Json(body): Json<Value>) -> Response {
    if let Err(response) = owner_request(&headers).await {
        return response;
    }
    respond(match runtime {
        Some(runtime) => runtime.set_kill_switch(&body).await,
        None => Err(unavailable(())),
    })
}

async fn post_action_mode(State(runtime): Runtime, headers: HeaderMap, Json(body): Json<Value>) -> Response {
    if let Err(response) = owner_request(&headers).await {
        return response;
    }
    respond(match runtime {
        Some(runtime) => runtime.set_action_mode(&body).await,
        None => Err(unavailable(())),
    })
}

async fn post_rule_draft(State(runtime): Runtime, headers: HeaderMap, Json(body): Json<Value>) -> Response {
    if let Err(response) = owner_request(&headers).await {
        return response;
    }
    respond(match runtime {
        Some(runtime) => runtime.decide_draft(&body).await,
        None => Err(unavailable(())),
    })
}

async fn post_rule_withdraw(
    State(runtime): Runtime,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    if let Err(response) = owner_request(&headers).await {
        return response;
    }
    respond(match runtime {
        Some(runtime) => runtime.withdraw_rule(&body).await,
        None => Err(unavailable(())),
    })
}

async fn post_budget(State(runtime): Runtime, headers: HeaderMap, Json(body): Json<Value>) -> Response {
    if let Err(response) = owner_request(&headers).await {
        return response;
    }
    respond(match runtime {
        Some(runtime) => runtime.set_budget(&body).await,
        None => Err(unavailable(())),
    })
}

async fn post_objective(
    State(runtime): Runtime,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    if let Err(response) = owner_request(&headers).await {
        return response;
    }
    respond(match runtime {
        Some(runtime) => runtime.set_objective(&body).await,
        None => Err(unavailable(())),
    })
}

/// What one accepted request changes, all in one transaction.
struct Control<'a> {
    key: &'a str,
    /// The setting to store, or `None` when only the events matter.
    setting: Option<&'a Value>,
    payload: Value,
    /// Another event of Mimir, and one more statement.
    rule: Option<NewEvent>,
    sql: String,
    judge_again: Option<&'a str>,
}

impl AgentRuntime {
    /// Everything that the console shows about the limits of the agents.
    pub(super) async fn controls(&self) -> Result<Value, String> {
        let mut client = PgWireClient::checkout_pooled(&self.cfg).await?;
        let time = |column: &str| {
            format!("to_char({column} AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')")
        };
        let rows = client
            .simple_query(&format!(
                "SELECT (SELECT value || jsonb_build_object('changed_at', {}) FROM state_kv \
                    WHERE key = '{}')::text, \
                   (SELECT count(*) FROM agent_event_delivery WHERE state = 'dead')",
                time("updated_at"),
                thor::KILL_SWITCH_KEY
            ))
            .await?
            .rows;
        let row = rows.first().ok_or_else(|| String::from("controls_not_readable"))?;
        let switch: Value = serde_json::from_str(cell(row, 0)).unwrap_or(Value::Null);
        let failed: i64 = cell(row, 1).parse().unwrap_or(0);
        let actions = client.simple_query(&promotion::evidence_sql()).await?.rows;
        let actions: Vec<Value> = actions
            .iter()
            .map(|row| {
                let evidence = Evidence::from_row(row);
                json!({
                    "action_type": evidence.action_type, "description": evidence.description,
                    "mode": evidence.mode(), "executable": evidence.is_executable(),
                    "decided": evidence.decided, "agreed": evidence.agreed,
                    "accuracy": evidence.accuracy().unwrap_or(0.0),
                    "shadow_days": evidence.days, "min_shadow_days": evidence.min_days,
                    "min_shadow_samples": evidence.min_samples,
                    "min_accuracy": evidence.min_accuracy, "ready": evidence.is_ready(),
                    "changed_by": evidence.changed_by, "reason": evidence.reason,
                    "changed_at": evidence.changed_at, "overridden": evidence.overridden,
                    "at_change": evidence.at_change,
                    "returned": evidence.returned,
                })
            })
            .collect();
        let drafts = client
            .simple_query(
                "SELECT substr(key, 7), value->>'rule_id', value->>'resource_type', \
                   value->>'severity', value->>'evidence', value->>'created_at' FROM agent_state \
                 WHERE agent = 'Mimir' AND starts_with(key, 'draft:') \
                   AND value->>'state' = 'waiting' ORDER BY updated_at LIMIT 100",
            )
            .await?
            .rows;
        let drafts: Vec<Value> = drafts
            .iter()
            .map(|row| {
                json!({
                    "candidate_id": cell(row, 0), "rule_id": cell(row, 1),
                    "resource_type": cell(row, 2), "severity": cell(row, 3),
                    "evidence": cell(row, 4).parse::<i64>().unwrap_or(0), "created_at": cell(row, 5),
                })
            })
            .collect();
        // Rules that the agents learned, and drafts that an owner uses. Both can be turned off.
        let learned = client
            .simple_query(&format!(
                "SELECT key, value->>'rule_id', value->>'action_type', value->>'effect', \
                   value->>'reason', {} FROM agent_state WHERE agent = 'Mimir' \
                   AND (starts_with(key, 'active:') \
                     OR (starts_with(key, 'draft:') AND value->>'state' = 'used')) \
                 ORDER BY updated_at DESC, key LIMIT 200",
                time("updated_at")
            ))
            .await?
            .rows;
        let learned: Vec<Value> = learned
            .iter()
            .map(|row| {
                json!({
                    "id": cell(row, 0), "rule_id": cell(row, 1), "action_type": cell(row, 2),
                    "effect": if cell(row, 3).is_empty() { "propose_action" } else { cell(row, 3) },
                    "reason": cell(row, 4), "active_since": cell(row, 5),
                })
            })
            .collect();
        // Only a scope with cost data can have a budget, so the list starts from that data.
        let budgets = client
            .simple_query(&format!(
                "SELECT spend.value::text, budget.value->>'monthly', budget.value->>'actor', {} \
                 FROM agent_state spend LEFT JOIN state_kv budget \
                   ON budget.key = '{}' || substr(spend.key, 7) \
                 WHERE spend.agent = 'Njord' AND starts_with(spend.key, 'spend:') \
                 ORDER BY spend.key LIMIT 200",
                time("budget.updated_at"),
                cost::BUDGET_KEY
            ))
            .await?
            .rows;
        let budgets: Vec<Value> = budgets
            .iter()
            .map(|row| {
                let mut known: Value = serde_json::from_str(cell(row, 0)).unwrap_or(Value::Null);
                known["monthly"] = json!(cell(row, 1).parse::<f64>().ok());
                known["actor"] = json!(cell(row, 2));
                known["changed_at"] = json!(cell(row, 3));
                known
            })
            .collect();
        let objectives = client
            .simple_query(&format!(
                "SELECT known.value::text, goal.value->>'target', goal.value->>'actor', {} \
                 FROM agent_state known LEFT JOIN state_kv goal \
                   ON goal.key = 'agents:' || known.key \
                 WHERE known.agent = 'Heimdall' AND known.key ~ '^(slo|rpo|lat|rto):' \
                 ORDER BY goal.key IS NULL, known.key LIMIT 800",
                time("goal.updated_at")
            ))
            .await?
            .rows;
        let objectives: Vec<Value> = objectives
            .iter()
            .map(|row| {
                let mut known: Value = serde_json::from_str(cell(row, 0)).unwrap_or(Value::Null);
                known["target"] = json!(cell(row, 1).parse::<f64>().ok());
                known["actor"] = json!(cell(row, 2));
                known["changed_at"] = json!(cell(row, 3));
                known
            })
            .collect();
        PgWireClient::checkin_pooled(&self.cfg, client).await;
        let connected = std::env::var("FDAI_EXECUTOR_URL").is_ok_and(|url| !url.trim().is_empty());
        Ok(json!({
            "kill_switch": {
                // The same reading as Thor: a setting that is not clearly off stops all changes.
                "stopped": !switch.is_null() && switch["stopped"] != false,
                "actor": switch["actor"].as_str().unwrap_or(""),
                "reason": switch["reason"].as_str().unwrap_or(""),
                "changed_at": switch["changed_at"],
            },
            "executor_connected": connected,
            "failed_events": failed,
            "actions": actions,
            "drafts": drafts,
            "learned_rules": learned,
            "budgets": budgets,
            "objectives": objectives,
        }))
    }

    /// Answers how the earlier verdicts of a rule would change. It only reads.
    pub(super) async fn what_if(&self, body: &Value) -> Result<Value, Refusal> {
        let field = |name: &str| body[name].as_str().map(str::trim).unwrap_or("");
        let rule = field("rule_id");
        let learned = match field("effect") {
            "" => None,
            _ => Some(
                serde_json::from_value::<LearnedEffect>(body["effect"].clone())
                    .map_err(|_| invalid("Send effect as stop_proposing, require_approval or allow_auto."))?,
            ),
        };
        let action = match field("action_type") {
            "" => None,
            name => Some(self.policy_of(name).await?),
        };
        if rule.is_empty() || (learned.is_none() && action.is_none()) {
            return Err(invalid("Send rule_id, and effect or action_type."));
        }
        let mut client = PgWireClient::checkout_pooled(&self.cfg).await.map_err(unavailable)?;
        let now = learning::Replay { learned: None, action: None };
        let then = learning::Replay { learned, action };
        let now = learning::what_if(&mut client, rule, None, &now).await.map_err(unavailable)?;
        let then = learning::what_if(&mut client, rule, None, &then).await.map_err(unavailable)?;
        PgWireClient::checkin_pooled(&self.cfg, client).await;
        Ok(json!({"rule_id": rule, "now": now, "then": then}))
    }

    async fn policy_of(&self, action: &str) -> Result<ActionPolicy, Refusal> {
        let rows = PgWireClient::query_once(
            &self.cfg,
            &format!(
                "SELECT entry::text FROM state_kv, jsonb_array_elements(value->'action_types') \
                 AS entry WHERE key = '{}' AND entry->>'name' = {} LIMIT 1",
                crate::catalog_materializer::ACTION_TYPE_LIST_KEY,
                pg_quote_literal(action)
            ),
        )
        .await
        .map_err(unavailable)?
        .rows;
        rows.first()
            .and_then(|row| serde_json::from_str::<Value>(cell(row, 0)).ok())
            .and_then(|entry| ActionPolicy::from_catalog(&entry, false, "t0"))
            .ok_or_else(unknown_action)
    }

    /// Uses a drafted rule with the action that the owner chose, or discards it.
    pub(super) async fn decide_draft(&self, body: &Value) -> Result<Value, Refusal> {
        let (actor, reason) = requester(body)?;
        let candidate = body["candidate_id"].as_str().unwrap_or("").trim();
        let uses = match body["decision"].as_str() {
            Some("use") => true,
            Some("discard") => false,
            _ => return Err(invalid("Send decision as use or discard.")),
        };
        let action = body["action_type"].as_str().unwrap_or("").trim();
        if uses {
            self.policy_of(action).await?;
        }
        let key = learning::draft_key(candidate);
        let rows = PgWireClient::query_once(
            &self.cfg,
            &format!(
                "SELECT value::text FROM agent_state WHERE agent = 'Mimir' AND key = {}",
                pg_quote_literal(&key)
            ),
        )
        .await
        .map_err(unavailable)?
        .rows;
        let mut draft = rows
            .first()
            .and_then(|row| serde_json::from_str::<Value>(cell(row, 0)).ok())
            .ok_or_else(|| {
                let message = String::from("This draft does not exist.");
                (StatusCode::NOT_FOUND, "unknown_draft", message)
            })?;
        let decided = || {
            let message = String::from("Someone already decided about this draft.");
            (StatusCode::CONFLICT, "draft_already_decided", message)
        };
        if draft["state"] != "waiting" {
            return Err(decided());
        }
        let state = if uses { "used" } else { "discarded" };
        for (field, value) in
            [("state", state), ("action_type", action), ("actor", &actor), ("reason", &reason)]
        {
            draft[field] = json!(value);
        }
        let mut payload = draft.clone();
        payload["candidate_id"] = json!(candidate);
        payload["state"] = json!(format!("draft_{state}"));
        let rule = uses.then(|| {
            let rule = json!({
                "kind": "signal_action", "state": "active", "rule_id": draft["rule_id"],
                "action_type": action, "candidate_id": candidate, "reason": reason, "actor": actor,
            });
            NewEvent::new(topic::RULE, candidate, format!("rule:{candidate}"), rule)
        });
        let sql = format!(
            // Fails when another request decided first, so only one decision counts.
            "UPDATE agent_state SET value = {}::jsonb, updated_at = clock_timestamp() \
             WHERE agent = 'Mimir' AND key = {} AND value->>'state' = 'waiting' RETURNING key",
            json_literal(&draft),
            pg_quote_literal(&key)
        );
        let control = Control {
            key: &key, setting: None, payload, rule, sql, judge_again: None,
        };
        if !self.store_control(control).await? {
            return Err(decided());
        }
        Ok(json!({"candidate_id": candidate, "state": state, "action_type": action}))
    }

    /// Turns off a rule that the agents learned, or a draft that an owner uses. Forseti then judges
    /// as if the rule had never existed.
    pub(super) async fn withdraw_rule(&self, body: &Value) -> Result<Value, Refusal> {
        let (actor, reason) = requester(body)?;
        let id = body["id"].as_str().unwrap_or("").trim();
        let drafted = id.starts_with("draft:");
        if !drafted && !id.starts_with("active:") {
            return Err(invalid("Send the id of a rule from the list."));
        }
        let unknown = || {
            let message = String::from("This rule is not in use.");
            (StatusCode::NOT_FOUND, "rule_not_in_use", message)
        };
        let is_used = if drafted { " AND value->>'state' = 'used'" } else { "" };
        let this = format!("agent = 'Mimir' AND key = {}{is_used}", pg_quote_literal(id));
        let rows = PgWireClient::query_once(
            &self.cfg,
            &format!("SELECT value::text, updated_at::text FROM agent_state WHERE {this}"),
        )
        .await
        .map_err(unavailable)?
        .rows;
        let row = rows.first().ok_or_else(unknown)?;
        let known: Value = serde_json::from_str(cell(row, 0)).map_err(unavailable)?;
        // Fails when somebody else changed the rule in between.
        let same = format!("{this} AND updated_at = {}::timestamptz", pg_quote_literal(cell(row, 1)));
        let sql = if drafted {
            format!(
                "UPDATE agent_state SET value = value || '{{\"state\": \"withdrawn\"}}', \
                   updated_at = clock_timestamp() WHERE {same} RETURNING key"
            )
        } else {
            format!("DELETE FROM agent_state WHERE {same} RETURNING key")
        };
        let rule = json!({
            "kind": if drafted { "signal_action" } else { "learned" }, "state": "withdrawn",
            "rule_id": known["rule_id"], "action_type": known["action_type"],
            "effect": known["effect"], "candidate_id": known["candidate_id"],
            "reason": reason, "actor": actor,
        });
        let mut payload = rule.clone();
        payload["state"] = json!("rule_withdrawn");
        let field = |name: &str| known[name].as_str().unwrap_or("").to_string();
        let (name, action) = (field("rule_id"), field("action_type"));
        let round = crate::pantheon_control_loop::new_audit_event_id();
        // In the order of the rule, so an earlier activation never overtakes the withdrawal.
        let event = NewEvent::new(topic::RULE, id, format!("rule-withdrawn:{id}:{round}"), rule)
            .ordered_by(format!("{name}|{action}"));
        let control = Control {
            key: id, setting: None, payload, rule: Some(event), sql, judge_again: None,
        };
        if !self.store_control(control).await? {
            return Err(unknown());
        }
        Ok(json!({"id": id, "rule_id": name, "action_type": action, "state": "withdrawn"}))
    }

    /// Sets the monthly budget of a scope that has cost data. An amount of 0 removes the budget.
    pub(super) async fn set_budget(&self, body: &Value) -> Result<Value, Refusal> {
        let (actor, reason) = requester(body)?;
        let field = |name: &str| body[name].as_str().map(str::trim).unwrap_or("");
        let series = format!("{}|{}", field("scope"), field("currency"));
        let monthly = body["monthly"]
            .as_f64()
            .filter(|amount| (0.0..=1e12).contains(amount))
            .ok_or_else(|| invalid("Send monthly as an amount of 0 or more."))?;
        let key = format!("{}{series}", cost::BUDGET_KEY);
        let known = PgWireClient::query_once(
            &self.cfg,
            &format!(
                "SELECT 1 FROM agent_state WHERE agent = 'Njord' AND key = {}",
                pg_quote_literal(&format!("spend:{series}"))
            ),
        )
        .await
        .map_err(unavailable)?
        .rows;
        if known.is_empty() {
            let message = String::from("No cost was collected for this scope in this currency.");
            return Err((StatusCode::NOT_FOUND, "unknown_cost_scope", message));
        }
        // The next check is due now, so the answer does not wait for hours.
        let sql = |statement: &str| {
            // fdai-ignore: fdai-ql/rust-sqli-format reason=every statement passed in is built from quoted literals
            format!(
                "{statement}; UPDATE agent_state SET value = '{{\"at_s\": 0}}' \
                 WHERE agent = 'Njord' AND key = 'budget-check'; SELECT 1"
            )
        };
        let setting = json!({
            "scope": field("scope"), "currency": field("currency"), "monthly": monthly,
            "actor": actor, "reason": reason,
        });
        let mut payload = setting.clone();
        payload["state"] = json!(if monthly > 0.0 { "budget_set" } else { "budget_removed" });
        payload["target"] = json!(series);
        let delete = format!("DELETE FROM state_kv WHERE key = {}", pg_quote_literal(&key));
        let control = Control {
            key: &key, setting: (monthly > 0.0).then_some(&setting), payload, rule: None,
            sql: sql(&delete), judge_again: None,
        };
        self.store_control(control).await?;
        Ok(setting)
    }

    /// Sets the share of good requests that a service must reach, the hours of data that an owner
    /// accepts to lose, the hours that an incident may last, or the slowest response time that an owner
    /// accepts. A target of 0 removes the objective.
    pub(super) async fn set_objective(&self, body: &Value) -> Result<Value, Refusal> {
        let (actor, reason) = requester(body)?;
        let resource = body["resource_ref"].as_str().map(str::trim).unwrap_or("");
        let (prefix, range, message) = match body["measure"].as_str() {
            None => (
                objectives::OBJECTIVE_KEY,
                50.0..=99.999,
                "Send target as a percentage from 50 to 99.999, or 0.",
            ),
            Some("recovery_point") => {
                (recovery_points::RECOVERY_KEY, 1.0..=720.0, "Send target as hours from 1 to 720, or 0.")
            }
            Some("recovery_time") => (
                recovery_times::RECOVERY_TIME_KEY,
                0.25..=720.0,
                "Send target as hours from 0.25 to 720, or 0.",
            ),
            Some("response_time") => (
                response_times::RESPONSE_KEY,
                10.0..=60_000.0,
                "Send target as milliseconds from 10 to 60000, or 0.",
            ),
            Some(_) => return Err(invalid("Unknown measure.")),
        };
        let target = body["target"]
            .as_f64()
            .filter(|target| *target == 0.0 || range.contains(target))
            .ok_or_else(|| invalid(message))?;
        let key = format!("{prefix}{resource}");
        let known = PgWireClient::query_once(
            &self.cfg,
            &format!(
                "SELECT 1 FROM agent_state WHERE agent = 'Heimdall' AND key = {}",
                pg_quote_literal(key.trim_start_matches("agents:"))
            ),
        )
        .await
        .map_err(unavailable)?
        .rows;
        if known.is_empty() {
            let message = String::from("FDAI has no such measurement of this resource.");
            return Err((StatusCode::NOT_FOUND, "unknown_objective_resource", message));
        }
        let setting = json!({
            "resource_ref": resource, "target": target, "actor": actor, "reason": reason,
            "measure": body["measure"],
        });
        let mut payload = setting.clone();
        payload["state"] = json!(if target > 0.0 { "objective_set" } else { "objective_removed" });
        // The next check is due now, so the answer does not wait.
        let delete = format!(
            "DELETE FROM state_kv WHERE key = {}; UPDATE agent_state SET value = '{{\"at_s\": 0}}' \
             WHERE agent = 'Heimdall' AND key = 'slo-check'; SELECT 1",
            pg_quote_literal(&key)
        );
        payload["objective"] = json!(target);
        payload["target"] = json!(resource);
        let control = Control {
            key: &key, setting: (target > 0.0).then_some(&setting), payload, rule: None,
            sql: delete, judge_again: None,
        };
        self.store_control(control).await?;
        Ok(setting)
    }

    /// Stops every new change, or allows changes again.
    pub(super) async fn set_kill_switch(&self, body: &Value) -> Result<Value, Refusal> {
        let (actor, reason) = requester(body)?;
        let stopped = body["stopped"].as_bool().ok_or_else(|| invalid("Send stopped as a boolean."))?;
        let setting = json!({"stopped": stopped, "actor": actor, "reason": reason});
        let state = if stopped { "changes_stopped" } else { "changes_allowed" };
        self.store_setting(thor::KILL_SWITCH_KEY, &setting, state, None).await?;
        Ok(setting)
    }

    /// Lets an action type change resources, or returns it to shadow mode.
    ///
    /// Shadow mode is always possible. Enforce mode needs the evidence that the catalog asks for, or
    /// `override`, with which an owner goes ahead before it is complete. An override skips nothing
    /// else: approval, the tested undo and every check before a change stay as they are.
    pub(super) async fn set_action_mode(&self, body: &Value) -> Result<Value, Refusal> {
        let (actor, reason) = requester(body)?;
        let action = body["action_type"].as_str().unwrap_or("").to_string();
        let mode = body["mode"].as_str().unwrap_or("");
        if action.is_empty() || !matches!(mode, "shadow" | "enforce") {
            return Err(invalid("Send action_type, and mode as shadow or enforce."));
        }
        let evidence = self.promotion_evidence(&action).await?;
        if mode == "enforce" && !evidence.is_executable() {
            let message = String::from("The isolated executor cannot perform this action type.");
            return Err((StatusCode::CONFLICT, "no_executor_for_action", message));
        }
        let is_early = mode == "enforce" && !evidence.is_enough();
        if is_early && body["override"] != true {
            let message = format!(
                "People decided {} shadow cases in {} days and agreed with {:.0}%. \
                 This action type needs {} cases, {} days and {:.0}%.",
                evidence.decided,
                evidence.days.unwrap_or(0),
                evidence.accuracy().unwrap_or(0.0) * 100.0,
                evidence.min_samples,
                evidence.min_days,
                evidence.min_accuracy * 100.0,
            );
            return Err((StatusCode::CONFLICT, "not_enough_shadow_evidence", message));
        }
        let setting = json!({
            "action_type": action, "mode": mode, "actor": actor, "reason": reason,
            "promotion_kind": if is_early { promotion::OVERRIDE } else { "gate_evidence" },
            "evidence": {
                "gate_status": evidence.gate_status(),
                "decided": evidence.decided, "accuracy": evidence.accuracy(),
                "shadow_days": evidence.days, "min_shadow_samples": evidence.min_samples,
                "min_accuracy": evidence.min_accuracy, "min_shadow_days": evidence.min_days,
            },
            // What the owner knew about the change that took this action back.
            "after_return": evidence.returned,
        });
        let state = format!("action_mode_{}", if is_early { "override" } else { mode });
        self.store_setting(&forseti::mode_key(&action), &setting, &state, Some(&action)).await?;
        Ok(setting)
    }

    /// How often people agreed with this action type in shadow mode, and what the catalog asks for.
    async fn promotion_evidence(&self, action: &str) -> Result<Evidence, Refusal> {
        PgWireClient::query_once(&self.cfg, &promotion::evidence_sql())
            .await
            .map_err(unavailable)?
            .rows
            .iter()
            .map(|row| Evidence::from_row(row))
            .find(|evidence| evidence.action_type == action)
            .ok_or_else(unknown_action)
    }

    /// Runs one statement that returns a row for each change, and records who asked for it.
    pub(super) async fn store_with_event(
        &self,
        sql: &str,
        about: &str,
        payload: Value,
    ) -> Result<bool, Refusal> {
        self.store_control(Control {
            key: about, setting: None, payload, rule: None, sql: sql.to_string(), judge_again: None,
        })
        .await
    }

    async fn store_setting(
        &self,
        key: &str,
        setting: &Value,
        state: &str,
        judge_again: Option<&str>,
    ) -> Result<(), Refusal> {
        let mut payload = setting.clone();
        payload["state"] = json!(state);
        let control = Control {
            key, setting: Some(setting), payload, rule: None, sql: String::new(), judge_again,
        };
        self.store_control(control).await.map(|_| ())
    }

    /// Stores what a request changes, its audit event, and the judgments that it makes necessary.
    /// Returns false, and changes nothing, when the extra statement found no row.
    async fn store_control(&self, control: Control<'_>) -> Result<bool, Refusal> {
        let round = crate::pantheon_control_loop::new_audit_event_id();
        let (key, mut payload) = (control.key, control.payload);
        payload["action_kind"] =
            json!(format!("governance.{}", payload["state"].as_str().unwrap_or("")));
        let event = NewEvent::new(
            topic::POLICY,
            format!("control:{key}"),
            format!("control:{key}:{round}"),
            payload,
        );
        let mut client = PgWireClient::checkout_pooled(&self.cfg).await.map_err(unavailable)?;
        let stored = async {
            client.simple_query("BEGIN").await?;
            if !control.sql.is_empty() && client.simple_query(&control.sql).await?.rows.is_empty() {
                client.simple_query("ROLLBACK").await?;
                return Ok(false);
            }
            if let Some(setting) = control.setting {
                client
                    .simple_query(&format!(
                        "INSERT INTO state_kv (key, value, updated_at) \
                         VALUES ({}, {}::jsonb, clock_timestamp()) ON CONFLICT (key) DO UPDATE \
                         SET value = EXCLUDED.value, updated_at = clock_timestamp()",
                        pg_quote_literal(key),
                        json_literal(setting)
                    ))
                    .await?;
            }
            store::publish(&mut client, AgentName::Mimir, &event, None, 0).await?;
            if let Some(rule) = &control.rule {
                store::publish(&mut client, AgentName::Mimir, rule, None, 0).await?;
            }
            if let Some(action) = control.judge_again {
                forseti::judge_again(&mut client, action, None, "", &round).await?;
            }
            client.simple_query("COMMIT").await.map(|_| true)
        }
        .await;
        match stored {
            Ok(stored) => {
                PgWireClient::checkin_pooled(&self.cfg, client).await;
                self.wake.notify_waiters();
                Ok(stored)
            }
            Err(error) => {
                let _ = client.terminate().await;
                Err(unavailable::<String>(error))
            }
        }
    }
}

fn unknown_action() -> Refusal {
    let message = String::from("The catalog has no such action type.");
    (StatusCode::NOT_FOUND, "unknown_action_type", message)
}
