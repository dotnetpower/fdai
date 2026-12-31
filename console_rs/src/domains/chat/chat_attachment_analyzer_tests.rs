// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use flate2::write::DeflateEncoder;
use flate2::Compression;
use std::io::Write;

fn build_test_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut cd = Vec::new();
    for &(name, data) in files {
        let local_off = out.len() as u32;
        let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
        enc.write_all(data).expect("deflate write");
        let comp = enc.finish().expect("deflate finish");
        let name_b = name.as_bytes();

        out.extend_from_slice(&0x0403_4b50_u32.to_le_bytes());
        out.extend_from_slice(&20_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&8_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u32.to_le_bytes());
        out.extend_from_slice(&(comp.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(name_b.len() as u16).to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(name_b);
        out.extend_from_slice(&comp);

        cd.extend_from_slice(&0x0201_4b50_u32.to_le_bytes());
        cd.extend_from_slice(&20_u16.to_le_bytes());
        cd.extend_from_slice(&20_u16.to_le_bytes());
        cd.extend_from_slice(&0_u16.to_le_bytes());
        cd.extend_from_slice(&8_u16.to_le_bytes());
        cd.extend_from_slice(&0_u16.to_le_bytes());
        cd.extend_from_slice(&0_u16.to_le_bytes());
        cd.extend_from_slice(&0_u32.to_le_bytes());
        cd.extend_from_slice(&(comp.len() as u32).to_le_bytes());
        cd.extend_from_slice(&(data.len() as u32).to_le_bytes());
        cd.extend_from_slice(&(name_b.len() as u16).to_le_bytes());
        cd.extend_from_slice(&0_u16.to_le_bytes());
        cd.extend_from_slice(&0_u16.to_le_bytes());
        cd.extend_from_slice(&0_u16.to_le_bytes());
        cd.extend_from_slice(&0_u16.to_le_bytes());
        cd.extend_from_slice(&0_u32.to_le_bytes());
        cd.extend_from_slice(&local_off.to_le_bytes());
        cd.extend_from_slice(name_b);
    }
    let cd_off = out.len() as u32;
    let cd_size = cd.len() as u32;
    out.extend_from_slice(&cd);
    out.extend_from_slice(&0x0605_4b50_u32.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_off.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out
}

#[test]
fn analyzes_xlsx_entra_signin_with_shared_strings_sparse_cells_and_excel_date_serials() {
    let sst = concat!(
        r#"<?xml version="1.0" encoding="UTF-8"?>"#,
        r#"<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">"#,
        "<si><t>createdDateTime</t></si>",
        "<si><t>userPrincipalName</t></si>",
        "<si><t>ipAddress</t></si>",
        "<si><t>status.errorCode</t></si>",
        "<si><t>riskState</t></si>",
        "<si><t>riskEventTypes_v2</t></si>",
        "<si><t>alice@example.invalid</t></si>",
        "<si><t>203.0.113.9</t></si>",
        "<si><t>atRisk</t></si>",
        "<si><t>[&quot;maliciousIPAddress&quot;, &quot;unlikelyTravel&quot;]</t></si>",
        "</sst>"
    );
    let sheet = concat!(
        r#"<?xml version="1.0" encoding="UTF-8"?>"#,
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>"#,
        r#"<row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c><c r="C1" t="s"><v>2</v></c><c r="D1" t="s"><v>3</v></c><c r="E1" t="s"><v>4</v></c><c r="F1" t="s"><v>5</v></c></row>"#,
        r#"<row r="2"><c r="A2"><v>46360.5</v></c><c r="B2" t="s"><v>6</v></c><c r="C2" t="s"><v>7</v></c><c r="D2"><v>0</v></c><c r="E2" t="s"><v>8</v></c><c r="F2" t="s"><v>9</v></c></row>"#,
        "</sheetData></worksheet>"
    );
    let xlsx = build_test_zip(&[
        ("xl/sharedStrings.xml", sst.as_bytes()),
        ("xl/worksheets/sheet1.xml", sheet.as_bytes()),
    ]);

    let analysis = analyze_ephemeral_attachment("signin-export.xlsx", &xlsx, 1_796_600_000_000)
        .expect("xlsx analysis");
    assert_eq!(analysis.format, "xlsx");
    assert_eq!(
        analysis.detected_kind,
        AttachmentDetectedKind::EntraSignInLog
    );
    let s = analysis.entra_summary.as_ref().expect("entra summary");
    assert_eq!(s.records_evaluated, 1);
    assert_eq!(s.high_risk_compromises, 1);

    let md = render_attachment_analysis_markdown(&analysis, "이상 로그인 확인해줘", false);
    assert!(md.contains("긴급(Critical)"));
    assert!(
        !md.contains("alice@example.invalid"),
        "raw PII must never leak into summary markdown"
    );
    assert!(
        !md.contains("203.0.113.9"),
        "raw IP must never leak into summary markdown"
    );
}

#[test]
fn xlsx_expansion_is_bounded_and_only_the_first_sheet_is_kept() {
    // A 1 KiB shared string referenced by 1,000 cells expands to about 1 MiB.
    let shared = vec!["x".repeat(1024)];
    let cell = r#"<c t="s"><v>0</v></c>"#;
    let sheet = format!("<row>{}</row>", cell.repeat(200)).repeat(5);
    let err = parse_worksheet_xml(&sheet, &shared, &[], 512 * 1024).expect_err("over the ceiling");
    assert!(err.contains("expanded cell ceiling"), "{err}");
    assert_eq!(
        parse_worksheet_xml(&sheet, &shared, &[], 4 * 1024 * 1024).map(|rows| rows.len()),
        Ok(5)
    );
    // Empty padding cells cost memory too.
    let sparse = r#"<row><c r="IV1"><v>1</v></c></row>"#.repeat(100);
    assert!(parse_worksheet_xml(&sparse, &[], &[], 64 * 1024).is_err());

    let zip = build_test_zip(&[
        ("xl/worksheets/sheet3.xml", b"three"),
        ("xl/worksheets/sheet2.xml", b"two"),
        ("xl/worksheets/sheet1.xml", b"one"),
        ("xl/worksheets/sheet4.xml", b"four"),
    ]);
    let entries = extract_zip_entries_bounded(&zip, &[]).expect("zip entries");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries.get(XLSX_FIRST_SHEET).map(Vec::as_slice), Some(&b"one"[..]));

    // This took minutes when every `&` searched the rest of the text.
    let ampersands = "&".repeat(2_000_000);
    assert_eq!(decode_xml_entities(&ampersands).len(), ampersands.len());
    assert_eq!(decode_xml_entities("a&amp;b&#x1F600;"), "a&b\u{1F600}");
}

#[test]
fn analyzes_csv_entra_and_general_table_and_enforces_one_time_ephemeral_token() {
    let csv = concat!(
        "\u{feff}createdDateTime,userPrincipalName,ipAddress,status.errorCode\n",
        "2026-12-03T01:00:00Z,u1@example.invalid,203.0.113.40,50126\n",
        "2026-12-03T01:00:01Z,u2@example.invalid,203.0.113.40,50126\n",
        "2026-12-03T01:00:02Z,u3@example.invalid,203.0.113.40,50126\n",
        "2026-12-03T01:00:03Z,u4@example.invalid,203.0.113.40,50053\n",
        "2026-12-03T01:00:04Z,u5@example.invalid,203.0.113.40,50126\n",
        "2026-12-03T01:00:05Z,noise@example.invalid,198.51.100.1,50155\n"
    );
    let analysis = analyze_ephemeral_attachment("logs.csv", csv.as_bytes(), 1_796_600_000_000)
        .expect("csv analysis");
    assert_eq!(
        analysis.detected_kind,
        AttachmentDetectedKind::EntraSignInLog
    );
    let s = analysis.entra_summary.as_ref().expect("summary");
    assert_eq!(s.spray_ips_detected, 1);
    assert_eq!(s.benign_noise_suppressed, 1);

    let token = store_ephemeral_analysis(analysis);
    assert!(take_ephemeral_analysis(&token).is_some());
    assert!(
        take_ephemeral_analysis(&token).is_none(),
        "one-time token must be consumed on first read"
    );

    let gen_csv = "service,latency_ms,status\napi-a,120,ok\napi-b,950,error\n";
    let gen = analyze_ephemeral_attachment("metrics.csv", gen_csv.as_bytes(), 1_796_600_000_000)
        .expect("general csv");
    assert_eq!(gen.detected_kind, AttachmentDetectedKind::GeneralTable);
    let gs = gen.general_summary.as_ref().expect("general summary");
    assert_eq!(gs.row_count, 2);
    assert_eq!(gs.error_row_count, 1);
}

#[test]
fn converts_excel_serial_date_accurately() {
    assert_eq!(
        excel_serial_to_iso8601_utc(25_569.0).as_deref(),
        Some("1970-01-01T00:00:00Z")
    );
    assert_eq!(
        excel_serial_to_iso8601_utc(46_360.5).as_deref(),
        Some("2026-12-04T12:00:00Z")
    );
}

#[test]
fn hardening_rejects_corrupt_zip_sanitizes_markdown_headers_and_parses_inline_str_and_tsv() {
    assert!(
        analyze_ephemeral_attachment("bad.xlsx", b"PK\x03\x04corrupt", 1_796_600_000_000).is_err()
    );
    assert!(analyze_ephemeral_attachment("empty.csv", b"", 1_796_600_000_000).is_err());

    let sheet = concat!(
        r#"<?xml version="1.0" encoding="UTF-8"?>"#,
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>"#,
        r#"<row r="1"><c r="A1" t="inlineStr"><is><t>svc|inject`col</t></is></c><c r="B1" t="inlineStr"><is><t>status</t></is></c></row>"#,
        r#"<row r="2"><c r="A2" t="inlineStr"><is><t>edge &amp; api</t></is></c><c r="B2" t="inlineStr"><is><t>critical error</t></is></c></row>"#,
        "</sheetData></worksheet>"
    );
    let xlsx = build_test_zip(&[("xl/worksheets/sheet1.xml", sheet.as_bytes())]);
    let res =
        analyze_ephemeral_attachment("ops.xlsx", &xlsx, 1_796_600_000_000).expect("inlineStr xlsx");
    let md = render_attachment_analysis_markdown(&res, "check table", true);
    assert!(
        !md.contains("svc|inject`col"),
        "markdown table injection chars must be stripped: {md}"
    );
    assert!(md.contains("svcinjectcol"));

    let tsv = "createdDateTime\tuserPrincipalName\tipAddress\tstatus.errorCode\n2026-12-03T01:00:00Z\tu@example.invalid\t203.0.113.1\t50155\n";
    let tsv_res =
        analyze_ephemeral_attachment("signin.tsv", tsv.as_bytes(), 1_796_600_000_000).expect("tsv");
    assert_eq!(tsv_res.format, "tsv");
    assert_eq!(
        tsv_res.detected_kind,
        AttachmentDetectedKind::EntraSignInLog
    );
    assert_eq!(
        tsv_res
            .entra_summary
            .as_ref()
            .expect("sum")
            .benign_noise_suppressed,
        1
    );
}

#[tokio::test]
async fn e2e_http_analyze_attachment_to_chat_stream_sse_consumes_token_once() -> Result<(), String>
{
    use axum::body::Body;
    use axum::http::Request as HttpRequest;
    use http_body_util::BodyExt;
    use std::path::PathBuf;
    use tower::ServiceExt;

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let mut state = crate::AppState::from_repo_root(root, "http://127.0.0.1:1".to_string());
    state.db = crate::db::DbHandle::from_dsn_opt(None, false);
    let app = super::super::router().with_state(state);

    let csv = concat!(
        "\u{feff}createdDateTime,userPrincipalName,ipAddress,status.errorCode,riskState,riskLevelDuringSignIn,riskEventTypes_v2\n",
        "2026-12-03T01:00:00Z,alice@example.invalid,203.0.113.10,0,atRisk,high,\"[\"\"maliciousIPAddress\"\"]\"\n",
        "2026-12-03T01:00:05Z,noise@example.invalid,198.51.100.1,50155,none,none,\"[]\"\n"
    );
    let req1 = HttpRequest::builder()
        .method("POST")
        .uri("/api/v1/chat/analyze-attachment")
        .header("content-type", "application/octet-stream")
        .header("x-fdai-filename", "entra-sample.csv")
        .body(Body::from(csv.as_bytes().to_vec()))
        .map_err(|e| e.to_string())?;
    let resp1 = match app.clone().oneshot(req1).await {
        Ok(r) => r,
        Err(never) => match never {},
    };
    assert_eq!(resp1.status(), StatusCode::OK);
    let body1 = resp1
        .into_body()
        .collect()
        .await
        .map_err(|e| e.to_string())?
        .to_bytes();
    let j1: Value = serde_json::from_slice(&body1).map_err(|e| e.to_string())?;
    assert_eq!(j1["ok"], true);
    assert_eq!(j1["ephemeral_memory_only"], true);
    assert_eq!(j1["raw_file_persisted"], false);
    assert_eq!(j1["detected_kind"], "entra_signin_log");
    let token = j1["analysis_token"]
        .as_str()
        .ok_or("missing token")?
        .to_string();

    let stream_body = json!({
        "message": "첨부한 로그인 로그에서 위험한 계정이 있는지 분석해줘",
        "session_id": "sess-att-e2e",
        "attachments": ["entra-sample.csv"],
        "attachment_analysis_token": token
    });
    let req2 = HttpRequest::builder()
        .method("POST")
        .uri("/api/v1/chat/stream")
        .header("content-type", "application/json")
        .body(Body::from(stream_body.to_string()))
        .map_err(|e| e.to_string())?;
    let resp2 = match app.oneshot(req2).await {
        Ok(r) => r,
        Err(never) => match never {},
    };
    assert_eq!(resp2.status(), StatusCode::OK);
    let body2 = resp2
        .into_body()
        .collect()
        .await
        .map_err(|e| e.to_string())?
        .to_bytes();
    let sse = String::from_utf8_lossy(&body2);
    assert!(
        sse.contains("ephemeral_memory_verified"),
        "missing verification metadata: {sse}"
    );
    assert!(
        sse.contains("raw_file_persisted\":false"),
        "missing zero-persistence proof: {sse}"
    );
    assert!(
        sse.contains("긴급(Critical)"),
        "missing Korean critical verdict: {sse}"
    );
    assert!(
        !sse.contains("alice@example.invalid"),
        "raw UPN must NOT leak into SSE body"
    );
    assert!(
        take_ephemeral_analysis(&sealed_for(&Default::default(), &token)).is_none(),
        "token must be single-use and evicted"
    );
    Ok(())
}

#[tokio::test]
async fn e2e_http_m365_unified_audit_csv_routes_to_ual_detector_with_zero_pii_leak(
) -> Result<(), String> {
    use axum::body::Body;
    use axum::http::Request as HttpRequest;
    use http_body_util::BodyExt;
    use std::path::PathBuf;
    use tower::ServiceExt;

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let mut state = crate::AppState::from_repo_root(root, "http://127.0.0.1:1".to_string());
    state.db = crate::db::DbHandle::from_dsn_opt(None, false);
    let app = super::super::router().with_state(state);

    let csv = concat!(
        "\u{feff}시각(KST),시각(UTC),계정,작업,서비스,레코드유형,결과,IP,UserAgent,AppId,대상,auditData,RecordId\n",
        "2026-12-03 10:00:00,2026-12-03 01:00:00,secadmin@example.invalid,Update application – Certificates and secrets management,AzureActiveDirectory,AzureActiveDirectory,Success,203.0.113.77,,,,\"{}\",id1\n",
        "2026-12-03 10:01:00,2026-12-03 01:01:00,secadmin@example.invalid,DLPRuleMatch,SecurityComplianceCenter,ComplianceDLPSharePoint,,203.0.113.77,,,,\"{}\",id2\n"
    );
    let req1 = HttpRequest::builder()
        .method("POST")
        .uri("/api/v1/chat/analyze-attachment")
        .header("content-type", "application/octet-stream")
        .header("x-fdai-filename", "audit_records.csv")
        .body(Body::from(csv.as_bytes().to_vec()))
        .map_err(|e| e.to_string())?;
    let resp1 = match app.clone().oneshot(req1).await {
        Ok(r) => r,
        Err(never) => match never {},
    };
    assert_eq!(resp1.status(), StatusCode::OK);
    let body1 = resp1
        .into_body()
        .collect()
        .await
        .map_err(|e| e.to_string())?
        .to_bytes();
    let j1: Value = serde_json::from_slice(&body1).map_err(|e| e.to_string())?;
    assert_eq!(j1["detected_kind"], "m365_unified_audit_log");
    assert_eq!(j1["raw_file_persisted"], false);
    let token = j1["analysis_token"]
        .as_str()
        .ok_or("missing token")?
        .to_string();

    let stream_body = json!({
        "message": "첨부한 감사 로그 분석해줘",
        "session_id": "sess-ual-e2e",
        "attachments": ["audit_records.csv"],
        "attachment_analysis_token": token
    });
    let req2 = HttpRequest::builder()
        .method("POST")
        .uri("/api/v1/chat/stream")
        .header("content-type", "application/json")
        .body(Body::from(stream_body.to_string()))
        .map_err(|e| e.to_string())?;
    let resp2 = match app.oneshot(req2).await {
        Ok(r) => r,
        Err(never) => match never {},
    };
    assert_eq!(resp2.status(), StatusCode::OK);
    let body2 = resp2
        .into_body()
        .collect()
        .await
        .map_err(|e| e.to_string())?
        .to_bytes();
    let sse = String::from_utf8_lossy(&body2);
    assert!(
        sse.contains("m365_unified_audit_log"),
        "missing UAL kind in SSE: {sse}"
    );
    assert!(
        sse.contains("Microsoft 365 통합 감사 로그"),
        "missing Korean UAL header: {sse}"
    );
    assert!(
        !sse.contains("secadmin@example.invalid"),
        "raw actor UPN must never leak into SSE"
    );
    assert!(
        !sse.contains("203.0.113.77"),
        "raw IP must never leak into SSE"
    );
    Ok(())
}

#[tokio::test]
async fn http_analyze_and_stream_ingests_fdai_cli_zero_pii_summary_and_rejects_raw_pii() -> Result<(), String> {
    use axum::body::Body;
    use axum::http::Request as HttpRequest;
    use http_body_util::BodyExt;
    use std::path::PathBuf;
    use tower::ServiceExt;

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let mut state = crate::AppState::from_repo_root(root, "http://127.0.0.1:1".to_string());
    state.db = crate::db::DbHandle::from_dsn_opt(None, false);
    let app = super::super::router().with_state(state);

    let valid_summary = json!({
        "schema": "fdai.log_cli_summary.v1",
        "generated_at_utc": "2026-12-03T06:00:00Z",
        "tool_version": "0.1.0",
        "privacy_boundary": "zero_pii_local_cli_summary",
        "raw_file_persisted": false,
        "from_utc": "2026-12-03T00:00:00Z",
        "to_utc": "2026-12-03T06:00:00Z",
        "buffer_hours": 12,
        "files_scanned": 3,
        "total_rows_seen": 5000000,
        "in_window_rows": 1200000,
        "prewarm_rows": 80000,
        "skipped_out_of_window_rows": 3720000,
        "elapsed_ms": 4200,
        "planes_detected": ["entra_signin", "m365_audit", "arm_activity"],
        "signals_emitted": 14,
        "max_score_x100": 960,
        "category_counts": { "impossible_travel": 2, "entra_app_secret_persistence": 1 },
        "ap16_killchain_detected": true,
        "shared_ip_bridges": 1,
        "shared_actor_bridges": 1,
        "extended_148_findings_count": 3,
        "bitemporal_edges_count": 4,
        "top_pseudonymized_actors": [
            { "actor_hmac": "actor_a1b2c3d4e5f60708", "hit_count": 5, "planes": ["entra_signin", "m365_audit"] }
        ],
        "malformed_rows": 3,
        "custom_summary": {
            "rows_evaluated": 1200,
            "error_rows": 45,
            "warning_rows": 12,
            "threat_matched_rows": 2,
            "threat_rule_hits": { "SIG-SQLI-001": 2 }
        },
        "remediation_checklist": [
            "Revoke Entra refresh tokens and require MFA re-registration for compromised accounts."
        ]
    });

    let req1 = HttpRequest::builder()
        .method("POST")
        .uri("/api/v1/chat/analyze-attachment")
        .header("content-type", "application/octet-stream")
        .header("x-fdai-filename", "fdai-summary.json")
        .body(Body::from(valid_summary.to_string().into_bytes()))
        .map_err(|e| e.to_string())?;
    let resp1 = match app.clone().oneshot(req1).await {
        Ok(r) => r,
        Err(never) => match never {},
    };
    assert_eq!(resp1.status(), StatusCode::OK);
    let body1 = resp1
        .into_body()
        .collect()
        .await
        .map_err(|e| e.to_string())?
        .to_bytes();
    let j1: Value = serde_json::from_slice(&body1).map_err(|e| e.to_string())?;
    assert_eq!(j1["detected_kind"], "fdai_cli_log_summary");
    let token = j1["analysis_token"].as_str().ok_or("missing token")?.to_string();

    let stream_body = json!({
        "message": "로컬 CLI 대용량 로그 요약 결과 정리해줘",
        "session_id": "sess-cli-sum-e2e",
        "attachments": ["fdai-summary.json"],
        "attachment_analysis_token": token
    });
    let req2 = HttpRequest::builder()
        .method("POST")
        .uri("/api/v1/chat/stream")
        .header("content-type", "application/json")
        .body(Body::from(stream_body.to_string()))
        .map_err(|e| e.to_string())?;
    let resp2 = match app.clone().oneshot(req2).await {
        Ok(r) => r,
        Err(never) => match never {},
    };
    assert_eq!(resp2.status(), StatusCode::OK);
    let body2 = resp2
        .into_body()
        .collect()
        .await
        .map_err(|e| e.to_string())?
        .to_bytes();
    let sse = String::from_utf8_lossy(&body2);
    assert!(sse.contains("fdai_cli_log_summary"), "missing kind: {sse}");
    assert!(sse.contains("로컬 CLI 대용량 스트리밍 로그 요약 브리핑"), "missing ko title: {sse}");
    assert!(sse.contains("actor_a1b2c3d4e5f60708"), "missing hmac actor: {sse}");

    let leaked_pii = json!({
        "schema": "fdai.log_cli_summary.v1",
        "privacy_boundary": "zero_pii_local_cli_summary",
        "raw_file_persisted": false,
        "remediation_checklist": ["Reset password for victim@contoso.invalid immediately"]
    });
    let req_bad = HttpRequest::builder()
        .method("POST")
        .uri("/api/v1/chat/analyze-attachment")
        .header("content-type", "application/octet-stream")
        .header("x-fdai-filename", "bad-summary.json")
        .body(Body::from(leaked_pii.to_string().into_bytes()))
        .map_err(|e| e.to_string())?;
    let resp_bad = match app.clone().oneshot(req_bad).await {
        Ok(r) => r,
        Err(never) => match never {},
    };
    assert_eq!(resp_bad.status(), StatusCode::BAD_REQUEST);

    let leaked_v6 = json!({
        "schema": "fdai.log_cli_summary.v1",
        "privacy_boundary": "zero_pii_local_cli_summary",
        "raw_file_persisted": false,
        "remediation_checklist": ["Block attacker source 2001:db8::dead:beef immediately"]
    });
    let req_v6 = HttpRequest::builder()
        .method("POST")
        .uri("/api/v1/chat/analyze-attachment")
        .header("content-type", "application/octet-stream")
        .header("x-fdai-filename", "bad-v6.json")
        .body(Body::from(leaked_v6.to_string().into_bytes()))
        .map_err(|e| e.to_string())?;
    let resp_v6 = match app.oneshot(req_v6).await {
        Ok(r) => r,
        Err(never) => match never {},
    };
    assert_eq!(resp_v6.status(), StatusCode::BAD_REQUEST);
    Ok(())
}

#[test]
fn download_tokens_do_not_reveal_each_other() {
    let (_, a) = allocate_ephemeral_token().expect("token");
    let (_, b) = allocate_ephemeral_token().expect("token");
    assert_ne!(a, b);
    for token in [&a, &b] {
        let nonce = token.strip_prefix("att-").expect("prefix");
        assert_eq!(nonce.len(), 32);
        assert!(nonce.bytes().all(|c| c.is_ascii_hexdigit()));
    }
    // The first half differs too, so it isn't a clock value.
    assert_ne!(a[4..20], b[4..20]);
}

#[test]
fn oversized_cli_summary_is_refused() {
    let body = json!({
        "schema": "fdai.log_cli_summary.v1",
        "pad": "x".repeat(MAX_CLI_SUMMARY_BYTES)
    })
    .to_string();
    let err = analyze_ephemeral_attachment("summary.json", body.as_bytes(), 0).unwrap_err();
    assert!(err.contains("4 MiB"), "{err}");
}

#[test]
fn a_date_in_a_workbook_is_a_date_and_not_a_number() {
    let styles = cell_styles(concat!(
        "<styleSheet><numFmts count=\"4\"><numFmt numFmtId=\"164\" formatCode=\"yyyy\\-mm\\-dd\\ hh:mm\"/><numFmt numFmtId=\"165\" formatCode=\"[h]:mm:ss\"/>",
        "<numFmt numFmtId=\"166\" formatCode=\"[Red]#,##0&quot; days&quot;\"/><numFmt numFmtId=\"167\" formatCode=\"0.00E+00\"/></numFmts>",
        "<cellStyleXfs><xf numFmtId=\"14\"/></cellStyleXfs><cellXfs><xf numFmtId=\"0\" fontId=\"1\"/><xf numFmtId=\"14\"><alignment/></xf><xf numFmtId=\"164\"/>",
        "<xf numFmtId=\"165\"/><xf numFmtId=\"166\"/><xf numFmtId=\"167\"/></cellXfs></styleSheet>"
    ));
    let sheet = "<row r=\"1\"><c r=\"A1\" s=\"0\"><v>46385</v></c><c r=\"B1\" s=\"1\"><v>46385</v></c><c r=\"C1\" s=\"2\"><v>46385.4375</v></c><c r=\"D1\" s=\"3\"><v>1.0625</v></c>\
        <c r=\"E1\" s=\"4\"><v>46385</v></c><c r=\"F1\" s=\"5\"><v>0.5</v></c><c r=\"G1\" s=\"1\" t=\"str\"><v>46385</v></c><c r=\"H1\"><v>46385</v></c></row>";
    let rows = parse_worksheet_xml(sheet, &[], &styles, 64 * 1024).expect("rows");
    assert_eq!(rows[0], ["46385", "2026-12-29", "2026-12-29 10:30:00", "25:30:00", "46385", "0.5", "46385", "46385"]);
    assert!(parse_iso8601_utc_ms("2026-12-29 10:30:00").is_some() && parse_iso8601_utc_ms("2026-12-29 00:00:00").is_some());
}

#[tokio::test]
async fn an_uploaded_result_is_read_only_by_the_person_who_uploaded_it() {
    use crate::access_gate::PrivateDataViewer;
    let analysis = analyze_attachment("costs.csv", b"team,cost\nweb,10\n", 0, false).expect("a table");
    let (now_s, token) = allocate_ephemeral_token().expect("system randomness");
    let [mine, other] = ["person-a", "person-b"].map(|who| PrivateDataViewer::signed_in(who, true));
    store_ephemeral_analysis_with_token(now_s, &sealed_for(&mine, &token), analysis);

    let db = crate::db::DbHandle::from_dsn_opt(None, false);
    assert!(take_attachment_analysis(&db, &other, &token).await.is_none(), "another person has the token");
    assert!(take_attachment_analysis(&db, &PrivateDataViewer::default(), &token).await.is_none());
    assert!(take_attachment_analysis(&db, &mine, &token).await.is_some());
}
