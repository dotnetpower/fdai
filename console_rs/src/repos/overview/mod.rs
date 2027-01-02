// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Domain 1 (`overview`, 7 panels) PostgreSQL repository.
//!
//! Pure read-only SQL queries over canonical FDAI PostgreSQL tables with strict
//! literal quoting, LIKE escaping, allowlisted window clauses, and bounded limits.

use crate::db::{cell_i64, cell_str, clamp_limit, quote_like_contains, DbHandle};
use fdai_adapter_postgres::pg_quote_literal;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::time::{SystemTime, UNIX_EPOCH};

mod resource_state;
pub(crate) mod state_reads;
pub(crate) use part2_dashboard::resource_status_display;
pub use resource_state::{effective_resource_state_sql, is_moving_state, is_stopped_state};
pub(crate) use resource_state::{resource_state_sql, MOVING_STATES_SQL, STOPPED_STATES_SQL};
pub(crate) use resource_state::{effective_state_sql, problem_states_sql, PROBLEM_STATES_SQL};
use super::resource_kinds;
mod part1_resourcefilter;
pub use part1_resourcefilter::{
    build_resource_where_sql, resource_order_sql, classify_audit_series, classify_resource_status,
    collector_status_label_ko, extract_resource_from_idempotency_key,
    fetch_summary, infer_resource_type_from_ref, is_stateless_arm_resource_type,
    normalize_event_severity, resolve_audit_deep_link, resource_icon_for, resource_icon_of, resource_icon_of_ref, resource_kind_ko, resource_type_label_ko,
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
pub(crate) use fdai_http_runtime::hil_park_pending_predicate_sql;

/// Count of requests matching [`hil_park_pending_predicate_sql`].
pub(crate) const HIL_PARK_PENDING_COUNT_SQL: &str = concat!(
    "SELECT count(*) FROM state_kv kv WHERE ",
    hil_park_pending_predicate_sql!()
);

mod incident_facts;
mod observation_classes;
pub(crate) use observation_classes::{security_alert_sql, VULNERABLE_SQL};
use incident_facts::incident_facts;
mod scope_sql;
use scope_sql::{
    and_in_scope_sql, dashboard_bucket_step_sql, resource_bands_sql, resource_category_key, resource_category_sql,
    resource_group_counts_sql, resource_group_match_sql, resource_scope_match_sql,
    RESOURCE_GROUP_EXPR_SQL,
};
pub(crate) use scope_sql::{
    current_incident_sql, incident_scope_sql, incident_state_sql, resource_ref_scope_sql, CURRENT_INCIDENT_PREDICATE_SQL, INCIDENT_COUNTS_SQL, INCIDENT_STATE_SQL, REAL_INCIDENT_SQL,
};
mod part2_dashboard;
pub use part2_dashboard::{fetch_dashboard, fetch_resources};
mod resource_map;
pub use resource_map::{fetch_resource_map, load_resource_view, save_resource_view, RESOURCE_VIEWS};
mod part3_outcomes;
pub use part3_outcomes::{
    disambiguate_duplicate_outcome_names, fetch_llm_cost, fetch_outcomes,
    resolve_baseline_outcome_display, OutcomeRuleDisplay,
};
mod control_assurance;
pub use control_assurance::fetch_control_assurance;
mod cost_governance;
pub use cost_governance::fetch_cost_governance;
mod subscription_names;
pub(crate) use subscription_names::connected_subscriptions;
pub use subscription_names::fetch_subscription_names;
mod verticals;
pub use verticals::fetch_verticals;

#[cfg(test)]
mod cost_and_control_pg_tests;
#[cfg(test)]
mod llm_cost_pg_tests;
#[cfg(test)]
mod outcomes_pg_tests;
#[cfg(test)]
mod resources_pg_tests;
