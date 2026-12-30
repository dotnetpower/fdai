// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Domain 7: 실험실 (`labs`, 6 panels).
//! Owned by the `labs` domain stream.
//! Pure-Rust Axum handlers enforcing `lab-sandbox` isolation, strict input validation,
//! security headers, and `not-measured` fallback without fabricating zeros.

use axum::{
    extract::{Query, State},
    http::{header, HeaderMap, HeaderName, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use fdai_domain_core::assurance_twin_core::{simulate_twin_branches, TwinBranchSpec};
use fdai_domain_core::causal_ontology::{CausalMechanismKind, CausalPolarity, DynamicalCausalEdge};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

use crate::{repos::labs as labs_repo, upstream::UpstreamOutcome, AppState};

mod part1_panel_ids;
#[cfg(test)]
#[allow(unused_imports)]
use part1_panel_ids::TEMPLATE;
#[allow(unused_imports)]
use part1_panel_ids::{
    api_labs_aks_commerce, api_labs_assurance_twin, api_labs_assurance_twin_simulate,
    api_labs_context_comparisons, api_labs_conversation_assurance, api_labs_forecast_learning,
    api_labs_summary, build_bad_request_response, build_measured_response,
    build_measured_response_with_source, build_not_measured_response, default_sim_damping,
    default_sim_scenario_kind, default_sim_steps, extract_auth, is_db_measured,
    is_empty_json_value, json_lab_response, lab_isolation_boundary, lab_modules_catalog,
    merge_db_enrichment, outcome_reason, outcome_reason_code, page_labs, parse_aks_service_id,
    lab_database_response,
    twin_scenario_model, validate_review_key, validate_sim_target_id, AksCommerceQuery,
    AssuranceTwinQuery, TwinScenarioModel, TwinSimulateBranchInput, TwinSimulateRequest,
    DEFAULT_AKS_SERVICE_ID, MAX_AUTH_HEADER_LEN, MAX_REVIEW_KEY_LEN, PANELS, SANDBOX_SCOPE,
    SCHEMA_VERSION,
};
pub use part1_panel_ids::{panel_ids, router};

#[cfg(test)]
mod tests;
