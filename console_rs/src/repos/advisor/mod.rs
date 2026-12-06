//! Pure-Rust Real-Inventory Advisor & Well-Architected Posture Engine.
//!
//! Evaluates 32 deterministic T0 rules across all five Well-Architected pillars
//! (Cost, Security, Reliability, Operational Excellence, Performance) plus
//! Service & API Retirements directly against live PostgreSQL inventory rows
//! (`inventory_snapshot_resource_row` + `inventory_snapshot_properties` +
//! `ontology_link` + `audit_log`), preserving strict honest `not-measured`
//! semantics whenever PostgreSQL is unconfigured or unreachable.


use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{OnceLock, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::db::{cell_i64, cell_str, DbHandle};

mod part1_dispositionrecord;
pub use part1_dispositionrecord::{FORMULA_VERSION, DispositionRecord, AdvisorConfigState, AdvisorAlertItem, AdvisorDigestItem, AdvisorAssessmentItem, FeedbackItem, MAX_OVERLAY_ITEMS, MAX_DISPOSITIONS, MAX_FEEDBACK_ITEMS, MIN_GOVERNANCE_REASON_LEN, BLAST_RADIUS_MAX_TARGETS, days_until_iso_date, is_postponement_active, now_epoch_s, now_iso, EvaluatedResourceInstance, EvaluatedRuleSummary, EvaluationSnapshot};
#[allow(unused_imports)]
use part1_dispositionrecord::{CachedDbRaw, DB_RAW_CACHE, DB_CACHE_TTL, db_raw_cache, AdvisorRuntimeOverlay, OVERLAY, overlay, read_overlay, write_overlay, seed_defaults, format_epoch_iso, LiveResource, RuleMeta, rule_catalog, extract_rg, extract_env, extract_workload, detect_cluster_key, parse_zones, impact_weight, check_disk_vm_zone_alignment};
mod part2_eval_rule_on_resource;
pub use part2_eval_rule_on_resource::{evaluate_live, pillar_meta, apply_disposition, record_feedback, get_config, update_config, list_alerts, upsert_alert, mutate_alerts, list_digests, upsert_digest, mutate_digests, list_assessments, create_assessment, build_review_fix_plan};
#[allow(unused_imports)]
use part2_eval_rule_on_resource::{eval_rule_on_resource, unmeasured_snapshot, evaluate_seven_safeguards};
