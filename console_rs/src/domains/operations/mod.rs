// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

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
    time::Duration,
};
use tokio::sync::Semaphore;

use crate::{
    repos::code_security_enterprise as cs_ent, repos::operations as ops_repo,
    upstream::UpstreamOutcome, AppState, SseLeaseDropGuard,
};

mod alert_mutes_api;
mod on_call_api;
mod other_installations_api;
mod alert_reopen;
mod part1_panel_ids;
mod entra_logs_api;
mod live_item_api;
mod alert_decision_api;
use entra_logs_api::{api_operations_entra_logs, api_operations_entra_logs_refresh};
mod mandatory_alert_intake_api;
mod mandatory_fix_guide;
pub(crate) mod mandatory_readiness_api;
use mandatory_alert_intake_api::api_operations_mandatory_monitoring_alert_intake;
use mandatory_readiness_api::api_operations_mandatory_monitoring_readiness;
pub(crate) use mandatory_readiness_api::{
    core_client, core_document, CoreServiceTokens, CoreUnavailable,
};
mod gpu_probe_api;
use gpu_probe_api::{
    api_operations_gpu_driver_observations_ingest, api_operations_gpu_driver_policy,
    api_operations_gpu_driver_probe_dry_run, api_operations_gpu_driver_probe_execute,
};
#[cfg(test)]
#[allow(unused_imports)]
use part1_panel_ids::TEMPLATE;
#[allow(unused_imports)]
use part1_panel_ids::{
    aggregate_upstream_response, api_operations_create_incident, api_operations_incidents,
    api_operations_live, api_operations_live_stream, api_operations_summary, auth_header_str,
    build_live_stream_payload, default_incident_vertical, enrich_incident_items_from_db,
    enrich_upstream_object_from_db, has_disallowed_control_chars, is_db_envelope_meta_key,
    is_db_measured, is_enrichable_count_key, is_measured, is_safe_path_segment,
    json_no_store_response, live_sse_limiter, live_stream_event_kind, merge_db_live_fields, merge_db_object_fields,
    not_measured_reason, now_unix_ms, page_operations, database_response, postgres_direct_response, query_param_value,
    sanitize_query_string, single_upstream_response, validated_bearer_actor, with_optional_query,
    CreateIncidentRequest, IncidentHilRequestPayload, IncidentInterventionRequest,
    IncidentReprobeRequest, API_ENDPOINTS, LIVE_DB_ENRICH_KEYS,
    LIVE_SSE_INTERVAL_SECS, LIVE_SSE_LIMITER, MAX_AUTH_HEADER_LEN, MAX_LIVE_SSE_CONNECTIONS,
    MAX_LIVE_SSE_TICKS, MAX_QUERY_LEN, PANELS,
};
pub use part1_panel_ids::{panel_ids, router};
mod part2_operations_incident_interven;
mod code_security_api;
#[allow(unused_imports)]
use code_security_api::{
    api_cs_adjudicate_issue, api_cs_attack_paths, api_cs_compare_images,
    api_cs_compliance_summary, api_cs_counterfactual_remediation, api_cs_cwe_coverage,
    api_cs_export_sbom_cyclonedx, api_cs_framework_scorecard, api_cs_hot_attack_path_drift,
    api_cs_hot_attack_paths, api_cs_hot_calibration, api_cs_hot_preregister, api_cs_hot_settle,
    api_cs_import_sarif, api_cs_list_repositories, api_cs_pipeline_readiness, api_cs_policy_gate,
    api_cs_query_sbom, api_cs_refresh_osv_db, api_cs_register_repository, api_cs_remediation_pack,
    api_cs_scan_container_image, api_cs_trigger_scan, api_cs_update_policy,
    enforce_code_security_write_auth, SbomQueryParams,
};
#[allow(unused_imports)]
use part2_operations_incident_interven::{
    api_code_security_source_context, api_operations_alert_quality, api_operations_automation,
    api_operations_automation_blueprints, api_operations_baselines,
    api_operations_conversation_delivery, api_operations_detection_readiness, api_operations_gpu,
    api_operations_hil_decision, api_operations_hil_queue, api_operations_incident_hil_request,
    api_operations_incident_intervention, api_operations_incident_reprobe,
    api_operations_processes, api_operations_scheduler_runs, api_operations_security,
    api_operations_workflow_apps, decider, HilDecisionRequest, SourceContextQuery, IDEMPOTENCY_HEADER,
};
mod part3_operations_background_tasks;
#[allow(unused_imports)]
use part3_operations_background_tasks::{
    api_operations_background_tasks, api_operations_onboarding, api_operations_provision,
    api_operations_scheduled_continuations,
};
mod threat_map_api;
#[allow(unused_imports)]
use threat_map_api::{
    api_operations_threat_map, api_operations_threat_map_ingest, api_operations_threat_map_rules,
};

#[cfg(test)]
mod tests_live;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_code_security_wire;
#[cfg(test)]
mod tests_approvals;
