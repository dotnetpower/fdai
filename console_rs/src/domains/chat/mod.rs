// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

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
use fdai_http_runtime::{build_service_http_client, ServiceHttpConnector};
use futures_util::stream;
use http_body_util::{BodyExt, Full};
use hyper::body::Bytes;
use hyper::{Method, Request, Uri};
use hyper_util::client::legacy::Client;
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
    access_gate::{private_data_viewer, PrivateDataViewer},
    repos::chat::{
        build_audit_event_sentence, build_db_lineage_value, clean_parens,
        delete_persisted_chat_session, display_name_for_entity, distinct_resource_labels,
        fetch_azure_signed_in_profile_readonly, fetch_azure_support_classifications_readonly,
        fetch_azure_support_preflight_readonly, fetch_azure_support_services_readonly,
        fetch_chat_context_for_node, fetch_chat_health, fetch_chat_session_turns_from_db,
        fetch_chat_sessions_filtered, format_iso_utc_to_kst,
        human_actor_ko, human_location_ko, human_object_type_ko, human_rule_ko, human_severity_ko,
        human_state_ko, human_vertical_ko, is_change_or_freshness_prompt,
        is_clean_conversational_or_meta_prompt, is_governance_rag_prompt, is_handover_prompt,
        is_iam_identity_prompt, is_inventory_summary_prompt, is_operational_alert_prompt, is_resource_group_prompt, is_resource_state_prompt,
        is_rule_prompt, is_security_prompt, list_chat_live_reports, list_norns_shadow_rules,
        list_persisted_chat_sessions, load_persisted_chat_session, load_safe_versioned_memory,
        merge_safe_versioned_memory, query_azure_resource_graph_readonly,
        query_chat_evidence_with_form,
        query_k8s_workloads_readonly, query_multihop_ontology_graph, query_network_deep_posture,
        save_chat_live_report, save_norns_shadow_rule_draft, short_id_label, short_resource_id,
        NamedResource, submit_azure_support_ticket_if_armed, upsert_persisted_chat_session, ChatDbEvidence,
    },
    AppState, SseLeaseDropGuard,
};
use chat_autonomous_tools::*;
use chat_benchmark::*;
use chat_self_knowledge::*;
use chat_session_endpoints::*;
use chat_support_and_actions::*;
use chat_surfaces::*;
use fdai_domain_core::ag_ui_surface::{
    build_cidr_overlap_map_surface,
    build_metric_bar_chart_surface, build_topology_graph_surface,
    build_twin_conformal_chart_surface, validate_ag_ui_action,
    GraphEdgeInput, MetricBarItem,
};
use fdai_domain_core::azure_support_ticket::{
    build_azure_support_ticket_draft, match_best_problem_classification,
    match_best_support_service, parse_llm_support_draft_json, AzureSupportDraftInput,
};
use fdai_domain_core::constitutional_command_deck::{
    distill_norns_t0_rego_shadow_rule, run_causal_and_twin_analysis,
};
use fdai_domain_core::conversation_grounding::{
    apply_soft_disclosure_annotation, build_epistemic_prompt_contract_localized, detect_epistemic_request_fallback,
    humanize_grounding_violation, is_soft_disclosure_violation,
    verify_answer_claims_full, AbsenceProofReceipt, CatalogSnapshot, EpistemicMode,
    SemanticQuestionForm, VClaimInput,
};
use fdai_domain_core::higher_order_monitor::evaluate_pre_reasoning_meta;
use fdai_domain_core::k8s_workload_analyzer::{is_k8s_workload_prompt, K8sWorkloadPostureReport};
use fdai_domain_core::network_posture_analyzer::NetworkDeepPostureReport;
use fdai_domain_core::typo_normalizer::normalize_operator_prompt_typos;

mod part1_answerverificationmetrics;
#[cfg(test)]
#[allow(unused_imports)]
use part1_answerverificationmetrics::TEMPLATE;
#[allow(unused_imports)]
use part1_answerverificationmetrics::{
    aggregate_turn_telemetry_from_trajectory, api_chat_memory_get, api_chat_memory_merge,
    api_chat_reports_list, api_chat_reports_save, apply_security_headers, require_chat_action_role,
    extract_ascii_ident_tokens, list_stored_session_values, load_session_history_context,
    make_session_title, merge_upstream_usage, normalize_report_verification_status,
    drop_stale_session, persist_chat_turn, persisted_session_owner, redact_live_report_entry, redact_memory_payload,
    sanitize_memory_learning_text, secure_json_response, serialize_stored_session,
    shared_http_client, snapshot_answer_verification_metrics, try_acquire_chat_write_lease,
    validate_same_origin_write_request, AnswerVerificationMetrics, ChatMemoryStore,
    ChatTurnTimings, ChatWriteLease, ContextQuery, LentSignIn, ParsedStreamRequest, SafeAuthHeaders,
    SessionHistoryContext, SessionsQuery, SharedChatStore, StoredChatSession, StoredChatTurn,
    StreamLeaseGuard, UpstreamStreamResult, ACTIVE_CHAT_STREAMS, ACTIVE_CHAT_WRITES,
    ANSWER_VERIFICATION_METRICS, LOCAL_SESSION_HEADER, MAX_AUTH_HEADER_BYTES, MAX_CHAT_BODY_BYTES,
    MAX_CHAT_WRITE_CONCURRENCY, MAX_CONCURRENT_CHAT_STREAMS, MAX_STORED_SESSIONS,
    MAX_TURNS_PER_SESSION, MAX_UPSTREAM_SSE_BYTES, MAX_VCLAIM_ALLOWED_IDENTIFIERS, PANELS,
    PANTHEON_AGENTS, REQUEST_SEQ, SEVEN_SAFEGUARDS, SHARED_HTTP_CLIENT, VCLAIM_SLOT1_PRIMARY_CAP,
    VCLAIM_SLOT2_DOMAIN_CAP,
};
#[allow(unused_imports)]
pub(crate) use part1_answerverificationmetrics::now_utc_iso;
pub use part1_answerverificationmetrics::{panel_ids, router};
mod part2_chat_stream;
#[allow(unused_imports)]
use part2_chat_stream::{
    answer_in_one_piece, api_chat_messages, api_chat_stream, Asker, decode_percent_ascii_for_security,
    extract_safe_auth_headers, extract_safe_header, is_zero_width_obfuscation, AZURE_ONCE_HEADER,
    normalize_obfuscated_ascii, normalize_session_filter, sanitize_prompt_contract_markers,
    sanitize_request_id, NormalizedQuery,
};
mod part3_resourcefamilyspec;
#[allow(unused_imports)]
use part3_resourcefamilyspec::{
    build_epistemic_and_verification_payload,
    detect_mutation_intent, epistemic_mode_label_en,
    is_read_only_meta_question, match_families_in_span, next_request_id, parse_stream_request,
    redact_sensitive_text, redact_sensitive_tokens, redact_uri_credentials,
    relay_upstream_chat_stream, sanitize_attachment_name, sanitize_live_stream_delta,
    sanitize_session_id, sanitize_short_label, strip_control_chars, AutonomousToolBundle,
    ResourceFamilySpec, RESOURCE_FAMILIES,
};
mod part10_snapshot_staleness;
#[allow(unused_imports)]
use part10_snapshot_staleness::{
    append_stale_snapshot_banner_if_needed, append_strong_rag_evidence_if_needed,
    compute_snapshot_age_and_status, compute_snapshot_staleness_warning,
    format_freshness_age_fields, format_isolated_breakdown_suffix,
    format_ontology_overview_fallback, parse_iso_utc_to_unix_secs,
    resolve_azure_connectivity_counts, select_freshest_observation_iso,
    OntologyOverviewFallbackParts,
};
mod part4_friendly_safe_summary_fallba;
#[allow(unused_imports)]
use part4_friendly_safe_summary_fallba::{
    attach_humanized_fallback_note, build_conversational_reply,
    build_friendly_safe_summary_fallback, chat_model_connected, classify_conversational_kind,
    derive_ontology_iql, extract_done_fields, intent_label_for_topic, iql_quote_literal,
    is_ascii_english_prompt, is_runtime_placeholder_model, mark_turns_without_model_answer,
    no_model_answer_notice, no_model_answer_result, parse_upstream_sse_payload,
    record_safe_summary_fallback_metrics, relay_upstream_chat_stream_live, restart_event, MODEL_BUSY, MODEL_LIMIT, MODEL_TOO_SLOW, MODEL_UNREACHABLE,
    run_console_secondary_grounding_guard, ChatTurnBundle, ConversationalKind,
    NO_MODEL_ANSWER_REASON,
};
mod part5_executed_query_buckets;
#[cfg(test)]
#[allow(unused_imports)]
use part5_executed_query_buckets::{
    build_chat_sse_events, build_chat_sse_events_from_bundle, build_chat_trajectory,
    build_chat_turn_bundle, build_chat_turn_bundle_with_timings,
};
#[allow(unused_imports)]
use part5_executed_query_buckets::{
    build_chat_sse_events_from_bundle_with_opts, build_chat_trajectory_with_timings,
    build_chat_turn_bundle_with_timings_and_focus, build_cross_domain_href,
    build_executed_query_buckets, build_mutation_blocked_reply,
    extract_code_security_identifier_tokens, human_target_scope, incident_relevant_to_query,
    is_code_security_prompt, make_sse_event, resource_group_prompt_filters, split_stream_chunks,
    turn_verification,
};
mod ledger_census_context;
mod regular_checks;
mod saved_queries;
mod procedures;
mod procedure_trials;
mod usage;
mod after_change;
mod incident_studies;
mod turn_basis;
pub use regular_checks::spawn_regular_checks;
pub use after_change::spawn_after_changes;
pub use incident_studies::spawn_incident_studies;
mod network_answer;
mod number_review;
mod plain_words;
mod planned_evidence;
mod planned_orders;
pub(crate) use planned_orders::action_name;
mod retention_orders;
mod revision_orders;
mod rule_orders;
mod waf_orders;
mod ratings;
mod az_commands;
mod azure_ids;
mod turn_record;
mod planned_surfaces;
use planned_evidence::{
    apply_plan_intent, apply_plan_to_bundle, is_about_file, needs_plan, plan_and_read, planned_payload, post_to_operator, read_with_document, PriorTurns,
    records_without_model, PlannedEvidence,
};
use planned_surfaces::{planned_insight, planned_surfaces};
use network_answer::network_answer;
use number_review::observe_numbers;
mod question_axis;
mod question_breakdowns;
pub(crate) mod question_labels;
mod monitoring_setting_record;
mod on_call_record;
mod own_identity_record;
mod entra_rights;
mod calculation_space;
mod chat_scope;
mod screen_text;
mod partial_answer;
mod status_overview;
mod topic_plan;
use question_axis::{is_about_another_ledger, question_axis, subject_text};
use question_breakdowns::{question_evidence, question_surface};
use question_labels::resource_type_names;
mod part6_upstream_evidence_context;
#[allow(unused_imports)]
use part6_upstream_evidence_context::{
    build_upstream_evidence_context, detect_sensitive_exfiltration_intent,
    distinct_state_labels, extract_explicit_policy_id, extract_explicit_rg_filters,
    extract_explicit_sub_query, extract_prompt_region_filters, extract_rule_severity_filters,
    infer_prompt_excluded_type_hints, is_anaphoric_followup_prompt, is_english_dominant_prompt,
    is_non_azure_cloud_query, prompt_requires_live_db_lookup,
};
mod part7_grounded_citations_and_follo;
#[allow(unused_imports)]
use part7_grounded_citations_and_follo::build_grounded_citations_and_followups;
mod chat_attachment_analyzer;
mod actor_names;
mod application_log_lines;
mod azure_investigation;
pub(crate) use part3_resourcefamilyspec::redact_for_records;
mod code_of_repositories;
mod inside_machines;
mod steering;
mod answer_delivery;
mod living_reports;
mod outside_tools;
mod outside_writes;
mod outside_entries;
mod outside_calls;
pub(crate) use outside_calls::PATH as OUTSIDE_CALL_PATH;
mod investigations;
mod change_judgment;
mod asked_agents;
mod asked_resources;
mod chat_attachment_cli_summary;
mod chat_attachment_document;
mod chat_attachment_image;
mod chat_attachment_log;
mod chat_attachment_render;
mod chat_attachment_table;
mod chat_attachment_together;
pub mod chat_attachment_easm;
mod chat_attachment_m365;
#[allow(unused_imports)]
use chat_attachment_document::{kept_attachment_from_json, lost_attachment_answer};
use chat_attachment_analyzer::{
    api_chat_analyze_attachment, emit_ephemeral_attachment_sse, extract_attachment_token_from_json,
    take_attachment_analysis, MAX_CHAT_ATTACHMENT_BYTES,
};
#[allow(unused_imports)]
use chat_attachment_cli_summary::{
    api_chat_attachment_export_xlsx, api_chat_cli_summary_post_export_xlsx,
};
#[allow(unused_imports)]
use chat_attachment_easm::{
    api_chat_attachment_export_easm_html, api_chat_attachment_export_easm_pdf,
    api_chat_attachment_export_easm_xlsx,
};
mod chat_principal_quota;
#[allow(unused_imports)]
use chat_principal_quota::enforce_chat_principal_quota;
mod chat_vuln_causality_context;
mod live_monitor_briefing;
#[allow(unused_imports)]
use live_monitor_briefing::{
    build_live_monitor_summary_reply, build_telemetry_unavailable_reply,
    is_live_monitor_screen_prompt, is_unmeasured_telemetry_prompt,
    live_monitor_bucket_lookup_summary, strip_panel_header_prefix,
};
mod focus_and_intent_router;
#[allow(unused_imports)]
use focus_and_intent_router::{
    build_focused_item_grounded_reply, build_targeted_mutation_blocked_reply,
    build_typed_quantity_reply, is_billing_cost_prompt_guarded, is_quantity_or_count_prompt,
    normalize_selected_node_scope, prompt_is_console_item_or_agent_ops_ask,
    prompt_mentions_compute_server, reconcile_session_focus,
    should_route_as_focused_item_reply,
};
mod part8_db_grounded_reply;
#[cfg(test)]
#[allow(unused_imports)]
use part8_db_grounded_reply::build_db_grounded_reply;
#[allow(unused_imports)]
use part8_db_grounded_reply::build_db_grounded_reply_with_focus;
mod part9_db_pantheon_discussion;
#[allow(unused_imports)]
use part9_db_pantheon_discussion::{
    build_db_pantheon_discussion, build_domain_evidence, build_lineage_preview,
    build_offline_read_only_reply, build_pantheon_discussion, offline_source_readiness,
};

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
