// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;

fn sample_summary_json() -> &'static str {
    r#"{
      "schema": "fdai.log_cli_summary.v1",
      "generated_at_utc": "2026-12-15T04:00:00Z",
      "tool_version": "0.1.0",
      "privacy_boundary": "zero_pii_pseudonymized",
      "raw_file_persisted": false,
      "from_utc": "2026-12-10T00:00:00Z",
      "to_utc": "2026-12-14T23:59:59Z",
      "buffer_hours": 12,
      "files_scanned": 4,
      "total_rows_seen": 1250000,
      "in_window_rows": 420000,
      "prewarm_rows": 18000,
      "skipped_out_of_window_rows": 812000,
      "malformed_rows": 12,
      "elapsed_ms": 9420,
      "planes_detected": ["entra", "m365", "arm"],
      "signals_emitted": 17,
      "max_score_x100": 8900,
      "category_counts": {
        "aitm_session_hijack": 6,
        "suspicious_inbox_forwarding": 5,
        "impossible_travel": 4,
        "arm_role_assignment_escalation": 2
      },
      "daily_summary": {
        "2026-12-10": { "total_rows": 90000, "benign_noise_rows": 89990, "anomaly_candidate_rows": 2, "planes": {"entra": 90000}, "hints": {"impossible_travel": 2} },
        "2026-12-11": { "total_rows": 95000, "benign_noise_rows": 94995, "anomaly_candidate_rows": 1, "planes": {"entra": 95000}, "hints": {} },
        "2026-12-12": { "total_rows": 110000, "benign_noise_rows": 109900, "anomaly_candidate_rows": 14, "planes": {"entra": 70000, "m365": 35000, "arm": 5000}, "hints": {"aitm": 6, "inbox_rule": 5} }
      },
      "entra_metrics": { "signins_evaluated": 255000, "risky_signins": 10 },
      "m365_metrics": { "audit_events": 140000, "inbox_rules_created": 5 },
      "arm_metrics": { "activity_events": 25000, "role_assignments": 2 },
      "custom_summary": {
        "rows_evaluated": 5000,
        "error_rows": 42,
        "warning_rows": 180,
        "threat_matched_rows": 3,
        "threat_rule_hits": { "credential_stuffing": 3 }
      },
      "ap16_killchain_detected": true,
      "shared_ip_bridges": 2,
      "shared_actor_bridges": 1,
      "extended_148_findings_count": 4,
      "bitemporal_edges_count": 9,
      "top_pseudonymized_actors": [
        { "actor_hmac": "actor_a1b2c3d4e5f60718", "hit_count": 11, "planes": ["entra", "m365", "arm"] },
        { "actor_hmac": "actor_9988776655443322", "hit_count": 6, "planes": ["entra"] }
      ],
      "remediation_checklist": [
        "Revoke active Entra refresh tokens for actor_a1b2c3d4e5f60718",
        "Disable suspicious M365 inbox forwarding rules created on 2026-12-12",
        "Audit recent ARM role assignments"
      ]
    }"#
}

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn detects_and_renders_zero_pii_log_summary_in_ko_and_en() -> TestResult {
    let raw = sample_summary_json().as_bytes();
    assert!(is_log_cli_summary_json(raw));

    for locale in [WorkbookLocale::Ko, WorkbookLocale::En] {
        let opts = LogForensicsXlsxOptions {
            locale,
            ..LogForensicsXlsxOptions::default()
        };
        let (spec, bytes) = render_log_cli_summary_json_to_xlsx(raw, &opts)?;
        assert!(bytes.starts_with(b"PK\x03\x04"));
        assert_eq!(spec.summary.kpi_cards.len(), 5);
        assert_eq!(spec.summary.charts.len(), 2);
        assert!(matches!(
            spec.summary.kpi_cards[0].value,
            KpiValueSource::SheetSum { .. }
        ));
        assert!(matches!(
            spec.summary.kpi_cards[3].value,
            KpiValueSource::SheetSum { .. }
        ));
        assert!(matches!(
            spec.summary.kpi_cards[4].value,
            KpiValueSource::SheetCount { .. }
        ));
        assert!(spec
            .summary
            .highlights
            .iter()
            .any(|h| h.headline.contains("2026-12-12")));
        assert!(spec.sheets.iter().any(|s| s.id == "categories"));
        assert!(spec.sheets.iter().any(|s| s.id == "daily_anomalies"));
        assert!(spec.sheets.iter().any(|s| s.id == "plane_metrics"));
        assert!(spec.sheets.iter().any(|s| s.id == "top_actors"));
        assert!(spec.sheets.iter().any(|s| s.id == "remediation"));
        assert!(spec.sheets.iter().any(|s| s.id == "scan_overview"));
    }
    Ok(())
}

#[test]
fn blocks_raw_pii_unless_offline_local_ioc_detail_enabled() -> TestResult {
    let mut summary: LogCliSummaryInput = serde_json::from_str(sample_summary_json())?;
    let timeline = vec![LogForensicTimelineRow {
        timestamp_utc: String::from("2026-12-12T10:15:00Z"),
        plane: String::from("entra"),
        severity: String::from("Critical"),
        category: String::from("aitm_session_hijack"),
        score_x100: 8900,
        actor: String::from("alice@contoso.com"),
        ip_address: String::from("198.51.100.42"),
        country: String::from("KR"),
        app_or_workload: String::from("Office365"),
        target_resource: String::from("tenant-root"),
        source_location: String::from("signin.jsonl.gz:42"),
        detail: String::from("High-risk token replay"),
    }];

    let blocked = build_log_forensics_workbook_spec(
        &summary,
        &LogForensicsXlsxOptions {
            local_ioc_detail: false,
            timeline_rows: timeline.clone(),
            ..LogForensicsXlsxOptions::default()
        },
    );
    assert!(blocked.is_err());

    let allowed = build_log_forensics_workbook_spec(
        &summary,
        &LogForensicsXlsxOptions {
            local_ioc_detail: true,
            timeline_rows: timeline,
            ..LogForensicsXlsxOptions::default()
        },
    )?;
    let tl_sheet = allowed
        .sheets
        .iter()
        .find(|s| s.id == "forensic_timeline")
        .ok_or("forensic_timeline sheet missing")?;
    assert_eq!(tl_sheet.rows.len(), 1);
    assert_eq!(tl_sheet.columns.len(), 13);
    assert!(allowed.meta.scope.contains("오프라인"));
    assert!(allowed.meta.subtitle.contains("외부 공유"));

    // Also ensure raw IPv4 inside summary checklist is blocked in Zero-PII mode.
    summary
        .remediation_checklist
        .push(String::from("Block 203.0.113.77 immediately"));
    let blocked_summary =
        build_log_forensics_workbook_spec(&summary, &LogForensicsXlsxOptions::default());
    assert!(blocked_summary.is_err());
    Ok(())
}

#[test]
fn clean_zero_findings_summary_still_builds_valid_workbook() -> TestResult {
    let empty_summary = LogCliSummaryInput {
        schema: String::from(LOG_CLI_SUMMARY_SCHEMA_V1),
        generated_at_utc: String::from("2026-12-15T05:00:00Z"),
        tool_version: String::from("0.1.0"),
        privacy_boundary: String::from("zero_pii_pseudonymized"),
        files_scanned: 1,
        total_rows_seen: 1200,
        in_window_rows: 1200,
        ..LogCliSummaryInput::default()
    };
    let spec =
        build_log_forensics_workbook_spec(&empty_summary, &LogForensicsXlsxOptions::default())?;
    let rendered = render_xlsx_bytes(&spec)?;
    assert!(rendered.bytes.starts_with(b"PK\x03\x04"));
    assert_eq!(spec.sheets.len(), 2);
    assert_eq!(spec.sheets[0].id, "scan_overview");
    assert_eq!(spec.sheets[1].id, "glossary");
    Ok(())
}

#[test]
fn korean_workbook_localizes_remediation_and_classifies_critical_categories() -> TestResult {
    let mut summary = LogCliSummaryInput {
        schema: String::from(LOG_CLI_SUMMARY_SCHEMA_V1),
        generated_at_utc: String::from("2026-12-15T05:00:00Z"),
        tool_version: String::from("0.1.0"),
        privacy_boundary: String::from("zero_pii_local_cli_summary"),
        files_scanned: 1,
        total_rows_seen: 100,
        in_window_rows: 100,
        signals_emitted: 5,
        max_score_x100: 940,
        ..LogCliSummaryInput::default()
    };
    summary
        .category_counts
        .insert(String::from("entra_app_secret_persistence"), 2);
    summary
        .category_counts
        .insert(String::from("post_denial_breakout"), 1);
    summary
        .category_counts
        .insert(String::from("mfa_fatigue"), 2);
    summary.remediation_checklist.push(String::from(
        "Revoke Entra refresh tokens and require MFA re-registration for compromised accounts.",
    ));
    summary.remediation_checklist.push(String::from(
        "Block legacy ROPC authentication and enforce phishing-resistant MFA on AI application surfaces.",
    ));
    let opts = LogForensicsXlsxOptions {
        locale: WorkbookLocale::Ko,
        timeline_rows: vec![LogForensicTimelineRow {
            timestamp_utc: String::from("2026-12-07T05:00:00Z"),
            plane: String::from("m365_audit"),
            severity: String::from("critical"),
            category: String::from("entra_app_secret_persistence"),
            score_x100: 940,
            actor: String::from("actor_0011223344556677"),
            ip_address: String::from("ip_8899aabbccddeeff"),
            country: String::from("KR"),
            app_or_workload: String::from("Core Directory"),
            target_resource: String::from("App-1"),
            source_location: String::from("audit.jsonl:1"),
            detail: String::from("secret added"),
        }],
        ..LogForensicsXlsxOptions::default()
    };
    let spec = build_log_forensics_workbook_spec(&summary, &opts)?;
    let cat_sheet = spec
        .sheets
        .iter()
        .find(|s| s.id == "categories")
        .ok_or("missing categories sheet")?;
    for row in &cat_sheet.rows {
        if let CellValue::Text(name) = &row[0] {
            if name == "entra_app_secret_persistence" || name == "post_denial_breakout" {
                assert_eq!(row[3], CellValue::text("긴급"));
            } else if name == "mfa_fatigue" {
                assert_eq!(row[3], CellValue::text("주의"));
            }
        }
    }
    let rem_sheet = spec
        .sheets
        .iter()
        .find(|s| s.id == "remediation")
        .ok_or("missing remediation sheet")?;
    assert!(matches!(&rem_sheet.rows[0][2], CellValue::Text(s) if s.contains("리프레시 토큰")));
    assert!(matches!(&rem_sheet.rows[1][2], CellValue::Text(s) if s.contains("ROPC")));
    let tl_sheet = spec
        .sheets
        .iter()
        .find(|s| s.id == "forensic_timeline")
        .ok_or("missing forensic_timeline sheet")?;
    assert_eq!(tl_sheet.rows[0][2], CellValue::text("긴급"));
    assert!(matches!(&tl_sheet.rows[0][12], CellValue::Text(s) if s.contains("시크릿")));
    Ok(())
}

#[test]
fn workbook_includes_category_metric_and_glossary_explanations_in_ko_and_en() -> TestResult {
    let mut summary: LogCliSummaryInput = serde_json::from_str(sample_summary_json())?;
    summary
        .category_counts
        .insert(String::from("ropc_bypass"), 25);
    summary
        .category_counts
        .insert(String::from("entra_ca_policy_tampering"), 4);
    summary
        .entra_metrics
        .insert(String::from("nat_proxy_dampened_ips"), 12);
    summary
        .m365_metrics
        .insert(String::from("ephemeral_app_secret_chains"), 2);

    for locale in [WorkbookLocale::Ko, WorkbookLocale::En] {
        let opts = LogForensicsXlsxOptions {
            locale,
            ..LogForensicsXlsxOptions::default()
        };
        let spec = build_log_forensics_workbook_spec(&summary, &opts)?;
        let rendered = render_xlsx_bytes(&spec)?;
        assert!(rendered.bytes.starts_with(b"PK\x03\x04"));

        let cat_sheet = spec
            .sheets
            .iter()
            .find(|s| s.id == "categories")
            .ok_or("missing categories sheet")?;
        assert_eq!(cat_sheet.columns.len(), 6);
        for row in &cat_sheet.rows {
            assert!(matches!(&row[4], CellValue::Text(s) if !s.trim().is_empty()));
            assert!(matches!(&row[5], CellValue::Text(s) if s.len() > 20));
        }

        let metrics_sheet = spec
            .sheets
            .iter()
            .find(|s| s.id == "plane_metrics")
            .ok_or("missing plane_metrics sheet")?;
        assert_eq!(metrics_sheet.columns.len(), 5);
        for row in &metrics_sheet.rows {
            assert!(matches!(&row[4], CellValue::Text(s) if s.len() > 15));
        }

        let scan_sheet = spec
            .sheets
            .iter()
            .find(|s| s.id == "scan_overview")
            .ok_or("missing scan_overview sheet")?;
        assert_eq!(scan_sheet.columns.len(), 3);
        for row in &scan_sheet.rows {
            assert!(matches!(&row[2], CellValue::Text(s) if s.len() > 15));
        }

        let glossary = spec
            .sheets
            .iter()
            .find(|s| s.id == "glossary")
            .ok_or("missing glossary sheet")?;
        assert_eq!(glossary.columns.len(), 5);
        assert!(glossary.rows.len() >= 12);
        assert!(glossary
            .rows
            .iter()
            .any(|r| r[1] == CellValue::text("ropc_bypass")));
        assert!(glossary
            .rows
            .iter()
            .any(|r| r[1] == CellValue::text("max_score_x100")));
    }
    Ok(())
}

#[test]
fn workbook_renders_sp_secret_tracking_sheet_and_new_category_glossary_with_zero_pii()
-> Result<(), Box<dyn std::error::Error>> {
    let mut summary: LogCliSummaryInput = serde_json::from_str(sample_summary_json())?;
    summary.category_counts.insert(String::from("sp_multi_ip_replay"), 2);
    summary.category_counts.insert(String::from("sp_expired_secret_retry"), 3);
    summary.category_counts.insert(String::from("entra_oidc_fic_tampering"), 1);
    summary.category_counts.insert(String::from("entra_owner_to_cred_chain"), 1);
    summary.category_counts.insert(String::from("arm_aks_admin_cred"), 1);
    summary.category_counts.insert(String::from("extended_det_014"), 1);
    summary.sp_secret_tracking.push(LogSpSecretTrackingInput {
        sp_id: String::from("sp_a1b2c3d4"),
        sp_name: String::from("Billing Sync App"),
        credential_kind: String::from("secret"),
        key_id: String::from("kid_11223344"),
        secret_display_name: String::from("temp-sync-key"),
        added_by: String::from("actor_99887766"),
        added_at_utc: String::from("2026-12-09T01:00:00Z"),
        removed_at_utc: String::from("2026-12-09T01:30:00Z"),
        sign_in_success_count: 14,
        invalid_secret_7000215_count: 2,
        expired_secret_7000222_count: 1,
        invalid_cert_count: 0,
        distinct_ip_count: 4,
        multi_ip_replay_detected: true,
        key_reuse_detected: true,
        ephemeral_detected: true,
        owner_to_cred_detected: true,
        risk_tier: String::from("critical"),
    });

    let opts = LogForensicsXlsxOptions {
        locale: WorkbookLocale::Ko,
        ..LogForensicsXlsxOptions::default()
    };
    let spec = build_log_forensics_workbook_spec(&summary, &opts)?;
    let sp_sheet = spec
        .sheets
        .iter()
        .find(|s| s.id == "sp_secret_tracking")
        .ok_or("missing sp_secret_tracking sheet")?;
    assert_eq!(sp_sheet.name, "SP 시크릿 추적");
    assert_eq!(sp_sheet.rows.len(), 1);
    let cats_sheet = spec
        .sheets
        .iter()
        .find(|s| s.id == "categories")
        .ok_or("missing categories sheet")?;
    for row in &cats_sheet.rows {
        if let CellValue::Text(display) = &row[4] {
            assert_ne!(
                display,
                "보안 이상 탐지 유형",
                "new category must have dedicated explanation: {row:?}"
            );
        }
    }
    Ok(())
}
