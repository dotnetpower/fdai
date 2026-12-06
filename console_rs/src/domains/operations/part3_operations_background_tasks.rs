//! SRP submodule `part3_operations_background_tasks` split from `operations`.

#[allow(unused_imports)]
use super::*;


pub(super) async fn api_operations_background_tasks(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let auth = auth_header_str(&headers);
    let db_fut = async {
        if state.db.is_configured() {
            Some(ops_repo::fetch_background_tasks(&state.db).await)
        } else {
            None
        }
    };
    let (up, db_fallback) =
        tokio::join!(state.upstream.get_json("/background-tasks", auth), db_fut);
    single_upstream_response(
        &state,
        "background-tasks",
        "/background-tasks",
        up,
        db_fallback,
        json!({ "read_only": true }),
    )
}

pub(super) async fn api_operations_scheduled_continuations(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let auth = auth_header_str(&headers);
    let db_fut = async {
        if state.db.is_configured() {
            Some(ops_repo::fetch_scheduled_continuations(&state.db).await)
        } else {
            None
        }
    };
    let (up, db_fallback) = tokio::join!(
        state
            .upstream
            .get_json("/scheduled-continuations", auth),
        db_fut,
    );
    single_upstream_response(
        &state,
        "scheduled-continuations",
        "/scheduled-continuations",
        up,
        db_fallback,
        json!({ "expiry_auto_reclaim": true }),
    )
}

pub(super) async fn api_operations_provision(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let auth = auth_header_str(&headers);
    let db_fut = async {
        if state.db.is_configured() {
            Some(ops_repo::fetch_provision(&state.db).await)
        } else {
            None
        }
    };
    let (up, db_fallback) =
        tokio::join!(state.upstream.get_json("/provision/status", auth), db_fut);
    single_upstream_response(
        &state,
        "provision",
        "/provision/status",
        up,
        db_fallback,
        json!({
            "distribution_paths": ["hub-signed-image", "local-source", "signed-offline-package"],
            "silent_source_fallback_forbidden": true
        }),
    )
}

pub(super) async fn api_operations_onboarding(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let auth = auth_header_str(&headers);
    let db_fut = async {
        if state.db.is_configured() {
            Some(ops_repo::fetch_onboarding(&state.db).await)
        } else {
            None
        }
    };
    let (data_sources, iam_self, inbox, db_fallback) = tokio::join!(
        state.upstream.get_json("/system/data-sources", auth),
        state.upstream.get_json("/iam/self", auth),
        state.upstream.get_json("/notifications/inbox", auth),
        db_fut,
    );
    aggregate_upstream_response(
        &state,
        "onboarding",
        "/system/data-sources",
        vec![
            ("data_sources", "/system/data-sources", data_sources),
            ("iam_self", "/iam/self", iam_self),
            ("notifications_inbox", "/notifications/inbox", inbox),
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
