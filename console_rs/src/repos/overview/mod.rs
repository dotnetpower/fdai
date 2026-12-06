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
pub use part1_resourcefilter::{ResourceFilter, classify_audit_series, classify_resource_status, effective_resource_state_sql, stateless_arm_collected_sql, is_stateless_arm_resource_type, normalize_event_severity, extract_resource_from_idempotency_key, infer_resource_type_from_ref, collector_status_label_ko, source_label_ko, resolve_audit_deep_link, resource_type_label_ko, resource_icon_for, build_resource_where_sql, fetch_summary};
pub(crate) use part1_resourcefilter::{
    extract_rg_from_arm_id, parse_structured_search_token, resource_freetext_clause,
    sanitize_resource_tags, MAX_SEARCH_TOKENS,
};
#[allow(unused_imports)]
use part1_resourcefilter::{cell_f64, cell_bool, ratio_opt, pct_rounded, period_interval_sql, llm_range_interval_sql, dashboard_window_interval_sql, dashboard_window_seconds, dashboard_window_default_axis, short_utc_axis_label, encode_item_param, vertical_label_ko, severity_label_ko, status_label_ko, resource_category_for, classify_rule_vertical, classify_rule_domain};
mod part2_dashboard;
pub use part2_dashboard::{fetch_dashboard, fetch_resources};
mod part3_outcomes;
pub use part3_outcomes::{fetch_outcomes, fetch_control_assurance, fetch_verticals, fetch_cost_governance, fetch_llm_cost};
