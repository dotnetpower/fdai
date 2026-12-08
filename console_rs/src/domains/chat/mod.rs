//! Domain 8: AI 채팅 (`chat`, fullscreen 3-pane workspace + global right sidebar + SSE).
//! Owned by the `chat` domain stream.


use std::collections::VecDeque;
use std::convert::Infallible;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::{
    body::{to_bytes, Body},
    extract::{Extension, Path, Query, State},
    http::{header, HeaderMap, HeaderName, HeaderValue, StatusCode},
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse, Response,
    },
    routing::{delete, get, post},
    Json, Router,
};
use futures_util::stream;
use http_body_util::{BodyExt, Full};
use hyper::body::Bytes;
use hyper::{Method, Request, Uri};
use hyper_util::client::legacy::{connect::HttpConnector, Client};
use hyper_util::rt::TokioExecutor;
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::sync::RwLock;

#[cfg(test)]
use fdai_domain_core::higher_order_monitor::{
    bind_higher_order_thought, compute_recurrent_convergence, DEFAULT_IGNITION_THRESHOLD,
};
use fdai_domain_core::self_knowledge_distiller::{
    build_closed_evidence_pack, build_meta_citations_json, classify_self_knowledge_intent,
    query_self_knowledge, render_t0_concept_answer_ko, SelfKnowledgeIntent,
};

use crate::{
    repos::chat::{
        build_audit_event_sentence, build_db_lineage_value, clean_parens,
        delete_persisted_chat_session, display_name_for_entity, fetch_chat_context_for_node,
        fetch_azure_signed_in_profile_readonly, fetch_azure_support_classifications_readonly,
        fetch_azure_support_preflight_readonly, fetch_azure_support_services_readonly,
        fetch_chat_health,
        fetch_chat_session_turns_from_db, fetch_chat_sessions_filtered,
        fetch_full_catalog_snapshot, format_iso_utc_to_kst, human_actor_ko, human_location_ko,
        human_object_type_ko, human_rule_ko, human_severity_ko, human_state_ko, human_vertical_ko,
        is_change_or_freshness_prompt, is_clean_conversational_or_meta_prompt,
        is_governance_rag_prompt, is_iam_identity_prompt,
        is_inventory_summary_prompt,
        is_resource_group_prompt, is_resource_state_prompt, is_rule_prompt, is_security_prompt,
        list_chat_live_reports, list_norns_shadow_rules, list_persisted_chat_sessions,
        load_persisted_chat_session, load_safe_versioned_memory, merge_safe_versioned_memory,
        query_azure_resource_graph_readonly, query_bitemporal_topology_diff,
        query_chat_evidence_with_form, query_k8s_workloads_readonly, query_multihop_ontology_graph,
        query_network_deep_posture, save_chat_live_report, save_norns_shadow_rule_draft,
        short_id_label, short_resource_id, submit_azure_support_ticket_if_armed,
        upsert_persisted_chat_session, ChatDbEvidence,
    },
    AppState, SseLeaseDropGuard,
};
use fdai_domain_core::ag_ui_surface::{
    build_bitemporal_timeline_surface, build_cidr_overlap_map_surface,
    build_metric_bar_chart_surface, build_topology_graph_surface,
    build_twin_conformal_chart_surface, validate_ag_ui_action, BitemporalChangeInput,
    GraphEdgeInput, MetricBarItem,
};
use fdai_domain_core::azure_support_ticket::{
    build_azure_support_ticket_draft, match_best_problem_classification,
    match_best_support_service, parse_llm_support_draft_json, AzureSupportDraftInput,
};
use fdai_domain_core::constitutional_command_deck::{
    build_complete_accounting_cursor, build_epistemic_claim_ledger,
    build_seven_safeguard_action_proposal, distill_norns_t0_rego_shadow_rule,
    run_causal_and_twin_analysis, run_real_pantheon_deliberation_with_scope,
};
use fdai_domain_core::conversation_grounding::{
    apply_soft_disclosure_annotation, bind_turn_hot_verdict,
    build_epistemic_prompt_contract_localized, detect_epistemic_request_fallback,
    humanize_grounding_violation, is_soft_disclosure_violation, parse_and_validate_question_form,
    verify_answer_claims_full, AbsenceProofReceipt, CatalogSnapshot, EpistemicMode,
    SemanticQuestionForm, VClaimInput, VClaimVerdict,
};
use fdai_domain_core::higher_order_monitor::{
    evaluate_deliberation_hot_meta, evaluate_pre_reasoning_meta,
};
use fdai_domain_core::k8s_workload_analyzer::{is_k8s_workload_prompt, K8sWorkloadPostureReport};
use fdai_domain_core::network_posture_analyzer::NetworkDeepPostureReport;
use fdai_domain_core::typo_normalizer::normalize_operator_prompt_typos;
use chat_self_knowledge::*;
use chat_support_and_actions::*;
use chat_session_endpoints::*;
use chat_autonomous_tools::*;
use chat_benchmark::*;
use chat_surfaces::*;

mod part1_answerverificationmetrics;
#[allow(unused_imports)]
pub use part1_answerverificationmetrics::{panel_ids, router};
#[allow(unused_imports)]
use part1_answerverificationmetrics::{MAX_VCLAIM_ALLOWED_IDENTIFIERS, VCLAIM_SLOT1_PRIMARY_CAP, VCLAIM_SLOT2_DOMAIN_CAP, AnswerVerificationMetrics, ANSWER_VERIFICATION_METRICS, snapshot_answer_verification_metrics, merge_upstream_usage, aggregate_turn_telemetry_from_trajectory, PANELS, MAX_CHAT_BODY_BYTES, MAX_UPSTREAM_SSE_BYTES, MAX_AUTH_HEADER_BYTES, MAX_CONCURRENT_CHAT_STREAMS, LOCAL_SESSION_HEADER, PANTHEON_AGENTS, SEVEN_SAFEGUARDS, REQUEST_SEQ, ACTIVE_CHAT_STREAMS, SHARED_HTTP_CLIENT, SharedChatStore, MAX_STORED_SESSIONS, MAX_TURNS_PER_SESSION, StoredChatTurn, StoredChatSession, ChatMemoryStore, now_utc_iso, make_session_title, SessionHistoryContext, extract_ascii_ident_tokens, serialize_stored_session, load_session_history_context, persist_chat_turn, list_stored_session_values, SessionsQuery, ContextQuery, SafeAuthHeaders, ParsedStreamRequest, UpstreamStreamResult, ChatTurnTimings, StreamLeaseGuard, shared_http_client, validate_same_origin_write_request, apply_security_headers, secure_json_response, MAX_CHAT_WRITE_CONCURRENCY, ACTIVE_CHAT_WRITES, ChatWriteLease, try_acquire_chat_write_lease, sanitize_memory_learning_text, redact_memory_payload, redact_live_report_entry, normalize_report_verification_status, api_chat_memory_get, api_chat_memory_merge, api_chat_reports_list, api_chat_reports_save};
#[cfg(test)]
#[allow(unused_imports)]
use part1_answerverificationmetrics::{TEMPLATE};
mod part2_chat_stream;
#[allow(unused_imports)]
use part2_chat_stream::{api_chat_stream, api_chat_messages, extract_safe_header, extract_safe_auth_headers, normalize_session_filter, sanitize_request_id, is_zero_width_obfuscation, decode_percent_ascii_for_security, sanitize_prompt_contract_markers, normalize_obfuscated_ascii, NormalizedQuery};
mod part3_resourcefamilyspec;
#[allow(unused_imports)]
use part3_resourcefamilyspec::{ResourceFamilySpec, RESOURCE_FAMILIES, match_families_in_span, strip_control_chars, sanitize_short_label, sanitize_session_id, sanitize_attachment_name, next_request_id, redact_uri_credentials, sanitize_live_stream_delta, redact_sensitive_text, redact_sensitive_tokens, is_read_only_meta_question, detect_mutation_intent, parse_stream_request, relay_upstream_chat_stream, can_skip_semantic_question_form, SemanticQuestionFormReceipt, fetch_semantic_question_form, AutonomousToolBundle, build_epistemic_and_verification_payload, epistemic_mode_label_en};
mod part10_snapshot_staleness;
#[allow(unused_imports)]
use part10_snapshot_staleness::{append_stale_snapshot_banner_if_needed, append_strong_rag_evidence_if_needed, compute_snapshot_age_and_status, compute_snapshot_staleness_warning, format_freshness_age_fields, parse_iso_utc_to_unix_secs};
mod part4_friendly_safe_summary_fallba;
#[allow(unused_imports)]
use part4_friendly_safe_summary_fallba::{build_friendly_safe_summary_fallback, attach_humanized_fallback_note, record_safe_summary_fallback_metrics, run_console_secondary_grounding_guard, relay_upstream_chat_stream_live, parse_upstream_sse_payload, extract_done_fields, ChatTurnBundle, ConversationalKind, is_ascii_english_prompt, classify_conversational_kind, build_conversational_reply, intent_label_for_topic, iql_quote_literal, derive_ontology_iql};
mod part5_executed_query_buckets;
#[allow(unused_imports)]
use part5_executed_query_buckets::{build_executed_query_buckets, build_chat_trajectory_with_timings, build_chat_turn_bundle_with_timings_and_focus, build_chat_sse_events_from_bundle_with_opts, make_sse_event, split_stream_chunks, human_target_scope, build_mutation_blocked_reply, build_cross_domain_href, extract_code_security_identifier_tokens, is_code_security_prompt, incident_relevant_to_query, resource_group_prompt_filters};
#[cfg(test)]
#[allow(unused_imports)]
use part5_executed_query_buckets::{build_chat_trajectory, build_chat_turn_bundle, build_chat_turn_bundle_with_timings, build_chat_sse_events, build_chat_sse_events_from_bundle};
mod part6_upstream_evidence_context;
#[allow(unused_imports)]
use part6_upstream_evidence_context::{build_upstream_evidence_context, is_english_dominant_prompt, extract_prompt_region_filters, extract_explicit_rg_filters, detect_sensitive_exfiltration_intent, infer_prompt_excluded_type_hints, prompt_requires_live_db_lookup, is_non_azure_cloud_query, extract_rule_severity_filters, extract_explicit_policy_id, extract_explicit_sub_query, is_anaphoric_followup_prompt, disambiguate_resource_label};
mod part7_grounded_citations_and_follo;
#[allow(unused_imports)]
use part7_grounded_citations_and_follo::{build_grounded_citations_and_followups};
mod chat_attachment_analyzer;
mod chat_attachment_m365;
#[allow(unused_imports)]
use chat_attachment_analyzer::{
    api_chat_analyze_attachment, emit_ephemeral_attachment_sse, extract_attachment_token_from_json,
    take_ephemeral_analysis, MAX_CHAT_ATTACHMENT_BYTES,
};
mod chat_principal_quota;
#[allow(unused_imports)]
use chat_principal_quota::enforce_chat_principal_quota;
mod chat_vuln_causality_context;
mod live_monitor_briefing;
#[allow(unused_imports)]
use live_monitor_briefing::{strip_panel_header_prefix, is_live_monitor_screen_prompt, is_unmeasured_telemetry_prompt, live_monitor_bucket_lookup_summary, build_live_monitor_summary_reply, build_telemetry_unavailable_reply};
mod part8_db_grounded_reply;
#[allow(unused_imports)]
use part8_db_grounded_reply::{build_db_grounded_reply_with_focus};
#[cfg(test)]
#[allow(unused_imports)]
use part8_db_grounded_reply::{build_db_grounded_reply};
mod part9_db_pantheon_discussion;
#[allow(unused_imports)]
use part9_db_pantheon_discussion::{build_db_pantheon_discussion, build_offline_read_only_reply, build_domain_evidence, build_lineage_preview, build_pantheon_discussion, offline_source_readiness};


#[path = "../chat_self_knowledge.rs"]
mod chat_self_knowledge;


#[path = "../chat_support_and_actions.rs"]
mod chat_support_and_actions;


#[path = "../chat_session_endpoints.rs"]
mod chat_session_endpoints;


#[path = "../chat_autonomous_tools.rs"]
mod chat_autonomous_tools;


#[path = "../chat_benchmark_code_ontology.rs"]
mod chat_benchmark_code_ontology;

#[path = "../chat_ontology_cognitive_bridge.rs"]
mod chat_ontology_cognitive_bridge;

#[path = "../chat_benchmark_pool.rs"]
mod chat_benchmark_pool;

#[path = "../chat_benchmark.rs"]
mod chat_benchmark;


#[path = "../chat_surfaces.rs"]
mod chat_surfaces;


#[cfg(test)]
#[path = "../chat_tests/mod.rs"]
mod tests;
