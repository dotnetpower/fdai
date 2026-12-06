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
use fdai_domain_core::causal_ontology::{
    CausalMechanismKind, CausalPolarity, DynamicalCausalEdge,
};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

use crate::{
    repos::labs as labs_repo,
    upstream::UpstreamOutcome,
    AppState,
};

mod part1_panel_ids;
pub use part1_panel_ids::{panel_ids, router};
#[allow(unused_imports)]
use part1_panel_ids::{PANELS, SANDBOX_SCOPE, SCHEMA_VERSION, DEFAULT_AKS_SERVICE_ID, MAX_REVIEW_KEY_LEN, MAX_AUTH_HEADER_LEN, AksCommerceQuery, AssuranceTwinQuery, TwinSimulateBranchInput, TwinSimulateRequest, default_sim_scenario_kind, default_sim_steps, default_sim_damping, lab_isolation_boundary, lab_modules_catalog, extract_auth, parse_aks_service_id, validate_review_key, percent_encode_query_component, outcome_reason, outcome_reason_code, json_lab_response, build_bad_request_response, build_measured_response_with_source, build_measured_response, build_not_measured_response, is_db_measured, is_empty_json_value, payload_needs_db_enrichment, proxy_lab_endpoint_with_db, page_labs, merge_db_enrichment, api_labs_summary, api_labs_aks_commerce, api_labs_assurance_twin, TwinScenarioModel, twin_scenario_model, validate_sim_target_id, api_labs_assurance_twin_simulate, api_labs_forecast_learning, api_labs_conversation_assurance, api_labs_context_comparisons};
#[cfg(test)]
#[allow(unused_imports)]
use part1_panel_ids::{TEMPLATE};

#[cfg(test)]
mod tests;
