//! Domain 2 (`operations`, 18 panels) PostgreSQL repository.
//! Bounded read-only queries against local/runtime PostgreSQL with honest `not-measured` envelopes.


use crate::db::{cell_i64, cell_str, clamp_limit, quote_like_contains, DbHandle};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

mod part1_parse_json_cell;
pub use part1_parse_json_cell::{fetch_summary, fetch_live_inventory, fetch_live_stream_snapshot, fetch_gpu_observations, fetch_incidents, fetch_incidents_filtered, fetch_hil_queue};
#[allow(unused_imports)]
pub(crate) use part1_parse_json_cell::{is_synthetic_gpu_observation, is_vm_power_state_stopped, infer_azure_gpu_model, normalize_security_priority, security_severity_rank, infer_code_ecosystem, extract_cvss_score};
#[allow(unused_imports)]
use part1_parse_json_cell::{parse_json_cell, str_field, num_field, extract_gpu_vm_sku, extract_vm_power_state};
mod source_freshness;
pub use source_freshness::compute_dynamic_source_freshness;
mod background_tasks;
pub use background_tasks::fetch_background_tasks;
mod baselines;
pub use baselines::fetch_baselines;
mod vulnerability_risk;
mod part2_derive_package_from_code_con;
pub use part2_derive_package_from_code_con::{fetch_security, fetch_security_with_root, fetch_alert_quality, fetch_pg_direct_access_live, fetch_detection_readiness, fetch_conversation_delivery, fetch_workflows_and_processes, fetch_scheduler_runs, fetch_scheduler_runs_with_root, fetch_scheduled_continuations, fetch_provision, fetch_onboarding};
pub(crate) mod threat_map;
pub use threat_map::fetch_threat_map;
#[allow(unused_imports)]
pub(crate) use part2_derive_package_from_code_con::{detect_pg_query_tool_name};
#[allow(unused_imports)]
use part2_derive_package_from_code_con::{derive_package_from_code_context, sanitize_code_context, sort_code_issues_by_enterprise_risk, PG_QUERY_TOOL_SIGNATURES};

#[cfg(test)]
mod code_security_context_tests;

#[cfg(test)]
mod pg_direct_access_tests;
