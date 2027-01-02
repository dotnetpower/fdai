// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Domain 8 (`chat`, 3-pane workspace + SSE) PostgreSQL repository.
//! Provides bounded, read-only SQL grounding against local PostgreSQL tables
//! (`conversation_outbound_delivery`, `ontology_resource`, `ontology_link`,
//! `audit_log`, `operator_incident_projection`, `llm_invocation`).

use crate::db::{cell_i64, cell_str, quote_like_contains, DbHandle};
use fdai_adapter_postgres::pg_quote_literal;
use fdai_domain_core::azure_support_ticket::{
    redact_support_payload_secrets, ProblemClassificationEntry, SupportServiceEntry,
    AZURE_SUPPORT_API_VERSION,
};
use fdai_domain_core::conversation_grounding::{CatalogSnapshot, SemanticQuestionForm};
use fdai_domain_core::k8s_workload_analyzer::{
    is_safe_readonly_kubectl_command, parse_kubectl_list_json, AksClusterPowerStatus,
    K8sWorkloadPostureReport,
};
use fdai_domain_core::network_posture_analyzer::{
    analyze_network_posture, is_safe_readonly_arg_kql, NetworkDeepPostureReport, RawNetworkResource,
};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;

mod empirical_causal_enrichment;
mod evidence_lookup;
pub(crate) use evidence_lookup::{civil_date, is_in_place, places_of_names, short_target, NamedPlace};
pub use evidence_lookup::{waf, agent_named, evidence_plan_catalog, operating_notes, today_and_yesterday, log_line_period, run_evidence_lookups, LookupResult, LookupSeries, UnnamedAct, UnnamedActs, AGENT_DUTIES, HIDDEN_PERSON};
mod ledger_breakdowns;
use ledger_breakdowns::query_ledger_breakdowns;
pub use ledger_breakdowns::{
    ChatAttachment, ChatChangeCount, ChatClosedIncidents, ChatFindingResource,
    ChatFindingResources, ChatLedgerBreakdowns, ChatNamedRecentChange, ChatResourceCell,
};
pub(crate) mod regular_checks;
pub(crate) mod saved_queries;
pub(crate) mod outside_entries;
pub(crate) mod procedures;
pub(crate) mod usage;
pub(crate) mod after_changes;
mod ledger_census;
use ledger_census::query_ledger_census;
pub use ledger_census::{
    named_target_tokens, ChatApprovalGroup, ChatIncidentGroup, ChatLedgerCensus, ChatNamedChange,
    ChatNamedIncident, ChatNamedLink, ChatNamedResource, ChatNamedTarget,
};
mod retention;
pub use retention::spawn_conversation_retention;
mod shared_state;
pub use shared_state::{
    count_chat_request, first_time, read_sealed, share_sealed, take_sealed, SharedFocus,
};
mod part1_cachedchatsnapshot;
#[allow(unused_imports)]
use part1_cachedchatsnapshot::{
    azure_builtin_role_name, chat_scope_query_value, chat_snapshot_cache, connectivity_pct,
    days_in_month, extract_bilingual_rag_terms, extract_code_sec_advisory_tokens,
    extract_query_keywords, hash_prefix, icon_for_resource, is_code_security_evidence_prompt,
    is_leap_year, is_sentinel_scope, query_rbac_identity_evidence, short_resource_label,
    CachedChatSnapshot, CHAT_SNAPSHOT_CACHE, CHAT_SNAPSHOT_TTL, ENTITY_DISPLAY_NAME_SQL,
};
#[allow(unused_imports)]
pub use part1_cachedchatsnapshot::{
    clean_parens, display_name_for_entity, extract_incident_target_resource, fetch_chat_health,
    human_action_ko, human_actor_ko, human_channel_ko, human_location_ko, human_mode_ko,
    human_object_type_ko, human_remediation_ko, human_rule_ko, human_severity_ko, human_state_ko,
    human_vertical_ko, is_change_or_freshness_prompt, is_clean_conversational_or_meta_prompt,
    is_governance_rag_prompt, is_handover_prompt, is_iam_identity_prompt,
    is_inventory_summary_prompt, is_open_incident_state, is_operational_alert_prompt,
    is_resource_group_prompt, is_resource_state_prompt, is_rule_prompt, is_security_prompt,
    short_resource_id, ChatAuditRow, ChatChangeSummaryRow, ChatCodeSecurityRow, ChatDbEvidence,
    ChatExecutedQuery, ChatIncidentRow, ChatKnowledgeDocRow, ChatLinkRow, ChatRbacIdentityEvidence,
    ChatRbacPrincipalRow, ChatResourceGroupRow, ChatResourceRow, ChatResourceStateRow,
    ChatRuleSummaryRow, ChatSecurityPostureRow, ChatRecordedChangeRow,
};
mod part2_format_iso_utc_to_kst;
pub(crate) use part2_format_iso_utc_to_kst::list_persisted_chat_sessions;
#[allow(unused_imports)]
pub use part2_format_iso_utc_to_kst::{
    build_audit_event_sentence, check_azure_support_ticket_name_readonly,
    delete_persisted_chat_session, fetch_azure_signed_in_profile_readonly,
    fetch_azure_support_classifications_readonly, fetch_azure_support_preflight_readonly,
    fetch_azure_support_services_readonly, fetch_chat_sessions_filtered,
    format_iso_utc_to_kst, format_iso_utc_to_kst_en, is_safe_chat_session_key,
    load_persisted_chat_session, load_safe_versioned_memory, persisted_chat_session_time,
    query_azure_resource_graph_readonly, query_k8s_workloads_readonly, query_network_deep_posture,
    submit_azure_support_ticket_if_armed, upsert_persisted_chat_session,
};
#[allow(unused_imports)]
use part2_format_iso_utc_to_kst::{
    fetch_k8s_posture_from_db_fast, is_safe_cli_arg_token, spawn_k8s_posture_background_refresh,
    ARG_HEALTH_CACHE, ARG_HEALTH_TTL, CHAT_MEMORY_WRITE_LOCK, K8S_POSTURE_CACHE,
    K8S_POSTURE_CACHE_TTL_SECS, K8S_REFRESH_IN_FLIGHT, MAX_ARG_STDOUT_BYTES,
    MAX_CONCURRENT_ARG_PROBES, MAX_CONCURRENT_K8S_PROBES, MAX_CONCURRENT_SUPPORT_PROBES,
    MAX_K8S_STDOUT_BYTES, MAX_LIVE_REPORT_BYTES, MAX_MEMORY_PAYLOAD_BYTES,
    MAX_PERSISTED_SESSION_BYTES, MAX_SUPPORT_STDOUT_BYTES, NETWORK_POSTURE_CACHE,
    NETWORK_POSTURE_TTL, SUPPORT_CLASSIFICATIONS_CACHE, SUPPORT_PREFLIGHT_CACHE,
    SUPPORT_PREFLIGHT_CACHE_TTL_SECS, SUPPORT_PROFILE_CACHE, SUPPORT_SERVICES_CACHE,
    SUPPORT_SERVICES_CACHE_TTL_SECS,
};
mod part3_merge_safe_versioned_memory;
#[allow(unused_imports)]
pub use part3_merge_safe_versioned_memory::{
    fetch_chat_context, fetch_chat_context_for_node, fetch_chat_session_turns_from_db,
    fetch_full_catalog_snapshot, list_chat_live_reports, list_norns_shadow_rules,
    merge_safe_versioned_memory, query_chat_evidence,
    query_multihop_ontology_graph, save_chat_live_report, save_norns_shadow_rule_draft,
};
#[allow(unused_imports)]
use part3_merge_safe_versioned_memory::{
    CATALOG_SNAPSHOT_CACHE, MAX_NORNS_RULE_BYTES,
    MAX_PERSISTED_NORNS_RULES, NORNS_RULE_WRITE_LOCK,
};
mod part4_extract_code_security_findin;
#[allow(unused_imports)]
use part4_extract_code_security_findin::extract_code_security_findings_stage;
mod part5_query_chat_evidence_with_for;
#[allow(unused_imports)]
pub use part5_query_chat_evidence_with_for::query_chat_evidence_with_form;
mod part6_db_lineage_value;
#[allow(unused_imports)]
pub use part6_db_lineage_value::{build_db_lineage_value, short_hash_prefix, short_id_label};
mod part7_rag_hybrid_ranker;
#[allow(unused_imports)]
pub use part7_rag_hybrid_ranker::select_ranked_rag_documents;

mod resource_labels;
pub use resource_labels::{distinct_resource_labels, NamedResource};

/// Synchronously clear the in-memory chat ontology/RAG snapshot cache (`DOC-06`).
pub async fn invalidate_chat_snapshot_cache() {
    let mut guard = part1_cachedchatsnapshot::chat_snapshot_cache()
        .write()
        .await;
    *guard = None;
}

#[cfg(test)]
mod scope_tests;
