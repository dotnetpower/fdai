//! Domain 7 (`labs`, 6 panels) PostgreSQL repository.
//! Read-only queries against live operational transition, ontology, LLM invocation,
//! baseline evaluation, decision-evidence admission, and conversation assurance tables.


use crate::db::{cell_i64, cell_str, DbHandle};
use serde_json::{json, Value};

mod part1_cell_f64;
pub use part1_cell_f64::{fetch_labs_summary, fetch_aks_commerce, fetch_assurance_twin, TwinBlastNode, TwinTargetBlastRadius};
#[allow(unused_imports)]
use part1_cell_f64::{cell_f64, short_subject_name, short_digest, format_pct, humanize_state_ko, humanize_state_type_ko, humanize_mechanism_ko, humanize_capability_ko, humanize_remediation_ko, humanize_finding_status_ko, humanize_scope_ko, humanize_resource_type_ko, humanize_severity_ko, humanize_signal_ko, humanize_rule_ko};
mod part2_twin_target_blast_radius;
pub use part2_twin_target_blast_radius::{fetch_twin_target_blast_radius, fetch_forecast_learning, fetch_conversation_assurance, fetch_context_comparisons};
