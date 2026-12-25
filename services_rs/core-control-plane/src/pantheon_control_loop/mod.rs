//! Constitutional Pure-Rust Pantheon Event-Driven Control Loop.
//!
//! Enforces FDAI Constitution & Agent Pantheon invariants:
//! - Event choreography ONLY via typed pub/sub (`PantheonEventBus` + Redpanda Kafka bridge);
//!   zero direct agent-to-agent calls or shared mutable workflow state.
//! - Single-writer topic ownership enforced at runtime (`assert_can_publish`):
//!   - `Huginn`   -> `object.event`, `object.change` (ingress, normalize, dedup, correlate)
//!   - `Heimdall` -> `object.drift`, `object.anomaly` (observation & drift detection)
//!   - `Forseti`  -> `object.verdict`, `object.security-event` (T0 Policy-as-Code OPA/Rego
//!                   + T1 abstain + Risk Gate in Shadow mode; NEVER executes)
//!   - `Saga`     -> `object.audit-entry` (SOLE writer of PostgreSQL `audit_log` hash chain
//!                   + `fdai.pipeline.stages` broadcast; hard dependency)
//! - Policy-as-Code SSOT: evaluates real `policies/**/*.rego` via OPA (`opa eval`), honoring
//!   `operator-state:governance:rule-activations` overrides (never mutating `.rego` files) and
//!   honestly abstaining whenever required ARM properties are unmeasured.

#![deny(clippy::all)]


use fdai_adapter_kafka::{KafkaBrokerConfig, KafkaWireClient};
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
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tokio::sync::{broadcast, mpsc, RwLock};

mod part1_pantheonagent;
#[allow(unused_imports)]
pub use part1_pantheonagent::{TOPIC_OBJECT_EVENT, TOPIC_OBJECT_CHANGE, TOPIC_OBJECT_DRIFT, TOPIC_OBJECT_VERDICT, TOPIC_OBJECT_AUDIT, RULE_ACTIVATIONS_KV_KEY, PANTHEON_EVALUATOR_IDENTITY, PantheonAgent, assert_can_publish, RelayChangeNotification, PantheonEnvelope, PantheonEventBus, PantheonLoopConfig, PantheonControlLoopSnapshot, PantheonControlLoopState, build_pantheon_control_loop_routes};
#[allow(unused_imports)]
use part1_pantheonagent::{SAGA_AUDIT_ADVISORY_LOCK_KEY, DEFAULT_SCAN_INTERVAL_SECS, MIN_SCAN_INTERVAL_SECS, MAX_SCAN_INTERVAL_SECS, MAX_STATE_KV_FINDINGS, resolve_opa_binary, handle_pantheon_status, handle_pantheon_run, RuleMeta, ProjectedRegoInput, VerdictEvent, ForsetiEvalReport, policy_ref_to_package_key, required_observed_prop_for_rule, project_resource_for_rego, run_opa_batch_eval, RawRegoRuleRow, CachedRegoCatalog, REGO_RULE_CATALOG_CACHE, REGO_RULE_CATALOG_REFRESH_LOCK, parse_rego_rules_from_rules_json, load_rego_rules_cached};
mod part2_forseti_evaluate_with_opa;
pub(crate) use part2_forseti_evaluate_with_opa::{append_chained_audit_entry, new_audit_event_id};
mod role_assignment_evidence;
use role_assignment_evidence::{RoleAssignmentEvidence, RoleSubject};
#[allow(unused_imports)]
pub use part2_forseti_evaluate_with_opa::{evaluate_forseti_verdict_hot};
#[allow(unused_imports)]
use part2_forseti_evaluate_with_opa::{forseti_evaluate_with_opa, saga_append_audit_entry, upsert_state_kv, normalize_severity, severity_rank, sha256_hex, deterministic_uuid_v4, current_unix_secs};
pub mod canonical_incident_projection;
mod canonical_incident_cursor;
pub mod outbox_bridge;
pub mod pantheon_roster_workers;

#[cfg(test)]
mod audit_pg_tests;
#[cfg(test)]
mod policy_proof_tests;
#[cfg(test)]
mod tests;
