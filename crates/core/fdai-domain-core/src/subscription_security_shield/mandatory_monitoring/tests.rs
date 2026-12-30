// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Comprehensive deterministic unit tests for the core mandatory monitoring controls.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeSet;

use super::super::entra_signin_detector::EntraSignInRecord;
use super::periodic_and_extended_rules::InfraDriftKind;
use super::*;

// 2026-06-01T16:30:00Z = 2026-06-02T01:30:00 KST (off-hours 00:00..06:00 KST)
const KST_OFF_HOURS_MS: i64 = 1_780_331_400_000;
// 2026-06-01T02:00:00Z = 2026-06-01T11:00:00 KST (business hours 09:00..18:00 KST)
const KST_BUSINESS_HOURS_MS: i64 = 1_780_279_200_000;

fn sample_policy() -> MandatoryMonitoringPolicy {
    let mut policy = MandatoryMonitoringPolicy {
        cicd_principals: vec![String::from("sp-cicd-deploy@example.invalid")],
        allowed_key_callers: vec![String::from("sp-ops-reader@example.invalid")],
        allowed_rbac_callers: vec![String::from("admin-dayshift@example.invalid")],
        approved_ai_subscriptions: vec![String::from("sub-approved-01")],
        approved_ai_regions: vec![String::from("koreacentral")],
        approved_slot_names: vec![String::from("staging")],
        approved_webjobs: vec![String::from("nightly-cleanup")],
        allowed_egress_destinations: vec![String::from("azure.com"), String::from("microsoft.com")],
        ..MandatoryMonitoringPolicy::default()
    };
    policy
        .approved_aoai_model_max_capacity
        .insert(String::from("gpt-4o-mini"), 50);
    policy.known_ips_by_actor.insert(
        String::from("sp-ops-reader@example.invalid"),
        BTreeSet::from([String::from("198.51.100.10")]),
    );
    policy.known_ips_by_actor.insert(
        String::from("sp-worker-01"),
        BTreeSet::from([String::from("198.51.100.20")]),
    );
    policy.known_kv_callers.insert(
        String::from("/subscriptions/sub-1/resourcegroups/rg/providers/microsoft.keyvault/vaults/kv-1"),
        BTreeSet::from([String::from("mi-app-01")]),
    );
    policy.known_aoai_ips.insert(
        String::from("/subscriptions/sub-1/resourcegroups/rg/providers/microsoft.cognitiveservices/accounts/aoai-1"),
        BTreeSet::from([String::from("198.51.100.30")]),
    );
    policy
}

fn arm_ev(op: &str, caller: &str, ts: i64) -> MandatoryArmEvent {
    MandatoryArmEvent {
        timestamp_ms: ts,
        subscription_id: String::from("sub-approved-01"),
        caller: caller.to_string(),
        caller_ip: String::from("203.0.113.99"),
        operation: op.to_string(),
        resource_id: String::from(
            "/subscriptions/sub-approved-01/resourceGroups/rg-app/providers/Microsoft.Web/sites/app-01",
        ),
        status: String::from("Succeeded"),
        ..MandatoryArmEvent::default()
    }
}

#[test]
fn catalog_registers_both_tiers_and_kst_time_helpers_work() {
    let ids = mandatory_control_ids();
    assert_eq!(ids.len(), MANDATORY_CONTROL_COUNT);
    assert_eq!(ids[..35], MANDATORY_CORE_CONTROL_IDS);
    assert_eq!(ids[35..], MANDATORY_EXTENDED_CONTROL_IDS);
    assert_eq!(ids.iter().collect::<BTreeSet<_>>().len(), ids.len(), "IDs are unique");
    let policy = sample_policy();
    assert_eq!(kst_hour_of_day(KST_OFF_HOURS_MS), 1);
    assert!(is_kst_off_hours(KST_OFF_HOURS_MS, &policy));
    assert!(!is_kst_business_hours(KST_OFF_HOURS_MS, &policy));

    assert_eq!(kst_hour_of_day(KST_BUSINESS_HOURS_MS), 11);
    assert!(!is_kst_off_hours(KST_BUSINESS_HOURS_MS, &policy));
    assert!(is_kst_business_hours(KST_BUSINESS_HOURS_MS, &policy));
}

#[test]
fn i5_filename_matcher_matches_exact_word_boundary_pattern() {
    assert!(is_suspicious_i5_filename("i1a2b3.py"));
    assert!(is_suspicious_i5_filename("/home/site/wwwroot/i9z0x1"));
    assert!(is_suspicious_i5_filename("C:\\home\\site\\wwwroot\\i00001-payload.sh"));
    assert!(!is_suspicious_i5_filename("index.html"));
    assert!(!is_suspicious_i5_filename("i1a2b3c.py")); // 6 chars after 'i'
    assert!(!is_suspicious_i5_filename("i1a2b3_extra.py")); // '_' is a word char, breaks \b
    assert!(!is_suspicious_i5_filename("I1a2b3.py")); // uppercase 'I'
}

#[test]
fn all_21_activity_log_rules_and_ex03_ex05_trigger_deterministically() {
    let policy = sample_policy();
    let mut events = vec![
        // AL-01: publishxml by non-CI
        arm_ev("Microsoft.Web/sites/publishxml/action", "rogue@example.invalid", KST_BUSINESS_HOURS_MS),
        // AL-02: listpublishingcredentials by non-allowed
        arm_ev("Microsoft.Web/sites/listpublishingcredentials/action", "rogue@example.invalid", KST_BUSINESS_HOURS_MS),
        // AL-03: config/list repeated 3x by allowed caller
        arm_ev("Microsoft.Web/sites/config/list/action", "sp-ops-reader@example.invalid", KST_BUSINESS_HOURS_MS),
        arm_ev("Microsoft.Web/sites/config/list/action", "sp-ops-reader@example.invalid", KST_BUSINESS_HOURS_MS + 10_000),
        arm_ev("Microsoft.Web/sites/config/list/action", "sp-ops-reader@example.invalid", KST_BUSINESS_HOURS_MS + 20_000),
        // AL-04: Function host/listkeys from new IP
        arm_ev("Microsoft.Web/sites/host/listkeys/action", "sp-ops-reader@example.invalid", KST_BUSINESS_HOURS_MS),
        // AL-05: Stopped app start
        MandatoryArmEvent {
            site_state_before: String::from("Stopped"),
            ..arm_ev("Microsoft.Web/sites/start/action", "ops@example.invalid", KST_BUSINESS_HOURS_MS)
        },
        // AL-06: Owner role assignment by rogue caller (also seeds EX-03 prior RBAC correlation)
        MandatoryArmEvent {
            role_definition: OWNER_ROLE_DEF_GUID.to_string(),
            ..arm_ev("Microsoft.Authorization/roleAssignments/write", "rogue@example.invalid", KST_BUSINESS_HOURS_MS - 60_000)
        },
        // AL-07: VM runCommand/action (immediate, even by CI)
        arm_ev("Microsoft.Compute/virtualMachines/runCommand/action", "sp-cicd-deploy@example.invalid", KST_BUSINESS_HOURS_MS),
        // AL-08: AOAI create in unapproved region
        MandatoryArmEvent {
            location: String::from("eastus"),
            ..arm_ev("Microsoft.CognitiveServices/accounts/write", "ops@example.invalid", KST_BUSINESS_HOURS_MS)
        },
        // AL-09: restore-* deployment slot creation
        MandatoryArmEvent {
            resource_id: String::from("/subscriptions/sub-approved-01/resourceGroups/rg/providers/Microsoft.Web/sites/app-01/slots/restore-2026"),
            is_new_resource: true,
            ..arm_ev("Microsoft.Web/sites/slots/write", "rogue@example.invalid", KST_BUSINESS_HOURS_MS)
        },
        // AL-10: NSG Internet Allow + SQL 0.0.0.0~255.255.255.255 + Public IP
        MandatoryArmEvent {
            nsg_source_prefix: String::from("Internet"),
            nsg_access: String::from("Allow"),
            ..arm_ev("Microsoft.Network/networkSecurityGroups/securityRules/write", "rogue@example.invalid", KST_BUSINESS_HOURS_MS)
        },
        MandatoryArmEvent {
            sql_fw_start_ip: String::from("0.0.0.0"),
            sql_fw_end_ip: String::from("255.255.255.255"),
            ..arm_ev("Microsoft.Sql/servers/firewallRules/write", "rogue@example.invalid", KST_BUSINESS_HOURS_MS)
        },
        arm_ev("Microsoft.Network/publicIPAddresses/write", "rogue@example.invalid", KST_BUSINESS_HOURS_MS),
        // AL-11: VM runCommands/write (immediate)
        arm_ev("Microsoft.Compute/virtualMachines/runCommands/write", "ops@example.invalid", KST_BUSINESS_HOURS_MS),
        // AL-12: elevateAccess (immediate)
        arm_ev("Microsoft.Authorization/elevateAccess/action", "ga@example.invalid", KST_BUSINESS_HOURS_MS),
        // AL-13: roleDefinitions/write (immediate)
        arm_ev("Microsoft.Authorization/roleDefinitions/write", "ops@example.invalid", KST_BUSINESS_HOURS_MS),
        // AL-14: diagnosticSettings/delete (immediate)
        arm_ev("Microsoft.Insights/diagnosticSettings/delete", "rogue@example.invalid", KST_BUSINESS_HOURS_MS),
        // AL-15: policyAssignments/delete (immediate)
        arm_ev("Microsoft.Authorization/policyAssignments/delete", "rogue@example.invalid", KST_BUSINESS_HOURS_MS),
        // AL-16: locks/delete (immediate)
        arm_ev("Microsoft.Authorization/locks/delete", "rogue@example.invalid", KST_BUSINESS_HOURS_MS),
        // AL-17: Defender pricings/write Free downgrade
        MandatoryArmEvent {
            pricing_tier: String::from("Free"),
            ..arm_ev("Microsoft.Security/pricings/write", "rogue@example.invalid", KST_BUSINESS_HOURS_MS)
        },
        // AL-18: SCM/FTP Basic Auth allow=true
        MandatoryArmEvent {
            allow_basic_auth: Some(true),
            ..arm_ev("Microsoft.Web/sites/basicPublishingCredentialsPolicies/write", "rogue@example.invalid", KST_BUSINESS_HOURS_MS)
        },
        // AL-19: AOAI regenerateKey by non-allowed caller
        arm_ev("Microsoft.CognitiveServices/accounts/regenerateKey/action", "rogue@example.invalid", KST_BUSINESS_HOURS_MS),
        // AL-20: AOAI deployment exceeding approved capacity
        MandatoryArmEvent {
            deployment_model: String::from("gpt-4o-mini"),
            deployment_capacity: Some(120),
            ..arm_ev("Microsoft.CognitiveServices/accounts/deployments/write", "ops@example.invalid", KST_BUSINESS_HOURS_MS)
        },
        // AL-21: Storage listKeys by non-allowed caller
        arm_ev("Microsoft.Storage/storageAccounts/listKeys/action", "rogue@example.invalid", KST_BUSINESS_HOURS_MS),
    ];

    // Also verify negative suppression: allowed CI/CD publishxml should NOT produce duplicate for CI
    events.push(arm_ev(
        "Microsoft.Web/sites/publishxml/action",
        "sp-cicd-deploy@example.invalid",
        KST_BUSINESS_HOURS_MS,
    ));

    let input = MandatoryMonitoringInput {
        now_ms: KST_BUSINESS_HOURS_MS + 30_000,
        arm_events: events,
        ..MandatoryMonitoringInput::default()
    };

    let report = evaluate_mandatory_monitoring(&input, &policy);
    for idx in 1..=21 {
        let id = format!("fdai.mon.al-{idx:02}");
        assert_eq!(
            report.control_statuses.get(&id),
            Some(&MandatoryEvaluationStatus::Violated),
            "expected {id} to be Violated"
        );
    }
    assert_eq!(
        report.control_statuses.get("fdai.mon.ex-03"),
        Some(&MandatoryEvaluationStatus::Violated)
    );
    assert_eq!(
        report.control_statuses.get("fdai.mon.ex-05"),
        Some(&MandatoryEvaluationStatus::Violated)
    );

    // Ensure CI/CD caller did not trigger AL-01
    assert!(
        !report
            .findings
            .iter()
            .any(|f| f.control_id == "fdai.mon.al-01" && f.actor == "sp-cicd-deploy@example.invalid")
    );
}

#[test]
fn periodic_rules_pq01_pq02_pq03_and_baseline_abstained_behavior() {
    let mut policy = sample_policy();
    policy.enable_kudu_artifact_probe = true;

    let input = MandatoryMonitoringInput {
        now_ms: KST_OFF_HOURS_MS,
        app_traffic_samples: vec![
            // Stopped slot receiving traffic
            AppServiceTrafficSample {
                resource_id: String::from("/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.Web/sites/app/slots/staging"),
                subscription_id: String::from("sub-1"),
                is_slot_or_staging: true,
                is_stopped: true,
                timestamp_ms: KST_BUSINESS_HOURS_MS,
                requests_count: 2,
                ..AppServiceTrafficSample::default()
            },
            // Off-hours 3x BytesSent spike with full 14-day baseline
            AppServiceTrafficSample {
                resource_id: String::from("/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.Web/sites/app-prod"),
                subscription_id: String::from("sub-1"),
                is_slot_or_staging: false,
                is_stopped: false,
                timestamp_ms: KST_OFF_HOURS_MS,
                bytes_sent: 9_000,
                bytes_sent_14d_avg: 3_000,
                baseline_sample_days: 14,
                ..AppServiceTrafficSample::default()
            },
            // Off-hours warmup (< 14 days) -> Abstained
            AppServiceTrafficSample {
                resource_id: String::from("/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.Web/sites/app-new"),
                subscription_id: String::from("sub-1"),
                timestamp_ms: KST_OFF_HOURS_MS,
                bytes_sent: 9_000,
                bytes_sent_14d_avg: 1_000,
                baseline_sample_days: 5,
                ..AppServiceTrafficSample::default()
            },
        ],
        infra_drift_deltas: vec![
            InfraDriftDelta {
                resource_id: String::from("/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.Network/virtualNetworks/vnet-1/subnets/snet-app"),
                subscription_id: String::from("sub-1"),
                timestamp_ms: KST_BUSINESS_HOURS_MS,
                caller: String::from("rogue@example.invalid"),
                caller_ip: String::from("203.0.113.5"),
                kind: InfraDriftKind::ServerFarmsSubnetDelegationAdded {
                    subnet_name: String::from("snet-app"),
                },
            },
            InfraDriftDelta {
                resource_id: String::from("/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.Web/sites/app/slots/restore-01"),
                subscription_id: String::from("sub-1"),
                timestamp_ms: KST_BUSINESS_HOURS_MS,
                caller: String::from("sp-cicd-deploy@example.invalid"),
                caller_ip: String::from("198.51.100.1"),
                kind: InfraDriftKind::SlotCreated {
                    slot_name: String::from("restore-01"),
                },
            },
        ],
        app_deployments: vec![AppDeploymentEvent {
            resource_id: String::from("/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.Web/sites/app-prod"),
            subscription_id: String::from("sub-1"),
            timestamp_ms: KST_BUSINESS_HOURS_MS,
            caller: String::from("dev-manual@example.invalid"),
            caller_ip: String::from("203.0.113.7"),
            method: String::from("zip_deploy"),
        }],
        weekly_app_config_samples: vec![AppServiceConfigDriftSample {
            resource_id: String::from("/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.Web/sites/app-drift"),
            subscription_id: String::from("sub-1"),
            website_run_from_package: String::from("0"),
            scm_basic_auth_enabled: true,
        }],
        kudu_artifact_snapshots: vec![KuduArtifactProbeSnapshot {
            resource_id: String::from("/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.Web/sites/app-stopped"),
            subscription_id: String::from("sub-1"),
            timestamp_ms: KST_OFF_HOURS_MS,
            is_stopped: true,
            new_wwwroot_or_webjobs_files: vec![String::from("wwwroot/i9x0k2.py")],
            observed_webjobs: vec![String::from("rogue-miner-job")],
            running_processes: vec![String::from("python3")],
            new_trace_files: vec![String::from("LogFiles/Application/trace-001.xml")],
        }],
        ..MandatoryMonitoringInput::default()
    };

    let report = evaluate_mandatory_monitoring(&input, &policy);
    assert_eq!(report.control_statuses.get("fdai.mon.pq-01"), Some(&MandatoryEvaluationStatus::Violated));
    assert_eq!(report.control_statuses.get("fdai.mon.pq-02"), Some(&MandatoryEvaluationStatus::Violated));
    assert_eq!(report.control_statuses.get("fdai.mon.pq-03"), Some(&MandatoryEvaluationStatus::Violated));
    assert!(report.abstained_count >= 1, "expected warmup sample to record Abstained");
    assert_eq!(report.weekly_drift_noncompliant_apps.len(), 1);

    // Non-CI drift gets High priority; CI drift gets Medium
    let rogue_drift = report
        .findings
        .iter()
        .find(|f| f.control_id == "fdai.mon.pq-02" && f.actor == "rogue@example.invalid")
        .expect("rogue drift finding");
    assert_eq!(rogue_drift.priority, MandatoryPriority::High);

    let ci_drift = report
        .findings
        .iter()
        .find(|f| f.control_id == "fdai.mon.pq-02" && f.actor == "sp-cicd-deploy@example.invalid")
        .expect("ci drift finding");
    assert_eq!(ci_drift.priority, MandatoryPriority::Medium);
}

#[test]
fn extended_controls_ex01_through_ex11_trigger_accurately() {
    let policy = sample_policy();
    let input = MandatoryMonitoringInput {
        now_ms: KST_BUSINESS_HOURS_MS,
        entra_signins: vec![
            EntraSignInRecord {
                timestamp_ms: KST_BUSINESS_HOURS_MS - 300_000,
                user_principal_name: String::from("user@example.invalid"),
                ip_address: String::from("198.51.100.1"),
                country_or_region: String::from("KR"),
                latitude: Some(37.5665),
                longitude: Some(126.9780),
                error_code: Some(0),
                authentication_requirement: String::from("multiFactorAuthentication"),
                app_display_name: String::from("Azure Portal"),
                ..EntraSignInRecord::default()
            },
            EntraSignInRecord {
                timestamp_ms: KST_BUSINESS_HOURS_MS,
                user_principal_name: String::from("user@example.invalid"),
                ip_address: String::from("203.0.113.55"),
                country_or_region: String::from("US"),
                latitude: Some(39.0438),
                longitude: Some(-77.4874),
                error_code: Some(0),
                authentication_requirement: String::from("singleFactorAuthentication"),
                app_display_name: String::from("Azure Portal"),
                ..EntraSignInRecord::default()
            },
        ],
        egress_flow_samples: vec![EgressFlowSample {
            timestamp_ms: KST_BUSINESS_HOURS_MS,
            source_resource_id: String::from("/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.Web/sites/app-1"),
            subscription_id: String::from("sub-1"),
            destination: String::from("evil-c2.example.invalid"),
            bytes_sent: 1024,
            vnet_route_all_disabled: true,
            telemetry_source: String::from("azure_firewall"),
        }],
        cost_usage_spikes: vec![CostUsageSpikeSample {
            timestamp_ms: KST_BUSINESS_HOURS_MS,
            resource_id: String::from("/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.CognitiveServices/accounts/aoai-1"),
            subscription_id: String::from("sub-1"),
            metric_name: String::from("ProcessedPromptTokens"),
            current_value: 2_000_000,
            threshold_value: 500_000,
            budget_percent_used: Some(92),
        }],
        sp_audit_events: vec![EntraSpAuditEvent {
            timestamp_ms: KST_BUSINESS_HOURS_MS,
            actor: String::from("admin@example.invalid"),
            source_ip: String::from("203.0.113.10"),
            target_sp_id: String::from("sp-worker-01"),
            operation: String::from("Add service principal credentials"),
            ..EntraSpAuditEvent::default()
        }],
        sp_signin_samples: vec![SpSignInSample {
            timestamp_ms: KST_BUSINESS_HOURS_MS,
            sp_id: String::from("sp-worker-01"),
            source_ip: String::from("203.0.113.77"), // not in baseline {198.51.100.20}
            resource_name: String::from("Azure Resource Manager"),
            baseline_sample_days: 14,
            ..SpSignInSample::default()
        }],
        kv_access_samples: vec![KeyVaultAccessSample {
            timestamp_ms: KST_BUSINESS_HOURS_MS,
            vault_id: String::from("/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.KeyVault/vaults/kv-1"),
            subscription_id: String::from("sub-1"),
            caller: String::from("unknown-caller@example.invalid"),
            caller_object_id: String::new(),
            source_ip: String::from("203.0.113.88"),
            secret_read_count: 40,
            ..KeyVaultAccessSample::default()
        }],
        aoai_usage_samples: vec![AoaiUsageWindowSample {
            timestamp_ms: KST_BUSINESS_HOURS_MS,
            resource_id: String::from("/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.CognitiveServices/accounts/aoai-1"),
            subscription_id: String::from("sub-1"),
            caller_ip: String::from("203.0.113.90"),
            total_tokens: 900_000,
            baseline_tokens_avg: 100_000,
            total_requests: 500,
            baseline_requests_avg: 100,
            http_401_count: 15,
            http_429_count: 10,
            baseline_sample_days: 14,
            ..AoaiUsageWindowSample::default()
        }],
        defender_postures: vec![DefenderPlanPosture {
            subscription_id: String::from("sub-1"),
            enabled_standard_plans: vec![
                String::from("Arm"),
                String::from("StorageAccounts"),
            ], // Missing KeyVaults, and AppServices & AI pending a cost decision
        }],
        ..MandatoryMonitoringInput::default()
    };

    let report = evaluate_mandatory_monitoring(&input, &policy);
    for id in [
        "fdai.mon.ex-01",
        "fdai.mon.ex-02",
        "fdai.mon.ex-04",
        "fdai.mon.ex-06",
        "fdai.mon.ex-07",
        "fdai.mon.ex-08",
        "fdai.mon.ex-09",
        "fdai.mon.ex-10",
        "fdai.mon.ex-11",
    ] {
        assert_eq!(
            report.control_statuses.get(id),
            Some(&MandatoryEvaluationStatus::Violated),
            "expected {id} to be Violated"
        );
    }

    // Verify EX-11 reports the missing plan and names the ones pending a cost decision
    let ex11 = report
        .findings
        .iter()
        .find(|f| f.control_id == "fdai.mon.ex-11")
        .expect("ex-11 finding");
    assert_eq!(ex11.evidence, ["KeyVaults", "cost_review_pending=AppServices,AI"]);

    // Verify EX-06 includes governed containment proposal hint (never direct unapproved execution)
    let ex06 = report
        .findings
        .iter()
        .find(|f| f.control_id == "fdai.mon.ex-06")
        .expect("ex-06 finding");
    assert_eq!(
        ex06.governance_proposal_hint.as_deref(),
        Some("cost.governed_runbook_disable_proposal")
    );
}

#[test]
fn kudu_probe_abstains_when_disabled_by_default_policy() {
    let policy = MandatoryMonitoringPolicy::default();
    assert!(!policy.enable_kudu_artifact_probe);
    let input = MandatoryMonitoringInput {
        now_ms: KST_BUSINESS_HOURS_MS,
        kudu_artifact_snapshots: vec![KuduArtifactProbeSnapshot {
            resource_id: String::from("/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.Web/sites/app-1"),
            subscription_id: String::from("sub-1"),
            timestamp_ms: KST_BUSINESS_HOURS_MS,
            new_wwwroot_or_webjobs_files: vec![String::from("i1a2b3.py")],
            ..KuduArtifactProbeSnapshot::default()
        }],
        ..MandatoryMonitoringInput::default()
    };
    let report = evaluate_mandatory_monitoring(&input, &policy);
    assert_eq!(
        report.control_statuses.get("fdai.mon.pq-03"),
        Some(&MandatoryEvaluationStatus::Abstained)
    );
}

#[test]
fn ex06_cost_containment_gate_enforces_shadow_seven_safeguards_and_distinct_identities() {
    let base_proposal = CostContainmentProposal {
        proposal_id: String::from("prop-cost-001"),
        trigger: CostUsageSpikeSample {
            timestamp_ms: KST_BUSINESS_HOURS_MS,
            resource_id: String::from("/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.CognitiveServices/accounts/aoai-1"),
            subscription_id: String::from("sub-1"),
            metric_name: String::from("ProcessedPromptTokens"),
            current_value: 1_500_000,
            threshold_value: 500_000,
            budget_percent_used: Some(95),
        },
        action: CostContainmentActionKind::DisableAoaiPublicAccess,
        target_resource_ids: vec![String::from(
            "/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.CognitiveServices/accounts/aoai-1",
        )],
        deployment_name: None,
        safeguards: CostContainmentSevenSafeguards {
            stop_condition: String::from("ProcessedPromptTokens < 100k for 15m"),
            tested_rollback_plan: String::from("re-enable Private Endpoint + approved network ACL"),
            blast_radius_resources: 1,
            dry_run_passed: true,
            logical_target_lock_id: String::from("lock-aoai-1"),
            idempotency_key: String::from("idem-cost-20260601-01"),
            two_phase_audit_token: String::from("audit-intent-9988"),
        },
    };

    // 1. Default without authorization -> ShadowOnly
    assert!(matches!(
        evaluate_cost_containment_gate(
            &base_proposal,
            &CostContainmentAuthorization::ShadowProposalOnly,
            "fdai-executor-mi"
        ),
        CostContainmentGateDecision::ShadowOnly { .. }
    ));

    // 2. Same approver and executor identity -> Denied
    let same_id = evaluate_cost_containment_gate(
        &base_proposal,
        &CostContainmentAuthorization::HumanApproved {
            approver_id: String::from("fdai-executor-mi"),
            approval_ticket_id: String::from("TICKET-1"),
        },
        "fdai-executor-mi",
    );
    match same_id {
        CostContainmentGateDecision::Denied { reason_codes, .. } => {
            assert!(reason_codes.iter().any(|r| r == "approver_and_executor_identity_must_be_distinct"));
        }
        other => panic!("expected Denied for identical approver/executor, got {other:?}"),
    }

    // 3. Missing dry-run -> Denied
    let mut no_dry = base_proposal.clone();
    no_dry.safeguards.dry_run_passed = false;
    assert!(matches!(
        evaluate_cost_containment_gate(
            &no_dry,
            &CostContainmentAuthorization::StandingA3E {
                policy_id: String::from("a3e-cost-guard"),
                authorized_by: String::from("owner@example.invalid"),
                max_blast_radius: 2,
            },
            "fdai-executor-mi"
        ),
        CostContainmentGateDecision::Denied { .. }
    ));

    // 4. Valid Standing A3-E with all 7 safeguards -> ApprovedForGovernedExecution
    let ok = evaluate_cost_containment_gate(
        &base_proposal,
        &CostContainmentAuthorization::StandingA3E {
            policy_id: String::from("a3e-cost-guard"),
            authorized_by: String::from("owner@example.invalid"),
            max_blast_radius: 2,
        },
        "fdai-executor-mi",
    );
    match ok {
        CostContainmentGateDecision::ApprovedForGovernedExecution { payload } => {
            assert_eq!(payload.authorization_ref, "a3e:a3e-cost-guard");
            assert_eq!(payload.executor_identity, "fdai-executor-mi");
            assert!(!payload.dry_run);
        }
        other => panic!("expected ApprovedForGovernedExecution, got {other:?}"),
    }
}
