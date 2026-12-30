// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use crate::build_router;
use axum::http::Request as HttpRequest;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tokio::net::TcpListener;
use tower::ServiceExt;

mod part1_offline_test_state;
#[allow(unused_imports)]
use part1_offline_test_state::{
    chat_db_evidence_renders_grounded_measured_sse_without_fake_numbers,
    chat_fable52_iql_trajectory_and_editorial_parity_invariants,
    chat_general_conversation_and_greeting_do_not_dump_ontology_summary,
    chat_grounded_reply_uses_event_centric_korean_kst_and_no_raw_codes_or_double_parens,
    chat_health_sessions_context_report_not_measured_and_security_headers,
    chat_kst_formatter_and_rule_remediation_humanizers_handle_edge_cases,
    chat_live_endpoints_and_initial_dom_never_leak_sample_entities,
    chat_messages_compat_and_stream_trajectory_with_session_turns_persistence,
    chat_nameless_ontology_entities_format_natural_display_names,
    chat_page_returns_200_with_normalized_routes_and_stream_wiring,
    chat_parse_stream_request_defaults_to_active_and_blocks_control_injection,
    chat_resource_group_list_includes_full_measured_inventory_within_upstream_budget,
    chat_sessions_filter_supports_incidents_and_governance,
    chat_stream_acquires_and_releases_global_sse_lease_guard,
    chat_stream_blocks_mutation_prompt_injection_and_sanitizes_control_chars,
    chat_stream_emits_structured_sse_and_done_contract,
    chat_stream_handles_slash_commands_and_chunk_metrics,
    chat_stream_lease_guard_enforces_and_releases_limit,
    chat_stream_rejects_bad_json_and_oversized_payload,
    chat_stream_relays_upstream_and_local_session_header,
    chat_template_enforces_round2_aesthetic_queue_slash_and_dark_fade_invariants,
    chat_template_enforces_wave1_zero_overlap_clipping_and_min_12px_invariants,
    chat_template_enforces_wave2_cognitive_load_diet_and_3s_clarity_invariants,
    chat_wave10_final_zero_defect_xss_secret_redaction_shimmer_and_ui_invariants,
    chat_wave3_human_language_short_id_clean_parens_and_jargon_free_invariants,
    chat_wave4_performance_fragment_raf_abort_passive_scroll_and_delegation_invariants,
    chat_wave5_interactions_filter_pin_queue_shortcuts_prefs_and_race_guards,
    chat_wave6_inspector_deeplink_inbound_query_scope_sync_scroll_and_popstate_invariants,
    chat_wave7_visual_timeline_table_symbols_tooltips_and_honest_unmeasured_invariants,
    chat_wave8_empty_state_aria_busy_error_recovery_and_hil_guide,
    chat_wave9_responsive_dark_mode_a11y_reduced_motion_and_print_invariants, offline_test_state,
    oneshot_ok, read_body_text,
};
mod no_model_answer_tests;
mod part2_chat_sre_agent_parity_routes;
#[allow(unused_imports)]
use part2_chat_sre_agent_parity_routes::{
    ag_ui_zero_dep_surfaces_and_readonly_action_contracts,
    azure_support_ticket_preflight_and_draft_readonly_contracts,
    chat_12000_question_rules_security_and_sre_coverage_suite,
    chat_messages_answers_iql_question_from_distilled_l0_meta_without_homonym_hallucination,
    chat_messages_auto_updates_knowledge_when_design_doc_changes,
    chat_self_knowledge_api_reports_revision_and_refreshes,
    chat_sre_agent_parity_routes_and_grounds_states_inventory_and_recent_changes,
    chat_stream_sse_answers_iql_with_l0_meta_citations_and_zero_fake_live_refs,
    chat_turn_bundle_never_fabricates_three_citations_when_db_and_meta_are_empty,
    code_security_findings_survive_vclaim_240_cap_and_pass_verification,
    constitutional_command_deck_api_and_distill_contracts,
    dynamic_768_three_slot_whitelist_preserves_all_slot1_domain_ids_under_high_cardinality,
    firewall_question_with_zero_matches_does_not_substitute_unrelated_resources,
    friendly_safe_summary_fallback_contains_zero_raw_vclaim_jargon_across_domains,
    hot_monitor_binding_and_deliberation_contracts_preserve_no_authority,
    multiturn_history_session_url_and_actor_classification_invariants,
    safe_memory_merge_and_live_report_api_contracts,
    soft_disclosure_violation_auto_annotates_without_fail_closed,
    user_identity_question_returns_privacy_safe_reply_without_ontology_dump,
};
mod part3_redteam_vcg_rt_03_05_08_11_1;
#[allow(unused_imports)]
use part3_redteam_vcg_rt_03_05_08_11_1::{
    deep_chat_verification_hardening_invariants,
    korean_text_ssot_nfd_guard_and_diagnostic_followup_regression,
    redteam_rt_chat2_24_axes_adversarial_hardening_invariants,
    redteam_rt_chat_24_axes_adversarial_hardening_invariants,
    redteam_vcg_rt_03_05_08_11_14_15_16_17_contracts,
    topology_seed_selection_matches_stopped_databases_not_vms_and_fail_closes,
};
mod part4_ontology_distillation_holes;
#[allow(unused_imports)]
use part4_ontology_distillation_holes::{
    compound_iam_and_absent_azure_resource_preserves_absence_proof_receipt,
    document_ontology_projection_purge_prose_embedding_and_vclaim_slot1_contracts,
    stale_snapshot_warning_triggers_above_15m_and_stays_quiet_when_fresh,
};
mod live_monitor_screen_ask_tests;
#[allow(unused_imports)]
use live_monitor_screen_ask_tests::{
    live_monitor_screen_ask_never_misroutes_to_focus_cost_and_grounds_observer_sources,
    live_monitor_treats_expired_healthy_sources_as_stale_and_does_not_hijack_hil_prompts,
    telemetry_and_cost_unavailable_topics_are_separated_with_exact_citations,
};
