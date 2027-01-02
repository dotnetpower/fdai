// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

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
#[allow(unused_imports)]
use part1_merge_local_rust_ocr_project::{
    build_available_scopes, fetch_kv_prefix_latest, fetch_retention_policies,
    merge_local_rust_ocr_projection, owner_quote_literal, parse_json_cell, short_ontology_label,
};
pub use part1_merge_local_rust_ocr_project::{
    fetch_kv_exact, fetch_kv_prefix_list, fetch_settings_environment, fetch_settings_general,
    fetch_settings_iam, fetch_settings_integrations, fetch_settings_models, fetch_settings_overlay,
    fetch_settings_runtime, fetch_settings_summary, load_local_resolved_models,
};
mod note_targets;
pub(crate) use note_targets::{add_target_state, target_words};
mod saved_notes;
pub use saved_notes::{saved_notes, SavedNotes};
mod part2_settings_diagnostics_db;
pub use part2_settings_diagnostics_db::{fetch_settings_diagnostics_db, fetch_settings_memory};

#[cfg(test)]
mod owner_literal_tests {
    use super::owner_quote_literal;

    #[test]
    fn owner_is_quoted_and_only_a_local_console_has_no_limit() {
        assert_eq!(owner_quote_literal(None), "NULL");
        assert_eq!(owner_quote_literal(Some("oid-1")), "'oid-1'");
        assert!(!owner_quote_literal(Some("x' OR 'a'='a")).contains("x' OR"));
    }
}
