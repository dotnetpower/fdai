//! Domain 1 (`overview`, 7 panels) PostgreSQL repository.
//!
//! Pure read-only SQL queries over canonical FDAI PostgreSQL tables with strict
//! literal quoting, LIKE escaping, allowlisted window clauses, and bounded limits.

use crate::db::{cell_i64, cell_str, clamp_limit, quote_like_contains, DbHandle};
use fdai_adapter_postgres::pg_quote_literal;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::time::{SystemTime, UNIX_EPOCH};

mod part1_resourcefilter;
pub use part1_resourcefilter::{
    build_resource_where_sql, resource_order_sql, classify_audit_series, classify_resource_status,
    collector_status_label_ko, effective_resource_state_sql, extract_resource_from_idempotency_key,
    fetch_summary, infer_resource_type_from_ref, is_stateless_arm_resource_type,
    normalize_event_severity, resolve_audit_deep_link, resource_icon_for, resource_type_label_ko,
    source_label_ko, stateless_arm_collected_sql, ResourceFilter,
};
#[allow(unused_imports)]
use part1_resourcefilter::{
    cell_bool, cell_f64, classify_rule_domain, classify_rule_domain_with_meta,
    classify_rule_vertical, dashboard_window_default_axis, dashboard_window_interval_sql,
    dashboard_window_seconds, decided_pass_pct, encode_item_param, llm_range_interval_sql,
    pct_rounded, period_interval_sql, ratio_opt, severity_label_ko, short_utc_axis_label,
    status_label_ko, vertical_label_ko,
};
pub(crate) use part1_resourcefilter::{
    extract_rg_from_arm_id, is_unattributed_subscription_key, structured_search_clause,
    resource_freetext_clause, sanitize_resource_tags, stored_resource_id, subscription_scope_hash, MAX_SEARCH_TOKENS,
};
/// Predicate for a human-approval request (`state_kv kv`, key `hil_park:*`) that a person can still
/// decide: its status is not terminal, its approval window has not passed, and no Console decision
/// is recorded. Every pending count and list MUST use it, so an expired request is never shown as
/// waiting on one screen and as closed on another.
macro_rules! hil_park_pending_predicate_sql {
    () => {
        "kv.key LIKE 'hil_park:%' \
         AND COALESCE(lower(kv.value->>'status'), 'pending') NOT IN ('approved', 'approve', 'approved_ready_to_execute', 'rejected', 'reject', 'expired', 'resolved', 'completed', 'cancelled', 'closed') \
         AND CASE \
           WHEN COALESCE(kv.value->'approval_context'->>'expires_at', '') ~ '^[0-9]{4}-[0-9]{2}-[0-9]{2}T' \
           THEN (kv.value->'approval_context'->>'expires_at')::timestamptz > NOW() \
           ELSE TRUE \
         END \
         AND NOT EXISTS ( \
           SELECT 1 FROM state_kv dec \
           WHERE dec.key = 'console_v1:operations:hil_decision:' || COALESCE(NULLIF(kv.value->>'approval_id', ''), substring(kv.key from 10)) \
         )"
    };
}
pub(crate) use hil_park_pending_predicate_sql;

/// Count of requests matching [`hil_park_pending_predicate_sql`].
pub(crate) const HIL_PARK_PENDING_COUNT_SQL: &str = concat!(
    "SELECT count(*) FROM state_kv kv WHERE ",
    hil_park_pending_predicate_sql!()
);

mod incident_facts;
mod observation_classes;
use incident_facts::incident_facts;
mod scope_sql;
use scope_sql::{
    dashboard_bucket_step_sql, resource_category_key, resource_category_sql,
    resource_group_counts_sql, resource_group_match_sql, resource_scope_match_sql,
    RESOURCE_GROUP_EXPR_SQL,
};
pub(crate) use scope_sql::{
    current_incident_sql, incident_state_sql, CURRENT_INCIDENT_PREDICATE_SQL, INCIDENT_COUNTS_SQL, INCIDENT_STATE_SQL,
};
mod part2_dashboard;
pub use part2_dashboard::{fetch_dashboard, fetch_resources};
mod part3_outcomes;
pub use part3_outcomes::{
    disambiguate_duplicate_outcome_names, fetch_control_assurance, fetch_cost_governance,
    fetch_llm_cost, fetch_outcomes, fetch_verticals, resolve_baseline_outcome_display,
    OutcomeRuleDisplay,
};
