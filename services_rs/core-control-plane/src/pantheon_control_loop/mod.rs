// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Forseti's policy check: evaluates `policies/**/*.rego` against the inventory with OPA.
//!
//! The check stores findings and remembers each change for Forseti in the same transaction. The
//! agents exchange events in [`crate::agent_runtime`]. Rule activation overrides apply without a
//! change to a `.rego` file, and a check without its required property abstains.

#![deny(clippy::all)]


use crate::agent_runtime::{AgentRuntime, SignalSink};
use fdai_agents::spec::topic;
use fdai_agents::{AgentEvent, AgentName, NewEvent};
use fdai_http_runtime::axum::{
    extract::State,
    http::StatusCode,
    routing::{get, post},
    Router,
};
use fdai_http_runtime::format_utc_rfc3339_now;
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde::{Deserialize, Serialize};
use fdai_http_runtime::serde_json::{self, json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tokio::sync::RwLock;

mod part1_pantheonagent;
#[allow(unused_imports)]
pub use part1_pantheonagent::{RULE_ACTIVATIONS_KV_KEY, PANTHEON_EVALUATOR_IDENTITY, PantheonEnvelope, PantheonLoopConfig, PantheonControlLoopSnapshot, PantheonControlLoopState, build_pantheon_control_loop_routes};
#[allow(unused_imports)]
use part1_pantheonagent::{SAGA_AUDIT_ADVISORY_LOCK_KEY, DEFAULT_SCAN_INTERVAL_SECS, MIN_SCAN_INTERVAL_SECS, MAX_SCAN_INTERVAL_SECS, MAX_STATE_KV_FINDINGS, resolve_opa_binary, handle_pantheon_status, handle_pantheon_run, RuleMeta, ProjectedRegoInput, ForsetiEvalReport, policy_ref_to_package_key, required_observed_prop_for_rule, project_resource_for_rego, rules_apply, run_opa_batch_eval, RawRegoRuleRow, CachedRegoCatalog, REGO_RULE_CATALOG_CACHE, REGO_RULE_CATALOG_REFRESH_LOCK, parse_rego_rules_from_rules_json, load_rego_rules_cached};
mod part2_forseti_evaluate_with_opa;
pub(crate) use part2_forseti_evaluate_with_opa::{append_chained_audit_entry, new_audit_event_id, RULE_DOES_NOT_APPLY, RULE_TURNED_OFF};
mod public_address_evidence;
use public_address_evidence::PublicAddressEvidence;
mod role_assignment_evidence;
use role_assignment_evidence::{RoleAssignmentEvidence, RoleSubject};
#[allow(unused_imports)]
pub use part2_forseti_evaluate_with_opa::{evaluate_forseti_verdict_hot};
#[allow(unused_imports)]
use part2_forseti_evaluate_with_opa::{forseti_evaluate_with_opa, upsert_state_kv, normalize_severity, severity_rank, sha256_hex, deterministic_uuid_v4};
pub mod canonical_incident_projection;
pub mod incident_promotion;
mod incident_recovery;
mod power_requests;
mod rule_recheck;

#[cfg(test)]
mod incident_pg_tests;
#[cfg(test)]
mod audit_pg_tests;
#[cfg(test)]
mod policy_proof_tests;
#[cfg(test)]
mod tests;
