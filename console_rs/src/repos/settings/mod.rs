//! Domain 6 (`settings`, 8 panels + SettingsOverlay) PostgreSQL repository.
//!
//! Queries real tables (`state_kv`, `operational_retention_policy`, `mcp_catalog_state`,
//! `licensing_entitlement_state`, `llm_invocation`, `audit_log`, `user_preference`,
//! `operator_memory`, `user_memory_fact`, `briefing_subscription`, `process_runtime`,
//! `memory_compaction_candidate`, `mcp_server`, `channel_identity_link`,
//! `channel_pairing_request`) in read-only transactions without exposing secrets or DSNs.


use crate::db::{cell_i64, cell_str, DbHandle};
use fdai_adapter_postgres::pg_quote_literal;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

mod part1_merge_local_rust_ocr_project;
pub use part1_merge_local_rust_ocr_project::{fetch_kv_exact, fetch_settings_summary, fetch_settings_overlay, fetch_settings_general, fetch_settings_environment, load_local_resolved_models, fetch_settings_models, fetch_settings_runtime, fetch_settings_iam, fetch_settings_integrations};
#[allow(unused_imports)]
use part1_merge_local_rust_ocr_project::{merge_local_rust_ocr_projection, parse_json_cell, cell_bool, fetch_kv_prefix_latest, fetch_kv_prefix_list, fetch_retention_policies, build_available_scopes, is_opaque_scope_hash, humanize_scope_segment, short_ontology_label};
mod part2_settings_diagnostics_db;
pub use part2_settings_diagnostics_db::{fetch_settings_diagnostics_db, fetch_settings_memory};
