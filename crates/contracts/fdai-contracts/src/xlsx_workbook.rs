// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

/// Canonical schema version for declarative FDAI Excel workbook specifications.
pub const XLSX_WORKBOOK_SPEC_SCHEMA_VERSION: &str = "fdai.xlsx-workbook-spec.v1";

/// Maximum number of sheets allowed in a single workbook specification.
pub const MAX_WORKBOOK_DETAIL_SHEETS: usize = 32;

/// Maximum number of KPI cards rendered in the Summary dashboard.
pub const MAX_SUMMARY_KPI_CARDS: usize = 8;

/// Maximum number of native charts embedded in the Summary dashboard.
pub const MAX_SUMMARY_CHARTS: usize = 6;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkbookLocale {
    #[default]
    En,
    Ko,
}

impl WorkbookLocale {
    #[must_use]
    pub fn pick<'a>(self, en: &'a str, ko: &'a str) -> &'a str {
        match self {
            Self::En => en,
            Self::Ko => ko,
        }
    }

    pub fn parse_code(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "en" | "en-us" | "en-gb" => Ok(Self::En),
            "ko" | "ko-kr" => Ok(Self::Ko),
            other => Err(format!("unsupported workbook locale '{other}' (expected 'en' or 'ko')")),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MeasurementState {
    #[default]
    Measured,
    Partial,
    NotMeasured,
    Sample,
}

impl MeasurementState {
    #[must_use]
    pub fn label(self, locale: WorkbookLocale) -> &'static str {
        match self {
            Self::Measured => locale.pick("Measured (Live)", "실측 (라이브)"),
            Self::Partial => locale.pick("Partial Coverage", "부분 측정"),
            Self::NotMeasured => locale.pick("Not Measured", "미측정"),
            Self::Sample => locale.pick("Sample Data (Design Preview)", "샘플 데이터 (디자인 미리보기)"),
        }
    }

    #[must_use]
    pub fn canonical_token(self) -> &'static str {
        match self {
            Self::Measured => "measured",
            Self::Partial => "partial",
            Self::NotMeasured => "not-measured",
            Self::Sample => "sample",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tone {
    #[default]
    Neutral,
    Info,
    Positive,
    Warning,
    Critical,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueFormat {
    #[default]
    Integer,
    Decimal,
    CurrencyUsd,
    Percent,
    Text,
    NotMeasured,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SheetCategory {
    Summary,
    #[default]
    Operations,
    Security,
    Cost,
    Governance,
    Inventory,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColumnKind {
    #[default]
    Text,
    Integer,
    Decimal,
    CurrencyUsd,
    Percent,
    DateTime,
    StatusBadge,
    DataBar,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ColumnTotal {
    #[default]
    None,
    Count,
    Sum,
    Average,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum CellValue {
    Text(String),
    Integer(i64),
    Float(f64),
    Bool(bool),
    NotMeasured,
    #[default]
    Empty,
}

impl CellValue {
    #[must_use]
    pub fn text(value: impl Into<String>) -> Self {
        Self::Text(value.into())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum KpiValueSource {
    Static {
        value: CellValue,
    },
    SheetCount {
        sheet_id: String,
        column: usize,
        cached_value: f64,
    },
    SheetSum {
        sheet_id: String,
        column: usize,
        cached_value: f64,
    },
    SheetAverage {
        sheet_id: String,
        column: usize,
        cached_value: f64,
    },
    SheetCountIf {
        sheet_id: String,
        column: usize,
        criteria: String,
        cached_value: f64,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KpiCardSpec {
    pub label: String,
    pub value: KpiValueSource,
    #[serde(default)]
    pub format: ValueFormat,
    #[serde(default)]
    pub delta_note: String,
    #[serde(default)]
    pub tone: Tone,
    #[serde(default)]
    pub target_sheet_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HighlightItem {
    #[serde(default)]
    pub severity: Tone,
    pub category: String,
    pub headline: String,
    pub detail: String,
    pub recommended_action: String,
    #[serde(default)]
    pub target_sheet_id: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChartKind {
    #[default]
    Column,
    Bar,
    Line,
    Doughnut,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChartSeriesSpec {
    pub name: String,
    pub values: Vec<f64>,
    #[serde(default)]
    pub color_hex: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChartSpec {
    pub title: String,
    #[serde(default)]
    pub subtitle: Option<String>,
    #[serde(default)]
    pub kind: ChartKind,
    pub categories: Vec<String>,
    pub series: Vec<ChartSeriesSpec>,
    #[serde(default)]
    pub value_format: ValueFormat,
    #[serde(default = "default_true")]
    pub show_data_labels: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkbookMeta {
    pub title: String,
    #[serde(default)]
    pub subtitle: String,
    #[serde(default = "default_organization")]
    pub organization: String,
    #[serde(default)]
    pub locale: WorkbookLocale,
    #[serde(default = "default_window")]
    pub window: String,
    #[serde(default = "default_scope")]
    pub scope: String,
    pub generated_at: String,
    #[serde(default)]
    pub measurement_state: MeasurementState,
    #[serde(default)]
    pub report_id: Option<String>,
    #[serde(default)]
    pub source_digest: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SummarySpec {
    #[serde(default)]
    pub sheet_name: Option<String>,
    #[serde(default)]
    pub executive_narrative: String,
    #[serde(default)]
    pub kpi_cards: Vec<KpiCardSpec>,
    #[serde(default)]
    pub highlights: Vec<HighlightItem>,
    #[serde(default)]
    pub charts: Vec<ChartSpec>,
    #[serde(default = "default_true")]
    pub include_toc: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ColumnSpec {
    pub header: String,
    #[serde(default)]
    pub kind: ColumnKind,
    #[serde(default)]
    pub min_width: Option<f64>,
    #[serde(default)]
    pub max_width: Option<f64>,
    #[serde(default)]
    pub wrap_text: bool,
    #[serde(default)]
    pub total: ColumnTotal,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DetailSheetSpec {
    pub id: String,
    pub name: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub category: SheetCategory,
    pub columns: Vec<ColumnSpec>,
    #[serde(default)]
    pub rows: Vec<Vec<CellValue>>,
    #[serde(default = "default_true")]
    pub freeze_header: bool,
    #[serde(default = "default_true")]
    pub show_totals_row: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkbookSpec {
    #[serde(default = "default_schema_version")]
    pub schema_version: String,
    pub meta: WorkbookMeta,
    pub summary: SummarySpec,
    #[serde(default)]
    pub sheets: Vec<DetailSheetSpec>,
}

impl WorkbookSpec {
    /// Validates structural invariants before rendering so broken specs fail closed with
    /// actionable English diagnostics.
    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != XLSX_WORKBOOK_SPEC_SCHEMA_VERSION {
            return Err(format!(
                "unsupported workbook schema_version '{}' (expected '{XLSX_WORKBOOK_SPEC_SCHEMA_VERSION}')",
                self.schema_version
            ));
        }
        if self.meta.title.trim().is_empty() {
            return Err(String::from("workbook meta.title must be non-empty"));
        }
        if self.meta.generated_at.trim().is_empty() {
            return Err(String::from("workbook meta.generated_at must be non-empty"));
        }
        if self.sheets.len() > MAX_WORKBOOK_DETAIL_SHEETS {
            return Err(format!(
                "workbook detail sheet count {} exceeds limit {MAX_WORKBOOK_DETAIL_SHEETS}",
                self.sheets.len()
            ));
        }
        if self.summary.kpi_cards.len() > MAX_SUMMARY_KPI_CARDS {
            return Err(format!(
                "summary kpi_cards count {} exceeds limit {MAX_SUMMARY_KPI_CARDS}",
                self.summary.kpi_cards.len()
            ));
        }
        if self.summary.charts.len() > MAX_SUMMARY_CHARTS {
            return Err(format!(
                "summary charts count {} exceeds limit {MAX_SUMMARY_CHARTS}",
                self.summary.charts.len()
            ));
        }

        let mut sheet_ids: BTreeSet<&str> = BTreeSet::new();
        for (idx, sheet) in self.sheets.iter().enumerate() {
            let trimmed_id = sheet.id.trim();
            if trimmed_id.is_empty() || !trimmed_id.is_ascii() {
                return Err(format!(
                    "detail sheet[{idx}] id must be non-empty ASCII"
                ));
            }
            if !sheet_ids.insert(trimmed_id) {
                return Err(format!("duplicate detail sheet id '{trimmed_id}'"));
            }
            if sheet.name.trim().is_empty() {
                return Err(format!("detail sheet '{trimmed_id}' name must be non-empty"));
            }
            if sheet.columns.is_empty() {
                return Err(format!(
                    "detail sheet '{trimmed_id}' must declare at least one column"
                ));
            }
            for (row_idx, row) in sheet.rows.iter().enumerate() {
                if row.len() != sheet.columns.len() {
                    return Err(format!(
                        "detail sheet '{trimmed_id}' row {row_idx} has {} cells, expected {}",
                        row.len(),
                        sheet.columns.len()
                    ));
                }
            }
        }

        for (idx, kpi) in self.summary.kpi_cards.iter().enumerate() {
            if kpi.label.trim().is_empty() {
                return Err(format!("summary kpi_cards[{idx}] label must be non-empty"));
            }
            let target_ref = match &kpi.value {
                KpiValueSource::Static { .. } => None,
                KpiValueSource::SheetCount { sheet_id, column, .. }
                | KpiValueSource::SheetSum { sheet_id, column, .. }
                | KpiValueSource::SheetAverage { sheet_id, column, .. }
                | KpiValueSource::SheetCountIf { sheet_id, column, .. } => {
                    Some((sheet_id.as_str(), *column))
                }
            };
            if let Some((sheet_id, col_idx)) = target_ref {
                let Some(sheet) = self.sheets.iter().find(|s| s.id == sheet_id) else {
                    return Err(format!(
                        "summary kpi_cards[{idx}] references unknown sheet_id '{sheet_id}'"
                    ));
                };
                if col_idx >= sheet.columns.len() {
                    return Err(format!(
                        "summary kpi_cards[{idx}] references column {col_idx} out of bounds for sheet '{sheet_id}'"
                    ));
                }
            }
        }

        for (idx, chart) in self.summary.charts.iter().enumerate() {
            if chart.title.trim().is_empty() {
                return Err(format!("summary charts[{idx}] title must be non-empty"));
            }
            if chart.categories.is_empty() {
                return Err(format!(
                    "summary charts[{idx}] ('{}') must include at least one category",
                    chart.title
                ));
            }
            if chart.series.is_empty() {
                return Err(format!(
                    "summary charts[{idx}] ('{}') must include at least one series",
                    chart.title
                ));
            }
            for (s_idx, series) in chart.series.iter().enumerate() {
                if series.values.len() != chart.categories.len() {
                    return Err(format!(
                        "summary charts[{idx}] series[{s_idx}] has {} values, expected {} matching categories",
                        series.values.len(),
                        chart.categories.len()
                    ));
                }
            }
        }

        Ok(())
    }
}

fn default_schema_version() -> String {
    String::from(XLSX_WORKBOOK_SPEC_SCHEMA_VERSION)
}

fn default_organization() -> String {
    String::from("FDAI Operations Control Plane")
}

fn default_window() -> String {
    String::from("30d")
}

fn default_scope() -> String {
    String::from("all")
}

fn default_true() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn minimal_spec() -> WorkbookSpec {
        WorkbookSpec {
            schema_version: String::from(XLSX_WORKBOOK_SPEC_SCHEMA_VERSION),
            meta: WorkbookMeta {
                title: String::from("Executive Operations Review"),
                subtitle: String::from("Multi-subscription analysis"),
                organization: String::from("FDAI"),
                locale: WorkbookLocale::En,
                window: String::from("30d"),
                scope: String::from("all"),
                generated_at: String::from("2026-12-15T03:00:00Z"),
                measurement_state: MeasurementState::Sample,
                report_id: Some(String::from("sample-001")),
                source_digest: None,
            },
            summary: SummarySpec {
                sheet_name: None,
                executive_narrative: String::from("Summary narrative."),
                kpi_cards: vec![KpiCardSpec {
                    label: String::from("Open Findings"),
                    value: KpiValueSource::SheetCount {
                        sheet_id: String::from("findings"),
                        column: 0,
                        cached_value: 1.0,
                    },
                    format: ValueFormat::Integer,
                    delta_note: String::from("Sample"),
                    tone: Tone::Warning,
                    target_sheet_id: Some(String::from("findings")),
                }],
                highlights: vec![],
                charts: vec![ChartSpec {
                    title: String::from("By Severity"),
                    subtitle: None,
                    kind: ChartKind::Doughnut,
                    categories: vec![String::from("High"), String::from("Low")],
                    series: vec![ChartSeriesSpec {
                        name: String::from("Count"),
                        values: vec![3.0, 9.0],
                        color_hex: None,
                    }],
                    value_format: ValueFormat::Integer,
                    show_data_labels: true,
                }],
                include_toc: true,
            },
            sheets: vec![DetailSheetSpec {
                id: String::from("findings"),
                name: String::from("01_Findings"),
                title: String::from("Security Findings"),
                description: String::from("Detailed rows"),
                category: SheetCategory::Security,
                columns: vec![ColumnSpec {
                    header: String::from("ID"),
                    kind: ColumnKind::Text,
                    min_width: None,
                    max_width: None,
                    wrap_text: false,
                    total: ColumnTotal::Count,
                }],
                rows: vec![vec![CellValue::text("F-001")]],
                freeze_header: true,
                show_totals_row: true,
            }],
        }
    }

    #[test]
    fn minimal_spec_validates_and_roundtrips_json() {
        let spec = minimal_spec();
        assert_eq!(spec.validate(), Ok(()));
        let json = serde_json::to_string(&spec).unwrap_or_default();
        let parsed: Result<WorkbookSpec, _> = serde_json::from_str(&json);
        assert!(parsed.is_ok());
    }

    #[test]
    fn validation_rejects_unknown_kpi_sheet_and_mismatched_rows() {
        let mut bad_kpi = minimal_spec();
        bad_kpi.summary.kpi_cards[0].value = KpiValueSource::SheetCount {
            sheet_id: String::from("missing"),
            column: 0,
            cached_value: 0.0,
        };
        assert!(bad_kpi.validate().is_err());

        let mut bad_row = minimal_spec();
        bad_row.sheets[0].rows.push(vec![]);
        assert!(bad_row.validate().is_err());
    }
}
