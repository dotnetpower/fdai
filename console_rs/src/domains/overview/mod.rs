//! Domain 1: 전체 현황 (`overview`, 7 panels).
//! Owned by the `overview` domain stream.
//!
//! Pure-Rust Axum handlers for `/` and `/overview`, plus 8 JSON API endpoints:
//! - `/api/v4/overview/summary`
//! - `/api/v4/overview/dashboard`
//! - `/api/v4/overview/resources`
//! - `/api/v4/overview/outcomes`
//! - `/api/v4/overview/control-assurance`
//! - `/api/v4/overview/verticals`
//! - `/api/v4/overview/cost-governance`
//! - `/api/v4/overview/llm-cost`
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

use crate::{
    repos::overview as overview_repo,
    upstream::UpstreamOutcome,
    AppState,
};

mod part1_panel_ids;
pub use part1_panel_ids::{panel_ids, router};
#[allow(unused_imports)]
use part1_panel_ids::{PANELS, API_ENDPOINTS, DashboardQuery, ResourcesQuery, OutcomesQuery, VerticalsQuery, CostGovernanceQuery, LlmCostQuery, MAX_AUTH_HEADER_BYTES, auth_header, sanitize_window, sanitize_period, sanitize_llm_range, sanitize_outcome_metric, sanitize_lens, sanitize_cost_surface, sanitize_filter_token, sanitize_search_query, percent_encode_query, hex_nibble, encode_resource_subpath_segments, is_measured, source_record, failure_reason, with_security_headers, json_ok_no_store, summarize_upstream_status, build_envelope, should_fallback_to_db, should_enrich_with_db, is_zero_override_count_key, json_is_zero_number, json_is_positive_number, merge_db_enrichment, build_enriched_envelope, build_db_envelope, value_u64, value_f64, page_overview, page_overview_resource, redirect_short_resource, api_overview_summary, api_overview_dashboard, api_overview_resources, api_overview_outcomes, api_overview_control_assurance, api_overview_verticals};
#[cfg(test)]
#[allow(unused_imports)]
use part1_panel_ids::{TEMPLATE};
mod part2_overview_cost_governance;
#[allow(unused_imports)]
use part2_overview_cost_governance::{api_overview_cost_governance, api_overview_llm_cost};

#[cfg(test)]
mod tests;
