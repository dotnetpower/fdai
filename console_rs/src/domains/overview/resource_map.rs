// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The map of all resources, and the view of the resources screen that each person chose last.

use super::part1_panel_ids::{
    auth_header, database_envelope, json_ok_no_store, sanitize_filter_token, sanitize_lens, sanitize_rg_token,
    sanitize_search_query, summarize_upstream_status, with_security_headers, ResourcesQuery,
};
use super::{overview_repo, AppState};
use axum::{
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};

/// The filters of the resources screen after cleaning. The list and the map read them alike.
pub(super) struct CleanFilter {
    pub(super) subscription: String,
    pub(super) resource_group: Option<String>,
    pub(super) resource_type: String,
    pub(super) status: String,
    pub(super) env: Option<String>,
    pub(super) tag: Option<String>,
    pub(super) search: Option<String>,
    pub(super) lens: &'static str,
    pub(super) with_parts: bool,
}

impl CleanFilter {
    pub(super) fn of(query: &ResourcesQuery) -> Self {
        let picked = |value: String| (!value.eq_ignore_ascii_case("all")).then_some(value);
        let status = sanitize_filter_token(query.status.as_deref(), "all");
        Self {
            subscription: sanitize_rg_token(
                query.subscription.as_deref().or(query.sub.as_deref()).or(query.scope.as_deref()),
                "all",
            ),
            resource_group: picked(sanitize_rg_token(query.rg.as_deref().or(query.resource_group.as_deref()), "all")),
            resource_type: sanitize_filter_token(
                query.resource_type.as_deref().or(query.resource_type_alias.as_deref()),
                "all",
            ),
            status: if status.eq_ignore_ascii_case("unobserved") { String::from("uncollected") } else { status },
            env: picked(sanitize_filter_token(query.env.as_deref(), "all")),
            tag: sanitize_search_query(query.tag.as_deref()),
            search: sanitize_search_query(query.search.as_deref().or(query.q.as_deref())),
            lens: sanitize_lens(query.lens.as_deref()),
            with_parts: query.parts.as_deref() == Some("1"),
        }
    }

    fn filter(&self) -> overview_repo::ResourceFilter<'_> {
        overview_repo::ResourceFilter {
            subscription: &self.subscription,
            resource_group: self.resource_group.as_deref(),
            resource_type: &self.resource_type,
            status: &self.status,
            env: self.env.as_deref(),
            tag: self.tag.as_deref(),
            search: self.search.as_deref(),
            lens: self.lens,
            with_parts: self.with_parts,
            limit: None,
            offset: None,
        }
    }
}

pub(super) async fn api_resource_map(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<ResourcesQuery>,
) -> Response {
    let clean = CleanFilter::of(&query);
    let filter = clean.filter();
    let read = overview_repo::fetch_resource_map(&state.db, &filter, query.known.as_deref());
    database_envelope(&state, &headers, "resources/map", read, |_| &[], &["resources"]).await
}

/// Whether FDAI refused this person. Everybody who may read the screen may choose its view.
async fn is_refused(state: &AppState, headers: &HeaderMap) -> bool {
    let person = state.upstream.get_json("/iam/self", auth_header(headers)).await;
    summarize_upstream_status(&[("/iam/self", &person)]).2
}

fn refuse(status: StatusCode, code: &str) -> Response {
    with_security_headers((status, Json(json!({ "saved": false, "error": code }))).into_response())
}

/// `view` is `null` before the first choice. `readable` is false when the record could not be read.
pub(super) async fn api_resource_view(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if is_refused(&state, &headers).await {
        return json_ok_no_store(json!({ "view": Value::Null, "readable": false }));
    }
    let viewer = crate::access_gate::private_data_viewer(&state, &headers).await;
    let view = overview_repo::load_resource_view(&state.db, viewer.owner_id()).await;
    json_ok_no_store(json!({ "readable": view.is_ok(), "view": view.unwrap_or(Value::Null) }))
}

#[derive(Deserialize)]
pub(super) struct ViewChoice {
    view: String,
}

pub(super) async fn api_save_resource_view(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(choice): Json<ViewChoice>,
) -> Response {
    if let Err(code) = crate::domains::governance::validate_same_origin_mutation(&headers) {
        return refuse(StatusCode::FORBIDDEN, code);
    }
    if !overview_repo::RESOURCE_VIEWS.contains(&choice.view.as_str()) {
        return refuse(StatusCode::BAD_REQUEST, "unknown_view");
    }
    if is_refused(&state, &headers).await {
        return refuse(StatusCode::FORBIDDEN, "not_allowed");
    }
    let viewer = crate::access_gate::private_data_viewer(&state, &headers).await;
    match overview_repo::save_resource_view(&state.db, viewer.owner_id(), &choice.view).await {
        Ok(()) => json_ok_no_store(json!({ "saved": true, "view": choice.view })),
        Err(_) => refuse(StatusCode::SERVICE_UNAVAILABLE, "view_not_saved"),
    }
}
