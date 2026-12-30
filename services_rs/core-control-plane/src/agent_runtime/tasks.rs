// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Stored Python tasks and their schedules.
//!
//! An owner stores a task and plans it. Nothing here runs it: Huginn turns a due time into a
//! signal, Forseti judges it, a person approves each run, and only the executor starts it.

use super::controls::{invalid, owner_request, requester, respond, unavailable, Refusal, Runtime};
use super::store::{cell, json_literal};
use super::AgentRuntime;
use fdai_agents::change::azure_type;
use fdai_agents::python_task::{Cron, PythonTask};
use fdai_agents::{spec::topic, AgentName, NewEvent};
use fdai_contracts::digest::sha256_hex_raw;
use fdai_http_runtime::axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::{get, post},
    Json, Router,
};
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgWireClient};
use fdai_http_runtime::serde_json::{self, json, Value};

/// Marks the schedules that belong to the agents.
pub(super) const EVENT_TYPE: &str = "agents.python-task";
const VM: &str = "microsoft.compute/virtualmachines";

pub(super) fn routes() -> Router<Option<AgentRuntime>> {
    Router::new()
        .route("/internal/agents/python-tasks", get(get_tasks).post(post_task))
        .route("/internal/agents/python-schedule", post(post_schedule))
}

async fn get_tasks(State(runtime): Runtime, headers: HeaderMap) -> Response {
    if let Err(response) = super::controls::operator_request(&headers).await {
        return response;
    }
    respond(match runtime {
        Some(runtime) => runtime.python_tasks().await.map_err(unavailable),
        None => Err(unavailable(())),
    })
}

async fn post_task(State(runtime): Runtime, headers: HeaderMap, Json(body): Json<Value>) -> Response {
    if let Err(response) = owner_request(&headers).await {
        return response;
    }
    respond(match runtime {
        Some(runtime) => runtime.store_python_task(&body).await,
        None => Err(unavailable(())),
    })
}

async fn post_schedule(State(runtime): Runtime, headers: HeaderMap, Json(body): Json<Value>) -> Response {
    if let Err(response) = owner_request(&headers).await {
        return response;
    }
    respond(match runtime {
        Some(runtime) => runtime.plan_python_task(&body).await,
        None => Err(unavailable(())),
    })
}

fn conflict(code: &'static str, message: &str) -> Refusal {
    (StatusCode::CONFLICT, code, message.to_string())
}

impl AgentRuntime {
    /// The stored tasks without their content, and the schedules.
    pub(super) async fn python_tasks(&self) -> Result<Value, String> {
        let sql = format!(
            "SELECT (SELECT COALESCE(jsonb_agg(jsonb_build_object('artifact_ref', artifact_ref, \
                 'task_id', task_id, 'version', version, 'entrypoint', manifest->>'entrypoint', \
                 'timeout_seconds', manifest->'timeout_seconds', 'created_by', created_by, \
                 'created_at', created_at) ORDER BY created_at DESC), '[]') \
               FROM (SELECT * FROM python_task_artifact ORDER BY created_at DESC LIMIT 200) t)::text, \
             (SELECT COALESCE(jsonb_agg(jsonb_build_object('schedule_id', task_id, 'name', name, \
                 'cron', cron_expression, 'artifact_ref', event_payload->'artifact_ref', \
                 'reason', event_payload->'reason', 'resource_ref', resource_ref, \
                 'enabled', enabled, 'last_run', last_run, 'created_by', created_by) \
                 ORDER BY task_id), '[]') \
               FROM (SELECT * FROM scheduled_task WHERE event_type = '{EVENT_TYPE}' \
                 ORDER BY task_id LIMIT 200) s)::text"
        );
        let rows = PgWireClient::query_once(&self.cfg, &sql).await?.rows;
        let row = rows.first().ok_or_else(|| String::from("python_tasks_not_readable"))?;
        let parse = |index| serde_json::from_str::<Value>(cell(row, index)).unwrap_or(json!([]));
        Ok(json!({"tasks": parse(0), "schedules": parse(1), "time_zone": "UTC"}))
    }

    /// Stores a task once. The same version with another content is refused.
    pub(super) async fn store_python_task(&self, body: &Value) -> Result<Value, Refusal> {
        let (actor, reason) = requester(body)?;
        let task: PythonTask = serde_json::from_value(body["task"].clone()).map_err(|_| {
            invalid("Send task with task_id, version, entrypoint, files, and timeout_seconds.")
        })?;
        task.check().map_err(|code| invalid(&format!("The task is not valid: {code}.")))?;
        let hash = sha256_hex_raw(task.canonical().as_bytes());
        let reference = task.reference(&hash);
        let known = format!(
            "SELECT artifact_ref FROM python_task_artifact WHERE task_id = {} AND version = {}",
            pg_quote_literal(&task.task_id),
            pg_quote_literal(&task.version)
        );
        let insert = format!(
            "INSERT INTO python_task_artifact \
               (artifact_ref, task_id, version, artifact_hash, manifest, created_by) \
             VALUES ({}, {}, {}, '{hash}', {}::jsonb, {}) ON CONFLICT DO NOTHING RETURNING 1",
            pg_quote_literal(&reference),
            pg_quote_literal(&task.task_id),
            pg_quote_literal(&task.version),
            json_literal(&json!(task)),
            pg_quote_literal(&actor),
        );
        let payload = json!({
            "state": "python_task_stored", "artifact_ref": reference, "actor": actor,
            "reason": reason,
        });
        if !self.store_with_event(&insert, &reference, payload).await? {
            let rows = PgWireClient::query_once(&self.cfg, &known).await.map_err(unavailable)?.rows;
            if rows.first().is_none_or(|row| cell(row, 0) != reference) {
                return Err(conflict(
                    "task_version_exists",
                    "This version already has another content. Use a new version.",
                ));
            }
        }
        Ok(json!({"artifact_ref": reference}))
    }

    /// Creates or replaces a schedule. A changed schedule counts from now on.
    pub(super) async fn plan_python_task(&self, body: &Value) -> Result<Value, Refusal> {
        let (actor, reason) = requester(body)?;
        let field = |name: &str| body[name].as_str().map(str::trim).unwrap_or("");
        let (id, cron, artifact, resource) =
            (field("schedule_id"), field("cron"), field("artifact_ref"), field("resource_ref"));
        let named = (3..=80).contains(&id.len())
            && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        if !named {
            return Err(invalid("Send schedule_id with 3 to 80 small letters, digits, or hyphens."));
        }
        if body["enabled"] == false {
            return self.stop_python_schedule(id, &actor, &reason).await;
        }
        if Cron::parse(cron).is_none() {
            return Err(invalid("Send cron with five fields, such as 30 2 * * 1-5. Times are UTC."));
        }
        if !(10..=200).contains(&reason.chars().count()) {
            return Err(invalid("Send a reason with 10 to 200 characters."));
        }
        let facts = format!(
            "SELECT EXISTS (SELECT 1 FROM python_task_artifact WHERE artifact_ref = {}), \
             EXISTS (SELECT 1 FROM ontology_resource WHERE id = {} AND object_type = 'Resource'), \
             EXISTS (SELECT 1 FROM scheduled_task WHERE task_id = {} AND event_type <> '{EVENT_TYPE}')",
            pg_quote_literal(artifact),
            pg_quote_literal(resource),
            pg_quote_literal(id),
        );
        let rows = PgWireClient::query_once(&self.cfg, &facts).await.map_err(unavailable)?.rows;
        let shows = |index| rows.first().is_some_and(|row| cell(row, index) == "t");
        let missing = |code, message: &str| (StatusCode::NOT_FOUND, code, message.to_string());
        if !shows(0) {
            return Err(missing("unknown_task", "This task is not stored."));
        }
        if !shows(1) || azure_type(resource) != VM {
            return Err(missing("unknown_machine", "The inventory has no such virtual machine."));
        }
        if shows(2) {
            return Err(conflict("schedule_id_in_use", "Another feature uses this schedule_id."));
        }
        let since = self.python_now_s().await?;
        let plan = json!({"artifact_ref": artifact, "reason": reason, "since_s": since});
        let upsert = format!(
            "INSERT INTO scheduled_task (task_id, name, interval_seconds, event_type, created_by, \
               event_payload, resource_ref, enabled, cron_expression, schedule_kind) \
             VALUES ({id}, {id}, 60, '{EVENT_TYPE}', {actor}, {plan}::jsonb, {resource}, TRUE, \
               {cron}, 'cron') \
             ON CONFLICT (task_id) DO UPDATE SET created_by = EXCLUDED.created_by, \
               event_payload = EXCLUDED.event_payload, resource_ref = EXCLUDED.resource_ref, \
               enabled = TRUE, \
               cron_expression = EXCLUDED.cron_expression \
             RETURNING task_id",
            id = pg_quote_literal(id),
            actor = pg_quote_literal(&actor),
            plan = json_literal(&plan),
            resource = pg_quote_literal(resource),
            cron = pg_quote_literal(cron),
        );
        let payload = json!({
            "state": "python_schedule_set",
            "schedule_id": id, "cron": cron, "artifact_ref": artifact, "resource_ref": resource,
            "actor": actor, "reason": reason,
        });
        self.store_with_event(&upsert, id, payload).await?;
        Ok(json!({"schedule_id": id, "enabled": true}))
    }

    /// Stopping always works, also when the machine or the task no longer exists.
    async fn stop_python_schedule(
        &self,
        id: &str,
        actor: &str,
        reason: &str,
    ) -> Result<Value, Refusal> {
        let sql = format!(
            "UPDATE scheduled_task SET enabled = FALSE \
             WHERE task_id = {} AND event_type = '{EVENT_TYPE}' RETURNING task_id",
            pg_quote_literal(id)
        );
        let payload = json!({
            "state": "python_schedule_stopped", "schedule_id": id, "actor": actor, "reason": reason,
        });
        if !self.store_with_event(&sql, id, payload).await? {
            let message = String::from("There is no schedule with this name.");
            return Err((StatusCode::NOT_FOUND, "unknown_schedule", message));
        }
        Ok(json!({"schedule_id": id, "enabled": false}))
    }

    async fn python_now_s(&self) -> Result<i64, Refusal> {
        let sql = "SELECT floor(extract(epoch FROM clock_timestamp()))::bigint";
        let rows = PgWireClient::query_once(&self.cfg, sql).await.map_err(unavailable)?.rows;
        rows.first().and_then(|row| cell(row, 0).parse().ok()).ok_or_else(|| unavailable(()))
    }
}

/// The signal for one due time of a schedule.
pub(super) fn due_event(
    schedule: &str,
    resource: &str,
    plan: &Value,
    people: &[&str],
    due_s: i64,
) -> NewEvent {
    let key = format!("schedule:{schedule}:{due_s}");
    let run = format!("run-{}", &sha256_hex_raw(key.as_bytes())[..24]);
    let payload = json!({
        "kind": "signal.schedule", "schedule_id": schedule, "resource_ref": resource,
        "resource_type": "compute.vm", "severity": "low", "due_at_s": due_s,
        "reason": plan["reason"],
        // Who stored the code and who planned it. Neither may approve the run.
        "requested_by": people,
        "parameters": {
            "artifact_ref": plan["artifact_ref"], "target_resource_ref": resource,
            "run_id": run, "reason": plan["reason"],
        },
    });
    debug_assert!(fdai_agents::spec::owner_of(topic::EVENT) == Some(AgentName::Huginn));
    NewEvent::new(topic::EVENT, run, key, payload).ordered_by(resource)
}
