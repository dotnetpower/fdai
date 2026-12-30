// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use serde_json::json;

#[test]
fn discovery_never_grants_authority_and_blocks_ssrf() {
    let mut env = AuthorizedScopeEnvelope::default();
    env.approved_subscriptions.insert(String::from("sub-prod"));
    env.authorized_resource_groups.insert(String::from("rg-app"));
    env.enrolled_oss_origins
        .insert(String::from("https://loki.corp.example"));

    assert!(env
        .validate_endpoint_authority(
            "https://api.loganalytics.io/v1/workspaces/ws1/query",
            TelemetryBackendKind::AzureLogAnalytics
        )
        .is_ok());
    assert_eq!(
        env.validate_endpoint_authority(
            "https://evil.attacker.example/v1/workspaces/ws1/query",
            TelemetryBackendKind::AzureLogAnalytics
        ),
        Err("endpoint_rejected_not_official_log_analytics_host")
    );
    assert_eq!(
        env.validate_endpoint_authority(
            "https://169.254.169.254/metadata/instance",
            TelemetryBackendKind::GrafanaLoki
        ),
        Err("endpoint_rejected_private_or_metadata_host")
    );
    assert!(env
        .validate_endpoint_authority(
            "https://loki.corp.example/loki/api/v1/query_range",
            TelemetryBackendKind::GrafanaLoki
        )
        .is_ok());
    assert_eq!(
        env.validate_endpoint_authority(
            "https://discovered-unpinned.example/loki/api/v1/query_range",
            TelemetryBackendKind::GrafanaLoki
        ),
        Err("endpoint_rejected_oss_origin_not_enrolled_and_pinned")
    );
}

#[test]
fn l1_positive_projection_l2_k_anonymity_and_l3_fail_closed_hold() {
    let tags = BTreeMap::new();
    assert_eq!(
        classify_source_privacy("BillingEvents_CL", false, &tags, &[]),
        PrivacyAccessLevel::L3DenyGovernancePii
    );
    assert_eq!(
        classify_source_privacy("SigninLogs", true, &tags, &[]),
        PrivacyAccessLevel::L3DenyGovernancePii
    );

    let approved = vec![String::from("TimeGenerated"), String::from("ResultCode")];
    let l1_spec = SchemaAstKqlSpec {
        table_name: String::from("AppRequests"),
        lookback_minutes: 30,
        resource_arm_id_filter: None,
        project_columns: vec![String::from("TimeGenerated"), String::from("Properties")],
        aggregate_by_dimensions: Vec::new(),
        time_bin_minutes: None,
        limit_rows: 100,
        investigation_l2_query_index: 0,
    };
    assert_eq!(
        compile_schema_ast_kql(
            &l1_spec,
            PrivacyAccessLevel::L1PositiveProjection,
            TelemetryPlanTier::Analytics,
            &approved,
            &[],
        ),
        Err("l1_column_not_in_positive_allowlist")
    );

    // L1 forbids project-away even if manually crafted
    assert_eq!(
        validate_kql_query(
            "AppRequests | project-away ClientIP | take 10",
            PrivacyAccessLevel::L1PositiveProjection,
            TelemetryPlanTier::Analytics,
        ),
        Err("l1_project_away_blacklist_forbidden")
    );

    // L2 blocks high-cardinality dimension and suppresses cohorts < 5
    let l2_bad = SchemaAstKqlSpec {
        table_name: String::from("AppRequests"),
        lookback_minutes: 30,
        resource_arm_id_filter: None,
        project_columns: Vec::new(),
        aggregate_by_dimensions: vec![String::from("UserId")],
        time_bin_minutes: Some(5),
        limit_rows: 50,
        investigation_l2_query_index: 0,
    };
    assert_eq!(
        compile_schema_ast_kql(
            &l2_bad,
            PrivacyAccessLevel::L2AggregateOnly,
            TelemetryPlanTier::Analytics,
            &approved,
            &[],
        ),
        Err("l2_dimension_not_in_allowlist")
    );

    let (kept, dropped) = suppress_small_cohorts(
        &[(String::from("500"), 2), (String::from("200"), 42)],
        5,
    );
    assert_eq!(dropped, 1);
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0], (String::from("200"), 42));

    // Monotonic downgrade never weakens L3 or L4 into L2
    assert_eq!(
        apply_monotonic_privacy_downgrade(
            PrivacyAccessLevel::L3DenyGovernancePii,
            PrivacyAccessLevel::L2AggregateOnly,
        ),
        PrivacyAccessLevel::L3DenyGovernancePii
    );
    assert_eq!(
        apply_monotonic_privacy_downgrade(
            PrivacyAccessLevel::L0AllowFull,
            PrivacyAccessLevel::L2AggregateOnly,
        ),
        PrivacyAccessLevel::L2AggregateOnly
    );
}

#[test]
fn http_200_partial_error_and_kql_promql_logql_guards_enforce_safety() {
    let health = parse_log_analytics_response_health(&json!({
        "tables": [{ "name": "PrimaryResult", "rows": [] }],
        "error": { "code": "PartialError", "message": "Query results truncated" }
    }));
    assert!(health.has_partial_error);
    assert!(health.truncated);
    assert_eq!(health.error_code.as_deref(), Some("PartialError"));

    assert_eq!(
        validate_kql_query(
            "workspace ('other').AppTraces | take 10",
            PrivacyAccessLevel::L0AllowFull,
            TelemetryPlanTier::Analytics,
        ),
        Err("kql_cross_scope_reference_forbidden")
    );
    assert_eq!(
        validate_kql_query(
            "AppTraces // | take 10",
            PrivacyAccessLevel::L0AllowFull,
            TelemetryPlanTier::Analytics,
        ),
        Err("kql_forbidden_operator_or_command")
    );
    assert_eq!(
        validate_kql_query(
            "AzureDiagnostics | join kind=inner AppTraces on OperationId | take 10",
            PrivacyAccessLevel::L0AllowFull,
            TelemetryPlanTier::Basic,
        ),
        Err("basic_or_aux_plan_unsupported_kql_operator")
    );
    assert_eq!(
        validate_promql_query("{__name__=~\".+\"}", 3600, 60, 86400),
        Err("promql_unfiltered_global_matcher_forbidden")
    );
    assert_eq!(
        validate_logql_query("{namespace=\"billing\"}", false, 50),
        Err("unclassified_loki_stream_denied_l3")
    );
    assert_eq!(
        validate_loki_label_value_enumeration(false, PrivacyAccessLevel::L3DenyGovernancePii),
        Err("loki_label_value_enumeration_forbidden")
    );
}

#[test]
fn denial_ledger_separates_human_denials_from_transient_errors_and_rg_routes() {
    assert!(is_transient_non_denial_http_status(401));
    assert!(is_transient_non_denial_http_status(429));
    assert!(is_transient_non_denial_http_status(503));
    assert!(!is_transient_non_denial_http_status(403));

    let fp = compute_permission_fingerprint(
        "fdai-mi-readers",
        "tenant-a",
        "/subscriptions/sub-1/resourceGroups/rg-sec/providers/Microsoft.OperationalInsights/workspaces/law-1",
        &[String::from("Microsoft.OperationalInsights/workspaces/query/*/read")],
        "azure_log_analytics",
        "L0",
        "2026-12-01.1",
        "etag-1",
    );
    let rec = PermissionDecisionRecord {
        permission_fingerprint: fp,
        disposition: DenialDisposition::DenyPermanent,
        downgraded_mode: None,
        policy_revision: String::from("2026-12-01.1"),
        role_assignment_etag: String::from("etag-1"),
        incident_id: None,
        expires_at_epoch_secs: None,
    };
    assert_eq!(
        evaluate_permission_suppression(&rec, 1000, "2026-12-01.1", "etag-1", None),
        PermissionSuppressionOutcome::SuppressPermanent
    );
    assert_eq!(
        evaluate_permission_suppression(&rec, 1000, "2026-12-02.1", "etag-1", None),
        PermissionSuppressionOutcome::ReevaluateRevisionChanged
    );

    let mut env = AuthorizedScopeEnvelope::default();
    env.approved_subscriptions.insert(String::from("sub-1"));
    env.authorized_resource_groups.insert(String::from("rg-app"));
    assert_eq!(
        resolve_cross_rg_query_route(
            "/subscriptions/sub-1/resourceGroups/rg-app/providers/Microsoft.Web/sites/web1",
            "/subscriptions/sub-1/resourceGroups/rg-shared/providers/Microsoft.OperationalInsights/workspaces/law-central",
            &env,
            false,
        ),
        CrossRgQueryRoute::ResourceCentricFallback
    );
    assert_eq!(
        resolve_cross_rg_query_route(
            "/subscriptions/sub-1/resourceGroups/rg-app/providers/Microsoft.Web/sites/web1",
            "/subscriptions/sub-1/resourceGroups/rg-shared/providers/Microsoft.OperationalInsights/workspaces/law-central",
            &env,
            true,
        ),
        CrossRgQueryRoute::CrossRgWorkspacePermissionRequired
    );
}

#[test]
fn l4_isolation_session_hmac_and_redactor_protect_sensitive_data() {
    let bad_l4 = L4BreakGlassSessionPolicy {
        approved_by_role: String::from("approver"),
        session_ttl_secs: 600,
        allow_external_llm: false,
        allow_local_llm: true,
        allow_chat_history_persist: false,
        allow_cache: false,
        allow_export: false,
    };
    assert_eq!(
        validate_l4_breakglass_isolation(&bad_l4),
        Err("l4_isolation_boundary_violated")
    );

    let h1 = pseudonymize_with_session_key(b"session-key-1", "10.0.0.1");
    let h2 = pseudonymize_with_session_key(b"session-key-2", "10.0.0.1");
    assert_ne!(h1, h2);
    assert!(h1.starts_with("hmac:"));

    let red = redact_untrusted_log_payload("user alice@example.com failed with Bearer secret123 900101-1234567");
    assert!(red.redactions_applied >= 3);
    assert!(!red.sanitized.contains("alice@example.com"));
    assert!(!red.sanitized.contains("secret123"));
    assert!(!red.sanitized.contains("900101-1234567"));
    assert!(!red.unredactable_sensitive_detected);

    let key_red = redact_untrusted_log_payload("-----BEGIN RSA PRIVATE KEY-----\nabc\n-----END RSA PRIVATE KEY-----");
    assert!(key_red.unredactable_sensitive_detected);

    let lower_pem = redact_untrusted_log_payload("-----begin ec private key-----\nxyz");
    assert!(lower_pem.unredactable_sensitive_detected);

    let json_pii = redact_untrusted_log_payload(
        r#"{"email":"bob@corp.example","phone":"010-1234-5678","client_secret=abc"}"#,
    );
    assert!(json_pii.redactions_applied >= 3);
    assert!(!json_pii.sanitized.contains("bob@corp.example"));
    assert!(!json_pii.sanitized.contains("010-1234-5678"));
}

#[test]
fn redteam_hardened_envelope_arm_id_ssrf_kql_yaml_and_promql_logql_guards() {
    // Empty approved_subscriptions must fail closed
    let empty_env = AuthorizedScopeEnvelope::default();
    assert_eq!(
        empty_env.check_arm_scope("/subscriptions/sub-1/resourceGroups/rg-1/providers/Microsoft.Web/sites/a"),
        ScopeMembership::OutsideApprovedSubscription
    );

    // Unauthorized RG resource must be rejected by resolve_cross_rg_query_route
    let mut rg_env = AuthorizedScopeEnvelope::default();
    rg_env.approved_subscriptions.insert(String::from("sub-1"));
    rg_env.authorized_resource_groups.insert(String::from("rg-app"));
    assert_eq!(
        resolve_cross_rg_query_route(
            "/subscriptions/sub-1/resourceGroups/rg-other/providers/Microsoft.Web/sites/a",
            "/subscriptions/sub-1/resourceGroups/rg-app/providers/Microsoft.OperationalInsights/workspaces/law",
            &rg_env,
            false,
        ),
        CrossRgQueryRoute::ResourceOutsideAuthorizedRgBoundary
    );

    // Canonical ARM ID blocks percent-encoding and backslashes
    assert!(is_valid_canonical_arm_resource_id(
        "/subscriptions/sub-1/resourceGroups/rg-app/providers/Microsoft.Web/sites/web1"
    ));
    assert!(!is_valid_canonical_arm_resource_id(
        "/subscriptions/sub-1/resourceGroups/rg-app%2f..%2frg-sec/providers/Microsoft.Web/sites/web1"
    ));
    assert!(!is_valid_canonical_arm_resource_id(
        "/subscriptions/sub-1/resourceGroups/rg-app\\x/providers/Microsoft.Web/sites/web1"
    ));

    // SSRF blocks Azure WireServer, CGNAT, obfuscated decimal IP, and trailing dot localhost
    assert_eq!(
        rg_env.validate_endpoint_authority("https://168.63.129.16/query", TelemetryBackendKind::GrafanaLoki),
        Err("endpoint_rejected_private_or_metadata_host")
    );
    assert_eq!(
        rg_env.validate_endpoint_authority("https://100.64.0.1/query", TelemetryBackendKind::GrafanaLoki),
        Err("endpoint_rejected_private_or_metadata_host")
    );
    assert_eq!(
        rg_env.validate_endpoint_authority("https://2130706433/query", TelemetryBackendKind::GrafanaLoki),
        Err("endpoint_rejected_private_or_metadata_host")
    );

    // KQL blocks external_data, bag_unpack, parse_json, project-rename, and newline evaluate
    assert_eq!(
        validate_kql_query(
            "AppTraces\n| evaluate\npython() | take 5",
            PrivacyAccessLevel::L0AllowFull,
            TelemetryPlanTier::Analytics,
        ),
        Err("kql_forbidden_operator_or_command")
    );
    assert_eq!(
        validate_kql_query(
            "AppTraces | project-rename x=y | project x | take 5",
            PrivacyAccessLevel::L1PositiveProjection,
            TelemetryPlanTier::Analytics,
        ),
        Err("l1_project_away_blacklist_forbidden")
    );

    // Embedded YAML policy single source of truth loads non-empty rules
    let pol = load_embedded_telemetry_privacy_policy();
    assert_eq!(pol.policy_id, "fdai.telemetry-privacy-policy.v1");
    assert!(pol.denied_tables.contains("signinlogs"));
    assert!(pol.l1_approved_table_columns.contains_key("azureactivity"));

    // PromQL inclusive point count +1 & LogQL backtick / non-greedy wildcard
    assert_eq!(
        validate_promql_query("up{job=\"api\"}", 1440 * 60, 60, 86400 * 7),
        Err("promql_step_cardinality_explosion")
    );
    assert_eq!(
        validate_logql_query("{job=~`.*`}", true, 10),
        Err("logql_backtick_forbidden")
    );
}

#[test]
fn wave2_wave3_classic_ampls_dcr_diag_adhoc_traceql_and_promotion_kernels_work() {
    assert_eq!(
        map_workspace_table_to_classic_app_insights("AppExceptions"),
        Some("exceptions")
    );
    assert_eq!(
        classify_telemetry_network_posture("Disabled", Some("PrivateOnly"), false, true),
        TelemetryNetworkPosture::AmplsPrivateOnlyBlocked
    );
    assert_eq!(
        classify_telemetry_network_posture("Disabled", None, false, false),
        TelemetryNetworkPosture::PublicQueryDisabled
    );
    assert_eq!(
        classify_telemetry_delta_operation(
            "Microsoft.Insights/diagnosticSettings/write",
            "Microsoft.Insights/diagnosticSettings",
        ),
        TelemetryDeltaKind::DiagnosticSettingsChanged
    );

    let dcr = analyze_dcr_transform_kql(&json!({
        "dataFlows": [{
            "streams": ["Custom-AppAudit_CL"],
            "outputStream": "Custom-AppAudit_CL",
            "transformKql": "source | where Severity != 'Debug'"
        }]
    }));
    assert!(dcr.has_transform_kql);
    assert!(dcr.may_filter_logs);
    assert_eq!(dcr.custom_output_tables, vec![String::from("AppAudit_CL")]);

    let bindings = parse_arm_diagnostic_settings(
        "/subscriptions/sub-1/resourceGroups/rg-app/providers/Microsoft.KeyVault/vaults/kv1",
        &json!({
            "value": [{
                "name": "sec-diag",
                "properties": {
                    "workspaceId": "/subscriptions/sub-1/resourceGroups/rg-sec/providers/Microsoft.OperationalInsights/workspaces/law-sec",
                    "logAnalyticsDestinationType": "Dedicated",
                    "logs": [{"category": "AuditEvent", "enabled": true}]
                }
            }]
        }),
    );
    assert_eq!(bindings.len(), 1);
    assert!(bindings[0].dedicated_table_mode);

    let tables = parse_arm_workspace_tables(&json!({
        "value": [
            {"name": "AppTraces", "properties": {"plan": "Basic", "retentionInDays": 8, "totalRetentionInDays": 90}}
        ]
    }));
    assert_eq!(tables[0].plan_tier, TelemetryPlanTier::Basic);
    assert!(requires_archive_search_job(10 * 24 * 60, tables[0].retention_days, tables[0].plan_tier));

    assert_eq!(
        validate_traceql_query("{}", true, 20),
        Err("traceql_unbounded_trace_scan_forbidden")
    );
    assert!(validate_traceql_query("{ resource.service.name = \"checkout\" }", true, 20).is_ok());

    let schema = vec![
        String::from("TimeGenerated"),
        String::from("ResultCode"),
        String::from("ClientIP"),
    ];
    let l1_approved = vec![String::from("TimeGenerated"), String::from("ResultCode")];
    assert!(validate_guarded_adhoc_kql(
        "AppRequests | where TimeGenerated >= ago(30m) | project TimeGenerated, ResultCode | take 50",
        PrivacyAccessLevel::L1PositiveProjection,
        TelemetryPlanTier::Analytics,
        "AppRequests",
        &schema,
        &l1_approved,
    )
    .is_ok());
    assert_eq!(
        validate_guarded_adhoc_kql(
            "SigninLogs | where TimeGenerated >= ago(30m) | project TimeGenerated, ResultCode | take 50",
            PrivacyAccessLevel::L1PositiveProjection,
            TelemetryPlanTier::Analytics,
            "AppRequests",
            &schema,
            &l1_approved,
        ),
        Err("adhoc_kql_root_table_mismatch")
    );
    // Hardened L1/L2 bypasses: extend, union, PII predicate, 1m L2 bin
    assert_eq!(
        validate_guarded_adhoc_kql(
            "AppRequests | where TimeGenerated >= ago(30m) | extend ResultCode = ClientIP | project TimeGenerated, ResultCode | take 50",
            PrivacyAccessLevel::L1PositiveProjection,
            TelemetryPlanTier::Analytics,
            "AppRequests",
            &schema,
            &l1_approved,
        ),
        Err("adhoc_kql_privacy_bypass_operator_forbidden")
    );
    assert_eq!(
        validate_guarded_adhoc_kql(
            "AppRequests | where TimeGenerated >= ago(30m) | where ClientIP == '1.2.3.4' | project TimeGenerated, ResultCode | take 50",
            PrivacyAccessLevel::L1PositiveProjection,
            TelemetryPlanTier::Analytics,
            "AppRequests",
            &schema,
            &l1_approved,
        ),
        Err("adhoc_kql_pii_predicate_inference_forbidden")
    );
    assert_eq!(
        validate_guarded_adhoc_kql(
            "AppRequests | where TimeGenerated >= ago(30m) | summarize count() by bin(TimeGenerated, 1m), ResultCode | take 50",
            PrivacyAccessLevel::L2AggregateOnly,
            TelemetryPlanTier::Analytics,
            "AppRequests",
            &schema,
            &l1_approved,
        ),
        Err("l2_time_bin_too_fine")
    );
    assert!(is_valid_app_insights_app_id("11111111-2222-3333-4444-555555555555"));
    assert!(!is_valid_app_insights_app_id("../other-app?foo=bar"));

    let cand = TelemetryRecipeCandidateDraft {
        candidate_id: String::from("rc-1"),
        workspace_id: String::from("ws-1"),
        table_name: String::from("AppAudit_CL"),
        autonomy_mode: String::from("shadow"),
        requires_hil_approval: true,
        privacy_level: PrivacyAccessLevel::L1PositiveProjection,
        approved_columns: l1_approved,
        backtest_samples: 10,
    };
    assert!(validate_recipe_promotion_transition(&cand, "approver", "evt-promo-001").is_ok());
    assert_eq!(
        validate_recipe_promotion_transition(&cand, "reader", "evt-promo-001"),
        Err("promotion_requires_approver_or_owner_role")
    );
}
