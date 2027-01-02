// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Domain 2 (`operations`, 18 panels) PostgreSQL repository.
//! Bounded read-only queries against local/runtime PostgreSQL with honest `not-measured` envelopes.

use crate::db::{cell_i64, cell_str, clamp_limit, quote_like_contains, DbHandle};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

mod part1_parse_json_cell;
mod hil_queue;
pub(in crate::repos) mod live_item;
pub use live_item::{fetch_live_item, is_live_reference};
mod live_monitor;
mod requested_actions;
use requested_actions::executable_actions;
pub use requested_actions::{judged_parameters, undeclared_argument, with_replica_count};
#[cfg(test)]
mod interventions_pg_tests;
mod security_scoring;
#[allow(unused_imports)]
pub(crate) use part1_parse_json_cell::{
    collect_scope_subscriptions_from_effective, infer_azure_gpu_model,
    is_synthetic_gpu_observation, is_vm_power_state_stopped,
};
#[allow(unused_imports)]
pub(crate) use security_scoring::{
    extract_cvss_score, infer_code_ecosystem, normalize_security_priority, security_severity_rank,
};
#[allow(unused_imports)]
use part1_parse_json_cell::{
    extract_gpu_vm_sku, extract_vm_power_state, num_field, parse_json_cell, str_field,
};
pub use hil_queue::{fetch_hil_queue, needs_an_administrator, own_request, OwnRequest};
pub use part1_parse_json_cell::{
    fetch_gpu_observations, fetch_incidents, fetch_incidents_filtered,
    fetch_incidents_filtered_scoped, fetch_live_inventory, fetch_live_stream_snapshot,
    fetch_summary,
};
mod source_freshness;
pub use source_freshness::compute_dynamic_source_freshness;
mod action_runs;
pub use action_runs::fetch_processes;
pub(crate) use action_runs::lined_up_sql;
pub(crate) mod regular_jobs;
pub(crate) mod background_tasks;
pub(crate) mod investigations;
pub(crate) mod incident_studies;
pub mod job_record;
pub(crate) use background_tasks::fetch_background_tasks;
pub(crate) use background_tasks::parse_utc_iso_epoch_secs;
mod baselines;
mod readable_refs;
pub use baselines::fetch_baselines;
mod part2_derive_package_from_code_con;
pub mod easm_live_poller;
pub mod entra_log_monitor;
pub mod gpu_driver_probe;
mod finding_links;
mod vulnerability_risk;
pub use vulnerability_risk::{
    derive_live_easm_inputs_from_posture, merge_verified_monitored_domains,
    project_outside_in_easm_into_vulnerability_risk,
};
pub use part2_derive_package_from_code_con::{
    fetch_alert_quality, fetch_conversation_delivery, fetch_detection_readiness, fetch_onboarding,
    fetch_pg_direct_access_live, fetch_provision, fetch_scheduled_continuations,
    fetch_scheduler_runs, fetch_scheduler_runs_with_root, fetch_security, fetch_security_with_root,
    fetch_workflows_and_processes,
};
pub(crate) mod threat_map;
pub use threat_map::fetch_threat_map;
mod threat_coverage;
pub use threat_coverage::fetch_live_threat_coverage_matrix;
pub(crate) mod alert_desks;
mod alert_measurement;
mod deleted_resource_alerts;
pub use deleted_resource_alerts::{close_deleted_resource_alerts, fetch_deleted_resource_alerts};
mod alert_accounts;
mod alert_works;
pub(crate) use alert_works::{fetch_alert_works, open_works, OpenWorks};
mod inbox;
pub(crate) use inbox::{access_row, connection_row, after_change_rows, check_rows, inbox_of, mark_read, read_inbox, read_reading, AccessNews, Inbox, Mark, Row as InboxRow};
mod alert_mute_effect;
pub(crate) use alert_mute_effect::{fetch_alert_mute_effect, hide_alert_suggestion};
mod alert_mutes;
mod incident_exceptions;
pub(crate) use incident_exceptions::mute_excepted_incident;
mod on_call;
mod remaining_problems;
pub(crate) use remaining_problems::fetch_remaining_problems;
pub(crate) use on_call::{fetch_on_call, save_on_call};
mod other_installations;
pub(crate) use other_installations::{confirm_other_installation, end_other_installation, fetch_other_installations};
pub(crate) use alert_mutes::{end_alert_mute, fetch_alert_mutes, is_mute_id, preview_alert_mute, start_alert_mute, MuteRequest};
mod urgent_alerts;
pub use urgent_alerts::fetch_urgent_alerts;
pub(crate) use urgent_alerts::alert_controls;
mod recommended_actions;
pub use recommended_actions::fetch_recommended_actions;
mod observability_closed_loop;
pub use observability_closed_loop::{
    acknowledge_operational_alert, acknowledge_operational_alerts, reopen_acknowledged_alerts, fetch_closed_loop_live_counts, fetch_observability_closed_loop,
};
pub(crate) use observability_closed_loop::{
    incidents_by_alert, read_open_alert, record_alert_disposition,
};
#[allow(unused_imports)]
pub(crate) use part2_derive_package_from_code_con::detect_pg_query_tool_name;
mod code_issues;
pub(crate) use code_issues::{fetch_code_issue_counts, fetch_code_issue_report, fetch_code_issues, CodeIssueCounts, LeftOutCodeIssues};
#[allow(unused_imports)]
use part2_derive_package_from_code_con::{
    derive_package_from_code_context, sanitize_code_context, sort_code_issues_by_enterprise_risk,
    PG_QUERY_TOOL_SIGNATURES,
};

#[cfg(test)]
mod code_security_context_tests;

#[cfg(test)]
mod pg_direct_access_tests;
