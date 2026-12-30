// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![forbid(unsafe_code)]
#![deny(clippy::all)]

//! Pure-Rust tabular data analyzer that turns CSV, TSV, JSON (single array or multi-table object),
//! and JSONL/NDJSON datasets into an executive [`WorkbookSpec`] with an automated `Summary`
//! dashboard (live KPI formulas, native charts, outlier/completeness findings) and structured
//! detail sheets (`Records`, `Category Summary`, and `Column Profile`).

mod parse;
mod profile;

use std::collections::BTreeMap;

use fdai_contracts::digest::sha256_hex_raw;
use fdai_contracts::xlsx_workbook::{
    CellValue, ChartKind, ChartSeriesSpec, ChartSpec, ColumnKind, ColumnSpec, ColumnTotal,
    DetailSheetSpec, HighlightItem, KpiCardSpec, KpiValueSource, MeasurementState, SheetCategory,
    SummarySpec, Tone, ValueFormat, WorkbookLocale, WorkbookMeta, WorkbookSpec,
    MAX_WORKBOOK_DETAIL_SHEETS, XLSX_WORKBOOK_SPEC_SCHEMA_VERSION,
};

use crate::XlsxExportError;
use parse::{parse_delimited, parse_json_tables, parse_jsonl_table, resolve_format, RawTable};
use profile::{
    clean_stem, column_kind_label, find_highest_risk_token, infer_sheet_category,
    is_critical_token, is_missing_token, is_warning_token, parse_numeric_token, parse_typed_cell,
    profile_table, sanitize_sheet_id, select_best_category_column, ColumnProfile,
};

/// Supported input formats for the tabular data analyzer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InputFormat {
    #[default]
    Auto,
    Csv,
    Tsv,
    Json,
    Jsonl,
}

impl InputFormat {
    pub fn parse_code(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "auto" => Ok(Self::Auto),
            "csv" => Ok(Self::Csv),
            "tsv" => Ok(Self::Tsv),
            "json" => Ok(Self::Json),
            "jsonl" | "ndjson" => Ok(Self::Jsonl),
            other => Err(format!(
                "unsupported input format '{other}' (expected 'auto', 'csv', 'tsv', 'json', or 'jsonl')"
            )),
        }
    }
}

/// Configuration options for [`analyze_bytes_to_workbook_spec`].
#[derive(Clone, Debug)]
pub struct AnalyzeOptions {
    pub source_name: String,
    pub format: InputFormat,
    pub locale: WorkbookLocale,
    pub title: Option<String>,
    pub subtitle: Option<String>,
    pub scope: Option<String>,
    pub window: Option<String>,
    pub sheet_name: Option<String>,
    pub generated_at: String,
}

impl Default for AnalyzeOptions {
    fn default() -> Self {
        Self {
            source_name: String::from("dataset.csv"),
            format: InputFormat::Auto,
            locale: WorkbookLocale::Ko,
            title: None,
            subtitle: None,
            scope: None,
            window: None,
            sheet_name: None,
            generated_at: String::from("1970-01-01T00:00:00Z"),
        }
    }
}

/// Parses raw CSV/TSV/JSON/JSONL bytes, computes statistical profiles, and synthesizes a complete
/// executive [`WorkbookSpec`] ready for [`crate::render_xlsx_bytes`] or [`crate::write_xlsx_atomic`].
pub fn analyze_bytes_to_workbook_spec(
    raw: &[u8],
    opts: &AnalyzeOptions,
) -> Result<WorkbookSpec, XlsxExportError> {
    if raw.is_empty() {
        return Err(XlsxExportError::Validation(String::from(
            "input dataset is empty",
        )));
    }

    let source_digest = format!("sha256:{}", sha256_hex_raw(raw));
    let text = std::str::from_utf8(raw)
        .map_err(|err| XlsxExportError::Validation(format!("input must be valid UTF-8: {err}")))?;
    let trimmed = text.strip_prefix('\u{feff}').unwrap_or(text).trim();
    if trimmed.is_empty() {
        return Err(XlsxExportError::Validation(String::from(
            "input dataset contains only whitespace",
        )));
    }

    let resolved_format = resolve_format(opts.format, &opts.source_name, trimmed);
    if matches!(resolved_format, InputFormat::Json | InputFormat::Auto)
        && crate::log_forensics::is_log_cli_summary_json(trimmed.as_bytes())
    {
        let log_opts = crate::log_forensics::LogForensicsXlsxOptions {
            locale: opts.locale,
            local_ioc_detail: false,
            title_override: opts.title.clone(),
            subtitle_override: opts.subtitle.clone(),
            scope_override: opts.scope.clone(),
            window_override: opts.window.clone(),
            source_digest: Some(source_digest),
            ..crate::log_forensics::LogForensicsXlsxOptions::default()
        };
        return crate::log_forensics::parse_log_cli_summary_json_to_workbook_spec(
            trimmed.as_bytes(),
            &log_opts,
        );
    }

    let raw_tables = match resolved_format {
        InputFormat::Csv | InputFormat::Auto => vec![parse_delimited(trimmed, b',', opts)?],
        InputFormat::Tsv => vec![parse_delimited(trimmed, b'\t', opts)?],
        InputFormat::Json => parse_json_tables(trimmed, opts)?,
        InputFormat::Jsonl => vec![parse_jsonl_table(trimmed, opts)?],
    };

    if raw_tables.is_empty() {
        return Err(XlsxExportError::Validation(String::from(
            "no tabular rows could be extracted from input dataset",
        )));
    }

    build_workbook_from_tables(&raw_tables, opts, source_digest)
}

fn build_workbook_from_tables(
    raw_tables: &[RawTable],
    opts: &AnalyzeOptions,
    source_digest: String,
) -> Result<WorkbookSpec, XlsxExportError> {
    let locale = opts.locale;
    let mut detail_sheets: Vec<DetailSheetSpec> = Vec::new();
    let mut primary_profiles: Vec<ColumnProfile> = Vec::new();
    let mut total_cells = 0_usize;
    let mut total_measured_cells = 0_usize;
    let mut total_rows = 0_usize;

    for (t_idx, raw) in raw_tables.iter().enumerate() {
        let profiles = profile_table(raw);
        let sheet_cells = raw.rows.len().saturating_mul(raw.headers.len());
        let sheet_measured: usize = profiles.iter().map(|p| p.measured_count).sum();
        total_cells += sheet_cells;
        total_measured_cells += sheet_measured;
        total_rows += raw.rows.len();

        let columns: Vec<ColumnSpec> = profiles
            .iter()
            .map(|p| ColumnSpec {
                header: p.header.clone(),
                kind: p.kind,
                min_width: None,
                max_width: if matches!(p.kind, ColumnKind::Text) {
                    Some(44.0)
                } else {
                    None
                },
                wrap_text: matches!(p.kind, ColumnKind::Text) && p.distinct_count > 6,
                total: p.total,
            })
            .collect();

        let rows: Vec<Vec<CellValue>> = raw
            .rows
            .iter()
            .map(|r| {
                profiles
                    .iter()
                    .map(|p| parse_typed_cell(r.get(p.index).map(String::as_str).unwrap_or(""), p))
                    .collect()
            })
            .collect();

        let category = infer_sheet_category(&raw.name, &profiles);
        let description = locale
            .pick(
                "Normalized tabular records with automatic column typing, conditional visuals, and live SUBTOTAL footer.",
                "자동 컬럼 타입 추론, 조건부 시각화(데이터 바·상태 배지), 실시간 SUBTOTAL 합계가 적용된 상세 데이터 시트입니다.",
            )
            .to_string();

        detail_sheets.push(DetailSheetSpec {
            id: raw.id.clone(),
            name: raw.name.clone(),
            title: format!(
                "{} — {}",
                raw.name,
                locale.pick("Detailed Records", "상세 레코드")
            ),
            description,
            category,
            columns,
            rows,
            freeze_header: true,
            show_totals_row: true,
        });

        if t_idx == 0 {
            primary_profiles = profiles;
        }
    }

    let primary_raw = &raw_tables[0];
    let primary_sheet_id = primary_raw.id.clone();
    let completeness_ratio = if total_cells > 0 {
        total_measured_cells as f64 / total_cells as f64
    } else {
        0.0
    };

    let status_col = primary_profiles
        .iter()
        .find(|p| p.kind == ColumnKind::StatusBadge);
    let primary_currency_col = primary_profiles
        .iter()
        .find(|p| p.kind == ColumnKind::CurrencyUsd && !p.numeric_values.is_empty());
    let primary_ratio_col = primary_profiles.iter().find(|p| {
        matches!(p.kind, ColumnKind::DataBar | ColumnKind::Percent) && !p.numeric_values.is_empty()
    });
    let primary_numeric_col = primary_currency_col
        .or_else(|| {
            primary_profiles.iter().find(|p| {
                matches!(p.kind, ColumnKind::Integer | ColumnKind::Decimal)
                    && !p.numeric_values.is_empty()
            })
        })
        .or(primary_ratio_col);
    let category_col = select_best_category_column(&primary_profiles);

    let mut category_sheet_id: Option<String> = None;
    let mut category_chart: Option<ChartSpec> = None;
    if let Some(cat_profile) = category_col {
        if detail_sheets.len() + 2 <= MAX_WORKBOOK_DETAIL_SHEETS {
            let (cat_sheet, chart) = build_category_breakdown(
                primary_raw,
                cat_profile,
                primary_numeric_col,
                primary_ratio_col,
                locale,
            );
            category_sheet_id = Some(cat_sheet.id.clone());
            category_chart = Some(chart);
            detail_sheets.push(cat_sheet);
        }
    }

    let profile_sheet_id = String::from("column_profile");
    if detail_sheets.len() < MAX_WORKBOOK_DETAIL_SHEETS {
        detail_sheets.push(build_column_profile_sheet(&primary_profiles, locale));
    }

    let kpi_cards = build_kpi_cards(&KpiBuildContext {
        raw_tables,
        primary_raw,
        primary_profiles: &primary_profiles,
        primary_sheet_id: &primary_sheet_id,
        profile_sheet_id: &profile_sheet_id,
        total_rows,
        total_cells,
        total_measured_cells,
        completeness_ratio,
        primary_numeric_col,
        primary_ratio_col,
        status_col,
        locale,
    });

    let mut charts: Vec<ChartSpec> = Vec::new();
    if let Some(chart) = category_chart {
        charts.push(chart);
    }
    if let Some(doughnut) =
        build_distribution_doughnut(status_col, category_col, &primary_profiles, locale)
    {
        charts.push(doughnut);
    }

    let highlights = build_auto_highlights(&HighlightContext {
        raw: primary_raw,
        profiles: &primary_profiles,
        status_col,
        category_col,
        primary_sheet_id: &primary_sheet_id,
        category_sheet_id: category_sheet_id.as_deref(),
        profile_sheet_id: &profile_sheet_id,
        locale,
    });

    let total_outliers: usize = primary_profiles.iter().map(|p| p.stats.outlier_count).sum();
    let default_title = match locale {
        WorkbookLocale::Ko => format!("{} — 데이터 분석 요약 보고서", clean_stem(&opts.source_name)),
        WorkbookLocale::En => format!(
            "{} — Data Analysis Executive Report",
            clean_stem(&opts.source_name)
        ),
    };
    let default_subtitle = match locale {
        WorkbookLocale::Ko => format!(
            "원본: {} · {}개 시트 · {}행 자동 프로파일링 및 시각화",
            opts.source_name,
            detail_sheets.len(),
            total_rows
        ),
        WorkbookLocale::En => format!(
            "Source: {} · {} detail sheets · {} rows profiled and visualized",
            opts.source_name,
            detail_sheets.len(),
            total_rows
        ),
    };

    let narrative = build_executive_narrative(&NarrativeContext {
        opts,
        table_count: raw_tables.len(),
        total_rows,
        primary_cols: primary_profiles.len(),
        completeness: completeness_ratio,
        total_outliers,
        primary_numeric: primary_numeric_col,
        status_col,
    });

    let measurement_state = if total_measured_cells == 0 {
        MeasurementState::NotMeasured
    } else if completeness_ratio < 0.95 {
        MeasurementState::Partial
    } else {
        MeasurementState::Measured
    };

    let spec = WorkbookSpec {
        schema_version: XLSX_WORKBOOK_SPEC_SCHEMA_VERSION.to_string(),
        meta: WorkbookMeta {
            title: opts.title.clone().unwrap_or(default_title),
            subtitle: opts.subtitle.clone().unwrap_or(default_subtitle),
            organization: String::from("FDAI Autonomous Operations Control Plane"),
            locale,
            window: opts
                .window
                .clone()
                .unwrap_or_else(|| locale.pick("Snapshot", "스냅샷 분석").to_string()),
            scope: opts
                .scope
                .clone()
                .unwrap_or_else(|| opts.source_name.clone()),
            generated_at: opts.generated_at.clone(),
            measurement_state,
            report_id: Some(format!("analysis-{}", sanitize_sheet_id(&opts.source_name, 0))),
            source_digest: Some(source_digest),
        },
        summary: SummarySpec {
            sheet_name: Some(String::from("Summary")),
            executive_narrative: narrative,
            kpi_cards,
            highlights,
            charts,
            include_toc: true,
        },
        sheets: detail_sheets,
    };

    spec.validate().map_err(XlsxExportError::Validation)?;
    Ok(spec)
}

struct KpiBuildContext<'a> {
    raw_tables: &'a [RawTable],
    primary_raw: &'a RawTable,
    primary_profiles: &'a [ColumnProfile],
    primary_sheet_id: &'a str,
    profile_sheet_id: &'a str,
    total_rows: usize,
    total_cells: usize,
    total_measured_cells: usize,
    completeness_ratio: f64,
    primary_numeric_col: Option<&'a ColumnProfile>,
    primary_ratio_col: Option<&'a ColumnProfile>,
    status_col: Option<&'a ColumnProfile>,
    locale: WorkbookLocale,
}

fn build_kpi_cards(ctx: &KpiBuildContext<'_>) -> Vec<KpiCardSpec> {
    let locale = ctx.locale;
    let mut kpi_cards: Vec<KpiCardSpec> = Vec::new();

    kpi_cards.push(KpiCardSpec {
        label: locale.pick("Total Records", "전체 레코드 수").to_string(),
        value: KpiValueSource::SheetCount {
            sheet_id: ctx.primary_sheet_id.to_string(),
            column: 0,
            cached_value: ctx.primary_raw.rows.len() as f64,
        },
        format: ValueFormat::Integer,
        delta_note: if ctx.raw_tables.len() > 1 {
            match locale {
                WorkbookLocale::Ko => format!(
                    "전체 {}개 시트 총 {}행 분석",
                    ctx.raw_tables.len(),
                    ctx.total_rows
                ),
                WorkbookLocale::En => format!(
                    "{} total rows across {} tables",
                    ctx.total_rows,
                    ctx.raw_tables.len()
                ),
            }
        } else {
            match locale {
                WorkbookLocale::Ko => {
                    format!("{}개 컬럼 자동 스키마 추론", ctx.primary_profiles.len())
                }
                WorkbookLocale::En => {
                    format!("{} auto-typed columns", ctx.primary_profiles.len())
                }
            }
        },
        tone: Tone::Info,
        target_sheet_id: Some(ctx.primary_sheet_id.to_string()),
    });

    let completeness_tone = if ctx.completeness_ratio >= 0.98 {
        Tone::Positive
    } else if ctx.completeness_ratio >= 0.90 {
        Tone::Info
    } else if ctx.completeness_ratio >= 0.75 {
        Tone::Warning
    } else {
        Tone::Critical
    };
    kpi_cards.push(KpiCardSpec {
        label: locale
            .pick("Data Completeness", "데이터 완전성")
            .to_string(),
        value: KpiValueSource::Static {
            value: CellValue::Float(ctx.completeness_ratio),
        },
        format: ValueFormat::Percent,
        delta_note: match locale {
            WorkbookLocale::Ko => format!(
                "결측·미측정 {}셀 / 전체 {}셀",
                ctx.total_cells.saturating_sub(ctx.total_measured_cells),
                ctx.total_cells
            ),
            WorkbookLocale::En => format!(
                "{} missing/unmeasured of {} cells",
                ctx.total_cells.saturating_sub(ctx.total_measured_cells),
                ctx.total_cells
            ),
        },
        tone: completeness_tone,
        target_sheet_id: Some(ctx.profile_sheet_id.to_string()),
    });

    if let Some(num_col) = ctx.primary_numeric_col {
        let fmt = match num_col.kind {
            ColumnKind::CurrencyUsd => ValueFormat::CurrencyUsd,
            ColumnKind::Integer => ValueFormat::Integer,
            ColumnKind::Percent | ColumnKind::DataBar => ValueFormat::Percent,
            _ => ValueFormat::Decimal,
        };
        let is_avg_metric = matches!(num_col.kind, ColumnKind::Percent | ColumnKind::DataBar);
        let (kpi_val, label_suffix) = if is_avg_metric {
            (
                KpiValueSource::SheetAverage {
                    sheet_id: ctx.primary_sheet_id.to_string(),
                    column: num_col.index,
                    cached_value: num_col.stats.mean.unwrap_or(0.0),
                },
                locale.pick("Avg", "평균"),
            )
        } else {
            (
                KpiValueSource::SheetSum {
                    sheet_id: ctx.primary_sheet_id.to_string(),
                    column: num_col.index,
                    cached_value: num_col.stats.sum.unwrap_or(0.0),
                },
                locale.pick("Total", "합계"),
            )
        };
        kpi_cards.push(KpiCardSpec {
            label: format!("{} ({label_suffix})", num_col.header),
            value: kpi_val,
            format: fmt,
            delta_note: match (num_col.stats.min, num_col.stats.max) {
                (Some(lo), Some(hi)) => match locale {
                    WorkbookLocale::Ko => format!("범위 {lo:.1} ~ {hi:.1}"),
                    WorkbookLocale::En => format!("Range {lo:.1} – {hi:.1}"),
                },
                _ => String::new(),
            },
            tone: Tone::Info,
            target_sheet_id: Some(ctx.primary_sheet_id.to_string()),
        });
    }

    if let Some(ratio_col) = ctx.primary_ratio_col {
        let already_added = ctx
            .primary_numeric_col
            .is_some_and(|c| c.index == ratio_col.index);
        if !already_added {
            let avg = ratio_col.stats.mean.unwrap_or(0.0);
            let tone = if avg >= 0.90 {
                Tone::Positive
            } else if avg >= 0.70 {
                Tone::Warning
            } else {
                Tone::Critical
            };
            kpi_cards.push(KpiCardSpec {
                label: format!("{} ({})", ratio_col.header, locale.pick("Avg", "평균")),
                value: KpiValueSource::SheetAverage {
                    sheet_id: ctx.primary_sheet_id.to_string(),
                    column: ratio_col.index,
                    cached_value: avg,
                },
                format: ValueFormat::Percent,
                delta_note: match locale {
                    WorkbookLocale::Ko => format!("실측 {}건 기준", ratio_col.measured_count),
                    WorkbookLocale::En => {
                        format!("Across {} measured rows", ratio_col.measured_count)
                    }
                },
                tone,
                target_sheet_id: Some(ctx.primary_sheet_id.to_string()),
            });
        }
    }

    if let Some(st_col) = ctx.status_col {
        if let Some((crit_token, crit_count)) = find_highest_risk_token(&st_col.value_counts) {
            let tone = if crit_count == 0 {
                Tone::Positive
            } else if is_critical_token(&crit_token) {
                Tone::Critical
            } else {
                Tone::Warning
            };
            kpi_cards.push(KpiCardSpec {
                label: format!("{} · {crit_token}", st_col.header),
                value: KpiValueSource::SheetCountIf {
                    sheet_id: ctx.primary_sheet_id.to_string(),
                    column: st_col.index,
                    criteria: crit_token,
                    cached_value: crit_count as f64,
                },
                format: ValueFormat::Integer,
                delta_note: match locale {
                    WorkbookLocale::Ko => {
                        format!("전체 {}개 상태 분류 중 우선 확인", st_col.distinct_count)
                    }
                    WorkbookLocale::En => {
                        format!("Priority bucket of {} statuses", st_col.distinct_count)
                    }
                },
                tone,
                target_sheet_id: Some(ctx.primary_sheet_id.to_string()),
            });
        }
    }

    let total_outliers: usize = ctx
        .primary_profiles
        .iter()
        .map(|p| p.stats.outlier_count)
        .sum();
    if kpi_cards.len() < 6 {
        kpi_cards.push(KpiCardSpec {
            label: locale
                .pick("Statistical Outliers", "통계 이상치 (IQR)")
                .to_string(),
            value: KpiValueSource::Static {
                value: CellValue::Integer(total_outliers as i64),
            },
            format: ValueFormat::Integer,
            delta_note: match locale {
                WorkbookLocale::Ko => {
                    if total_outliers == 0 {
                        String::from("1.5×IQR 기준 극단치 미검출")
                    } else {
                        String::from("1.5×IQR 기준 수치 이상치 자동 탐지")
                    }
                }
                WorkbookLocale::En => {
                    if total_outliers == 0 {
                        String::from("No 1.5×IQR extremes detected")
                    } else {
                        String::from("Auto-detected via 1.5×IQR rule")
                    }
                }
            },
            tone: if total_outliers == 0 {
                Tone::Positive
            } else {
                Tone::Warning
            },
            target_sheet_id: Some(ctx.profile_sheet_id.to_string()),
        });
    }

    kpi_cards
}

fn build_category_breakdown(
    raw: &RawTable,
    cat_profile: &ColumnProfile,
    primary_numeric: Option<&ColumnProfile>,
    primary_ratio: Option<&ColumnProfile>,
    locale: WorkbookLocale,
) -> (DetailSheetSpec, ChartSpec) {
    struct Bucket {
        count: usize,
        num_sum: f64,
        num_n: usize,
        ratio_sum: f64,
        ratio_n: usize,
    }

    let mut buckets: BTreeMap<String, Bucket> = BTreeMap::new();
    let mut total_rows = 0_usize;

    for row in &raw.rows {
        let key_raw = row.get(cat_profile.index).map(|s| s.trim()).unwrap_or("");
        let key = if key_raw.is_empty() || is_missing_token(key_raw) {
            locale.pick("Not Measured", "미측정").to_string()
        } else {
            key_raw.to_string()
        };
        let entry = buckets.entry(key).or_insert(Bucket {
            count: 0,
            num_sum: 0.0,
            num_n: 0,
            ratio_sum: 0.0,
            ratio_n: 0,
        });
        entry.count += 1;
        total_rows += 1;

        if let Some(nc) = primary_numeric {
            if let Some(s) = row.get(nc.index) {
                if let Some((v, _, _, _)) = parse_numeric_token(s.trim()) {
                    let nv = if nc.percent_scale_100 { v / 100.0 } else { v };
                    entry.num_sum += nv;
                    entry.num_n += 1;
                }
            }
        }
        if let Some(rc) = primary_ratio {
            if primary_numeric.is_none_or(|nc| nc.index != rc.index) {
                if let Some(s) = row.get(rc.index) {
                    if let Some((v, _, _, _)) = parse_numeric_token(s.trim()) {
                        let nv = if rc.percent_scale_100 { v / 100.0 } else { v };
                        entry.ratio_sum += nv;
                        entry.ratio_n += 1;
                    }
                }
            }
        }
    }

    let mut sorted: Vec<(String, Bucket)> = buckets.into_iter().collect();
    sorted.sort_by(|a, b| {
        if primary_numeric.is_some() {
            b.1.num_sum
                .total_cmp(&a.1.num_sum)
                .then_with(|| b.1.count.cmp(&a.1.count))
        } else {
            b.1.count.cmp(&a.1.count)
        }
    });

    let mut columns = vec![
        ColumnSpec {
            header: cat_profile.header.clone(),
            kind: ColumnKind::Text,
            min_width: Some(18.0),
            max_width: Some(36.0),
            wrap_text: false,
            total: ColumnTotal::Count,
        },
        ColumnSpec {
            header: locale.pick("Record Count", "건수").to_string(),
            kind: ColumnKind::Integer,
            min_width: None,
            max_width: None,
            wrap_text: false,
            total: ColumnTotal::Sum,
        },
        ColumnSpec {
            header: locale.pick("Share (%)", "점유율").to_string(),
            kind: ColumnKind::DataBar,
            min_width: Some(14.0),
            max_width: None,
            wrap_text: false,
            total: ColumnTotal::Sum,
        },
    ];

    let include_ratio_separately = primary_ratio
        .is_some_and(|rc| primary_numeric.is_none_or(|nc| nc.index != rc.index));

    if let Some(nc) = primary_numeric {
        let is_ratio = matches!(nc.kind, ColumnKind::Percent | ColumnKind::DataBar);
        columns.push(ColumnSpec {
            header: if is_ratio {
                format!("{} ({})", nc.header, locale.pick("Avg", "평균"))
            } else {
                format!("{} ({})", nc.header, locale.pick("Sum", "합계"))
            },
            kind: nc.kind,
            min_width: Some(16.0),
            max_width: None,
            wrap_text: false,
            total: if is_ratio {
                ColumnTotal::Average
            } else {
                ColumnTotal::Sum
            },
        });
        if !is_ratio {
            columns.push(ColumnSpec {
                header: format!("{} ({})", nc.header, locale.pick("Avg", "평균")),
                kind: if nc.kind == ColumnKind::CurrencyUsd {
                    ColumnKind::CurrencyUsd
                } else {
                    ColumnKind::Decimal
                },
                min_width: Some(15.0),
                max_width: None,
                wrap_text: false,
                total: ColumnTotal::Average,
            });
        }
    }
    if include_ratio_separately {
        if let Some(rc) = primary_ratio {
            columns.push(ColumnSpec {
                header: format!("{} ({})", rc.header, locale.pick("Avg", "평균")),
                kind: ColumnKind::DataBar,
                min_width: Some(16.0),
                max_width: None,
                wrap_text: false,
                total: ColumnTotal::Average,
            });
        }
    }

    let mut rows = Vec::with_capacity(sorted.len());
    let mut chart_categories = Vec::new();
    let mut chart_values = Vec::new();

    for (idx, (cat, b)) in sorted.iter().enumerate() {
        let share = if total_rows > 0 {
            b.count as f64 / total_rows as f64
        } else {
            0.0
        };
        let mut r = vec![
            CellValue::Text(cat.clone()),
            CellValue::Integer(b.count as i64),
            CellValue::Float(share),
        ];

        let mut chart_val = b.count as f64;
        if let Some(nc) = primary_numeric {
            let is_ratio = matches!(nc.kind, ColumnKind::Percent | ColumnKind::DataBar);
            if b.num_n == 0 {
                r.push(CellValue::NotMeasured);
                if !is_ratio {
                    r.push(CellValue::NotMeasured);
                }
            } else if is_ratio {
                let avg = b.num_sum / b.num_n as f64;
                r.push(CellValue::Float(avg));
                chart_val = avg;
            } else {
                r.push(if nc.kind == ColumnKind::Integer {
                    CellValue::Integer(b.num_sum.round() as i64)
                } else {
                    CellValue::Float(b.num_sum)
                });
                r.push(CellValue::Float(b.num_sum / b.num_n as f64));
                chart_val = b.num_sum;
            }
        }
        if include_ratio_separately {
            if b.ratio_n == 0 {
                r.push(CellValue::NotMeasured);
            } else {
                r.push(CellValue::Float(b.ratio_sum / b.ratio_n as f64));
            }
        }
        rows.push(r);

        if idx < 8 {
            chart_categories.push(cat.clone());
            chart_values.push(chart_val);
        }
    }

    let (chart_title, series_name, chart_fmt) = match primary_numeric {
        Some(nc) => {
            let is_ratio = matches!(nc.kind, ColumnKind::Percent | ColumnKind::DataBar);
            let title = match locale {
                WorkbookLocale::Ko => format!(
                    "{}별 {} {}",
                    cat_profile.header,
                    nc.header,
                    if is_ratio { "평균" } else { "합계" }
                ),
                WorkbookLocale::En => format!(
                    "{} by {} ({})",
                    nc.header,
                    cat_profile.header,
                    if is_ratio { "Average" } else { "Total" }
                ),
            };
            let fmt = match nc.kind {
                ColumnKind::CurrencyUsd => ValueFormat::CurrencyUsd,
                ColumnKind::Integer => ValueFormat::Integer,
                ColumnKind::Percent | ColumnKind::DataBar => ValueFormat::Percent,
                _ => ValueFormat::Decimal,
            };
            (title, nc.header.clone(), fmt)
        }
        None => (
            match locale {
                WorkbookLocale::Ko => format!("{}별 레코드 분포 (Top 8)", cat_profile.header),
                WorkbookLocale::En => {
                    format!("Record Distribution by {} (Top 8)", cat_profile.header)
                }
            },
            locale.pick("Records", "건수").to_string(),
            ValueFormat::Integer,
        ),
    };

    let chart = ChartSpec {
        title: chart_title,
        subtitle: None,
        kind: ChartKind::Column,
        categories: chart_categories,
        series: vec![ChartSeriesSpec {
            name: series_name,
            values: chart_values,
            color_hex: Some(String::from("#0F766E")),
        }],
        value_format: chart_fmt,
        show_data_labels: true,
    };

    let sheet = DetailSheetSpec {
        id: String::from("category_summary"),
        name: locale
            .pick("Category Summary", "범주별 집계")
            .to_string(),
        title: match locale {
            WorkbookLocale::Ko => format!("{} 기준 그룹별 집계", cat_profile.header),
            WorkbookLocale::En => format!("Aggregated Breakdown by {}", cat_profile.header),
        },
        description: locale
            .pick(
                "Grouped counts, share bars, and numeric rollups sorted by highest impact.",
                "주요 범주 기준으로 건수, 점유율(데이터 바), 핵심 수치 합계 및 평균을 자동 집계했습니다.",
            )
            .to_string(),
        category: SheetCategory::Operations,
        columns,
        rows,
        freeze_header: true,
        show_totals_row: true,
    };

    (sheet, chart)
}

fn build_distribution_doughnut(
    status_col: Option<&ColumnProfile>,
    category_col: Option<&ColumnProfile>,
    profiles: &[ColumnProfile],
    locale: WorkbookLocale,
) -> Option<ChartSpec> {
    let chosen = status_col.or_else(|| {
        profiles.iter().find(|p| {
            matches!(p.kind, ColumnKind::Text | ColumnKind::StatusBadge)
                && p.distinct_count >= 2
                && p.distinct_count <= 8
                && category_col.is_none_or(|c| c.index != p.index)
        })
    })?;

    let mut pairs: Vec<(String, usize)> = chosen
        .value_counts
        .iter()
        .map(|(k, &v)| (k.clone(), v))
        .collect();
    pairs.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    let mut categories = Vec::new();
    let mut values = Vec::new();
    let mut other_sum = 0_usize;

    for (idx, (label, count)) in pairs.into_iter().enumerate() {
        if idx < 5 {
            categories.push(label);
            values.push(count as f64);
        } else {
            other_sum += count;
        }
    }
    if other_sum > 0 {
        categories.push(locale.pick("Other", "기타").to_string());
        values.push(other_sum as f64);
    }

    if categories.len() < 2 {
        return None;
    }

    Some(ChartSpec {
        title: match locale {
            WorkbookLocale::Ko => format!("{} 구성 비중", chosen.header),
            WorkbookLocale::En => format!("{} Composition Share", chosen.header),
        },
        subtitle: None,
        kind: ChartKind::Doughnut,
        categories,
        series: vec![ChartSeriesSpec {
            name: chosen.header.clone(),
            values,
            color_hex: None,
        }],
        value_format: ValueFormat::Integer,
        show_data_labels: true,
    })
}

fn build_column_profile_sheet(
    profiles: &[ColumnProfile],
    locale: WorkbookLocale,
) -> DetailSheetSpec {
    let columns = vec![
        ColumnSpec {
            header: locale.pick("Column", "컬럼명").to_string(),
            kind: ColumnKind::Text,
            min_width: Some(20.0),
            max_width: Some(36.0),
            wrap_text: false,
            total: ColumnTotal::Count,
        },
        ColumnSpec {
            header: locale.pick("Inferred Type", "추론 타입").to_string(),
            kind: ColumnKind::StatusBadge,
            min_width: Some(15.0),
            max_width: None,
            wrap_text: false,
            total: ColumnTotal::None,
        },
        ColumnSpec {
            header: locale.pick("Measured", "측정 건수").to_string(),
            kind: ColumnKind::Integer,
            min_width: None,
            max_width: None,
            wrap_text: false,
            total: ColumnTotal::Sum,
        },
        ColumnSpec {
            header: locale.pick("Missing", "결측 · 미측정").to_string(),
            kind: ColumnKind::Integer,
            min_width: None,
            max_width: None,
            wrap_text: false,
            total: ColumnTotal::Sum,
        },
        ColumnSpec {
            header: locale.pick("Completeness", "완전성").to_string(),
            kind: ColumnKind::DataBar,
            min_width: Some(15.0),
            max_width: None,
            wrap_text: false,
            total: ColumnTotal::Average,
        },
        ColumnSpec {
            header: locale.pick("Distinct", "고유값 수").to_string(),
            kind: ColumnKind::Integer,
            min_width: None,
            max_width: None,
            wrap_text: false,
            total: ColumnTotal::None,
        },
        ColumnSpec {
            header: locale.pick("Min", "최솟값").to_string(),
            kind: ColumnKind::Decimal,
            min_width: None,
            max_width: None,
            wrap_text: false,
            total: ColumnTotal::None,
        },
        ColumnSpec {
            header: locale.pick("Mean", "평균").to_string(),
            kind: ColumnKind::Decimal,
            min_width: None,
            max_width: None,
            wrap_text: false,
            total: ColumnTotal::None,
        },
        ColumnSpec {
            header: locale.pick("Median", "중앙값").to_string(),
            kind: ColumnKind::Decimal,
            min_width: None,
            max_width: None,
            wrap_text: false,
            total: ColumnTotal::None,
        },
        ColumnSpec {
            header: locale.pick("Max", "최댓값").to_string(),
            kind: ColumnKind::Decimal,
            min_width: None,
            max_width: None,
            wrap_text: false,
            total: ColumnTotal::None,
        },
        ColumnSpec {
            header: locale.pick("Outliers (IQR)", "이상치 (IQR)").to_string(),
            kind: ColumnKind::Integer,
            min_width: None,
            max_width: None,
            wrap_text: false,
            total: ColumnTotal::Sum,
        },
    ];

    let rows = profiles
        .iter()
        .map(|p| {
            let total = p.measured_count + p.missing_count;
            let comp = if total > 0 {
                p.measured_count as f64 / total as f64
            } else {
                0.0
            };
            vec![
                CellValue::Text(p.header.clone()),
                CellValue::Text(column_kind_label(p.kind, locale).to_string()),
                CellValue::Integer(p.measured_count as i64),
                CellValue::Integer(p.missing_count as i64),
                CellValue::Float(comp),
                CellValue::Integer(p.distinct_count as i64),
                p.stats
                    .min
                    .map(CellValue::Float)
                    .unwrap_or(CellValue::NotMeasured),
                p.stats
                    .mean
                    .map(CellValue::Float)
                    .unwrap_or(CellValue::NotMeasured),
                p.stats
                    .median
                    .map(CellValue::Float)
                    .unwrap_or(CellValue::NotMeasured),
                p.stats
                    .max
                    .map(CellValue::Float)
                    .unwrap_or(CellValue::NotMeasured),
                CellValue::Integer(p.stats.outlier_count as i64),
            ]
        })
        .collect();

    DetailSheetSpec {
        id: String::from("column_profile"),
        name: locale
            .pick("Column Profile", "컬럼 통계 프로파일")
            .to_string(),
        title: locale
            .pick(
                "Automated Schema & Statistical Profile",
                "자동 스키마 · 통계 프로파일",
            )
            .to_string(),
        description: locale
            .pick(
                "Per-column completeness, inferred data type, summary statistics, and 1.5×IQR outlier counts.",
                "컬럼별 데이터 완전성, 자동 추론 타입, 기초 통계(최소·평균·중앙값·최대), 1.5×IQR 이상치 건수를 제공합니다.",
            )
            .to_string(),
        category: SheetCategory::Governance,
        columns,
        rows,
        freeze_header: true,
        show_totals_row: true,
    }
}

struct HighlightContext<'a> {
    raw: &'a RawTable,
    profiles: &'a [ColumnProfile],
    status_col: Option<&'a ColumnProfile>,
    category_col: Option<&'a ColumnProfile>,
    primary_sheet_id: &'a str,
    category_sheet_id: Option<&'a str>,
    profile_sheet_id: &'a str,
    locale: WorkbookLocale,
}

fn build_auto_highlights(ctx: &HighlightContext<'_>) -> Vec<HighlightItem> {
    let locale = ctx.locale;
    let mut items: Vec<HighlightItem> = Vec::new();

    if let Some(st) = ctx.status_col {
        if let Some((token, count)) = find_highest_risk_token(&st.value_counts) {
            if count > 0 && (is_critical_token(&token) || is_warning_token(&token)) {
                let ratio = if ctx.raw.rows.is_empty() {
                    0.0
                } else {
                    (count as f64 / ctx.raw.rows.len() as f64) * 100.0
                };
                items.push(HighlightItem {
                    severity: if is_critical_token(&token) {
                        Tone::Critical
                    } else {
                        Tone::Warning
                    },
                    category: st.header.clone(),
                    headline: match locale {
                        WorkbookLocale::Ko => {
                            format!("'{token}' 상태 레코드 {count}건 ({ratio:.1}%) 감지")
                        }
                        WorkbookLocale::En => {
                            format!("{count} records ({ratio:.1}%) flagged with status '{token}'")
                        }
                    },
                    detail: match locale {
                        WorkbookLocale::Ko => format!(
                            "전체 {}건 중 '{token}' 항목이 우선 검토 대상입니다.",
                            ctx.raw.rows.len()
                        ),
                        WorkbookLocale::En => format!(
                            "Out of {} rows, '{token}' items require priority triage.",
                            ctx.raw.rows.len()
                        ),
                    },
                    recommended_action: locale
                        .pick(
                            "Filter the detail sheet by this status token and assign owner follow-up.",
                            "상세 시트에서 해당 상태 값으로 필터링하여 우선 조치 담당자를 배정하세요.",
                        )
                        .to_string(),
                    target_sheet_id: Some(ctx.primary_sheet_id.to_string()),
                });
            }
        }
    }

    if let Some(outlier_col) = ctx
        .profiles
        .iter()
        .filter(|p| p.stats.outlier_count > 0)
        .max_by_key(|p| p.stats.outlier_count)
    {
        items.push(HighlightItem {
            severity: Tone::Warning,
            category: locale.pick("Anomaly", "이상치 탐지").to_string(),
            headline: match locale {
                WorkbookLocale::Ko => format!(
                    "'{}' 컬럼에서 통계 이상치 {}건 탐지 (1.5×IQR)",
                    outlier_col.header, outlier_col.stats.outlier_count
                ),
                WorkbookLocale::En => format!(
                    "{} statistical outliers detected in '{}' (1.5×IQR)",
                    outlier_col.stats.outlier_count, outlier_col.header
                ),
            },
            detail: match (outlier_col.stats.median, outlier_col.stats.max) {
                (Some(med), Some(mx)) => match locale {
                    WorkbookLocale::Ko => format!("중앙값 {med:.2} 대비 최대 관측치 {mx:.2} 기록"),
                    WorkbookLocale::En => format!("Peak value {mx:.2} vs median {med:.2}"),
                },
                _ => String::new(),
            },
            recommended_action: locale
                .pick(
                    "Inspect extreme values in the detail sheet to separate real incidents from measurement spikes.",
                    "상세 시트에서 상위 극단값을 정렬해 실제 이상 이벤트인지 계측 스파이크인지 검증하세요.",
                )
                .to_string(),
            target_sheet_id: Some(ctx.profile_sheet_id.to_string()),
        });
    }

    if let Some(missing_col) = ctx
        .profiles
        .iter()
        .filter(|p| {
            let total = p.measured_count + p.missing_count;
            total > 0 && (p.missing_count as f64 / total as f64) >= 0.10
        })
        .max_by_key(|p| p.missing_count)
    {
        let total = missing_col.measured_count + missing_col.missing_count;
        let miss_pct = (missing_col.missing_count as f64 / total.max(1) as f64) * 100.0;
        items.push(HighlightItem {
            severity: if miss_pct >= 30.0 {
                Tone::Critical
            } else {
                Tone::Warning
            },
            category: locale.pick("Data Quality", "데이터 품질").to_string(),
            headline: match locale {
                WorkbookLocale::Ko => format!(
                    "'{}' 컬럼 결측·미측정 {miss_pct:.1}% ({}건)",
                    missing_col.header, missing_col.missing_count
                ),
                WorkbookLocale::En => format!(
                    "'{}' has {miss_pct:.1}% missing/unmeasured cells ({} rows)",
                    missing_col.header, missing_col.missing_count
                ),
            },
            detail: locale
                .pick(
                    "Unmeasured cells are preserved explicitly as Not Measured and never substituted with 0.",
                    "결측·미측정 셀은 0으로 대체하지 않고 '미측정'으로 정직하게 보존되었습니다.",
                )
                .to_string(),
            recommended_action: locale
                .pick(
                    "Verify upstream collector coverage before using this field for automated thresholds.",
                    "해당 컬럼을 자동 임계치 판단에 활용하기 전 원천 수집기 커버리지를 점검하세요.",
                )
                .to_string(),
            target_sheet_id: Some(ctx.profile_sheet_id.to_string()),
        });
    }

    if let Some(cat) = ctx.category_col {
        if let Some((top_val, &top_cnt)) = cat.value_counts.iter().max_by_key(|(_, &c)| c) {
            let share = if cat.measured_count > 0 {
                (top_cnt as f64 / cat.measured_count as f64) * 100.0
            } else {
                0.0
            };
            if share >= 40.0 {
                items.push(HighlightItem {
                    severity: Tone::Info,
                    category: locale.pick("Concentration", "분포 집중도").to_string(),
                    headline: match locale {
                        WorkbookLocale::Ko => {
                            format!("{} '{top_val}' 비중 {share:.1}% ({top_cnt}건)", cat.header)
                        }
                        WorkbookLocale::En => {
                            format!(
                                "{} '{top_val}' accounts for {share:.1}% ({top_cnt} rows)",
                                cat.header
                            )
                        }
                    },
                    detail: match locale {
                        WorkbookLocale::Ko => format!(
                            "총 {}개 범주 중 단일 항목에 레코드가 집중되어 있습니다.",
                            cat.distinct_count
                        ),
                        WorkbookLocale::En => {
                            format!("Highest share across {} distinct values.", cat.distinct_count)
                        }
                    },
                    recommended_action: locale
                        .pick(
                            "Review the Category Summary sheet to inspect subgroup averages and totals.",
                            "범주별 집계 시트에서 상위 그룹의 수치 합계와 평균 편차를 확인하세요.",
                        )
                        .to_string(),
                    target_sheet_id: ctx
                        .category_sheet_id
                        .map(ToString::to_string)
                        .or_else(|| Some(ctx.primary_sheet_id.to_string())),
                });
            }
        }
    }

    if items.is_empty() {
        items.push(HighlightItem {
            severity: Tone::Positive,
            category: locale.pick("Baseline", "품질 기준").to_string(),
            headline: locale
                .pick(
                    "Dataset passed automated completeness and IQR baseline checks",
                    "데이터 완전성 및 1.5×IQR 기초 이상치 점검을 정상 통과했습니다",
                )
                .to_string(),
            detail: match locale {
                WorkbookLocale::Ko => format!(
                    "총 {}행 · {}개 컬럼에서 주요 결측(>10%) 또는 극단 이상치가 발견되지 않았습니다.",
                    ctx.raw.rows.len(),
                    ctx.profiles.len()
                ),
                WorkbookLocale::En => format!(
                    "No material missingness (>10%) or extreme outliers found across {} rows and {} columns.",
                    ctx.raw.rows.len(),
                    ctx.profiles.len()
                ),
            },
            recommended_action: locale
                .pick(
                    "Use Detail & Column Profile tabs for filter-driven deep dives.",
                    "상세 데이터 및 컬럼 통계 프로파일 시트의 필터를 활용해 세부 분석을 진행하세요.",
                )
                .to_string(),
            target_sheet_id: Some(ctx.profile_sheet_id.to_string()),
        });
    }

    items.truncate(5);
    items
}

struct NarrativeContext<'a> {
    opts: &'a AnalyzeOptions,
    table_count: usize,
    total_rows: usize,
    primary_cols: usize,
    completeness: f64,
    total_outliers: usize,
    primary_numeric: Option<&'a ColumnProfile>,
    status_col: Option<&'a ColumnProfile>,
}

fn build_executive_narrative(ctx: &NarrativeContext<'_>) -> String {
    let comp_pct = ctx.completeness * 100.0;
    let metric_note = match ctx.primary_numeric {
        Some(nc) => match (ctx.opts.locale, nc.kind, nc.stats.sum, nc.stats.mean) {
            (WorkbookLocale::Ko, ColumnKind::CurrencyUsd, Some(sum), _) => {
                format!(" 핵심 금액 지표 '{}' 합계는 ${sum:.2}입니다.", nc.header)
            }
            (WorkbookLocale::Ko, ColumnKind::Percent | ColumnKind::DataBar, _, Some(avg)) => {
                format!(
                    " 핵심 비율 지표 '{}' 평균은 {:.1}%입니다.",
                    nc.header,
                    avg * 100.0
                )
            }
            (WorkbookLocale::Ko, _, Some(sum), _) => {
                format!(" 핵심 수치 지표 '{}' 합계는 {sum:.1}입니다.", nc.header)
            }
            (WorkbookLocale::En, ColumnKind::CurrencyUsd, Some(sum), _) => {
                format!(" Primary cost metric '{}' totals ${sum:.2}.", nc.header)
            }
            (WorkbookLocale::En, ColumnKind::Percent | ColumnKind::DataBar, _, Some(avg)) => {
                format!(
                    " Primary ratio metric '{}' averages {:.1}%.",
                    nc.header,
                    avg * 100.0
                )
            }
            (WorkbookLocale::En, _, Some(sum), _) => {
                format!(" Primary numeric metric '{}' totals {sum:.1}.", nc.header)
            }
            _ => String::new(),
        },
        None => String::new(),
    };

    let status_note = ctx
        .status_col
        .and_then(|st| find_highest_risk_token(&st.value_counts))
        .map(|(tok, cnt)| match ctx.opts.locale {
            WorkbookLocale::Ko => format!(" 우선 검토 상태 '{tok}' 항목은 {cnt}건입니다."),
            WorkbookLocale::En => format!(" Priority status '{tok}' accounts for {cnt} row(s)."),
        })
        .unwrap_or_default();

    match ctx.opts.locale {
        WorkbookLocale::Ko => format!(
            "입력 데이터({})에서 {}개 테이블(총 {}행, 대표 {}개 컬럼)을 자동 프로파일링했습니다. 전체 데이터 완전성은 {comp_pct:.1}%이며 1.5×IQR 기준 수치 이상치는 {}건 탐지되었습니다.{metric_note}{status_note} 모든 결측·미측정 셀은 0으로 대체하지 않고 원본 상태를 정직하게 보존합니다.",
            ctx.opts.source_name,
            ctx.table_count,
            ctx.total_rows,
            ctx.primary_cols,
            ctx.total_outliers
        ),
        WorkbookLocale::En => format!(
            "Automatically profiled {} table(s) ({} total rows, {} primary columns) from '{}'. Overall data completeness is {comp_pct:.1}% with {} statistical outlier(s) flagged via the 1.5×IQR rule.{metric_note}{status_note} Unmeasured or blank numeric cells are preserved explicitly as Not Measured rather than substituted with zero.",
            ctx.table_count,
            ctx.total_rows,
            ctx.primary_cols,
            ctx.opts.source_name,
            ctx.total_outliers
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render_xlsx_bytes;
    use parse::parse_rfc4180_records;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    #[test]
    fn analyzes_csv_into_executive_workbook_with_summary_breakdown_and_profile() -> TestResult {
        let csv = "\
subscription,region,status,monthly_cost_usd,availability_pct,incidents
sub-prod-kr,koreacentral,정상,18420.50,99.95,0
sub-prod-jp,japaneast,주의,12150.00,99.10,2
sub-staging-kr,koreacentral,정상,3420.25,99.80,0
sub-edge-kr,koreacentral,치명,9840.00,94.20,5
sub-data-us,eastus,정상,22100.00,99.98,0
sub-ai-kr,koreacentral,치명,48900.00,91.50,7
sub-dev-kr,koreacentral,정상,Not Measured,99.90,0
";
        let opts = AnalyzeOptions {
            source_name: String::from("azure-subscription-health.csv"),
            format: InputFormat::Auto,
            locale: WorkbookLocale::Ko,
            generated_at: String::from("2026-12-15T10:00:00Z"),
            ..AnalyzeOptions::default()
        };

        let spec = analyze_bytes_to_workbook_spec(csv.as_bytes(), &opts)?;
        assert!(
            spec.sheets.len() >= 3,
            "expected records + category + profile sheets"
        );
        assert!(spec.summary.kpi_cards.len() >= 4);
        assert!(!spec.summary.charts.is_empty());
        assert!(!spec.summary.highlights.is_empty());

        let records = &spec.sheets[0];
        assert_eq!(records.columns[3].kind, ColumnKind::CurrencyUsd);
        assert_eq!(records.columns[4].kind, ColumnKind::DataBar);
        assert_eq!(records.rows[6][3], CellValue::NotMeasured);

        let rendered = render_xlsx_bytes(&spec)?;
        assert!(rendered.bytes.starts_with(b"PK\x03\x04"));
        assert_eq!(rendered.sheet_names[0], "Summary");
        Ok(())
    }

    #[test]
    fn analyzes_multi_table_json_into_multiple_detail_sheets() -> TestResult {
        let json = r#"{
            "subscriptions": [
                {"name": "prod-core", "region": "koreacentral", "cost_usd": 14200, "sla_pct": 99.95, "status": "Healthy"},
                {"name": "prod-edge", "region": "eastus", "cost_usd": 8400, "sla_pct": 98.40, "status": "Warning"}
            ],
            "security_findings": [
                {"rule": "nsg-ssh", "severity": "Critical", "count": 2},
                {"rule": "kv-purge", "severity": "High", "count": 4}
            ]
        }"#;
        let opts = AnalyzeOptions {
            source_name: String::from("ops-snapshot.json"),
            format: InputFormat::Json,
            locale: WorkbookLocale::En,
            generated_at: String::from("2026-12-15T10:00:00Z"),
            ..AnalyzeOptions::default()
        };

        let spec = analyze_bytes_to_workbook_spec(json.as_bytes(), &opts)?;
        assert!(spec.sheets.len() >= 3);
        let names: Vec<&str> = spec.sheets.iter().map(|s| s.name.as_str()).collect();
        assert!(names.contains(&"Subscriptions"));
        assert!(names.contains(&"Security Findings"));

        let rendered = render_xlsx_bytes(&spec)?;
        assert!(rendered.bytes.starts_with(b"PK\x03\x04"));
        Ok(())
    }

    #[test]
    fn analyzes_jsonl_and_preserves_quoted_csv_fields() -> TestResult {
        let jsonl = "{\"svc\":\"api\",\"latency_ms\":120,\"status\":\"OK\"}\n\
                     {\"svc\":\"db\",\"latency_ms\":850,\"status\":\"Critical\"}\n";
        let opts = AnalyzeOptions {
            source_name: String::from("telemetry.jsonl"),
            format: InputFormat::Auto,
            locale: WorkbookLocale::En,
            generated_at: String::from("2026-12-15T10:00:00Z"),
            ..AnalyzeOptions::default()
        };
        let spec = analyze_bytes_to_workbook_spec(jsonl.as_bytes(), &opts)?;
        assert_eq!(spec.sheets[0].rows.len(), 2);

        let quoted_csv =
            "name,note,score\n\"alpha, inc\",\"quoted \"\"val\"\"\",92\n\"beta\",\"ok\",84\n";
        let recs = parse_rfc4180_records(quoted_csv, b',');
        assert_eq!(recs.len(), 3);
        assert_eq!(recs[1][0], "alpha, inc");
        assert_eq!(recs[1][1], "quoted \"val\"");
        Ok(())
    }

    #[test]
    fn auto_routes_fdai_log_cli_summary_json_to_forensics_workbook() -> TestResult {
        let json = r#"{
            "schema": "fdai.log_cli_summary.v1",
            "generated_at_utc": "2026-12-15T04:00:00Z",
            "tool_version": "0.1.0",
            "privacy_boundary": "zero_pii_pseudonymized",
            "raw_file_persisted": false,
            "files_scanned": 2,
            "total_rows_seen": 50000,
            "in_window_rows": 12000,
            "planes_detected": ["entra", "m365"],
            "signals_emitted": 4,
            "max_score_x100": 7800,
            "category_counts": { "aitm_session_hijack": 3, "impossible_travel": 1 },
            "ap16_killchain_detected": true,
            "shared_ip_bridges": 1,
            "shared_actor_bridges": 1,
            "top_pseudonymized_actors": [
                { "actor_hmac": "actor_1122334455667788", "hit_count": 4, "planes": ["entra", "m365"] }
            ],
            "remediation_checklist": ["Revoke active sessions for actor_1122334455667788"]
        }"#;
        let opts = AnalyzeOptions {
            source_name: String::from("log-summary.json"),
            format: InputFormat::Auto,
            locale: WorkbookLocale::Ko,
            generated_at: String::from("2026-12-15T04:05:00Z"),
            ..AnalyzeOptions::default()
        };
        let spec = analyze_bytes_to_workbook_spec(json.as_bytes(), &opts)?;
        assert!(spec.sheets.iter().any(|s| s.id == "categories"));
        assert!(spec.sheets.iter().any(|s| s.id == "top_actors"));
        assert!(spec.sheets.iter().any(|s| s.id == "remediation"));
        let rendered = render_xlsx_bytes(&spec)?;
        assert!(rendered.bytes.starts_with(b"PK\x03\x04"));
        Ok(())
    }
}
