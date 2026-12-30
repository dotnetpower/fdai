// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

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
#[allow(unused_imports)]
use part1_now_epoch_ms::{
    activity_label_7d, derive_console_audit_correlation, extract_conversation_turns,
    extract_kv_pairs, extract_kv_target_name, fetch_correlation_enrichment_for,
    console_audit_mode, fetch_supplementary_activities, fetch_supplementary_activities_in,
    first_json_i64, first_json_str, format_compact_json_val,
    is_sensitive_entry_key, now_epoch_ms, opt_nonempty, AgentAgg, SupplementaryActivity,
    PANTHEON_NAMES, RECENT_ACTIVE_WINDOW_MS, SUPP_ANALYZER_ROWS, SUPP_CONSOLE_AUDIT_ROWS,
    SUPP_FINDING_ROWS, SUPP_JOURNAL_ROWS, SUPP_ONTOLOGY_ROWS, WINDOW_7D_MS,
};
pub use part1_now_epoch_ms::{
    attribute_pantheon_agent, build_agent_where_clause, classify_agent_status_with_recency,
    extract_entry_event_context, extract_resource_name, merge_event_context,
    status_with_handled_events, status_with_live_state, EventContext,
};
mod supplementary_totals;
use supplementary_totals::fetch_supplementary_groups;
mod part2_actor_summary;
pub use part2_actor_summary::{
    apply_handover_steward_overrides, fetch_activity, fetch_actor_summary, fetch_agent_detail,
    fetch_capabilities, fetch_handover_stewardship, fetch_skills, fetch_stream_snapshot,
    upsert_handover_steward_assignment, ActivityScope, ACTIVITY_MAX_ROWS,
};
mod part3_deliberations;
pub use part3_deliberations::{
    fetch_deliberation_calibration, fetch_deliberation_one, fetch_deliberation_policy,
    fetch_deliberations_list, save_deliberation_feedback, save_deliberation_policy,
};
