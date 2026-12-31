// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Operator controls of the agent runtime: the emergency stop, the mode of each action type, the
//! retry of failed events, the decision on drafted and learned rules, monthly budgets,
//! service objectives, and scheduled Python tasks.
//!
//! Core owns the state and every rule about it. Core cannot tell who asked, because the Console
//! adds its own service credential, so the role check and the actor are settled here.

use super::*;
use crate::domains::operations::CoreUnavailable;
use crate::domains::service_bridge::{forward_json, BACKEND_TIMEOUT, BACKEND_UNREACHABLE};
use crate::mutation_auth::{verify_mutation_auth, MutationAuthPolicy};
use axum::http::Method;

/// These requests change what may happen to real resources, so a console without any sign-in
/// refuses them instead of accepting them as a dry run.
const OWNER: MutationAuthPolicy = MutationAuthPolicy {
    require_credential_when_offline: true,
    ..MutationAuthPolicy::owner_write()
};
const OPERATOR: MutationAuthPolicy = MutationAuthPolicy {
    require_credential_when_offline: true,
    ..MutationAuthPolicy::operator_write()
};

pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/agents/controls", get(read_controls))
        .route("/api/v1/agents/controls/kill-switch", post(set_kill_switch))
        .route("/api/v1/agents/controls/action-mode", post(set_action_mode))
        .route("/api/v1/agents/controls/redrive", post(redrive))
        .route("/api/v1/agents/controls/rule-draft", post(decide_rule_draft))
        .route("/api/v1/agents/controls/rule-withdraw", post(withdraw_rule))
        .route("/api/v1/agents/controls/budget", post(set_budget))
        .route("/api/v1/agents/controls/objective", post(set_objective))
        .route("/api/v1/agents/controls/what-if", post(what_if))
        .route(
            "/api/v1/agents/controls/python-tasks",
            get(read_python_tasks).post(store_python_task),
        )
        .route("/api/v1/agents/controls/python-schedule", post(plan_python_task))
}

async fn read_controls(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let core = resolve_core_base_url(&state.operator_url);
    ask_core(core, Method::GET, "controls", &headers, None).await
}

async fn read_python_tasks(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let core = resolve_core_base_url(&state.operator_url);
    ask_core(core, Method::GET, "python-tasks", &headers, None).await
}

async fn set_kill_switch(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    change(&state, &headers, OWNER, "kill-switch", body).await
}

async fn set_action_mode(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    change(&state, &headers, OWNER, "action-mode", body).await
}

async fn decide_rule_draft(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    change(&state, &headers, OWNER, "rule-draft", body).await
}

async fn withdraw_rule(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    change(&state, &headers, OWNER, "rule-withdraw", body).await
}

async fn set_budget(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    change(&state, &headers, OWNER, "budget", body).await
}

async fn store_python_task(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    change(&state, &headers, OWNER, "python-tasks", body).await
}

async fn set_objective(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    change(&state, &headers, OWNER, "objective", body).await
}

async fn plan_python_task(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    change(&state, &headers, OWNER, "python-schedule", body).await
}

/// Changes nothing: Core judges the latest signals of one rule again and returns the counts.
async fn what_if(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    change(&state, &headers, OPERATOR, "what-if", body).await
}

async fn redrive(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let actor = match verify_mutation_auth(&headers, state.db.is_configured(), OPERATOR).await {
        Ok(actor) => actor,
        Err((status, code)) => return refusal(status, code),
    };
    let core = resolve_core_base_url(&state.operator_url);
    let answer = ask_core(core, Method::POST, "redrive", &headers, Some(&json!({}))).await;
    if answer.status().is_success() {
        state.db.note_person_action(&actor, "agents.events_redriven", "").await;
    }
    answer
}

async fn change(
    state: &AppState,
    headers: &HeaderMap,
    policy: MutationAuthPolicy,
    control: &str,
    body: Value,
) -> Response {
    match verify_mutation_auth(headers, state.db.is_configured(), policy).await {
        Ok(actor) => {
            let core = resolve_core_base_url(&state.operator_url);
            send_change(core, headers, control, body, actor).await
        }
        Err((status, code)) => refusal(status, code),
    }
}

/// Sends an accepted change under the verified `actor`, whatever the browser wrote there.
pub(super) async fn send_change(
    core: Option<String>,
    headers: &HeaderMap,
    control: &str,
    mut body: Value,
    actor: String,
) -> Response {
    let Some(fields) = body.as_object_mut() else {
        return refusal(StatusCode::BAD_REQUEST, "invalid_request");
    };
    fields.insert(String::from("actor"), Value::String(actor));
    ask_core(core, Method::POST, control, headers, Some(&body)).await
}

/// A decision of Core reaches the browser with its status and code. Every other failure is 503
/// with one of the `CoreUnavailable` codes, so it is never taken for a state of the runtime.
pub(super) async fn ask_core(
    core: Option<String>,
    method: Method,
    control: &str,
    headers: &HeaderMap,
    body: Option<&Value>,
) -> Response {
    let Some(core) = core else {
        return unavailable(CoreUnavailable::NotConfigured);
    };
    // A GET answer without this field is not from a Core that has the route.
    let expected = match (&method, control) {
        (&Method::GET, "python-tasks") => Some("schedules"),
        (&Method::GET, _) => Some("kill_switch"),
        _ => None,
    };
    let url = format!("{core}/internal/agents/{control}");
    let (status, Json(answer)) = forward_json(method, &url, headers, body).await;
    let code = answer.get("error").and_then(Value::as_str);
    match (status.as_u16(), code) {
        (_, Some(BACKEND_UNREACHABLE | BACKEND_TIMEOUT)) => {
            unavailable(CoreUnavailable::Unreachable)
        }
        // Core refused the Console, not the person: their role was checked before.
        (401 | 403, _) => unavailable(CoreUnavailable::Refused),
        (200..=299, None) if expected.is_none_or(|field| answer.get(field).is_some()) => {
            json_no_store(status, answer)
        }
        (400..=599, Some(code)) => json_no_store(
            status,
            json!({"error": code, "message": answer.get("message")}),
        ),
        (404, None) => unavailable(CoreUnavailable::Unsupported),
        _ => unavailable(CoreUnavailable::InvalidResponse),
    }
}

fn unavailable(reason: CoreUnavailable) -> Response {
    refusal(StatusCode::SERVICE_UNAVAILABLE, reason.code())
}

fn refusal(status: StatusCode, code: &str) -> Response {
    json_no_store(status, json!({"error": code}))
}
