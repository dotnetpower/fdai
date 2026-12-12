//! Domain 4: 거버넌스 (`governance`, 13 panels).
//! Owned by the `governance` domain stream.
//!
//! Pure-Rust Axum handlers bridging the 13 Governance workbench panels with
//! `services_rs/operator-service` while preserving fail-closed, read-only,
//! and `not-measured` (never fabricating `0` when offline/uncollected) semantics.

use axum::{
    extract::{DefaultBodyLimit, Path as AxumPath, RawQuery, State},
    handler::Handler,
    http::{header, HeaderMap, StatusCode},
    response::Response,
    routing::{delete, get, patch, post},
    Json, Router,
};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use crate::{repos::governance as gov_repo, upstream::UpstreamOutcome, AppState};

mod part1_ruleslistcacheentry;
pub use part1_ruleslistcacheentry::{panel_ids, api_endpoints, router};
#[allow(unused_imports)]
use part1_ruleslistcacheentry::{RulesListCacheEntry, RULES_LIST_CACHE_TTL_SECS, RULES_LIST_CACHE_MAX_ENTRIES, RULES_LIST_CACHE, RULES_LIST_SINGLEFLIGHT, rules_list_cache, acquire_rules_singleflight_lock, rules_cache_key, evict_stale_rules_list_cache, is_exact_loopback_host, is_loopback_origin, validate_same_origin_mutation, sanitize_interview_responder, invalidate_rules_list_cache, MAX_AUTH_HEADER_BYTES, MAX_RAW_QUERY_BYTES, MAX_QUERY_PAIRS, MAX_GOVERNANCE_WRITE_BODY_BYTES, HEADER_OPERATOR_TOKEN, governance_error_payload, require_governance_mutation_auth, verify_governance_mutation_auth_with_config, should_fetch_live_shield_outcomes, is_mandatory_rule_severity, is_safe_rule_id, json_no_store_status, validate_auth_header_strict, validate_security_cves_query, validate_security_filter_enums, hex_val, percent_decode_component, parse_query_params, query_usize, is_repo_measured, mutation_idempotency_key, PANELS, API_ENDPOINTS, page_governance, extract_auth, has_forbidden_query_sequence, sanitize_query_string, json_no_store_response, build_upstream_path, reason_for_outcome, measured_envelope, postgres_measured_envelope, not_measured_response, is_gov_db_meta_key, is_gov_enrichable_count_key, merge_gov_db_object, enrich_ontology_explore_nodes_from_db, enrich_gov_payload_with_db, normalize_ontology_graph_payload, normalize_ontology_explore_payload, proxy_governance_get_or_db, proxy_governance_get_with_fallback_or_db, api_governance_summary, fetch_live_shield_outcomes, api_governance_rules};
#[cfg(test)]
#[allow(unused_imports)]
use part1_ruleslistcacheentry::TEMPLATE;
#[allow(unused_imports)]
use part1_ruleslistcacheentry::{
    acquire_rules_singleflight_lock, api_governance_rules, api_governance_summary,
    build_upstream_path, enrich_gov_payload_with_db, enrich_ontology_explore_nodes_from_db,
    evict_stale_rules_list_cache, extract_auth, fetch_live_shield_outcomes,
    governance_error_payload, has_forbidden_query_sequence, hex_val, invalidate_rules_list_cache,
    is_exact_loopback_host, is_gov_db_meta_key, is_gov_enrichable_count_key, is_loopback_origin,
    is_mandatory_rule_severity, is_repo_measured, is_safe_rule_id, json_no_store_response,
    json_no_store_status, measured_envelope, merge_gov_db_object, mutation_idempotency_key,
    normalize_ontology_explore_payload, normalize_ontology_graph_payload, not_measured_response,
    page_governance, parse_query_params, percent_decode_component, postgres_measured_envelope,
    proxy_governance_get_or_db, proxy_governance_get_with_fallback_or_db, query_usize,
    reason_for_outcome, require_governance_mutation_auth, rules_cache_key, rules_list_cache,
    sanitize_interview_responder, sanitize_query_string, should_fetch_live_shield_outcomes,
    validate_auth_header_strict, validate_same_origin_mutation, validate_security_cves_query,
    validate_security_filter_enums, RulesListCacheEntry, API_ENDPOINTS, HEADER_OPERATOR_TOKEN,
    MAX_AUTH_HEADER_BYTES, MAX_GOVERNANCE_WRITE_BODY_BYTES, MAX_QUERY_PAIRS, MAX_RAW_QUERY_BYTES,
    PANELS, RULES_LIST_CACHE, RULES_LIST_CACHE_MAX_ENTRIES, RULES_LIST_CACHE_TTL_SECS,
    RULES_LIST_SINGLEFLIGHT,
};
pub use part1_ruleslistcacheentry::{api_endpoints, panel_ids, router};
mod part2_governance_rule_detail;
#[allow(unused_imports)]
use part2_governance_rule_detail::{
    api_governance_architecture, api_governance_blast_radius, api_governance_exemptions_create,
    api_governance_exemptions_list, api_governance_exemptions_revoke, api_governance_knowledge,
    api_governance_knowledge_provider, api_governance_ontology_graph,
    api_governance_ontology_instances, api_governance_ontology_instances_explore,
    api_governance_ontology_instances_states, api_governance_ontology_lineage,
    api_governance_promotion_gates, api_governance_rule_activation_toggle,
    api_governance_rule_candidates_list, api_governance_rule_candidates_promote,
    api_governance_rule_candidates_register, api_governance_rule_detail,
    api_governance_rules_enforce_mandatory, api_governance_rules_findings_summary,
    api_governance_workflows, api_governance_workflows_draft_delete,
    api_governance_workflows_draft_save, api_governance_workflows_validate,
    handle_governance_knowledge, merge_local_workflow_drafts_into_response,
    ontology_explore_payload_has_data, ontology_graph_payload_has_nodes,
    ontology_instances_payload_has_data, ontology_lineage_payload_has_data,
    ontology_states_payload_has_data, sync_exemption_to_core_gateway, validate_workflows_query,
};
mod part3_governance_documents;
#[allow(unused_imports)]
use part3_governance_documents::{
    api_governance_assessment_interviews_list, api_governance_assessment_interviews_save,
    api_governance_documents, api_governance_documents_analyze_upload,
    api_governance_documents_causal_infer, api_governance_documents_commit_upload,
    api_governance_documents_delete, api_governance_documents_distill,
    api_governance_documents_reconcile, api_governance_documents_revert,
    api_governance_documents_save, api_governance_documents_toggle_active,
    api_governance_frameworks, api_governance_interviews_queue,
    api_governance_ontology_lineage_graph, api_governance_rule_request_verify,
    api_governance_scope, api_governance_security_cves, api_governance_security_cves_sync,
    api_governance_security_posture, api_governance_security_subscription_shield,
    api_governance_security_unknown_vulns, api_governance_trust_routing, check_doc_mutation_guards,
    interview_queue_cache, invalidate_interview_queue_cache, INTERVIEW_QUEUE_CACHE,
    INTERVIEW_QUEUE_CACHE_TTL_SECS, SHIELD_LIVE_CACHE_TTL_SECS, SUBSCRIPTION_SHIELD_LIVE_CACHE,
};

#[cfg(test)]
mod tests;
#[cfg(test)]
mod threat_intel_ui_tests;
