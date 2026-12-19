//! Conditional Excel sheet `증거_무결성` (`Evidence_Integrity`): whether the supplied logs are
//! intact and complete enough for an absence of findings to mean anything.
//!
//! Included only when the integrity check found a defect or a coverage gap, so a clean intake does
//! not add an empty sheet.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_contracts::xlsx_workbook::{
    CellValue, ColumnKind, ColumnTotal, DetailSheetSpec, SheetCategory, WorkbookLocale,
};

use crate::integrity::EvidenceSufficiency;
use crate::model::{OnPremAnalysisReport, Severity};
use crate::time_util::unix_ms_to_iso_utc;
use crate::xlsx_report::sheets_audit::sanitize_excel_text;
use crate::xlsx_report::{col, Masker};

fn badge(severity: Severity) -> &'static str {
    match severity {
        Severity::Critical => "CRITICAL",
        Severity::High => "HIGH",
        Severity::Medium => "MEDIUM",
        _ => "LOW",
    }
}

fn span(first: Option<i64>, last: Option<i64>) -> String {
    match (first, last) {
        (Some(a), Some(b)) => format!("{} ~ {}", unix_ms_to_iso_utc(a), unix_ms_to_iso_utc(b)),
        (Some(a), None) | (None, Some(a)) => unix_ms_to_iso_utc(a),
        (None, None) => String::from("-"),
    }
}

/// True when the workbook should carry the integrity sheet.
pub(crate) fn has_integrity_content(report: &OnPremAnalysisReport) -> bool {
    let integrity = &report.evidence_integrity;
    integrity.level != EvidenceSufficiency::Sufficient || !integrity.issues.is_empty()
}

pub(crate) fn build_evidence_integrity_sheet(
    report: &OnPremAnalysisReport,
    masker: &Masker,
    loc: WorkbookLocale,
) -> DetailSheetSpec {
    let integrity = &report.evidence_integrity;
    let level_badge = match integrity.level {
        EvidenceSufficiency::Insufficient => "CRITICAL",
        EvidenceSufficiency::Degraded => "MEDIUM",
        EvidenceSufficiency::Sufficient => "LOW",
    };
    let mut rows: Vec<Vec<CellValue>> = vec![vec![
        CellValue::text(level_badge),
        CellValue::text("LEVEL"),
        CellValue::text(String::from("-")),
        CellValue::text(String::from("-")),
        CellValue::Integer(i64::from(integrity.coverage_pct)),
        CellValue::text(String::from("-")),
        CellValue::text(sanitize_excel_text(
            &format!(
                "{} - {}",
                loc.pick(integrity.level.label_en(), integrity.level.label_ko()),
                loc.pick(&integrity.summary_en, &integrity.summary_ko)
            ),
            420,
        )),
    ]];
    for issue in &integrity.issues {
        let host = if issue.host.is_empty() {
            String::from("-")
        } else {
            masker.mask_host(&issue.host)
        };
        rows.push(vec![
            CellValue::text(badge(issue.severity)),
            CellValue::text(issue.issue_id.clone()),
            CellValue::text(sanitize_excel_text(&host, 120)),
            CellValue::text(sanitize_excel_text(&issue.channel, 80)),
            CellValue::Integer(i64::try_from(issue.count).unwrap_or(i64::MAX)),
            CellValue::text(span(issue.first_ts_ms, issue.last_ts_ms)),
            CellValue::text(sanitize_excel_text(
                loc.pick(&issue.detail_en, &issue.detail_ko),
                420,
            )),
        ]);
    }

    DetailSheetSpec {
        id: String::from("evidence_integrity"),
        name: loc.pick("Evidence_Integrity", "증거_무결성").to_string(),
        title: loc
            .pick(
                "Evidence Integrity & Sufficiency (Can an absence of findings be trusted?)",
                "증거 무결성 및 충분성 (탐지 결과가 없을 때 그 결과를 믿어도 되는가)",
            )
            .to_string(),
        description: format!(
            "{}: {}% | {}: {}",
            loc.pick("Telemetry coverage", "수집 계층 커버리지"),
            integrity.coverage_pct,
            loc.pick("Not supplied", "미제출 계층"),
            if integrity.unobserved_layers_en.is_empty() {
                String::from("-")
            } else {
                loc.pick(
                    &integrity.unobserved_layers_en.join(", "),
                    &integrity.unobserved_layers_ko.join(", "),
                )
                .to_string()
            }
        ),
        category: SheetCategory::Security,
        columns: vec![
            col(
                loc.pick("Severity", "심각도"),
                ColumnKind::StatusBadge,
                12.0,
                16.0,
                false,
                ColumnTotal::Count,
            ),
            col(
                loc.pick("Check ID", "검사 ID"),
                ColumnKind::Text,
                18.0,
                24.0,
                false,
                ColumnTotal::None,
            ),
            col(
                loc.pick("Server", "서버"),
                ColumnKind::Text,
                18.0,
                32.0,
                true,
                ColumnTotal::None,
            ),
            col(
                loc.pick("Log Channel", "로그 채널"),
                ColumnKind::Text,
                14.0,
                24.0,
                true,
                ColumnTotal::None,
            ),
            col(
                loc.pick("Count / Coverage %", "건수 · 커버리지(%)"),
                ColumnKind::Integer,
                12.0,
                18.0,
                false,
                ColumnTotal::None,
            ),
            col(
                loc.pick("Affected Period (UTC)", "영향 구간(UTC)"),
                ColumnKind::Text,
                24.0,
                44.0,
                true,
                ColumnTotal::None,
            ),
            col(
                loc.pick("Detail", "내용"),
                ColumnKind::Text,
                40.0,
                70.0,
                true,
                ColumnTotal::None,
            ),
        ],
        rows,
        freeze_header: true,
        show_totals_row: false,
    }
}
