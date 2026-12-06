//! Domain 5: 감사·이력 (`evidence`, 6 panels).
//! Owned by the `evidence` domain stream.
//!
//! Pure-Rust Axum handlers for:
//! - `GET /evidence`
//! - `GET /api/v4/evidence/summary`
//! - `GET /api/v4/evidence/audit`
//! - `GET /api/v4/evidence/trace`
//! - `GET /api/v4/evidence/rca`
//! - `GET /api/v4/evidence/browser-evidence`
//! - `GET /api/v4/evidence/conversations`
//! - `GET /api/v4/evidence/reports`


use axum::{
    extract::State,
    http::{header, HeaderMap, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use serde_json::{json, Value};

use crate::{
    upstream::UpstreamOutcome,
    AppState,
};

mod part1_panel_ids;
pub use part1_panel_ids::{panel_ids, router};
#[allow(unused_imports)]
use part1_panel_ids::{PANELS, SCHEMA_VERSION, MAX_QUERY_BYTES, MAX_QUERY_PARAMS, MAX_SEARCH_QUERY_BYTES, MAX_AUTH_HEADER_BYTES, MIN_LIMIT, MAX_LIMIT, AUDIT_QUERY_KEYS, AUDIT_ALLOWED_MODES, AUDIT_ALLOWED_CATEGORIES, AUDIT_ALLOWED_WINDOWS, RCA_QUERY_KEYS, BROWSER_QUERY_KEYS, BROWSER_ALLOWED_RETENTION, BROWSER_ALLOWED_FINDING, CONVERSATION_QUERY_KEYS, CONVERSATION_ALLOWED_MODES, CONVERSATION_ALLOWED_ROLES, REPORT_QUERY_KEYS, REPORT_ALLOWED_WINDOWS, SENSITIVE_BROWSER_KEYS, page_evidence, api_evidence_summary, api_evidence_audit, api_evidence_trace, api_evidence_rca, api_evidence_browser_evidence, api_evidence_conversations, api_evidence_reports, fmt_ko_commas, enrich_reports_summary_rules_from_upstream, enrich_operational_rules_from_upstream, api_evidence_reports_detailed};
#[cfg(test)]
#[allow(unused_imports)]
use part1_panel_ids::{TEMPLATE};
mod part2_evidence_reports_export_pdf;
#[allow(unused_imports)]
use part2_evidence_reports_export_pdf::{api_evidence_reports_export_pdf, json_api_response, extract_auth, sanitize_upstream_url, is_measured, is_db_measured, is_auth_denied, is_migrated_stub_payload, payload_has_non_empty_array, payload_is_empty_items_or_stub, payload_is_empty_rca_or_stub, payload_is_empty_trace_or_stub, payload_is_empty_conversations_or_stub, normalize_upstream_audit_payload, normalize_timestamp_aliases, normalize_upstream_trace_timestamps, enrich_trace_payload_from_audit_items_if_needed, source_status_json, extract_audit_integrity, audit_integrity_flags, scrub_browser_evidence_payload, not_measured_integrity, upstream_unavailable_reason, resolve_fallback_reason, bad_request_response, is_safe_correlation_id, ValidationError, validate_optional_identifier, validate_limit_param, validate_u64_param, validate_enum_param, validate_search_query, parse_query_pairs, find_query, build_forwarded_path, encode_query_component, percent_decode, hex_val};

pub(crate) mod wef_vector_pdf;

#[cfg(test)]
mod tests;
