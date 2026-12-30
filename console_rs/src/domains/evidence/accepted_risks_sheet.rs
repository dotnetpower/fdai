// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Sheet of the vulnerabilities whose risk a second person accepted for a limited time.

use fdai_contracts::xlsx_workbook::{
    CellValue, ColumnKind, ColumnTotal, DetailSheetSpec, SheetCategory, WorkbookLocale,
};
use serde_json::Value;

use super::part3_evidence_reports_export_xlsx::{col_kind, col_text, in_locale};

/// `None` when no risk is accepted.
pub(super) fn accepted_risks_sheet(report: &Value, locale: WorkbookLocale) -> Option<DetailSheetSpec> {
    let accepted = report.pointer("/problem_resources/code_security_accepted")?.as_array().filter(|rows| !rows.is_empty())?;
    let text = |item: &Value, names: &[&str]| {
        let found = names.iter().filter_map(|name| item.get(*name)?.as_str()).find(|s| !s.is_empty());
        CellValue::text(found.unwrap_or("-"))
    };
    let rows = accepted
        .iter()
        .map(|item| {
            vec![
                text(item, &["severity"]),
                text(item, &["rule_id"]),
                text(item, &["repo"]),
                text(item, &["file_path"]),
                CellValue::text(in_locale(item, "title", "Code security finding", locale)),
                text(item, &["accepted_until"]),
            ]
        })
        .collect();
    let total = report.pointer("/problem_resources/code_security_decisions/accepted").and_then(Value::as_u64).unwrap_or(0);
    let listed = accepted.len();
    Some(DetailSheetSpec {
        id: String::from("accepted_risks"),
        name: locale.pick("Accepted Risks", "위험 수용").to_string(),
        title: locale.pick("Vulnerabilities With an Accepted Risk", "위험을 수용한 취약점").to_string(),
        description: match locale {
            WorkbookLocale::Ko => format!("담당자가 기한을 정해 위험을 수용한 {total}건입니다. 다른 시트의 건수에는 들어 있지 않습니다."),
            WorkbookLocale::En => format!("Somebody accepted the risk of these {total} findings for a limited time. The other sheets do not count them."),
        } + &if total > listed as u64 {
            locale.pick(&format!(" The first {listed} are listed."), &format!(" 급한 순서로 {listed}건만 실었습니다.")).to_string()
        } else {
            String::new()
        },
        category: SheetCategory::Security,
        columns: vec![
            col_kind(locale.pick("Severity", "심각도"), ColumnKind::StatusBadge, ColumnTotal::Count),
            col_text(locale.pick("Rule / CVE ID", "규칙 · CVE ID"), Some(20.0), ColumnTotal::None),
            col_text(locale.pick("Image / Repository", "이미지 · 저장소"), Some(28.0), ColumnTotal::None),
            col_text(locale.pick("Location", "위치"), Some(24.0), ColumnTotal::None),
            col_text(locale.pick("Summary", "요약"), Some(40.0), ColumnTotal::None),
            col_text(locale.pick("Accepted Until", "수용 기한"), Some(20.0), ColumnTotal::None),
        ],
        rows,
        freeze_header: true,
        show_totals_row: true,
    })
}
