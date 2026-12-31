// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use fdai_contracts::aks_outbound_connector::*;
use fdai_contracts::azure_iam_groups::*;
use fdai_contracts::azure_resource_hot_causal::*;
use fdai_contracts::change_management::*;
use fdai_contracts::code_security_hot::*;
use fdai_contracts::console_menu_catalog::*;
use fdai_contracts::higher_order_monitor::*;
use fdai_contracts::subscription_security::*;
use fdai_contracts::threat_pattern_ast::*;
use fdai_contracts::vuln_proof_contract::*;
use fdai_contracts::{ServiceDescriptor, ServiceKind};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

#[test]
fn validates_executor_service_descriptor() {
    let ok_exec = ServiceDescriptor {
        service_id: String::from("isolated-executor"),
        entrypoint: String::from("main"),
        kind: ServiceKind::EventConsumer,
        executor_authority: true,
    };
    assert_eq!(ok_exec.validate(), Ok(()));
}

fn sample_observer_spec() -> ObserverInstallationSpec {
    ObserverInstallationSpec {
        target_ref: String::from("aks://sub-1/rg-prod/aks-private-01"),
        cluster_ref: String::from("aks-private-01"),
        namespace: String::from("fdai-observer"),
        name: String::from("fdai-observer-prod"),
        image: String::from(
            "ghcr.io/fdai/observer@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        ),
        placement_profile: PlacementProfile::UserOrOpsPoolPreferred,
        system_fallback_approved: false,
        dedicated_pool_label: None,
        priority_class_name: None,
        workload_shape: WorkloadShape::InformerDeployment,
        storage_class: None,
        rbac_profile: RbacProfile::NamespaceScopedAllowlist,
        allowed_namespaces: vec![String::from("payments"), String::from("checkout")],
        include_cluster_node_read: true,
        auth_profile: AuthProfile::EntraWorkloadIdentity,
        entra_workload_identity: Some(EntraWorkloadIdentityConfig {
            tenant_id: String::from("00000000-0000-0000-0000-000000000001"),
            client_id: String::from("00000000-0000-0000-0000-000000000002"),
            audience: String::from("api://AzureADTokenExchange"),
            issuer: String::from("https://eastus.oic.prod-aks.azure.com/0001/0002/"),
        }),
        auto_rotated_mtls: None,
        static_secret_name: None,
        static_secret_opt_in: false,
        network_policy_mode: NetworkPolicyMode::CiliumNetworkPolicy,
        gateway_origin: String::from("https://connector-gw.internal.fdai.local:8443"),
        gateway_port: 8443,
        gateway_cidrs: vec![String::from("10.240.10.0/24")],
        gateway_peer: None,
        gateway_fqdns: vec![String::from("connector-gw.internal.fdai.local")],
        api_port: 443,
        api_cidrs: vec![],
        dns_cidrs: vec![String::from("10.43.0.10/32")],
        cpu_request_millicores: 50,
        memory_request_mib: 64,
        cpu_limit_millicores: 200,
        memory_limit_mib: 128,
        execution_authority: false,
    }
}

#[test]
fn default_modern_profile_validates_and_digests_deterministically() -> Result<(), String> {
    let spec = sample_observer_spec();
    spec.validate().map_err(String::from)?;
    assert_eq!(spec.canonical_recipe_digest_hex(), spec.canonical_recipe_digest_hex());
    assert!(is_valid_observer_namespace("fdai-observer"));
    assert!(!is_valid_observer_namespace("kube-system"));
    assert!(!is_valid_observer_namespace("default"));
    assert!(!is_valid_observer_namespace("fdai-runtime"));
    assert!(is_pinned_image_digest(&spec.image));
    assert!(!is_pinned_image_digest("ghcr.io/fdai/observer:latest"));
    Ok(())
}

#[test]
fn rejects_system_critical_priority_and_unapproved_system_fallback() {
    let mut spec = sample_observer_spec();
    spec.placement_profile = PlacementProfile::ExplicitSystemFallback;
    spec.system_fallback_approved = false;
    assert!(spec.validate().is_err());

    spec.system_fallback_approved = true;
    spec.priority_class_name = Some(String::from("system-node-critical"));
    assert!(spec.validate().is_err());

    spec.priority_class_name = None;
    spec.execution_authority = true;
    assert!(spec.validate().is_err());
}

#[test]
fn rejects_static_mtls_without_explicit_opt_in() {
    let mut spec = sample_observer_spec();
    spec.auth_profile = AuthProfile::StaticSecretMtls;
    spec.static_secret_name = Some(String::from("observer-mtls"));
    spec.static_secret_opt_in = false;
    assert!(spec.validate().is_err());

    spec.static_secret_opt_in = true;
    assert!(spec.validate().is_ok());
}

#[test]
fn redteam_sha256_origin_fqdn_cidr_and_privacy_bounds_hold() {
    assert_eq!(
        sha256_hex(b"abc"),
        "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert!(!is_valid_https_origin("https://user:pass@gw.internal.local:8443"));
    assert!(!is_valid_https_origin("https://169.254.169.254:443"));
    assert!(!is_valid_https_origin("https://gw.internal.local/path"));
    assert!(!is_valid_fqdn("*.internal.local"));
    assert!(!is_valid_bounded_ipv4_cidr("169.254.169.0/24", 16));

    let mut spec = sample_observer_spec();
    spec.gateway_cidrs = vec![String::from("10.240.10.0/24"), String::from("10.240.10.0/24")];
    assert!(spec.validate().is_err());

    let bad_obs = LifecycleEventObservation {
        observation_id: String::from("obs-1"),
        event_uid: String::from("ev-1"),
        object_uid: String::from("uid-1"),
        object_kind: String::from("TokenRequest"),
        namespace: String::from("payments"),
        owner_uid: None,
        reason: String::from("Created"),
        event_type: String::from("Normal"),
        lifecycle_kind: String::from("token"),
        action: String::from("Create"),
        api_group: String::from("events.k8s.io"),
        occurred_at_epoch_s: 1000,
        recorded_at_epoch_s: 1001,
        occurrence_count: 1,
    };
    assert!(bad_obs.validate().is_err());
    assert!(contains_secret_or_control_chars("Bearer abc123"));
    assert!(contains_secret_or_control_chars("line1\nline2"));
}

#[test]
fn parses_embedded_catalog_and_recommended_defaults() {
    let catalog = load_embedded_azure_iam_catalog();
    assert!(catalog.is_ok());
    if let Ok(cat) = catalog {
        assert_eq!(cat.groups.len(), 3);
        assert_eq!(cat.defaults.custom_role_scope, "subscription");
        assert!(!cat.defaults.pim_required);
        assert_eq!(cat.defaults.binding_mode, "direct");
        assert_eq!(cat.defaults.dev_gateway_executor_group, "operator");
        assert_eq!(cat.human_admin_groups.len(), 5);
        assert_eq!(cat.no_target_azure_role_agents.len(), 12);
    }
    let digest = azure_iam_catalog_digest_hex(EMBEDDED_AZURE_IAM_CATALOG_JSON);
    assert_eq!(digest.len(), 16);
}

#[test]
fn default_report_holds_constitutional_invariants_and_rejects_authority_tampering() {
    let mut report = AzureResourceHotCausalReportContract {
        schema_version: String::from("1.0.0"),
        subscription_id: String::from("sub-test-01"),
        epistemic_empty_status: String::from("incomplete_unverified"),
        ..Default::default()
    };
    assert!(report.invariants_hold());

    report.execution_authority = true;
    assert!(!report.invariants_hold());
    report.execution_authority = false;

    report.self_reward = 0.01;
    assert!(!report.invariants_hold());
    report.self_reward = 0.0;

    report.phenomenal_consciousness_proven = true;
    assert!(!report.invariants_hold());
}

#[test]
fn validates_change_request_and_rejects_a4_execution() {
    let mut req = ChangeRequestContract {
        change_id: "CHG-2026-0001".to_string(),
        change_model: "normal".to_string(),
        state: "pending_approval".to_string(),
        risk_tier: "A3".to_string(),
        promotion_mode: "shadow".to_string(),
        target_scope: "sub-prod/rg-orders".to_string(),
        affected_resources: vec!["aks-orders-01".to_string()],
        summary: "Scale AKS node pool for peak traffic".to_string(),
        requested_by: "operator@example.com".to_string(),
        planned_start_utc: "2026-11-28T01:00:00Z".to_string(),
        planned_end_utc: "2026-11-28T02:00:00Z".to_string(),
        rollback_ref: "git:revert/pr-421".to_string(),
        idempotency_key: "chg-2026-0001-v1".to_string(),
        evidence_digest: "ev-digest-abc".to_string(),
        quorum_required: 1,
        quorum_approved: 0,
        external_ticket_ref: Some("CHG0042190".to_string()),
    };
    assert_eq!(req.validate(), Ok(()));
    assert_eq!(req.canonical_digest_hex().len(), 16);
    assert_eq!(compute_change_contract_digest_hex("CHG-2026-0001").len(), 16);

    req.risk_tier = "A4".to_string();
    req.state = "approved".to_string();
    assert!(req.validate().is_err());
}

#[test]
fn validates_window_and_standard_template_auto_eligibility() {
    let win = ChangeWindowContract {
        window_id: "WIN-FREEZE-Q4".to_string(),
        window_kind: "freeze".to_string(),
        title: "Peak Commerce Change Freeze".to_string(),
        scope_pattern: "sub-prod/*".to_string(),
        start_utc: "2026-11-27T00:00:00Z".to_string(),
        end_utc: "2026-11-30T23:59:59Z".to_string(),
        timezone: "UTC".to_string(),
        emergency_override_allowed: true,
        active: true,
    };
    assert_eq!(win.validate(), Ok(()));

    let mut tpl = StandardChangeTemplateContract {
        template_id: "STD-TLS-RENEW".to_string(),
        title: "Standard TLS Certificate Rotation".to_string(),
        action_type_id: "ops.rotate-tls-cert".to_string(),
        max_risk_tier: "A2".to_string(),
        promotion_mode: "shadow".to_string(),
        min_success_score_pct: 90,
        max_blast_radius_resources: 5,
        rollback_contract_id: "rb-tls-prev-secret".to_string(),
        requires_dry_run: true,
    };
    assert!(!tpl.is_auto_approval_eligible(96));
    tpl.promotion_mode = "enforce".to_string();
    assert!(tpl.is_auto_approval_eligible(96));
    assert!(!tpl.is_auto_approval_eligible(85));
}

#[test]
fn code_security_hot_module_invariants() {
    let s = CodeSecurityHotVerdictContract::default();
    assert!(!s.execution_authority);
    assert_eq!(s.self_reward, 0.0);
    assert!(!s.phenomenal_consciousness_proven);
    let c = HotVulnerabilityCalibrationContract::default();
    assert!(!c.execution_authority);
    assert_eq!(c.self_reward, 0.0);
    assert!(!c.phenomenal_consciousness_proven);
}

#[test]
fn catalog_is_consistent_and_editions_are_strictly_nested() -> Result<(), String> {
    let cat = console_menu_catalog();
    assert_eq!(cat.schema_version, CONSOLE_MENU_CATALOG_SCHEMA);
    assert_eq!(cat.domains.len(), 8);
    assert_eq!(cat.panels.len(), 73);

    let lite = panel_ids_for_edition(EDITION_LITE_ID).ok_or("missing lite edition")?;
    let std = panel_ids_for_edition(EDITION_STANDARD_ID).ok_or("missing standard edition")?;
    let full = panel_ids_for_edition(EDITION_ENTERPRISE_ID).ok_or("missing enterprise edition")?;

    let lite_set: BTreeSet<String> = lite.iter().map(|s| String::from(*s)).collect();
    let std_set: BTreeSet<String> = std.iter().map(|s| String::from(*s)).collect();
    let full_set: BTreeSet<String> = full.iter().map(|s| String::from(*s)).collect();

    assert!(lite_set.is_subset(&std_set));
    assert!(std_set.is_subset(&full_set));
    assert_eq!(full_set.len(), 67);

    for locked in &cat.locked_panels {
        assert!(lite_set.contains(locked), "locked panel '{locked}' must be in Lite");
    }
    for chg in ["change-requests", "change-calendar", "change-policies"] {
        assert!(!lite_set.contains(chg), "'{chg}' must stay above Lite");
        assert!(std_set.contains(chg), "'{chg}' must be in Standard");
    }
    let mut spoof = lite_set.clone();
    spoof.insert(String::from("hil-queue"));
    assert!(is_panel_set_within_lite(&lite_set));
    assert!(!is_panel_set_within_lite(&spoof));

    assert_eq!(cat.edition_templates.len(), 4);
    for tpl in &cat.edition_templates {
        let tpl_set: BTreeSet<String> = tpl.panels.iter().cloned().collect();
        for pid in &tpl.panels {
            assert!(full_set.contains(pid), "template '{}' references unknown panel '{pid}'", tpl.id);
        }
        for locked in &cat.locked_panels {
            assert!(tpl_set.contains(locked), "template '{}' missing locked panel '{locked}'", tpl.id);
        }
        assert_eq!(resolve_required_panels(&tpl_set), tpl_set);
        assert!(!is_panel_set_within_lite(&tpl_set));
    }

    let mut req_only = BTreeSet::new();
    req_only.insert(String::from("change-requests"));
    let resolved = resolve_required_panels(&req_only);
    assert!(resolved.contains("change-policies"));
    assert!(resolved.contains("dashboard"));
    assert!(resolved.contains("audit"));
    assert!(resolved.contains("settings-general"));

    for (legacy_id, target_id) in &cat.panel_aliases {
        assert!(!full_set.contains(legacy_id));
        assert!(full_set.contains(target_id));
    }
    for dep in &cat.deprecated_panels {
        assert!(!full_set.contains(dep));
        assert!(!cat.panel_aliases.contains_key(dep));
    }
    Ok(())
}

/// The Console build script keeps its own list to reject unknown names in a limited build.
#[test]
fn console_build_script_lists_the_same_panels_as_the_catalog() {
    let script = include_str!("../../../../console_rs/build.rs");
    let list = script
        .split_once("const ALL_PANELS")
        .and_then(|(_, rest)| rest.split_once("];"))
        .map_or("", |(list, _)| list);
    let listed: BTreeSet<&str> = list
        .lines()
        .filter_map(|line| line.trim().strip_prefix('"')?.strip_suffix("\","))
        .collect();
    let cat = console_menu_catalog();
    let known: BTreeSet<&str> = cat.panels.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(listed, known);
}

#[test]
fn canonicalize_panel_ids_migrates_aliases_drops_deprecated_and_flags_unknown() {
    let valid: BTreeSet<&str> = ["dashboard", "code-security", "audit"].into_iter().collect();
    let mut aliases = BTreeMap::new();
    aliases.insert(String::from("legacy-sec"), String::from("code-security"));
    let deprecated: BTreeSet<&str> = ["old-removed-view"].into_iter().collect();

    let res = canonicalize_panel_ids_with_tables(
        ["dashboard", "legacy-sec", "old-removed-view", "totally-fake"],
        &valid,
        &aliases,
        &deprecated,
    );
    assert_eq!(
        res.resolved,
        [String::from("dashboard"), String::from("code-security")]
            .into_iter()
            .collect()
    );
    assert_eq!(
        res.migrated_aliases,
        vec![(String::from("legacy-sec"), String::from("code-security"))]
    );
    assert_eq!(res.dropped_deprecated, vec![String::from("old-removed-view")]);
    assert_eq!(res.unknown, vec![String::from("totally-fake")]);

    assert_eq!(subscription_mode_for_stencil(EDITION_LITE_ID), SUBSCRIPTION_MODE_EDITION_TRACK);
    assert_eq!(subscription_mode_for_stencil(ROLE_SECURITY_WATCH_ID), SUBSCRIPTION_MODE_EDITION_TRACK);
    assert_eq!(subscription_mode_for_stencil("custom-my-ops"), SUBSCRIPTION_MODE_PINNED_CUSTOM);
}

#[test]
fn shared_contract_helpers_validate_diff_export_and_parse_profiles() -> Result<(), String> {
    assert!(validate_catalog_integrity().is_ok());

    let lite: BTreeSet<String> = lite_panel_id_set();
    let std: BTreeSet<String> = panel_ids_for_edition(EDITION_STANDARD_ID)
        .ok_or("missing standard edition")?
        .into_iter()
        .map(String::from)
        .collect();
    let d = diff_panel_sets(&lite, &std);
    assert_eq!(d.common_count, lite.len());
    assert!(d.removed.is_empty());
    assert!(d.added.contains(&String::from("hil-queue")));

    let env_txt = render_stencil_env_exports("lite-observe-alert", &lite)?;
    assert!(env_txt.contains("FDAI_STENCIL_ID='lite-observe-alert'"));
    assert!(env_txt.contains("FDAI_STENCIL_EDITION='lite-observe-alert'"));
    assert!(env_txt.contains("FDAI_STENCIL_ENFORCE_INACTIVE_MENUS='1'"));
    assert!(render_stencil_env_exports("bad;rm -rf /", &lite).is_err());

    let envelope = r#"{"profile":{"stencil":{"stencil_id":"custom-ops","topology_profile":"standard-sre","enabled_panel_ids":["dashboard","audit","settings-general","incidents"]}}}"#;
    let parsed = parse_stencil_profile_json(envelope)?;
    assert_eq!(parsed.stencil_id, "custom-ops");
    assert_eq!(parsed.subscription_mode, SUBSCRIPTION_MODE_PINNED_CUSTOM);
    assert_eq!(parsed.enabled_panel_ids.len(), 4);
    assert!(parse_stencil_profile_json(r#"{"stencil_id":"bad id","enabled_panel_ids":["dashboard"]}"#).is_err());

    let summary = compute_profile_validation_summary(&parsed);
    assert!(summary.strictly_lite);
    assert!(summary.watermark_free);
    assert_eq!(summary.recommended_tier, "lite");
    assert!(summary.missing_locked_panels.is_empty());
    assert_eq!(summary.enabled_count, 4);
    Ok(())
}

#[test]
fn normalize_stencil_request_path_defeats_encoding_case_slash_and_traversal_bypasses() {
    assert_eq!(normalize_stencil_request_path("/GOVERNANCE/Rules/"), Some(String::from("/governance/rules")));
    assert_eq!(normalize_stencil_request_path("/%67overnance/%72ules?tab=1#sec"), Some(String::from("/governance/rules")));
    assert_eq!(normalize_stencil_request_path("/governance%252frules"), Some(String::from("/governance/rules")));
    assert_eq!(normalize_stencil_request_path("//overview/../governance///rules/"), Some(String::from("/governance/rules")));
    assert_eq!(normalize_stencil_request_path("/overview/..\\labs\\demo/"), Some(String::from("/labs/demo")));
    assert_eq!(normalize_stencil_request_path("/"), Some(String::from("/")));
    assert_eq!(normalize_stencil_request_path("/governance%00/rules"), None);
    assert_eq!(normalize_stencil_request_path("/governance%ZZ"), None);
}

#[test]
fn compare_semver_strict_orders_stable_and_prereleases_correctly() {
    assert_eq!(compare_semver_strict("1.0.0", "1.0.0"), Some(Ordering::Equal));
    assert_eq!(compare_semver_strict("1.0.0", "1.0.0-rc.1"), Some(Ordering::Greater));
    assert_eq!(compare_semver_strict("1.0.0-alpha.2", "1.0.0-alpha.10"), Some(Ordering::Less));
    assert_eq!(compare_semver_strict("1.2.0", "1.10.0"), Some(Ordering::Less));
    assert_eq!(compare_semver_strict("2.0.0", "1.99.99"), Some(Ordering::Greater));
    assert_eq!(compare_semver_strict("01.0.0", "1.0.0"), None);
    assert_eq!(compare_semver_strict("not-semver", "1.0.0"), None);
}

#[test]
fn hot_contracts_preserve_digest_determinism_and_no_authority_defaults() {
    let binding = HotBindingContract::default();
    assert!(!binding.execution_authority);
    assert!(!binding.phenomenal_consciousness_proven);

    let d1 = compute_hot_receipt_digest_hex("s1:001|drift:0.12");
    let d2 = compute_hot_receipt_digest_hex("s1:001|drift:0.12");
    let d3 = compute_hot_receipt_digest_hex("s1:002|drift:0.12");
    assert_eq!(d1.len(), 16);
    assert_eq!(d1, d2);
    assert_ne!(d1, d3);

    let settlement = HotPostSettlementContract::default();
    assert_eq!(settlement.self_reward, 0.0);
    assert!(!settlement.execution_authority);
}

#[test]
fn subscription_security_contract_defaults_and_new_signal_kinds_roundtrip() -> Result<(), String> {
    let mut node = SecurityNode::hardened_default(
        "vm-gpu-1",
        SecurityNodeKind::ComputeWorkload,
        "Microsoft.Compute/virtualMachines",
        "rg-prod",
        "vm-gpu-1",
    );
    node.location = String::from("eastus");
    node.sku_tier = String::from("Standard_ND96asr_v4");
    node.estimated_hourly_cost_cents = 327_700;
    node.tenant_id = String::from("tenant-primary");

    let mut snap = SubscriptionSecuritySnapshot::new("sub-001", 1_750_000_000_000);
    snap.allowed_regions = vec![String::from("koreacentral"), String::from("eastus")];
    snap.active_incident_coalesce_seconds = DEFAULT_ACTIVE_INCIDENT_COALESCE_SECONDS;
    snap.nodes.push(node);
    snap.activity_signals.push(SecurityActivitySignal {
        signal_id: String::from("sig-cost-1"),
        event_time_ms: 1_750_000_000_000,
        actor_id: String::from("spn-agent"),
        target_node_id: String::from("vm-gpu-1"),
        kind: ActivitySignalKind::HighCostResourceProvisioned,
        anomaly_score_x100: 460,
        detail: String::from("GPU ND96asr_v4 created"),
    });

    let raw = serde_json::to_string(&snap).map_err(|e| e.to_string())?;
    let parsed: SubscriptionSecuritySnapshot =
        serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    assert_eq!(parsed.nodes[0].sku_tier, "Standard_ND96asr_v4");
    assert_eq!(parsed.nodes[0].estimated_hourly_cost_cents, 327_700);
    assert_eq!(parsed.active_incident_coalesce_seconds, 180);
    assert_eq!(
        parsed.activity_signals[0].kind,
        ActivitySignalKind::HighCostResourceProvisioned
    );
    Ok(())
}

fn sample_valid_ast() -> DeclarativeThreatPatternAst {
    DeclarativeThreatPatternAst {
        schema_version: String::from(THREAT_PATTERN_AST_SCHEMA_VERSION),
        pattern_id: String::from("ti-ast-cmk-exfil-01"),
        title_en: String::from("BYOK CMK tamper paired with backup sabotage"),
        title_ko: String::from("BYOK CMK 변조 및 백업 무력화 연쇄"),
        severity: AttackPathSeverity::Critical,
        mitre_techniques: vec![String::from("T1486"), String::from("AML.T0051.001")],
        recommended_action_type: String::from("tool.file-security-followup"),
        root_predicate: ThreatPredicateNode::All {
            children: vec![
                ThreatPredicateNode::ArmResourceTypePresent {
                    arm_resource_type: String::from("Microsoft.RecoveryServices/vaults"),
                },
                ThreatPredicateNode::SignalCountAtLeast {
                    kind: ActivitySignalKind::CloudCmkOrCryptoTampered,
                    min_count: 1,
                    within_window_ms: 600_000,
                    min_anomaly_score_x100: 400,
                },
            ],
        },
        unless_inhibitors: vec![UnlessInhibitorKind::TrustedAzureBackupActor],
        autonomy_mode: String::from("shadow"),
        requires_hil_approval: true,
        provenance_sources: Vec::new(),
    }
}

#[test]
fn closed_vocabulary_ast_accepts_valid_spec_and_rejects_hallucinations_regex_and_depth_overflow() {
    assert!(sample_valid_ast().validate().is_ok());

    let mut bad_arm = sample_valid_ast();
    bad_arm.root_predicate = ThreatPredicateNode::ArmResourceTypePresent {
        arm_resource_type: String::from("Microsoft.HallucinatedAI/magicVaults"),
    };
    assert_eq!(bad_arm.validate(), Err("ast_unverified_arm_resource_type_rejected"));

    let mut bad_mitre = sample_valid_ast();
    bad_mitre.mitre_techniques = vec![String::from("T999999-FAKE")];
    assert_eq!(bad_mitre.validate(), Err("invalid_mitre_technique_id"));

    let mut bad_regex = sample_valid_ast();
    bad_regex.title_en = String::from("Match (?:a+)+.*");
    assert_eq!(bad_regex.validate(), Err("invalid_or_unsafe_pattern_title"));

    let mut deep = sample_valid_ast();
    deep.root_predicate = ThreatPredicateNode::All {
        children: vec![ThreatPredicateNode::All {
            children: vec![ThreatPredicateNode::All {
                children: vec![ThreatPredicateNode::EdgeRelationPresent {
                    relation: SecurityRelation::CanMutateRbac,
                }],
            }],
        }],
    };
    assert_eq!(deep.validate(), Err("ast_depth_exceeds_maximum_3"));

    let mut bad_auto = sample_valid_ast();
    bad_auto.autonomy_mode = String::from("enforce");
    assert_eq!(
        bad_auto.validate(),
        Err("dynamic_rule_must_start_in_shadow_with_hil_approval")
    );
}

fn sample_verified_finding() -> ProofCarryingFindingContract {
    let receipt = evaluate_traversal_budget(TraversalBudget::default(), 4, 128, 12, 0);
    ProofCarryingFindingContract::new_shadow_verified(
        "VPF-001",
        VulnerabilityDomain::CodeSecurity,
        "CWE-89",
        "src/api/query.rs",
        "IRIS+LLMDFA",
        "ifds:req.param->sql.exec",
        Some(String::from("t2-spec-42")),
        ProofEvidenceGrade::DeterministicStaticProof,
        0.94,
        receipt,
    )
}

#[test]
fn traversal_budget_fails_closed_on_exceeded_or_invalid_limits() {
    let ok = evaluate_traversal_budget(TraversalBudget::default(), 6, 2048, 128, 0);
    assert!(ok.is_complete());

    let hop_exceeded = evaluate_traversal_budget(TraversalBudget::default(), 7, 100, 10, 2);
    assert!(hop_exceeded.truncated);
    assert_eq!(hop_exceeded.omitted_count, 2);
    assert!(!hop_exceeded.is_complete());

    let omitted_only = evaluate_traversal_budget(TraversalBudget::default(), 2, 10, 3, 1);
    assert!(omitted_only.truncated);

    let zero_budget = evaluate_traversal_budget(TraversalBudget::new(0, 100, 10), 0, 0, 0, 0);
    assert!(zero_budget.truncated);
}

#[test]
fn constitutional_invariants_reject_authority_reward_nan_and_non_shadow() {
    let base = sample_verified_finding();
    assert!(base.invariants_hold());
    assert!(!base.eligible_for_promotion());

    let mut with_exec = base.clone();
    with_exec.execution_authority = true;
    assert!(!with_exec.invariants_hold());

    let mut with_reward = base.clone();
    with_reward.self_reward = 0.01;
    assert!(!with_reward.invariants_hold());

    let mut with_nan_reward = base.clone();
    with_nan_reward.self_reward = f64::NAN;
    assert!(!with_nan_reward.invariants_hold());

    let mut non_shadow = base.clone();
    non_shadow.shadow_only = false;
    assert!(!non_shadow.invariants_hold());

    let mut hypothesis_claimed_verified = base.clone();
    hypothesis_claimed_verified.evidence_grade = ProofEvidenceGrade::HypothesisOnly;
    assert!(!hypothesis_claimed_verified.invariants_hold());
}

#[test]
fn promotion_requires_vidar_verification_and_non_truncated_budget() {
    let mut finding = sample_verified_finding();
    assert!(!finding.eligible_for_promotion());

    finding.vidar_effect_verified = Some(false);
    assert!(!finding.eligible_for_promotion());

    finding.vidar_effect_verified = Some(true);
    assert!(finding.eligible_for_promotion());

    finding.budget_receipt =
        evaluate_traversal_budget(TraversalBudget::default(), 6, 2048, 129, 1);
    assert!(!finding.eligible_for_promotion());
}

#[test]
fn proof_digest_is_deterministic_and_sensitive_to_proof_changes() {
    let d1 = compute_proof_digest_hex("F1", "cloud_formal", "CWE-284", "kv-prod", "smt:allow");
    let d2 = compute_proof_digest_hex("F1", "cloud_formal", "CWE-284", "kv-prod", "smt:allow");
    let d3 = compute_proof_digest_hex("F1", "cloud_formal", "CWE-284", "kv-prod", "smt:deny");
    assert_eq!(d1.len(), 16);
    assert_eq!(d1, d2);
    assert_ne!(d1, d3);
}

#[test]
fn v1_proof_contract_json_deserializes_with_default_none_ast_evidence() {
    let mut finding = sample_verified_finding();
    finding.vidar_effect_verified = Some(true);
    let serialized = serde_json::to_value(&finding);
    assert!(serialized.is_ok());
    if let Ok(mut val) = serialized {
        if let Some(obj) = val.as_object_mut() {
            obj.remove("ast_path_evidence");
        }
        let restored = serde_json::from_value::<ProofCarryingFindingContract>(val);
        assert!(restored.is_ok());
        if let Ok(restored) = restored {
            assert!(restored.ast_path_evidence.is_none());
            assert!(restored.invariants_hold());
            assert!(restored.eligible_for_promotion());
        }
    }
}

#[test]
fn ast_evidence_truncation_or_incomplete_coverage_fails_closed_for_promotion() {
    let mut finding = sample_verified_finding();
    finding.vidar_effect_verified = Some(true);

    let complete_ev = AstPathConstraintEvidence {
        schema_version: String::from("fdai.code_analyzer.path_slice.v2"),
        frontier_guards: vec![String::from("len > 16")],
        boundary_predicates: vec![String::from("memcpy: copy_len > dst_size(64)")],
        ifds_flow_paths: vec![String::from("input->parse_hdr->memcpy")],
        typestate_alerts: Vec::new(),
        causal_chokepoints: vec![String::from("parse_hdr")],
        entrypoint_profile: Some(AstEntrypointInputProfile {
            entrypoint_name: String::from("LLVMFuzzerTestOneInput"),
            input_kind: String::from("binary_structured"),
            script_language_hint: None,
            confidence: 0.91,
            magic_literals: vec![String::from("\"PNG\"")],
            switch_constants: vec![String::from("0x4948")],
            struct_field_hints: vec![String::from("hdr.len")],
        }),
        coverage_incomplete: false,
        truncated_receipt: Some(evaluate_traversal_budget(
            TraversalBudget::default(),
            3,
            64,
            20,
            0,
        )),
    };
    let promoted = finding.clone().with_ast_path_evidence(complete_ev.clone());
    assert!(promoted.invariants_hold());
    assert!(promoted.eligible_for_promotion());

    let mut incomplete_flag = complete_ev.clone();
    incomplete_flag.coverage_incomplete = true;
    let blocked_flag = finding.clone().with_ast_path_evidence(incomplete_flag);
    assert!(blocked_flag.invariants_hold());
    assert!(!blocked_flag.eligible_for_promotion());

    let mut truncated_ev = complete_ev;
    truncated_ev.truncated_receipt = Some(evaluate_traversal_budget(
        TraversalBudget::default(),
        9,
        5000,
        400,
        12,
    ));
    let blocked_trunc = finding.with_ast_path_evidence(truncated_ev);
    assert!(blocked_trunc.invariants_hold());
    assert!(!blocked_trunc.eligible_for_promotion());
}

#[test]
fn ast_evidence_non_finite_entrypoint_confidence_fails_invariants() {
    let mut finding = sample_verified_finding();
    finding.vidar_effect_verified = Some(true);
    let bad_ev = AstPathConstraintEvidence {
        entrypoint_profile: Some(AstEntrypointInputProfile {
            entrypoint_name: String::from("main"),
            input_kind: String::from("text_script"),
            confidence: f64::NAN,
            ..Default::default()
        }),
        ..Default::default()
    };
    let invalid = finding.with_ast_path_evidence(bad_ev);
    assert!(!invalid.invariants_hold());
    assert!(!invalid.eligible_for_promotion());
}
