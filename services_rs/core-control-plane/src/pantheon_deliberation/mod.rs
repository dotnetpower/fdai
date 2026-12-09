//! Off-Path Autonomous Pantheon Deliberation & Structured `@Mention` Engine.
//!
//! Constitutional & operational invariants:
//! - Strictly off-path and read-only (`grants_execution_authority: false`): never mutates Azure
//!   resources, never auto-activates rules, and never treats operator silence as approval.
//! - Fixed 15-agent Pantheon allowlist (`PANTHEON_AGENTS`); zero invented agents.
//! - Structured `@mention` requests mediated by Odin with `hop_depth <= 1`, cycle/duplicate
//!   rejection, and per-session mention caps.
//! - Non-interference: single-concurrency semaphore + hot-path backpressure gate + emergency
//!   budget reserve pool (15-20% reserved strictly for urgent situational alerts).
//! - Empirical calibration: measures actual token/latency usage across all 4 cadences
//!   (morning, weekly, monthly, situational) to derive Minimum / Recommended / Maximum presets.

#![deny(clippy::all)]


use fdai_http_runtime::axum::{
    extract::{Path as AxumPath, Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse,
    },
    routing::{get, post},
    Json, Router,
};
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgConnectionConfig, PgWireClient};
use fdai_http_runtime::ring::digest::{digest, SHA256};
use fdai_http_runtime::serde::{Deserialize, Serialize};
use fdai_http_runtime::serde_json::{self, json, Value};
use fdai_http_runtime::{
    derive_prompt_cache_key, format_utc_rfc3339_now, to_canonical_sorted_json, AzureOpenAiConfig,
    ChatHistoryMessage, KeylessAzureAdapter,
};
use futures_util::stream;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::convert::Infallible;
use std::fmt::Write as _;
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc, LazyLock, Mutex as StdMutex,
};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::{broadcast, Mutex, RwLock, Semaphore};

mod part1_is_deployment_recently_faile;
#[allow(unused_imports)]
pub use part1_is_deployment_recently_faile::{ALLOWED_RESEARCH_TOOLS, min_turn_reserve_for_tier, DELIBERATION_POLICY_KV_KEY, DELIBERATION_CALIBRATION_KV_KEY, DELIBERATION_LAST_RUNS_KV_KEY, DELIBERATION_FEEDBACK_KV_KEY, DELIBERATION_HOT_CALIBRATION_KV_KEY, PANTHEON_AGENTS, MorningSchedule, WeeklySchedule, MonthlySchedule, SituationalSchedule, CadencePolicies, TopicCategoriesPolicy, MentionPolicy, BudgetPolicy, EscalationPolicy, DeliberationPolicy, BudgetCalibrationPresets, PresetTierSpec, CadenceMeasurement, BudgetCalibrationReceipt, DeliberationMentionRequest, DeliberationTurn, DeliberationArtifact, DeliberationSession, ResearchToolResult, FloorBid, DeliberationStreamEvent, InterveneDeliberationRequest, is_canonical_pantheon_agent, canonical_agent_name, validate_mention_request, evaluate_budget_gate, estimate_cost_microusd, estimate_model_cost_microusd, ModelTierRouter, apply_escalation_budget_cap, select_turn_tier, compute_calibration_presets, compute_transcript_sha256, contains_secret_pattern, contains_prompt_injection_pattern, sanitize_deliberation_text, escape_sql_like_literal, is_valid_deliberation_id, is_allowed_cadence_filter, is_allowed_category_filter, ensure_any_category_enabled, sanitize_llm_turn_output, build_transcript_hash_payload, sanitize_and_validate_policy, PantheonDeliberationState};
#[allow(unused_imports)]
use part1_is_deployment_recently_faile::{MAX_DELIBERATION_ARTIFACTS_PER_SESSION, MAX_FEEDBACK_SESSIONS, FAILED_DEPLOYMENT_TTL_SECS, FEEDBACK_ADVISORY_LOCK_KEY, INTERVENE_ADVISORY_LOCK_KEY, MAX_INTERVENTIONS_PER_SESSION, MAX_TURNS_PER_SESSION, MAX_RESEARCH_TOOL_CALLS_PER_SESSION, MAX_RESEARCH_ROWS, FAILED_DEPLOYMENT_CACHE, is_deployment_recently_failed, mark_deployment_failed, SSE_BROADCAST_CAPACITY, MAX_DELIB_SSE_SUBSCRIBERS, MAX_DELIB_SSE_EVENTS, CALIBRATION_COOLDOWN_SECS, MAX_CUSTOM_NOTE_LEN, MAX_LLM_TURN_CHARS, MAX_MENTION_DEPTH, HARD_MAX_MENTIONS_PER_SESSION, HARD_MAX_SESSION_TOKENS, HARD_MAX_MONTHLY_TOKENS, DEFAULT_COST_PER_1K_INPUT_MICROUSD, DEFAULT_COST_PER_1K_OUTPUT_MICROUSD, SAGA_AUDIT_ADVISORY_LOCK_KEY, SCHEMA_BOOTSTRAP_SQL, default_true, default_morning_hour, default_review_hour, default_monday, default_month_day, default_unanswered_wait, default_cooldown_minutes, default_max_situational_per_day, default_max_mentions, default_mention_depth, default_preset, default_session_token_cap, default_daily_token_cap, default_monthly_token_cap, default_reserve_pct, default_escalation_budget_pct, default_kst_offset, default_scope_all, DelibSseLeaseGuard};
mod part2_rundeliberationrequest;
#[allow(unused_imports)]
pub use part2_rundeliberationrequest::{RunDeliberationRequest, DeliberationFeedbackRequest, build_deliberation_routes};
#[allow(unused_imports)]
use part2_rundeliberationrequest::{ListDeliberationsQuery, handle_list_deliberations, query_repeated_unimproved_sessions, load_hot_calibration_summary, record_hot_external_settlement};
mod part3_query_deliberation_roi;
#[allow(unused_imports)]
pub use part3_query_deliberation_roi::{is_allowed_research_tool, evaluate_turn_hot_binding, run_causal_do_and_counterfactual_kernel, execute_research_tool, extract_mentioned_agent_from_text};
#[allow(unused_imports)]
use part3_query_deliberation_roi::{query_deliberation_roi, handle_deliberation_feedback, default_research_plan_for_agent, sanitize_research_arg, sanitize_xml_attr_value, deterministic_floor_bids, run_floor_bidding, handle_deliberation_intervene, handle_get_deliberation, handle_get_policy, handle_put_policy};
mod part4_run_deliberation;
#[allow(unused_imports)]
pub use part4_run_deliberation::{agent_persona_prompt, build_transcript_context, build_prompt_audit_value};
#[allow(unused_imports)]
use part4_run_deliberation::{handle_run_deliberation, handle_run_calibration, handle_deliberation_stream, SubscriptionSignals, TopicPlan, gather_subscription_signals, select_category, build_topic_plan, build_agent_owned_mention_reply, GeneratedTurnOutput, sanitize_untrusted_context_snippet, attach_prompt_audit, parse_dynamic_mention, contains_destructive_mutation_command, validated_cited_evidence, parse_proposed_artifact, generate_agent_turn, persist_deliberation_session, record_saga_audit_entry, query_token_usage_local, session_dedup_exists};
mod part5_detect_situational_trigger;
#[allow(unused_imports)]
pub use part5_detect_situational_trigger::{evaluate_deliberation_hot_guard};
#[allow(unused_imports)]
use part5_detect_situational_trigger::{detect_situational_trigger, row_to_session_summary, col_str, col_i64, short_resource_label, current_unix_ms, current_local_parts};
mod empirical_causal_tool;
pub use empirical_causal_tool::{
    EmpiricalCausalEdgeInput, run_causal_do_and_counterfactual_kernel_empirical,
};
mod continual_rl_bridge;
#[allow(unused_imports)]
pub use continual_rl_bridge::{
    map_rl_option_to_pantheon_research_tool, select_deliberation_sutton_rl_advisory,
    DeliberationSuttonRlAdvisory,
};

#[cfg(test)]
mod tests;
