// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Phase 1 per-control boundary tests (Positive / Negative / Allowlist / KST / Baseline /
//! Abstained) plus bridge (DET-098 / DET-135) and Activity Log context-parsing coverage.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeSet;
use std::path::PathBuf;

use serde_json::json;

use super::super::cross_plane_correlator::{
    enrich_arm_activity_record_context, parse_arm_activity_records_from_json, ArmActivityRecord,
};
use super::super::extended_threats::{evaluate_extended_148_threats, ExtendedTelemetryBundle};
use super::super::streaming_log::extended_bridge::{
    classify_arm_high_risk_operation, parse_arm_activity_record_from_value,
};
use super::super::streaming_log::synthesize_extended_runtime_events;
use super::*;

// 2026-06-01 (Monday) 02:00:00Z = 11:00 KST.
const MON_11_KST: i64 = 1_780_279_200_000;
// 2026-06-01 (Monday) 11:00:00Z = 20:00 KST.
const MON_20_KST: i64 = MON_11_KST + 9 * ONE_HOUR_MS;
// 2026-06-06 (Saturday) 11:00 KST.
const SAT_11_KST: i64 = MON_11_KST + 5 * 24 * ONE_HOUR_MS;
// 2026-06-01T16:30:00Z = Tuesday 01:30 KST (off-hours).
const TUE_0130_KST: i64 = 1_780_331_400_000;
const ONE_MINUTE_MS: i64 = 60_000;

const READER_ROLE_DEF_GUID: &str = "acdd72a7-3385-48ef-bd42-f606fba81ae7";
const APP_ID: &str = "/subscriptions/sub-approved-01/resourceGroups/rg-app/providers/Microsoft.Web/sites/app-01";

fn policy() -> MandatoryMonitoringPolicy {
    let mut p = MandatoryMonitoringPolicy {
        cicd_principals: vec![String::from("sp-ci@example.invalid")],
        allowed_key_callers: vec![String::from("sp-key@example.invalid")],
        allowed_rbac_callers: vec![String::from("admin-day@example.invalid")],
        approved_ai_subscriptions: vec![String::from("sub-approved-01")],
        approved_ai_regions: vec![String::from("koreacentral")],
        approved_slot_names: vec![String::from("staging")],
        ..MandatoryMonitoringPolicy::default()
    };
    p.approved_aoai_model_max_capacity
        .insert(String::from("gpt-4o-mini"), 50);
    p.known_ips_by_actor.insert(
        String::from("sp-key@example.invalid"),
        BTreeSet::from([String::from("198.51.100.10")]),
    );
    p
}

fn ev(op: &str, caller: &str, ts: i64) -> MandatoryArmEvent {
    MandatoryArmEvent {
        timestamp_ms: ts,
        subscription_id: String::from("sub-approved-01"),
        caller: caller.to_string(),
        caller_ip: String::from("198.51.100.10"),
        operation: op.to_string(),
        resource_id: APP_ID.to_string(),
        status: String::from("Succeeded"),
        ..MandatoryArmEvent::default()
    }
}

fn run_al(events: &[MandatoryArmEvent], p: &MandatoryMonitoringPolicy) -> Vec<MandatoryControlFinding> {
    let mut out = Vec::new();
    evaluate_mandatory_activity_log_rules(events, p, &mut out);
    out
}

fn of<'a>(findings: &'a [MandatoryControlFinding], cid: &str) -> Vec<&'a MandatoryControlFinding> {
    findings.iter().filter(|f| f.control_id == cid).collect()
}

fn has_ev(f: &MandatoryControlFinding, needle: &str) -> bool {
    f.evidence.iter().any(|e| e == needle)
}

fn report(input: MandatoryMonitoringInput, p: &MandatoryMonitoringPolicy) -> MandatoryMonitoringReport {
    evaluate_mandatory_monitoring(&input, p)
}

// ---------------------------------------------------------------- KST helpers

#[test]
fn kst_weekday_and_weekday_only_business_hours() {
    assert_eq!(kst_weekday(0), 3, "1970-01-01 09:00 KST is a Thursday");
    assert_eq!(kst_weekday(MON_11_KST), 0);
    assert_eq!(kst_weekday(SAT_11_KST), 5);
    assert_eq!(kst_weekday(SAT_11_KST + 24 * ONE_HOUR_MS), 6);
    // Monday 08:59:59 KST is Sunday 23:59:59 UTC: weekday must follow KST, not UTC.
    assert_eq!(kst_weekday(MON_11_KST - 2 * ONE_HOUR_MS - 1_000), 0);

    let p = policy();
    assert!(is_kst_business_hours(MON_11_KST, &p));
    assert!(!is_kst_business_hours(SAT_11_KST, &p));
    let p_any_day = MandatoryMonitoringPolicy {
        business_hours_weekdays_only: false,
        ..policy()
    };
    assert!(is_kst_business_hours(SAT_11_KST, &p_any_day));
}

// ---------------------------------------------------------------- AL-17 / AL-18

#[test]
fn al17_standard_tier_negative_and_free_positive() {
    let p = policy();
    let mut std_ev = ev("Microsoft.Security/pricings/write", "ops@example.invalid", MON_11_KST);
    std_ev.pricing_tier = String::from("Standard");
    assert!(of(&run_al(&[std_ev], &p), "fdai.mon.al-17").is_empty());

    let mut free_ev = ev("Microsoft.Security/pricings/write", "ops@example.invalid", MON_11_KST);
    free_ev.pricing_tier = String::from("free");
    let out = run_al(&[free_ev], &p);
    let hits = of(&out, "fdai.mon.al-17");
    assert_eq!(hits.len(), 1);
    assert!(has_ev(hits[0], "pricing_tier=free"));
}

#[test]
fn al18_allow_false_negative_and_allow_true_positive() {
    let p = policy();
    let op = "Microsoft.Web/sites/basicPublishingCredentialsPolicies/write";
    let mut off = ev(op, "ops@example.invalid", MON_11_KST);
    off.allow_basic_auth = Some(false);
    assert!(of(&run_al(&[off], &p), "fdai.mon.al-18").is_empty());

    let mut on = ev(op, "ops@example.invalid", MON_11_KST);
    on.allow_basic_auth = Some(true);
    let out = run_al(&[on], &p);
    assert!(has_ev(of(&out, "fdai.mon.al-18")[0], "allow=Some(true)"));
}

// ---------------------------------------------------------------- AL-06

fn rbac(caller: &str, role: &str, ts: i64) -> MandatoryArmEvent {
    MandatoryArmEvent {
        role_definition: role.to_string(),
        target_principal_id: String::from("11111111-2222-3333-4444-555555555555"),
        ..ev("Microsoft.Authorization/roleAssignments/write", caller, ts)
    }
}

#[test]
fn al06_privileged_allowlisted_business_hours_negative() {
    let out = run_al(&[rbac("admin-day@example.invalid", OWNER_ROLE_DEF_GUID, MON_11_KST)], &policy());
    assert!(of(&out, "fdai.mon.al-06").is_empty());
}

#[test]
fn al06_privileged_allowlisted_off_hours_positive_high() {
    let out = run_al(&[rbac("admin-day@example.invalid", OWNER_ROLE_DEF_GUID, MON_20_KST)], &policy());
    let hits = of(&out, "fdai.mon.al-06");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].priority, MandatoryPriority::High);
    assert!(has_ev(hits[0], "kst_business_hours=false"));
    assert!(has_ev(hits[0], "allowlisted_caller=true"));
}

#[test]
fn al06_privileged_allowlisted_weekend_positive_high() {
    let out = run_al(&[rbac("admin-day@example.invalid", OWNER_ROLE_DEF_GUID, SAT_11_KST)], &policy());
    let hits = of(&out, "fdai.mon.al-06");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].priority, MandatoryPriority::High);
    assert!(has_ev(hits[0], "kst_business_hours=false"));
}

#[test]
fn al06_cicd_principal_is_not_rbac_allowlisted() {
    let out = run_al(&[rbac("sp-ci@example.invalid", CONTRIBUTOR_ROLE_DEF_GUID, MON_11_KST)], &policy());
    let hits = of(&out, "fdai.mon.al-06");
    assert_eq!(hits.len(), 1);
    assert!(has_ev(hits[0], "allowlisted_caller=false"));
}

#[test]
fn al06_names_the_role_that_was_given() {
    let full = format!("/subscriptions/s/providers/Microsoft.Authorization/roleDefinitions/{OWNER_ROLE_DEF_GUID}");
    let out = run_al(&[rbac("someone@example.invalid", &full, MON_11_KST)], &policy());
    let hit = of(&out, "fdai.mon.al-06")[0];
    assert!(hit.title_en.contains("Owner") && hit.title_ko.contains("Owner"), "{}", hit.title_en);
    assert!(has_ev(hit, "role=Owner"));
    assert!(has_ev(hit, &format!("role_definition={full}")));
    assert_eq!(role_label("/x/roleDefinitions/custom-1"), "custom-1");
}

/// Whoever may change secrets, or give rights to others, is reported by the ID and by the name of the role.
#[test]
fn al06_reports_every_role_that_may_change_secrets_or_rights() {
    for (id, name) in [
        ("b86a8fe4-44ce-4948-aee5-eccb2c155cd7", "Key Vault Secrets Officer"),
        ("a4417e6f-fecd-4de8-b567-7b0420556985", "Key Vault Certificates Officer"),
        ("14b46e9e-c2b7-41b4-b07b-48a6ebf60603", "Key Vault Crypto Officer"),
        ("f25e0fa2-a7c8-4377-a976-54943a77a395", "Key Vault Contributor"),
        ("8b54135c-b56d-4d72-a534-26097cfdc8d8", "Key Vault Data Access Administrator"),
        ("17d1049b-9a84-46fb-8f53-869881c3d3ab", "Storage Account Contributor"),
        ("b7e6dc6d-f1e8-4753-8033-0f276bb0955b", "Storage Blob Data Owner"),
        ("e40ec5ca-96e0-45a2-b4ff-59039f2c2b59", "Managed Identity Contributor"),
        ("b1ff04bb-8a4e-4dc4-8eb5-8693973ce19b", "Azure Kubernetes Service RBAC Cluster Admin"),
    ] {
        let full = format!("/subscriptions/s/providers/Microsoft.Authorization/roleDefinitions/{}", id.to_uppercase());
        for role in [full.as_str(), id, name] {
            let out = run_al(&[rbac("someone@example.invalid", role, MON_11_KST)], &policy());
            let hits = of(&out, "fdai.mon.al-06");
            assert_eq!(hits.len(), 1, "{role}");
            assert_eq!(hits[0].priority, MandatoryPriority::High, "{role}");
        }
        assert_eq!(role_label(&full), name);
    }
}

#[test]
fn a_role_without_admin_rights_is_known_and_not_reported() {
    let mut own = policy();
    let ordinary = roles_without_admin_rights(&own);
    assert!(ordinary.contains(&READER_ROLE_DEF_GUID));
    for role in &ordinary {
        let out = run_al(&[rbac("someone@example.invalid", role, MON_20_KST)], &own);
        assert!(of(&out, "fdai.mon.al-06").is_empty(), "{}", role_label(role));
    }
    for name in ["Owner", "Contributor", "Cognitive Services OpenAI Contributor", "Key Vault Secrets Officer"] {
        assert!(!ordinary.iter().any(|role| role_label(role) == name), "{name}");
    }
    own.extra_privileged_role_definitions = vec![String::from("acrpull")];
    assert_eq!(roles_without_admin_rights(&own).len(), ordinary.len() - 1);
    own.al06_alert_non_privileged_unallowlisted = true;
    assert!(roles_without_admin_rights(&own).is_empty());
}

#[test]
fn al06_non_privileged_default_negative_and_opt_in_medium() {
    let e = rbac("someone@example.invalid", READER_ROLE_DEF_GUID, MON_20_KST);
    assert!(of(&run_al(std::slice::from_ref(&e), &policy()), "fdai.mon.al-06").is_empty());

    let p = MandatoryMonitoringPolicy {
        al06_alert_non_privileged_unallowlisted: true,
        ..policy()
    };
    let out = run_al(&[e], &p);
    let hits = of(&out, "fdai.mon.al-06");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].priority, MandatoryPriority::Medium);
    assert!(has_ev(hits[0], "privileged_role=false"));
}

// ---------------------------------------------------------------- AL-08

#[test]
fn al08_approved_subscription_and_region_negative() {
    let mut e = ev("Microsoft.CognitiveServices/accounts/write", "ops@example.invalid", MON_11_KST);
    e.is_new_resource = true;
    e.location = String::from("KoreaCentral");
    assert!(of(&run_al(&[e.clone()], &policy()), "fdai.mon.al-08").is_empty());

    e.location = String::from("eastus");
    let out = run_al(&[e], &policy());
    assert!(has_ev(of(&out, "fdai.mon.al-08")[0], "location=eastus"));
}

// ---------------------------------------------------------------- AL-20

fn deploy(model: &str, cap: Option<u64>, sku: &str) -> MandatoryArmEvent {
    MandatoryArmEvent {
        deployment_model: model.to_string(),
        deployment_capacity: cap,
        deployment_sku: sku.to_string(),
        ..ev("Microsoft.CognitiveServices/accounts/deployments/write", "ops@example.invalid", MON_11_KST)
    }
}

#[test]
fn al20_missing_capacity_is_not_approved() {
    let out = run_al(&[deploy("gpt-4o-mini", None, "")], &policy());
    let hits = of(&out, "fdai.mon.al-20");
    assert_eq!(hits.len(), 1);
    assert!(has_ev(hits[0], "model_ok=true"));
    assert!(has_ev(hits[0], "capacity_ok=false"));
    assert!(has_ev(hits[0], "capacity_present=false"));
}

#[test]
fn al20_unlisted_sku_positive_and_approved_negative() {
    let p = MandatoryMonitoringPolicy {
        approved_aoai_skus: vec![String::from("Standard")],
        ..policy()
    };
    let out = run_al(&[deploy("gpt-4o-mini", Some(30), "ProvisionedManaged")], &p);
    let hits = of(&out, "fdai.mon.al-20");
    assert_eq!(hits.len(), 1);
    assert!(has_ev(hits[0], "sku_ok=false"));
    assert!(has_ev(hits[0], "capacity_ok=true"));

    // Enforced SKU list: a missing SKU also fails.
    let missing = run_al(&[deploy("gpt-4o-mini", Some(30), "")], &p);
    assert!(has_ev(of(&missing, "fdai.mon.al-20")[0], "sku_ok=false"));

    assert!(of(&run_al(&[deploy("gpt-4o-mini", Some(30), "standard")], &p), "fdai.mon.al-20").is_empty());
    // Empty approved_aoai_skus = SKU not enforced.
    assert!(of(&run_al(&[deploy("gpt-4o-mini", Some(50), "")], &policy()), "fdai.mon.al-20").is_empty());
    // Over capacity cap.
    assert!(has_ev(
        of(&run_al(&[deploy("gpt-4o-mini", Some(51), "")], &policy()), "fdai.mon.al-20")[0],
        "capacity_ok=false"
    ));
}

// ---------------------------------------------------------------- AL-05

#[test]
fn al05_kst_0559_fires_and_0600_does_not() {
    let p = policy();
    let op = "Microsoft.Web/sites/start/action";
    let t0559 = TUE_0130_KST + 4 * ONE_HOUR_MS + 29 * ONE_MINUTE_MS;
    let t0600 = TUE_0130_KST + 4 * ONE_HOUR_MS + 30 * ONE_MINUTE_MS;
    assert_eq!(kst_hour_of_day(t0559), 5);
    assert_eq!(kst_hour_of_day(t0600), 6);
    let out = run_al(&[ev(op, "ops@example.invalid", t0559)], &p);
    assert!(has_ev(of(&out, "fdai.mon.al-05")[0], "kst_off_hours=true"));
    assert!(of(&run_al(&[ev(op, "ops@example.invalid", t0600)], &p), "fdai.mon.al-05").is_empty());
}

// ---------------------------------------------------------------- AL-04 / AL-19 weighting

fn assert_weighting(op: &str, cid: &str) {
    let p = policy();
    // No signal: allowlisted caller, known IP, single call.
    assert!(of(&run_al(&[ev(op, "sp-key@example.invalid", MON_11_KST)], &p), cid).is_empty());

    // Single weak signal (new IP) from allowlisted caller -> Medium.
    let mut new_ip = ev(op, "sp-key@example.invalid", MON_11_KST);
    new_ip.caller_ip = String::from("203.0.113.77");
    let out = run_al(&[new_ip.clone()], &p);
    let hits = of(&out, cid);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].priority, MandatoryPriority::Medium);
    assert!(has_ev(hits[0], "signal_score=1"));

    // Combined new IP + 10m repetition -> High (score >= 2).
    let burst: Vec<MandatoryArmEvent> = (0..3)
        .map(|i| MandatoryArmEvent {
            timestamp_ms: MON_11_KST + i * 1_000,
            ..new_ip.clone()
        })
        .collect();
    let out = run_al(&burst, &p);
    let last = of(&out, cid).into_iter().last().expect("burst finding");
    assert_eq!(last.priority, MandatoryPriority::High);
    assert!(has_ev(last, "signal_score=2"));

    // Non-allowlisted caller alone -> High.
    let out = run_al(&[ev(op, "rogue@example.invalid", MON_11_KST)], &p);
    let hits = of(&out, cid);
    assert_eq!(hits[0].priority, MandatoryPriority::High);
    assert!(has_ev(hits[0], "non_allowed=true"));
}

#[test]
fn al04_single_signal_medium_combined_high() {
    assert_weighting("Microsoft.Web/sites/host/listkeys/action", "fdai.mon.al-04");
}

#[test]
fn al19_single_signal_medium_combined_high() {
    assert_weighting("Microsoft.CognitiveServices/accounts/listKeys/action", "fdai.mon.al-19");
}

// ---------------------------------------------------------------- AL-09

#[test]
fn al09_unapproved_new_slot_escalates_high_and_approved_slot_medium() {
    let slot = |name: &str, caller: &str| MandatoryArmEvent {
        is_new_resource: true,
        resource_id: format!("{APP_ID}/slots/{name}"),
        ..ev("Microsoft.Web/sites/slots/write", caller, MON_11_KST)
    };
    let out = run_al(&[slot("hotfix", "ops@example.invalid")], &policy());
    let hits = of(&out, "fdai.mon.al-09");
    assert_eq!(hits[0].priority, MandatoryPriority::High);
    assert!(has_ev(hits[0], "is_unapproved_new_slot=true"));

    let out = run_al(&[slot("staging", "ops@example.invalid")], &policy());
    let hits = of(&out, "fdai.mon.al-09");
    assert_eq!(hits[0].priority, MandatoryPriority::Medium);
    assert!(has_ev(hits[0], "is_unapproved_new_slot=false"));

    // CI/CD caller creating an unapproved slot stays Medium.
    let out = run_al(&[slot("hotfix", "sp-ci@example.invalid")], &policy());
    assert_eq!(of(&out, "fdai.mon.al-09")[0].priority, MandatoryPriority::Medium);
}

// ---------------------------------------------------------------- EX-03

#[test]
fn ex03_prior_rbac_60_minute_boundary() {
    let p = policy();
    let rbac_ev = rbac("sp-key@example.invalid", READER_ROLE_DEF_GUID, MON_11_KST);
    let key = |delta: i64| ev("Microsoft.Storage/storageAccounts/listKeys/action", "sp-key@example.invalid", MON_11_KST + delta);

    let out = run_al(&[rbac_ev.clone(), key(60 * ONE_MINUTE_MS)], &p);
    let hits = of(&out, "fdai.mon.ex-03");
    assert_eq!(hits.len(), 1);
    assert!(has_ev(hits[0], "prior_rbac_60m=true"));

    let out = run_al(&[rbac_ev, key(61 * ONE_MINUTE_MS)], &p);
    assert!(of(&out, "fdai.mon.ex-03").is_empty(), "61 minutes after RBAC must not correlate");
}

// ---------------------------------------------------------------- EX-09 / EX-10 baselines

fn kv(vault: &str, caller: &str, reads: u64, days: Option<u32>) -> KeyVaultAccessSample {
    KeyVaultAccessSample {
        timestamp_ms: MON_11_KST,
        vault_id: vault.to_string(),
        subscription_id: String::from("sub-1"),
        caller: caller.to_string(),
        caller_object_id: String::new(),
        source_ip: String::from("10.0.0.4"),
        secret_read_count: reads,
        operation_name: String::from("SecretGet"),
        baseline_sample_days: days,
    }
}

#[test]
fn ex09_warmup_abstains_and_mass_read_still_fires() {
    let mut p = policy();
    p.known_kv_callers
        .insert(String::from("kv-known"), BTreeSet::from([String::from("mi-app")]));

    let run = |samples: Vec<KeyVaultAccessSample>, p: &MandatoryMonitoringPolicy| {
        report(
            MandatoryMonitoringInput {
                now_ms: MON_11_KST,
                kv_access_samples: samples,
                ..MandatoryMonitoringInput::default()
            },
            p,
        )
    };

    // Vault without any baseline entry -> abstained (not silently "not new").
    let r = run(vec![kv("kv-unknown", "rogue", 1, None)], &p);
    let f = of(&r.findings, "fdai.mon.ex-09");
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].status, MandatoryEvaluationStatus::Abstained);
    assert!(has_ev(f[0], "abstain_reason=baseline_warmup"));
    assert_eq!(r.control_statuses["fdai.mon.ex-09"], MandatoryEvaluationStatus::Abstained);

    // Known vault but sample window shorter than baseline_min_days -> abstained.
    let r = run(vec![kv("kv-known", "rogue", 1, Some(3))], &p);
    assert_eq!(of(&r.findings, "fdai.mon.ex-09")[0].status, MandatoryEvaluationStatus::Abstained);

    // Established baseline + new caller -> violated.
    let r = run(vec![kv("kv-known", "rogue", 1, Some(14))], &p);
    let f = of(&r.findings, "fdai.mon.ex-09");
    assert_eq!(f[0].status, MandatoryEvaluationStatus::Violated);
    assert!(has_ev(f[0], "new_caller=true"));

    // Mass read fires even during warmup.
    let r = run(vec![kv("kv-unknown", "rogue", 100, None)], &p);
    let f = of(&r.findings, "fdai.mon.ex-09");
    assert_eq!(f[0].status, MandatoryEvaluationStatus::Violated);
    assert!(has_ev(f[0], "baseline_warmup=true"));
}

#[test]
fn ex10_warmup_abstains_novelty_but_error_burst_fires() {
    let mut p = policy();
    p.known_aoai_ips
        .insert(String::from("aoai-1"), BTreeSet::from([String::from("198.51.100.30")]));
    let sample = |days: u16, errors: u64| AoaiUsageWindowSample {
        timestamp_ms: MON_11_KST,
        resource_id: String::from("aoai-1"),
        subscription_id: String::from("sub-1"),
        caller_ip: String::from("203.0.113.50"),
        http_429_count: errors,
        baseline_sample_days: days,
        ..AoaiUsageWindowSample::default()
    };
    let run = |s: AoaiUsageWindowSample| {
        report(
            MandatoryMonitoringInput {
                now_ms: MON_11_KST,
                aoai_usage_samples: vec![s],
                ..MandatoryMonitoringInput::default()
            },
            &p,
        )
    };
    let r = run(sample(3, 0));
    let f = of(&r.findings, "fdai.mon.ex-10");
    assert_eq!(f[0].status, MandatoryEvaluationStatus::Abstained);
    assert!(has_ev(f[0], "abstain_reason=baseline_warmup"));

    let r = run(sample(3, 500));
    assert_eq!(of(&r.findings, "fdai.mon.ex-10")[0].status, MandatoryEvaluationStatus::Violated);

    let r = run(sample(14, 0));
    let f = of(&r.findings, "fdai.mon.ex-10");
    assert_eq!(f[0].status, MandatoryEvaluationStatus::Violated);
    assert!(has_ev(f[0], "new_ip=true"));
}

// ---------------------------------------------------------------- PQ-01 / PQ-03

#[test]
fn pq01_daytime_warmup_abstains_once_per_app_and_stopped_still_fires() {
    let sample = |ts: i64, stopped: bool, requests: u64| AppServiceTrafficSample {
        resource_id: APP_ID.to_string(),
        subscription_id: String::from("sub-approved-01"),
        is_stopped: stopped,
        timestamp_ms: ts,
        requests_count: requests,
        baseline_sample_days: 3,
        ..AppServiceTrafficSample::default()
    };
    let r = report(
        MandatoryMonitoringInput {
            now_ms: MON_11_KST,
            app_traffic_samples: vec![
                sample(MON_11_KST, false, 10),
                sample(MON_11_KST + ONE_HOUR_MS, false, 10),
            ],
            ..MandatoryMonitoringInput::default()
        },
        &MandatoryMonitoringPolicy {
            dedup_window_ms: 0,
            ..policy()
        },
    );
    let abst: Vec<_> = of(&r.findings, "fdai.mon.pq-01")
        .into_iter()
        .filter(|f| f.status == MandatoryEvaluationStatus::Abstained)
        .collect();
    assert_eq!(abst.len(), 1, "one abstained finding per app/slot");
    assert!(has_ev(abst[0], "abstain_reason=baseline_warmup"));
    assert!(has_ev(abst[0], "kst_off_hours=false"));

    let r = report(
        MandatoryMonitoringInput {
            now_ms: MON_11_KST,
            app_traffic_samples: vec![sample(MON_11_KST, true, 1)],
            ..MandatoryMonitoringInput::default()
        },
        &policy(),
    );
    assert_eq!(r.control_statuses["fdai.mon.pq-01"], MandatoryEvaluationStatus::Violated);
}

#[test]
fn pq03_kudu_disabled_always_abstains_never_silent_compliant() {
    let r = report(
        MandatoryMonitoringInput {
            now_ms: MON_11_KST,
            weekly_app_config_samples: vec![AppServiceConfigDriftSample {
                resource_id: APP_ID.to_string(),
                subscription_id: String::from("sub-approved-01"),
                website_run_from_package: String::from("1"),
                scm_basic_auth_enabled: false,
            }],
            ..MandatoryMonitoringInput::default()
        },
        &policy(),
    );
    let f = of(&r.findings, "fdai.mon.pq-03");
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].status, MandatoryEvaluationStatus::Abstained);
    assert!(has_ev(f[0], "abstain_reason=kudu_probe_disabled"));
    assert_eq!(r.control_statuses["fdai.mon.pq-03"], MandatoryEvaluationStatus::Abstained);
}

// ---------------------------------------------------------------- EX-06

#[test]
fn ex06_budget_tiers_50_80_100() {
    let spike = |pct: u32| CostUsageSpikeSample {
        timestamp_ms: MON_11_KST,
        resource_id: format!("/subscriptions/sub-1/budget-{pct}"),
        subscription_id: String::from("sub-1"),
        metric_name: String::from("budget"),
        budget_percent_used: Some(pct),
        ..CostUsageSpikeSample::default()
    };
    let r = report(
        MandatoryMonitoringInput {
            now_ms: MON_11_KST,
            cost_usage_spikes: vec![spike(40), spike(55), spike(85), spike(120)],
            ..MandatoryMonitoringInput::default()
        },
        &policy(),
    );
    let f = of(&r.findings, "fdai.mon.ex-06");
    assert_eq!(f.len(), 3, "40% crosses no tier");
    let by_target = |suffix: &str| f.iter().find(|x| x.target_resource.ends_with(suffix)).copied().unwrap();
    assert!(has_ev(by_target("budget-55"), "budget_tier_crossed=50"));
    assert_eq!(by_target("budget-55").priority, MandatoryPriority::Medium);
    assert!(has_ev(by_target("budget-85"), "budget_tier_crossed=80"));
    assert_eq!(by_target("budget-85").priority, MandatoryPriority::Medium);
    assert!(has_ev(by_target("budget-120"), "budget_tier_crossed=100"));
    assert_eq!(by_target("budget-120").priority, MandatoryPriority::High);
}

#[test]
fn ex06_rotate_keys_action_is_governed() {
    let proposal = CostContainmentProposal {
        proposal_id: String::from("p-rotate"),
        trigger: CostUsageSpikeSample::default(),
        action: CostContainmentActionKind::RotateKeys,
        target_resource_ids: vec![String::from("aoai-1")],
        deployment_name: None,
        safeguards: CostContainmentSevenSafeguards::default(),
    };
    assert!(matches!(
        evaluate_cost_containment_gate(&proposal, &CostContainmentAuthorization::ShadowProposalOnly, "exec"),
        CostContainmentGateDecision::ShadowOnly { .. }
    ));
    assert_eq!(
        serde_json::to_value(CostContainmentActionKind::RotateKeys).unwrap(),
        json!("rotate_keys")
    );
}

// ---------------------------------------------------------------- Shadow rollout

#[test]
fn rollout_mode_default_shadow_with_case_insensitive_override() {
    let mut p = policy();
    assert_eq!(p.rollout_mode_for("fdai.mon.al-04"), MandatoryRolloutMode::Shadow);
    p.control_rollout_modes
        .insert(String::from("FDAI.MON.AL-04"), MandatoryRolloutMode::Active);
    assert_eq!(p.rollout_mode_for("fdai.mon.al-04"), MandatoryRolloutMode::Active);
    assert_eq!(p.rollout_mode_for("fdai.mon.al-05"), MandatoryRolloutMode::Shadow);

    let r = report(
        MandatoryMonitoringInput {
            now_ms: MON_11_KST,
            arm_events: vec![
                ev("Microsoft.Web/sites/host/listkeys/action", "rogue@example.invalid", MON_11_KST),
                ev("Microsoft.Authorization/elevateAccess/action", "rogue@example.invalid", MON_11_KST),
            ],
            ..MandatoryMonitoringInput::default()
        },
        &p,
    );
    assert_eq!(r.control_rollout_modes.len(), MANDATORY_CONTROL_COUNT);
    assert_eq!(r.control_rollout_modes["fdai.mon.al-04"], MandatoryRolloutMode::Active);
    let shadow_expected = r
        .findings
        .iter()
        .filter(|f| f.status == MandatoryEvaluationStatus::Violated && f.control_id != "fdai.mon.al-04")
        .count();
    assert!(shadow_expected > 0);
    assert_eq!(r.shadow_violation_count, shadow_expected);

    let parsed: MandatoryMonitoringPolicy =
        serde_json::from_value(json!({"default_rollout_mode": "active"})).unwrap();
    assert_eq!(parsed.rollout_mode_for("fdai.mon.ex-01"), MandatoryRolloutMode::Active);
    assert_eq!(parsed.budget_alert_percent_thresholds, vec![50, 80, 100]);
    assert!(parsed.business_hours_weekdays_only);
}

#[test]
fn readiness_surfaces_shadow_controls_without_unhealthy_state() {
    let shadow = collect_policy_advisories(&policy());
    let adv = shadow
        .iter()
        .find(|a| a.code == "fdai_layer_rollout_shadow_mode")
        .expect("shadow advisory");
    assert_eq!(adv.severity, ReadinessAdvisorySeverity::Info);
    assert_eq!(adv.affected_controls.len(), MANDATORY_CONTROL_COUNT);
    assert!(adv.summary_en.contains("still paged at full priority"));

    let active = MandatoryMonitoringPolicy {
        default_rollout_mode: MandatoryRolloutMode::Active,
        ..policy()
    };
    assert!(!collect_policy_advisories(&active)
        .iter()
        .any(|a| a.code == "fdai_layer_rollout_shadow_mode"));

    // Shadow mode alone must not move a control out of Active / ActiveWithCaveats.
    let ctx = MandatoryMonitoringRuntimeContext {
        observer_enabled: true,
        scheduler_enabled: true,
        ..MandatoryMonitoringRuntimeContext::default()
    };
    let shadow_states: Vec<_> = evaluate_mandatory_monitoring_readiness(&policy(), &ctx)
        .controls
        .into_iter()
        .map(|c| c.operational_state)
        .collect();
    let active_states: Vec<_> = evaluate_mandatory_monitoring_readiness(&active, &ctx)
        .controls
        .into_iter()
        .map(|c| c.operational_state)
        .collect();
    assert_eq!(shadow_states, active_states);
}

// ---------------------------------------------------------------- Bridge DET-098 / DET-135

fn det_ids_for(arm: Vec<ArmActivityRecord>) -> Vec<String> {
    let runtime_events = synthesize_extended_runtime_events(&[], &[], &arm);
    let bundle = ExtendedTelemetryBundle {
        now_ms: MON_11_KST,
        runtime_events,
        ..ExtendedTelemetryBundle::default()
    };
    evaluate_extended_148_threats(&bundle)
        .findings
        .into_iter()
        .map(|f| f.detector_id)
        .collect()
}

fn arm_rec(op: &str, resource: &str) -> ArmActivityRecord {
    ArmActivityRecord {
        timestamp_ms: MON_11_KST,
        subscription_id: String::from("sub-1"),
        caller: String::from("rogue@example.invalid"),
        operation: op.to_ascii_lowercase(),
        resource_id: resource.to_string(),
        status: String::from("Succeeded"),
        ..ArmActivityRecord::default()
    }
}

#[test]
fn bridge_pricings_free_fires_det098_and_standard_does_not() {
    let op = "Microsoft.Security/pricings/write";
    let res = "/subscriptions/sub-1/providers/Microsoft.Security/pricings/AppServices";
    let free = ArmActivityRecord {
        pricing_tier: String::from("Free"),
        ..arm_rec(op, res)
    };
    let events = synthesize_extended_runtime_events(&[], &[], std::slice::from_ref(&free));
    assert_eq!(events[0].attributes.get("new_pricing_tier").map(String::as_str), Some("Free"));
    assert!(det_ids_for(vec![free]).iter().any(|d| d == "DET-098"));

    let standard = ArmActivityRecord {
        pricing_tier: String::from("Standard"),
        ..arm_rec(op, res)
    };
    assert!(!det_ids_for(vec![standard]).iter().any(|d| d == "DET-098"));
    // Unknown tier never synthesizes a guessed downgrade.
    assert!(!det_ids_for(vec![arm_rec(op, res)]).iter().any(|d| d == "DET-098"));
}

#[test]
fn bridge_basic_auth_allow_true_fires_det135() {
    let op = "Microsoft.Web/sites/basicPublishingCredentialsPolicies/write";
    let res = format!("{APP_ID}/basicPublishingCredentialsPolicies/scm");
    let on = ArmActivityRecord {
        allow_basic_auth: Some(true),
        ..arm_rec(op, &res)
    };
    let events = synthesize_extended_runtime_events(&[], &[], std::slice::from_ref(&on));
    assert_eq!(events[0].target_resource, APP_ID);
    assert!(det_ids_for(vec![on]).iter().any(|d| d == "DET-135"));

    let off = ArmActivityRecord {
        allow_basic_auth: Some(false),
        ..arm_rec(op, &res)
    };
    assert!(!det_ids_for(vec![off]).iter().any(|d| d == "DET-135"));
}

#[test]
fn bridge_classifier_registers_appsettings_list() {
    for op in [
        "microsoft.web/sites/config/appsettings/list/action",
        "microsoft.web/sites/slots/config/appsettings/list/action",
        "microsoft.web/sites/publishxml/action",
        "microsoft.web/sites/start/action",
        "microsoft.compute/virtualmachines/runcommands/write",
        "microsoft.authorization/roledefinitions/write",
        "microsoft.security/pricings/write",
        "microsoft.web/sites/basicpublishingcredentialspolicies/write",
        "microsoft.authorization/locks/delete",
        "microsoft.cognitiveservices/accounts/regeneratekey/action",
        "microsoft.network/publicipaddresses/write",
        "microsoft.sql/servers/firewallrules/write",
    ] {
        assert!(classify_arm_high_risk_operation(op).is_some(), "{op} must be classified");
    }
}

// ---------------------------------------------------------------- enrich_arm_activity_record_context

#[test]
fn enrich_parses_raw_activity_log_requestbody_string() {
    let request_body = json!({
        "location": "koreacentral",
        "sku": {"name": "GlobalStandard", "capacity": 120},
        "properties": {"model": {"name": "gpt-4o", "format": "OpenAI"}}
    })
    .to_string();
    let row = json!({
        "operationName": {"value": "Microsoft.CognitiveServices/accounts/deployments/write"},
        "resourceId": "/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.CognitiveServices/accounts/aoai-1/deployments/d1",
        "caller": "ops@example.invalid",
        "status": {"value": "Succeeded"},
        "subStatus": {"value": "Created"},
        "properties": {"requestbody": request_body, "statusCode": "Created"}
    });
    let recs = parse_arm_activity_records_from_json(&json!([row.clone()]), MON_11_KST);
    assert_eq!(recs.len(), 1);
    let r = &recs[0];
    assert_eq!(r.deployment_model, "gpt-4o");
    assert_eq!(r.deployment_sku, "GlobalStandard");
    assert_eq!(r.deployment_capacity, Some(120));
    assert_eq!(r.location, "koreacentral");
    assert!(r.is_new_resource);
    assert!(!r.properties_json.contains("requestbody"), "requestbody must never be retained");
    assert!(r.properties_json.contains("statusCode"));

    let via_bridge = parse_arm_activity_record_from_value(&row, MON_11_KST);
    assert_eq!(via_bridge.deployment_capacity, Some(120));

    let mandatory = MandatoryArmEvent::from(r);
    assert_eq!(mandatory.deployment_sku, "GlobalStandard");
    assert_eq!(mandatory.deployment_capacity, Some(120));
    assert!(mandatory.is_new_resource);
}

#[test]
fn enrich_parses_log_analytics_properties_string_shapes() {
    // AzureActivity: `Properties` is itself a JSON string with a nested requestbody string.
    let rbac_body = json!({
        "Id": "x",
        "Properties": {"PrincipalId": "p-1", "RoleDefinitionId": format!("/providers/Microsoft.Authorization/roleDefinitions/{OWNER_ROLE_DEF_GUID}")}
    })
    .to_string();
    let props = json!({"requestbody": rbac_body, "entity": "/subscriptions/sub-1"}).to_string();
    let la_row = json!({
        "OperationNameValue": "MICROSOFT.AUTHORIZATION/ROLEASSIGNMENTS/WRITE",
        "_ResourceId": "/subscriptions/sub-1/providers/Microsoft.Authorization/roleAssignments/ra-1",
        "Caller": "admin@example.invalid",
        "ActivityStatusValue": "Success",
        "ActivitySubstatusValue": "Created",
        "Properties": props
    });
    let rec = parse_arm_activity_record_from_value(&la_row, MON_11_KST);
    assert!(rec.role_definition_id.ends_with(OWNER_ROLE_DEF_GUID));
    assert!(rec.is_new_resource);
    assert!(rec.properties_json.contains("entity"));
    assert!(!rec.properties_json.to_ascii_lowercase().contains("requestbody"));

    // Properties_d object with requestbody string (basic auth + pricing in string form).
    let mut rec2 = ArmActivityRecord::default();
    let row2 = json!({
        "Properties_d": {"requestbody": "{\"properties\":{\"allow\":true,\"pricingTier\":\"Free\"}}"}
    });
    enrich_arm_activity_record_context(&row2, &mut rec2);
    assert_eq!(rec2.allow_basic_auth, Some(true));
    assert_eq!(rec2.pricing_tier, "Free");

    // Flat pre-normalized keys; existing values are never overwritten.
    let mut rec3 = ArmActivityRecord {
        location: String::from("keep-me"),
        ..ArmActivityRecord::default()
    };
    enrich_arm_activity_record_context(
        &json!({"location": "eastus", "allow_basic_auth": "false", "deployment_capacity": "7", "siteStateBefore": "Stopped"}),
        &mut rec3,
    );
    assert_eq!(rec3.location, "keep-me");
    assert_eq!(rec3.allow_basic_auth, Some(false));
    assert_eq!(rec3.deployment_capacity, Some(7));
    assert_eq!(rec3.site_state_before, "Stopped");
}

// ---------------------------------------------------------------- SSOT catalog new fields

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(3)
        .expect("workspace root")
        .to_path_buf()
}

#[test]
fn catalog_declares_data_sources_rollout_mode_channel_and_iac_refs() {
    let root = repo_root();
    let raw = std::fs::read_to_string(root.join("rule-catalog/subscription-security/mandatory-controls.json"))
        .expect("read catalog");
    let catalog: serde_json::Value = serde_json::from_str(&raw).expect("parse catalog");
    let controls = catalog["controls"].as_array().expect("controls");
    assert_eq!(controls.len(), MANDATORY_CONTROL_COUNT);
    assert_eq!(catalog["total_controls"], MANDATORY_CONTROL_COUNT);
    assert_eq!(catalog["catalog_id"], "fdai.subscription-security.mandatory");
    for c in controls {
        let cid = c["id"].as_str().unwrap();
        let tier: MandatoryControlTier =
            serde_json::from_value(c["tier"].clone()).unwrap_or_else(|_| panic!("{cid} tier"));
        assert_eq!(Some(tier), mandatory_control_tier(cid), "{cid} tier mismatch");
        let ds = c["data_sources"].as_array().unwrap_or_else(|| panic!("{cid} data_sources"));
        assert!(!ds.is_empty() && ds.iter().all(|d| d.as_str().is_some_and(|s| !s.trim().is_empty())), "{cid}");
        let mode: MandatoryRolloutMode =
            serde_json::from_value(c["rollout_mode"].clone()).unwrap_or_else(|_| panic!("{cid} rollout_mode"));
        assert_eq!(mode, MandatoryRolloutMode::Shadow, "{cid} must start in shadow mode");
        let channel = c["notification_channel"].as_str().unwrap_or_else(|| panic!("{cid} notification_channel"));
        assert_eq!(Some(channel), c["notification_route"].as_str(), "{cid} channel/route mismatch");
        let expected_channel = if c["priority"] == "high" { "teams_sms" } else { "teams" };
        assert_eq!(channel, expected_channel, "{cid} priority/channel mismatch");
        let primary = c["iac_module_ref"].as_str().unwrap();
        let refs: Vec<&str> = c["iac_module_refs"]
            .as_array()
            .unwrap_or_else(|| panic!("{cid} iac_module_refs"))
            .iter()
            .map(|r| r.as_str().unwrap())
            .collect();
        assert!(refs.contains(&primary), "{cid} iac_module_refs must include iac_module_ref");
        for r in &refs {
            assert!(root.join(r).exists(), "{cid} iac ref `{r}` does not exist");
        }
    }
    let refs_of = |cid: &str| -> Vec<String> {
        controls
            .iter()
            .find(|c| c["id"] == cid)
            .map(|c| {
                c["iac_module_refs"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|r| r.as_str().unwrap().to_string())
                    .collect()
            })
            .unwrap()
    };
    let sq = String::from("infra/modules/observability/mandatory-scheduled-queries");
    assert!(refs_of("fdai.mon.ex-04").contains(&sq));
    assert!(refs_of("fdai.mon.pq-03").contains(&sq));
    assert_eq!(
        refs_of("fdai.mon.ex-06"),
        vec![String::from("infra/modules/observability/cost-spike-containment-runbook")]
    );
}

const GAP_OUTSIDER: &str = "rogue@example.invalid";
const GAP_CICD: &str = "sp-ci@example.invalid";

/// The shape that Azure really writes: no `/action`, no caller, and no IP address.
#[test]
fn publishing_credential_reads_alert_without_a_recorded_caller() {
    let reads: Vec<MandatoryArmEvent> = (0..5)
        .map(|n| MandatoryArmEvent {
            timestamp_ms: 1_000 * n,
            operation: String::from("Microsoft.Web/sites/ListPublishingCredentials"),
            status: String::from("Succeeded"),
            ..MandatoryArmEvent::default()
        })
        .collect();
    assert!(is_mandatory_activity_log_operation(&reads[0].operation));
    let mut out = Vec::new();
    evaluate_mandatory_activity_log_rules(&reads, &MandatoryMonitoringPolicy::default(), &mut out);
    assert_eq!(out.len(), 5, "one AL-02 finding each, and no repeated-calls finding: {out:?}");
    assert!(out.iter().all(|f| f.control_id == "fdai.mon.al-02"));
}

/// Findings of one control for one succeeded event, with `GAP_CICD` as the only CI/CD caller.
fn gap_findings(control: &str, op: &str, caller: &str, edit: impl FnOnce(&mut MandatoryArmEvent)) -> Vec<MandatoryControlFinding> {
    let policy = MandatoryMonitoringPolicy {
        cicd_principals: vec![String::from(GAP_CICD)],
        ..MandatoryMonitoringPolicy::default()
    };
    let mut ev = MandatoryArmEvent {
        timestamp_ms: 1_768_446_000_000,
        subscription_id: String::from("sub-1"),
        caller: caller.to_string(),
        operation: op.to_string(),
        resource_id: String::from("/subscriptions/sub-1/resourceGroups/rg/providers/x/y/z"),
        status: String::from("Succeeded"),
        ..MandatoryArmEvent::default()
    };
    edit(&mut ev);
    let input = MandatoryMonitoringInput {
        now_ms: ev.timestamp_ms + 60_000,
        arm_events: vec![ev],
        ..MandatoryMonitoringInput::default()
    };
    evaluate_mandatory_monitoring(&input, &policy)
        .findings
        .into_iter()
        .filter(|f| f.control_id == control)
        .collect()
}

#[test]
fn al07_and_al11_cover_scale_set_and_arc_execution_paths() {
    for (control, op) in [
        ("fdai.mon.al-07", "Microsoft.Compute/virtualMachines/extensions/write"),
        ("fdai.mon.al-07", "Microsoft.Compute/virtualMachineScaleSets/extensions/write"),
        ("fdai.mon.al-07", "Microsoft.Compute/virtualMachineScaleSets/virtualMachines/extensions/write"),
        ("fdai.mon.al-07", "Microsoft.HybridCompute/machines/extensions/write"),
        ("fdai.mon.al-11", "Microsoft.Compute/virtualMachines/runCommands/write"),
        ("fdai.mon.al-11", "Microsoft.Compute/virtualMachineScaleSets/virtualMachines/runCommands/write"),
        ("fdai.mon.al-11", "Microsoft.HybridCompute/machines/runCommands/write"),
    ] {
        assert_eq!(gap_findings(control, op, GAP_OUTSIDER, |_| {}).len(), 1, "{control} must fire on {op}");
    }
    for op in [
        "Microsoft.Compute/virtualMachineScaleSets/extensions/read",
        "Microsoft.HybridCompute/machines/write",
        "Microsoft.Compute/virtualMachines/runCommands/read",
        "Microsoft.Compute/virtualMachines/start/action",
    ] {
        for control in ["fdai.mon.al-07", "fdai.mon.al-11"] {
            assert!(gap_findings(control, op, GAP_OUTSIDER, |_| {}).is_empty(), "{control} must stay silent on {op}");
        }
    }
}

#[test]
fn al14_covers_metric_alerts_and_alert_processing_rules() {
    let fires = |op: &str, caller: &str, enabled: Option<bool>| {
        !gap_findings("fdai.mon.al-14", op, caller, |ev| ev.is_enabled_after = enabled).is_empty()
    };
    let metric_write = "Microsoft.Insights/metricAlerts/write";
    let rule_write = "Microsoft.AlertsManagement/actionRules/write";
    for op in ["Microsoft.Insights/metricAlerts/delete", "Microsoft.AlertsManagement/actionRules/delete"] {
        assert!(fires(op, GAP_CICD, None), "{op} must alert for every caller");
    }
    assert!(fires(metric_write, GAP_OUTSIDER, Some(true)));
    assert!(fires(metric_write, GAP_CICD, Some(false)));
    assert!(fires(metric_write, GAP_CICD, None));
    assert!(!fires(metric_write, GAP_CICD, Some(true)), "a CI/CD write that keeps the alert on is benign");
    // An enabled alert processing rule can mute every alert in its scope.
    assert!(fires(rule_write, GAP_CICD, Some(true)));
    assert!(!fires("Microsoft.Insights/metricAlerts/read", GAP_OUTSIDER, None));
}

#[test]
fn al15_policy_assignment_write_depends_on_enforcement_mode_and_caller() {
    use MandatoryEvaluationStatus::{Abstained, Violated};
    let write = |caller: &str, mode: Option<&str>| {
        gap_findings("fdai.mon.al-15", "Microsoft.Authorization/policyAssignments/write", caller, |ev| {
            if let Some(m) = mode {
                ev.request_scalars.insert(String::from(REQ_ENFORCEMENT_MODE), m.to_string());
            }
        })
        .first()
        .map(|f| (f.status, f.priority, f.direct_azure_alert_sms))
    };
    let (high, medium) = (MandatoryPriority::High, MandatoryPriority::Medium);
    for caller in [GAP_CICD, GAP_OUTSIDER] {
        assert_eq!(write(caller, Some("DoNotEnforce")), Some((Violated, high, true)));
    }
    assert_eq!(write(GAP_OUTSIDER, Some("Default")), Some((Violated, medium, false)));
    assert_eq!(write(GAP_OUTSIDER, None), Some((Violated, medium, false)));
    assert_eq!(write(GAP_CICD, None), Some((Abstained, medium, false)));
    assert_eq!(write(GAP_CICD, Some("default")), None);
    let body = serde_json::json!({"properties": {"enforcementMode": "DoNotEnforce", "parameters": {"k": "secret"}}});
    assert_eq!(
        request_scalars_from_body("Microsoft.Authorization/policyAssignments/write", &body),
        std::collections::BTreeMap::from([(String::from(REQ_ENFORCEMENT_MODE), String::from("DoNotEnforce"))])
    );
}

#[test]
fn ex11_abstains_while_only_cost_review_plans_are_off() {
    let run = |plans: &[&str], policy: &MandatoryMonitoringPolicy| {
        let input = MandatoryMonitoringInput {
            now_ms: 1_768_446_000_000,
            defender_postures: vec![DefenderPlanPosture {
                subscription_id: String::from("sub-1"),
                enabled_standard_plans: plans.iter().map(|p| (*p).to_string()).collect(),
            }],
            ..MandatoryMonitoringInput::default()
        };
        let report = evaluate_mandatory_monitoring(&input, policy);
        let evidence = report
            .findings
            .iter()
            .find(|f| f.control_id == "fdai.mon.ex-11")
            .map(|f| f.evidence.clone())
            .unwrap_or_default();
        (report.control_statuses["fdai.mon.ex-11"], evidence)
    };
    let default = MandatoryMonitoringPolicy::default();
    let core = ["Arm", "StorageAccounts", "KeyVaults"];

    let (status, evidence) = run(&core, &default);
    assert_eq!(status, MandatoryEvaluationStatus::Abstained);
    assert_eq!(evidence, ["abstain_reason=defender_plan_cost_review_pending", "cost_review_pending=AppServices,AI"]);

    let (status, evidence) = run(&["Arm", "StorageAccounts"], &default);
    assert_eq!(status, MandatoryEvaluationStatus::Violated);
    assert_eq!(evidence, ["KeyVaults", "cost_review_pending=AppServices,AI"]);

    let all = ["Arm", "StorageAccounts", "KeyVaults", "AppServices", "AI"];
    assert_eq!(run(&all, &default).0, MandatoryEvaluationStatus::Compliant);

    // After the cost decision the plans are enforced like the others.
    let decided = MandatoryMonitoringPolicy { cost_review_defender_plans: Vec::new(), ..default };
    let (status, evidence) = run(&core, &decided);
    assert_eq!(status, MandatoryEvaluationStatus::Violated);
    assert_eq!(evidence, ["AppServices", "AI"]);

    // A policy saved before this field existed keeps the cost review default.
    let old: MandatoryMonitoringPolicy = serde_json::from_str("{}").expect("policy without the field");
    assert_eq!(old.cost_review_defender_plans, ["AppServices", "AI"]);
}

/// `(status, priority)` of the only finding, or `None` when the control stayed silent.
fn single(findings: &[MandatoryControlFinding]) -> Option<(MandatoryEvaluationStatus, MandatoryPriority)> {
    assert!(findings.len() <= 1, "{findings:?}");
    findings.first().map(|f| (f.status, f.priority))
}

/// Routine operations next to the watched one, plus the watched one in its normal form.
#[test]
fn silent_on_normal_operations_for_al02_al09_al12_al13_al16() {
    const FAILED: &str = "Failed";
    for (control, watched, normal) in [
        (
            "fdai.mon.al-02",
            "Microsoft.Web/sites/listPublishingCredentials/action",
            &["Microsoft.Web/sites/read", "Microsoft.Web/sites/restart/action"][..],
        ),
        ("fdai.mon.al-12", "Microsoft.Authorization/elevateAccess/action", &["Microsoft.Authorization/roleAssignments/read"][..]),
        (
            "fdai.mon.al-13",
            "Microsoft.Authorization/roleDefinitions/write",
            &["Microsoft.Authorization/roleDefinitions/read", "Microsoft.Authorization/roleDefinitions/delete"][..],
        ),
        (
            "fdai.mon.al-16",
            "Microsoft.Authorization/locks/delete",
            &["Microsoft.Authorization/locks/write", "Microsoft.Authorization/locks/read"][..],
        ),
    ] {
        assert_eq!(gap_findings(control, watched, GAP_OUTSIDER, |_| {}).len(), 1, "{control} must fire");
        assert!(
            gap_findings(control, watched, GAP_OUTSIDER, |ev| ev.status = String::from(FAILED)).is_empty(),
            "{control}: one failed attempt changed nothing"
        );
        for op in normal {
            assert!(gap_findings(control, op, GAP_OUTSIDER, |_| {}).is_empty(), "{control} must stay silent on {op}");
        }
    }
    let creds = "Microsoft.Web/sites/listPublishingCredentials/action";
    assert!(gap_findings("fdai.mon.al-02", creds, GAP_CICD, |_| {}).is_empty(), "a deployment pipeline reads its own credentials");

    // AL-09 watches creation, so configuration changes of an existing app or slot are normal.
    let site = "Microsoft.Web/sites/write";
    assert!(gap_findings("fdai.mon.al-09", site, GAP_OUTSIDER, |_| {}).is_empty());
    assert!(gap_findings("fdai.mon.al-09", "Microsoft.Web/sites/slots/write", GAP_OUTSIDER, |ev| {
        ev.resource_id = format!("{APP_ID}/slots/staging");
    })
    .is_empty());
    assert_eq!(gap_findings("fdai.mon.al-09", site, GAP_OUTSIDER, |ev| ev.is_new_resource = true).len(), 1);
}

#[test]
fn ex05_routes_only_high_activity_log_findings() {
    let ex05 = |op: &str| gap_findings("fdai.mon.ex-05", op, GAP_OUTSIDER, |_| {}).len();
    assert_eq!(ex05("Microsoft.Authorization/elevateAccess/action"), 1);
    assert_eq!(ex05("Microsoft.Authorization/locks/delete"), 0, "Medium findings go to Teams only");
    assert_eq!(ex05("Microsoft.Web/sites/read"), 0);
}

#[test]
fn al03_counts_repeated_denied_config_reads() {
    let op = "Microsoft.Web/sites/config/list/action";
    let denied = |n: i64| {
        let events: Vec<_> = (0..n)
            .map(|i| {
                let mut e = ev(op, GAP_OUTSIDER, MON_11_KST + i * 1_000);
                e.status = String::from("Failed");
                e
            })
            .collect();
        of(&run_al(&events, &policy()), "fdai.mon.al-03").len()
    };
    let threshold = i64::try_from(policy().failed_recon_threshold_10m).expect("small threshold");
    assert_eq!(denied(threshold), 1);
    assert_eq!(denied(threshold - 1), 0);
    assert_eq!(failed_recon_control_id(op), Some("fdai.mon.al-03"));
    assert_eq!(failed_recon_control_id("Microsoft.Web/sites/write"), None);
}

#[test]
fn al06_abstains_when_the_granted_role_is_unknown() {
    let mut unknown = rbac(GAP_OUTSIDER, "", MON_11_KST);
    let out = run_al(&[unknown.clone(), unknown.clone()], &policy());
    let hits = of(&out, "fdai.mon.al-06");
    assert_eq!(hits.len(), 1, "one abstention per control, not per write");
    assert_eq!(hits[0].status, MandatoryEvaluationStatus::Abstained);
    assert!(has_ev(hits[0], "unproven_writes=2"));
    assert!(has_ev(hits[0], "abstain_reason=request_scalar_missing:role_definition_id"));

    unknown.caller = String::from("admin-day@example.invalid");
    assert!(of(&run_al(&[unknown], &policy()), "fdai.mon.al-06").is_empty(), "the approved change path stays silent");
    let reader = rbac(GAP_OUTSIDER, READER_ROLE_DEF_GUID, MON_11_KST);
    let p = MandatoryMonitoringPolicy { al06_alert_non_privileged_unallowlisted: false, ..policy() };
    assert!(of(&run_al(&[reader], &p), "fdai.mon.al-06").is_empty());
}

#[test]
fn al08_tells_a_new_account_from_an_update() {
    use MandatoryEvaluationStatus::{Abstained, Violated};
    let run = |caller: &str, is_new: bool, location: &str| {
        let mut e = ev("Microsoft.CognitiveServices/accounts/write", caller, MON_11_KST);
        e.is_new_resource = is_new;
        e.location = location.to_string();
        let out = run_al(&[e], &policy());
        of(&out, "fdai.mon.al-08").first().map(|f| (f.status, f.title_en.starts_with("New ")))
    };
    assert_eq!(run(GAP_OUTSIDER, true, "eastus"), Some((Violated, true)));
    assert_eq!(run(GAP_OUTSIDER, false, "eastus"), Some((Violated, false)));
    assert_eq!(run(GAP_OUTSIDER, true, ""), Some((Violated, true)));
    assert_eq!(run(GAP_OUTSIDER, false, "").map(|r| r.0), Some(Abstained));
    assert_eq!(run(GAP_CICD, false, ""), None);
    assert_eq!(run(GAP_OUTSIDER, false, "koreacentral"), None);
}

#[test]
fn al10_abstains_only_when_the_record_has_no_request_body() {
    use MandatoryEvaluationStatus::{Abstained, Violated};
    let high = MandatoryPriority::High;
    let medium = MandatoryPriority::Medium;
    for op in [
        "Microsoft.Network/networkSecurityGroups/write",
        "Microsoft.Network/networkSecurityGroups/securityRules/write",
        "Microsoft.Sql/servers/firewallRules/write",
        "Microsoft.KeyVault/vaults/write",
        "Microsoft.ContainerRegistry/registries/write",
        "Microsoft.ServiceBus/namespaces/write",
        "Microsoft.EventHub/namespaces/write",
    ] {
        let run = |edit: &dyn Fn(&mut MandatoryArmEvent)| single(&gap_findings("fdai.mon.al-10", op, GAP_OUTSIDER, |ev| edit(ev)));
        assert_eq!(run(&|_| {}), Some((Abstained, medium)), "{op}");
        // The body is there and names no exposure, for example a tag update.
        assert_eq!(
            run(&|ev| ev.request_scalars = request_scalars_from_body(op, &json!({"tags": {"env": "dev"}}))),
            None,
            "{op}"
        );
        assert!(request_scalars_from_body(op, &json!({})).is_empty());
        if op.contains("ContainerRegistry") || op.contains("namespaces") {
            assert_eq!(run(&|ev| ev.public_network_access = String::from("Enabled")), Some((Violated, high)), "{op}");
            assert_eq!(run(&|ev| ev.public_network_access = String::from("Disabled")), None, "{op}");
        }
        assert!(is_mandatory_activity_log_operation(op), "{op}");
    }
}

#[test]
fn al10_reads_rules_written_together_with_their_group() {
    let rule = |direction: &str, access: &str, prefix: &str, prefixes: &[&str]| {
        json!({"name": "r", "properties": {
            "direction": direction, "access": access,
            "sourceAddressPrefix": prefix, "sourceAddressPrefixes": prefixes,
        }})
    };
    let source = |rules: serde_json::Value| internet_open_nsg_source(&rules);
    let safe = rule("Inbound", "Allow", "10.0.0.0/8", &[]);
    assert_eq!(source(json!([safe, rule("Inbound", "Allow", "*", &[])])).as_deref(), Some("*"));
    assert_eq!(source(json!([rule("Inbound", "Allow", "", &["10.0.0.0/8", "0.0.0.0/0"])])).as_deref(), Some("0.0.0.0/0"));
    assert_eq!(source(json!([safe])), None);
    assert_eq!(source(json!([rule("Outbound", "Allow", "*", &[])])), None);
    assert_eq!(source(json!([rule("Inbound", "Deny", "*", &[])])), None);
    // Access of one rule must not combine with the source of another.
    assert_eq!(source(json!([rule("Inbound", "Deny", "*", &[]), safe])), None);
    assert_eq!(source(json!(null)), None);
}

#[test]
fn al14_treats_a_disabled_audit_category_as_disabled_logging() {
    let enabled = |logs: serde_json::Value| diagnostic_logs_enabled(&logs);
    let audit_off = json!({"category": "AuditEvent", "enabled": false});
    let audit_on = json!({"category": "AuditEvent", "enabled": true});
    let other_on = json!({"category": "AzurePolicyEvaluationDetails", "enabled": true});
    assert_eq!(enabled(json!([audit_off, other_on])), Some(false));
    assert_eq!(enabled(json!([audit_on, {"category": "Other", "enabled": false}])), Some(true));
    assert_eq!(enabled(json!([{"categoryGroup": "allLogs", "enabled": true}, audit_off])), Some(true));
    assert_eq!(enabled(json!([other_on])), Some(true));
    assert_eq!(enabled(json!([])), Some(false));
    assert_eq!(enabled(json!(null)), None);
}

fn extended(input: MandatoryMonitoringInput, p: &MandatoryMonitoringPolicy, control: &str) -> Vec<MandatoryControlFinding> {
    report(input, p).findings.into_iter().filter(|f| f.control_id == control).collect()
}

#[test]
fn ex02_alerts_on_failed_break_glass_attempts_only() {
    let p = MandatoryMonitoringPolicy { break_glass_accounts: vec![String::from("bg@example.invalid")], ..policy() };
    let run = |upn: &str, code: Option<i64>| {
        let rec = super::super::entra_signin_detector::EntraSignInRecord {
            timestamp_ms: MON_11_KST,
            user_principal_name: upn.to_string(),
            error_code: code,
            authentication_requirement: String::from("singleFactorAuthentication"),
            app_display_name: String::from("Azure Portal"),
            ..Default::default()
        };
        let input = MandatoryMonitoringInput { now_ms: MON_11_KST, entra_signins: vec![rec], ..Default::default() };
        extended(input, &p, "fdai.mon.ex-02").first().map(|f| f.evidence.clone())
    };
    let failed = run("BG@example.invalid", Some(50_126)).expect("failed break-glass attempt");
    assert!(failed.contains(&String::from("succeeded=false")));
    assert!(run("bg@example.invalid", Some(0)).expect("break-glass sign-in").contains(&String::from("succeeded=true")));
    assert!(run("user@example.invalid", Some(50_126)).is_none());
    assert!(run("user@example.invalid", Some(0)).is_some());
}

#[test]
fn ex04_keeps_every_destination_of_merged_findings() {
    let flow = |dest: &str| EgressFlowSample {
        timestamp_ms: MON_11_KST,
        source_resource_id: String::from("vm-1"),
        destination: dest.to_string(),
        telemetry_source: String::from("azure_firewall"),
        ..EgressFlowSample::default()
    };
    let input = MandatoryMonitoringInput {
        now_ms: MON_11_KST,
        egress_flow_samples: vec![flow("a.example.net"), flow("b.example.net"), flow("b.example.net")],
        ..Default::default()
    };
    let hits = extended(input, &policy(), "fdai.mon.ex-04");
    assert_eq!(hits.len(), 1);
    assert!(has_ev(&hits[0], "destination=a.example.net"));
    assert!(has_ev(&hits[0], "destination=b.example.net"));
    assert!(has_ev(&hits[0], "suppressed_duplicates=2"));
}

#[test]
fn ex04_leaves_microsoft_platform_calls_alone_but_finds_transfers_to_microsoft_hosted_addresses() {
    let policy = MandatoryMonitoringPolicy::default();
    let run = |dest: &str, bytes: u64, source: &str| {
        let flow = EgressFlowSample {
            timestamp_ms: MON_11_KST,
            source_resource_id: String::from("vm-1"),
            destination: dest.to_string(),
            bytes_sent: bytes,
            telemetry_source: source.to_string(),
            ..EgressFlowSample::default()
        };
        let input = MandatoryMonitoringInput { now_ms: MON_11_KST, egress_flow_samples: vec![flow], ..Default::default() };
        extended(input, &policy, "fdai.mon.ex-04").len()
    };
    for host in [
        "login.microsoftonline.com",
        "region.login.microsoft.com:443",
        "MANAGEMENT.azure.com",
        "mcr.microsoft.com",
        "region-shared.prod.warm.ingest.monitor.core.windows.net",
    ] {
        assert_eq!(run(host, 0, "azure_firewall"), 0, "{host}");
    }
    // The firewall log has no byte count, so an address that can belong to a customer is always found.
    for host in [
        "example.blob.core.windows.net",
        "example.azurewebsites.net",
        "example.vault.azure.net",
        "graph.microsoft.com",
        "microsoftonline.com",
        "mcr.microsoft.com.example.net",
        "evil-mcr.microsoft.com",
    ] {
        assert_eq!(run(host, 0, "azure_firewall"), 1, "{host}");
    }
    // A large transfer counts wherever it goes, and an unknown address counts at any size.
    assert_eq!(run("mcr.microsoft.com", policy.egress_high_volume_bytes, "vnet_flow_log"), 1);
    assert_eq!(run("203.0.113.9", 1, "vnet_flow_log"), 1);
}

#[test]
fn ex04_uses_the_same_microsoft_hosts_in_the_azure_query() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../infra/modules/observability/mandatory-scheduled-queries/main.tf");
    let text = std::fs::read_to_string(path).expect("scheduled query module");
    let list = text
        .split("microsoft_platform_hosts = [")
        .nth(1)
        .and_then(|rest| rest.split(']').next())
        .expect("host list");
    let hosts: Vec<&str> = list.split('"').skip(1).step_by(2).collect();
    assert_eq!(hosts, super::periodic_and_extended_rules::MICROSOFT_PLATFORM_HOSTS);
}

#[test]
fn ex07_matches_the_en_dash_operation_name() {
    let run = |op: &str| {
        let sp = EntraSpAuditEvent { timestamp_ms: MON_11_KST, operation: op.to_string(), ..Default::default() };
        let input = MandatoryMonitoringInput { now_ms: MON_11_KST, sp_audit_events: vec![sp], ..Default::default() };
        extended(input, &policy(), "fdai.mon.ex-07").len()
    };
    assert_eq!(run("Update application \u{2013} Certificates and secrets management "), 1);
    assert_eq!(run("Update application - Certificates and secrets management"), 1);
    assert_eq!(run("Update application"), 0);
}

#[test]
fn ex08_warmup_judges_external_ipv6_like_ipv4() {
    use MandatoryEvaluationStatus::{Abstained, Violated};
    let run = |ip: &str, mi: bool| {
        let sp = SpSignInSample { timestamp_ms: MON_11_KST, sp_id: String::from("sp-1"), source_ip: ip.to_string(), is_managed_identity: mi, ..Default::default() };
        let input = MandatoryMonitoringInput { now_ms: MON_11_KST, sp_signin_samples: vec![sp], ..Default::default() };
        single(&extended(input, &policy(), "fdai.mon.ex-08")).map(|r| r.0)
    };
    for ip in ["203.0.113.7", "2001:db8::7", "::ffff:203.0.113.7"] {
        assert_eq!(run(ip, false), Some(Violated), "{ip}");
        assert_eq!(run(ip, true), Some(Abstained), "{ip}");
    }
    for ip in ["10.0.0.4", "::1", "::", "fd00::4", "fe80::1", "::ffff:10.0.0.4", "", "not-an-ip"] {
        assert_eq!(run(ip, false), Some(Abstained), "{ip}");
    }
}

#[test]
fn ex09_allowlist_matches_the_caller_object_id() {
    let mut p = policy();
    p.allowed_kv_service_callers = vec![String::from("oid-1")];
    p.known_kv_callers.insert(String::from("kv-1"), BTreeSet::from([String::from("someone")]));
    let run = |oid: &str| {
        let mut sample = kv("kv-1", "deployer@example.invalid", 1, Some(30));
        sample.caller_object_id = oid.to_string();
        let input = MandatoryMonitoringInput { now_ms: MON_11_KST, kv_access_samples: vec![sample], ..Default::default() };
        extended(input, &p, "fdai.mon.ex-09").len()
    };
    assert_eq!(run("OID-1"), 0);
    assert_eq!(run("oid-2"), 1);
    assert_eq!(run(""), 1);
}

#[test]
fn a_silent_azure_diagnostics_table_abstains_key_vault_and_openai() {
    let input = MandatoryMonitoringInput {
        now_ms: MON_11_KST,
        telemetry_table_health: vec![TelemetryTableHealth { table_name: String::from("AzureDiagnostics"), ..Default::default() }],
        ..Default::default()
    };
    let r = report(input, &policy());
    for control in ["fdai.mon.ex-09", "fdai.mon.ex-10"] {
        assert_eq!(r.control_statuses[control], MandatoryEvaluationStatus::Abstained, "{control}");
    }
}

#[test]
fn an_unknown_request_is_never_reported_as_a_violation() {
    use MandatoryEvaluationStatus::{Abstained, Violated};
    let status = |cid: &str, e: MandatoryArmEvent| {
        of(&run_al(&[e], &policy()), cid).iter().map(|f| f.status).collect::<Vec<_>>()
    };
    let pricing = || ev("Microsoft.Security/pricings/write", GAP_OUTSIDER, MON_11_KST);
    let basic = || ev("Microsoft.Web/sites/basicPublishingCredentialsPolicies/write", GAP_OUTSIDER, MON_11_KST);
    assert_eq!(status("fdai.mon.al-17", pricing()), vec![Abstained]);
    assert_eq!(status("fdai.mon.al-17", MandatoryArmEvent { pricing_tier: String::from("Free"), ..pricing() }), vec![Violated]);
    assert_eq!(status("fdai.mon.al-18", basic()), vec![Abstained]);
    assert_eq!(status("fdai.mon.al-18", MandatoryArmEvent { allow_basic_auth: Some(true), ..basic() }), vec![Violated]);
    assert_eq!(status("fdai.mon.al-20", deploy("", None, "")), vec![Abstained]);
    // One known value is enough to see that the deployment is not an approved one.
    assert_eq!(status("fdai.mon.al-20", deploy("", Some(10), "")), vec![Violated]);
    assert_eq!(status("fdai.mon.al-20", deploy("unlisted-model", None, "")), vec![Violated]);
}

#[test]
fn a_region_read_from_the_account_does_not_prove_its_network_settings() {
    let mut e = ev("Microsoft.CognitiveServices/accounts/write", GAP_OUTSIDER, MON_11_KST);
    e.location = String::from("eastus");
    e.request_scalars.insert(String::from(REQ_READ_FROM_RESOURCE), String::from("true"));
    let out = run_al(&[e], &policy());
    assert_eq!(of(&out, "fdai.mon.al-08")[0].status, MandatoryEvaluationStatus::Violated);
    assert_eq!(of(&out, "fdai.mon.al-10")[0].status, MandatoryEvaluationStatus::Abstained);
}
