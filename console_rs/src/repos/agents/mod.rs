//! Domain 3 (`agents`, 6 panels) PostgreSQL repository.
//! Queries `audit_log`, `state_kv` projections (`stewardship.coverage`,
//! `capabilities`, `workflow.action-type-list`), and `workflow_definition`
//! with `pg_quote_literal` parameter escaping and honest `not-measured` fallbacks.


use crate::db::{cell_i64, cell_str, clamp_limit, DbHandle};
use fdai_adapter_postgres::pg_quote_literal;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

mod part1_now_epoch_ms;
pub use part1_now_epoch_ms::{attribute_pantheon_agent, build_agent_where_clause, EventContext, extract_resource_name, extract_entry_event_context, merge_event_context, classify_agent_status_with_recency};
#[allow(unused_imports)]
use part1_now_epoch_ms::{RECENT_ACTIVE_WINDOW_MS, WINDOW_7D_MS, now_epoch_ms, PANTHEON_NAMES, AgentAgg, first_json_str, opt_nonempty, is_sensitive_entry_key, format_compact_json_val, extract_kv_pairs, first_json_i64, extract_conversation_turns, fetch_correlation_enrichment_for, activity_label_7d, SupplementaryActivity, extract_kv_target_name, derive_console_audit_correlation, fetch_supplementary_activities};
mod part2_actor_summary;
pub use part2_actor_summary::{fetch_actor_summary, fetch_agent_detail, fetch_handover_stewardship, fetch_activity, fetch_skills, fetch_capabilities, fetch_stream_snapshot};
mod part3_deliberations;
pub use part3_deliberations::{fetch_deliberations_list, fetch_deliberation_one, fetch_deliberation_policy, save_deliberation_policy, save_deliberation_feedback, fetch_deliberation_calibration};
