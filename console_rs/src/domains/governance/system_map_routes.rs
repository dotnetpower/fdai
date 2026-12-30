// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The system map and the corrections that people make to its groups.

use super::normal_work_routes::refusal;
use super::*;
use crate::mutation_auth::{verify_mutation_actor, MutationAuthPolicy};
use fdai_http_runtime::rule_switch::SwitchedBy;

/// A group is only a way to look at resources, so everyone who may work in the Console can correct it.
const WHO: MutationAuthPolicy = MutationAuthPolicy::recorded_person();

pub(super) async fn api_governance_system_map(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(message) = validate_auth_header_strict(&headers) {
        return refusal(StatusCode::BAD_REQUEST, "invalid_authorization_header", message);
    }
    let Some(mut data) = gov_repo::fetch_system_map(&state.db).await else {
        return refusal(StatusCode::SERVICE_UNAVAILABLE, "system_map_not_read", "The database did not return the resources.");
    };
    data["may_change"] = json!(state.db.mutations_allowed() && verify_mutation_actor(&headers, true, WHO).await.is_ok());
    json_no_store_response(json!({
        "domain": "governance", "endpoint": "/api/v1/governance/architecture/map",
        "measurement_status": "measured", "data": data
    }))
}

/// `{"revision": 3, "edits": {"joined": {}, "moved": {}, "names": {}, "made": {}}}`.
pub(super) async fn api_governance_system_map_groups_save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    if let Err(message) = validate_auth_header_strict(&headers) {
        return refusal(StatusCode::BAD_REQUEST, "invalid_authorization_header", message);
    }
    if let Err(message) = validate_same_origin_mutation(&headers) {
        return refusal(StatusCode::FORBIDDEN, "cross_origin_forbidden", message);
    }
    let (Some(revision), Some(edits)) =
        (body["revision"].as_i64().filter(|r| (0..i64::MAX).contains(r)), gov_repo::map_edits(&body["edits"]))
    else {
        return refusal(StatusCode::BAD_REQUEST, "invalid_groups", "Send the revision and the corrections.");
    };
    if !state.db.is_configured() || !state.db.mutations_allowed() {
        return refusal(StatusCode::SERVICE_UNAVAILABLE, "writes_disabled", "Saving is turned off in this console.");
    }
    let person = match verify_mutation_actor(&headers, true, WHO).await {
        Ok(person) => person,
        Err((status, code)) => return refusal(status, code, "Only a signed-in person who may work here can correct groups."),
    };
    let by = SwitchedBy { id: &person.id, name: person.name.as_deref() };
    // fdai-ignore: fdai-ql/rust-csrf-missing-or-weak reason=requests of another origin were refused above, and the person must send a verified token
    match gov_repo::save_map_groups(&state.db, &edits, revision, by).await {
        Ok(true) => json_no_store_response(json!({ "domain": "governance", "persisted": true, "revision": revision + 1 })),
        Ok(false) => refusal(StatusCode::CONFLICT, "groups_changed", "Someone else changed the groups. Load the map again."),
        Err(_) => refusal(StatusCode::SERVICE_UNAVAILABLE, "groups_not_saved", "The database did not save the change."),
    }
}
