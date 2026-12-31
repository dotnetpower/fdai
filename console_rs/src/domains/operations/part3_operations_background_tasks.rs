// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part3_operations_background_tasks` split from `operations`.

#[allow(unused_imports)]
use super::*;

pub(super) async fn api_operations_background_tasks(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let viewer = crate::access_gate::private_data_viewer(&state, &headers).await;
    let read = ops_repo::fetch_background_tasks(&state.db, &viewer);
    database_response(&state, "background-tasks", read, json!({ "read_only": true })).await
}

pub(super) async fn api_operations_scheduled_continuations(State(state): State<AppState>) -> Response {
    let read = ops_repo::fetch_scheduled_continuations(&state.db);
    database_response(&state, "scheduled-continuations", read, json!({ "expiry_auto_reclaim": true })).await
}

pub(super) async fn api_operations_provision(State(state): State<AppState>) -> Response {
    let extra = json!({
        "distribution_paths": ["hub-signed-image", "local-source", "signed-offline-package"],
        "silent_source_fallback_forbidden": true
    });
    database_response(&state, "provision", ops_repo::fetch_provision(&state.db), extra).await
}

pub(super) async fn api_operations_onboarding(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let auth = auth_header_str(&headers);
    let db_fut = async {
        if state.db.is_configured() {
            Some(ops_repo::fetch_onboarding(&state.db).await)
        } else {
            None
        }
    };
    let (data_sources, iam_self, db_fallback) = tokio::join!(
        state.upstream.get_json("/system/data-sources", auth),
        state.upstream.get_json("/iam/self", auth),
        db_fut,
    );
    aggregate_upstream_response(
        &state,
        "onboarding",
        "/system/data-sources",
        vec![
            ("data_sources", "/system/data-sources", data_sources),
            ("iam_self", "/iam/self", iam_self),
        ],
        db_fallback,
        json!({
            "covered_panels": [
                "provision",
                "onboarding",
                "conversation-delivery"
            ],
            "distribution_paths": ["hub-signed-image", "local-source", "signed-offline-package"],
            "silent_source_fallback_forbidden": true
        }),
    )
}
