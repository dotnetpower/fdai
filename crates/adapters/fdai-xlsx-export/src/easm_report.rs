// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Formula-safe executive Excel (`.xlsx`) workbook builder for External Attack Surface Management
//! (EASM) triage reports (`EasmTriageReport`), shared by FDAI Console and CLI exports.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_contracts::external_attack_surface::EasmTriageReport;
use fdai_contracts::xlsx_workbook::{
    CellValue, ColumnKind, ColumnSpec, ColumnTotal, DetailSheetSpec, HighlightItem, KpiCardSpec,
    KpiValueSource, MeasurementState, SheetCategory, SummarySpec, Tone, ValueFormat,
    WorkbookLocale, WorkbookMeta, WorkbookSpec, XLSX_WORKBOOK_SPEC_SCHEMA_VERSION,
};

use crate::{render_xlsx_bytes, RenderedWorkbook, XlsxExportError};

/// Builds a validated, formula-neutralized `WorkbookSpec` from a deterministic `EasmTriageReport`.
#[must_use]
pub fn build_easm_triage_workbook_spec(
    report: &EasmTriageReport,
    locale: WorkbookLocale,
) -> WorkbookSpec {
    let english = matches!(locale, WorkbookLocale::En);
    let s = &report.summary;

    let rows: Vec<Vec<CellValue>> = report
        .assessments
        .iter()
        .take(500)
        .map(|item| {
            let target = if !item.url.is_empty() {
                item.url.clone()
            } else if !item.host.is_empty() {
                item.host.clone()
            } else {
                item.ip.clone()
            };
            vec![
                CellValue::Integer(i64::from(item.attacker_roi_score)),
                CellValue::text(&item.severity),
                CellValue::text(if english {
                    item.tier.label_en()
                } else {
                    item.tier.label_ko()
                }),
                CellValue::text(target),
                CellValue::text(if english {
                    item.domain.label_en()
                } else {
                    item.domain.label_ko()
                }),
                CellValue::text(item.reconciliation_state.as_str()),
                CellValue::text(if english {
                    &item.rationale_en
                } else {
                    &item.rationale_ko
                }),
            ]
        })
        .collect();

    let highlights: Vec<HighlightItem> = report
        .assessments
        .iter()
        .take(5)
        .map(|item| HighlightItem {
            severity: if item.severity == "critical" {
                Tone::Critical
            } else if item.severity == "high" {
                Tone::Warning
            } else {
                Tone::Info
            },
            category: String::from(if english {
                item.domain.label_en()
            } else {
                item.domain.label_ko()
            }),
            headline: format!(
                "ROI {} · {}",
                item.attacker_roi_score,
                if !item.host.is_empty() {
                    item.host.as_str()
                } else {
                    item.ip.as_str()
                }
            ),
            detail: if english {
                item.rationale_en.clone()
            } else {
                item.rationale_ko.clone()
            },
            recommended_action: item
                .recommended_action_type
                .clone()
                .unwrap_or_else(|| String::from("manual_review")),
            target_sheet_id: Some(String::from("easm_findings")),
        })
        .collect();

    WorkbookSpec {
        schema_version: String::from(XLSX_WORKBOOK_SPEC_SCHEMA_VERSION),
        meta: WorkbookMeta {
            title: String::from(locale.pick(
                "FDAI External Attack Surface Triage Report",
                "FDAI 외부 공격표면(EASM) 트리아지 보고서",
            )),
            subtitle: String::from(locale.pick(
                "Deterministic 12-domain attacker-ROI prioritization and 3-tier classification",
                "규칙 기반 12대 도메인 공격자 ROI 우선순위 및 3계층 분류",
            )),
            organization: String::from("FDAI"),
            locale,
            window: String::from("ephemeral-attachment"),
            scope: String::from("external-attack-surface"),
            generated_at: String::from("ephemeral-ram-only"),
            measurement_state: MeasurementState::Measured,
            report_id: None,
            source_digest: None,
        },
        summary: SummarySpec {
            sheet_name: Some(String::from(locale.pick("Summary", "요약"))),
            executive_narrative: if english {
                format!(
                    "Evaluated {} external observations: {} registered CVE/KEV vulnerabilities, {} exposure and attack-path risks, {} pre-check signals.",
                    s.total_observations,
                    s.confirmed_cve_kev_count,
                    s.latent_exposure_count,
                    s.predictive_signal_count
                )
            } else {
                format!(
                    "총 {}건의 외부 관측을 평가했습니다: 공식 CVE/KEV 취약점 {}건, 노출 · 연계 위험 {}건, 사전 점검 신호 {}건.",
                    s.total_observations,
                    s.confirmed_cve_kev_count,
                    s.latent_exposure_count,
                    s.predictive_signal_count
                )
            },
            kpi_cards: vec![
                KpiCardSpec {
                    label: String::from(locale.pick("Total Observations", "총 관측 수")),
                    value: KpiValueSource::Static {
                        value: CellValue::Integer(s.total_observations as i64),
                    },
                    format: ValueFormat::Integer,
                    delta_note: String::new(),
                    tone: Tone::Neutral,
                    target_sheet_id: Some(String::from("easm_findings")),
                },
                KpiCardSpec {
                    label: String::from(
                        locale.pick("Registered CVE/KEV", "공식 취약점 (CVE/KEV)"),
                    ),
                    value: KpiValueSource::Static {
                        value: CellValue::Integer(s.confirmed_cve_kev_count as i64),
                    },
                    format: ValueFormat::Integer,
                    delta_note: String::new(),
                    tone: if s.confirmed_cve_kev_count > 0 {
                        Tone::Critical
                    } else {
                        Tone::Positive
                    },
                    target_sheet_id: Some(String::from("easm_findings")),
                },
                KpiCardSpec {
                    label: String::from(
                        locale.pick("Exposure & Attack-Path Risk", "노출 · 연계 위험"),
                    ),
                    value: KpiValueSource::Static {
                        value: CellValue::Integer(s.latent_exposure_count as i64),
                    },
                    format: ValueFormat::Integer,
                    delta_note: String::new(),
                    tone: if s.latent_exposure_count > 0 {
                        Tone::Warning
                    } else {
                        Tone::Positive
                    },
                    target_sheet_id: Some(String::from("easm_findings")),
                },
                KpiCardSpec {
                    label: String::from(locale.pick("Pre-Check Signals", "사전 점검 신호")),
                    value: KpiValueSource::Static {
                        value: CellValue::Integer(s.predictive_signal_count as i64),
                    },
                    format: ValueFormat::Integer,
                    delta_note: String::new(),
                    tone: Tone::Info,
                    target_sheet_id: Some(String::from("easm_findings")),
                },
            ],
            highlights,
            charts: Vec::new(),
            include_toc: true,
        },
        sheets: vec![DetailSheetSpec {
            id: String::from("easm_findings"),
            name: String::from(locale.pick("EASM Findings", "EASM 탐지 목록")),
            title: String::from(locale.pick(
                "External Attack Surface Prioritized Findings",
                "외부 공격표면 우선순위 탐지 목록",
            )),
            description: String::new(),
            category: SheetCategory::Security,
            columns: vec![
                ColumnSpec {
                    header: String::from("ROI"),
                    kind: ColumnKind::Integer,
                    min_width: Some(8.0),
                    max_width: Some(12.0),
                    wrap_text: false,
                    total: ColumnTotal::Average,
                },
                ColumnSpec {
                    header: String::from(locale.pick("Severity", "심각도")),
                    kind: ColumnKind::StatusBadge,
                    min_width: Some(12.0),
                    max_width: Some(16.0),
                    wrap_text: false,
                    total: ColumnTotal::Count,
                },
                ColumnSpec {
                    header: String::from(locale.pick("Tier", "분류 계층")),
                    kind: ColumnKind::Text,
                    min_width: Some(18.0),
                    max_width: Some(28.0),
                    wrap_text: true,
                    total: ColumnTotal::None,
                },
                ColumnSpec {
                    header: String::from(locale.pick("Target", "대상")),
                    kind: ColumnKind::Text,
                    min_width: Some(24.0),
                    max_width: Some(44.0),
                    wrap_text: true,
                    total: ColumnTotal::None,
                },
                ColumnSpec {
                    header: String::from(locale.pick("Domain", "도메인")),
                    kind: ColumnKind::Text,
                    min_width: Some(20.0),
                    max_width: Some(32.0),
                    wrap_text: true,
                    total: ColumnTotal::None,
                },
                ColumnSpec {
                    header: String::from(locale.pick("Reconciliation", "대조 상태")),
                    kind: ColumnKind::Text,
                    min_width: Some(16.0),
                    max_width: Some(24.0),
                    wrap_text: false,
                    total: ColumnTotal::None,
                },
                ColumnSpec {
                    header: String::from(locale.pick("Rationale", "판단 사유")),
                    kind: ColumnKind::Text,
                    min_width: Some(36.0),
                    max_width: Some(64.0),
                    wrap_text: true,
                    total: ColumnTotal::None,
                },
            ],
            rows,
            freeze_header: true,
            show_totals_row: true,
        }],
    }
}

/// Renders an `EasmTriageReport` directly into formula-safe `.xlsx` bytes entirely in memory.
pub fn render_easm_triage_report_xlsx(
    report: &EasmTriageReport,
    locale: WorkbookLocale,
) -> Result<RenderedWorkbook, XlsxExportError> {
    let spec = build_easm_triage_workbook_spec(report, locale);
    render_xlsx_bytes(&spec)
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_contracts::external_attack_surface::{
        EasmDetectionDomain, EasmFindingTier, EasmReconciliationState, EasmRoiAssessment,
        EasmTriageSummary,
    };

    #[test]
    fn easm_triage_report_renders_valid_formula_safe_xlsx_bytes() -> Result<(), XlsxExportError> {
        let report = EasmTriageReport {
            schema_version: String::from("fdai.easm.triage_report.v1"),
            summary: EasmTriageSummary {
                total_observations: 1,
                unique_hosts: 1,
                critical_count: 1,
                confirmed_cve_kev_count: 1,
                ..Default::default()
            },
            assessments: vec![EasmRoiAssessment {
                observation_id: String::from("obs-1"),
                host: String::from("=cmd|' /C calc'!A0.example.com"),
                ip: String::from("203.0.113.10"),
                port: 443,
                url: String::from("https://vpn.example.com/login"),
                domain: EasmDetectionDomain::SoftwareCveKevEol,
                tier: EasmFindingTier::ConfirmedCveKev,
                reconciliation_state: EasmReconciliationState::UnmanagedShadowIt,
                attacker_roi_score: 99,
                severity: String::from("critical"),
                surface_category: String::from("cve_kev"),
                visual_capture_recommended: true,
                scope_allowed: true,
                rationale_en: String::from("Registered CISA KEV on exposed VPN gateway"),
                rationale_ko: String::from("노출 VPN 게이트웨이의 공식 CISA KEV 취약점"),
                recommended_action_type: Some(String::from("remediate.restrict-network-access")),
                cve_ids: vec![String::from("CVE-2024-21887")],
                kev_listed: true,
            }],
        };

        let rendered_ko = render_easm_triage_report_xlsx(&report, WorkbookLocale::Ko)?;
        assert!(rendered_ko.bytes.starts_with(b"PK\x03\x04"));
        assert_eq!(rendered_ko.total_detail_rows, 1);

        let rendered_en = render_easm_triage_report_xlsx(&report, WorkbookLocale::En)?;
        assert!(rendered_en.bytes.starts_with(b"PK\x03\x04"));
        assert_eq!(rendered_en.total_detail_rows, 1);
        Ok(())
    }
}
