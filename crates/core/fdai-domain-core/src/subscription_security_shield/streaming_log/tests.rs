// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Streaming log evaluator unit tests (SRP test module).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::subscription_security_shield::cross_plane_correlator::{
    AoaiDiagnosticRecord, ArmActivityRecord, MgRbacAssignmentRecord,
};
use crate::subscription_security_shield::entra_signin_detector::{
    classify_entra_error_code, EntraSignInErrorClass, EntraSignInRecord,
};
use crate::subscription_security_shield::m365_audit_detector::M365AuditRecord;
use crate::subscription_security_shield::streaming_log::{
    StreamingCrossPlaneAggregator, StreamingEntraSignInEvaluator, StreamingM365AuditEvaluator,
    StreamingWindowBudget,
};

#[test]
fn streaming_entra_exceeds_cap_with_bounded_actor_eviction_and_prewarm_travel() {
    let report_start = 1_764_720_000_000_i64;
    let report_end = report_start + 86_400_000;
    let budget = StreamingWindowBudget {
        max_tracked_actors: 64,
        max_tracked_ips: 64,
        max_signals: 256,
        max_forensic_items: 256,
        eviction_horizon_ms: 12 * 3_600 * 1_000,
        report_from_ms: Some(report_start),
        report_to_ms: Some(report_end),
    };
    let mut eval = StreamingEntraSignInEvaluator::new(budget);

    let prewarm = EntraSignInRecord {
        timestamp_ms: report_start - 2 * 3_600 * 1_000,
        user_principal_name: String::from("alice@contoso.invalid"),
        ip_address: String::from("203.0.113.10"),
        error_code: Some(0),
        country_or_region: String::from("KR"),
        latitude: Some(37.5665),
        longitude: Some(126.9780),
        ..Default::default()
    };
    eval.push_record(&prewarm, "entra.jsonl.gz", 1);

    let ny = EntraSignInRecord {
        timestamp_ms: report_start + 3_600 * 1_000,
        user_principal_name: String::from("alice@contoso.invalid"),
        ip_address: String::from("198.51.100.77"),
        error_code: Some(0),
        country_or_region: String::from("US"),
        latitude: Some(40.7128),
        longitude: Some(-74.0060),
        ..Default::default()
    };
    eval.push_record(&ny, "entra.jsonl.gz", 2);

    for i in 0..4_200_u64 {
        let benign = EntraSignInRecord {
            timestamp_ms: report_start + 7_200_000 + (i as i64) * 10,
            user_principal_name: format!("benign-{i}@contoso.invalid"),
            ip_address: format!("10.0.{}.{}", (i / 250) % 250, i % 250),
            error_code: Some(50155),
            ..Default::default()
        };
        eval.push_record(&benign, "entra.jsonl.gz", i + 3);
    }

    let report = eval.finish();
    assert_eq!(report.total_rows_seen, 4_202);
    assert_eq!(report.prewarm_rows, 1);
    assert_eq!(report.in_window_rows, 4_201);
    assert!(report.evicted_actors > 0);
    assert_eq!(report.summary.impossible_travel_users, 1);
    assert_eq!(report.summary.benign_noise_suppressed, 4_200);
    assert!(report.suspicious_actors.contains("alice@contoso.invalid"));
}

#[test]
fn streaming_cross_plane_correlates_entra_m365_and_arm_killchain() {
    let now_ms = 1_764_750_000_000_i64;
    let mut entra = StreamingEntraSignInEvaluator::new(StreamingWindowBudget::default());
    let mut m365 = StreamingM365AuditEvaluator::new(StreamingWindowBudget::default());
    let mut cross = StreamingCrossPlaneAggregator::new(StreamingWindowBudget::default());

    let attacker = "compromised@contoso.invalid";
    let attacker_ip = "203.0.113.55";

    entra.push_record(
        &EntraSignInRecord {
            timestamp_ms: now_ms - 600_000,
            user_principal_name: String::from(attacker),
            ip_address: String::from(attacker_ip),
            error_code: Some(0),
            risk_state: String::from("atRisk"),
            risk_level_during_signin: String::from("high"),
            risk_event_types: vec![String::from("maliciousIPAddress")],
            ..Default::default()
        },
        "signins.jsonl.gz",
        10,
    );
    m365.push_record(
        &M365AuditRecord {
            timestamp_ms: now_ms - 300_000,
            actor: String::from(attacker),
            operation: String::from("Update application - Certificates and secrets management"),
            workload: String::from("AzureActiveDirectory"),
            client_ip: String::from(attacker_ip),
            target_app_id: String::from("app-prod-01"),
            secret_display_name: String::from("svc-temp-backdoor"),
            ..Default::default()
        },
        "ual.csv.gz",
        22,
    );
    cross.push_arm_record(
        &ArmActivityRecord {
            timestamp_ms: now_ms - 60_000,
            subscription_id: String::from("sub-001"),
            caller: String::from(attacker),
            caller_ip: String::from(attacker_ip),
            operation: String::from("microsoft.cognitiveservices/accounts/listkeys/action"),
            resource_id: String::from(
                "/subscriptions/sub-001/resourceGroups/rg/providers/Microsoft.CognitiveServices/accounts/aoai1",
            ),
            status: String::from("Succeeded"),
            ..Default::default()
        },
        "arm.jsonl",
        5,
    );

    let e_rep = entra.finish();
    let m_rep = m365.finish();
    let x_rep = cross.correlate(Some(&e_rep), Some(&m_rep), now_ms);

    assert_eq!(e_rep.summary.high_risk_compromises, 1);
    assert_eq!(m_rep.summary.entra_persistence_events, 1);
    assert_eq!(m_rep.summary.suspicious_secret_naming_events, 1);
    assert!(x_rep.shared_ip_bridges >= 1);
    assert!(x_rep.shared_actor_bridges >= 1);
    assert!(x_rep.ap16_killchain_detected);
    assert!(x_rep.forensic_timeline.len() >= 3);
    assert!(!x_rep.remediation_checklist.is_empty());
}

#[test]
fn reverse_chronological_portal_exports_detect_breakout_and_ephemeral_secret() {
    let base_ms = 1_760_000_000_000_i64;
    let budget = StreamingWindowBudget {
        max_tracked_actors: 64,
        max_tracked_ips: 16,
        ..StreamingWindowBudget::default()
    };

    let mut entra = StreamingEntraSignInEvaluator::new(budget.clone());
    entra.push_record(
        &EntraSignInRecord {
            timestamp_ms: base_ms + 300_000,
            user_principal_name: String::from("reverse@contoso.test"),
            ip_address: String::from("198.51.100.44"),
            error_code: Some(0),
            ..Default::default()
        },
        "entra-desc.csv",
        1,
    );
    for i in 1..=5_i64 {
        entra.push_record(
            &EntraSignInRecord {
                timestamp_ms: base_ms + 300_000 - i * 30_000,
                user_principal_name: String::from("reverse@contoso.test"),
                ip_address: String::from("198.51.100.44"),
                error_code: Some(50126),
                explicit_failure: true,
                ..Default::default()
            },
            "entra-desc.csv",
            (i + 1) as u64,
        );
    }
    let e_rep = entra.finish();
    assert_eq!(e_rep.summary.post_denial_breakout_users, 1);

    let mut m365 = StreamingM365AuditEvaluator::new(budget);
    m365.push_record(
        &M365AuditRecord {
            timestamp_ms: base_ms + 600_000,
            actor: String::from("admin@contoso.test"),
            operation: String::from("Update application – Certificates and secrets management"),
            workload: String::from("AzureActiveDirectory"),
            target_app_id: String::from("app-rev-1"),
            is_secret_removal: true,
            ..Default::default()
        },
        "ual-desc.csv",
        1,
    );
    m365.push_record(
        &M365AuditRecord {
            timestamp_ms: base_ms,
            actor: String::from("admin@contoso.test"),
            operation: String::from("Update application – Certificates and secrets management"),
            workload: String::from("AzureActiveDirectory"),
            target_app_id: String::from("app-rev-1"),
            secret_display_name: String::from("ci-temp-key"),
            is_secret_removal: false,
            ..Default::default()
        },
        "ual-desc.csv",
        2,
    );
    for i in 0..4_200_u64 {
        m365.push_record(
            &M365AuditRecord {
                timestamp_ms: base_ms + (i as i64) * 1_000,
                actor: format!("u{i}@contoso.test"),
                operation: String::from("UserLoginFailed"),
                workload: String::from("AzureActiveDirectory"),
                client_ip: format!("203.0.{}.{}", (i / 250) % 250, i % 250),
                ..Default::default()
            },
            "ual-desc.csv",
            i + 3,
        );
    }
    let m_rep = m365.finish();
    assert_eq!(m_rep.summary.ephemeral_app_secret_chains, 1);
    assert_eq!(m_rep.ephemeral_secret_windows.len(), 1);
    assert!(m_rep.category_totals.get("ephemeral_app_secret_chain").copied().unwrap_or(0) >= 1);
    assert!(m_rep.category_totals.get("suspicious_temp_secret_name").copied().unwrap_or(0) >= 1);
    assert!(m_rep.evicted_actors > 0);
}

#[test]
fn stratified_reservoir_prevents_ropc_starvation_and_detects_entra_directory_tampering() {
    let budget = StreamingWindowBudget {
        max_forensic_items: 64,
        max_signals: 64,
        ..Default::default()
    };
    let mut entra = StreamingEntraSignInEvaluator::new(budget.clone());
    let base_ms = 1_765_083_600_000_i64;
    for i in 0..120_i64 {
        entra.push_record(
            &EntraSignInRecord {
                timestamp_ms: base_ms + i * 1_000,
                user_principal_name: String::from("legacy.svc@example.invalid"),
                ip_address: String::from("198.51.100.10"),
                error_code: Some(0),
                authentication_protocol: String::from("ropc"),
                ..Default::default()
            },
            "entra.jsonl",
            (i + 1) as u64,
        );
    }
    for i in 0..5_i64 {
        entra.push_record(
            &EntraSignInRecord {
                timestamp_ms: base_ms + 3_600_000 + i * 5_000,
                user_principal_name: String::from("victim@example.invalid"),
                ip_address: String::from("203.0.113.99"),
                error_code: Some(50126),
                ..Default::default()
            },
            "entra.jsonl",
            (200 + i) as u64,
        );
    }
    entra.push_record(
        &EntraSignInRecord {
            timestamp_ms: base_ms + 3_600_000 + 40_000,
            user_principal_name: String::from("victim@example.invalid"),
            ip_address: String::from("203.0.113.99"),
            error_code: Some(0),
            ..Default::default()
        },
        "entra.jsonl",
        210,
    );
    let e_rep = entra.finish();
    assert_eq!(e_rep.category_totals.get("ropc_bypass").copied(), Some(120));
    assert_eq!(
        e_rep.category_totals.get("post_denial_breakout").copied(),
        Some(1)
    );
    assert!(e_rep
        .forensic_items
        .iter()
        .any(|f| f.category == "post_denial_breakout"));

    let mut m365 = StreamingM365AuditEvaluator::new(budget.clone());
    for (idx, op) in [
        "Update conditional access policy",
        "Admin deleted security info",
        "Set federation settings on domain",
        "Add owner to application",
    ]
    .iter()
    .enumerate()
    {
        m365.push_record(
            &M365AuditRecord {
                timestamp_ms: base_ms + 4_000_000 + (idx as i64) * 1_000,
                actor: String::from("admin@example.invalid"),
                operation: (*op).to_string(),
                workload: String::from("Core Directory"),
                target_hint: String::from("TenantPolicy"),
                ..Default::default()
            },
            "audits.jsonl",
            (idx + 1) as u64,
        );
    }
    let m_rep = m365.finish();
    let agg = StreamingCrossPlaneAggregator::new(budget);
    let cross = agg.correlate(Some(&e_rep), Some(&m_rep), base_ms + 5_000_000);
    assert_eq!(
        cross.category_totals.get("entra_ca_policy_tampering").copied(),
        Some(1)
    );
    assert_eq!(
        cross.category_totals.get("entra_mfa_method_tampering").copied(),
        Some(1)
    );
    assert_eq!(
        cross.category_totals.get("entra_federation_backdoor").copied(),
        Some(1)
    );
    assert_eq!(
        cross.category_totals.get("entra_app_owner_hijack").copied(),
        Some(1)
    );
}

#[test]
fn streaming_covers_all_a1_a9_b1_b7_c1_c5_d_e1_e7_gaps_end_to_end() {
    assert_eq!(classify_entra_error_code(7000222), EntraSignInErrorClass::ExpiredClientSecret);
    assert_eq!(classify_entra_error_code(700027), EntraSignInErrorClass::InvalidClientCertificate);
    assert_eq!(classify_entra_error_code(700016), EntraSignInErrorClass::UnregisteredAppOrSp);

    let base_ms = 1_765_500_000_000_i64;
    let budget = StreamingWindowBudget::default();
    let mut entra = StreamingEntraSignInEvaluator::new(budget.clone());

    // A1: SP multi-IP replay (3 IPs within 60s) + E1 KeyId
    for (idx, ip) in ["198.51.100.1", "198.51.100.2", "198.51.100.3"].iter().enumerate() {
        entra.push_record(
            &EntraSignInRecord {
                timestamp_ms: base_ms + (idx as i64) * 5_000,
                user_principal_name: String::from("sp-billing-sync"),
                service_principal_id: String::from("sp-001"),
                service_principal_name: String::from("Billing Sync SP"),
                sp_credential_key_id: String::from("kid-aaa-1111"),
                ip_address: (*ip).to_string(),
                error_code: Some(0),
                ..Default::default()
            },
            "sp.jsonl",
            (idx + 1) as u64,
        );
    }
    // A2: 7000215, 7000222, 700027, 700016
    for (idx, code) in [7000215_i64, 7000222, 700027, 700016].iter().enumerate() {
        entra.push_record(
            &EntraSignInRecord {
                timestamp_ms: base_ms + 20_000 + (idx as i64) * 1_000,
                service_principal_id: String::from("sp-001"),
                sp_credential_key_id: String::from("kid-aaa-1111"),
                ip_address: String::from("198.51.100.9"),
                error_code: Some(*code),
                ..Default::default()
            },
            "sp.jsonl",
            (10 + idx) as u64,
        );
    }
    // A3 (script UA) + A4 (MFA block -> SF bypass) + A5 (Cognitive token) + A7 (parallel client <=1s)
    entra.push_record(
        &EntraSignInRecord {
            timestamp_ms: base_ms + 30_000,
            user_principal_name: String::from("alice@example.invalid"),
            ip_address: String::from("203.0.113.20"),
            error_code: Some(50076),
            user_agent: String::from("python-requests/2.31"),
            ..Default::default()
        },
        "entra.jsonl",
        20,
    );
    entra.push_record(
        &EntraSignInRecord {
            timestamp_ms: base_ms + 60_000,
            user_principal_name: String::from("alice@example.invalid"),
            ip_address: String::from("203.0.113.20"),
            error_code: Some(0),
            authentication_requirement: String::from("singleFactorAuthentication"),
            user_agent: String::from("python-requests/2.31"),
            app_display_name: String::from("Azure CLI"),
            resource_display_name: String::from("Azure Cognitive Services"),
            ..Default::default()
        },
        "entra.jsonl",
        21,
    );
    entra.push_record(
        &EntraSignInRecord {
            timestamp_ms: base_ms + 60_400,
            user_principal_name: String::from("alice@example.invalid"),
            ip_address: String::from("203.0.113.20"),
            error_code: Some(0),
            app_display_name: String::from("Microsoft Graph PowerShell"),
            ..Default::default()
        },
        "entra.jsonl",
        22,
    );
    // A6: Batch re-login (3 users on same IP within 5m)
    for (idx, u) in ["b1@example.invalid", "b2@example.invalid", "b3@example.invalid"]
        .iter()
        .enumerate()
    {
        entra.push_record(
            &EntraSignInRecord {
                timestamp_ms: base_ms + 90_000 + (idx as i64) * 5_000,
                user_principal_name: (*u).to_string(),
                ip_address: String::from("203.0.113.88"),
                error_code: Some(0),
                ..Default::default()
            },
            "entra.jsonl",
            (30 + idx) as u64,
        );
    }
    // A8: Distributed spray wave (4 IPs x 6 users within 60m)
    for i in 0..8_usize {
        entra.push_record(
            &EntraSignInRecord {
                timestamp_ms: base_ms + 120_000 + (i as i64) * 1_000,
                user_principal_name: format!("spray-u{i}@example.invalid"),
                ip_address: format!("198.51.100.{}", 100 + (i % 4)),
                error_code: Some(50126),
                ..Default::default()
            },
            "entra.jsonl",
            (40 + i) as u64,
        );
    }
    // A9: MFA fatigue compromise (3 denials then Success within 15m)
    for i in 0..3_i64 {
        entra.push_record(
            &EntraSignInRecord {
                timestamp_ms: base_ms + 200_000 + i * 10_000,
                user_principal_name: String::from("mfa-victim@example.invalid"),
                ip_address: String::from("203.0.113.90"),
                error_code: Some(500121),
                ..Default::default()
            },
            "entra.jsonl",
            (60 + i) as u64,
        );
    }
    entra.push_record(
        &EntraSignInRecord {
            timestamp_ms: base_ms + 260_000,
            user_principal_name: String::from("mfa-victim@example.invalid"),
            ip_address: String::from("203.0.113.90"),
            error_code: Some(0),
            ..Default::default()
        },
        "entra.jsonl",
        65,
    );
    let e_rep = entra.finish();
    for expected_cat in [
        "sp_multi_ip_replay",
        "sp_revoked_secret_retry",
        "sp_expired_secret_retry",
        "sp_invalid_cert_retry",
        "sp_unregistered_app_probe",
        "script_ua_anomaly",
        "mfa_block_to_sf_bypass",
        "cognitive_services_token",
        "batch_relogin_burst",
        "parallel_client_burst",
        "distributed_spray_wave",
        "mfa_fatigue_compromise",
    ] {
        assert!(
            e_rep.category_totals.get(expected_cat).copied().unwrap_or(0) >= 1,
            "missing Entra category `{expected_cat}`"
        );
    }

    // B3/B4/B5/B6/B7 + E3/E4/E5/E6/E7
    let mut m365 = StreamingM365AuditEvaluator::new(budget.clone());
    m365.push_record(
        &M365AuditRecord {
            timestamp_ms: base_ms + 1_000,
            actor: String::from("admin@example.invalid"),
            operation: String::from("Add owner to service principal"),
            workload: String::from("AzureActiveDirectory"),
            target_app_id: String::from("sp-001"),
            target_hint: String::from("Billing Sync SP"),
            ..Default::default()
        },
        "audit.jsonl",
        1,
    );
    m365.push_record(
        &M365AuditRecord {
            timestamp_ms: base_ms + 5_000,
            actor: String::from("admin@example.invalid"),
            operation: String::from("Update service principal - Certificates and secrets management"),
            workload: String::from("AzureActiveDirectory"),
            target_app_id: String::from("sp-001"),
            secret_key_id: String::from("kid-aaa-1111"),
            secret_display_name: String::from("temp-backdoor"),
            ..Default::default()
        },
        "audit.jsonl",
        2,
    );
    m365.push_record(
        &M365AuditRecord {
            timestamp_ms: base_ms + 8_000,
            actor: String::from("admin@example.invalid"),
            operation: String::from("Add federated identity credential"),
            workload: String::from("AzureActiveDirectory"),
            target_app_id: String::from("sp-002"),
            modified_properties_summary: String::from("federatedidentitycredential=repo:org/r:pull_request"),
            ..Default::default()
        },
        "audit.jsonl",
        3,
    );
    m365.push_record(
        &M365AuditRecord {
            timestamp_ms: base_ms + 10_000,
            actor: String::from("admin@example.invalid"),
            operation: String::from("Update application"),
            workload: String::from("AzureActiveDirectory"),
            target_app_id: String::from("sp-002"),
            modified_properties_summary: String::from("signinaudience=AzureADMultipleOrgs;replyurl=https://evil.invalid/cb"),
            ..Default::default()
        },
        "audit.jsonl",
        4,
    );
    m365.push_record(
        &M365AuditRecord {
            timestamp_ms: base_ms + 12_000,
            actor: String::from("admin@example.invalid"),
            operation: String::from("Update named location"),
            workload: String::from("AzureActiveDirectory"),
            target_hint: String::from("Corp Trusted IPs"),
            ..Default::default()
        },
        "audit.jsonl",
        5,
    );
    m365.push_record(
        &M365AuditRecord {
            timestamp_ms: base_ms + 14_000,
            actor: String::from("admin@example.invalid"),
            operation: String::from("Add Temporary Access Pass"),
            workload: String::from("AzureActiveDirectory"),
            target_hint: String::from("vip@example.invalid"),
            ..Default::default()
        },
        "audit.jsonl",
        6,
    );
    m365.push_record(
        &M365AuditRecord {
            timestamp_ms: base_ms + 16_000,
            actor: String::from("user@example.invalid"),
            operation: String::from("AnonymousLinkCreated"),
            workload: String::from("SharePoint"),
            target_hint: String::from("Confidential.xlsx"),
            ..Default::default()
        },
        "audit.jsonl",
        7,
    );
    m365.push_record(
        &M365AuditRecord {
            timestamp_ms: base_ms + 18_000,
            actor: String::from("user@example.invalid"),
            operation: String::from("HighestRiskVbaBlocked"),
            workload: String::from("Office"),
            target_hint: String::from("Invoice.xlsm"),
            ..Default::default()
        },
        "audit.jsonl",
        8,
    );
    let m_rep = m365.finish();
    for expected_cat in [
        "entra_owner_to_cred_chain",
        "entra_oidc_fic_tampering",
        "entra_app_multitenant_backdoor",
        "entra_app_redirect_uri_hijack",
        "entra_ca_named_location_tampering",
        "entra_tap_backdoor",
        "external_anonymous_sharing",
        "highest_risk_vba_blocked",
    ] {
        assert!(
            m_rep.category_totals.get(expected_cat).copied().unwrap_or(0) >= 1,
            "missing M365/Audit category `{expected_cat}`"
        );
    }

    // C1..C5 + D + SP Secret Merge
    let mut cross = StreamingCrossPlaneAggregator::new(budget);
    cross.push_arm_record(
        &ArmActivityRecord {
            timestamp_ms: base_ms + 20_000,
            subscription_id: String::from("sub-01"),
            caller: String::from("admin@example.invalid"),
            caller_ip: String::from("203.0.113.50"),
            operation: String::from("Microsoft.Authorization/elevateAccess/action"),
            resource_id: String::from("/providers/Microsoft.Authorization"),
            status: String::from("Succeeded"),
            ..Default::default()
        },
        "arm.jsonl",
        1,
    );
    cross.push_arm_record(
        &ArmActivityRecord {
            timestamp_ms: base_ms + 22_000,
            subscription_id: String::from("sub-01"),
            caller: String::from("admin@example.invalid"),
            caller_ip: String::from("203.0.113.50"),
            operation: String::from("Microsoft.ContainerService/managedClusters/listClusterAdminCredential/action"),
            resource_id: String::from("/subscriptions/sub-01/resourceGroups/rg/providers/Microsoft.ContainerService/managedClusters/aks1"),
            status: String::from("Succeeded"),
            ..Default::default()
        },
        "arm.jsonl",
        2,
    );
    cross.push_aoai_diagnostic_record(AoaiDiagnosticRecord {
        timestamp_ms: base_ms + 25_000,
        resource_id: String::from("/subscriptions/sub-01/resourceGroups/rg/providers/Microsoft.CognitiveServices/accounts/aoai1"),
        category: String::from("RequestResponse"),
        operation_name: String::from("ChatCompletions_Create"),
        caller_ip: String::from("198.51.100.77"),
        auth_type: String::from("apiKey"),
        status_code: String::from("200"),
        prompt_tokens: 1200,
        completion_tokens: 400,
    });
    cross.push_mg_rbac_record(MgRbacAssignmentRecord {
        principal_id: String::from("sp-001"),
        principal_type: String::from("ServicePrincipal"),
        role_name: String::from("Owner"),
        scope: String::from("/providers/Microsoft.Management/managementGroups/root-mg"),
        via_nested_group: false,
        is_pim_eligible_only: false,
        allowed_actions: vec![String::from("*")],
    });
    let x_rep = cross.correlate(Some(&e_rep), Some(&m_rep), base_ms + 300_000);
    assert!(x_rep.category_totals.contains_key("arm_elevate_access"));
    assert!(x_rep.category_totals.contains_key("arm_aks_admin_cred"));
    assert!(x_rep.category_totals.contains_key("aoai_apikey_dataplane"));
    assert!(x_rep.category_totals.contains_key("mg_policy_bypass"));
    assert!(x_rep.extended_148_findings_count >= 3, "D log-based DET-* findings should fire");
    assert!(
        x_rep.category_totals.keys().any(|k| k.starts_with("extended_det_")),
        "C1 extended_148 findings must be promoted into category_totals"
    );
    let sp001 = x_rep
        .sp_secret_tracking
        .iter()
        .find(|e| e.sp_id == "sp-001")
        .expect("sp-001 should appear in merged SP secret tracking");
    assert!(sp001.multi_ip_replay_detected);
    assert!(sp001.owner_to_cred_detected);
    assert_eq!(sp001.invalid_secret_7000215_count, 1);
    assert_eq!(sp001.expired_secret_7000222_count, 1);
    assert_eq!(sp001.risk_tier, "critical");
}

#[test]
fn detects_full_compromise_hardening_matrix_with_zero_fp_on_sync_and_nat() {
    use crate::subscription_security_shield::entra_signin_detector::{
        classify_entra_error_code, evaluate_entra_signin_records, EntraSignInErrorClass,
    };
    use crate::subscription_security_shield::m365_audit_detector::{
        evaluate_m365_audit_records, parse_m365_audit_record_from_json,
    };
    use crate::subscription_security_shield::EntraStreamingWatchlists;

    assert_eq!(
        classify_entra_error_code(53011),
        EntraSignInErrorClass::ConditionalAccessBlocked
    );

    let day_ms = 86_400_000_i64;
    let base_ms = 1_765_000_000_000_i64;
    let budget = StreamingWindowBudget::default();
    let mut entra = StreamingEntraSignInEvaluator::new(budget.clone());
    let mut wl = EntraStreamingWatchlists::default();
    wl.prior_ioc_ips.insert(String::from("198.51.100.250"));
    wl.blocked_location_ips.insert(String::from("203.0.113.250"));
    wl.corp_nat_ips.insert(String::from("192.0.2.10"));
    entra.set_watchlists(wl);

    let mut batch_entra: Vec<EntraSignInRecord> = Vec::new();
    let mut push_e = |rec: EntraSignInRecord, line: u64| {
        batch_entra.push(rec.clone());
        entra.push_record(&rec, "la_signin.csv", line);
    };

    // 1. C01/C03: Home-tenant MFA 50076 followed by Cross-Tenant ROPC CA notApplied + dismissed risk
    push_e(
        EntraSignInRecord {
            timestamp_ms: base_ms,
            event_id: String::from("evt-xtenant-1"),
            user_principal_name: String::from("ops-svc@contoso.invalid"),
            ip_address: String::from("198.51.100.11"),
            error_code: Some(50076),
            home_tenant_id: String::from("tenant-home-1111"),
            resource_tenant_id: String::from("tenant-home-1111"),
            authentication_protocol: String::from("ropc"),
            app_display_name: String::from("Microsoft Azure CLI"),
            user_agent: String::from("Python-urllib/3.12"),
            country_or_region: String::from("KR"),
            ..Default::default()
        },
        1,
    );
    let xtenant_bypass = EntraSignInRecord {
        timestamp_ms: base_ms + 3_600_000,
        event_id: String::from("evt-xtenant-2"),
        user_principal_name: String::from("ops-svc@contoso.invalid"),
        ip_address: String::from("198.51.100.12"),
        error_code: Some(0),
        conditional_access_status: String::from("notapplied"),
        risk_state: String::from("dismissed"),
        home_tenant_id: String::from("tenant-home-1111"),
        resource_tenant_id: String::from("tenant-partner-2222"),
        authentication_protocol: String::from("ropc"),
        authentication_requirement: String::from("singlefactorauthentication"),
        app_display_name: String::from("Microsoft Azure CLI"),
        resource_display_name: String::from("Azure Resource Manager"),
        user_agent: String::from("Python-urllib/3.12"),
        country_or_region: String::from("US"),
        ..Default::default()
    };
    push_e(xtenant_bypass.clone(), 2);
    // Duplicate event_id must be skipped without double-counting
    push_e(xtenant_bypass, 3);

    // 2. C04: Single-account residential proxy-pool takeover across 3 external IPs & countries
    for (idx, (ip, country)) in [
        ("198.51.100.21", "KR"),
        ("198.51.100.22", "JP"),
        ("198.51.100.23", "SG"),
    ]
    .iter()
    .enumerate()
    {
        push_e(
            EntraSignInRecord {
                timestamp_ms: base_ms + 7_200_000 + (idx as i64) * 60_000,
                event_id: format!("evt-proxy-{idx}"),
                user_principal_name: String::from("victim-multi@contoso.invalid"),
                ip_address: String::from(*ip),
                error_code: Some(0),
                authentication_protocol: String::from("ropc"),
                authentication_requirement: String::from("singlefactorauthentication"),
                app_display_name: String::from("Microsoft Azure CLI"),
                user_agent: String::from("python-requests/2.31.0"),
                country_or_region: String::from(*country),
                ..Default::default()
            },
            10 + idx as u64,
        );
    }

    // 3. DeviceCodeFlow (`deviceCodeFlow` exact LA value)
    push_e(
        EntraSignInRecord {
            timestamp_ms: base_ms + 8_000_000,
            event_id: String::from("evt-devcode-1"),
            user_principal_name: String::from("devuser@contoso.invalid"),
            ip_address: String::from("198.51.100.30"),
            error_code: Some(0),
            authentication_protocol: String::from("deviceCodeFlow"),
            app_display_name: String::from("Microsoft Azure CLI"),
            ..Default::default()
        },
        20,
    );

    // 4. MFA challenge -> 3h cross-country unmanaged device jump + same-device VPN downgrade
    push_e(
        EntraSignInRecord {
            timestamp_ms: base_ms + 9_000_000,
            event_id: String::from("evt-mfa-c1"),
            user_principal_name: String::from("traveler@contoso.invalid"),
            ip_address: String::from("198.51.100.41"),
            error_code: Some(50074),
            country_or_region: String::from("KR"),
            device_id: String::from("dev-aaa"),
            ..Default::default()
        },
        21,
    );
    push_e(
        EntraSignInRecord {
            timestamp_ms: base_ms + 9_600_000,
            event_id: String::from("evt-mfa-s2"),
            user_principal_name: String::from("traveler@contoso.invalid"),
            ip_address: String::from("198.51.100.42"),
            error_code: Some(0),
            country_or_region: String::from("US"),
            device_id: String::from("dev-bbb"),
            is_managed: Some(false),
            ..Default::default()
        },
        22,
    );

    // 5. C05: SP baseline (3 distinct days) + same-KeyId external reuse + R3 cross-SP sweep + R4/R5
    for d in 0..3_i64 {
        push_e(
            EntraSignInRecord {
                timestamp_ms: base_ms + d * day_ms,
                event_id: format!("evt-sp-base-{d}"),
                service_principal_id: String::from("sp-app-reuse"),
                service_principal_name: String::from("PayrollReaderSP"),
                app_id: String::from("sp-app-reuse"),
                ip_address: String::from("203.0.113.10"),
                error_code: Some(0),
                sp_credential_key_id: String::from("kid-shared-9999"),
                resource_display_name: String::from("Azure Resource Manager"),
                ..Default::default()
            },
            30 + d as u64,
        );
    }
    push_e(
        EntraSignInRecord {
            timestamp_ms: base_ms + 3 * day_ms + 1_000,
            event_id: String::from("evt-sp-ext-reuse"),
            service_principal_id: String::from("sp-app-reuse"),
            service_principal_name: String::from("PayrollReaderSP"),
            app_id: String::from("sp-app-reuse"),
            ip_address: String::from("198.51.100.88"),
            error_code: Some(0),
            sp_credential_key_id: String::from("kid-shared-9999"),
            user_agent: String::from("Python-urllib/3.12"),
            resource_display_name: String::from("Azure Key Vault"),
            ..Default::default()
        },
        35,
    );
    for (idx, sp_name) in ["sp-sweep-1", "sp-sweep-2", "sp-sweep-3"].iter().enumerate() {
        push_e(
            EntraSignInRecord {
                timestamp_ms: base_ms + 3 * day_ms + 5_000 + (idx as i64) * 2_000,
                event_id: format!("evt-sp-sweep-{idx}"),
                service_principal_id: String::from(*sp_name),
                service_principal_name: String::from(*sp_name),
                app_id: String::from(*sp_name),
                ip_address: String::from("198.51.100.88"),
                error_code: Some(0),
                user_agent: String::from("curl/8.5.0"),
                resource_display_name: String::from("Microsoft Graph"),
                ..Default::default()
            },
            40 + idx as u64,
        );
    }

    // 6. C06: Distributed spray with BARE_MOZ / EMPTY_1P + valid-pwd T3 hit + 50053 Lockout DoS wave
    for i in 0..12_usize {
        push_e(
            EntraSignInRecord {
                timestamp_ms: base_ms + 10_000_000 + (i as i64) * 5_000,
                event_id: format!("evt-lock-{i}"),
                user_principal_name: format!("spray-user-{i}@contoso.invalid"),
                ip_address: format!("198.51.100.{}", 100 + i),
                error_code: Some(50053),
                app_display_name: String::from("Azure Active Directory PowerShell"),
                user_agent: String::from("Mozilla/5.0"),
                ..Default::default()
            },
            50 + i as u64,
        );
    }
    for j in 0..2_usize {
        push_e(
            EntraSignInRecord {
                timestamp_ms: base_ms + 10_200_000 + (j as i64) * 10_000,
                event_id: format!("evt-validpwd-{j}"),
                user_principal_name: String::from("leaked-pwd@contoso.invalid"),
                ip_address: format!("198.51.100.{}", 150 + j),
                error_code: Some(50076),
                app_display_name: String::from("Microsoft Azure Portal"),
                user_agent: String::new(),
                ..Default::default()
            },
            70 + j as u64,
        );
    }

    // 7. C07 / C08: Prior IOC reappearance & Blocked Location bypass
    push_e(
        EntraSignInRecord {
            timestamp_ms: base_ms + 11_000_000,
            event_id: String::from("evt-ioc-1"),
            user_principal_name: String::from("ioc-target@contoso.invalid"),
            ip_address: String::from("198.51.100.250"),
            error_code: Some(50126),
            ..Default::default()
        },
        80,
    );
    push_e(
        EntraSignInRecord {
            timestamp_ms: base_ms + 11_100_000,
            event_id: String::from("evt-blk-1"),
            user_principal_name: String::from("blk-bypass@contoso.invalid"),
            ip_address: String::from("203.0.113.250"),
            error_code: Some(0),
            conditional_access_status: String::from("notapplied"),
            ..Default::default()
        },
        81,
    );
    for i in 0..3_usize {
        push_e(
            EntraSignInRecord {
                timestamp_ms: base_ms + 11_110_000 + (i as i64) * 1_000,
                event_id: format!("evt-blk-preca-{i}"),
                user_principal_name: format!("blk-victim-{i}@contoso.invalid"),
                ip_address: String::from("203.0.113.250"),
                error_code: Some(50053),
                ..Default::default()
            },
            82 + i as u64,
        );
    }

    let e_rep = entra.finish();
    let batch_rep = evaluate_entra_signin_records(&batch_entra, base_ms);

    assert_eq!(e_rep.summary.duplicate_rows_skipped, 1);
    assert_eq!(batch_rep.summary.duplicate_rows_skipped, 1);
    assert!(e_rep.summary.cross_tenant_ropc_bypasses >= 1);
    assert!(batch_rep.summary.cross_tenant_ropc_bypasses >= 1);
    assert!(e_rep.summary.dismissed_risk_compromises >= 1);
    assert!(batch_rep.summary.dismissed_risk_compromises >= 1);
    assert!(e_rep.summary.proxy_pool_takeovers >= 1);
    assert!(batch_rep.summary.proxy_pool_takeovers >= 1);
    assert!(e_rep.summary.device_code_flow_events >= 1);
    assert!(batch_rep.summary.device_code_flow_events >= 1);
    assert!(e_rep.summary.mfa_cross_country_jumps >= 1);
    assert!(batch_rep.summary.mfa_cross_country_jumps >= 1);
    assert!(e_rep.summary.sp_key_reuse_compromises >= 1);
    assert!(batch_rep.summary.sp_key_reuse_compromises >= 1);
    assert!(e_rep.summary.sp_cross_sweep_events >= 1);
    assert!(batch_rep.summary.sp_cross_sweep_events >= 1);
    assert!(e_rep.summary.lockout_dos_waves >= 1);
    assert!(batch_rep.summary.lockout_dos_waves >= 1);
    assert!(e_rep.summary.prior_ioc_hits >= 1);
    assert!(e_rep.summary.blocked_location_bypasses >= 1);
    assert!(
        e_rep.category_totals.contains_key("blocked_location_pre_ca_spray"),
        "expected blocked_location_pre_ca_spray category"
    );
    assert!(
        e_rep.category_totals.contains_key("distributed_spray_valid_password"),
        "expected distributed_spray_valid_password category"
    );

    // 8. C09..C13: Log Analytics PascalCase AuditLogs (DismissUser burst, non-sync Delete user burst,
    //    sync Delete user suppression, PIM permanent vs eligible, partner cross-tenant setting,
    //    MultiTenantOrg delete, platform cred delete, mass app mutation, off-NAT admin, sync re-enable)
    let mut m365 = StreamingM365AuditEvaluator::new(budget.clone());
    let mut m_wl = EntraStreamingWatchlists::default();
    m_wl.corp_nat_ips.insert(String::from("192.0.2.10"));
    m_wl.prior_ioc_apps.insert(String::from("legacy-test-app"));
    m365.set_watchlists(&m_wl);
    let mut batch_audits: Vec<M365AuditRecord> = Vec::new();
    let mut push_m = |rec: M365AuditRecord, line: u64| {
        batch_audits.push(rec.clone());
        m365.push_record(&rec, "la_audit.csv", line);
    };

    // Parse real Log Analytics PascalCase stringified JSON AuditLogs row
    let la_xtenant_row = serde_json::json!({
        "TimeGenerated": "2026-12-19T12:07:00Z",
        "Id": "audit-xt-1",
        "OperationName": "Update a partner cross-tenant access setting",
        "LoggedByService": "Core Directory",
        "Result": "success",
        "InitiatedBy": "{\"user\":{\"userPrincipalName\":\"secadmin@contoso.invalid\",\"ipAddress\":\"198.51.100.99\"}}",
        "TargetResources": "[{\"displayName\":\"CrossTenantAccessPolicy for partner-2222\",\"id\":\"partner-2222\"}]"
    });
    let parsed_xt = parse_m365_audit_record_from_json(&la_xtenant_row, base_ms);
    assert_eq!(parsed_xt.actor, "secadmin@contoso.invalid");
    assert_eq!(parsed_xt.client_ip, "198.51.100.99");
    push_m(parsed_xt, 1);

    // PIM standing permanent grant vs eligible grant
    push_m(
        M365AuditRecord {
            timestamp_ms: base_ms + 1_000,
            event_id: String::from("audit-pim-perm"),
            actor: String::from("shared-ga@contoso.invalid"),
            operation: String::from("Add member to role in PIM completed (permanent)"),
            target_hint: String::from("Global Administrator"),
            client_ip: String::from("198.51.100.99"),
            ..Default::default()
        },
        2,
    );
    push_m(
        M365AuditRecord {
            timestamp_ms: base_ms + 2_000,
            event_id: String::from("audit-pim-elig"),
            actor: String::from("shared-ga@contoso.invalid"),
            operation: String::from("Add eligible member to role in PIM completed (permanent)"),
            target_hint: String::from("Reports Reader"),
            client_ip: String::from("192.0.2.10"),
            ..Default::default()
        },
        3,
    );
    // Platform credential delete (MFA tampering)
    push_m(
        M365AuditRecord {
            timestamp_ms: base_ms + 3_000,
            event_id: String::from("audit-mfa-del"),
            actor: String::from("provision-app"),
            operation: String::from("Delete platform credential"),
            target_hint: String::from("victim@contoso.invalid"),
            ..Default::default()
        },
        4,
    );
    // DismissUser burst (10 events in 5m, including compromised `ops-svc@contoso.invalid`)
    for i in 0..10_usize {
        let tgt = if i == 0 {
            String::from("ops-svc@contoso.invalid")
        } else {
            format!("risky-{i}@contoso.invalid")
        };
        push_m(
            M365AuditRecord {
                timestamp_ms: base_ms + 4_000_000 + (i as i64) * 5_000,
                event_id: format!("audit-dismiss-{i}"),
                actor: String::from("auto-ir-app"),
                operation: String::from("DismissUser"),
                target_user_or_object: tgt.clone(),
                target_hint: tgt,
                ..Default::default()
            },
            10 + i as u64,
        );
    }
    // Non-sync mass Delete user (20 users in 2m) + sync Delete user (25 users -> must NOT trigger)
    for i in 0..20_usize {
        push_m(
            M365AuditRecord {
                timestamp_ms: base_ms + 5_000_000 + (i as i64) * 1_000,
                event_id: format!("audit-del-human-{i}"),
                actor: String::from("rogue-admin@contoso.invalid"),
                operation: String::from("Delete user"),
                target_hint: format!("emp-{i}@contoso.invalid"),
                initiator_is_sync_service: false,
                ..Default::default()
            },
            30 + i as u64,
        );
    }
    for i in 0..25_usize {
        push_m(
            M365AuditRecord {
                timestamp_ms: base_ms + 5_100_000 + (i as i64) * 1_000,
                event_id: format!("audit-del-sync-{i}"),
                actor: String::from("ConnectSyncProvisioning_ADC01"),
                operation: String::from("Delete user"),
                target_hint: format!("leaver-{i}@contoso.invalid"),
                initiator_is_sync_service: true,
                ..Default::default()
            },
            60 + i as u64,
        );
    }
    // Mass Update application burst (10 distinct apps) by prior-IOC app even from corp NAT (C11)
    for i in 0..10_usize {
        push_m(
            M365AuditRecord {
                timestamp_ms: base_ms + 6_000_000 + (i as i64) * 2_000,
                event_id: format!("audit-app-mut-{i}"),
                actor: String::from("legacy-test-app"),
                operation: String::from("Update application"),
                target_app_id: format!("app-target-{i}"),
                target_hint: format!("App {i}"),
                client_ip: String::from("192.0.2.10"),
                ..Default::default()
            },
            90 + i as u64,
        );
    }
    // ConfirmAccountCompromised for audit-only confirmed account (C04 + IR gap correlation)
    push_m(
        M365AuditRecord {
            timestamp_ms: base_ms + 7_000_000,
            event_id: String::from("audit-confirm-comp-1"),
            actor: String::from("secadmin@contoso.invalid"),
            operation: String::from("ConfirmAccountCompromised"),
            target_user_or_object: String::from("audit-only-victim@contoso.invalid"),
            target_hint: String::from("audit-only-victim@contoso.invalid"),
            client_ip: String::from("192.0.2.10"),
            ..Default::default()
        },
        105,
    );
    // Containment reverted by AD sync (Disable account -> Enable account 59m later)
    push_m(
        M365AuditRecord {
            timestamp_ms: base_ms + 8_000_000,
            event_id: String::from("audit-dis-1"),
            actor: String::from("ir-operator@contoso.invalid"),
            operation: String::from("Disable account"),
            target_user_or_object: String::from("victim-multi@contoso.invalid"),
            target_hint: String::from("victim-multi@contoso.invalid"),
            ..Default::default()
        },
        110,
    );
    push_m(
        M365AuditRecord {
            timestamp_ms: base_ms + 8_000_000 + 59 * 60_000,
            event_id: String::from("audit-en-1"),
            actor: String::from("Microsoft.Azure.SyncFabric"),
            operation: String::from("Enable account"),
            target_user_or_object: String::from("victim-multi@contoso.invalid"),
            target_hint: String::from("victim-multi@contoso.invalid"),
            initiator_is_sync_service: true,
            ..Default::default()
        },
        111,
    );

    let m_rep = m365.finish();
    let batch_m365 = evaluate_m365_audit_records(&batch_audits, base_ms);

    assert_eq!(m_rep.summary.pim_permanent_role_grants, 1, "eligible PIM grant must NOT count as standing permanent");
    assert_eq!(batch_m365.summary.pim_permanent_role_grants, 1);
    assert_eq!(m_rep.summary.mass_user_delete_bursts, 1, "sync Delete user batch must be suppressed while human burst fires");
    assert_eq!(batch_m365.summary.mass_user_delete_bursts, 1);
    assert_eq!(m_rep.summary.risk_dismissal_bursts, 1);
    assert_eq!(batch_m365.summary.risk_dismissal_bursts, 1);
    assert_eq!(m_rep.summary.cross_tenant_policy_changes, 1);
    assert_eq!(m_rep.summary.mfa_method_deletions, 1);
    assert_eq!(m_rep.summary.mass_app_mutation_bursts, 1);
    assert_eq!(m_rep.summary.account_compromised_confirmations, 1);
    assert_eq!(batch_m365.summary.account_compromised_confirmations, 1);
    assert!(
        m_rep.category_totals.contains_key("entra_prior_ioc_audit_activity"),
        "prior-IOC app mutating apps from corp NAT must fire C11 alert"
    );
    assert!(m_rep.summary.off_nat_admin_events >= 1);

    // 9. Cross-plane IR gap & defense evasion correlation
    let cross = StreamingCrossPlaneAggregator::new(budget);
    let x_rep = cross.correlate(Some(&e_rep), Some(&m_rep), base_ms + 4 * day_ms);
    assert!(x_rep.category_totals.contains_key("xplane_compromised_actor_dismissed"));
    assert!(x_rep.category_totals.contains_key("xplane_containment_reverted_by_sync"));
    assert!(x_rep.category_totals.contains_key("xplane_unremediated_compromise"));
    let sp_reuse = x_rep
        .sp_secret_tracking
        .iter()
        .find(|e| e.sp_id == "sp-app-reuse")
        .expect("sp-app-reuse should be tracked");
    assert!(sp_reuse.key_reuse_detected);
    assert_eq!(sp_reuse.risk_tier, "critical");
}
