// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Fires / stays quiet / missing-evidence tests for the extended controls (`al-22`..`al-32`,
//! `ex-12`..`ex-15`) and their interaction with the core rules.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use serde_json::json;

use super::*;

const T0: i64 = 1_780_279_200_000; // 2026-06-01 11:00 KST (Monday, business hours)
const SUB: &str = "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg";
const CICD: &str = "sp-cicd@example.invalid";
const KEY_CALLER: &str = "sp-keys@example.invalid";
const BACKUP: &str = "sp-backup@example.invalid";
const GPU_TEAM: &str = "gpu-team@example.invalid";
const ROGUE: &str = "rogue@example.invalid";

fn policy() -> MandatoryMonitoringPolicy {
    MandatoryMonitoringPolicy {
        cicd_principals: vec![String::from(CICD)],
        allowed_key_callers: vec![String::from(KEY_CALLER)],
        allowed_disk_export_callers: vec![String::from(BACKUP)],
        approved_high_cost_compute_callers: vec![String::from(GPU_TEAM)],
        ..MandatoryMonitoringPolicy::default()
    }
}

fn ev(op: &str, caller: &str, scalars: &[(&str, &str)]) -> MandatoryArmEvent {
    MandatoryArmEvent {
        timestamp_ms: T0,
        subscription_id: String::from("00000000-0000-0000-0000-000000000001"),
        caller: caller.to_string(),
        caller_ip: String::from("203.0.113.7"),
        operation: op.to_string(),
        resource_id: format!("{SUB}/providers/x/y/target"),
        status: String::from("Succeeded"),
        request_scalars: scalars
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect(),
        ..MandatoryArmEvent::default()
    }
}

fn run(arm_events: Vec<MandatoryArmEvent>) -> MandatoryMonitoringReport {
    run_with(arm_events, &policy())
}

fn run_with(
    arm_events: Vec<MandatoryArmEvent>,
    policy: &MandatoryMonitoringPolicy,
) -> MandatoryMonitoringReport {
    evaluate_mandatory_monitoring(
        &MandatoryMonitoringInput {
            now_ms: T0,
            arm_events,
            ..MandatoryMonitoringInput::default()
        },
        policy,
    )
}

fn status(r: &MandatoryMonitoringReport, cid: &str) -> MandatoryEvaluationStatus {
    r.control_statuses[&format!("fdai.mon.{cid}")]
}

fn findings<'a>(r: &'a MandatoryMonitoringReport, cid: &str) -> Vec<&'a MandatoryControlFinding> {
    let id = format!("fdai.mon.{cid}");
    r.findings.iter().filter(|f| f.control_id == id).collect()
}

use MandatoryEvaluationStatus::{Abstained, Compliant, Unobserved, Violated};

// ---------------------------------------------------------------- Always rules

/// (control, operation, exempt caller if any). Every "always" operation in the catalog.
const ALWAYS: &[(&str, &str, Option<&str>)] = &[
    ("al-22", "Microsoft.Compute/disks/beginGetAccess/action", Some(BACKUP)),
    ("al-22", "Microsoft.Compute/snapshots/beginGetAccess/action", Some(BACKUP)),
    ("al-22", "Microsoft.Compute/restorePointCollections/restorePoints/retrieveSasUris/action", Some(BACKUP)),
    ("al-23", "Microsoft.ContainerService/managedClusters/listClusterAdminCredential/action", Some(CICD)),
    ("al-23", "Microsoft.ContainerService/managedClusters/accessProfiles/listCredential/action", Some(CICD)),
    ("al-23", "Microsoft.ContainerService/managedClusters/runCommand/action", Some(CICD)),
    ("al-23", "Microsoft.ContainerInstance/containerGroups/containers/exec/action", Some(CICD)),
    ("al-24", "Microsoft.RecoveryServices/vaults/delete", None),
    ("al-24", "Microsoft.RecoveryServices/vaults/backupFabrics/protectionContainers/protectedItems/delete", None),
    ("al-24", "Microsoft.DataProtection/backupVaults/delete", None),
    ("al-24", "Microsoft.DataProtection/backupVaults/backupInstances/delete", None),
    ("al-25", "Microsoft.KeyVault/vaults/accessPolicies/write", Some(CICD)),
    ("al-25", "Microsoft.KeyVault/vaults/delete", None),
    ("al-25", "Microsoft.KeyVault/locations/deletedVaults/purge/action", None),
    ("al-25", "Microsoft.KeyVault/managedHSMs/delete", None),
    ("al-26", "Microsoft.ManagedIdentity/userAssignedIdentities/federatedIdentityCredentials/write", Some(CICD)),
    ("al-27", "Microsoft.ManagedServices/registrationAssignments/write", None),
    ("al-27", "Microsoft.ManagedServices/registrationDefinitions/write", None),
    ("al-28", "Microsoft.Automation/automationAccounts/runbooks/write", Some(CICD)),
    ("al-28", "Microsoft.Automation/automationAccounts/runbooks/publish/action", Some(CICD)),
    ("al-28", "Microsoft.Automation/automationAccounts/webhooks/write", Some(CICD)),
    ("al-28", "Microsoft.Resources/deploymentScripts/write", Some(CICD)),
    ("al-29", "Microsoft.DocumentDB/databaseAccounts/listKeys/action", Some(KEY_CALLER)),
    ("al-29", "Microsoft.DocumentDB/databaseAccounts/regenerateKey/action", Some(CICD)),
    ("al-29", "Microsoft.Cache/redis/listKeys/action", Some(KEY_CALLER)),
    ("al-29", "Microsoft.ServiceBus/namespaces/authorizationRules/listKeys/action", Some(CICD)),
    ("al-29", "Microsoft.ServiceBus/namespaces/queues/authorizationRules/listKeys/action", Some(CICD)),
    ("al-29", "Microsoft.EventHub/namespaces/authorizationRules/listKeys/action", Some(KEY_CALLER)),
    ("al-29", "Microsoft.EventHub/namespaces/eventhubs/authorizationRules/listKeys/action", Some(KEY_CALLER)),
    ("al-29", "Microsoft.ContainerRegistry/registries/listCredentials/action", Some(KEY_CALLER)),
    ("al-30", "Microsoft.Network/applicationGatewayWebApplicationFirewallPolicies/delete", None),
    ("al-30", "Microsoft.Network/frontDoorWebApplicationFirewallPolicies/delete", None),
    ("al-30", "Microsoft.Network/azureFirewalls/delete", None),
    ("al-30", "Microsoft.Network/firewallPolicies/delete", None),
    ("al-32", "Microsoft.OperationalInsights/workspaces/delete", None),
    ("al-32", "Microsoft.OperationalInsights/workspaces/purge/action", None),
    ("al-32", "Microsoft.Insights/dataCollectionRules/delete", None),
    ("al-32", "Microsoft.Insights/dataCollectionRuleAssociations/delete", None),
];

#[test]
fn always_rules_fire_for_rogue_callers_in_any_casing() {
    for (cid, op, _) in ALWAYS {
        for casing in [(*op).to_string(), op.to_uppercase(), op.to_lowercase()] {
            assert!(
                is_mandatory_activity_log_operation(&casing),
                "{casing} must be collected"
            );
            let r = run(vec![ev(&casing, ROGUE, &[])]);
            assert_eq!(status(&r, cid), Violated, "{cid} {casing}");
            let f = findings(&r, cid);
            assert_eq!(f.len(), 1, "{cid} {casing}");
            assert_eq!(f[0].actor, ROGUE);
            assert!(!f[0].title_ko.is_empty() && !f[0].title_en.is_empty());
            let medium = matches!(*cid, "al-28" | "al-29");
            assert_eq!(
                f[0].priority == MandatoryPriority::Medium,
                medium,
                "{cid} priority"
            );
        }
    }
}

#[test]
fn allowlists_exempt_only_the_stated_callers() {
    for (cid, op, exempt) in ALWAYS {
        // Destructive and Lighthouse operations have no allowlist at all.
        for caller in [CICD, KEY_CALLER, BACKUP, GPU_TEAM] {
            let expected = match (*cid, exempt.is_some()) {
                (_, false) => Violated,
                ("al-22", _) if caller == BACKUP => Compliant,
                ("al-29", _) if caller == KEY_CALLER || caller == CICD => Compliant,
                ("al-22" | "al-29", _) => Violated,
                _ if caller == CICD => Compliant,
                _ => Violated,
            };
            let r = run(vec![ev(op, &caller.to_uppercase(), &[])]);
            assert_eq!(status(&r, cid), expected, "{cid} {op} as {caller}");
        }
    }
}

#[test]
fn failed_canceled_and_non_terminal_events_never_violate() {
    for st in [
        "Failed",
        "Failure",
        "Denied",
        "Started",
        "Start",
        "Accepted",
        "Accept",
        "Canceled",
        "Cancelled",
    ] {
        for (cid, op, _) in ALWAYS {
            let r = run(vec![MandatoryArmEvent {
                status: String::from(st),
                ..ev(op, ROGUE, &[])
            }]);
            assert_eq!(status(&r, cid), Compliant, "{cid} {op} status {st}");
        }
        let r = run(vec![MandatoryArmEvent {
            status: String::from(st),
            ..ev(
                "Microsoft.Compute/virtualMachines/write",
                ROGUE,
                &[(REQ_VM_SIZE, "Standard_NC6")],
            )
        }]);
        assert_eq!(status(&r, "al-31"), Compliant, "al-31 status {st}");
    }
}

#[test]
fn async_lifecycle_records_produce_one_finding() {
    let op = "Microsoft.KeyVault/locations/deletedVaults/purge/action";
    let events = ["Start", "Accept", "Success"]
        .iter()
        .enumerate()
        .map(|(i, st)| MandatoryArmEvent {
            status: (*st).to_string(),
            timestamp_ms: T0 + i as i64 * 1_000,
            ..ev(op, ROGUE, &[])
        })
        .collect();
    let r = run(events);
    assert_eq!(findings(&r, "al-25").len(), 1);
    assert_eq!(r.suppressed_duplicate_count, 0);
}

#[test]
fn similar_operations_do_not_match() {
    for op in [
        "Microsoft.KeyVault/vaults/secrets/delete",
        "Microsoft.RecoveryServices/vaults/usages/read",
        "Microsoft.ContainerService/managedClusters/listClusterUserCredential/action",
        "Microsoft.Compute/disks/endGetAccess/action",
        "Microsoft.OperationalInsights/workspaces/savedSearches/delete",
        "Microsoft.Network/firewallPolicies/ruleCollectionGroups/write",
        "Contoso.Fake-microsoft.keyvault/vaults/delete",
    ] {
        let r = run(vec![ev(op, ROGUE, &[])]);
        for cid in MANDATORY_EXTENDED_CONTROL_IDS {
            assert_ne!(
                r.control_statuses[cid], Violated,
                "{op} must not trigger {cid}"
            );
        }
    }
    // Extension resources recorded below their parent provider still match.
    let nested = "Microsoft.Compute/virtualMachines/providers/Microsoft.Insights/dataCollectionRuleAssociations/delete";
    assert_eq!(
        status(&run(vec![ev(nested, ROGUE, &[])]), "al-32"),
        Violated
    );
}

#[test]
fn al26_reports_issuer_and_subject_when_present() {
    let op = "Microsoft.ManagedIdentity/userAssignedIdentities/federatedIdentityCredentials/write";
    let r = run(vec![ev(
        op,
        ROGUE,
        &[
            (REQ_FEDERATED_ISSUER, "https://token.example.invalid"),
            (
                REQ_FEDERATED_SUBJECT,
                "repo:example/app:ref:refs/heads/main",
            ),
        ],
    )]);
    let e = &findings(&r, "al-26")[0].evidence;
    assert!(e.contains(&String::from(
        "federated_issuer=https://token.example.invalid"
    )));
    assert!(e.iter().any(|x| x.starts_with("federated_subject=repo:")));
    // Missing issuer still violates (the operation is the violation) without invented evidence.
    let bare = run(vec![ev(op, ROGUE, &[])]);
    assert!(!findings(&bare, "al-26")[0]
        .evidence
        .iter()
        .any(|x| x.starts_with("federated_")));
}

// ---------------------------------------------------------------- Conditional rules

/// (control, operation, violating scalar, benign scalar)
type ConditionalCase = (
    &'static str,
    &'static str,
    (&'static str, &'static str),
    (&'static str, &'static str),
);
const CONDITIONAL: &[ConditionalCase] = &[
    (
        "al-24",
        "Microsoft.RecoveryServices/vaults/backupconfig/write",
        (REQ_SOFT_DELETE_STATE, "Disabled"),
        (REQ_SOFT_DELETE_STATE, "Enabled"),
    ),
    (
        "al-24",
        "Microsoft.RecoveryServices/vaults/write",
        (REQ_SOFT_DELETE_STATE, "disabled"),
        (REQ_SOFT_DELETE_STATE, "AlwaysON"),
    ),
    (
        "al-24",
        "Microsoft.DataProtection/backupVaults/write",
        (REQ_SOFT_DELETE_STATE, "Off"),
        (REQ_SOFT_DELETE_STATE, "On"),
    ),
    (
        "al-30",
        "Microsoft.Network/applicationGatewayWebApplicationFirewallPolicies/write",
        (REQ_WAF_MODE, "Detection"),
        (REQ_WAF_MODE, "Prevention"),
    ),
    (
        "al-30",
        "Microsoft.Network/frontDoorWebApplicationFirewallPolicies/write",
        (REQ_WAF_STATE, "Disabled"),
        (REQ_WAF_STATE, "Enabled"),
    ),
    (
        "al-30",
        "Microsoft.Network/firewallPolicies/write",
        (REQ_THREAT_INTEL_MODE, "Off"),
        (REQ_THREAT_INTEL_MODE, "Alert"),
    ),
    (
        "al-31",
        "Microsoft.Compute/virtualMachines/write",
        (REQ_VM_SIZE, "Standard_ND96asr_v4"),
        (REQ_VM_SIZE, "Standard_D4s_v5"),
    ),
    (
        "al-31",
        "Microsoft.Compute/virtualMachineScaleSets/write",
        (REQ_VM_SIZE, "standard_m128s"),
        (REQ_VM_SIZE, "Standard_B2ms"),
    ),
    (
        "al-31",
        "Microsoft.ContainerService/managedClusters/agentPools/write",
        (REQ_VM_SIZE, "STANDARD_HB120rs_v3"),
        (REQ_VM_SIZE, "Standard_E4s_v5"),
    ),
    (
        "al-32",
        "Microsoft.OperationalInsights/workspaces/write",
        (REQ_RETENTION_IN_DAYS, "7"),
        (REQ_RETENTION_IN_DAYS, "90"),
    ),
    (
        "al-32",
        "Microsoft.OperationalInsights/workspaces/tables/write",
        (REQ_RETENTION_IN_DAYS, "4"),
        (REQ_RETENTION_IN_DAYS, "30"),
    ),
];

#[test]
fn conditional_rules_need_a_deciding_scalar() {
    for (cid, op, bad, good) in CONDITIONAL {
        assert!(
            is_mandatory_activity_log_operation(op),
            "{op} must be collected"
        );
        let hit = run(vec![ev(op, ROGUE, &[*bad])]);
        assert_eq!(status(&hit, cid), Violated, "{cid} {op} {bad:?}");
        assert!(
            !findings(&hit, cid)[0].direct_azure_alert_sms,
            "conditional rules never page natively"
        );
        assert_eq!(
            status(&run(vec![ev(op, ROGUE, &[*good])]), cid),
            Compliant,
            "{cid} {op} {good:?}"
        );

        // Missing, blank, and unrelated scalars: abstain with a reason, never violate or pass.
        for scalars in [
            vec![],
            vec![(bad.0, "  ")],
            vec![(REQ_ACR_ADMIN_ENABLED, "true")],
        ] {
            let r = run(vec![ev(op, ROGUE, &scalars)]);
            assert_eq!(status(&r, cid), Abstained, "{cid} {op} {scalars:?}");
            let f = findings(&r, cid);
            assert_eq!(f.len(), 1);
            assert!(f[0]
                .evidence
                .iter()
                .any(|e| e.starts_with("abstain_reason=request_scalar_missing")));
            assert_eq!(r.violated_count, 0);
        }
    }
}

#[test]
fn unknown_scalar_values_abstain_instead_of_passing() {
    for (cid, op, scalar) in [
        (
            "al-24",
            "Microsoft.RecoveryServices/vaults/write",
            (REQ_SOFT_DELETE_STATE, "Invalid"),
        ),
        (
            "al-30",
            "Microsoft.Network/firewallPolicies/write",
            (REQ_THREAT_INTEL_MODE, "NewMode"),
        ),
        (
            "al-32",
            "Microsoft.OperationalInsights/workspaces/write",
            (REQ_RETENTION_IN_DAYS, "many"),
        ),
    ] {
        assert_eq!(
            status(&run(vec![ev(op, ROGUE, &[scalar])]), cid),
            Abstained,
            "{cid}"
        );
    }
}

#[test]
fn waf_violation_wins_over_a_benign_sibling_scalar() {
    let op = "Microsoft.Network/applicationGatewayWebApplicationFirewallPolicies/write";
    let r = run(vec![ev(
        op,
        ROGUE,
        &[(REQ_WAF_MODE, "Prevention"), (REQ_WAF_STATE, "Disabled")],
    )]);
    assert_eq!(status(&r, "al-30"), Violated);
}

#[test]
fn unproven_writes_collapse_into_one_abstention_and_never_hide_a_violation() {
    let op = "Microsoft.Compute/virtualMachines/write";
    let mut events: Vec<_> = (0..50)
        .map(|i| MandatoryArmEvent {
            resource_id: format!("{SUB}/providers/Microsoft.Compute/virtualMachines/vm-{i}"),
            caller: format!("user-{i}@example.invalid"),
            timestamp_ms: T0 + i,
            ..ev(op, ROGUE, &[])
        })
        .collect();
    let r = run(events.clone());
    let f = findings(&r, "al-31");
    assert_eq!(f.len(), 1);
    assert!(f[0].evidence.contains(&String::from("unproven_writes=50")));
    // Points at the newest event so per-batch filtering keeps it.
    assert_eq!(
        (f[0].event_time_ms, f[0].actor.as_str()),
        (T0 + 49, "user-49@example.invalid")
    );

    events.push(ev(op, ROGUE, &[(REQ_VM_SIZE, "Standard_NV36ads_A10_v5")]));
    assert_eq!(status(&run(events), "al-31"), Violated);
}

#[test]
fn al31_respects_approved_callers_and_custom_or_blank_prefixes() {
    let op = "Microsoft.Compute/virtualMachines/write";
    let gpu = [(REQ_VM_SIZE, "Standard_NC24ads_A100_v4")];
    assert_eq!(
        status(&run(vec![ev(op, GPU_TEAM, &gpu)]), "al-31"),
        Compliant
    );
    // An approved caller cannot violate, so its missing size is not an evidence gap.
    assert_eq!(
        status(&run(vec![ev(op, GPU_TEAM, &[])]), "al-31"),
        Compliant
    );
    // CI/CD is not an approved high-cost caller by itself.
    assert_eq!(status(&run(vec![ev(op, CICD, &gpu)]), "al-31"), Violated);

    let custom = MandatoryMonitoringPolicy {
        high_cost_vm_size_prefixes: vec![String::from(" Standard_E "), String::new()],
        ..policy()
    };
    assert_eq!(
        status(&run_with(vec![ev(op, ROGUE, &gpu)], &custom), "al-31"),
        Compliant
    );
    let e4 = [(REQ_VM_SIZE, "standard_e4s_v5")];
    assert_eq!(
        status(&run_with(vec![ev(op, ROGUE, &e4)], &custom), "al-31"),
        Violated
    );
    // Blank configuration must neither match everything nor silently disable the control.
    for blank in [vec![], vec![String::from(" ")]] {
        let p = MandatoryMonitoringPolicy {
            high_cost_vm_size_prefixes: blank,
            ..policy()
        };
        assert_eq!(
            status(&run_with(vec![ev(op, ROGUE, &gpu)], &p), "al-31"),
            Violated
        );
        assert_eq!(
            status(&run_with(vec![ev(op, ROGUE, &e4)], &p), "al-31"),
            Compliant
        );
    }
}

#[test]
fn al32_retention_boundaries() {
    let op = "Microsoft.OperationalInsights/workspaces/write";
    for (days, expected) in [
        ("0", Compliant),
        ("-1", Compliant),
        ("1", Violated),
        ("29", Violated),
        ("30", Compliant),
        ("730", Compliant),
    ] {
        let e = vec![ev(op, ROGUE, &[(REQ_RETENTION_IN_DAYS, days)])];
        assert_eq!(
            status(&run(e.clone()), "al-32"),
            expected,
            "retention {days}"
        );
        let zero = MandatoryMonitoringPolicy {
            min_log_retention_days: 0,
            ..policy()
        };
        assert_eq!(
            status(&run_with(e, &zero), "al-32"),
            expected,
            "0 uses the default, retention {days}"
        );
    }
    let strict = MandatoryMonitoringPolicy {
        min_log_retention_days: 90,
        ..policy()
    };
    let r = run_with(
        vec![ev(op, ROGUE, &[(REQ_RETENTION_IN_DAYS, "30")])],
        &strict,
    );
    assert_eq!(status(&r, "al-32"), Violated);
}

// ---------------------------------------------------------------- ex-12 mass deletion

fn delete_at(i: usize, caller: &str, ts: i64) -> MandatoryArmEvent {
    MandatoryArmEvent {
        timestamp_ms: ts,
        resource_id: format!("{SUB}/providers/Microsoft.Compute/disks/d-{i}"),
        ..ev("Microsoft.Compute/disks/delete", caller, &[])
    }
}

#[test]
fn ex12_threshold_is_twenty_distinct_resources() {
    let nineteen: Vec<_> = (0..19)
        .map(|i| delete_at(i, ROGUE, T0 + i as i64))
        .collect();
    assert_eq!(status(&run(nineteen.clone()), "ex-12"), Compliant);

    let mut twenty = nineteen.clone();
    twenty.push(delete_at(19, ROGUE, T0 + 100));
    let r = run(twenty);
    let f = findings(&r, "ex-12");
    assert_eq!(f.len(), 1, "one finding per caller");
    assert_eq!(f[0].event_time_ms, T0 + 100);
    assert!(f[0]
        .evidence
        .contains(&String::from("distinct_deletes_10m=20")));

    // Repeated events for one resource (any casing, trailing slash) are one deletion.
    let mut dupes = nineteen;
    for i in 0..10 {
        let mut d = delete_at(0, ROGUE, T0 + 200 + i);
        d.resource_id = format!("{}/", d.resource_id.to_uppercase());
        dupes.push(d);
    }
    assert_eq!(status(&run(dupes), "ex-12"), Compliant);
}

#[test]
fn ex12_window_edge_is_ten_minutes_inclusive_and_rolls() {
    let burst = |last_ts: i64| {
        let mut v: Vec<_> = (1..20).map(|i| delete_at(i, ROGUE, last_ts)).collect();
        v.push(delete_at(0, ROGUE, T0));
        v
    };
    assert_eq!(status(&run(burst(T0 + TEN_MINUTES_MS)), "ex-12"), Violated);
    assert_eq!(
        status(&run(burst(T0 + TEN_MINUTES_MS + 1)), "ex-12"),
        Compliant
    );

    // A burst that straddles any fixed 10-minute bucket is still found, and slow deletion is not.
    let straddle: Vec<_> = (0..20)
        .map(|i| delete_at(i, ROGUE, T0 + 420_000 + i as i64 * 20_000))
        .collect();
    assert_eq!(status(&run(straddle), "ex-12"), Violated);
    let slow: Vec<_> = (0..60)
        .map(|i| delete_at(i, ROGUE, T0 + i as i64 * 60_000))
        .collect();
    assert_eq!(status(&run(slow), "ex-12"), Compliant);
}

#[test]
fn ex12_counts_each_caller_separately_and_only_success() {
    let split: Vec<_> = (0..38)
        .map(|i| delete_at(i, if i % 2 == 0 { ROGUE } else { CICD }, T0 + i as i64))
        .collect();
    assert_eq!(
        status(&run(split), "ex-12"),
        Compliant,
        "19 + 19 is not mass deletion by one caller"
    );

    let both: Vec<_> = (0..40)
        .map(|i| {
            let caller = if i % 2 == 0 {
                ROGUE.to_uppercase()
            } else {
                CICD.to_string()
            };
            delete_at(i, &caller, T0 + i as i64)
        })
        .collect();
    assert_eq!(findings(&run(both), "ex-12").len(), 2);

    for st in ["Failed", "Started", "Accepted", "Canceled"] {
        let v = (0..30)
            .map(|i| MandatoryArmEvent {
                status: String::from(st),
                ..delete_at(i, ROGUE, T0)
            })
            .collect();
        assert_eq!(status(&run(v), "ex-12"), Compliant, "{st}");
    }
}

#[test]
fn ex12_reports_every_run_of_deletions_and_abstains_without_attribution() {
    let mut v: Vec<_> = (0..20)
        .map(|i| delete_at(i, ROGUE, T0 + i as i64))
        .collect();
    v.extend((100..125).map(|i| delete_at(i, ROGUE, T0 + 1_800_000 + i as i64)));
    v.reverse(); // input order must not matter
    let r = run(v);
    let f = findings(&r, "ex-12");
    // The past can be read after the present, so an earlier run counts as well.
    assert_eq!(f.iter().map(|f| f.event_time_ms).collect::<Vec<_>>(), [T0 + 19, T0 + 1_800_124]);
    assert!(f[1]
        .evidence
        .contains(&String::from("distinct_deletes_10m=25")));

    let anonymous = |n: usize| (0..n).map(|i| delete_at(i, " ", T0)).collect::<Vec<_>>();
    assert_eq!(status(&run(anonymous(20)), "ex-12"), Abstained);
    assert_eq!(status(&run(anonymous(19)), "ex-12"), Compliant);
    let no_status: Vec<_> = (0..20)
        .map(|i| MandatoryArmEvent {
            status: String::new(),
            ..delete_at(i, ROGUE, T0)
        })
        .collect();
    assert_eq!(status(&run(no_status), "ex-12"), Abstained);

    let p = MandatoryMonitoringPolicy {
        mass_delete_threshold_10m: 0,
        ..policy()
    };
    let one = vec![delete_at(0, ROGUE, T0)];
    assert_eq!(
        status(&run_with(one, &p), "ex-12"),
        Compliant,
        "0 uses the default threshold"
    );
}

// ---------------------------------------------------------------- Overlaps with core rules

#[test]
fn extended_and_core_rules_do_not_double_report_one_event() {
    // One lookup by a rogue caller: al-29 only (ex-03 needs correlation).
    let op = "Microsoft.DocumentDB/databaseAccounts/listKeys/action";
    let r = run(vec![ev(op, ROGUE, &[])]);
    assert_eq!(
        (status(&r, "al-29"), status(&r, "ex-03")),
        (Violated, Compliant)
    );
    assert_eq!(status(&r, "al-21"), Compliant);

    // Repeated enumeration across providers, including ACR, correlates in ex-03.
    let r = run(vec![
        ev(op, ROGUE, &[]),
        MandatoryArmEvent {
            timestamp_ms: T0 + 1,
            ..ev("Microsoft.Cache/redis/listKeys/action", ROGUE, &[])
        },
        MandatoryArmEvent {
            timestamp_ms: T0 + 2,
            ..ev(
                "Microsoft.ContainerRegistry/registries/listCredentials/action",
                ROGUE,
                &[],
            )
        },
    ]);
    assert_eq!(status(&r, "ex-03"), Violated);

    // Key Vault create/update stays with al-10; access policy and delete stay with al-25.
    let r = run(vec![ev(
        "Microsoft.KeyVault/vaults/accessPolicies/write",
        ROGUE,
        &[],
    )]);
    assert_eq!(
        (status(&r, "al-25"), status(&r, "al-10")),
        (Violated, Compliant)
    );
    // AKS run command is not the VM run command control.
    let r = run(vec![ev(
        "Microsoft.ContainerService/managedClusters/runCommand/action",
        ROGUE,
        &[],
    )]);
    assert_eq!(
        (status(&r, "al-23"), status(&r, "al-07")),
        (Violated, Compliant)
    );
    // Data collection rules are al-32, not al-14.
    let r = run(vec![ev(
        "Microsoft.Insights/dataCollectionRules/delete",
        ROGUE,
        &[],
    )]);
    assert_eq!(
        (status(&r, "al-32"), status(&r, "al-14")),
        (Violated, Compliant)
    );
}

#[test]
fn duplicate_findings_merge_but_keep_every_operation() {
    let mut second = ev(
        "Microsoft.OperationalInsights/workspaces/delete",
        ROGUE,
        &[],
    );
    second.timestamp_ms = T0 + 5_000;
    let purge = "Microsoft.OperationalInsights/workspaces/purge/action";
    let r = run(vec![ev(purge, ROGUE, &[]), ev(purge, ROGUE, &[]), second]);
    let f = findings(&r, "al-32");
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].event_time_ms, T0 + 5_000);
    assert_eq!(
        f[0].evidence
            .iter()
            .filter(|e| e.starts_with("op="))
            .count(),
        2
    );
    assert!(f[0]
        .evidence
        .contains(&String::from("suppressed_duplicates=2")));
}

#[test]
fn repeated_denied_attempts_are_recon_on_the_right_control() {
    let denied = |op: &str, n: i64| -> Vec<MandatoryArmEvent> {
        (0..n)
            .map(|i| MandatoryArmEvent {
                status: String::from("Failed"),
                timestamp_ms: T0 + i,
                ..ev(op, ROGUE, &[])
            })
            .collect()
    };
    for (cid, op) in [
        ("al-22", "Microsoft.Compute/disks/beginGetAccess/action"),
        (
            "al-23",
            "Microsoft.ContainerService/managedClusters/runCommand/action",
        ),
        ("al-24", "Microsoft.RecoveryServices/vaults/delete"),
        (
            "al-25",
            "Microsoft.KeyVault/locations/deletedVaults/purge/action",
        ),
        (
            "al-27",
            "Microsoft.ManagedServices/registrationAssignments/write",
        ),
        (
            "al-29",
            "Microsoft.ContainerRegistry/registries/listCredentials/action",
        ),
        (
            "al-07",
            "Microsoft.Compute/virtualMachines/runCommand/action",
        ),
    ] {
        let r = run(denied(op, 3));
        let f = findings(&r, cid);
        assert_eq!(f.len(), 1, "{cid}");
        assert!(f[0]
            .evidence
            .contains(&String::from("recon_failed_attempts_10m=3")));
        assert_eq!(
            status(&run(denied(op, 2)), cid),
            Compliant,
            "{cid} below threshold"
        );
    }
    // Ordinary failing writes are not reconnaissance.
    for op in [
        "Microsoft.Compute/virtualMachines/write",
        "Microsoft.Resources/deploymentScripts/write",
    ] {
        assert_eq!(run(denied(op, 5)).violated_count, 0, "{op}");
    }
}

#[test]
fn al10_flags_public_blob_access_only_on_storage_accounts() {
    let on = [(REQ_ALLOW_BLOB_PUBLIC_ACCESS, "True")];
    let storage = "Microsoft.Storage/storageAccounts/write";
    assert_eq!(
        status(&run(vec![ev(storage, ROGUE, &on)]), "al-10"),
        Violated
    );
    let off = [(REQ_ALLOW_BLOB_PUBLIC_ACCESS, "false")];
    assert_eq!(
        status(&run(vec![ev(storage, ROGUE, &off)]), "al-10"),
        Compliant
    );
    assert_eq!(
        status(
            &run(vec![ev(storage, ROGUE, &[(REQ_BODY_PRESENT, "true")])]),
            "al-10"
        ),
        Compliant
    );
    assert_eq!(
        status(&run(vec![ev(storage, ROGUE, &[])]), "al-10"),
        Abstained,
        "a record without its request body proves nothing"
    );
    assert_eq!(
        status(
            &run(vec![ev("Microsoft.Sql/servers/write", ROGUE, &on)]),
            "al-10"
        ),
        Compliant
    );
}

// ---------------------------------------------------------------- Entra directory controls

fn audit(op: &str, actor: &str, target: &str, role: &str) -> EntraDirectoryAuditEvent {
    EntraDirectoryAuditEvent {
        timestamp_ms: T0,
        operation: op.to_string(),
        result: String::from("success"),
        actor: actor.to_string(),
        actor_ip: String::from("203.0.113.7"),
        target_id: String::from("00000000-0000-0000-0000-0000000000aa"),
        target_name: target.to_string(),
        role_name: role.to_string(),
        ..EntraDirectoryAuditEvent::default()
    }
}

fn run_audit(entra_directory_events: Vec<EntraDirectoryAuditEvent>) -> MandatoryMonitoringReport {
    evaluate_mandatory_monitoring(
        &MandatoryMonitoringInput {
            now_ms: T0,
            entra_directory_events,
            ..MandatoryMonitoringInput::default()
        },
        &policy(),
    )
}

const ADMIN: &str = "admin@example.invalid";
const USER: &str = "user@example.invalid";

#[test]
fn ex13_flags_privileged_role_grants() {
    for op in [
        "Add member to role",
        "Add eligible member to role",
        "Add scoped member to role",
        "Add member to role in PIM completed (permanent)",
        "ADD ELIGIBLE MEMBER TO ROLE IN PIM COMPLETED (TIMEBOUND)",
        "Add member to role outside of PIM (permanent)",
    ] {
        for role in [
            "Global Administrator",
            "\"global administrator\"",
            "Company Administrator",
        ] {
            let r = run_audit(vec![audit(op, ADMIN, USER, role)]);
            assert_eq!(status(&r, "ex-13"), Violated, "{op} {role}");
            assert!(findings(&r, "ex-13")[0]
                .target_resource
                .contains("global administrator"));
        }
        assert_eq!(
            status(
                &run_audit(vec![audit(op, ADMIN, USER, "Directory Readers")]),
                "ex-13"
            ),
            Compliant
        );
        for missing in ["", "  ", "\"\"", "62e90394-69f5-4237-9190-012177145e10"] {
            let r = run_audit(vec![audit(op, ADMIN, USER, missing)]);
            assert_eq!(status(&r, "ex-13"), Abstained, "{op} role {missing:?}");
            assert!(findings(&r, "ex-13")[0]
                .evidence
                .contains(&String::from("abstain_reason=role_name_missing")));
        }
    }
}

#[test]
fn ex13_ignores_removals_pim_lifecycle_and_failures() {
    for op in [
        "Remove member from role",
        "Remove eligible member from role",
        "Remove add member to role request",
        "Add member to role completed (PIM activation)",
        "Add member to role requested (PIM activation)",
        "Add eligible member to role in PIM requested (permanent)",
        "Add member to role canceled (PIM activation)",
        "Add member to role request denied (PIM activation)",
    ] {
        let r = run_audit(vec![audit(op, ADMIN, USER, "Global Administrator")]);
        assert_eq!(status(&r, "ex-13"), Compliant, "{op}");
    }
    for result in ["failure", "Failed", "timeout"] {
        let mut e = audit("Add member to role", ADMIN, USER, "Global Administrator");
        e.result = String::from(result);
        assert_eq!(status(&run_audit(vec![e]), "ex-13"), Compliant, "{result}");
    }
    let mut e = audit("Add member to role", ADMIN, USER, "Global Administrator");
    e.result = String::new();
    assert_eq!(
        status(&run_audit(vec![e]), "ex-13"),
        Abstained,
        "unknown result"
    );
}

#[test]
fn ex13_pim_service_records_follow_the_pim_record() {
    let shadow_record = audit("Add member to role", "MS-PIM", USER, "Global Administrator");
    let activation = audit(
        "Add member to role completed (PIM activation)",
        USER,
        USER,
        "Global Administrator",
    );
    let r = run_audit(vec![activation, shadow_record.clone()]);
    assert_eq!(
        status(&r, "ex-13"),
        Compliant,
        "a PIM activation is not a role grant"
    );
    // Without a PIM record the actor name alone is not trusted: any application can use it.
    assert_eq!(status(&run_audit(vec![shadow_record]), "ex-13"), Abstained);
}

#[test]
fn ex13_two_roles_for_one_user_stay_separate_and_blank_policy_uses_defaults() {
    let r = run_audit(vec![
        audit("Add member to role", ADMIN, USER, "Global Administrator"),
        audit("Add member to role", ADMIN, USER, "Security Administrator"),
    ]);
    assert_eq!(findings(&r, "ex-13").len(), 2);

    let blank = MandatoryMonitoringPolicy {
        privileged_directory_roles: Vec::new(),
        ..policy()
    };
    let mut out = Vec::new();
    evaluate_entra_directory_rules(
        &[audit(
            "Add member to role",
            ADMIN,
            USER,
            "User Administrator",
        )],
        &blank,
        &mut out,
    );
    assert_eq!(out.len(), 1);
}

#[test]
fn ex14_flags_admin_changes_and_tap_only() {
    for op in [
        "Admin registered security info",
        "Admin updated security info",
    ] {
        assert_eq!(
            status(&run_audit(vec![audit(op, ADMIN, USER, "")]), "ex-14"),
            Violated,
            "{op}"
        );
        // Same person, matched by name or by object ID.
        assert_eq!(
            status(
                &run_audit(vec![audit(op, ADMIN, "ADMIN@example.invalid", "")]),
                "ex-14"
            ),
            Compliant
        );
        let by_id = audit(op, "00000000-0000-0000-0000-0000000000AA", "Some Name", "");
        assert_eq!(status(&run_audit(vec![by_id]), "ex-14"), Compliant);
        // Missing parties cannot be compared.
        assert_eq!(
            status(&run_audit(vec![audit(op, "", USER, "")]), "ex-14"),
            Abstained
        );
        let mut no_target = audit(op, ADMIN, "", "");
        no_target.target_id.clear();
        assert_eq!(status(&run_audit(vec![no_target]), "ex-14"), Abstained);
    }
    let own = audit("User registered security info", USER, USER, "");
    assert_eq!(status(&run_audit(vec![own.clone()]), "ex-14"), Compliant);
    let foreign = audit("User registered security info", USER, ADMIN, "");
    assert_eq!(
        status(&run_audit(vec![foreign]), "ex-14"),
        Compliant,
        "never a violation alone"
    );

    let mut tap = audit("Admin registered security info", ADMIN, ADMIN, "");
    tap.result_reason = String::from("Admin registered Temporary Access Pass method for user");
    assert_eq!(
        status(&run_audit(vec![tap.clone()]), "ex-14"),
        Violated,
        "TAP counts even for oneself"
    );
    tap.result = String::from("failure");
    assert_eq!(status(&run_audit(vec![tap]), "ex-14"), Compliant);
}

#[test]
fn ex15_flags_successful_trust_changes() {
    for op in [
        "Set domain authentication",
        "Set federation settings on domain",
        "Add a partner to cross-tenant access setting",
        "Update the default cross-tenant access policy",
        "Create a partner cross-tenant synchronization setting",
    ] {
        let mut e = audit(op, ADMIN, "example.invalid", "");
        assert_eq!(
            status(&run_audit(vec![e.clone()]), "ex-15"),
            Violated,
            "{op}"
        );
        e.result = String::from("failure");
        assert_eq!(
            status(&run_audit(vec![e.clone()]), "ex-15"),
            Compliant,
            "{op}"
        );
        e.result = String::new();
        assert_eq!(status(&run_audit(vec![e]), "ex-15"), Abstained, "{op}");
    }
    assert_eq!(
        status(
            &run_audit(vec![audit("Verify domain", ADMIN, "example.invalid", "")]),
            "ex-15"
        ),
        Compliant
    );
}

// ---------------------------------------------------------------- Observation and policy

#[test]
fn extended_controls_are_compliant_only_with_their_own_telemetry() {
    let entra = ["fdai.mon.ex-13", "fdai.mon.ex-14", "fdai.mon.ex-15"];
    let arm_only = run(vec![ev("Microsoft.Resources/tags/write", ROGUE, &[])]);
    let audit_only = run_audit(vec![audit("Update user", ADMIN, USER, "")]);
    let empty = run(Vec::new());
    for cid in MANDATORY_EXTENDED_CONTROL_IDS {
        let needs_audit = entra.contains(&cid);
        let (arm, audit) = if needs_audit {
            (Unobserved, Compliant)
        } else {
            (Compliant, Unobserved)
        };
        assert_eq!(arm_only.control_statuses[cid], arm, "{cid}");
        assert_eq!(audit_only.control_statuses[cid], audit, "{cid}");
        assert_eq!(empty.control_statuses[cid], Unobserved, "{cid}");
    }
    assert_eq!(arm_only.control_statuses.len(), MANDATORY_CONTROL_COUNT);
}

#[test]
fn old_policy_and_event_json_stay_valid_with_safe_defaults() {
    let p: MandatoryMonitoringPolicy =
        serde_json::from_value(json!({"cicd_principals": [CICD]})).expect("old policy");
    assert_eq!(
        (p.min_log_retention_days, p.mass_delete_threshold_10m),
        (30, 20)
    );
    assert_eq!(p.privileged_directory_roles.len(), 14);
    assert_eq!(p.high_cost_vm_size_prefixes.len(), 5);
    let mut old =
        serde_json::to_value(ev("Microsoft.KeyVault/vaults/delete", ROGUE, &[])).expect("event");
    old.as_object_mut()
        .expect("object")
        .remove("request_scalars");
    let e: MandatoryArmEvent = serde_json::from_value(old).expect("old event");
    assert!(e.request_scalars.is_empty());
    assert_eq!(
        mandatory_control_tier("fdai.mon.al-21"),
        Some(MandatoryControlTier::Core)
    );
    assert_eq!(
        mandatory_control_tier("fdai.mon.ex-12"),
        Some(MandatoryControlTier::Extended)
    );
    assert_eq!(mandatory_control_tier("fdai.mon.zz-99"), None);
}

#[test]
fn request_scalars_come_only_from_the_whitelist() {
    let body = json!({
        "sku": {"name": "Standard_NC6s_v3", "capacity": 2},
        "properties": {
            "securitySettings": {"softDeleteSettings": {"state": "Off"}},
            "policySettings": {"mode": "Detection", "enabledState": "Enabled"},
            "retentionInDays": 7,
            "allowBlobPublicAccess": true,
            "adminUserEnabled": false,
            "threatIntelMode": "",
            "osProfile": {"adminPassword": "do-not-copy"},
        }
    });
    let vmss = request_scalars_from_body("Microsoft.Compute/virtualMachineScaleSets/write", &body);
    assert_eq!(vmss[REQ_VM_SIZE], "Standard_NC6s_v3");
    let s = request_scalars_from_body("Microsoft.Storage/storageAccounts/write", &body);
    assert!(
        !s.contains_key(REQ_VM_SIZE),
        "sku.name is a VM size only for scale sets"
    );
    assert_eq!(s[REQ_SOFT_DELETE_STATE], "Off");
    assert_eq!(
        (s[REQ_WAF_MODE].as_str(), s[REQ_WAF_STATE].as_str()),
        ("Detection", "Enabled")
    );
    assert_eq!(s[REQ_RETENTION_IN_DAYS], "7");
    assert_eq!(s[REQ_ALLOW_BLOB_PUBLIC_ACCESS], "true");
    assert_eq!(s[REQ_ACR_ADMIN_ENABLED], "false");
    assert!(
        !s.contains_key(REQ_THREAT_INTEL_MODE),
        "blank means missing"
    );
    assert!(!format!("{s:?}").contains("do-not-copy"));
    assert!(request_scalars_from_body("x", &serde_json::Value::Null).is_empty());
}

// ---------------------------------------------------------------- ex-12 one operation, several accounts

const SERVICE: &str = "00000000-0000-0000-0000-0000000000d1";

fn delete_in(group: &str, i: usize, caller: &str, ts: i64, operation_id: &str) -> MandatoryArmEvent {
    MandatoryArmEvent {
        resource_id: format!("/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/{group}/providers/Microsoft.Network/x/{caller}-{i}"),
        correlation_id: operation_id.to_string(),
        ..delete_at(i, caller, ts)
    }
}

#[test]
fn ex12_counts_what_a_service_deletes_for_a_person_as_that_persons() {
    let person = "someone@example.invalid";
    let mut events: Vec<_> = (0..22).map(|i| delete_in("A", i, person, T0 + i as i64, "op-1")).collect();
    // The network interface carries the ID of the person's operation, the DNS records their own.
    events.push(delete_in("a", 0, SERVICE, T0 + 5_000, "OP-1"));
    events.extend((1..25).map(|i| delete_in("a", i, SERVICE, T0 + 6_000 + i as i64, &format!("own-{i}"))));
    let r = run(events.clone());
    let f = findings(&r, "ex-12");
    assert_eq!(f.len(), 1, "one operation");
    assert_eq!((f[0].actor.as_str(), f[0].event_time_ms), (person, T0 + 6_024));
    for expected in ["distinct_deletes_10m=47", "run_deletes=47", "resource_groups=a"] {
        assert!(f[0].evidence.iter().any(|e| e == expected), "{expected}: {:?}", f[0].evidence);
    }
    assert!(f[0].evidence.contains(&format!("also_by={SERVICE}")));

    // The same service in a group where nothing ties it to the person is an account of its own.
    events.extend((0..20).map(|i| delete_in("b", i, SERVICE, T0 + 7_000 + i as i64, &format!("other-{i}"))));
    let r = run(events);
    assert_eq!(findings(&r, "ex-12").len(), 2);
}

#[test]
fn ex12_never_joins_two_persons_and_says_since_when_it_goes_on() {
    let two: Vec<_> = (0..40)
        .map(|i| delete_in("a", i, if i % 2 == 0 { "a@example.invalid" } else { "b@example.invalid" }, T0 + i as i64, "op"))
        .collect();
    assert_eq!(findings(&run(two), "ex-12").len(), 2);

    // Three deletions between two bursts keep the act together; before a longer pause it was another.
    let mut events: Vec<_> = (0..5).map(|i| delete_in("old", i, ROGUE, T0 - 31 * 60_000, "")).collect();
    events.extend((0..20).map(|i| delete_in("a", i, ROGUE, T0 + i as i64, "")));
    events.push(delete_in("b", 30, ROGUE, T0 + 25 * 60_000, ""));
    events.extend((40..60).map(|i| delete_in("c", i, ROGUE, T0 + 50 * 60_000 + i as i64, "")));
    let r = run(events);
    let f = findings(&r, "ex-12");
    assert_eq!(f.len(), 1);
    for expected in [format!("run_start_ms={T0}"), "run_deletes=41".into(), "distinct_deletes_10m=20".into(), "resource_groups=a,b,c".into()] {
        assert!(f[0].evidence.contains(&expected), "{expected}: {:?}", f[0].evidence);
    }
}
