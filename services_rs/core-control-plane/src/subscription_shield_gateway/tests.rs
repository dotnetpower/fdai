// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use fdai_contracts::subscription_security::ActivitySignalKind;
use fdai_http_runtime::axum::body::Body;
use fdai_http_runtime::axum::http::Request;

fn sample_azure_bundle() -> AzureSubscriptionTelemetryBundle {
    AzureSubscriptionTelemetryBundle {
        subscription_id: String::from("sub-customer-prod-01"),
        observed_at_ms: 1_750_000_100_000,
        freshness_seconds: 15,
        azure_policy_guardrail_enabled: false,
        defender_for_cloud_enabled: false,
        resources: vec![
            AzureResourceGraphRecord {
                id: String::from("/subscriptions/sub-customer-prod-01/resourceGroups/rg-web/providers/Microsoft.Compute/virtualMachines/vm-api-01"),
                resource_type: String::from("Microsoft.Compute/virtualMachines"),
                name: String::from("vm-api-01"),
                resource_group: String::from("rg-web"),
                properties: json!({
                    "publicNetworkAccess": "Enabled",
                    "unrestrictedOutbound": true
                }),
                identity: json!({
                    "userAssignedIdentities": {
                        "/subscriptions/sub-customer-prod-01/resourceGroups/rg-web/providers/Microsoft.ManagedIdentity/userAssignedIdentities/id-web": {
                            "principalId": "11111111-1111-1111-1111-111111111111"
                        }
                    }
                }),
                tags: BTreeMap::new(),
                has_can_not_delete_lock: false,
            },
            AzureResourceGraphRecord {
                id: String::from("/subscriptions/sub-customer-prod-01/resourceGroups/rg-core/providers/Microsoft.KeyVault/vaults/kv-customer-prod"),
                resource_type: String::from("Microsoft.KeyVault/vaults"),
                name: String::from("kv-customer-prod"),
                resource_group: String::from("rg-core"),
                properties: json!({
                    "enablePurgeProtection": false,
                    "enableRbacAuthorization": true,
                    "publicNetworkAccess": "Disabled"
                }),
                identity: json!({}),
                tags: BTreeMap::new(),
                has_can_not_delete_lock: false,
            },
            AzureResourceGraphRecord {
                id: String::from("/subscriptions/sub-customer-prod-01/resourceGroups/rg-core/providers/Microsoft.OperationalInsights/workspaces/law-prod"),
                resource_type: String::from("Microsoft.OperationalInsights/workspaces"),
                name: String::from("law-prod"),
                resource_group: String::from("rg-core"),
                properties: json!({
                    "workspaceCapping": { "dailyQuotaGb": 1.0 }
                }),
                identity: json!({}),
                tags: BTreeMap::new(),
                has_can_not_delete_lock: true,
            },
        ],
        role_bindings: vec![
            AzureRoleBindingRecord {
                principal_id: String::from("11111111-1111-1111-1111-111111111111"),
                role_definition_name: String::from("Key Vault Secrets Officer"),
                scope: String::from("/subscriptions/sub-customer-prod-01/resourceGroups/rg-core/providers/Microsoft.KeyVault/vaults/kv-customer-prod"),
                has_abac_condition: false,
            },
            AzureRoleBindingRecord {
                principal_id: String::from("11111111-1111-1111-1111-111111111111"),
                role_definition_name: String::from("User Access Administrator"),
                scope: String::from("/subscriptions/sub-customer-prod-01"),
                has_abac_condition: false,
            },
        ],
        nsg_exposures: vec![AzureNsgExposureRecord {
            nsg_id: String::from("nsg-web"),
            target_resource_id: String::from("/subscriptions/sub-customer-prod-01/resourceGroups/rg-web/providers/Microsoft.Compute/virtualMachines/vm-api-01"),
            source_address_prefix: String::from("AzureCloud"),
            destination_port: Some(80),
            direction: String::from("Inbound"),
            access: String::from("Allow"),
        }],
        activity_signals: vec![SecurityActivitySignal {
            signal_id: String::from("sig-canary-1"),
            event_time_ms: 1_750_000_095_000,
            actor_id: String::from("sp-unknown"),
            target_node_id: String::from("/subscriptions/sub-customer-prod-01/resourceGroups/rg-core/providers/Microsoft.KeyVault/vaults/kv-customer-prod"),
            kind: ActivitySignalKind::CanaryHoneytokenTouched,
            anomaly_score_x100: 999,
            detail: String::from("decoy secret accessed"),
        }],
        available_channels: None,
    }
}

#[test]
fn projects_azure_resource_graph_detects_multi_hop_and_hil_escalates_on_channel_outage() -> Result<(), String> {
    let mut bundle = sample_azure_bundle();
    // Simulate total channel outage -> must fail-toward-safety into hil_escalated
    bundle.available_channels = Some(Vec::new());
    let state = SubscriptionShieldGatewayState::new(Some(String::from("test-secret-token")));
    let snap = project_azure_inventory_to_snapshot(&bundle);
    let resp = evaluate_and_record(&state, snap, bundle.available_channels.as_deref())
        .map_err(String::from)?;

    assert_eq!(resp.assessment.posture_grade, "ACTIVE_THREAT");
    assert!(resp.assessment.attack_paths.iter().any(|f| f.signature_id == "AP-01"));
    assert!(resp.assessment.attack_paths.iter().any(|f| f.signature_id == "AP-02"));
    assert!(resp.assessment.attack_paths.iter().any(|f| f.signature_id == "AP-03"));
    assert!(resp.assessment.attack_paths.iter().any(|f| f.signature_id == "AP-04"));
    assert!(resp.assessment.attack_paths.iter().any(|f| f.signature_id == "AP-08"));
    assert!(resp.assessment.attack_paths.iter().any(|f| f.signature_id == "AP-13"));
    assert!(resp.hil_escalated_count > 0);
    assert_eq!(resp.delivered_count, 0);
    assert!(resp
        .dispatch_receipts
        .iter()
        .all(|r| r.hil_escalated && r.requires_hil_approval && r.autonomy_mode == SHADOW_AUTONOMY_MODE));
    Ok(())
}

#[test]
fn verify_operator_token_fails_closed_when_missing_or_wrong() {
    let unconfigured = SubscriptionShieldGatewayState::new(None);
    let empty_headers = HeaderMap::new();
    assert!(matches!(
        unconfigured.verify_operator_token(&empty_headers),
        Err((StatusCode::SERVICE_UNAVAILABLE, _))
    ));

    let configured = SubscriptionShieldGatewayState::new(Some(String::from("secret-xyz")));
    assert!(matches!(
        configured.verify_operator_token(&empty_headers),
        Err((StatusCode::UNAUTHORIZED, _))
    ));
    let mut bad_headers = HeaderMap::new();
    if let Ok(hv) = header::HeaderValue::from_str("wrong") {
        bad_headers.insert(HEADER_OPERATOR_TOKEN, hv);
    }
    assert!(matches!(
        configured.verify_operator_token(&bad_headers),
        Err((StatusCode::FORBIDDEN, _))
    ));
    let mut good_headers = HeaderMap::new();
    if let Ok(hv) = header::HeaderValue::from_str("secret-xyz") {
        good_headers.insert(HEADER_OPERATOR_TOKEN, hv);
    }
    assert_eq!(configured.verify_operator_token(&good_headers), Ok(()));
}

#[test]
fn cooldown_persists_across_consecutive_evaluations_while_canary_still_fires() -> Result<(), String> {
    let mut bundle = sample_azure_bundle();
    let state = SubscriptionShieldGatewayState::new(Some(String::from("tok")));

    let first = evaluate_and_record(&state, project_azure_inventory_to_snapshot(&bundle), None)
        .map_err(String::from)?;
    let first_dispatched = first.dispatch_receipts.len();
    assert!(first_dispatched >= 5);
    // Without a channel report nothing was sent, so nothing counts as delivered.
    assert_eq!(first.delivered_count, 0);
    assert!(first.dispatch_receipts.iter().all(|r| r.delivered_channels.is_empty() && !r.hil_escalated));

    // Re-evaluate 60s later: posture alerts suppressed by cooldown, canary AP-13 still fires!
    bundle.observed_at_ms += 60_000;
    let second = evaluate_and_record(&state, project_azure_inventory_to_snapshot(&bundle), None)
        .map_err(String::from)?;
    assert!(second.dispatch_receipts.len() < first_dispatched);
    assert!(second
        .assessment
        .notifications
        .iter()
        .any(|n| n.title_en.contains("[AP-13]") && n.should_deliver_now));
    let _req_check = Request::builder().uri("/api/v1/security/subscription-shield/summary").body(Body::empty());
    Ok(())
}

#[test]
fn governance_exemption_sync_blocks_locked_mandatory_and_applies_valid_var_exemption(
) -> Result<(), String> {
    let state = SubscriptionShieldGatewayState::new(Some(String::from("tok")));
    // 1. Locked mandatory rule (`sub-shield.ap-13` / `AP-13`) MUST be rejected with 409 Conflict
    let locked_req = GovernanceExemptionSyncRequest {
        subscription_id: String::from("sub-customer-prod-01"),
        rule_id: Some(String::from("sub-shield.ap-13")),
        exemption: SecurityExemption {
            exemption_id: String::from("ex-locked-01"),
            signature_id: String::from("AP-13"),
            target_node_id: String::from("kv-canary-01"),
            expires_at_ms: 1_750_100_000_000,
            approved_by: String::from("var-owner@corp"),
            rationale: String::from("Attempt to exempt canary tripwire"),
        },
        now_ms: Some(1_750_000_000_000),
    };
    assert_eq!(
        state.sync_governance_exemptions(locked_req),
        Err((StatusCode::CONFLICT, "locked_constitutional_floor"))
    );

    // 1b. Hardening check: spoofing an allowed rule_id (`sub-shield.ap-04`) alongside a locked signature_id (`AP-13`) MUST still return 409!
    let spoof_mismatch_req = GovernanceExemptionSyncRequest {
        subscription_id: String::from("sub-customer-prod-01"),
        rule_id: Some(String::from("sub-shield.ap-04")),
        exemption: SecurityExemption {
            exemption_id: String::from("ex-spoof-mismatch"),
            signature_id: String::from("AP-13"),
            target_node_id: String::from("kv-canary-01"),
            expires_at_ms: 1_750_100_000_000,
            approved_by: String::from("var-owner@corp"),
            rationale: String::from("Spoofing allowed rule_id with locked AP-13 signature"),
        },
        now_ms: Some(1_750_000_000_000),
    };
    assert_eq!(
        state.sync_governance_exemptions(spoof_mismatch_req),
        Err((StatusCode::CONFLICT, "locked_constitutional_floor"))
    );

    // 2. Exemption-allowed rule (`sub-shield.ap-04` / `AP-04`) succeeds within 90d TTL
    let allowed_req = GovernanceExemptionSyncRequest {
        subscription_id: String::from("sub-customer-prod-01"),
        rule_id: Some(String::from("sub-shield.ap-04")),
        exemption: SecurityExemption {
            exemption_id: String::from("ex-var-004"),
            signature_id: String::from("AP-04"),
            target_node_id: String::from("aks-prod-01"),
            expires_at_ms: 1_750_500_000_000,
            approved_by: String::from("var-owner@corp"),
            rationale: String::from("Var-approved maintenance window for AKS ingress migration"),
        },
        now_ms: Some(1_750_000_000_000),
    };
    let synced = state
        .sync_governance_exemptions(allowed_req)
        .map_err(|(st, code)| format!("unexpected sync failure: {st} {code}"))?;
    assert_eq!(synced.get("status").and_then(Value::as_str), Some("synced"));
    assert_eq!(
        synced.get("active_exemptions_for_scope").and_then(Value::as_u64),
        Some(1)
    );
    Ok(())
}

#[test]
fn self_evolving_candidate_closed_loop_enforces_backtest_and_shadow_before_enforce(
) -> Result<(), String> {
    let passed = synthesize_unknown_vuln_rule_candidate(
        "ep-2026-009",
        &["control_plane", "identity", "network"],
        "INV-01",
        12,
        0,
        40,
    );
    assert!(passed.eligible_for_shadow_promotion);
    let rec = register_candidate_for_governance_workbench(
        &passed,
        "ep-2026-009",
        "INV-01",
        1_750_000_000_000,
    )
    .map_err(String::from)?;
    assert_eq!(rec.origin, "candidate");
    assert_eq!(rec.autonomy_mode, "shadow");
    assert_eq!(rec.status, "pending_shadow_review");
    assert!(rec.requires_hil_approval);

    // Failing backtest candidate MUST be rejected fail-closed
    let failed = synthesize_unknown_vuln_rule_candidate(
        "ep-2026-bad",
        &["network"],
        "INV-01",
        1,
        5,
        25,
    );
    assert_eq!(
        register_candidate_for_governance_workbench(
            &failed,
            "ep-2026-bad",
            "INV-01",
            1_750_000_000_000
        ),
        Err("candidate_backtest_gate_not_met")
    );

    // Wildcard exemption & emergency revoke kill-switch checks (GOV-RT-04, GOV-RT-17)
    let state = SubscriptionShieldGatewayState::new(Some(String::from("tok")));
    let wc_req = GovernanceExemptionSyncRequest {
        subscription_id: String::from("*"),
        rule_id: Some(String::from("sub-shield.ap-04")),
        exemption: SecurityExemption {
            exemption_id: String::from("ex-wc"),
            signature_id: String::from("AP-04"),
            target_node_id: String::from("*"),
            expires_at_ms: 1_750_500_000_000,
            approved_by: String::from("var-owner@corp"),
            rationale: String::from("Attempting global wildcard bypass"),
        },
        now_ms: Some(1_750_000_000_000),
    };
    assert_eq!(
        state.sync_governance_exemptions(wc_req),
        Err((StatusCode::BAD_REQUEST, "wildcard_exemption_forbidden"))
    );

    let ok_req = GovernanceExemptionSyncRequest {
        subscription_id: String::from("sub-customer-prod-01"),
        rule_id: Some(String::from("sub-shield.ap-04")),
        exemption: SecurityExemption {
            exemption_id: String::from("ex-revoke-me"),
            signature_id: String::from("AP-04"),
            target_node_id: String::from("aks-prod-01"),
            expires_at_ms: 1_750_500_000_000,
            approved_by: String::from("var-owner@corp"),
            rationale: String::from("Valid maintenance exemption to be revoked"),
        },
        now_ms: Some(1_750_000_000_000),
    };
    assert!(state.sync_governance_exemptions(ok_req).is_ok());
    assert_eq!(state.revoke_governance_exemption("ex-revoke-me"), Ok(1));
    assert_eq!(state.revoke_governance_exemption("ex-revoke-me"), Ok(0));
    Ok(())
}

#[test]
fn embedded_governance_rules_match_revision_identities_and_ruleset() -> Result<(), String> {
    let policies = embedded_security_rule_policies();
    assert_eq!(policies.len(), 64);
    assert_eq!(policies.iter().filter(|p| p.locked_mandatory).count(), 44);
    assert_eq!(policies.iter().filter(|p| p.exemption_allowed).count(), 20);

    let repo_root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .ok_or_else(|| String::from("missing repo root"))?
        .to_path_buf();
    let ruleset_yaml = std::fs::read_to_string(
        repo_root.join("rule-catalog/rule-sets/subscription-security-ironclad.yaml"),
    )
    .map_err(|e| e.to_string())?;
    let rev_raw = std::fs::read_to_string(
        repo_root.join("rule-catalog/rule-revision-identities.json"),
    )
    .map_err(|e| e.to_string())?;
    let rev_doc: Value = fdai_http_runtime::serde_json::from_str(&rev_raw)
        .map_err(|e| e.to_string())?;
    let revisions = rev_doc
        .get("revisions")
        .and_then(Value::as_array)
        .ok_or_else(|| String::from("missing revisions array"))?;
    for p in policies {
        assert!(
            ruleset_yaml.contains(&format!("rule_id: {}", p.rule_id)),
            "rule `{}` missing from ironclad ruleset",
            p.rule_id
        );
        assert!(
            revisions.iter().any(|r| {
                r.get("rule_id").and_then(Value::as_str) == Some(p.rule_id.as_str())
                    && r.get("revision_digest")
                        .and_then(Value::as_str)
                        .is_some_and(|d| d.starts_with("sha256:") && d.len() == 71)
            }),
            "rule `{}` missing valid sha256 revision_digest in rule-revision-identities.json",
            p.rule_id
        );
    }
    Ok(())
}

#[test]
fn synthetic_e2e_cross_plane_llmjacking_distillation_and_confounder_zero_fp() {
    use fdai_domain_core::subscription_security_shield::{
        distill_security_events_to_ontology, evaluate_cross_plane_correlation,
        evaluate_entra_signin_records, evaluate_m365_audit_records, ArmActivityRecord,
        ContainmentWatchEntry, EntraSignInRecord, M365AuditRecord, MgRbacAssignmentRecord,
        SecurityConfounderContext,
    };

    let base = 1_760_800_000_000_i64;
    let entra_records = vec![
        EntraSignInRecord {
            timestamp_ms: base,
            user_principal_name: String::from("user-a@example.invalid"),
            ip_address: String::from("198.51.100.10"),
            error_code: Some(50076),
            user_agent: String::from("python-requests/2.31.0"),
            ..EntraSignInRecord::default()
        },
        EntraSignInRecord {
            timestamp_ms: base + 27_900_000,
            user_principal_name: String::from("user-a@example.invalid"),
            ip_address: String::from("198.51.100.10"),
            error_code: Some(0),
            authentication_protocol: String::from("ropc"),
            authentication_requirement: String::from("singleFactorAuthentication"),
            app_id: String::from("04b07795-8ddb-461a-bbee-02f9e1bf7b46"),
            app_display_name: String::from("Microsoft Azure CLI"),
            user_agent: String::from("python-requests/2.31.0"),
            ..EntraSignInRecord::default()
        },
        // Post-containment residual login from same attacker IP/UA within 72h
        EntraSignInRecord {
            timestamp_ms: base + 30_000_000,
            user_principal_name: String::from("user-a@example.invalid"),
            ip_address: String::from("198.51.100.10"),
            error_code: Some(0),
            user_agent: String::from("python-requests/2.31.0"),
            ..EntraSignInRecord::default()
        },
        // Benign CI runner during approved change window (confounder -> MUST be suppressed in distillation)
        EntraSignInRecord {
            timestamp_ms: base + 28_000_000,
            user_principal_name: String::from("ci-runner@example.invalid"),
            ip_address: String::from("203.0.113.50"),
            error_code: Some(0),
            authentication_protocol: String::from("ropc"),
            user_agent: String::from("GitHub-Actions/2.320"),
            ..EntraSignInRecord::default()
        },
    ];
    let entra_report = evaluate_entra_signin_records(&entra_records, base);
    assert_eq!(entra_report.summary.mfa_challenge_required_count, 1);
    assert_eq!(entra_report.summary.ropc_bypass_events, 2);

    let ual_records = vec![
        M365AuditRecord {
            timestamp_ms: base + 28_010_000,
            actor: String::from("user-a@example.invalid"),
            operation: String::from("Add application credentials"),
            target_app_id: String::from("sp-synth-ai-01"),
            secret_display_name: String::from("diag-i0042-tmp-verify"),
            ..M365AuditRecord::default()
        },
        M365AuditRecord {
            timestamp_ms: base + 28_022_000,
            actor: String::from("user-a@example.invalid"),
            operation: String::from("Remove application credentials"),
            target_app_id: String::from("sp-synth-ai-01"),
            secret_display_name: String::from("diag-i0042-tmp-verify"),
            is_secret_removal: true,
            ..M365AuditRecord::default()
        },
    ];
    let ual_report = evaluate_m365_audit_records(&ual_records, base);
    assert_eq!(ual_report.summary.ephemeral_app_secret_chains, 1);
    assert_eq!(ual_report.summary.suspicious_secret_naming_events, 1);

    let arm_events: Vec<ArmActivityRecord> = (1..=3)
        .map(|i| ArmActivityRecord {
            timestamp_ms: base + 28_040_000 + i * 2_000,
            subscription_id: format!("sub-synth-0{i}"),
            caller: String::from("sp-synth-ai-01"),
            caller_ip: String::from("198.51.100.10"),
            user_agent: String::from("python-requests/2.31.0"),
            operation: String::from("microsoft.cognitiveservices/accounts/write"),
            resource_id: format!(
                "/subscriptions/sub-synth-0{i}/resourceGroups/rg/providers/Microsoft.CognitiveServices/accounts/aoai-{i}"
            ),
            status: String::from("Succeeded"),
            ..ArmActivityRecord::default()
        })
        .collect();
    let mg_rbac = vec![MgRbacAssignmentRecord {
        principal_id: String::from("grp-root-nested"),
        principal_type: String::from("Group"),
        role_name: String::from("Owner"),
        scope: String::from("/"),
        via_nested_group: true,
        is_pim_eligible_only: false,
        allowed_actions: vec![String::from("*")],
    }];
    let watch = vec![ContainmentWatchEntry {
        actor_id: String::from("user-a@example.invalid"),
        contained_at_ms: base + 29_000_000,
        attacker_ips: vec![String::from("198.51.100.10")],
        attacker_user_agents: vec![String::from("python-requests")],
    }];

    let corr = evaluate_cross_plane_correlation(
        &entra_records,
        &ual_report.ephemeral_secret_windows,
        &arm_events,
        &[],
        &mg_rbac,
        &watch,
        base + 30_500_000,
    );
    assert!(corr.ap16_killchain_detected);
    assert_eq!(corr.post_deletion_token_survival_hits, 1);
    assert_eq!(corr.cross_sub_ai_sprawl_actors, 1);
    assert_eq!(corr.post_containment_residual_hits, 1);
    assert_eq!(corr.mg_policy_bypass_principals, 1);
    assert_eq!(corr.ai_dataplane_blindspot_resources.len(), 3);

    let confounder = SecurityConfounderContext {
        ci_runner_ip_prefixes: vec![String::from("203.0.113.")],
        approved_change_window_active: true,
        scheduled_maintenance_batch_active: false,
        peer_subscription_baseline_rate_per_hour: 1,
    };
    let bundle = distill_security_events_to_ontology(
        &entra_records,
        &ual_report.ephemeral_secret_windows,
        &arm_events,
        &mg_rbac,
        &corr,
        &confounder,
        base + 30_500_000,
    );
    assert_eq!(bundle.confounder_suppressed_events, 1);
    assert_eq!(bundle.blindspot_probe_targets.len(), 3);
    assert!(bundle.anonymized_claims.len() >= 2);
    assert!(!bundle.execution_authority);
}

#[test]
fn extended_110_detectors_catalog_matches_rust_registry_and_promotes_bitemporal_edges()
-> Result<(), String> {
    use fdai_domain_core::subscription_security_shield::{
        evaluate_extended_110_threats, extended_findings_to_activity_signals,
        promote_extended_findings_to_bitemporal_edges, ArmActivityRecord, ExtendedTelemetryBundle,
        ALL_110_EXTENDED_DETECTORS,
    };

    let repo_root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .ok_or_else(|| String::from("missing repo root"))?
        .to_path_buf();
    let raw = std::fs::read_to_string(
        repo_root.join("rule-catalog/subscription-security/extended-110-detectors.json"),
    )
    .map_err(|e| e.to_string())?;
    let doc: Value = fdai_http_runtime::serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    let detectors = doc
        .get("detectors")
        .and_then(Value::as_array)
        .ok_or_else(|| String::from("missing detectors array"))?;
    assert_eq!(detectors.len(), ALL_110_EXTENDED_DETECTORS.len());
    assert_eq!(detectors.len(), 110);
    for (idx, desc) in ALL_110_EXTENDED_DETECTORS.iter().enumerate() {
        let entry = &detectors[idx];
        assert_eq!(entry.get("id").and_then(Value::as_str), Some(desc.id));
        assert_eq!(
            entry.get("attack_path_id").and_then(Value::as_str),
            Some(desc.attack_path_id)
        );
        assert_eq!(
            entry.get("rule_id").and_then(Value::as_str),
            Some(desc.rule_id)
        );
        assert_eq!(entry.get("mitre").and_then(Value::as_str), Some(desc.mitre));
    }

    let base = 1_760_900_000_000_i64;
    let bundle = ExtendedTelemetryBundle {
        now_ms: base + 60_000,
        arm_activities: vec![
            ArmActivityRecord {
                timestamp_ms: base,
                subscription_id: String::from("00000000-0000-0000-0000-000000000010"),
                caller: String::from("rogue@example.invalid"),
                operation: String::from("Microsoft.Compute/virtualMachines/runCommand/action"),
                resource_id: String::from("/subscriptions/00000000-0000-0000-0000-000000000010/resourceGroups/rg-1/providers/Microsoft.Compute/virtualMachines/vm-1"),
                ..Default::default()
            },
            ArmActivityRecord {
                timestamp_ms: base + 10_000,
                subscription_id: String::from("00000000-0000-0000-0000-000000000010"),
                caller: String::from("rogue@example.invalid"),
                operation: String::from("Microsoft.ContainerService/managedClusters/listClusterAdminCredential/action"),
                resource_id: String::from("/subscriptions/00000000-0000-0000-0000-000000000010/resourceGroups/rg-1/providers/Microsoft.ContainerService/managedClusters/aks-1"),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let report = evaluate_extended_110_threats(&bundle);
    assert_eq!(report.detectors_evaluated, 110);
    assert!(report.findings.iter().any(|f| f.detector_id == "DET-056"));
    assert!(report.findings.iter().any(|f| f.detector_id == "DET-100"));
    let edges = promote_extended_findings_to_bitemporal_edges(&report, base + 60_000);
    assert_eq!(edges.len(), report.findings.len());
    assert!(edges.iter().all(|e| e.relation_type.starts_with("extended_threat:")));
    let sigs = extended_findings_to_activity_signals(&report);
    assert_eq!(sigs.len(), report.findings.len());

    let raw_148 = std::fs::read_to_string(
        repo_root.join("rule-catalog/subscription-security/extended-148-detectors.json"),
    )
    .map_err(|e| e.to_string())?;
    let doc_148: Value = fdai_http_runtime::serde_json::from_str(&raw_148).map_err(|e| e.to_string())?;
    let dets_148 = doc_148
        .get("detectors")
        .and_then(Value::as_array)
        .ok_or_else(|| String::from("missing 148 detectors array"))?;
    let rust_148 = fdai_domain_core::subscription_security_shield::all_148_extended_detectors();
    assert_eq!(dets_148.len(), 148);
    assert_eq!(dets_148.len(), rust_148.len());
    for (idx, desc) in rust_148.iter().enumerate() {
        let entry = &dets_148[idx];
        assert_eq!(entry.get("id").and_then(Value::as_str), Some(desc.id));
        assert_eq!(entry.get("attack_path_id").and_then(Value::as_str), Some(desc.attack_path_id));
        assert_eq!(entry.get("rule_id").and_then(Value::as_str), Some(desc.rule_id));
    }
    let rep_148 = fdai_domain_core::subscription_security_shield::evaluate_extended_148_threats(&bundle);
    assert_eq!(rep_148.detectors_evaluated, 148);
    assert!(rep_148.findings.len() >= report.findings.len());
    Ok(())
}

#[test]
fn hot_causal_gateway_end_to_end_prediction_probe_verification_and_settlement(
) -> Result<(), String> {
    let state = SubscriptionShieldGatewayState::new(Some(String::from("tok-hot-causal")));
    let snap = project_azure_inventory_to_snapshot(&sample_azure_bundle());
    let sub_id = snap.subscription_id.clone();

    // Phase 1: Predict with pre-registration ticket
    let mut guard = state
        .ledger
        .write()
        .map_err(|_| String::from("lock poisoned"))?;
    let mut domain_in = AzureResourceHotCausalInput::from_snapshot(snap.clone(), 1_760_000_000_000);
    domain_in.pre_register_ticket_id = Some(1);
    let ShieldLedger {
        ref mut hot_calibration,
        ref mut hot_negative_ledger,
        ref mut hot_causal_reports,
        ref mut snapshots,
        ..
    } = *guard;
    let report = evaluate_azure_resource_hot_causal_shield(
        &domain_in,
        hot_calibration,
        hot_negative_ledger,
    );
    assert!(report.invariants_hold());
    assert!(!report.predictions.is_empty());
    assert!(report.pre_registration_ticket.is_some());
    hot_causal_reports.insert(sub_id.clone(), report.clone());
    snapshots.insert(sub_id.clone(), snap);

    // Phase 2: External settlement updates Brier EMA with self_reward == 0.0
    let settled = settle_azure_hot_causal_ticket(
        hot_calibration,
        hot_negative_ledger,
        1,
        0.80,
        0.75,
        0.20,
        true,
        false,
        &sub_id,
        "azure-res::key_vault::structural",
        1_760_000_010_000,
    );
    assert!(settled.pre_registration_verified);
    assert_eq!(settled.self_reward, 0.0);
    assert!(!settled.execution_authority);
    assert_eq!(hot_calibration.total_settlements, 1);
    Ok(())
}

/// The observer judges every subscription each two minutes. With a simulation whose cost grows with
/// the square of the subscription this took more than nine minutes. It takes less than a second now.
#[test]
fn a_large_subscription_is_judged_long_before_the_next_round() -> Result<(), &'static str> {
    let sub = "sub-customer-prod-01";
    let mut bundle = sample_azure_bundle();
    let kinds = [
        "Microsoft.Compute/virtualMachines", "Microsoft.Compute/disks", "Microsoft.Network/networkInterfaces",
        "Microsoft.Storage/storageAccounts", "Microsoft.KeyVault/vaults", "Microsoft.App/containerApps",
        "Microsoft.Insights/metricAlerts", "Microsoft.Network/networkSecurityGroups",
        "Microsoft.CognitiveServices/accounts", "Microsoft.DBforPostgreSQL/flexibleServers",
    ];
    for i in 0..950 {
        let kind = kinds[i % kinds.len()];
        bundle.resources.push(AzureResourceGraphRecord {
            id: format!("/subscriptions/{sub}/resourceGroups/rg-{}/providers/{kind}/r{i}", i % 40),
            resource_type: String::from(kind),
            name: format!("r{i}"),
            resource_group: format!("rg-{}", i % 40),
            properties: json!({"publicNetworkAccess": if i % 3 == 0 {"Enabled"} else {"Disabled"}, "unrestrictedOutbound": true}),
            identity: json!({"userAssignedIdentities": {format!("/subscriptions/{sub}/id-{}", i % 60): {"principalId": format!("p-{}", i % 60)}}}),
            tags: BTreeMap::new(),
            has_can_not_delete_lock: false,
        });
    }
    for i in 0..200 {
        bundle.role_bindings.push(AzureRoleBindingRecord {
            principal_id: format!("p-{}", i % 90),
            role_definition_name: String::from(["Contributor", "Reader", "Key Vault Secrets User", "Owner"][i % 4]),
            scope: if i % 3 == 0 { format!("/subscriptions/{sub}") } else { format!("/subscriptions/{sub}/resourceGroups/rg-{}", i % 40) },
            has_abac_condition: false,
        });
    }
    let base = bundle.activity_signals[0].clone();
    for i in 0..600 {
        let mut s = base.clone();
        s.signal_id = format!("sig-{i}");
        s.actor_id = format!("actor-{}", i % 30);
        s.target_node_id = format!("/subscriptions/{sub}/resourceGroups/rg-{}/providers/{}/r{i}", i % 40, kinds[i % kinds.len()]);
        s.event_time_ms -= i as i64 * 1000;
        bundle.activity_signals.push(s);
    }
    let snapshot = project_azure_inventory_to_snapshot(&bundle);
    assert!(snapshot.nodes.len() > 1000 && snapshot.edges.len() > 1800);
    let started = std::time::Instant::now();
    let state = SubscriptionShieldGatewayState::new(None);
    evaluate_and_record(&state, snapshot, None).map_err(|_| "evaluation")?;
    assert!(started.elapsed().as_secs() < 60, "took {:?}", started.elapsed());
    Ok(())
}
