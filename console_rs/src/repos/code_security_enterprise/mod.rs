// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust Enterprise Code Security (ASPM) Repository & Deterministic Local Scanner Runner.
//!
//! Connects `fdai_domain_core::code_security_enterprise` to:
//! - Live PostgreSQL normalized tables (`migrations/0006_enterprise_code_security.sql`)
//! - Live Azure/Kubernetes `ontology_resource` workloads (Code-to-Cloud Runtime Reachability)
//! - Zero-CVE Pure-Rust local scanners (`fdai-code-analyzer` + `fdai-sca` + `fdai-rust-{sast,secrets,iac}`)
//! - Fail-closed `config/code-security-agent-providers.yaml` Remediation Pack Export Gate
//! - Audited Triage/TTL Exceptions, Fix Groups, SBOM/VEX Blast-Radius, and PR Gate Governance.
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use fdai_adapter_postgres::pg_quote_literal;
use fdai_contracts::code_security_hot::ChainedAttackPathContract;
use fdai_domain_core::code_security_enterprise::{
    build_fix_groups_and_evaluate_export, compute_enterprise_priority,
    compute_scan_diff_and_coverage, deterministic_hex_digest, evaluate_code_to_cloud_reachability,
    evaluate_pr_gate_and_patch_safeguards, evaluate_sbom_license_policy, mask_and_classify_secret,
    validate_adjudication_transition, AdjudicationRequest, EnterpriseIssueSummary,
    OntologyWorkloadRef, PrGatePolicy, PriorityDecision, ReachabilityAssessment, ScannerLaneStatus,
};
use fdai_domain_core::code_security_hot_ontology::{
    compute_adjudication_brier_ema, compute_counterfactual_remediation_plan,
    compute_greedy_k_cut_bundles, create_security_prereg_ticket, diff_hot_attack_paths,
    discover_chained_attack_paths_with_calibration, settle_security_prereg_ticket,
    AdjudicationOutcomeSignal, HotOntologySecurityReport, OntologySecurityEdge,
    OntologySecurityNode, SecurityFindingSignal, MAX_GRAPH_NODES,
    MAX_PATHS_PER_FINDING, MAX_TOTAL_ATTACK_PATHS,
};
use fdai_domain_core::code_security_ontology_bridge::{
    compute_crown_jewel_dnf_risk, compute_joint_counterfactual_bundles_rung3,
    distill_unified_security_ontology_entities, evaluate_code_security_policy_gate_with_hot,
    attack_relevant_relation_sql, is_attack_relevant_relation, is_non_workload_scope_type,
    plan_readonly_probes_for_uncertain_code_paths,
    run_ontology_causality_hot_ground_truth_benchmark,
};
use fdai_domain_core::code_security_rules::{
    canonical_weakness_class, detect_language, is_skippable_scan_path,
    merge_and_corroborate_findings, parse_sarif_2_1_0, RuleFinding,
};
use fdai_domain_core::higher_order_monitor::HotDomainCalibrationState;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use tokio::process::Command;
use tokio::sync::Semaphore;

use crate::db::{cell_i64, cell_str, DbHandle};

mod part1_invalidate_hot_ontology_cach;
#[allow(unused_imports)]
use part1_invalidate_hot_ontology_cach::{
    apply_code_reachability_priority, code_scan_semaphore, dedupe_json_string_array,
    default_forbidden_licenses, default_true, download_osv_db,
    detect_installed_scanners_uncached, find_binary, now_epoch_ms,
    now_epoch_s, osv_refresh_semaphore, parse_json_cell, recompute_corroborated_priority,
    resolve_fdai_code_analyzer_binary, resolve_offline_osv_db_dir, sanitize_local_repo_path,
    short_digest_id, strip_yaml_inline_comment, CODE_SCAN_SEM, HOT_ONTOLOGY_CACHE,
    HOT_ONTOLOGY_CACHE_TTL_SECS, HOT_ONTOLOGY_SINGLEFLIGHT, MAX_ANALYZER_OUTPUT_BYTES,
    MAX_CONCURRENT_CODE_SCANS, MAX_SARIF_IMPORT_BYTES, MAX_SBOM_COMPONENTS,
    OSV_REFRESH_SEM, SCANNER_INVENTORY_CACHE,
};
pub(crate) use part1_invalidate_hot_ontology_cach::MAX_SCAN_ISSUES;
pub use part1_invalidate_hot_ontology_cach::{
    detect_installed_scanners, detect_installed_scanners_with_root, fetch_live_ontology_workloads,
    fetch_policy, invalidate_hot_ontology_cache, invalidate_scanner_inventory_cache,
    is_safe_git_ref, is_safe_identifier, list_repositories, load_approved_export_providers,
    read_osv_db_freshness, refresh_offline_osv_db, register_repository, validate_remote_url,
    AdjudicateIssueRequest, ImportSarifRequest, RegisterRepoRequest, RemediationPackRequest,
    ScanContainerImageRequest, TriggerScanRequest, UpdatePolicyRequest,
};
mod source_tree_scan;
use source_tree_scan::{is_hidden, is_skipped_folder, scan_source_tree, SourceLaneOutput};
mod analyzer_lane;
mod image_results;
mod earlier_decisions;
mod decisions;
pub(crate) use decisions::{add_decisions, is_settled};
mod vulnerability_list;
mod advisory_facts;
mod fixed_versions;
mod defender_software;
mod running_images;
mod running_software;
mod one_worker;
pub use one_worker::REFRESH_REQUEST_KEY;
pub(crate) mod scale_sets;
pub mod running_services;
pub use running_services::{fetch_running_services, find_running_services, packages_in_question};
pub(crate) use running_software::{keep_software_list, states as software_states, target_name};
mod image_scan;
pub use image_scan::run_container_image_scan;
mod unchecked_images;
mod list_renewal;
mod packaged_index;
pub use packaged_index::{index_folder, use_packaged_index, IndexChoice};
use packaged_index::{package_of, swap_in};
use list_renewal::note_download;
pub use list_renewal::{package_list, package_list_schedule, renew_or_ask, spawn_package_list_worker, LIST_STATUS_KEY};
use vulnerability_list::{all_lists, with_all_lists, ensure_vulnerability_list, fetch_missing_lists, UBUNTU_LIST};
use analyzer_lane::{
    drop_settled_findings, leaves_code_unchecked, limit_code, run_fdai_code_analyzer_lane,
    AnalyzerReport, SCAN_INTERRUPTED,
};
mod source_lanes;
use source_lanes::{run_source_lanes, SourceLanes};
mod part2_run_deterministic_scan;
#[allow(unused_imports)]
use part2_run_deterministic_scan::{
    fetch_latest_run_fingerprints, promote_rescan_verified_claims, resolve_git_commit_sha,
    run_pure_rust_deterministic_lane, run_trivy_fs_lane,
    sanitize_container_image_target,
};
pub use part2_run_deterministic_scan::{import_sarif_report, run_deterministic_scan};
mod tree_check;
pub use tree_check::{check_code_tree, TreeCheck};
pub(crate) use advisory_facts::advisory_ids;
mod scan_schedule;
pub use scan_schedule::spawn_code_scan_schedule_worker;
pub(crate) use scan_schedule::next_image_check_at;
use scan_schedule::{is_schedule, next_scan_at, IMAGE_SCHEDULE_ACTOR};
mod part3_run_container_image_scan;
#[allow(unused_imports)]
use part3_run_container_image_scan::{query_whole_sbom, resolve_real_issues_for_pack, RUN_SOURCE_SQL, SOURCE_CODE};
pub(crate) use part3_run_container_image_scan::{merge_latest_scan_run_issues, newest_run_issues, LEFT_OUT_SQL, SCAN_RUNS_SQL};
pub use part3_run_container_image_scan::{
    approve_accepted_risk, RISK_APPROVED_SQL,
    cwe_coverage_catalog_json, enrich_and_build_enterprise_posture, generate_remediation_pack,
    query_sbom, record_adjudication, security_framework_scorecard_json,
    update_policy,
};
#[cfg(test)]
mod second_person_tests;
mod attack_path_findings;
use attack_path_findings::{project_attack_paths_to_canonical_ontology, resolve_gone_attack_paths};
mod part4_code_to_cloud_attack_paths_j;
pub mod research_proof_scorecard;
pub use part4_code_to_cloud_attack_paths_j::{
    auto_settle_open_hot_tickets_after_rescan, code_to_cloud_attack_paths_json,
    compare_container_image_reports_json, compliance_summary_json,
    evaluate_code_security_policy_gate_json, evaluate_counterfactual_remediation_json,
    evaluate_hot_attack_path_drift_json, evaluate_hot_external_settlement_json,
    evaluate_live_code_to_cloud_attack_paths_json, evaluate_live_hot_attack_paths_json,
    evaluate_live_hot_ontology_security, evaluate_live_hot_ontology_security_cached,
    evaluate_live_pipeline_readiness_json, export_sbom_cyclonedx_json, export_sbom_spdx_2_3_json,
    fetch_live_ontology_security_subgraph, preregister_hot_security_ticket_json,
};
#[allow(unused_imports)]
use part4_code_to_cloud_attack_paths_j::{
    classify_spdx_category, fetch_live_adjudication_brier_outcomes,
    fetch_recent_security_finding_signals, read_security_finding_signals, CodeFindings, sanitize_spdx_token, unix_s_to_rfc3339_utc,
};
