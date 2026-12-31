// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Domain 5: 감사·이력 (`evidence`, 6 panels).
//! Owned by the `evidence` domain stream.
//!
//! Pure-Rust Axum handlers for:
//! - `GET /evidence`
//! - `GET /api/v1/evidence/summary`
//! - `GET /api/v1/evidence/audit`
//! - `GET /api/v1/evidence/trace`
//! - `GET /api/v1/evidence/rca`
//! - `GET /api/v1/evidence/browser-evidence`
//! - `GET /api/v1/evidence/conversations`
//! - `GET /api/v1/evidence/reports`

use axum::{
    extract::State,
    http::{header, HeaderMap, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{get, patch, post},
    Json, Router,
};
use serde_json::{json, Value};

use crate::{upstream::UpstreamOutcome, AppState};

mod part1_panel_ids;
#[cfg(test)]
#[allow(unused_imports)]
use part1_panel_ids::TEMPLATE;
#[allow(unused_imports)]
use part1_panel_ids::{
    api_evidence_audit, api_evidence_browser_evidence, api_evidence_conversations,
    api_evidence_rca, api_evidence_reports, api_evidence_reports_detailed, api_evidence_summary,
    api_evidence_trace, enrich_operational_rules_from_upstream,
    enrich_reports_summary_rules_from_upstream, fmt_ko_commas, page_evidence,
    AUDIT_ALLOWED_CATEGORIES, AUDIT_ALLOWED_MODES, AUDIT_ALLOWED_WINDOWS, AUDIT_QUERY_KEYS,
    BROWSER_ALLOWED_FINDING, BROWSER_ALLOWED_RETENTION, BROWSER_QUERY_KEYS,
    CONVERSATION_ALLOWED_MODES, CONVERSATION_ALLOWED_ROLES,
    MAX_AUTH_HEADER_BYTES, MAX_LIMIT, MAX_QUERY_BYTES, MAX_QUERY_PARAMS, MAX_SEARCH_QUERY_BYTES,
    MIN_LIMIT, PANELS, REPORT_ALLOWED_WINDOWS, REPORT_QUERY_KEYS, SCHEMA_VERSION,
    SENSITIVE_BROWSER_KEYS,
};
pub use part1_panel_ids::{panel_ids, router};
mod part2_evidence_reports_export_pdf;
#[allow(unused_imports)]
use part2_evidence_reports_export_pdf::{
    api_evidence_reports_export_pdf, audit_integrity_flags, bad_request_response,
    build_forwarded_path, encode_query_component, enrich_trace_payload_from_audit_items_if_needed,
    extract_audit_integrity, extract_auth, find_query, hex_val, is_auth_denied, is_db_measured,
    is_measured, is_migrated_stub_payload, is_safe_correlation_id, json_api_response,
    normalize_timestamp_aliases, normalize_upstream_audit_payload,
    normalize_upstream_trace_timestamps, not_measured_integrity, parse_query_pairs,
    payload_has_non_empty_array, payload_is_empty_conversations_or_stub,
    payload_is_empty_items_or_stub, payload_is_empty_trace_or_stub,
    percent_decode, sanitize_upstream_url, scrub_browser_evidence_payload,
    source_status_json, upstream_unavailable_reason, validate_enum_param, validate_limit_param,
    validate_optional_identifier, validate_search_query, validate_u64_param, ValidationError,
};
pub(crate) mod part3_evidence_reports_export_xlsx;
use part3_evidence_reports_export_xlsx::api_evidence_reports_export_xlsx;
pub(crate) mod security_report_export_xlsx;
mod accepted_risks_sheet;
mod report_schedules;
mod person_actions_api;
use person_actions_api::api_evidence_person_actions;
pub(crate) mod operations_report_api;
use operations_report_api::{api_operations_report, api_operations_report_file, api_operations_report_keep, api_operations_report_step};
use report_schedules::{
    api_evidence_report_schedules_acs_activate, api_evidence_report_schedules_create, api_evidence_report_schedules_creators,
    api_evidence_report_schedules_delete, api_evidence_report_schedules_list,
    api_evidence_report_schedules_patch, api_evidence_report_schedules_run_now,
};
mod site_login_probe_api;
use site_login_probe_api::{
    api_evidence_site_login_captures, api_evidence_site_login_captures_scan,
    api_evidence_site_login_screenshot,
};

pub(crate) mod wef_vector_pdf;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_security_reports_and_schedules;
