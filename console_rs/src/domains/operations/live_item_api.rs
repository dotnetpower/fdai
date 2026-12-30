// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Recorded facts behind one item of the live monitoring screen.

use super::*;

#[derive(Deserialize)]
pub(super) struct LiveItemQuery {
    #[serde(default)]
    pub(super) resource: String,
    #[serde(default)]
    pub(super) flow: String,
}

pub(super) async fn api_operations_live_item(
    State(state): State<AppState>,
    Query(query): Query<LiveItemQuery>,
) -> Response {
    let (resource, flow) = (query.resource.trim(), query.flow.trim());
    let valid = |value: &str| value.is_empty() || ops_repo::is_live_reference(value);
    if (resource.is_empty() && flow.is_empty()) || !valid(resource) || !valid(flow) {
        return json_no_store_response(
            StatusCode::BAD_REQUEST,
            json!({ "measurement_status": "not-measured", "reason": "invalid_reference", "execution_authority": false }),
        );
    }
    database_response(&state, "live", ops_repo::fetch_live_item(&state.db, resource, flow), Value::Null).await
}
