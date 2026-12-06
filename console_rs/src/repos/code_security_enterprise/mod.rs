//! Pure-Rust Enterprise Code Security (ASPM) Repository & Deterministic Local Scanner Runner.
//!
//! Connects `fdai_domain_core::code_security_enterprise` to:
//! - Live PostgreSQL normalized tables (`migrations/0006_enterprise_code_security.sql`)
//! - Live Azure/Kubernetes `ontology_resource` workloads (Code-to-Cloud Runtime Reachability)
//! - Zero-CVE Pure-Rust local scanners (`fdai-code-analyzer` + `fdai-sca` + `fdai-rust-{sast,secrets,iac}`)
//! - Fail-closed `config/code-security-agent-providers.yaml` Remediation Pack Export Gate
//! - Audited Triage/TTL Exceptions, Fix Groups, SBOM/VEX Blast-Radius, and PR Gate Governance.
#![deny(clippy::all)]


use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use fdai_adapter_postgres::pg_quote_literal;
use fdai_domain_core::code_security_enterprise::{
    build_fix_groups_and_evaluate_export, compute_enterprise_priority, compute_scan_diff_and_coverage,
    deterministic_hex_digest, evaluate_code_to_cloud_reachability, evaluate_pr_gate_and_patch_safeguards,
    evaluate_sbom_license_policy, mask_and_classify_secret, validate_adjudication_transition,
    AdjudicationRequest, EnterpriseIssueSummary, OntologyWorkloadRef, PrGatePolicy,
    PriorityDecision, ReachabilityAssessment, ScannerLaneStatus,
};
use fdai_domain_core::code_security_hot_ontology::{
    compute_adjudication_brier_ema, compute_counterfactual_remediation_plan,
    compute_greedy_k_cut_bundles, create_security_prereg_ticket, diff_hot_attack_paths,
    discover_chained_attack_paths_with_calibration, settle_security_prereg_ticket,
    AdjudicationOutcomeSignal, HotOntologySecurityReport, OntologySecurityEdge,
    OntologySecurityNode, SecurityFindingSignal,
};
use fdai_domain_core::code_security_ontology_bridge::{
    compute_crown_jewel_dnf_risk, compute_joint_counterfactual_bundles_rung3,
    distill_unified_security_ontology_entities, evaluate_code_security_policy_gate_with_hot,
    is_attack_relevant_relation, is_non_workload_scope_type,
    plan_readonly_probes_for_uncertain_code_paths,
    run_ontology_causality_hot_ground_truth_benchmark,
};
use fdai_domain_core::higher_order_monitor::HotDomainCalibrationState;
use fdai_domain_core::code_security_rules::{
    canonical_weakness_class, detect_language, is_skippable_scan_path,
    merge_and_corroborate_findings, parse_sarif_2_1_0, scan_file_deterministic, RuleFinding,
};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use tokio::process::Command;
use tokio::sync::Semaphore;

use crate::db::{cell_i64, cell_str, DbHandle};

mod part1_invalidate_hot_ontology_cach;
pub use part1_invalidate_hot_ontology_cach::{invalidate_hot_ontology_cache, invalidate_scanner_inventory_cache, RegisterRepoRequest, TriggerScanRequest, AdjudicateIssueRequest, RemediationPackRequest, ImportSarifRequest, ScanContainerImageRequest, UpdatePolicyRequest, is_safe_identifier, is_safe_git_ref, validate_remote_url, load_approved_export_providers, detect_installed_scanners, read_osv_db_freshness, refresh_offline_osv_db, detect_installed_scanners_with_root, fetch_live_ontology_workloads, fetch_policy, register_repository, list_repositories};
#[allow(unused_imports)]
use part1_invalidate_hot_ontology_cach::{MAX_SCAN_FILES, MAX_FILE_BYTES, MAX_SBOM_COMPONENTS, MAX_SCAN_ISSUES, MAX_SARIF_IMPORT_BYTES, MAX_ANALYZER_OUTPUT_BYTES, MAX_CONCURRENT_CODE_SCANS, CODE_SCAN_SEM, OSV_REFRESH_SEM, SCANNER_INVENTORY_CACHE, HOT_ONTOLOGY_CACHE, HOT_ONTOLOGY_SINGLEFLIGHT, HOT_ONTOLOGY_CACHE_TTL_SECS, strip_yaml_inline_comment, code_scan_semaphore, osv_refresh_semaphore, short_digest_id, default_true, now_epoch_s, now_epoch_ms, sanitize_local_repo_path, parse_json_cell, dedupe_json_string_array, resolve_fdai_code_analyzer_binary, resolve_offline_osv_db_dir, detect_installed_scanners_uncached, find_binary, apply_code_reachability_priority, recompute_corroborated_priority, extract_resource_group};
mod part2_run_deterministic_scan;
pub use part2_run_deterministic_scan::{run_deterministic_scan, import_sarif_report};
#[allow(unused_imports)]
use part2_run_deterministic_scan::{promote_rescan_verified_claims, resolve_git_commit_sha, fetch_latest_run_fingerprints, run_trivy_fs_lane, run_pure_rust_deterministic_lane, run_fdai_code_analyzer_lane, sanitize_container_image_target};
mod part3_run_container_image_scan;
pub use part3_run_container_image_scan::{run_container_image_scan, record_adjudication, generate_remediation_pack, update_policy, query_sbom, enrich_and_build_enterprise_posture, cwe_coverage_catalog_json, security_framework_scorecard_json};
#[allow(unused_imports)]
use part3_run_container_image_scan::{resolve_real_issues_for_pack};
pub mod research_proof_scorecard;
mod part4_code_to_cloud_attack_paths_j;
pub use part4_code_to_cloud_attack_paths_j::{code_to_cloud_attack_paths_json, evaluate_live_code_to_cloud_attack_paths_json, evaluate_live_hot_attack_paths_json, evaluate_live_pipeline_readiness_json, evaluate_code_security_policy_gate_json, preregister_hot_security_ticket_json, auto_settle_open_hot_tickets_after_rescan, export_sbom_cyclonedx_json, export_sbom_spdx_2_3_json, compliance_summary_json, compare_container_image_reports_json, fetch_live_ontology_security_subgraph, evaluate_live_hot_ontology_security_cached, evaluate_hot_external_settlement_json, evaluate_hot_attack_path_drift_json, evaluate_live_hot_ontology_security, evaluate_counterfactual_remediation_json};
#[allow(unused_imports)]
use part4_code_to_cloud_attack_paths_j::{unix_s_to_rfc3339_utc, sanitize_spdx_token, classify_spdx_category, fetch_recent_security_finding_signals, fetch_live_adjudication_brier_outcomes};
