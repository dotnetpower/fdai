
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
    assert_eq!(policies.len(), 45);
    assert_eq!(policies.iter().filter(|p| p.locked_mandatory).count(), 26);
    assert_eq!(policies.iter().filter(|p| p.exemption_allowed).count(), 19);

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
