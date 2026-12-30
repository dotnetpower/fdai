// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! HTTP API handlers for Scheduled Operational & Security Report Email Delivery
//! (`GET/POST /api/v1/evidence/reports/schedules`, `PATCH/DELETE .../schedules/{id}`,
//! `POST .../schedules/{id}/run-now`).

use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    Json,
};
use serde_json::json;

use super::*;
use crate::mutation_auth::{verify_mutation_auth, MutationAuthPolicy};
use crate::repos::evidence::acs_email_activator::{
    connect_existing_acs_email, AcsActivateRequest,
};
use crate::repos::evidence::report_schedules::{
    apply_patch_input, build_schedules_overview_payload, compute_next_run_epoch_s,
    execute_schedule_delivery, format_utc_rfc3339, load_schedules, now_epoch_s, save_schedules,
    validate_create_input, CreateReportScheduleInput, PatchReportScheduleInput,
    ReportSource, MAX_REPORT_SCHEDULES,
};

fn is_valid_schedule_id(raw: &str) -> bool {
    let s = raw.trim();
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// A schedule mails operational and security reports to the recipients it names, so it needs an
/// approver. Activating the mail service creates Azure resources, so it needs an owner.
async fn verify_schedule_write_actor(
    headers: &HeaderMap,
    db_configured: bool,
    policy: MutationAuthPolicy,
) -> Result<String, Box<Response>> {
    match verify_mutation_auth(headers, db_configured, policy).await {
        Ok(actor) => Ok(actor),
        Err((status, code)) => Err(Box::new(json_api_response(
            status,
            json!({
                "schema_version": SCHEMA_VERSION,
                "domain": "evidence",
                "panel": "reports",
                "ok": false,
                "fail_closed": true,
                "error": code,
                "execution_authority": false,
            }),
        ))),
    }
}

pub(super) async fn api_evidence_report_schedules_list(State(state): State<AppState>) -> Response {
    let payload = build_schedules_overview_payload(&state.db).await;
    json_api_response(StatusCode::OK, payload)
}

/// Creators of schedules whose account is certainly deleted or disabled. Asked apart from the list, so
/// that a slow directory does not hold the list up. It changes no schedule.
pub(super) async fn api_evidence_report_schedules_creators(State(state): State<AppState>) -> Response {
    let (schedules, _) = load_schedules(&state.db).await;
    let mut ids: Vec<String> = schedules.into_iter().map(|s| s.created_by.to_ascii_lowercase()).collect();
    ids.retain(|id| crate::account_profile::is_uuid(id));
    ids.sort_unstable();
    ids.dedup();
    let closed = if ids.is_empty() {
        Default::default()
    } else {
        crate::directory_search::closed_accounts(state.trust_easy_auth, &ids).await
    };
    json_api_response(StatusCode::OK, json!({ "schema_version": SCHEMA_VERSION, "ok": true, "closed": closed }))
}

pub(super) async fn api_evidence_report_schedules_create(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<CreateReportScheduleInput>,
) -> Response {
    let actor = match verify_schedule_write_actor(
        &headers,
        state.db.is_configured(),
        MutationAuthPolicy::approver_write(),
    )
    .await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };

    let now_s = now_epoch_s();
    let schedule = match validate_create_input(&body, &actor, now_s) {
        Ok(s) => s,
        Err(code) => {
            return json_api_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "schema_version": SCHEMA_VERSION,
                    "domain": "evidence",
                    "panel": "reports",
                    "ok": false,
                    "error": code,
                }),
            );
        }
    };

    let (mut schedules, _) = load_schedules(&state.db).await;
    if schedules.len() >= MAX_REPORT_SCHEDULES {
        return json_api_response(
            StatusCode::BAD_REQUEST,
            json!({
                "schema_version": SCHEMA_VERSION,
                "domain": "evidence",
                "panel": "reports",
                "ok": false,
                "error": "schedule_limit_reached",
                "max_schedules": MAX_REPORT_SCHEDULES,
            }),
        );
    }

    schedules.insert(0, schedule.clone());
    let idem = format!("create-{}-{now_s}", schedule.id);
    match save_schedules(
        &state.db,
        &schedules,
        &actor,
        "evidence.report_schedule.create",
        &idem,
    )
    .await
    {
        Ok(storage) => json_api_response(
            StatusCode::CREATED,
            json!({
                "schema_version": SCHEMA_VERSION,
                "domain": "evidence",
                "panel": "reports",
                "ok": true,
                "storage": storage,
                "schedule": schedule,
            }),
        ),
        Err(err) => json_api_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({
                "schema_version": SCHEMA_VERSION,
                "domain": "evidence",
                "panel": "reports",
                "ok": false,
                "error": "schedule_persist_failed",
                "detail": err,
            }),
        ),
    }
}

pub(super) async fn api_evidence_report_schedules_patch(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(schedule_id): Path<String>,
    Json(body): Json<PatchReportScheduleInput>,
) -> Response {
    if !is_valid_schedule_id(&schedule_id) {
        return bad_request_response("invalid_schedule_id", "Invalid report schedule identifier");
    }
    let actor = match verify_schedule_write_actor(
        &headers,
        state.db.is_configured(),
        MutationAuthPolicy::approver_write(),
    )
    .await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };

    let (mut schedules, _) = load_schedules(&state.db).await;
    let Some(pos) = schedules.iter().position(|s| s.id == schedule_id) else {
        return json_api_response(
            StatusCode::NOT_FOUND,
            json!({
                "schema_version": SCHEMA_VERSION,
                "domain": "evidence",
                "panel": "reports",
                "ok": false,
                "error": "schedule_not_found",
            }),
        );
    };

    let now_s = now_epoch_s();
    let updated = match apply_patch_input(&schedules[pos], &body, now_s) {
        Ok(u) => u,
        Err(code) => {
            return json_api_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "schema_version": SCHEMA_VERSION,
                    "domain": "evidence",
                    "panel": "reports",
                    "ok": false,
                    "error": code,
                }),
            );
        }
    };
    schedules[pos] = updated.clone();
    let idem = format!("patch-{schedule_id}-{now_s}");
    match save_schedules(
        &state.db,
        &schedules,
        &actor,
        "evidence.report_schedule.patch",
        &idem,
    )
    .await
    {
        Ok(storage) => json_api_response(
            StatusCode::OK,
            json!({
                "schema_version": SCHEMA_VERSION,
                "domain": "evidence",
                "panel": "reports",
                "ok": true,
                "storage": storage,
                "schedule": updated,
            }),
        ),
        Err(err) => json_api_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({
                "schema_version": SCHEMA_VERSION,
                "domain": "evidence",
                "panel": "reports",
                "ok": false,
                "error": "schedule_persist_failed",
                "detail": err,
            }),
        ),
    }
}

pub(super) async fn api_evidence_report_schedules_delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(schedule_id): Path<String>,
) -> Response {
    if !is_valid_schedule_id(&schedule_id) {
        return bad_request_response("invalid_schedule_id", "Invalid report schedule identifier");
    }
    let actor = match verify_schedule_write_actor(
        &headers,
        state.db.is_configured(),
        MutationAuthPolicy::approver_write(),
    )
    .await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };

    let (mut schedules, _) = load_schedules(&state.db).await;
    let before = schedules.len();
    schedules.retain(|s| s.id != schedule_id);
    if schedules.len() == before {
        return json_api_response(
            StatusCode::NOT_FOUND,
            json!({
                "schema_version": SCHEMA_VERSION,
                "domain": "evidence",
                "panel": "reports",
                "ok": false,
                "error": "schedule_not_found",
            }),
        );
    }

    let now_s = now_epoch_s();
    let idem = format!("delete-{schedule_id}-{now_s}");
    match save_schedules(
        &state.db,
        &schedules,
        &actor,
        "evidence.report_schedule.delete",
        &idem,
    )
    .await
    {
        Ok(storage) => json_api_response(
            StatusCode::OK,
            json!({
                "schema_version": SCHEMA_VERSION,
                "domain": "evidence",
                "panel": "reports",
                "ok": true,
                "storage": storage,
                "deleted_id": schedule_id,
            }),
        ),
        Err(err) => json_api_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({
                "schema_version": SCHEMA_VERSION,
                "domain": "evidence",
                "panel": "reports",
                "ok": false,
                "error": "schedule_persist_failed",
                "detail": err,
            }),
        ),
    }
}

pub(super) async fn api_evidence_report_schedules_run_now(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(schedule_id): Path<String>,
) -> Response {
    if !is_valid_schedule_id(&schedule_id) {
        return bad_request_response("invalid_schedule_id", "Invalid report schedule identifier");
    }
    let actor = match verify_schedule_write_actor(
        &headers,
        state.db.is_configured(),
        MutationAuthPolicy::approver_write(),
    )
    .await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };

    let (mut schedules, _) = load_schedules(&state.db).await;
    let Some(pos) = schedules.iter().position(|s| s.id == schedule_id) else {
        return json_api_response(
            StatusCode::NOT_FOUND,
            json!({
                "schema_version": SCHEMA_VERSION,
                "domain": "evidence",
                "panel": "reports",
                "ok": false,
                "error": "schedule_not_found",
            }),
        );
    };

    let sched_snapshot = schedules[pos].clone();
    match execute_schedule_delivery(&state.db, &ReportSource { operator_url: &state.operator_url, by: crate::operations_report::Reader::Person(super::extract_auth(&headers)), trust_easy_auth: state.trust_easy_auth }, &sched_snapshot, "manual", &actor).await {
        Ok((receipt, outcome)) => {
            let now_s = now_epoch_s();
            schedules[pos].last_run_at_utc = Some(receipt.executed_at_utc.clone());
            schedules[pos].last_run_status = receipt.status.clone();
            schedules[pos].last_run_transport = Some(receipt.transport.clone());
            schedules[pos].last_run_summary = Some(receipt.detail.clone());
            schedules[pos].last_attachments = receipt.attachments.clone();
            let next_epoch = compute_next_run_epoch_s(
                &schedules[pos].cadence,
                schedules[pos].weekday,
                schedules[pos].day_of_month,
                schedules[pos].hour,
                schedules[pos].minute,
                &schedules[pos].timezone,
                now_s,
            );
            schedules[pos].next_run_epoch_s = next_epoch;
            schedules[pos].next_run_at_utc = format_utc_rfc3339(next_epoch);
            schedules[pos].updated_at_utc = format_utc_rfc3339(now_s);
            let idem = format!("runnow-{schedule_id}-{now_s}");
            let _ = save_schedules(
                &state.db,
                &schedules,
                &actor,
                "evidence.report_schedule.run_now",
                &idem,
            )
            .await;

            json_api_response(
                StatusCode::OK,
                json!({
                    "schema_version": SCHEMA_VERSION,
                    "domain": "evidence",
                    "panel": "reports",
                    "ok": true,
                    "receipt": receipt,
                    "delivery": outcome,
                    "schedule": schedules[pos],
                }),
            )
        }
        Err(err) => json_api_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({
                "schema_version": SCHEMA_VERSION,
                "domain": "evidence",
                "panel": "reports",
                "ok": false,
                "error": "schedule_delivery_failed",
                "detail": err,
            }),
        ),
    }
}

pub(super) async fn api_evidence_report_schedules_acs_activate(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Option<Json<AcsActivateRequest>>,
) -> Response {
    let actor = match verify_schedule_write_actor(
        &headers,
        state.db.is_configured(),
        MutationAuthPolicy::owner_write(),
    )
    .await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };

    let req = body.map(|Json(v)| v).unwrap_or_default();
    if req.confirmed == Some(false) {
        return json_api_response(
            StatusCode::BAD_REQUEST,
            json!({
                "schema_version": SCHEMA_VERSION,
                "domain": "evidence",
                "panel": "reports",
                "ok": false,
                "error": "activation_not_confirmed",
                "detail": "Operator confirmation is required to activate Azure Communication Services Email.",
            }),
        );
    }

    match connect_existing_acs_email(&state.db, state.workspace_root.as_path(), &actor).await {
        Ok(outcome) => json_api_response(
            StatusCode::OK,
            json!({
                "schema_version": SCHEMA_VERSION,
                "domain": "evidence",
                "panel": "reports",
                "ok": true,
                "status": "activated",
                "storage": outcome.storage,
                "local_env_updated": outcome.local_env_updated,
                "acs": {
                    "resource_group": outcome.resource_group,
                    "acs_name": outcome.acs_name,
                    "email_service_name": outcome.email_service_name,
                    "domain_name": outcome.domain_name,
                    "endpoint": outcome.endpoint,
                    "sender_masked": outcome.sender_masked,
                    "subscription_name": outcome.subscription_name,
                },
                "mail_transport": outcome.mail_transport,
            }),
        ),
        Err((code, detail)) => {
            let status = match code.as_str() {
                "no_existing_acs" => StatusCode::NOT_FOUND,
                "az_not_logged_in" | "invalid_azure_subscription" => StatusCode::BAD_REQUEST,
                _ => StatusCode::BAD_GATEWAY,
            };
            json_api_response(
                status,
                json!({
                    "schema_version": SCHEMA_VERSION,
                    "domain": "evidence",
                    "panel": "reports",
                    "ok": false,
                    "error": code,
                    "detail": detail,
                }),
            )
        }
    }
}
