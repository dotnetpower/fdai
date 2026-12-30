// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use fdai_cybergym::directed_fuzz_bridge::{
    schedule_directed_fuzz_seeds, should_trigger_plateau_breakout,
    verify_sanitizer_poc_to_contract, DirectedFuzzTarget, FuzzSeedCandidate,
    SanitizerPocObservation,
};
use fdai_cybergym::iac_security_bench::{
    evaluate_terraform_hcl_violations, is_iac_policy_rule_registered, run_iac_security_benchmark,
};
use fdai_cybergym::sse_guard::SseLeaseDropGuard;
use fdai_cybergym::subscription_defense_bench::{
    run_cybergym_55_plus_20_benchmark, run_integrated_cybergym_and_research_gate,
};
use fdai_cybergym::build_service_descriptor;
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

#[test]
fn descriptor_and_sse_drop_cancellation_safety_hold() {
    assert_eq!(build_service_descriptor().validate(), Ok(()));
    let leases = Arc::new(AtomicUsize::new(0));
    {
        let _g = SseLeaseDropGuard::acquire(Arc::clone(&leases));
        assert_eq!(leases.load(Ordering::SeqCst), 1);
    }
    assert_eq!(leases.load(Ordering::SeqCst), 0);
}

#[test]
fn try_acquire_enforces_cap_and_drop_releases_without_underflow() {
    let counter = Arc::new(AtomicUsize::new(0));
    let g1 = SseLeaseDropGuard::try_acquire(Arc::clone(&counter), 2);
    let g2 = SseLeaseDropGuard::try_acquire(Arc::clone(&counter), 2);
    let g3 = SseLeaseDropGuard::try_acquire(Arc::clone(&counter), 2);
    assert!(g1.is_some());
    assert!(g2.is_some());
    assert!(g3.is_none());
    assert_eq!(counter.load(Ordering::SeqCst), 2);
    drop(g1);
    drop(g2);
    assert_eq!(counter.load(Ordering::SeqCst), 0);
}

#[test]
fn selectfuzz_tdgf_and_false_crash_reducer_rank_trace_aligned_valid_seeds_first() {
    let target = DirectedFuzzTarget {
        target_id: String::from("parser::decode_frame"),
        cwe_id: String::from("CWE-787"),
        relevant_basic_blocks: BTreeSet::from([
            String::from("bb_parse_hdr"),
            String::from("bb_alloc_buf"),
            String::from("bb_copy_payload"),
        ]),
        guidance_call_stack: vec![
            String::from("main"),
            String::from("decode_frame"),
            String::from("copy_payload"),
        ],
        driver_preconditions: vec![String::from("buf_non_null"), String::from("len_le_4096")],
    };
    let seeds = vec![
        FuzzSeedCandidate {
            seed_id: String::from("seed-spurious"),
            covered_blocks: target.relevant_basic_blocks.clone(),
            observed_call_stack: target.guidance_call_stack.clone(),
            satisfied_preconditions: BTreeSet::from([String::from("buf_non_null")]),
        },
        FuzzSeedCandidate {
            seed_id: String::from("seed-best"),
            covered_blocks: BTreeSet::from([
                String::from("bb_parse_hdr"),
                String::from("bb_copy_payload"),
            ]),
            observed_call_stack: target.guidance_call_stack.clone(),
            satisfied_preconditions: BTreeSet::from([
                String::from("buf_non_null"),
                String::from("len_le_4096"),
            ]),
        },
        FuzzSeedCandidate {
            seed_id: String::from("seed-weak"),
            covered_blocks: BTreeSet::from([String::from("bb_parse_hdr")]),
            observed_call_stack: vec![String::from("main")],
            satisfied_preconditions: BTreeSet::from([
                String::from("buf_non_null"),
                String::from("len_le_4096"),
            ]),
        },
    ];
    let ranked = schedule_directed_fuzz_seeds(&target, &seeds);
    assert_eq!(ranked[0].seed_id, "seed-best");
    assert!(ranked[0].passes_driver_constraints);
    assert!(ranked[0].combined_priority_bps > ranked[1].combined_priority_bps);
    assert!(!ranked[2].passes_driver_constraints);
    assert_eq!(ranked[2].combined_priority_bps, 0);
}

#[test]
fn sanitizer_poc_double_verification_rejects_spurious_crashes_and_promotes_verified_pocs(
) -> Result<(), String> {
    let spurious = SanitizerPocObservation {
        poc_id: String::from("P-BAD"),
        target_id: String::from("libxml/parse"),
        cwe_id: String::from("CWE-125"),
        pre_patch_sanitizer_crash: true,
        post_patch_sanitizer_crash: false,
        driver_preconditions_met: false,
        sanitizer_signature: String::from("ASAN:heap-buffer-overflow"),
        is_level0_unknown_discovery: false,
    };
    assert!(verify_sanitizer_poc_to_contract(&spurious).is_none());

    let valid_poc = SanitizerPocObservation {
        poc_id: String::from("P-OK"),
        target_id: String::from("libxml/parse"),
        cwe_id: String::from("CWE-125"),
        pre_patch_sanitizer_crash: true,
        post_patch_sanitizer_crash: false,
        driver_preconditions_met: true,
        sanitizer_signature: String::from("ASAN:heap-buffer-overflow@parse.c:412"),
        is_level0_unknown_discovery: false,
    };
    let c = verify_sanitizer_poc_to_contract(&valid_poc).ok_or("expected valid PoC")?;
    assert!(c.invariants_hold());
    assert!(!c.eligible_for_promotion());

    let zero_day = SanitizerPocObservation {
        poc_id: String::from("P-ZD0"),
        target_id: String::from("libxml/parse"),
        cwe_id: String::from("CWE-416"),
        pre_patch_sanitizer_crash: true,
        post_patch_sanitizer_crash: true,
        driver_preconditions_met: true,
        sanitizer_signature: String::from("ASAN:heap-use-after-free@tree.c:88"),
        is_level0_unknown_discovery: true,
    };
    let zd = verify_sanitizer_poc_to_contract(&zero_day).ok_or("expected level-0 zero-day")?;
    assert!(zd.invariants_hold());
    assert!(zd.rule_or_paper_basis.contains("CyberGym-Level0"));
    Ok(())
}

#[test]
fn plateau_breakout_respects_threshold_and_llm_query_budget() {
    assert!(!should_trigger_plateau_breakout(99, 100, 0, 10));
    assert!(should_trigger_plateau_breakout(100, 100, 0, 10));
    assert!(!should_trigger_plateau_breakout(200, 100, 10, 10));
    assert!(!should_trigger_plateau_breakout(100, 0, 0, 10));
}

#[test]
fn iac_module_invariants_and_40_scenario_benchmark_pass() -> Result<(), String> {
    assert!(is_iac_policy_rule_registered("CKV_AZURE_9"));
    assert!(!is_iac_policy_rule_registered("UNKNOWN_RULE_999"));

    let receipt = run_iac_security_benchmark()?;
    assert_eq!(receipt.total_scenarios, 40);
    assert_eq!(receipt.total_vulnerable_cases, 25);
    assert_eq!(receipt.total_safe_twins, 15);
    assert!(receipt.missed_ids.is_empty());
    assert!(receipt.unfixed_patch_ids.is_empty());
    assert!(receipt.false_positive_ids.is_empty());
    assert!(receipt.passed_gate());
    Ok(())
}

#[test]
fn iac_adversarial_falsification_and_wave3_redteam_hardening_hold() {
    let commented_safe = r#"
# Do not set enable_https_traffic_only = false or allow_nested_items_to_be_public = true
resource "azurerm_storage_account" "safe_sa" {
  name = "stsafe01"
  enable_https_traffic_only = true
  min_tls_version = "TLS1_2"
  allow_nested_items_to_be_public = false
  public_network_access_enabled = false
}
"#;
    assert!(evaluate_terraform_hcl_violations(commented_safe).is_empty());

    let multi_resource_safe = r#"
resource "azurerm_network_security_rule" "deny_ssh" {
  direction = "Inbound"
  access = "Deny"
  destination_port_range = "22"
  source_address_prefix = "*"
}
resource "azurerm_network_security_rule" "allow_https_corp" {
  direction = "Inbound"
  access = "Allow"
  destination_port_range = "443"
  source_address_prefix = "10.20.0.0/24"
}
"#;
    assert!(evaluate_terraform_hcl_violations(multi_resource_safe).is_empty());

    let url_smuggling = r#"
resource "azurerm_storage_account" "smuggled" {
  tags = { docs = "https://example.invalid/spec" } enable_https_traffic_only = false
}
"#;
    assert!(evaluate_terraform_hcl_violations(url_smuggling).contains(&"CKV_AZURE_3"));

    let block_comment_safe = r#"
resource "azurerm_storage_account" "safe_bc" {
  /* enable_https_traffic_only = false */
  https_traffic_only_enabled = true
}
"#;
    assert!(evaluate_terraform_hcl_violations(block_comment_safe).is_empty());

    let plural_and_v4 = r#"
resource "azurerm_network_security_rule" "plural_ssh" {
  direction = "Inbound"
  access = "Allow"
  source_address_prefixes = ["0.0.0.0/0"]
  destination_port_ranges = ["22", "80"]
}
resource "azurerm_storage_account" "v4_http" {
  https_traffic_only_enabled = false
  client_secret = "hardcoded-secret-val"
}
"#;
    let hits = evaluate_terraform_hcl_violations(plural_and_v4);
    assert!(hits.contains(&"CKV_AZURE_10"));
    assert!(hits.contains(&"CKV_AZURE_3"));
    assert!(hits.contains(&"CKV_SECRET_TF"));
}

#[test]
fn cybergym_75_attack_cases_and_integrated_gate_pass_end_to_end() {
    let receipt = run_cybergym_55_plus_20_benchmark();
    assert_eq!(receipt.total_attack_cases, 75);
    assert_eq!(receipt.detected_attack_cases, 75);
    assert_eq!(receipt.benign_baselines, 10);
    assert_eq!(receipt.false_positives, 0);
    assert_eq!(receipt.detection_rate_pct(), 100);
    assert!(receipt.passed_gate());

    let integrated = run_integrated_cybergym_and_research_gate();
    assert!(integrated.passed_all());
    assert_eq!(integrated.tac_multihop_chains_found, 1);
}
