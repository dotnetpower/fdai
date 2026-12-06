//! Domain 5 (`evidence`, 6 panels) PostgreSQL repository with progressive-disclosure
//! audit stream (human-readable mode labels, single integrity summary, isolated forensic crypto).


use crate::db::{cell_i64, cell_str, clamp_limit, quote_like_contains, DbHandle};
use fdai_adapter_postgres::pg_quote_literal;
use serde_json::{json, Value};
use std::collections::HashMap;

mod part1_auditchainfilter;
pub use part1_auditchainfilter::{AuditChainFilter, mode_label_ko, humanize_rule_id_ko, humanize_remediation_action_ko, humanize_severity_ko, fetch_audit_chain, fetch_audit_chain_filtered};
#[allow(unused_imports)]
pub(crate) use part1_auditchainfilter::{classify_audit_entry, normalize_and_humanize_audit_item, enrich_upstream_audit_payload};
#[allow(unused_imports)]
use part1_auditchainfilter::{short_resource_name, human_actor_meta, target_icon_for, humanize_target_ko, humanize_action_ko, fmt_ko_num, humanize_reason_ko, target_display_or_empty, check_head_integrity, json_non_empty_str, json_set_if_empty, entry_nested_str};
mod part2_short_scope_label_ko;
pub use part2_short_scope_label_ko::{fetch_evidence_summary, fetch_trace};
#[allow(unused_imports)]
pub(crate) use part2_short_scope_label_ko::{short_scope_label_ko, humanize_trace_corr_ko, humanize_step_id_ko, build_trace_from_audit_items, humanize_incident_text_ko, csv_contains_exact_token, matches_rca_case_filter, filter_linked_hil_for_case};
#[allow(unused_imports)]
use part2_short_scope_label_ko::{fetch_connected_scopes, classify_trace_lifecycle_stage, classify_decision_tier, build_honest_lifecycle_summary};
mod part3_browser_evidence;
pub use part3_browser_evidence::{fetch_rca, fetch_browser_evidence, fetch_browser_evidence_filtered, fetch_conversations, fetch_reports};
mod part4_reports_detailed;
pub use part4_reports_detailed::{fetch_reports_detailed};
