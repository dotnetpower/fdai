//! Data-driven Excel sheets for the Full Inspection Checklist, GeoIP / Non-Signature Anomalies,
//! Choke Point Containment Priorities, and SHA-256 Evidence Custody / Recovery Warnings.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_contracts::xlsx_workbook::{
    CellValue, ColumnKind, ColumnTotal, DetailSheetSpec, SheetCategory, WorkbookLocale,
};

use crate::model::{OnPremAnalysisReport, Severity};
use crate::time_util::unix_ms_to_iso_utc;
use crate::xlsx_report::{col, Masker};

/// Sanitize any text destined for an Excel cell: strip forbidden XML 1.0 control chars and
/// clamp strictly under Excel's 32,767-character cell ceiling.
#[must_use]
pub fn sanitize_excel_text(raw: &str, max_chars: usize) -> String {
    let cap = max_chars.min(30_000);
    let mut out = String::with_capacity(raw.len().min(cap));
    let mut count = 0usize;
    for ch in raw.chars() {
        if count >= cap {
            break;
        }
        let ok = ch == '\t' || ch == '\n' || ch == '\r' || (ch as u32) >= 0x20;
        if ok {
            out.push(ch);
            count += 1;
        }
    }
    out
}

/// Core Mandatory Sheet: Full Audit Inspection Checklist showing EVERY security rule & engine
/// evaluated (FDAI 241 signatures + On-Premises DFIR rules + FDAI Behavioral Engines) with exact
/// status (`탐지됨` / `이상 없음` / `해당 로그 미입력`).
pub(crate) fn build_inspection_checklist_sheet(
    report: &OnPremAnalysisReport,
    loc: WorkbookLocale,
) -> DetailSheetSpec {
    let detected_cnt = report
        .inspection_checklist
        .iter()
        .filter(|r| r.status == "detected")
        .count();
    let clean_cnt = report
        .inspection_checklist
        .iter()
        .filter(|r| r.status == "clean")
        .count();
    let not_prov_cnt = report
        .inspection_checklist
        .iter()
        .filter(|r| r.status == "log_not_provided")
        .count();

    let rows: Vec<Vec<CellValue>> = report
        .inspection_checklist
        .iter()
        .map(|item| {
            let status_label = match item.status.as_str() {
                "detected" => loc.pick("DETECTED", "탐지됨 (위협 확인)"),
                "clean" => loc.pick("CLEAN (Passed)", "이상 없음 (검사 통과)"),
                _ => loc.pick("N/A (Log Not Provided)", "해당 로그 미입력"),
            };
            let title = match loc {
                WorkbookLocale::Ko => &item.title_ko,
                WorkbookLocale::En => &item.title_en,
            };
            let exp = match loc {
                WorkbookLocale::Ko => &item.explanation_ko,
                WorkbookLocale::En => &item.explanation_en,
            };
            vec![
                CellValue::text(sanitize_excel_text(&item.check_id, 80)),
                CellValue::text(status_label),
                CellValue::Integer(item.hit_count as i64),
                CellValue::text(item.severity.to_ascii_uppercase()),
                CellValue::text(sanitize_excel_text(&item.source, 64)),
                CellValue::text(sanitize_excel_text(&item.domain, 40)),
                CellValue::text(sanitize_excel_text(title, 180)),
                CellValue::text(sanitize_excel_text(&item.mitre_or_ref, 64)),
                CellValue::text(sanitize_excel_text(exp, 400)),
            ]
        })
        .collect();

    DetailSheetSpec {
        id: String::from("inspection_checklist"),
        name: loc
            .pick("Audit_Checklist", "검사_체크리스트")
            .to_string(),
        title: loc
            .pick(
                "Complete Security Inspection Checklist (All Rules & Engines Evaluated)",
                "수행한 전체 보안 검사 체크리스트 (FDAI 공용 241규칙 + 온프레미스 + 비시그니처 엔진)",
            )
            .to_string(),
        description: format!(
            "{} | {}: {} / {}: {} / {}: {}",
            loc.pick(
                "Transparent audit ledger of every security rule and anomaly engine executed",
                "본 분석에서 실행된 모든 보안·해킹 탐지 규칙과 이상행위 엔진의 검사 결과 전수 목록입니다",
            ),
            loc.pick("Detected", "탐지됨"),
            detected_cnt,
            loc.pick("Clean", "이상 없음"),
            clean_cnt,
            loc.pick("Log N/A", "로그 미입력"),
            not_prov_cnt
        ),
        category: SheetCategory::Governance,
        columns: vec![
            col(loc.pick("Check / Rule ID", "검사 규칙 ID"), ColumnKind::Text, 22.0, 30.0, false, ColumnTotal::Count),
            col(loc.pick("Inspection Result", "검사 결과"), ColumnKind::StatusBadge, 18.0, 24.0, false, ColumnTotal::None),
            col(loc.pick("Hits", "탐지 건수"), ColumnKind::Integer, 10.0, 14.0, false, ColumnTotal::Sum),
            col(loc.pick("Severity", "심각도"), ColumnKind::StatusBadge, 12.0, 16.0, false, ColumnTotal::None),
            col(loc.pick("Engine / Standard", "탐지 엔진 / 출처"), ColumnKind::Text, 22.0, 30.0, false, ColumnTotal::None),
            col(loc.pick("Target Domain", "대상 도메인"), ColumnKind::Text, 16.0, 22.0, false, ColumnTotal::None),
            col(loc.pick("Check Name", "검사 항목명"), ColumnKind::Text, 30.0, 48.0, true, ColumnTotal::None),
            col(loc.pick("MITRE / CVE", "MITRE / 표준"), ColumnKind::Text, 18.0, 26.0, false, ColumnTotal::None),
            col(loc.pick("What Was Checked", "검사 내용 및 기준"), ColumnKind::Text, 40.0, 62.0, true, ColumnTotal::None),
        ],
        rows,
        freeze_header: true,
        show_totals_row: true,
    }
}

/// Conditional Sheet: Top Choke Point Containment Priorities (only included when non-empty).
pub(crate) fn build_choke_points_sheet(
    report: &OnPremAnalysisReport,
    masker: &Masker,
    loc: WorkbookLocale,
) -> DetailSheetSpec {
    let rows: Vec<Vec<CellValue>> = report
        .choke_points
        .iter()
        .map(|cp| {
            let masked_entity = match cp.entity_type.as_str() {
                "Account" => masker.mask_account(&cp.entity),
                "Source IP" => masker.mask_ip(&cp.entity),
                _ => masker.mask_host(&cp.entity),
            };
            let action = match loc {
                WorkbookLocale::Ko => &cp.priority_action_ko,
                WorkbookLocale::En => &cp.priority_action_en,
            };
            vec![
                CellValue::Integer(cp.rank as i64),
                CellValue::text(&cp.entity_type),
                CellValue::text(sanitize_excel_text(&masked_entity, 120)),
                CellValue::Integer(cp.impact_score as i64),
                CellValue::Integer(cp.critical_findings as i64),
                CellValue::Integer(cp.total_findings as i64),
                CellValue::Integer(cp.linked_stages as i64),
                CellValue::text(sanitize_excel_text(action, 400)),
            ]
        })
        .collect();

    DetailSheetSpec {
        id: String::from("choke_points"),
        name: loc
            .pick("Choke_Points", "긴급차단_병목")
            .to_string(),
        title: loc
            .pick(
                "Priority Containment Choke Points (Highest Impact Isolation Targets)",
                "즉시 격리·차단 우선순위 병목 (Choke Point Top-N)",
            )
            .to_string(),
        description: loc
            .pick(
                "Accounts, hosts, and IPs whose immediate isolation breaks the largest number of attack chains.",
                "먼저 차단·격리했을 때 침해 확산을 가장 크게 끊을 수 있는 핵심 계정·서버·IP 우선순위입니다.",
            )
            .to_string(),
        category: SheetCategory::Security,
        columns: vec![
            col(loc.pick("Rank", "순위"), ColumnKind::Integer, 8.0, 10.0, false, ColumnTotal::None),
            col(loc.pick("Entity Type", "유형"), ColumnKind::StatusBadge, 14.0, 18.0, false, ColumnTotal::None),
            col(loc.pick("Target Entity", "차단 대상"), ColumnKind::Text, 24.0, 36.0, false, ColumnTotal::None),
            col(loc.pick("Impact Score", "차단 효과 점수"), ColumnKind::Integer, 14.0, 18.0, false, ColumnTotal::None),
            col(loc.pick("Critical Hits", "치명적 건수"), ColumnKind::Integer, 12.0, 16.0, false, ColumnTotal::None),
            col(loc.pick("Total Hits", "총 연계 건수"), ColumnKind::Integer, 12.0, 16.0, false, ColumnTotal::None),
            col(loc.pick("Kill-Chain Stages", "연계 킬체인 단계"), ColumnKind::Integer, 14.0, 18.0, false, ColumnTotal::None),
            col(loc.pick("Immediate Action", "즉시 조치 권장 사항"), ColumnKind::Text, 44.0, 64.0, true, ColumnTotal::None),
        ],
        rows,
        freeze_header: true,
        show_totals_row: false,
    }
}

/// Conditional Sheet: GeoIP Impossible Travel + FDAI Non-Signature Behavioral Anomalies.
pub(crate) fn build_geo_and_behavioral_sheet(
    report: &OnPremAnalysisReport,
    masker: &Masker,
    loc: WorkbookLocale,
) -> DetailSheetSpec {
    let mut rows: Vec<Vec<CellValue>> = Vec::new();

    for g in &report.geo_anomalies {
        let sev = g.severity.unwrap_or(Severity::High).label(loc);
        let detail = match loc {
            WorkbookLocale::Ko => &g.detail_ko,
            WorkbookLocale::En => &g.detail_en,
        };
        rows.push(vec![
            CellValue::text("GeoIP / Travel"),
            CellValue::text(sev),
            CellValue::text("FDAI offline_geoip"),
            CellValue::text(sanitize_excel_text(&masker.mask_account(&g.actor), 100)),
            CellValue::text(sanitize_excel_text(&masker.mask_ip(&g.ip), 100)),
            CellValue::text(format!("{} ({:.0}km / {:.1}m)", g.country_code, g.distance_km, g.delta_minutes)),
            CellValue::text(sanitize_excel_text(detail, 500)),
        ]);
    }

    for b in &report.behavioral_anomalies {
        let sev = b.severity.unwrap_or(Severity::Medium).label(loc);
        let detail = match loc {
            WorkbookLocale::Ko => &b.detail_ko,
            WorkbookLocale::En => &b.detail_en,
        };
        rows.push(vec![
            CellValue::text(&b.kind),
            CellValue::text(sev),
            CellValue::text(&b.engine_source),
            CellValue::text(sanitize_excel_text(&masker.mask_account(&b.actor_or_host), 100)),
            CellValue::text(sanitize_excel_text(&masker.mask_ip(&b.target), 100)),
            CellValue::text(format!("risk={}", b.risk_score)),
            CellValue::text(sanitize_excel_text(detail, 500)),
        ]);
    }

    DetailSheetSpec {
        id: String::from("geo_behavioral"),
        name: loc
            .pick("GeoIP_Anomalies", "GeoIP_비시그니처이상")
            .to_string(),
        title: loc
            .pick(
                "Offline GeoIP, Impossible Travel & Non-Signature Behavioral Anomalies",
                "오프라인 GeoIP · 불가능한 이동 · 비시그니처(0-Day/LotL) 이상 행위",
            )
            .to_string(),
        description: loc
            .pick(
                "Anomalies detected by FDAI offline GeoIP, First-Seen 5-Tuple, Log Silence, Multi-Layer Weak Signals, Off-Hours Guard, and C2 Beaconing.",
                "시그니처에 의존하지 않는 지리 이동, 최초 관측 5-Tuple, 로그 침묵 중단, 다계층 약한 신호, 심야 고위험, C2 저지터 비커닝 탐지 결과입니다.",
            )
            .to_string(),
        category: SheetCategory::Security,
        columns: vec![
            col(loc.pick("Anomaly Type", "이상 유형"), ColumnKind::StatusBadge, 18.0, 24.0, false, ColumnTotal::None),
            col(loc.pick("Severity", "심각도"), ColumnKind::StatusBadge, 14.0, 18.0, false, ColumnTotal::None),
            col(loc.pick("Engine", "분석 엔진"), ColumnKind::Text, 22.0, 28.0, false, ColumnTotal::None),
            col(loc.pick("Actor / Host", "주체 (계정/서버)"), ColumnKind::Text, 20.0, 30.0, false, ColumnTotal::None),
            col(loc.pick("Target / IP", "대상 / IP"), ColumnKind::Text, 20.0, 30.0, false, ColumnTotal::None),
            col(loc.pick("Key Metric", "핵심 지표"), ColumnKind::Text, 18.0, 26.0, false, ColumnTotal::None),
            col(loc.pick("Forensic Detail", "포렌식 상세 설명"), ColumnKind::Text, 44.0, 68.0, true, ColumnTotal::None),
        ],
        rows,
        freeze_header: true,
        show_totals_row: false,
    }
}

/// Core Mandatory Sheet: Evidence Custody (SHA-256), Header Coverage, and Fault-Tolerant Recovery Log.
pub(crate) fn build_evidence_custody_sheet(
    report: &OnPremAnalysisReport,
    loc: WorkbookLocale,
) -> DetailSheetSpec {
    let rows: Vec<Vec<CellValue>> = report
        .file_coverage
        .iter()
        .map(|f| {
            let span = match (f.min_ts_ms, f.max_ts_ms) {
                (Some(a), Some(b)) => format!("{} .. {}", unix_ms_to_iso_utc(a), unix_ms_to_iso_utc(b)),
                _ => String::from("-"),
            };
            let status_disp = match f.status.as_str() {
                "ok" => loc.pick("OK", "정상 완료"),
                "partial" => loc.pick("PARTIAL (Recovered)", "부분 복구"),
                _ => loc.pick("SKIPPED (Safe)", "안전 스킵"),
            };
            let sha_short = if f.sha256_hex.len() >= 16 {
                f.sha256_hex.clone()
            } else {
                String::from("-")
            };
            vec![
                CellValue::text(sanitize_excel_text(&f.path, 300)),
                CellValue::text(status_disp),
                CellValue::text(&f.format),
                CellValue::text(sanitize_excel_text(&f.detected_version, 80)),
                CellValue::text(&f.domain),
                CellValue::Integer(f.events_seen as i64),
                CellValue::Integer(f.findings_emitted as i64),
                CellValue::Integer(f.file_size_bytes as i64),
                CellValue::text(sha_short),
                CellValue::text(span),
                CellValue::Integer(f.parse_warnings as i64),
                CellValue::text(sanitize_excel_text(&f.error_note, 300)),
            ]
        })
        .collect();

    DetailSheetSpec {
        id: String::from("file_coverage"),
        name: loc
            .pick("Evidence_Custody", "증거_파일현황")
            .to_string(),
        title: loc
            .pick(
                "Evidence Chain-of-Custody (SHA-256), File Coverage & Safe Recovery Log",
                "증거 파일 무결성(SHA-256) · 스캔 현황 · 예외 안전 복구 이력",
            )
            .to_string(),
        description: loc
            .pick(
                "Complete inventory of analyzed log files with SHA-256 hashes, versions, and any corrupted files/lines safely skipped without stopping.",
                "분석한 모든 로그 파일의 SHA-256 해시, 자동 인식 포맷·버전, 그리고 중단 없이 안전하게 스킵·복구된 예외 사유를 투명하게 기록합니다.",
            )
            .to_string(),
        category: SheetCategory::Inventory,
        columns: vec![
            col(loc.pick("File / Entry Path", "파일 / 엔트리 경로"), ColumnKind::Text, 30.0, 52.0, true, ColumnTotal::Count),
            col(loc.pick("Status", "처리 상태"), ColumnKind::StatusBadge, 14.0, 20.0, false, ColumnTotal::None),
            col(loc.pick("Format", "포맷"), ColumnKind::Text, 14.0, 20.0, false, ColumnTotal::None),
            col(loc.pick("Detected Version", "인식된 로그 버전"), ColumnKind::Text, 22.0, 32.0, false, ColumnTotal::None),
            col(loc.pick("Domain", "도메인"), ColumnKind::Text, 16.0, 22.0, false, ColumnTotal::None),
            col(loc.pick("Events", "이벤트 수"), ColumnKind::Integer, 12.0, 16.0, false, ColumnTotal::Sum),
            col(loc.pick("Alerts", "탐지 건수"), ColumnKind::Integer, 10.0, 14.0, false, ColumnTotal::Sum),
            col(loc.pick("Size (Bytes)", "파일 크기(B)"), ColumnKind::Integer, 12.0, 16.0, false, ColumnTotal::Sum),
            col(loc.pick("SHA-256 (Chain of Custody)", "SHA-256 해시 (증거 무결성)"), ColumnKind::Text, 28.0, 66.0, false, ColumnTotal::None),
            col(loc.pick("Time Span (UTC)", "로그 기간 (UTC)"), ColumnKind::Text, 26.0, 42.0, true, ColumnTotal::None),
            col(loc.pick("Warnings", "경고/스킵"), ColumnKind::Integer, 10.0, 14.0, false, ColumnTotal::Sum),
            col(loc.pick("Recovery / Skip Note", "예외 복구 / 스킵 사유"), ColumnKind::Text, 28.0, 52.0, true, ColumnTotal::None),
        ],
        rows,
        freeze_header: true,
        show_totals_row: true,
    }
}
