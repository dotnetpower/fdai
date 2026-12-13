//! Domain 8 (`chat`, 3-pane workspace + SSE) PostgreSQL repository.
//! Provides bounded, read-only SQL grounding against local PostgreSQL tables
//! (`conversation_outbound_delivery`, `ontology_resource`, `ontology_link`,
//! `audit_log`, `operator_incident_projection`, `llm_invocation`).


use crate::db::{cell_i64, cell_str, quote_like_contains, DbHandle};
use fdai_adapter_postgres::pg_quote_literal;
use fdai_domain_core::conversation_grounding::{CatalogSnapshot, SemanticQuestionForm};
use fdai_domain_core::azure_support_ticket::{
    redact_support_payload_secrets, ProblemClassificationEntry, SupportServiceEntry,
    AZURE_SUPPORT_API_VERSION,
};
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
mod part1_cachedchatsnapshot;
#[allow(unused_imports)]
pub use part1_cachedchatsnapshot::{ChatResourceRow, ChatResourceGroupRow, ChatResourceStateRow, ChatChangeSummaryRow, ChatTransitionRow, ChatKnowledgeDocRow, ChatRuleSummaryRow, ChatSecurityPostureRow, ChatLinkRow, ChatIncidentRow, ChatAuditRow, ChatExecutedQuery, ChatCodeSecurityRow, ChatRbacPrincipalRow, ChatRbacIdentityEvidence, ChatDbEvidence, human_object_type_ko, human_location_ko, clean_parens, short_resource_id, display_name_for_entity, is_clean_conversational_or_meta_prompt, is_iam_identity_prompt, is_resource_group_prompt, is_inventory_summary_prompt, is_resource_state_prompt, is_change_or_freshness_prompt, is_governance_rag_prompt, is_rule_prompt, is_security_prompt, fetch_chat_health, human_state_ko, human_vertical_ko, human_severity_ko, human_channel_ko, human_mode_ko, human_actor_ko, human_action_ko, human_rule_ko, human_remediation_ko, extract_incident_target_resource};
#[allow(unused_imports)]
use part1_cachedchatsnapshot::{CachedChatSnapshot, CHAT_SNAPSHOT_CACHE, CHAT_SNAPSHOT_TTL, chat_snapshot_cache, ENTITY_DISPLAY_NAME_SQL, short_resource_label, connectivity_pct, hash_prefix, icon_for_resource, chat_scope_query_value, is_sentinel_scope, azure_builtin_role_name, query_rbac_identity_evidence, is_code_security_evidence_prompt, extract_code_sec_advisory_tokens, extract_bilingual_rag_terms, extract_query_keywords, is_leap_year, days_in_month};
mod part2_format_iso_utc_to_kst;
#[allow(unused_imports)]
pub use part2_format_iso_utc_to_kst::{format_iso_utc_to_kst, format_iso_utc_to_kst_en, build_audit_event_sentence, fetch_chat_sessions, fetch_chat_sessions_filtered, is_safe_chat_session_key, upsert_persisted_chat_session, load_persisted_chat_session, list_persisted_chat_sessions, delete_persisted_chat_session, query_network_deep_posture, query_azure_resource_graph_readonly, query_k8s_workloads_readonly, fetch_azure_support_services_readonly, fetch_azure_support_classifications_readonly, fetch_azure_support_preflight_readonly, fetch_azure_signed_in_profile_readonly, check_azure_support_ticket_name_readonly, submit_azure_support_ticket_if_armed, load_safe_versioned_memory};
#[allow(unused_imports)]
use part2_format_iso_utc_to_kst::{MAX_PERSISTED_SESSION_BYTES, NETWORK_POSTURE_CACHE, NETWORK_POSTURE_TTL, ARG_HEALTH_CACHE, ARG_HEALTH_TTL, MAX_CONCURRENT_ARG_PROBES, MAX_ARG_STDOUT_BYTES, MAX_MEMORY_PAYLOAD_BYTES, MAX_LIVE_REPORT_BYTES, CHAT_MEMORY_WRITE_LOCK, MAX_CONCURRENT_K8S_PROBES, MAX_K8S_STDOUT_BYTES, K8S_POSTURE_CACHE_TTL_SECS, is_safe_cli_arg_token, K8S_POSTURE_CACHE, K8S_REFRESH_IN_FLIGHT, fetch_k8s_posture_from_db_fast, spawn_k8s_posture_background_refresh, MAX_CONCURRENT_SUPPORT_PROBES, SUPPORT_SERVICES_CACHE_TTL_SECS, MAX_SUPPORT_STDOUT_BYTES, SUPPORT_SERVICES_CACHE, SUPPORT_PREFLIGHT_CACHE_TTL_SECS, SUPPORT_PREFLIGHT_CACHE, SUPPORT_PROFILE_CACHE, SUPPORT_CLASSIFICATIONS_CACHE};
mod part3_merge_safe_versioned_memory;
#[allow(unused_imports)]
pub use part3_merge_safe_versioned_memory::{merge_safe_versioned_memory, save_chat_live_report, list_chat_live_reports, query_multihop_ontology_graph, query_bitemporal_topology_diff, save_norns_shadow_rule_draft, list_norns_shadow_rules, fetch_chat_session_turns_from_db, fetch_chat_context, fetch_chat_context_for_node, fetch_full_catalog_snapshot, query_chat_evidence};
#[allow(unused_imports)]
use part3_merge_safe_versioned_memory::{NORNS_RULE_WRITE_LOCK, MAX_NORNS_RULE_BYTES, MAX_PERSISTED_NORNS_RULES, MAX_BITEMPORAL_NAME_CHARS, CATALOG_SNAPSHOT_CACHE};
mod part4_extract_code_security_findin;
#[allow(unused_imports)]
use part4_extract_code_security_findin::{extract_code_security_findings_stage};
mod part5_query_chat_evidence_with_for;
#[allow(unused_imports)]
pub use part5_query_chat_evidence_with_for::{query_chat_evidence_with_form};
mod part6_db_lineage_value;
#[allow(unused_imports)]
pub use part6_db_lineage_value::{build_db_lineage_value, short_id_label, short_hash_prefix};
mod part7_rag_hybrid_ranker;
#[allow(unused_imports)]
pub use part7_rag_hybrid_ranker::select_ranked_rag_documents;

/// Synchronously clear the in-memory chat ontology/RAG snapshot cache (`DOC-06`).
pub async fn invalidate_chat_snapshot_cache() {
    let mut guard = part1_cachedchatsnapshot::chat_snapshot_cache().write().await;
    *guard = None;
}

#[cfg(test)]
mod scope_tests;
