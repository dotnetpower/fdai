//! What an operator can control: stop all changes, promote an action type, and retry failed events.
//!
//! Every accepted request becomes an `object.policy` event, so Saga audits who asked for it.

use super::agents::{forseti, thor};
use super::store::{self, cell, json_literal};
use super::AgentRuntime;
use fdai_agents::{spec::topic, AgentName, NewEvent};
use fdai_http_runtime::axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::post,
    Json, Router,
};
use fdai_http_runtime::json_no_store;
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgWireClient};
use fdai_http_runtime::serde_json::{json, Value};

type Runtime = State<Option<AgentRuntime>>;

/// A refusal has a stable code and a sentence that tells the operator what to do.
type Refusal = (StatusCode, &'static str, String);

pub(super) fn routes(runtime: Option<AgentRuntime>) -> Router {
    Router::new()
        .route("/internal/agents/redrive", post(post_redrive))
        .route("/internal/agents/kill-switch", post(post_kill_switch))
        .route("/internal/agents/action-mode", post(post_action_mode))
        .with_state(runtime)
}

fn respond(result: Result<Value, Refusal>) -> Response {
    match result {
        Ok(body) => json_no_store(StatusCode::OK, body),
        Err((status, code, message)) => {
            json_no_store(status, json!({"error": code, "message": message}))
        }
    }
}

fn unavailable<E>(_: E) -> Refusal {
    let message = String::from("The agents' database is not available. Try again.");
    (StatusCode::SERVICE_UNAVAILABLE, "agent_runtime_unavailable", message)
}

fn invalid(message: &str) -> Refusal {
    (StatusCode::BAD_REQUEST, "invalid_request", message.to_string())
}

/// Who asks, and why. Both go to the audit chain.
fn requester(body: &Value) -> Result<(String, String), Refusal> {
    let field = |name: &str| body[name].as_str().map(str::trim).unwrap_or("").to_string();
    let (actor, reason) = (field("actor"), field("reason"));
    if actor.is_empty() || reason.is_empty() || actor.len() > 200 || reason.len() > 1000 {
        return Err(invalid("Send the actor and the reason."));
    }
    Ok((actor, reason))
}

async fn post_redrive(State(runtime): Runtime, headers: HeaderMap) -> Response {
    if let Err(response) =
        crate::effect_observation_gateway::require_internal_control_operator(&headers).await
    {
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

async fn post_kill_switch(
    State(runtime): Runtime,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    if let Err(response) =
        crate::effect_observation_gateway::require_internal_control_owner(&headers).await
    {
        return response;
    }
    let result = match runtime {
        Some(runtime) => runtime.set_kill_switch(&body).await,
        None => Err(unavailable(())),
    };
    respond(result)
}

async fn post_action_mode(
    State(runtime): Runtime,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    if let Err(response) =
        crate::effect_observation_gateway::require_internal_control_owner(&headers).await
    {
        return response;
    }
    let result = match runtime {
        Some(runtime) => runtime.set_action_mode(&body).await,
        None => Err(unavailable(())),
    };
    respond(result)
}

impl AgentRuntime {
    /// Stops every new change, or allows changes again.
    pub(super) async fn set_kill_switch(&self, body: &Value) -> Result<Value, Refusal> {
        let (actor, reason) = requester(body)?;
        let stopped = body["stopped"].as_bool().ok_or_else(|| invalid("Send stopped as a boolean."))?;
        let setting = json!({"stopped": stopped, "actor": actor, "reason": reason});
        let state = if stopped { "changes_stopped" } else { "changes_allowed" };
        self.store_control(thor::KILL_SWITCH_KEY, &setting, state, None).await?;
        Ok(setting)
    }

    /// Lets an action type change resources, or returns it to shadow mode.
    ///
    /// Shadow mode is always possible. Enforce mode needs the evidence that the catalog asks for.
    pub(super) async fn set_action_mode(&self, body: &Value) -> Result<Value, Refusal> {
        let (actor, reason) = requester(body)?;
        let action = body["action_type"].as_str().unwrap_or("").to_string();
        let mode = body["mode"].as_str().unwrap_or("");
        if action.is_empty() || !matches!(mode, "shadow" | "enforce") {
            return Err(invalid("Send action_type, and mode as shadow or enforce."));
        }
        let evidence = self.promotion_evidence(&action).await?;
        if mode == "enforce" {
            let enough = evidence["decided"].as_i64() >= evidence["min_shadow_samples"].as_i64();
            let accurate = evidence["accuracy"].as_f64() >= evidence["min_accuracy"].as_f64();
            if !enough || !accurate {
                let message = format!(
                    "People decided {} shadow cases and agreed with {:.0}%. This action type needs {} cases and {:.0}%.",
                    evidence["decided"],
                    evidence["accuracy"].as_f64().unwrap_or(0.0) * 100.0,
                    evidence["min_shadow_samples"],
                    evidence["min_accuracy"].as_f64().unwrap_or(1.0) * 100.0,
                );
                return Err((StatusCode::CONFLICT, "not_enough_shadow_evidence", message));
            }
        }
        let setting = json!({
            "action_type": action, "mode": mode, "actor": actor, "reason": reason,
            "evidence": evidence,
        });
        let state = format!("action_mode_{mode}");
        self.store_control(&forseti::mode_key(&action), &setting, &state, Some(&action)).await?;
        Ok(setting)
    }

    /// How often people agreed with this action type in shadow mode, and what the catalog asks for.
    async fn promotion_evidence(&self, action: &str) -> Result<Value, Refusal> {
        let name = pg_quote_literal(action);
        let rows = PgWireClient::query_once(
            &self.cfg,
            &format!(
                "SELECT entry->>'min_shadow_samples', entry->>'min_accuracy', cases.decided, \
                   cases.agreed \
                 FROM state_kv, jsonb_array_elements(value->'action_types') AS entry, \
                   (SELECT count(*) AS decided, \
                      count(*) FILTER (WHERE outcome_label = 'agreed_in_shadow') AS agreed \
                    FROM case_history WHERE purpose = 'agent_learning' \
                      AND metadata->>'action_type' = {name} \
                      AND metadata->>'person_decided' = 'true' \
                      AND outcome_label IN ('agreed_in_shadow', 'rejected')) AS cases \
                 WHERE key = '{}' AND entry->>'name' = {name} LIMIT 1",
                crate::catalog_materializer::ACTION_TYPE_LIST_KEY
            ),
        )
        .await
        .map_err(unavailable)?
        .rows;
        let row = rows.first().ok_or_else(|| {
            let message = String::from("The catalog has no such action type.");
            (StatusCode::NOT_FOUND, "unknown_action_type", message)
        })?;
        let number = |index: usize| cell(row, index).parse::<f64>().ok();
        let (decided, agreed) = (number(2).unwrap_or(0.0), number(3).unwrap_or(0.0));
        // A catalog entry without limits gets strict ones.
        Ok(json!({
            "min_shadow_samples": number(0).unwrap_or(100.0) as i64,
            "min_accuracy": number(1).unwrap_or(1.0),
            "decided": decided as i64,
            "accuracy": if decided > 0.0 { agreed / decided } else { 0.0 },
        }))
    }

    /// Stores a setting, its audit event, and the judgments that it makes necessary, all at once.
    async fn store_control(
        &self,
        key: &str,
        setting: &Value,
        state: &str,
        judge_again: Option<&str>,
    ) -> Result<(), Refusal> {
        let round = crate::pantheon_control_loop::new_audit_event_id();
        let mut payload = setting.clone();
        payload["state"] = json!(state);
        payload["action_kind"] = json!(format!("governance.{state}"));
        payload["actor"] = setting["actor"].clone();
        let event = NewEvent::new(
            topic::POLICY,
            format!("control:{key}"),
            format!("control:{key}:{round}"),
            payload,
        );
        let mut client = PgWireClient::checkout_pooled(&self.cfg).await.map_err(unavailable)?;
        let stored = async {
            client.simple_query("BEGIN").await?;
            client
                .simple_query(&format!(
                    "INSERT INTO state_kv (key, value, updated_at) \
                     VALUES ({}, {}::jsonb, clock_timestamp()) ON CONFLICT (key) DO UPDATE \
                     SET value = EXCLUDED.value, updated_at = clock_timestamp()",
                    pg_quote_literal(key),
                    json_literal(setting)
                ))
                .await?;
            store::publish(&mut client, AgentName::Mimir, &event, None, 0).await?;
            if let Some(action) = judge_again {
                forseti::judge_again(&mut client, action, None, &round).await?;
            }
            client.simple_query("COMMIT").await
        }
        .await;
        if let Err(error) = stored {
            let _ = client.terminate().await;
            return Err(unavailable(error));
        }
        PgWireClient::checkin_pooled(&self.cfg, client).await;
        self.wake.notify_waiters();
        Ok(())
    }
}
