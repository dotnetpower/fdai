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
