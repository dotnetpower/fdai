// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Domain 1: 전체 현황 (`overview`, 7 panels).
//! Owned by the `overview` domain stream.
//!
//! Pure-Rust Axum handlers for `/` and `/overview`, plus 11 JSON API endpoints:
//! - `/api/v1/overview/summary`
//! - `/api/v1/overview/dashboard`
//! - `/api/v1/overview/resources`
//! - `/api/v1/overview/resources/map`: every resource in a few numbers, for the 2D and the 3D map
//! - `/api/v1/overview/resources/view`: the view that this person chose last
//! - `/api/v1/overview/outcomes`
//! - `/api/v1/overview/subscriptions`
//! - `/api/v1/overview/control-assurance`
//! - `/api/v1/overview/verticals`
//! - `/api/v1/overview/cost-governance`
//! - `/api/v1/overview/llm-cost`
//!
//! Preserves honest `not-measured` semantics: unreachable, unauthenticated, or
//! unconfigured upstream collectors never fabricate `0` values.

use axum::{
    extract::{OriginalUri, Path, Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::get,
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{repos::overview as overview_repo, upstream::UpstreamOutcome, AppState};

mod part1_panel_ids;
#[cfg(test)]
#[allow(unused_imports)]
use part1_panel_ids::TEMPLATE;
#[allow(unused_imports)]
use part1_panel_ids::{
    api_overview_control_assurance, api_overview_dashboard, api_overview_outcomes,
    api_overview_resources, api_overview_summary, api_overview_verticals, auth_header,
    build_db_envelope, database_envelope, build_enriched_envelope, build_envelope, encode_resource_subpath_segments,
    failure_reason, hex_nibble, is_measured, is_zero_override_count_key, json_is_positive_number,
    json_is_zero_number, json_ok_no_store, merge_db_enrichment, page_overview,
    page_overview_resource, percent_encode_query, redirect_short_resource, sanitize_cost_surface,
    sanitize_filter_token, sanitize_lens, sanitize_llm_range, sanitize_outcome_metric,
    sanitize_period, sanitize_search_query, sanitize_window, should_enrich_with_db,
    should_fallback_to_db, source_record, summarize_upstream_status, value_f64, value_u64,
    with_security_headers, CostGovernanceQuery, DashboardQuery, LlmCostQuery, OutcomesQuery,
    ResourcesQuery, VerticalsQuery, API_ENDPOINTS, MAX_AUTH_HEADER_BYTES, PANELS,
};
pub use part1_panel_ids::{panel_ids, router};
mod resource_map;
mod part2_overview_cost_governance;
#[allow(unused_imports)]
use part2_overview_cost_governance::{api_overview_cost_governance, api_overview_llm_cost};

#[cfg(test)]
mod tests;
