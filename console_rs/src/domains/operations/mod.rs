//! Domain 2: 운영 (`operations`, 18 panels).
//! Pure-Rust Axum HTML, JSON, and SSE endpoints with fail-closed `not-measured` fallback.


use axum::{
    extract::{DefaultBodyLimit, Path as AxumPath, Query, State},
    http::{header, HeaderMap, HeaderName, HeaderValue, StatusCode, Uri},
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse, Response,
    },
    routing::{get, post},
    Json, Router,
};
use futures_util::stream;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::{
    convert::Infallible,
    sync::{Arc, OnceLock},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::sync::Semaphore;

use crate::{
    repos::code_security_enterprise as cs_ent,
    repos::operations as ops_repo,
    upstream::UpstreamOutcome,
    AppState, SseLeaseDropGuard,
};

mod part1_panel_ids;
pub use part1_panel_ids::{panel_ids, router};
#[allow(unused_imports)]
use part1_panel_ids::{PANELS, API_ENDPOINTS, MAX_LIVE_SSE_CONNECTIONS, MAX_LIVE_SSE_TICKS, LIVE_SSE_INTERVAL_SECS, MAX_QUERY_LEN, MAX_AUTH_HEADER_LEN, LIVE_SSE_LIMITER, live_sse_limiter, auth_header_str, validated_bearer_actor, query_param_value, is_db_measured, postgres_direct_response, sanitize_query_string, with_optional_query, now_unix_ms, is_safe_path_segment, has_disallowed_control_chars, json_no_store_response, is_measured, not_measured_reason, single_upstream_response, aggregate_upstream_response, page_operations, api_operations_summary, is_db_envelope_meta_key, is_enrichable_count_key, merge_db_object_fields, enrich_incident_items_from_db, enrich_upstream_object_from_db, LIVE_DB_ENRICH_KEYS, merge_db_live_fields, api_operations_live, build_live_stream_payload, api_operations_live_stream, api_operations_incidents, CreateIncidentRequest, default_incident_vertical, api_operations_create_incident, IncidentInterventionRequest};
#[cfg(test)]
#[allow(unused_imports)]
use part1_panel_ids::{TEMPLATE};
mod part2_operations_incident_interven;
#[allow(unused_imports)]
use part2_operations_incident_interven::{api_operations_incident_intervention, api_operations_hil_queue, HilDecisionRequest, api_operations_hil_decision, api_operations_alert_quality, api_operations_detection_readiness, api_operations_gpu, SourceContextQuery, api_code_security_source_context, api_operations_security, SbomQueryParams, enforce_code_security_write_auth, api_cs_list_repositories, api_cs_register_repository, api_cs_trigger_scan, api_cs_import_sarif, api_cs_refresh_osv_db, api_cs_cwe_coverage, api_cs_framework_scorecard, api_cs_attack_paths, api_cs_compliance_summary, api_cs_compare_images, api_cs_hot_attack_paths, api_cs_counterfactual_remediation, api_cs_hot_calibration, api_cs_hot_preregister, api_cs_hot_settle, api_cs_hot_attack_path_drift, api_cs_pipeline_readiness, api_cs_policy_gate, api_cs_export_sbom_cyclonedx, api_cs_scan_container_image, api_cs_adjudicate_issue, api_cs_remediation_pack, api_cs_query_sbom, api_cs_update_policy, api_operations_baselines, api_operations_conversation_delivery, api_operations_automation, api_operations_workflow_apps, api_operations_automation_blueprints, api_operations_processes, api_operations_scheduler_runs};
mod part3_operations_background_tasks;
#[allow(unused_imports)]
use part3_operations_background_tasks::{api_operations_background_tasks, api_operations_scheduled_continuations, api_operations_provision, api_operations_onboarding};
mod threat_map_api;
#[allow(unused_imports)]
use threat_map_api::{
    api_operations_threat_map, api_operations_threat_map_ingest, api_operations_threat_map_rules,
};

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_code_security_wire;
