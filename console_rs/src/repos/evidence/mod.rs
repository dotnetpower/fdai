// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Domain 5 (`evidence`, 6 panels) PostgreSQL repository with progressive-disclosure
//! audit stream (human-readable mode labels, single integrity summary, isolated forensic crypto).

use crate::db::{cell_i64, cell_str, clamp_limit, quote_like_contains, DbHandle};
use fdai_adapter_postgres::pg_quote_literal;
use serde_json::{json, Value};
use std::collections::HashMap;

use crate::repos::recorded_changes::recorded_change_where_sql;

mod audit_scope;
pub(crate) use audit_scope::adopt_upstream_audit_paging;
mod entry_detail;
use entry_detail::entry_detail_sql;
mod incident_changes;
mod incident_work;
mod part1_auditchainfilter;
#[allow(unused_imports)]
use part1_auditchainfilter::{
    audit_action_ko, check_head_integrity, entry_nested_str, human_actor_meta, humanize_action_ko,
    humanize_reason_ko, humanize_target_ko, json_non_empty_str, json_set_if_empty,
    short_resource_name, target_display_or_empty, target_icon_for,
};
pub(crate) use part1_auditchainfilter::fmt_ko_num;
#[allow(unused_imports)]
pub(crate) use part1_auditchainfilter::{
    classify_audit_entry, enrich_upstream_audit_payload, normalize_and_humanize_audit_item,
};
pub use part1_auditchainfilter::{
    fetch_audit_chain, fetch_audit_chain_filtered, humanize_remediation_action_ko,
    humanize_rule_id_ko, humanize_severity_ko, mode_label_ko, AuditChainFilter,
};
mod part2_short_scope_label_ko;
#[allow(unused_imports)]
use part2_short_scope_label_ko::{
    build_honest_lifecycle_summary, classify_decision_tier, classify_trace_lifecycle_stage,
    fetch_connected_scopes,
};
#[allow(unused_imports)]
pub(crate) use part2_short_scope_label_ko::{
    build_trace_from_audit_items, csv_contains_exact_token, filter_linked_hil_for_case,
    humanize_incident_text_ko, humanize_step_id_ko, humanize_trace_corr_ko,
    matches_rca_case_filter, short_scope_label_ko,
};
pub use part2_short_scope_label_ko::{fetch_evidence_summary, fetch_trace};
mod part3_browser_evidence;
pub use part3_browser_evidence::{
    fetch_browser_evidence, fetch_browser_evidence_filtered, fetch_conversations, fetch_rca,
    fetch_reports,
};
mod part4_reports_detailed;
mod code_findings;
pub(crate) use code_findings::left_out_note;
mod report_risks;
pub(crate) mod person_actions;
pub use part4_reports_detailed::fetch_reports_detailed;
pub mod acs_email_activator;
pub mod email_attachment_sender;
pub mod graph_mail;
pub mod report_schedules;
pub mod site_login_probe;

#[cfg(test)]
mod conversation_owner_tests;
#[cfg(test)]
mod rca_pg_tests;
#[cfg(test)]
mod rca_exclusion_pg_tests;
