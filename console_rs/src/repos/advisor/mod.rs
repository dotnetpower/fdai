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
use std::sync::{Arc, OnceLock, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::db::{cell_i64, cell_str, DbHandle};

mod part1_dispositionrecord;
#[allow(unused_imports)]
use part1_dispositionrecord::{
    check_disk_vm_zone_alignment, db_raw_cache, detect_cluster_key, extract_env, extract_rg,
    extract_workload, format_epoch_iso, impact_weight, overlay, parse_zones, read_overlay,
    rule_catalog, seed_defaults, write_overlay, AdvisorRuntimeOverlay, CachedDbRaw, LiveResource,
    RuleMeta, DB_CACHE_TTL, DB_RAW_CACHE, OVERLAY,
};
pub use part1_dispositionrecord::{
    days_until_iso_date, is_postponement_active, now_epoch_s, now_iso, AdvisorAlertItem,
    AdvisorAssessmentItem, AdvisorConfigState, AdvisorDigestItem, DispositionRecord,
    EvaluatedResourceInstance, EvaluatedRuleSummary, EvaluationSnapshot, FeedbackItem,
    BLAST_RADIUS_MAX_TARGETS, FORMULA_VERSION, MAX_DISPOSITIONS, MAX_FEEDBACK_ITEMS,
    MAX_OVERLAY_ITEMS, MIN_GOVERNANCE_REASON_LEN,
};
mod part2_eval_rule_on_resource;
mod part3_extended_security_rules;
pub use part2_eval_rule_on_resource::{
    apply_disposition, build_review_fix_plan, create_assessment, evaluate_live, get_config,
    list_alerts, list_assessments, list_digests, mutate_alerts, mutate_digests, pillar_meta,
    record_feedback, update_config, upsert_alert, upsert_digest,
};
#[allow(unused_imports)]
use part2_eval_rule_on_resource::{
    eval_rule_on_resource, evaluate_seven_safeguards, unmeasured_snapshot,
};
