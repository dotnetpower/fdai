// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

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

mod mandatory_catalog;
use mandatory_catalog::api_governance_mandatory_controls;
mod part1_ruleslistcacheentry;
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
    is_repo_measured, is_safe_rule_id, json_no_store_response,
    json_no_store_status, measured_envelope, merge_gov_db_object, mutation_idempotency_key,
    normalize_ontology_explore_payload, normalize_ontology_graph_payload, not_measured_response,
    not_stored_response,
    page_governance, parse_query_params, percent_decode_component, postgres_measured_envelope,
    proxy_governance_get_or_db, query_usize,
    reason_for_outcome, require_governance_approver, require_governance_mutation_auth, rules_cache_key, rules_list_cache,
    sanitize_query_string, should_fetch_live_shield_outcomes,
    validate_auth_header_strict, validate_security_cves_query,
    validate_security_filter_enums, verify_governance_mutation_auth_with_config,
    RulesListCacheEntry, API_ENDPOINTS, HEADER_OPERATOR_TOKEN, MAX_AUTH_HEADER_BYTES,
    MAX_GOVERNANCE_WRITE_BODY_BYTES, MAX_QUERY_PAIRS, MAX_RAW_QUERY_BYTES, PANELS,
    RULES_LIST_CACHE, RULES_LIST_CACHE_MAX_ENTRIES, RULES_LIST_CACHE_TTL_SECS,
    RULES_LIST_SINGLEFLIGHT,
};
pub(crate) use part1_ruleslistcacheentry::validate_same_origin_mutation;
pub use part1_ruleslistcacheentry::{api_endpoints, panel_ids, router};
mod part2_governance_rule_detail;
#[allow(unused_imports)]
use part2_governance_rule_detail::{
    api_governance_architecture, api_governance_blast_radius, api_governance_exemptions_create,
    api_governance_exemptions_list, api_governance_exemptions_revoke, api_governance_knowledge,
    api_governance_knowledge_provider, api_governance_ontology_graph,
    api_governance_ontology_instances, api_governance_ontology_instances_explore,
    api_governance_ontology_instances_states, api_governance_ontology_lineage,
    api_governance_promotion_gates,
    api_governance_rule_candidates_list, api_governance_rule_candidates_promote,
    api_governance_rule_candidates_register, api_governance_rule_detail,
    api_governance_rules_findings_summary,
    api_governance_workflows, api_governance_workflows_draft_delete,
    api_governance_workflows_draft_save, api_governance_workflows_validate,
    handle_governance_knowledge,
    ontology_explore_payload_has_data, ontology_graph_payload_has_nodes,
    ontology_instances_payload_has_data, ontology_lineage_payload_has_data,
    ontology_states_payload_has_data, sync_exemption_to_core_gateway, validate_workflows_query,
};
mod monitoring_settings_routes;
use monitoring_settings_routes::{api_governance_monitoring_settings, api_governance_monitoring_settings_save};
pub(crate) mod normal_work_routes;
use normal_work_routes::{api_governance_normal_work, api_governance_normal_work_save};
mod concept_icons;
mod lineage_routes;
mod system_map_routes;
use system_map_routes::{api_governance_system_map, api_governance_system_map_groups_save};
mod rule_switch_routes;
use rule_switch_routes::{api_governance_rule_recheck, api_governance_rule_request_verify, 
    api_governance_reference_rules, api_governance_rule_activation_toggle,
    api_governance_rule_changes, api_governance_rules_index,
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
    api_governance_frameworks, api_governance_frameworks_summary, api_governance_interviews_queue,
    api_governance_ontology_lineage_graph,
    api_governance_scope, api_governance_security_cves, api_governance_security_cves_sync,
    api_governance_security_places, api_governance_security_services, api_governance_security_posture, api_governance_security_subscription_shield,
    api_governance_security_unknown_vulns, api_governance_trust_routing, check_doc_mutation_guards,
    interview_queue_cache, invalidate_interview_queue_cache, invalidate_subscription_shield_live_cache, INTERVIEW_QUEUE_CACHE,
    INTERVIEW_QUEUE_CACHE_TTL_SECS, SHIELD_LIVE_CACHE_TTL_SECS, SUBSCRIPTION_SHIELD_LIVE_CACHE,
};

pub(crate) use part3_governance_documents::{
    invalidate_governance_frameworks_and_security_cache as forget_vulnerability_lists, load_live_subscription_shield_cached,
};

#[cfg(test)]
mod mandatory_catalog_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod threat_intel_ui_tests;
