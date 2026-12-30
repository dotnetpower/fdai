// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;

#[test]
fn classify_catalog_separates_t1_nano_mini_and_t2_frontier_plus_partners() {
    let models = vec![
        json!({
            "model": {
                "format": "OpenAI",
                "name": "gpt-5.4-nano",
                "version": "2026-03-05",
                "lifecycleStatus": "GenerallyAvailable",
                "capabilities": {"chatCompletion": "true"},
                "skus": [{"name": "GlobalStandard", "capacity": {"default": 50, "maximum": 1000}}]
            }
        }),
        json!({
            "model": {
                "format": "OpenAI",
                "name": "gpt-5.4-mini",
                "version": "2026-03-05",
                "lifecycleStatus": "GenerallyAvailable",
                "capabilities": {"chatCompletion": "true"},
                "skus": [{"name": "GlobalStandard", "capacity": {"default": 50, "maximum": 1000}}]
            }
        }),
        json!({
            "model": {
                "format": "OpenAI",
                "name": "gpt-5.4",
                "version": "2026-03-05",
                "lifecycleStatus": "GenerallyAvailable",
                "capabilities": {"chatCompletion": "true"},
                "skus": [{"name": "GlobalStandard", "capacity": {"default": 30, "maximum": 1000}}]
            }
        }),
        json!({
            "model": {
                "format": "Anthropic",
                "name": "claude-sonnet-4-5",
                "version": "20250929",
                "lifecycleStatus": "GenerallyAvailable",
                "capabilities": {"chatCompletion": "true"},
                "skus": [{"name": "GlobalStandard", "capacity": {"default": 20, "maximum": 500}}]
            }
        }),
    ];
    let usages = vec![
        json!({"name": {"value": "OpenAI.GlobalStandard.gpt-5.4-nano"}, "limit": 200.0, "currentValue": 0.0}),
        json!({"name": {"value": "OpenAI.GlobalStandard.gpt-5.4-mini"}, "limit": 100.0, "currentValue": 50.0}),
        json!({"name": {"value": "OpenAI.GlobalStandard.gpt-5.4"}, "limit": 100.0, "currentValue": 0.0}),
    ];

    let catalog = classify_catalog_entries("AIServices", &models, &[], &usages);
    let nano = catalog.iter().find(|m| m.family == "gpt-5.4-nano");
    assert_eq!(nano.map(|m| m.tier.as_str()), Some("T1"));
    assert_eq!(nano.map(|m| m.sub_class.as_str()), Some("nano"));
    assert_eq!(nano.map(|m| m.provisionable), Some(true));

    let claude = catalog.iter().find(|m| m.family == "claude-sonnet-4-5");
    assert_eq!(claude.map(|m| m.tier.as_str()), Some("T2"));
    assert_eq!(claude.map(|m| m.is_partner), Some(true));
    assert_eq!(claude.map(|m| m.provisionable), Some(true));

    let plan_both = build_batch_provision_plan(&catalog, "both", true, None);
    assert_eq!(plan_both.len(), 4);

    let oai_catalog = classify_catalog_entries("OpenAI", &models, &[], &usages);
    let claude_oai = oai_catalog.iter().find(|m| m.family == "claude-sonnet-4-5");
    assert_eq!(claude_oai.map(|m| m.status.as_str()), Some("account-kind-mismatch"));
    assert_eq!(claude_oai.map(|m| m.provisionable), Some(false));
}

#[test]
fn t1_routing_selects_fastest_healthy_and_excludes_failed_candidates() {
    let now = 10_000_u64;
    let meta = vec![
        ("fdai-t1-gpt-5.4-mini".into(), "gpt-5.4-mini".into(), "OpenAI".into(), "https://ep.openai.azure.com".into(), "mini".into()),
        ("fdai-t1-gpt-4.1-nano".into(), "gpt-4.1-nano".into(), "OpenAI".into(), "https://ep.openai.azure.com".into(), "nano".into()),
        ("fdai-t1-broken-mini".into(), "gpt-4o-mini".into(), "OpenAI".into(), "https://ep.openai.azure.com".into(), "mini".into()),
    ];
    let mut hist = BTreeMap::new();
    hist.insert("fdai-t1-gpt-5.4-mini".into(), vec![
        LatencyProbeSample { timestamp_epoch_secs: now - 30, ok: true, total_ms: Some(920), ttft_ms: Some(290), status_code: Some(200), error: None },
        LatencyProbeSample { timestamp_epoch_secs: now - 10, ok: true, total_ms: Some(880), ttft_ms: Some(260), status_code: Some(200), error: None },
    ]);
    hist.insert("fdai-t1-gpt-4.1-nano".into(), vec![
        LatencyProbeSample { timestamp_epoch_secs: now - 30, ok: true, total_ms: Some(410), ttft_ms: Some(120), status_code: Some(200), error: None },
        LatencyProbeSample { timestamp_epoch_secs: now - 10, ok: true, total_ms: Some(390), ttft_ms: Some(115), status_code: Some(200), error: None },
    ]);
    hist.insert("fdai-t1-broken-mini".into(), vec![
        LatencyProbeSample { timestamp_epoch_secs: now - 10, ok: false, total_ms: None, ttft_ms: None, status_code: Some(429), error: Some("http_429".into()) },
    ]);
    let snap = compute_t1_routing_snapshot(true, 300, now, &meta, &hist);
    assert_eq!(snap.selection_reason, "latency");
    assert_eq!(snap.selected_deployment.as_deref(), Some("fdai-t1-gpt-4.1-nano"));
    assert_eq!(snap.selected_p50_ms, Some(410));
    let broken = snap.candidates.iter().find(|c| c.deployment == "fdai-t1-broken-mini");
    assert_eq!(broken.map(|c| c.status.as_str()), Some("unhealthy"));
}

#[test]
fn lightweight_models_use_50pct_tpm_and_exclude_expiring_inference() -> Result<(), String> {
    // Fixed reference timestamp: 2026-12-06T00:00:00Z
    let now_2026_12_06 =
        parse_iso_date_epoch_secs("2026-12-06").ok_or("reference date must parse")?;
    let models = vec![
        json!({
            "model": {
                "format": "OpenAI",
                "name": "gpt-6-luna",
                "version": "2026-09-22",
                "lifecycleStatus": "GenerallyAvailable",
                "deprecation": {"inference": "2028-03-11T00:00:00Z"},
                "capabilities": {"chatCompletion": "true"},
                "skus": [{"name": "GlobalStandard", "capacity": {"default": 10, "maximum": 1000}}]
            }
        }),
        json!({
            "model": {
                "format": "OpenAI",
                "name": "gpt-5.4-nano",
                "version": "2026-03-17",
                "lifecycleStatus": "GenerallyAvailable",
                "deprecation": {"inference": "2027-09-21T00:00:00Z"},
                "capabilities": {"chatCompletion": "true"},
                "skus": [{"name": "GlobalStandard", "capacity": {"default": 10, "maximum": 100000}}]
            }
        }),
        json!({
            "model": {
                "format": "Microsoft",
                "name": "MAI-Code-1.1-Flash",
                "version": "2026-09-15",
                "lifecycleStatus": "Preview",
                "deprecation": {"inference": "2026-12-09T00:00:00Z"},
                "capabilities": {"chatCompletion": "true"},
                "skus": [{"name": "GlobalStandard", "usageName": "AIServices.GlobalStandard.MAI-Code-1.1-Flash", "capacity": {"default": 10, "maximum": 1000000}}]
            }
        }),
        json!({
            "model": {
                "format": "Microsoft",
                "name": "MAI-Thinking-1",
                "version": "2026-06-01",
                "lifecycleStatus": "Preview",
                "deprecation": {"inference": "2027-03-02T00:00:00Z"},
                "capabilities": {"chatCompletion": "true"},
                "skus": [{"name": "GlobalStandard", "usageName": "AIServices.GlobalStandard.MAI-Thinking-1", "capacity": {"default": 10, "maximum": 1000000}}]
            }
        }),
        json!({
            "model": {
                "format": "Microsoft",
                "name": "Phi-4",
                "version": "7",
                "lifecycleStatus": "GenerallyAvailable",
                "deprecation": {"inference": "2027-01-17T00:00:00Z"},
                "capabilities": {"chatCompletion": "true"},
                "skus": [{"name": "GlobalStandard", "usageName": "AIServices.GlobalStandard.Phi-4", "capacity": {"default": 1000, "maximum": 10000}}]
            }
        }),
    ];
    let usages = vec![
        json!({"name": {"value": "OpenAI.GlobalStandard.gpt-6-luna"}, "limit": 1000.0, "currentValue": 0.0}),
        json!({"name": {"value": "OpenAI.GlobalStandard.gpt-5.4-nano"}, "limit": 16000.0, "currentValue": 0.0}),
        json!({"name": {"value": "AIServices.GlobalStandard.MAI-Code-1.1-Flash"}, "limit": 2000.0, "currentValue": 0.0}),
        json!({"name": {"value": "AIServices.GlobalStandard.MAI-Thinking-1"}, "limit": 500.0, "currentValue": 0.0}),
        json!({"name": {"value": "AIServices.GlobalStandard.Phi-4"}, "limit": 1000.0, "currentValue": 0.0}),
    ];

    let catalog = classify_catalog_entries_at("AIServices", &models, &[], &usages, now_2026_12_06);

    let luna = catalog
        .iter()
        .find(|m| m.family == "gpt-6-luna")
        .ok_or("gpt-6-luna must be classified")?;
    assert_eq!(luna.tier, "T1");
    assert!(luna.provisionable);
    assert_eq!(luna.recommended_capacity_tpm, 500_000);

    let nano = catalog
        .iter()
        .find(|m| m.family == "gpt-5.4-nano")
        .ok_or("gpt-5.4-nano must be classified")?;
    assert_eq!(nano.tier, "T1");
    assert_eq!(nano.recommended_capacity_tpm, 8_000_000);

    let mai_code = catalog
        .iter()
        .find(|m| m.family == "MAI-Code-1.1-Flash")
        .ok_or("MAI-Code-1.1-Flash must be classified")?;
    assert_eq!(mai_code.status, "inference-expiring");
    assert!(!mai_code.provisionable);
    assert_eq!(mai_code.recommended_capacity_tpm, 0);

    let mai_think = catalog
        .iter()
        .find(|m| m.family == "MAI-Thinking-1")
        .ok_or("MAI-Thinking-1 must be classified")?;
    assert_eq!(mai_think.tier, "T2");
    assert_eq!(mai_think.sub_class, "reasoning");
    assert!(mai_think.provisionable);
    assert_eq!(mai_think.recommended_capacity_tpm, 250_000);

    let phi4 = catalog
        .iter()
        .find(|m| m.family == "Phi-4")
        .ok_or("Phi-4 must be classified")?;
    assert_eq!(phi4.tier, "T1");
    assert!(phi4.provisionable);
    assert_eq!(phi4.recommended_capacity_tpm, 500_000);

    let t1_plan = build_batch_provision_plan(&catalog, "t1_all", true, None);
    let families: BTreeSet<&str> = t1_plan.iter().map(|s| s.family.as_str()).collect();
    assert!(families.contains("gpt-6-luna"));
    assert!(families.contains("gpt-5.4-nano"));
    assert!(!families.contains("MAI-Thinking-1"));
    assert!(families.contains("Phi-4"));
    assert!(!families.contains("MAI-Code-1.1-Flash"));
    Ok(())
}

#[test]
fn arm_provision_error_classifier_marks_unavailable_and_expired_as_skippable() {
    assert_eq!(
        classify_arm_provision_error("ARM deployment creation rejected (HTTP 404): ModelNotFound"),
        ("skipped_model_unavailable", true)
    );
    assert_eq!(
        classify_arm_provision_error("ARM deployment creation rejected (HTTP 400): (ServiceModelDeprecating) cannot be used for new deployments"),
        ("skipped_deprecated", true)
    );
    assert_eq!(
        classify_arm_provision_error("ARM deployment creation rejected (HTTP 400): Model is deprecated for inference"),
        ("skipped_deprecated", true)
    );
    assert_eq!(
        classify_arm_provision_error("ARM deployment creation rejected (HTTP 429): InsufficientQuota"),
        ("skipped_quota_exceeded", true)
    );
    assert_eq!(
        classify_arm_provision_error("ARM deployment creation rejected (HTTP 403): AuthorizationFailed"),
        ("permission_denied", false)
    );
    assert_eq!(
        classify_arm_provision_error("ARM deployment creation rejected (HTTP 403): RequestDisallowedByPolicy"),
        ("policy_denied", false)
    );
}

#[test]
fn an_identity_without_the_role_is_told_apart_from_a_missing_model() {
    let refused = "ARM deployment creation rejected (HTTP 403): {\"error\":{\"code\":\"AuthorizationFailed\"}}";
    assert_eq!(classify_arm_provision_error(refused), ("permission_denied", false));
    assert!(!is_permission_error("Azure ARM HTTP 404: DeploymentNotFound"));
}

#[test]
fn existing_deployments_carry_what_azure_says_about_them() {
    let rows = [
        json!({"name": "chat", "sku": {"name": "DataZoneStandard", "capacity": 30}, "properties": {
            "provisioningState": "Succeeded", "capabilities": {"chatCompletion": "true"},
            "model": {"format": "OpenAI", "name": "gpt-5.4-mini", "version": "2026-03-17"}}}),
        json!({"name": "vectors", "sku": {"name": "Standard", "capacity": 10}, "properties": {
            "provisioningState": "Succeeded", "capabilities": {"embeddings": "true"},
            "model": {"format": "OpenAI", "name": "text-embedding-3-large", "version": "1"}}}),
        json!({"name": "no-model"}),
    ];
    let found = parse_existing_deployments(&rows);
    assert_eq!(found.len(), 2);
    assert_eq!((found[0].tier.as_str(), found[0].capacity_tpm, found[0].sku.as_str()), ("T1", 30_000, "DataZoneStandard"));
    assert_eq!(found[1].tier, "T1-embedding");
}

#[test]
fn a_model_can_be_planned_when_the_quota_is_not_readable() {
    let models = [json!({"name": "gpt-5.4-mini", "format": "OpenAI", "version": "2026-03-17", "lifecycleStatus": "GenerallyAvailable",
        "capabilities": {"chatCompletion": "true"},
        "skus": [{"name": "GlobalStandard", "usageName": "OpenAI.GlobalStandard.gpt-5.4-mini", "capacity": {"default": 10, "maximum": 20}}]})];
    let mut catalog = classify_catalog_entries("OpenAI", &models, &[], &[]);
    assert!(!catalog[0].provisionable);
    plan_without_known_quota(&mut catalog);
    let plan = build_batch_provision_plan(&catalog, "t1_all", false, None);
    assert_eq!((plan.len(), plan[0].capacity_tpm, plan[0].sku_name.as_str()), (1, 20_000, "GlobalStandard"));
}
