// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Hardening Waves 1-4, 3-Way SSOT Consistency, and FP / FN / Over-Alerting Regression Tests.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use super::super::entra_signin_detector::EntraSignInRecord;
use super::*;

// 2026-06-01T16:30:00Z = 2026-06-02T01:30:00 KST (off-hours 00:00..06:00 KST)
const KST_OFF_HOURS_MS: i64 = 1_780_331_400_000;
// 2026-06-01T02:00:00Z = 2026-06-01T11:00:00 KST (business hours 09:00..18:00 KST)
const KST_BUSINESS_HOURS_MS: i64 = 1_780_279_200_000;

fn repo_root() -> PathBuf {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest_dir
        .ancestors()
        .nth(3)
        .expect("workspace root")
        .to_path_buf()
}

/// Request-body values that prove every conditional extended control.
fn weakening_request_scalars() -> BTreeMap<String, String> {
    [
        (REQ_SOFT_DELETE_STATE, "Disabled"),
        (REQ_WAF_MODE, "Detection"),
        (REQ_THREAT_INTEL_MODE, "Off"),
        (REQ_VM_SIZE, "Standard_NC24ads_A100_v4"),
        (REQ_RETENTION_IN_DAYS, "7"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect()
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
fn three_way_ssot_consistency_across_json_catalog_rust_and_terraform() {
    let root = repo_root();
    let catalog_raw = std::fs::read_to_string(
        root.join("rule-catalog/subscription-security/mandatory-controls.json"),
    )
    .expect("read mandatory-controls.json");
    let catalog: serde_json::Value =
        serde_json::from_str(&catalog_raw).expect("parse mandatory-controls.json");

    let controls = catalog["controls"].as_array().expect("controls array");
    assert_eq!(controls.len(), MANDATORY_CONTROL_COUNT);

    let json_ids: Vec<&str> = controls
        .iter()
        .map(|c| c["id"].as_str().expect("id string"))
        .collect();
    assert_eq!(json_ids, mandatory_control_ids());

    let tf_al = std::fs::read_to_string(
        root.join("infra/modules/security/mandatory-activity-log-alerts/main.tf"),
    )
    .expect("read mandatory-activity-log-alerts/main.tf");
    let tf_al_lower = tf_al.to_ascii_lowercase();

    let policy = MandatoryMonitoringPolicy {
        cicd_principals: vec![String::from("sp-ci@example.invalid")],
        allowed_key_callers: vec![String::from("sp-key@example.invalid")],
        allowed_rbac_callers: vec![String::from("admin-day@example.invalid")],
        approved_ai_subscriptions: vec![String::from("sub-approved-01")],
        approved_ai_regions: vec![String::from("koreacentral")],
        ..MandatoryMonitoringPolicy::default()
    };

    // Verify every Activity Log operation declared in the JSON SSOT exists in Terraform AND fires in Rust.
    for ctrl in controls {
        if ctrl["section"].as_str() != Some("activity_log") {
            continue;
        }
        let cid = ctrl["id"].as_str().unwrap();
        let ops = ctrl["azure_operations"].as_array().unwrap();
        assert!(!ops.is_empty(), "{cid} must declare azure_operations");
        // Polling-only by design: Azure refuses the al-02 operation in an alert rule, and al-31 writes
        // are too frequent for one.
        let native_alert = ctrl["iac_module_ref"] == "infra/modules/security/mandatory-activity-log-alerts";
        let polling_only = ["fdai.mon.al-02", "fdai.mon.al-31"].contains(&cid);
        assert_eq!(native_alert, !polling_only, "{cid} native alert reference");
        for op_val in ops {
            let op = op_val.as_str().unwrap();
            assert!(
                !native_alert || tf_al_lower.contains(&op.to_ascii_lowercase()),
                "Terraform mandatory-activity-log-alerts missing SSOT operation `{op}` for {cid}"
            );

            // Synthetic non-allowlisted event must trigger the matching Rust control.
            let mut ev = arm_ev(op, "rogue@example.invalid", KST_OFF_HOURS_MS);
            ev.is_new_resource = true;
            ev.location = String::from("eastus");
            ev.site_state_before = String::from("Stopped");
            ev.role_definition = OWNER_ROLE_DEF_GUID.to_string();
            ev.pricing_tier = String::from("Free");
            ev.allow_basic_auth = Some(true);
            ev.deployment_model = String::from("unlisted-model");
            ev.nsg_source_prefix = String::from("Internet");
            ev.nsg_access = String::from("Allow");
            ev.sql_fw_start_ip = String::from("0.0.0.0");
            ev.sql_fw_end_ip = String::from("255.255.255.255");
            ev.public_network_access = String::from("Enabled");
            ev.allow_shared_key_access = Some(true);
            ev.request_scalars = weakening_request_scalars();
            let input = MandatoryMonitoringInput {
                now_ms: KST_OFF_HOURS_MS,
                arm_events: vec![ev],
                ..MandatoryMonitoringInput::default()
            };
            let report = evaluate_mandatory_monitoring(&input, &policy);
            assert_eq!(
                report.control_statuses.get(cid),
                Some(&MandatoryEvaluationStatus::Violated),
                "Rust evaluator did not trigger {cid} for SSOT operation `{op}`"
            );
        }
    }

    // Verify critical KQL hardening invariants in Terraform Scheduled Query Rules.
    let tf_sq = std::fs::read_to_string(
        root.join("infra/modules/observability/mandatory-scheduled-queries/main.tf"),
    )
    .expect("read mandatory-scheduled-queries/main.tf");
    assert!(tf_sq.contains("bin(KstTime, 15m)"), "PQ-01b must normalize 15m buckets");
    assert!(tf_sq.contains("ZeroFloor"), "PQ-01b must guard zero-baseline apps");
    assert!(tf_sq.contains("pq-03a-non-cicd-app-deploy"), "PQ-03a KQL rule must exist");
    assert!(tf_sq.contains("al-recon-failed-high-risk"), "Failed recon KQL rule must exist");
    assert!(tf_sq.contains("parse_ipv4(DestIp)"), "EX-04 NTANetAnalytics must validate IPv4 tokens");
    assert!(tf_sq.contains("TargetPrincipal"), "EX-03 must correlate 2-hop TargetPrincipal");
    assert!(tf_sq.contains("GeneratedTokens"), "EX-10 must alert on GeneratedTokens");
    assert!(tf_sq.contains("AzureOpenAIRequests"), "EX-10 must alert on AzureOpenAIRequests");
    assert!(tf_sq.contains("ex-11-defender-high-medium-alerts"), "EX-11 Defender SecurityAlert rule must exist");
    assert!(tf_sq.contains("AzureFirewallLegacyDiag"), "EX-04 must support legacy AzureDiagnostics Firewall logs");
    assert!(tf_sq.contains("MaliciousFlow"), "EX-04 NTANetAnalytics must include MaliciousFlow");
    assert!(tf_sq.contains("activityStartedApps"), "PQ-01a must subtract re-started apps from static ARG stopped list");
    assert!(tf_sq.contains("FwSpan >= 16777215"), "PQ-02 must enforce exact /8 IPv4 firewall span math");
    assert!(tf_sq.contains("identity_claim_appid_g"), "EX-09 must coalesce fallback Key Vault caller identities");
    assert!(
        tf_sq
            .lines()
            .any(|l| l.contains("skip_query_validation") && l.contains("= true")),
        "Scheduled Query Rules v2 must set skip_query_validation=true for fresh workspaces (P3-06)"
    );
    assert!(
        tf_sq.contains("query_time_range_override = \"P2D\""),
        "Baseline Scheduled Query Rules must set query_time_range_override=P2D so Azure Monitor does not clip lookbacks to PT15M (P4-02)"
    );
    assert!(
        tf_sq.contains("tostring(column_ifexists(\"identity_claim_oid_g\", \"\"))")
            && !tf_sq.contains("tolower(identity_claim_oid_g)"),
        "AzureDiagnostics guid columns must be safely coerced with tostring(column_ifexists(...)) to prevent SEM0026/SEM0100 (P4-01)"
    );
    assert!(
        tf_sq.contains("al-12-elevate-access-audit"),
        "AL-12 tenant-root elevateAccess must be covered by Entra AuditLogs Scheduled Query Rule (P4-08)"
    );
    assert!(
        tf_sq.contains("contains \"/natgateways/\""),
        "EX-04 NAT Gateway ByteCount metric must filter to /natgateways/ resources (P4-07)"
    );
    assert!(tf_sq.contains("let appAge = AzureMetrics"), "PQ-01b must compute appAge so mature night-idle apps fire ZeroFloor (P3-09)");

    let tf_pol = std::fs::read_to_string(
        root.join("infra/modules/governance/azure-policy/main.tf"),
    )
    .expect("read azure-policy/main.tf");
    assert!(
        tf_pol.contains("mandatory_policy_monitoring_contributor"),
        "DINE Policy Assignment MI must receive Monitoring Contributor RBAC"
    );
    assert!(
        tf_pol.contains("Microsoft.Web/sites/slots/basicPublishingCredentialsPolicies/allow"),
        "Basic Auth policy must cover deployment slot alias"
    );
    assert!(
        tf_pol.contains("dine_app_service_slot_diagnostics"),
        "DINE App Service diagnostics must cover deployment slots"
    );
    assert!(
        tf_pol.contains("dine_function_app_diagnostics")
            && tf_pol.contains("notContains = \"functionapp\""),
        "DINE App Service policies must exclude functionapp and provide dedicated Function App diagnostics (P4-05)"
    );
    assert!(
        tf_pol.contains("Microsoft.Web/sites/slots/siteConfig.vnetRouteAllEnabled"),
        "VNet route-all policy must cover deployment slots"
    );
    assert!(
        !tf_pol.contains("workspaceId  = { value = \"[parameters('workspaceId')]\" }"),
        "DINE policy deployment parameters must reference [parameters('logAnalyticsWorkspaceId')], never undefined workspaceId (P3-01)"
    );

    let tf_rb = std::fs::read_to_string(
        root.join("infra/modules/observability/cost-spike-containment-runbook/main.tf"),
    )
    .expect("read cost-spike-containment-runbook/main.tf");
    assert!(
        tf_rb.contains("Invoke-AzRestMethod")
            && tf_rb.contains("[int]$MinSafeCapacity = 1")
            && tf_rb.contains("privatelink.azure-automation.net"),
        "EX-06 runbook must use Invoke-AzRestMethod, enforce MinSafeCapacity>=1, and wire Automation Private DNS Zone (P4-06)"
    );

    let tf_ccp = std::fs::read_to_string(
        root.join("infra/services/core-control-plane/modules/core-control-plane/main.tf"),
    )
    .expect("read core-control-plane service module main.tf");
    assert!(
        tf_ccp.contains("FDAI_MANDATORY_WEBHOOK_TOKEN")
            && tf_ccp.contains("FDAI_MANDATORY_POLICY_JSON"),
        "Standalone HTTP core-control-plane service must wire FDAI_MANDATORY_* and Key Vault webhook secret (P4-04)"
    );

    let tf_root_out = std::fs::read_to_string(root.join("infra/outputs.tf"))
        .expect("read infra/outputs.tf");
    assert!(
        tf_root_out.contains("alert_rule_count")
            && tf_root_out.contains("scheduled_query_rule_ids")
            && tf_root_out.contains("mandatory_monitoring_core_service_config"),
        "Root infra/outputs.tf must reference valid module outputs and expose mandatory_monitoring_core_service_config (P4-04/P4-11)"
    );

    let tf_def = std::fs::read_to_string(
        root.join("infra/modules/security/defender-for-cloud/main.tf"),
    )
    .expect("read defender-for-cloud/main.tf");
    assert!(
        tf_def.matches("rule_set {").count() >= 2,
        "Defender Continuous Export must separate High and Medium into distinct rule_set blocks (OR semantics, P3-02)"
    );

    let tf_mon = std::fs::read_to_string(
        root.join("infra/modules/observability/monitoring/main.tf"),
    )
    .expect("read monitoring/main.tf");
    assert!(
        tf_mon.contains("fdai_webhook_only"),
        "Dedicated webhook-only Action Group must exist for contextual filtering"
    );
    assert!(
        tf_mon.contains("nonsensitive(var.teams_webhook_url == \"\")")
            && tf_mon.contains("range(nonsensitive(length(var.security_sms_receivers)))"),
        "monitoring/main.tf must wrap sensitive webhook/SMS existence checks with nonsensitive(...) (P3-03)"
    );
    assert!(
        tf_mon.contains("dynamic \"aad_auth\""),
        "monitoring/main.tf must support optional Azure Monitor Action Group aad_auth (P3-04)"
    );

    let tf_run = std::fs::read_to_string(
        root.join("infra/modules/observability/cost-spike-containment-runbook/main.tf"),
    )
    .expect("read cost-spike-containment-runbook/main.tf");
    assert!(
        tf_run.contains("resource \"azurerm_private_endpoint\" \"automation_webhook\"")
            && tf_run.contains("resource \"azurerm_private_endpoint\" \"automation_hybrid_worker\""),
        "Automation Account PEs must split Webhook and DSCAndHybridWorker into separate resources (P3-05)"
    );
    assert!(
        tf_run.contains("skip_query_validation   = true"),
        "EX-06 Log Analytics ingestion Scheduled Query Rule must set skip_query_validation=true (P3-06)"
    );

    let tf_ca = std::fs::read_to_string(
        root.join("infra/modules/compute/container-apps/main.tf"),
    )
    .expect("read container-apps/main.tf");
    assert!(
        tf_ca.contains("FDAI_MANDATORY_POLICY_JSON"),
        "container-apps/main.tf must wire FDAI_MANDATORY_POLICY_JSON (P3-11)"
    );

    let tf_out = std::fs::read_to_string(root.join("infra/outputs.tf")).expect("read infra/outputs.tf");
    assert!(
        tf_out.contains("mandatory_35_monitoring_readiness_warnings"),
        "Root Terraform outputs must expose mandatory_35_monitoring_readiness_warnings"
    );
}

#[test]
fn wave1_pq01_zero_baseline_fn_and_micro_traffic_fp_and_stopped_cpu() {
    let policy = MandatoryMonitoringPolicy::default();
    let input = MandatoryMonitoringInput {
        now_ms: KST_OFF_HOURS_MS,
        app_traffic_samples: vec![
            // FN closed: idle app (baseline == 0 over 14d) suddenly surges >= 10 MiB at 01:30 KST
            AppServiceTrafficSample {
                resource_id: String::from("/subscriptions/s/resourceGroups/rg/providers/Microsoft.Web/sites/app-idle"),
                subscription_id: String::from("s"),
                timestamp_ms: KST_OFF_HOURS_MS,
                bytes_sent: 12 * 1024 * 1024,
                bytes_sent_14d_avg: 0,
                baseline_sample_days: 14,
                ..AppServiceTrafficSample::default()
            },
            // FP closed: tiny healthcheck noise (100B vs 20B avg -> 5x but below 1 KiB min_signal)
            AppServiceTrafficSample {
                resource_id: String::from("/subscriptions/s/resourceGroups/rg/providers/Microsoft.Web/sites/app-tiny"),
                subscription_id: String::from("s"),
                timestamp_ms: KST_OFF_HOURS_MS,
                bytes_sent: 100,
                bytes_sent_14d_avg: 20,
                baseline_sample_days: 14,
                ..AppServiceTrafficSample::default()
            },
            // FN closed: Stopped app with 0 HTTP logs but 2,500ms CPU execution
            AppServiceTrafficSample {
                resource_id: String::from("/subscriptions/s/resourceGroups/rg/providers/Microsoft.Web/sites/app-stopped-cpu"),
                subscription_id: String::from("s"),
                is_stopped: true,
                timestamp_ms: KST_BUSINESS_HOURS_MS,
                cpu_time_ms: 2_500,
                ..AppServiceTrafficSample::default()
            },
        ],
        ..MandatoryMonitoringInput::default()
    };

    let report = evaluate_mandatory_monitoring(&input, &policy);
    assert!(report
        .findings
        .iter()
        .any(|f| f.target_resource.ends_with("app-idle") && f.status == MandatoryEvaluationStatus::Violated));
    assert!(!report
        .findings
        .iter()
        .any(|f| f.target_resource.ends_with("app-tiny")));
    assert!(report
        .findings
        .iter()
        .any(|f| f.target_resource.ends_with("app-stopped-cpu") && f.status == MandatoryEvaluationStatus::Violated));
}

#[test]
fn wave2_bypass_closures_slots_evasion_failed_recon_2hop_and_ipv4_cidr() {
    let mut policy = MandatoryMonitoringPolicy {
        cicd_principals: vec![String::from("sp-ci@example.invalid")],
        allowed_rbac_callers: vec![String::from("admin-day@example.invalid")],
        allowed_observer_principals: vec![String::from("mi-fdai-observer@example.invalid")],
        approved_ai_subscriptions: vec![String::from("sub-approved-01")],
        approved_ai_regions: vec![String::from("koreacentral")],
        ..MandatoryMonitoringPolicy::default()
    };
    policy.known_ips_by_actor.insert(
        String::from("mi-fdai-observer@example.invalid"),
        BTreeSet::from([String::from("10.10.0.5")]),
    );
    // Deliberately mixed-case keys to verify case-insensitive map lookup fix!
    policy
        .approved_aoai_model_max_capacity
        .insert(String::from("GPT-4o-Mini"), 50);

    // IPv4 wide-range SQL bypass vs benign /24 range
    assert!(is_internet_open_sql_fw("0.0.0.1", "255.255.255.254"));
    assert!(!is_internet_open_sql_fw("203.0.113.1", "203.0.113.254"));
    assert!(ipv4_in_cidr("10.20.30.40", "10.0.0.0/8"));
    assert!(!ipv4_in_cidr("203.0.113.5", "10.0.0.0/8"));

    let mut events = vec![
        // 1. Benign CI/CD defense-evasion reconcile (is_enabled_after=true) -> must NOT FP
        MandatoryArmEvent {
            is_enabled_after: Some(true),
            ..arm_ev("Microsoft.Insights/activityLogAlerts/write", "sp-ci@example.invalid", KST_BUSINESS_HOURS_MS)
        },
        // 2. Malicious alert disable (is_enabled_after=false) -> MUST alert AL-14
        MandatoryArmEvent {
            is_enabled_after: Some(false),
            resource_id: String::from("/subscriptions/sub-approved-01/resourceGroups/rg/providers/Microsoft.Insights/activityLogAlerts/al-07"),
            ..arm_ev("Microsoft.Insights/activityLogAlerts/write", "rogue@example.invalid", KST_BUSINESS_HOURS_MS)
        },
        // 3. Policy exemption bypass -> MUST alert AL-15
        arm_ev("Microsoft.Authorization/policyExemptions/write", "rogue@example.invalid", KST_BUSINESS_HOURS_MS),
        // 4. Expanded AL-06 role: User Access Administrator by a NON-allowlisted caller -> privileged, MUST alert AL-06
        //    (design 2.1 #6: an allowlisted caller during KST business hours is the approved path and no longer alerts)
        MandatoryArmEvent {
            role_definition: USER_ACCESS_ADMIN_ROLE_DEF_GUID.to_string(),
            target_principal_id: String::from("11111111-2222-3333-4444-555555555555"),
            ..arm_ev("Microsoft.Authorization/roleAssignments/write", "iam-unlisted@example.invalid", KST_BUSINESS_HOURS_MS - 30_000)
        },
        // 5. 2-Hop EX-03: Human user (with matching caller_object_id) calls Storage listAccountSas within 60m!
        MandatoryArmEvent {
            caller_object_id: String::from("11111111-2222-3333-4444-555555555555"),
            ..arm_ev("Microsoft.Storage/storageAccounts/listAccountSas/action", "target-user@example.invalid", KST_BUSINESS_HOURS_MS)
        },
        // 6. Outbound NSG Allow * -> MUST NOT FP on AL-10
        MandatoryArmEvent {
            nsg_source_prefix: String::from("*"),
            nsg_access: String::from("Allow"),
            nsg_direction: String::from("Outbound"),
            resource_id: String::from("/subscriptions/sub-approved-01/resourceGroups/rg/providers/Microsoft.Network/networkSecurityGroups/nsg-out"),
            ..arm_ev("Microsoft.Network/networkSecurityGroups/securityRules/write", "ops@example.invalid", KST_BUSINESS_HOURS_MS)
        },
        // 7. Inbound NSG plural sourceAddressPrefixes with 0.0.0.0/1 CIDR bypass -> MUST alert AL-10
        MandatoryArmEvent {
            nsg_source_prefixes: vec![String::from("10.0.0.0/8"), String::from("0.0.0.0/1")],
            nsg_access: String::from("Allow"),
            nsg_direction: String::from("Inbound"),
            resource_id: String::from("/subscriptions/sub-approved-01/resourceGroups/rg/providers/Microsoft.Network/networkSecurityGroups/nsg-in"),
            ..arm_ev("Microsoft.Network/networkSecurityGroups/securityRules/write", "rogue@example.invalid", KST_BUSINESS_HOURS_MS)
        },
        // 8. PaaS Storage publicNetworkAccess=Enabled & allowSharedKeyAccess=true -> alerts AL-10 & AL-21
        MandatoryArmEvent {
            public_network_access: String::from("Enabled"),
            allow_shared_key_access: Some(true),
            resource_id: String::from("/subscriptions/sub-approved-01/resourceGroups/rg/providers/Microsoft.Storage/storageAccounts/stopen01"),
            ..arm_ev("Microsoft.Storage/storageAccounts/write", "rogue@example.invalid", KST_BUSINESS_HOURS_MS)
        },
        // 9. Benign CI metadata update on existing AOAI with omitted location -> MUST NOT FP on AL-08
        MandatoryArmEvent {
            is_new_resource: false,
            location: String::new(),
            resource_id: String::from("/subscriptions/sub-approved-01/resourceGroups/rg/providers/Microsoft.CognitiveServices/accounts/aoai-ok"),
            ..arm_ev("Microsoft.CognitiveServices/accounts/write", "sp-ci@example.invalid", KST_BUSINESS_HOURS_MS)
        },
        // 10. Approved AOAI deployment using mixed-case map key -> MUST NOT FP on AL-20
        MandatoryArmEvent {
            deployment_model: String::from("gpt-4o-mini"),
            deployment_capacity: Some(30),
            resource_id: String::from("/subscriptions/sub-approved-01/resourceGroups/rg/providers/Microsoft.CognitiveServices/accounts/aoai-ok/deployments/d1"),
            ..arm_ev("Microsoft.CognitiveServices/accounts/deployments/write", "sp-ci@example.invalid", KST_BUSINESS_HOURS_MS)
        },
    ];

    // 11. Allowlisted Observer calling appsettings/list 5x from known IP -> MUST NOT self-alert AL-03!
    for i in 0..5 {
        events.push(MandatoryArmEvent {
            caller_ip: String::from("10.10.0.5"),
            ..arm_ev(
                "Microsoft.Web/sites/config/appsettings/list/action",
                "mi-fdai-observer@example.invalid",
                KST_BUSINESS_HOURS_MS + i * 1_000,
            )
        });
    }

    // 12. Repeated Failed/Denied recon (3x within 10m on elevateAccess) -> MUST alert AL-12 once
    for i in 0..3 {
        events.push(MandatoryArmEvent {
            status: String::from("Failed"),
            ..arm_ev(
                "Microsoft.Authorization/elevateAccess/action",
                "recon-bot@example.invalid",
                KST_BUSINESS_HOURS_MS + i * 5_000,
            )
        });
    }

    let input = MandatoryMonitoringInput {
        now_ms: KST_BUSINESS_HOURS_MS + 60_000,
        arm_events: events,
        ..MandatoryMonitoringInput::default()
    };
    let report = evaluate_mandatory_monitoring(&input, &policy);

    assert_eq!(report.control_statuses.get("fdai.mon.al-14"), Some(&MandatoryEvaluationStatus::Violated));
    assert!(!report.findings.iter().any(|f| f.control_id == "fdai.mon.al-14" && f.actor == "sp-ci@example.invalid"));
    assert_eq!(report.control_statuses.get("fdai.mon.al-15"), Some(&MandatoryEvaluationStatus::Violated));
    assert_eq!(report.control_statuses.get("fdai.mon.al-06"), Some(&MandatoryEvaluationStatus::Violated));
    assert!(report.findings.iter().any(|f| {
        f.control_id == "fdai.mon.ex-03"
            && f.actor == "target-user@example.invalid"
            && f.evidence.iter().any(|e| e == "prior_rbac_2hop=true")
    }));
    assert!(!report.findings.iter().any(|f| f.target_resource.ends_with("nsg-out")));
    assert!(report.findings.iter().any(|f| f.target_resource.ends_with("nsg-in")));
    assert!(report.findings.iter().any(|f| f.control_id == "fdai.mon.al-10" && f.target_resource.ends_with("stopen01")));
    assert!(report.findings.iter().any(|f| f.control_id == "fdai.mon.al-21" && f.target_resource.ends_with("stopen01")));
    assert_eq!(report.control_statuses.get("fdai.mon.al-08"), Some(&MandatoryEvaluationStatus::Compliant));
    assert_eq!(report.control_statuses.get("fdai.mon.al-20"), Some(&MandatoryEvaluationStatus::Compliant));
    assert_eq!(report.control_statuses.get("fdai.mon.al-03"), Some(&MandatoryEvaluationStatus::Compliant));
    assert_eq!(
        report.findings.iter().filter(|f| f.control_id == "fdai.mon.al-12" && f.actor == "recon-bot@example.invalid").count(),
        1
    );
}

#[test]
fn wave3_and_fp_fn_noise_audit_dedup_kudu_ntanet_entra_kv_aoai_and_ex06() {
    let mut policy = MandatoryMonitoringPolicy {
        enable_kudu_artifact_probe: true,
        i5_filename_case_insensitive: true,
        allowed_egress_cidrs: vec![String::from("203.0.113.0/24")],
        break_glass_accounts: vec![String::from("bg-emergency@example.invalid")],
        allowed_kv_service_callers: vec![String::from("mi-backup-svc")],
        ..MandatoryMonitoringPolicy::default()
    };
    // Mixed-case Key Vault & AOAI keys to confirm case-insensitive lookup
    policy.known_kv_callers.insert(
        String::from("/subscriptions/Sub-1/resourceGroups/RG/providers/Microsoft.KeyVault/vaults/KV-Prod"),
        BTreeSet::from([String::from("mi-app-01")]),
    );
    policy.known_aoai_callers.insert(
        String::from("/subscriptions/Sub-1/resourceGroups/RG/providers/Microsoft.CognitiveServices/accounts/AOAI-PE"),
        BTreeSet::from([String::from("mi-core-llm")]),
    );

    // Kudu i5 benign web-word FP exclusion & case-insensitive matching
    assert!(is_suspicious_i5_filename_with_options("I9x0k2.py", true));
    assert!(!is_suspicious_i5_filename_with_options("images.png", true));
    assert!(!is_suspicious_i5_filename_with_options("inline.css", true));

    // Over-alerting deduplication test: 8 repeated AL-01 calls within 10m -> 1 finding + 7 suppressed
    let burst_events: Vec<MandatoryArmEvent> = (0..8)
        .map(|i| arm_ev("Microsoft.Web/sites/publishxml/action", "attacker@example.invalid", KST_BUSINESS_HOURS_MS + i * 5_000))
        .collect();

    let input = MandatoryMonitoringInput {
        now_ms: KST_BUSINESS_HOURS_MS + 60_000,
        arm_events: burst_events,
        kudu_artifact_snapshots: vec![KuduArtifactProbeSnapshot {
            resource_id: String::from("/subscriptions/s/resourceGroups/rg/providers/Microsoft.Web/sites/app-kudu"),
            subscription_id: String::from("s"),
            timestamp_ms: KST_BUSINESS_HOURS_MS,
            is_stopped: false,
            // Benign "images.png" and "ssh-agent" must NOT trigger; "nc" MUST trigger!
            new_wwwroot_or_webjobs_files: vec![String::from("wwwroot/images.png")],
            observed_webjobs: Vec::new(),
            running_processes: vec![String::from("ssh-agent"), String::from("/usr/bin/nc")],
            new_trace_files: Vec::new(),
        }],
        entra_signins: vec![
            // Benign OS broker single-factor -> MUST NOT FP on EX-02
            EntraSignInRecord {
                timestamp_ms: KST_BUSINESS_HOURS_MS,
                user_principal_name: String::from("user@example.invalid"),
                error_code: Some(0),
                authentication_requirement: String::from("singleFactorAuthentication"),
                app_display_name: String::from("Windows Sign In"),
                ..EntraSignInRecord::default()
            },
            // Break-Glass account -> MUST alert EX-02 with direct SMS
            EntraSignInRecord {
                timestamp_ms: KST_BUSINESS_HOURS_MS,
                user_principal_name: String::from("bg-emergency@example.invalid"),
                error_code: Some(0),
                authentication_requirement: String::from("multiFactorAuthentication"),
                app_display_name: String::from("Azure Portal"),
                ..EntraSignInRecord::default()
            },
        ],
        entra_risk_events: vec![
            // Dismissed risk event -> MUST NOT FP
            EntraRiskEventSample {
                timestamp_ms: KST_BUSINESS_HOURS_MS,
                user_principal_name: String::from("cleared@example.invalid"),
                ip_address: String::from("198.51.100.1"),
                risk_event_type: String::from("impossibleTravel"),
                risk_level: String::from("high"),
                risk_state: String::from("dismissed"),
            },
            // Active risk event -> MUST alert EX-01
            EntraRiskEventSample {
                timestamp_ms: KST_BUSINESS_HOURS_MS,
                user_principal_name: String::from("compromised@example.invalid"),
                ip_address: String::from("198.51.100.2"),
                risk_event_type: String::from("leakedCredentials"),
                risk_level: String::from("high"),
                risk_state: String::from("atRisk"),
            },
        ],
        entra_ca_policy_events: vec![EntraCaPolicyAuditEvent {
            timestamp_ms: KST_BUSINESS_HOURS_MS,
            actor: String::from("rogue-admin@example.invalid"),
            source_ip: String::from("198.51.100.9"),
            policy_name: String::from("Require MFA for Admins"),
            operation: String::from("Delete conditional access policy"),
            result_status: String::from("success"),
        }],
        egress_flow_samples: vec![
            // NTANetAnalytics record with allowlisted IP + numeric stats -> MUST NOT FP!
            EgressFlowSample {
                timestamp_ms: KST_BUSINESS_HOURS_MS,
                source_resource_id: String::from("/subscriptions/s/resourceGroups/rg/providers/Microsoft.Network/virtualNetworks/vnet-ok"),
                subscription_id: String::from("s"),
                destination: String::from("203.0.113.42|1|0|0|0|1024|2048"),
                bytes_sent: 2048,
                vnet_route_all_disabled: false,
                telemetry_source: String::from("vnet_flow_log"),
            },
            // NTANetAnalytics record with unapproved external IP -> MUST alert EX-04
            EgressFlowSample {
                timestamp_ms: KST_BUSINESS_HOURS_MS,
                source_resource_id: String::from("/subscriptions/s/resourceGroups/rg/providers/Microsoft.Network/virtualNetworks/vnet-bad"),
                subscription_id: String::from("s"),
                destination: String::from("203.0.113.42|1|0 198.51.100.77|2|0"),
                bytes_sent: 4096,
                vnet_route_all_disabled: false,
                telemetry_source: String::from("vnet_flow_log"),
            },
        ],
        sp_audit_events: vec![
            // Benign metadata update -> MUST NOT FP
            EntraSpAuditEvent {
                timestamp_ms: KST_BUSINESS_HOURS_MS,
                actor: String::from("admin@example.invalid"),
                source_ip: String::from("10.0.0.1"),
                target_sp_id: String::from("sp-benign"),
                operation: String::from("Update service principal"),
                result_status: String::from("success"),
                ..EntraSpAuditEvent::default()
            },
            // OIDC Federated Identity Credential backdoor -> MUST alert EX-07
            EntraSpAuditEvent {
                timestamp_ms: KST_BUSINESS_HOURS_MS,
                actor: String::from("rogue@example.invalid"),
                source_ip: String::from("198.51.100.5"),
                target_sp_id: String::from("sp-prod"),
                operation: String::from("Add federated identity credential"),
                result_status: String::from("success"),
                ..EntraSpAuditEvent::default()
            },
        ],
        sp_signin_samples: vec![
            // Managed Identity during warmup -> Abstained (no IPv6/Azure MI FP)
            SpSignInSample {
                timestamp_ms: KST_BUSINESS_HOURS_MS,
                sp_id: String::from("mi-prod"),
                source_ip: String::from("20.194.10.5"),
                resource_name: String::from("Key Vault"),
                baseline_sample_days: 3,
                is_managed_identity: true,
                ..SpSignInSample::default()
            },
            // Non-MI SP during warmup from external IP -> Violated (warmup blind spot closed)
            SpSignInSample {
                timestamp_ms: KST_BUSINESS_HOURS_MS,
                sp_id: String::from("sp-new-ext"),
                source_ip: String::from("198.51.100.88"),
                resource_name: String::from("ARM"),
                baseline_sample_days: 2,
                is_managed_identity: false,
                ..SpSignInSample::default()
            },
        ],
        kv_access_samples: vec![
            // Allowlisted KV service caller -> MUST NOT FP on new_caller
            KeyVaultAccessSample {
                timestamp_ms: KST_BUSINESS_HOURS_MS,
                vault_id: String::from("/subscriptions/sub-1/resourcegroups/rg/providers/microsoft.keyvault/vaults/kv-prod"),
                subscription_id: String::from("sub-1"),
                caller: String::from("mi-backup-svc"),
                caller_object_id: String::new(),
                source_ip: String::from("10.0.0.8"),
                secret_read_count: 5,
                operation_name: String::from("KeyBackup"),
                baseline_sample_days: None,
            },
            // Unknown caller performing KeyDecrypt -> MUST alert EX-09
            KeyVaultAccessSample {
                timestamp_ms: KST_BUSINESS_HOURS_MS,
                vault_id: String::from("/subscriptions/sub-1/resourcegroups/rg/providers/microsoft.keyvault/vaults/kv-prod"),
                subscription_id: String::from("sub-1"),
                caller: String::from("rogue-oid"),
                caller_object_id: String::new(),
                source_ip: String::from("198.51.100.55"),
                secret_read_count: 1,
                operation_name: String::from("KeyDecrypt"),
                baseline_sample_days: None,
            },
        ],
        aoai_usage_samples: vec![
            // Private Endpoint masked IP 0.0.0.0 with known caller -> MUST NOT FP
            AoaiUsageWindowSample {
                timestamp_ms: KST_BUSINESS_HOURS_MS,
                resource_id: String::from("/subscriptions/sub-1/resourcegroups/rg/providers/microsoft.cognitiveservices/accounts/aoai-pe"),
                subscription_id: String::from("sub-1"),
                caller_ip: String::from("0.0.0.0"),
                caller_identity: String::from("mi-core-llm"),
                total_tokens: 5_000,
                baseline_tokens_avg: 4_000,
                baseline_sample_days: 14,
                ..AoaiUsageWindowSample::default()
            },
            // Private Endpoint unknown caller identity -> MUST alert EX-10
            AoaiUsageWindowSample {
                timestamp_ms: KST_BUSINESS_HOURS_MS,
                resource_id: String::from("/subscriptions/sub-1/resourcegroups/rg/providers/microsoft.cognitiveservices/accounts/aoai-pe"),
                subscription_id: String::from("sub-1"),
                caller_ip: String::from("0.0.0.0"),
                caller_identity: String::from("rogue-pe-caller"),
                total_tokens: 1_000,
                baseline_tokens_avg: 4_000,
                baseline_sample_days: 14,
                ..AoaiUsageWindowSample::default()
            },
        ],
        telemetry_table_health: vec![TelemetryTableHealth {
            table_name: String::from("AppServiceAuditLogs"),
            subscription_id: String::from("sub-1"),
            row_count_24h: 0,
        }],
        ..MandatoryMonitoringInput::default()
    };

    let report = evaluate_mandatory_monitoring(&input, &policy);

    // 1. Over-alerting deduplication collapsed 8 AL-01 calls into 1 finding with 7 suppressed
    assert_eq!(report.suppressed_duplicate_count, 7);
    let al01_findings: Vec<_> = report
        .findings
        .iter()
        .filter(|f| f.control_id == "fdai.mon.al-01")
        .collect();
    assert_eq!(al01_findings.len(), 1);
    assert!(al01_findings[0]
        .evidence
        .iter()
        .any(|e| e == "suppressed_duplicates=7"));

    // 2. Kudu: `nc` caught, `ssh-agent` and `images.png` NOT in evidence
    let kudu = report
        .findings
        .iter()
        .find(|f| f.control_id == "fdai.mon.pq-03" && f.actor == "kudu-artifact-probe")
        .expect("kudu finding");
    assert!(kudu.evidence.iter().any(|e| e.contains("/usr/bin/nc")));
    assert!(!kudu.evidence.iter().any(|e| e.contains("ssh-agent") || e.contains("images.png")));

    // 3. EX-01 active risk caught, dismissed suppressed
    assert!(report.findings.iter().any(|f| f.control_id == "fdai.mon.ex-01" && f.actor == "compromised@example.invalid"));
    assert!(!report.findings.iter().any(|f| f.actor == "cleared@example.invalid"));

    // 4. EX-02 Break-Glass & CA delete caught, Windows Sign In suppressed
    assert!(report.findings.iter().any(|f| f.control_id == "fdai.mon.ex-02" && f.actor == "bg-emergency@example.invalid" && f.direct_azure_alert_sms));
    assert!(report.findings.iter().any(|f| f.control_id == "fdai.mon.ex-02" && f.actor == "rogue-admin@example.invalid"));
    assert!(!report.findings.iter().any(|f| f.actor == "user@example.invalid"));

    // 5. EX-04 NTANetAnalytics numeric counters ignored, unapproved IP caught
    assert!(!report.findings.iter().any(|f| f.target_resource.ends_with("vnet-ok")));
    assert!(report.findings.iter().any(|f| f.target_resource.ends_with("vnet-bad")));

    // 6. EX-07 OIDC FIC caught, benign metadata update suppressed
    assert!(report.findings.iter().any(|f| f.control_id == "fdai.mon.ex-07" && f.target_resource == "sp-prod"));
    assert!(!report.findings.iter().any(|f| f.target_resource == "sp-benign"));

    // 7. EX-08 MI warmup abstained, external SP warmup violated
    assert!(report.findings.iter().any(|f| f.control_id == "fdai.mon.ex-08" && f.actor == "mi-prod" && f.status == MandatoryEvaluationStatus::Abstained));
    assert!(report.findings.iter().any(|f| f.control_id == "fdai.mon.ex-08" && f.actor == "sp-new-ext" && f.status == MandatoryEvaluationStatus::Violated));

    // 8. EX-09 KeyDecrypt rogue caught, allowlisted service caller suppressed
    assert!(report.findings.iter().any(|f| f.control_id == "fdai.mon.ex-09" && f.actor == "rogue-oid"));
    assert!(!report.findings.iter().any(|f| f.control_id == "fdai.mon.ex-09" && f.actor == "mi-backup-svc"));

    // 9. EX-10 PE unknown caller caught, known caller with masked 0.0.0.0 IP suppressed
    assert!(report.findings.iter().any(|f| f.control_id == "fdai.mon.ex-10" && f.actor == "rogue-pe-caller"));
    assert!(!report.findings.iter().any(|f| f.control_id == "fdai.mon.ex-10" && f.actor == "mi-core-llm"));

    // 10. Telemetry silence recorded as Abstained
    assert!(report.findings.iter().any(|f| {
        f.status == MandatoryEvaluationStatus::Abstained
            && f.evidence.iter().any(|e| e == "telemetry_silence_table=AppServiceAuditLogs")
    }));

    // 11. EX-06 ScaleAoaiDeploymentToZero requires explicit deployment_name
    let mut scale_prop = CostContainmentProposal {
        proposal_id: String::from("prop-scale-01"),
        trigger: CostUsageSpikeSample {
            timestamp_ms: KST_BUSINESS_HOURS_MS,
            resource_id: String::from("/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.CognitiveServices/accounts/aoai-1"),
            subscription_id: String::from("sub-1"),
            metric_name: String::from("GeneratedTokens"),
            current_value: 900_000,
            threshold_value: 250_000,
            budget_percent_used: None,
        },
        action: CostContainmentActionKind::ScaleAoaiDeploymentToZero,
        target_resource_ids: vec![String::from("/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.CognitiveServices/accounts/aoai-1")],
        deployment_name: None,
        safeguards: CostContainmentSevenSafeguards {
            stop_condition: String::from("tokens < 50k"),
            tested_rollback_plan: String::from("restore TPM capacity"),
            blast_radius_resources: 1,
            dry_run_passed: true,
            logical_target_lock_id: String::from("lock-1"),
            idempotency_key: String::from("idem-1"),
            two_phase_audit_token: String::from("audit-1"),
        },
    };
    let auth = CostContainmentAuthorization::HumanApproved {
        approver_id: String::from("owner@example.invalid"),
        approval_ticket_id: String::from("CHG-100"),
    };
    assert!(matches!(
        evaluate_cost_containment_gate(&scale_prop, &auth, "fdai-executor-mi"),
        CostContainmentGateDecision::Denied { .. }
    ));
    scale_prop.deployment_name = Some(String::from("gpt-4o-mini"));
    assert!(matches!(
        evaluate_cost_containment_gate(&scale_prop, &auth, "fdai-executor-mi"),
        CostContainmentGateDecision::ApprovedForGovernedExecution { .. }
    ));
}

#[test]
fn audit_bug04_bug05_bug06_bug08_and_policy_readiness_never_false_green() {
    // 1. BUG-04: Empty input MUST mark every control Unobserved (NEVER Compliant false-green)
    let default_policy = MandatoryMonitoringPolicy::default();
    let empty_report = evaluate_mandatory_monitoring(
        &MandatoryMonitoringInput {
            now_ms: KST_BUSINESS_HOURS_MS,
            ..MandatoryMonitoringInput::default()
        },
        &default_policy,
    );
    assert_eq!(empty_report.unobserved_count, MANDATORY_CONTROL_COUNT);
    assert!(empty_report
        .control_statuses
        .values()
        .all(|&st| st == MandatoryEvaluationStatus::Unobserved));
    assert!(
        empty_report
            .policy_advisories
            .iter()
            .any(|a| a.code == "kudu_artifact_probe_disabled_by_policy"),
        "Kudu opt-in disabled state must always surface even when no Kudu snapshots were passed"
    );

    // 2. Policy-dependent readiness report surfaces disabled observer, failed policy load,
    //    missing allowlists/baselines, telemetry silence, and external Azure prerequisites.
    let readiness_disabled = evaluate_mandatory_monitoring_readiness(
        &default_policy,
        &MandatoryMonitoringRuntimeContext {
            observer_enabled: false,
            scheduler_enabled: false,
            policy_load_error: Some(String::from("invalid_json")),
            live_observer_connected: true,
            ..MandatoryMonitoringRuntimeContext::default()
        },
    );
    assert!(readiness_disabled.false_healthy_blocked);
    assert_eq!(readiness_disabled.overall_status, "disabled_by_policy");
    assert_eq!(readiness_disabled.disabled_by_policy_count, MANDATORY_CONTROL_COUNT);
    assert!(readiness_disabled
        .advisories
        .iter()
        .any(|a| a.code == "policy_file_load_failed"));
    assert!(readiness_disabled
        .advisories
        .iter()
        .any(|a| a.code == "prereq_entra_p2_identity_protection"));

    let readiness_silent = evaluate_mandatory_monitoring_readiness(
        &default_policy,
        &MandatoryMonitoringRuntimeContext {
            observer_enabled: true,
            scheduler_enabled: false,
            live_observer_connected: true,
            observed_tables: vec![TelemetryTableHealth {
                table_name: String::from("SigninLogs"),
                subscription_id: String::from("sub-1"),
                row_count_24h: 0,
            }],
            ..MandatoryMonitoringRuntimeContext::default()
        },
    );
    assert_eq!(readiness_silent.overall_status, "degraded_telemetry_silence");
    assert!(readiness_silent.degraded_silence_count >= 2);
    assert!(readiness_silent.controls.iter().any(|c| {
        c.control_id == "fdai.mon.ex-01"
            && c.operational_state == ControlOperationalState::DegradedTelemetrySilence
    }));

    // 3. BUG-05: Async ARM Started + Accepted + Succeeded for ONE allowed caller config/list
    //    MUST NOT triple-count into count_10m >= 3 false repetition alert!
    let mut policy = MandatoryMonitoringPolicy {
        allowed_key_callers: vec![String::from("sp-ops@example.invalid")],
        ..MandatoryMonitoringPolicy::default()
    };
    policy.known_ips_by_actor.insert(
        String::from("sp-ops@example.invalid"),
        BTreeSet::from([String::from("10.0.0.10")]),
    );
    let lifecycle_events = vec![
        MandatoryArmEvent {
            status: String::from("Started"),
            caller_ip: String::from("10.0.0.10"),
            ..arm_ev("Microsoft.Web/sites/config/list/action", "sp-ops@example.invalid", KST_BUSINESS_HOURS_MS)
        },
        MandatoryArmEvent {
            status: String::from("Accepted"),
            caller_ip: String::from("10.0.0.10"),
            ..arm_ev("Microsoft.Web/sites/config/list/action", "sp-ops@example.invalid", KST_BUSINESS_HOURS_MS + 1_000)
        },
        MandatoryArmEvent {
            status: String::from("Succeeded"),
            caller_ip: String::from("10.0.0.10"),
            ..arm_ev("Microsoft.Web/sites/config/list/action", "sp-ops@example.invalid", KST_BUSINESS_HOURS_MS + 2_000)
        },
        // 4. BUG-06: RFC1918 10.0.0.0/8 inbound NSG allow MUST NOT false-positive as internet-open!
        MandatoryArmEvent {
            nsg_source_prefix: String::from("10.0.0.0/8"),
            nsg_access: String::from("Allow"),
            nsg_direction: String::from("Inbound"),
            resource_id: String::from("/subscriptions/s/resourceGroups/rg/providers/Microsoft.Network/networkSecurityGroups/nsg-rfc1918"),
            ..arm_ev("Microsoft.Network/networkSecurityGroups/securityRules/write", "ops@example.invalid", KST_BUSINESS_HOURS_MS)
        },
    ];

    // 5. BUG-08: Busy app during <14d warmup (partial avg 80 MiB, current 60 MiB) MUST abstain, NOT FP!
    let warmup_busy_app = AppServiceTrafficSample {
        resource_id: String::from("/subscriptions/s/resourceGroups/rg/providers/Microsoft.Web/sites/app-busy-warmup"),
        subscription_id: String::from("s"),
        timestamp_ms: KST_OFF_HOURS_MS,
        bytes_sent: 60 * 1024 * 1024,
        bytes_sent_14d_avg: 80 * 1024 * 1024,
        baseline_sample_days: 6,
        ..AppServiceTrafficSample::default()
    };

    let rep = evaluate_mandatory_monitoring(
        &MandatoryMonitoringInput {
            now_ms: KST_OFF_HOURS_MS,
            arm_events: lifecycle_events,
            app_traffic_samples: vec![warmup_busy_app],
            ..MandatoryMonitoringInput::default()
        },
        &policy,
    );
    assert_eq!(rep.control_statuses.get("fdai.mon.al-03"), Some(&MandatoryEvaluationStatus::Compliant));
    assert_eq!(rep.control_statuses.get("fdai.mon.al-10"), Some(&MandatoryEvaluationStatus::Compliant));
    assert_eq!(rep.control_statuses.get("fdai.mon.pq-01"), Some(&MandatoryEvaluationStatus::Abstained));

    // 6. P3-07/P3-12/P4-02/P4-05/P4-08/P4-10: Log observer query error, 6 DINE policies (incl. Function Apps),
    //    P2D Azure Monitor limit advisory, AL-12 tenant AuditLogs prereq, live 503 webhook Blocker,
    //    Entra-only Info distinction, policy_load_error control elevation, and Kudu empty_approved_webjobs.
    let readiness_log_err = evaluate_mandatory_monitoring_readiness(
        &default_policy,
        &MandatoryMonitoringRuntimeContext {
            observer_enabled: true,
            scheduler_enabled: true,
            live_observer_connected: true,
            webhook_auth_configured: false,
            webhook_entra_auth_available: false,
            log_observer_error: Some(String::from("403_missing_log_analytics_reader")),
            ..MandatoryMonitoringRuntimeContext::default()
        },
    );
    assert!(
        readiness_log_err
            .advisories
            .iter()
            .any(|a| a.code == "log_observer_query_error"),
        "azure_log_observer query errors must surface as explicit readiness warning"
    );
    let dine_adv = readiness_log_err
        .advisories
        .iter()
        .find(|a| a.code == "prereq_dine_existing_resource_remediation")
        .expect("DINE remediation advisory");
    assert!(
        dine_adv.remediation_en.contains("DineAppServiceSlotDiagnostics")
            && dine_adv.remediation_en.contains("DineFunctionAppDiagnostics"),
        "DINE remediation advisory must include all 6 policies including App Service Slots and Function Apps"
    );
    assert!(
        readiness_log_err
            .advisories
            .iter()
            .any(|a| a.code == "prereq_azure_monitor_log_alert_p2d_limit"),
        "Azure Monitor Log Alerts v2 P2D (48h) ceiling must be explicitly surfaced to operators"
    );
    let al12_entry = readiness_log_err
        .controls
        .iter()
        .find(|c| c.control_id == "fdai.mon.al-12")
        .expect("fdai.mon.al-12 entry");
    assert!(
        al12_entry
            .external_prerequisites_en
            .iter()
            .any(|p| p.contains("AuditLogs")),
        "AL-12 must surface tenant-root Entra AuditLogs prerequisite"
    );
    let wh_blocker = readiness_log_err
        .advisories
        .iter()
        .find(|a| a.code == "webhook_auth_not_configured")
        .expect("missing both shared token and Entra auth on live observer must emit advisory");
    assert_eq!(
        wh_blocker.severity,
        ReadinessAdvisorySeverity::Blocker,
        "missing both shared token and Entra JWT auth causes HTTP 503 and must be a Blocker"
    );

    let readiness_entra_only = evaluate_mandatory_monitoring_readiness(
        &MandatoryMonitoringPolicy {
            enable_kudu_artifact_probe: true,
            ..MandatoryMonitoringPolicy::default()
        },
        &MandatoryMonitoringRuntimeContext {
            observer_enabled: true,
            scheduler_enabled: true,
            live_observer_connected: true,
            webhook_auth_configured: false,
            webhook_entra_auth_available: true,
            policy_load_error: Some(String::from("invalid_json_at_line_1")),
            ..MandatoryMonitoringRuntimeContext::default()
        },
    );
    assert!(
        readiness_entra_only
            .advisories
            .iter()
            .any(|a| a.code == "webhook_entra_aad_auth_only"
                && a.severity == ReadinessAdvisorySeverity::Info),
        "Entra aad_auth without shared token should emit Info webhook_entra_aad_auth_only"
    );
    assert!(
        readiness_entra_only
            .advisories
            .iter()
            .any(|a| a.code == "empty_approved_webjobs"),
        "enabled Kudu probe with empty approved_webjobs must surface advisory"
    );
    assert_eq!(readiness_entra_only.overall_status, "policy_load_failed");
    assert_eq!(
        readiness_entra_only.needs_configuration_count,
        MANDATORY_CONTROL_COUNT,
        "policy_load_error must elevate every control to NeedsPolicyConfiguration"
    );
}

#[test]
fn pass5_audit_blocker_overall_status_invalid_dsn_and_full_control_prereqs_and_quota() {
    // P5-04: Even with every allowlist, baseline, and observed control populated, a Blocker
    // advisory (`webhook_auth_not_configured` -> HTTP 503) MUST prevent false-green readiness
    // (`overall_status == "blocked_by_configuration"`) and elevate affected controls to
    // `NeedsPolicyConfiguration`.
    let mut full_policy = MandatoryMonitoringPolicy {
        cicd_principals: vec![String::from("sp-cicd")],
        allowed_key_callers: vec![String::from("sp-ops")],
        allowed_observer_principals: vec![String::from("mi-observer")],
        allowed_rbac_callers: vec![String::from("admin-ops")],
        approved_ai_subscriptions: vec![String::from("sub-1")],
        approved_ai_regions: vec![String::from("koreacentral")],
        approved_slot_names: vec![String::from("staging")],
        approved_webjobs: vec![String::from("nightly")],
        allowed_egress_destinations: vec![String::from("microsoft.com")],
        allowed_egress_cidrs: vec![String::from("10.0.0.0/8")],
        enable_kudu_artifact_probe: true,
        ..MandatoryMonitoringPolicy::default()
    };
    full_policy
        .approved_aoai_model_max_capacity
        .insert(String::from("gpt-4o"), 50);
    full_policy
        .known_ips_by_actor
        .insert(String::from("sp-ops"), BTreeSet::from([String::from("10.0.0.5")]));
    full_policy
        .known_kv_callers
        .insert(String::from("kv-1"), BTreeSet::from([String::from("oid-1")]));
    full_policy
        .known_aoai_ips
        .insert(String::from("aoai-1"), BTreeSet::from([String::from("10.0.0.9")]));

    let mut all_compliant = BTreeMap::new();
    for cid in mandatory_control_ids() {
        all_compliant.insert(String::from(cid), MandatoryEvaluationStatus::Compliant);
    }
    let clean_report = MandatoryMonitoringReport {
        evaluated_at_ms: 1_768_440_000_000,
        total_controls_registered: MANDATORY_CONTROL_COUNT,
        control_statuses: all_compliant,
        ..MandatoryMonitoringReport::default()
    };

    let blocked = evaluate_mandatory_monitoring_readiness(
        &full_policy,
        &MandatoryMonitoringRuntimeContext {
            observer_enabled: true,
            scheduler_enabled: true,
            pg_persistence_configured: true,
            live_observer_connected: true,
            webhook_auth_configured: false,
            webhook_entra_auth_available: false,
            last_report: Some(clean_report.clone()),
            ..MandatoryMonitoringRuntimeContext::default()
        },
    );
    assert_eq!(
        blocked.overall_status, "blocked_by_configuration",
        "Blocker advisory must block false-green healthy_with_prerequisites_verified"
    );
    assert!(blocked.blocker_count >= 1);
    let al01_state = blocked
        .controls
        .iter()
        .find(|c| c.control_id == "fdai.mon.al-01")
        .expect("al-01")
        .operational_state;
    assert_eq!(
        al01_state,
        ControlOperationalState::NeedsPolicyConfiguration,
        "controls attached to a Blocker advisory must not report Active/ActiveWithCaveats"
    );

    // P5-05 + P5-04: Invalid PG DSN (`pg_persistence_configured = false` + `pg_persistence_error = Some`)
    // must emit `pg_persistence_error` (not `pg_persistence_not_configured`) and `degraded_persistence`.
    let bad_dsn = evaluate_mandatory_monitoring_readiness(
        &full_policy,
        &MandatoryMonitoringRuntimeContext {
            observer_enabled: true,
            scheduler_enabled: true,
            pg_persistence_configured: false,
            pg_persistence_error: Some(String::from("invalid_pg_dsn(FDAI_DATABASE_URL): bad url")),
            live_observer_connected: true,
            webhook_auth_configured: true,
            last_report: Some(clean_report),
            ..MandatoryMonitoringRuntimeContext::default()
        },
    );
    assert_eq!(bad_dsn.overall_status, "degraded_persistence");
    assert!(bad_dsn
        .advisories
        .iter()
        .any(|a| a.code == "pg_persistence_error"));
    assert!(!bad_dsn
        .advisories
        .iter()
        .any(|a| a.code == "pg_persistence_not_configured"));

    // P5-10: Azure 100-rule Activity Log Alert hard quota advisory + non-empty bilingual prereqs
    // on every control (zero "-" gaps).
    let quota_adv = bad_dsn
        .advisories
        .iter()
        .find(|a| a.code == "prereq_activity_log_100_rule_quota")
        .expect("Azure 100-rule Activity Log quota advisory must exist");
    // al-01..al-32 except al-31, which has no native alert rule.
    assert_eq!(quota_adv.affected_controls.len(), 31);
    assert!(!quota_adv.affected_controls.iter().any(|c| c == "fdai.mon.al-31"));
    assert!(quota_adv.summary_en.contains("100"));
    assert!(quota_adv.remediation_en.contains("activity_log_alert_count"));
    assert!(quota_adv.summary_ko.contains("100"));
    for ctrl in &bad_dsn.controls {
        assert!(
            !ctrl.external_prerequisites_en.is_empty() && !ctrl.external_prerequisites_ko.is_empty(),
            "control {} must surface bilingual Azure prerequisites",
            ctrl.control_id
        );
    }
}
