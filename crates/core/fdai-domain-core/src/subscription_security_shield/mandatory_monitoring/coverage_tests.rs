// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Multi-workspace Activity Log coverage + AzureActivity pre-filter completeness tests.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use super::*;

// 2026-06-01T16:30:00Z = Tuesday 01:30 KST (off-hours).
const TUE_0130_KST: i64 = 1_780_331_400_000;

/// Maximally suspicious event for `operation` (non-allowlisted caller, new IP, off-hours,
/// privileged role, open network, Free tier, ...), so every rule consuming the op fires.
fn suspicious(operation: &str) -> MandatoryArmEvent {
    MandatoryArmEvent {
        timestamp_ms: TUE_0130_KST,
        subscription_id: String::from("00000000-0000-0000-0000-000000000001"),
        caller: String::from("rogue@example.invalid"),
        caller_ip: String::from("203.0.113.7"),
        operation: operation.to_string(),
        resource_id: String::from(
            "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg/providers/Microsoft.Web/sites/app/slots/restore-x",
        ),
        status: String::from("Succeeded"),
        role_definition: String::from(OWNER_ROLE_DEF_GUID),
        site_state_before: String::from("Stopped"),
        is_new_resource: true,
        pricing_tier: String::from("Free"),
        allow_basic_auth: Some(true),
        nsg_source_prefix: String::from("*"),
        nsg_access: String::from("Allow"),
        nsg_direction: String::from("Inbound"),
        sql_fw_start_ip: String::from("0.0.0.0"),
        sql_fw_end_ip: String::from("255.255.255.255"),
        public_network_access: String::from("Enabled"),
        allow_shared_key_access: Some(true),
        is_enabled_after: Some(false),
        request_scalars: [
            (REQ_SOFT_DELETE_STATE, "Disabled"),
            (REQ_WAF_STATE, "Disabled"),
            (REQ_THREAT_INTEL_MODE, "Off"),
            (REQ_VM_SIZE, "Standard_ND96asr_v4"),
            (REQ_RETENTION_IN_DAYS, "4"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect(),
        ..MandatoryArmEvent::default()
    }
}

fn baseline_policy() -> MandatoryMonitoringPolicy {
    let mut known = BTreeMap::new();
    known.insert(
        String::from("someone-else@example.invalid"),
        BTreeSet::from([String::from("198.51.100.1")]),
    );
    MandatoryMonitoringPolicy {
        known_ips_by_actor: known,
        ..MandatoryMonitoringPolicy::default()
    }
}

fn controls_fired_by(operation: &str) -> BTreeSet<String> {
    let mut out = Vec::new();
    // Some acts matter for a new resource, others only for one that exists.
    for is_new_resource in [true, false] {
        let events = [MandatoryArmEvent { is_new_resource, ..suspicious(operation) }];
        evaluate_mandatory_activity_log_rules(&events, &baseline_policy(), &mut out);
        evaluate_extended_activity_log_rules(&events, &baseline_policy(), &mut out);
    }
    out.into_iter().map(|f| f.control_id).collect()
}

/// Representative operations for the generic suffix filters (any provider).
const SUFFIX_SAMPLES: [&str; 8] = [
    "microsoft.web/sites/functions/listsecrets/action",
    "microsoft.eventhub/namespaces/authorizationrules/regeneratekeys/action",
    "microsoft.dbforpostgresql/flexibleservers/firewallrules/write",
    "microsoft.eventhub/namespaces/authorizationrules/listkeys/action",
    "microsoft.documentdb/databaseaccounts/regeneratekey/action",
    "microsoft.storage/storageaccounts/listaccountsas/action",
    "microsoft.storage/storageaccounts/listservicesas/action",
    "microsoft.web/sites/slots/listpublishingcredentials/action",
];

/// pq-02 caller-attribution-only operations (no Activity Log rule fires on them by design).
const ATTRIBUTION_ONLY: [&str; 14] = [
    // They end an exposure; the breach investigation follows them.
    "microsoft.network/connections/sharedkey/write",
    "microsoft.network/vpngateways/vpnconnections/vpnlinkconnections/sharedkeys/default/write",
    "microsoft.containerservice/managedclusters/rotateclustercertificates/action",
    "microsoft.web/sites/newpassword/action",
    "microsoft.web/sites/slots/newpassword/action",
    // Judged by the rules for ways to the internet, not by the Activity Log rules.
    "microsoft.network/networkvirtualappliances/delete",
    "paloaltonetworks.cloudngfw/firewalls/delete",
    "microsoft.compute/virtualmachines/delete",
    "microsoft.compute/virtualmachinescalesets/delete",
    "microsoft.network/loadbalancers/delete",
    "microsoft.network/routetables/write",
    "microsoft.network/routetables/routes/write",
    "microsoft.network/virtualnetworks/subnets/write",
    "microsoft.network/virtualnetworks/write",
];

#[test]
fn every_activity_log_rule_and_ex03_is_reachable_through_the_prefilter() {
    let mut reachable: BTreeSet<String> = BTreeSet::new();
    for op in MANDATORY_ACTIVITY_LOG_OPERATIONS
        .iter()
        .chain(SUFFIX_SAMPLES.iter())
    {
        assert!(
            is_mandatory_activity_log_operation(op),
            "{op} must pass the pre-filter"
        );
        reachable.extend(controls_fired_by(op));
    }
    let mut required: Vec<String> = (1..=32).map(|n| format!("fdai.mon.al-{n:02}")).collect();
    required.push(String::from("fdai.mon.ex-03"));
    for cid in required {
        assert!(
            reachable.contains(&cid),
            "{cid} has no pre-filtered operation that triggers it"
        );
    }
}

#[test]
fn prefilter_list_has_no_dead_entries_and_matches_kql_semantics() {
    for op in MANDATORY_ACTIVITY_LOG_OPERATIONS {
        assert_eq!(*op, op.to_ascii_lowercase(), "list entries are lowercase");
        if ATTRIBUTION_ONLY.contains(op) {
            continue;
        }
        assert!(
            !controls_fired_by(op).is_empty(),
            "{op} is not consumed by any rule"
        );
    }
    // `in~` / `endswith` are case-insensitive.
    assert!(is_mandatory_activity_log_operation(
        "MICROSOFT.NETWORK/PUBLICIPADDRESSES/WRITE"
    ));
    assert!(is_mandatory_activity_log_operation(
        "Microsoft.Sql/servers/firewallRules/write"
    ));
    // ex-12 counts deletions of any resource type.
    assert!(is_mandatory_activity_log_operation(
        "Microsoft.Compute/virtualMachines/delete"
    ));
    assert!(!is_mandatory_activity_log_operation(
        "microsoft.resources/deployments/write"
    ));
    assert!(!is_mandatory_activity_log_operation(""));
}

fn coverage(entries: &[(&str, ActivityLogCoverageState)]) -> ActivityLogCoverageReport {
    ActivityLogCoverageReport {
        evaluated_at_ms: TUE_0130_KST,
        subscriptions: entries
            .iter()
            .map(|(sub, state)| ActivityLogSubscriptionCoverage {
                subscription_id: (*sub).to_string(),
                state: *state,
                workspace_resource_ids: if *state == ActivityLogCoverageState::Unrouted {
                    Vec::new()
                } else {
                    vec![String::from(
                        "/subscriptions/00000000-0000-0000-0000-00000000000f/resourcegroups/rg/providers/microsoft.operationalinsights/workspaces/law-x",
                    )]
                },
                detail: String::new(),
            })
            .collect(),
    }
}

#[test]
fn coverage_overlay_emits_one_abstention_per_non_covered_subscription_and_is_idempotent() {
    let input = MandatoryMonitoringInput {
        now_ms: TUE_0130_KST,
        arm_events: vec![MandatoryArmEvent {
            operation: String::from("microsoft.resources/tags/write"),
            caller: String::from("ops@example.invalid"),
            timestamp_ms: TUE_0130_KST,
            status: String::from("Succeeded"),
            ..MandatoryArmEvent::default()
        }],
        ..MandatoryMonitoringInput::default()
    };
    let mut report = evaluate_mandatory_monitoring(&input, &MandatoryMonitoringPolicy::default());
    assert_eq!(
        report
            .control_statuses
            .get(ACTIVITY_LOG_COVERAGE_CARRIER_CONTROL),
        Some(&MandatoryEvaluationStatus::Compliant)
    );
    let cov = coverage(&[
        (
            "00000000-0000-0000-0000-000000000001",
            ActivityLogCoverageState::Covered,
        ),
        (
            "00000000-0000-0000-0000-000000000002",
            ActivityLogCoverageState::Unreadable,
        ),
        (
            "00000000-0000-0000-0000-000000000003",
            ActivityLogCoverageState::Unrouted,
        ),
    ]);
    apply_activity_log_coverage(&mut report, &cov);
    apply_activity_log_coverage(&mut report, &cov);
    let carriers: Vec<_> = report
        .findings
        .iter()
        .filter(|f| f.actor == ACTIVITY_LOG_COVERAGE_ACTOR)
        .collect();
    assert_eq!(
        carriers.len(),
        2,
        "one finding per non-covered subscription, idempotent"
    );
    assert!(carriers
        .iter()
        .all(|f| f.control_id == ACTIVITY_LOG_COVERAGE_CARRIER_CONTROL
            && f.status == MandatoryEvaluationStatus::Abstained));
    let reasons: BTreeSet<&str> = carriers
        .iter()
        .flat_map(|f| f.evidence.iter())
        .filter_map(|e| e.strip_prefix("abstain_reason="))
        .collect();
    assert_eq!(
        reasons,
        BTreeSet::from([
            ABSTAIN_ACTIVITY_LOG_WORKSPACE_UNREADABLE,
            ABSTAIN_ACTIVITY_LOG_NOT_ROUTED
        ])
    );
    assert_eq!(
        report
            .control_statuses
            .get(ACTIVITY_LOG_COVERAGE_CARRIER_CONTROL),
        Some(&MandatoryEvaluationStatus::Abstained),
        "never compliant with a coverage gap"
    );
    assert_eq!(report.abstained_count, 2);

    // A Violated carrier status is never downgraded.
    let mut violated = report.clone();
    violated
        .findings
        .retain(|f| f.actor != ACTIVITY_LOG_COVERAGE_ACTOR);
    violated.control_statuses.insert(
        String::from(ACTIVITY_LOG_COVERAGE_CARRIER_CONTROL),
        MandatoryEvaluationStatus::Violated,
    );
    apply_activity_log_coverage(&mut violated, &cov);
    assert_eq!(
        violated
            .control_statuses
            .get(ACTIVITY_LOG_COVERAGE_CARRIER_CONTROL),
        Some(&MandatoryEvaluationStatus::Violated)
    );

    // Full coverage => no overlay.
    let mut clean = evaluate_mandatory_monitoring(&input, &MandatoryMonitoringPolicy::default());
    apply_activity_log_coverage(
        &mut clean,
        &coverage(&[(
            "00000000-0000-0000-0000-000000000001",
            ActivityLogCoverageState::Covered,
        )]),
    );
    assert!(clean
        .findings
        .iter()
        .all(|f| f.actor != ACTIVITY_LOG_COVERAGE_ACTOR));
}

#[test]
fn readiness_raises_coverage_gap_warning_and_never_reports_activity_log_controls_active() {
    let input = MandatoryMonitoringInput {
        now_ms: TUE_0130_KST,
        arm_events: vec![MandatoryArmEvent {
            operation: String::from("microsoft.resources/tags/write"),
            caller: String::from("ops@example.invalid"),
            timestamp_ms: TUE_0130_KST,
            status: String::from("Succeeded"),
            ..MandatoryArmEvent::default()
        }],
        ..MandatoryMonitoringInput::default()
    };
    let policy = MandatoryMonitoringPolicy::default();
    let mut report = evaluate_mandatory_monitoring(&input, &policy);
    let cov = coverage(&[
        (
            "00000000-0000-0000-0000-000000000001",
            ActivityLogCoverageState::Covered,
        ),
        (
            "00000000-0000-0000-0000-000000000002",
            ActivityLogCoverageState::Unreadable,
        ),
    ]);
    apply_activity_log_coverage(&mut report, &cov);
    let ctx = MandatoryMonitoringRuntimeContext {
        observer_enabled: true,
        scheduler_enabled: true,
        live_observer_connected: true,
        webhook_auth_configured: true,
        pg_persistence_configured: true,
        last_report: Some(report.clone()),
        activity_log_coverage: Some(cov.clone()),
        ..MandatoryMonitoringRuntimeContext::default()
    };
    let readiness = evaluate_mandatory_monitoring_readiness(&policy, &ctx);
    let adv = readiness
        .advisories
        .iter()
        .find(|a| a.code == ACTIVITY_LOG_COVERAGE_GAP_ADVISORY)
        .expect("coverage gap advisory");
    assert_eq!(adv.severity, ReadinessAdvisorySeverity::Warning);
    assert_eq!(adv.category, TELEMETRY_COVERAGE_CATEGORY);
    assert_eq!(
        adv.affected_controls.len(),
        ACTIVITY_LOG_COVERAGE_AFFECTED_CONTROLS.len()
    );
    assert!(adv
        .summary_ko
        .contains("00000000-0000-0000-0000-000000000002"));
    assert!(adv.remediation_en.contains("Log Analytics Reader"));
    assert!(adv.remediation_en.contains("law-x"));
    assert!(!adv.remediation_ko.is_empty());
    for c in &readiness.controls {
        if ACTIVITY_LOG_COVERAGE_AFFECTED_CONTROLS.contains(&c.control_id.as_str()) {
            assert_ne!(
                c.operational_state,
                ControlOperationalState::Active,
                "{}",
                c.control_id
            );
            assert!(c
                .advisory_codes
                .iter()
                .any(|a| a == ACTIVITY_LOG_COVERAGE_GAP_ADVISORY));
        }
    }
    let al01 = readiness
        .controls
        .iter()
        .find(|c| c.control_id == ACTIVITY_LOG_COVERAGE_CARRIER_CONTROL)
        .unwrap();
    assert_eq!(al01.evaluation_status, MandatoryEvaluationStatus::Abstained);

    // Full coverage => no advisory.
    let ctx_ok = MandatoryMonitoringRuntimeContext {
        activity_log_coverage: Some(coverage(&[(
            "00000000-0000-0000-0000-000000000001",
            ActivityLogCoverageState::Covered,
        )])),
        ..ctx
    };
    assert!(!evaluate_mandatory_monitoring_readiness(&policy, &ctx_ok)
        .advisories
        .iter()
        .any(|a| a.code == ACTIVITY_LOG_COVERAGE_GAP_ADVISORY));
}
