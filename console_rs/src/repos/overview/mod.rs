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
    build_resource_where_sql, classify_audit_series, classify_resource_status,
    collector_status_label_ko, effective_resource_state_sql, extract_resource_from_idempotency_key,
    fetch_summary, infer_resource_type_from_ref, is_stateless_arm_resource_type,
    normalize_event_severity, resolve_audit_deep_link, resource_icon_for, resource_type_label_ko,
    source_label_ko, stateless_arm_collected_sql, ResourceFilter,
};
#[allow(unused_imports)]
use part1_resourcefilter::{
    cell_bool, cell_f64, classify_rule_domain, classify_rule_domain_with_meta,
    classify_rule_vertical, dashboard_window_default_axis, dashboard_window_interval_sql,
    dashboard_window_seconds, encode_item_param, llm_range_interval_sql, pct_rounded,
    period_interval_sql, ratio_opt, resource_category_for, severity_label_ko, short_utc_axis_label,
    status_label_ko, vertical_label_ko,
};
pub(crate) use part1_resourcefilter::{
    extract_rg_from_arm_id, parse_structured_search_token, resource_freetext_clause,
    sanitize_resource_tags, subscription_scope_hash, MAX_SEARCH_TOKENS,
};
mod part2_dashboard;
pub use part2_dashboard::{fetch_dashboard, fetch_resources};
mod part3_outcomes;
pub use part3_outcomes::{
    disambiguate_duplicate_outcome_names, fetch_control_assurance, fetch_cost_governance,
    fetch_llm_cost, fetch_outcomes, fetch_verticals, resolve_baseline_outcome_display,
    OutcomeRuleDisplay,
};
