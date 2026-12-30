// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![forbid(unsafe_code)]
#![deny(clippy::all)]

//! Dedicated executive Excel (`.xlsx`) workbook builder for FDAI Streaming Security Log Analyzer
//! (`fdai-log`) outputs (`fdai.log_cli_summary.v1` JSON and optional forensic timeline rows).
//!
//! Designed with zero crate coupling to `tools_rs/fdai-log` or `fdai-domain-core` so that:
//! - `fdaictl analyze <summary.json> --out <report.xlsx>` can render Zero-PII log summaries immediately.
//! - `fdai-log analyze --report-xlsx <path>` can call [`build_log_forensics_workbook_spec`] directly
//!   with both the summary and the local forensic timeline once integrated.
//! - Console Web (`/chat` CLI summary attachments) can offer one-click Executive `.xlsx` downloads
//!   while preserving the strict Zero-PII outbound boundary.

mod glossary;
mod sp_secret_sheet;

use std::collections::BTreeMap;

use fdai_contracts::digest::sha256_hex_raw;
use fdai_contracts::xlsx_workbook::{
    CellValue, ChartKind, ChartSeriesSpec, ChartSpec, ColumnKind, ColumnSpec, ColumnTotal,
    DetailSheetSpec, HighlightItem, KpiCardSpec, KpiValueSource, MeasurementState, SheetCategory,
    SummarySpec, Tone, ValueFormat, WorkbookLocale, WorkbookMeta, WorkbookSpec,
    XLSX_WORKBOOK_SPEC_SCHEMA_VERSION,
};
use serde::{Deserialize, Serialize};

use self::glossary::{
    build_glossary_sheet, describe_category, describe_plane_metric, describe_scan_field,
};
use self::sp_secret_sheet::build_sp_secret_tracking_sheet;
pub use self::sp_secret_sheet::LogSpSecretTrackingInput;
use crate::{render_xlsx_bytes, XlsxExportError};

/// Canonical schema identifier emitted by `fdai-log analyze --summary-json`.
pub const LOG_CLI_SUMMARY_SCHEMA_V1: &str = "fdai.log_cli_summary.v1";

/// Default upper bound for forensic timeline rows embedded into a single Excel sheet.
pub const DEFAULT_MAX_TIMELINE_ROWS: usize = 5_000;

/// Mirror DTO of `fdai-log`'s `CustomLogSummary` (`#[serde(default)]` for forward compatibility).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LogCustomSummaryInput {
    pub rows_evaluated: u64,
    pub error_rows: u64,
    pub warning_rows: u64,
    pub threat_matched_rows: u64,
    pub threat_rule_hits: BTreeMap<String, u64>,
}

/// Mirror DTO of `fdai-log`'s `PseudonymizedActorHit`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LogPseudonymizedActorInput {
    pub actor_hmac: String,
    pub hit_count: u64,
    pub planes: Vec<String>,
}

/// Mirror DTO of `fdai-log`'s `TimeBucketStats`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LogTimeBucketStatsInput {
    pub total_rows: u64,
    pub benign_noise_rows: u64,
    pub anomaly_candidate_rows: u64,
    pub planes: BTreeMap<String, u64>,
    pub hints: BTreeMap<String, u64>,
}

/// Mirror DTO of `fdai-log`'s `ZeroPiiCliLogSummary` (`fdai.log_cli_summary.v1`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LogCliSummaryInput {
    pub schema: String,
    pub generated_at_utc: String,
    pub tool_version: String,
    pub privacy_boundary: String,
    pub raw_file_persisted: bool,
    pub from_utc: Option<String>,
    pub to_utc: Option<String>,
    pub buffer_hours: u32,
    pub files_scanned: usize,
    pub total_rows_seen: u64,
    pub in_window_rows: u64,
    pub prewarm_rows: u64,
    pub skipped_out_of_window_rows: u64,
    pub malformed_rows: u64,
    pub elapsed_ms: u64,
    pub planes_detected: Vec<String>,
    pub signals_emitted: usize,
    pub max_score_x100: u32,
    pub category_counts: BTreeMap<String, usize>,
    pub daily_summary: BTreeMap<String, LogTimeBucketStatsInput>,
    pub entra_metrics: BTreeMap<String, u64>,
    pub m365_metrics: BTreeMap<String, u64>,
    pub arm_metrics: BTreeMap<String, u64>,
    pub custom_summary: Option<LogCustomSummaryInput>,
    pub ap16_killchain_detected: bool,
    pub shared_ip_bridges: usize,
    pub shared_actor_bridges: usize,
    pub extended_148_findings_count: usize,
    pub bitemporal_edges_count: usize,
    pub top_pseudonymized_actors: Vec<LogPseudonymizedActorInput>,
    #[serde(default)]
    pub sp_secret_tracking: Vec<LogSpSecretTrackingInput>,
    pub remediation_checklist: Vec<String>,
}

/// Optional chronological forensic timeline row (1:1 compatible with `ForensicEvidenceItem`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LogForensicTimelineRow {
    pub timestamp_utc: String,
    pub plane: String,
    pub severity: String,
    pub category: String,
    pub score_x100: u32,
    pub actor: String,
    pub ip_address: String,
    pub country: String,
    pub app_or_workload: String,
    pub target_resource: String,
    pub source_location: String,
    pub detail: String,
}

/// Rendering options for [`build_log_forensics_workbook_spec`].
#[derive(Clone, Debug)]
pub struct LogForensicsXlsxOptions {
    pub locale: WorkbookLocale,
    /// When `false` (default), enforces Zero-PII validation (blocks raw email/UPN/IPv4/IPv6).
    /// When `true`, explicitly marks the workbook as an offline-only local forensic artifact.
    pub local_ioc_detail: bool,
    /// Optional forensic timeline rows (for direct `fdai-log --report-xlsx` invocations).
    pub timeline_rows: Vec<LogForensicTimelineRow>,
    pub max_timeline_rows: usize,
    pub title_override: Option<String>,
    pub subtitle_override: Option<String>,
    pub scope_override: Option<String>,
    pub window_override: Option<String>,
    pub source_digest: Option<String>,
}

impl Default for LogForensicsXlsxOptions {
    fn default() -> Self {
        Self {
            locale: WorkbookLocale::Ko,
            local_ioc_detail: false,
            timeline_rows: Vec::new(),
            max_timeline_rows: DEFAULT_MAX_TIMELINE_ROWS,
            title_override: None,
            subtitle_override: None,
            scope_override: None,
            window_override: None,
            source_digest: None,
        }
    }
}

/// Returns `true` when `raw` is a JSON object declaring `"schema": "fdai.log_cli_summary.v1"`.
#[must_use]
pub fn is_log_cli_summary_json(raw: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(raw) else {
        return false;
    };
    let trimmed = text.strip_prefix('\u{feff}').unwrap_or(text).trim();
    if !trimmed.starts_with('{') || !trimmed.contains(LOG_CLI_SUMMARY_SCHEMA_V1) {
        return false;
    }
    serde_json::from_str::<serde_json::Value>(trimmed)
        .ok()
        .and_then(|v| v.get("schema").and_then(serde_json::Value::as_str).map(str::to_owned))
        .is_some_and(|schema| schema == LOG_CLI_SUMMARY_SCHEMA_V1)
}

/// Parses raw `fdai.log_cli_summary.v1` JSON bytes into a validated [`WorkbookSpec`].
pub fn parse_log_cli_summary_json_to_workbook_spec(
    raw: &[u8],
    opts: &LogForensicsXlsxOptions,
) -> Result<WorkbookSpec, XlsxExportError> {
    let text = std::str::from_utf8(raw).map_err(|err| {
        XlsxExportError::Validation(format!("log summary JSON must be valid UTF-8: {err}"))
    })?;
    let trimmed = text.strip_prefix('\u{feff}').unwrap_or(text).trim();
    let summary: LogCliSummaryInput = serde_json::from_str(trimmed).map_err(|err| {
        XlsxExportError::Validation(format!("failed to parse fdai.log_cli_summary.v1 JSON: {err}"))
    })?;
    if summary.schema != LOG_CLI_SUMMARY_SCHEMA_V1 {
        return Err(XlsxExportError::Validation(format!(
            "unexpected log summary schema '{}' (expected '{}')",
            summary.schema, LOG_CLI_SUMMARY_SCHEMA_V1
        )));
    }

    let mut effective_opts = opts.clone();
    if effective_opts.source_digest.is_none() {
        effective_opts.source_digest = Some(format!("sha256:{}", sha256_hex_raw(raw)));
    }
    build_log_forensics_workbook_spec(&summary, &effective_opts)
}

/// Renders raw `fdai.log_cli_summary.v1` JSON bytes directly to `.xlsx` bytes.
pub fn render_log_cli_summary_json_to_xlsx(
    raw: &[u8],
    opts: &LogForensicsXlsxOptions,
) -> Result<(WorkbookSpec, Vec<u8>), XlsxExportError> {
    let spec = parse_log_cli_summary_json_to_workbook_spec(raw, opts)?;
    let rendered = render_xlsx_bytes(&spec)?;
    Ok((spec, rendered.bytes))
}

/// Builds an executive [`WorkbookSpec`] from a [`LogCliSummaryInput`] and optional timeline rows.
pub fn build_log_forensics_workbook_spec(
    summary: &LogCliSummaryInput,
    opts: &LogForensicsXlsxOptions,
) -> Result<WorkbookSpec, XlsxExportError> {
    if !opts.local_ioc_detail {
        enforce_zero_pii_boundary(summary, &opts.timeline_rows)?;
    }

    let locale = opts.locale;
    let mut detail_sheets: Vec<DetailSheetSpec> = Vec::new();

    if !summary.category_counts.is_empty() {
        detail_sheets.push(build_categories_sheet(summary, locale));
    }
    if !summary.daily_summary.is_empty() {
        detail_sheets.push(build_daily_anomalies_sheet(summary, locale));
    }
    if let Some(sheet) = build_plane_metrics_sheet(summary, locale) {
        detail_sheets.push(sheet);
    }
    if !summary.top_pseudonymized_actors.is_empty() {
        detail_sheets.push(build_actors_sheet(summary, opts.local_ioc_detail, locale));
    }
    if !summary.remediation_checklist.is_empty() {
        detail_sheets.push(build_remediation_sheet(summary, locale));
    }
    if !summary.sp_secret_tracking.is_empty() {
        detail_sheets.push(build_sp_secret_tracking_sheet(
            &summary.sp_secret_tracking,
            opts.local_ioc_detail,
            locale,
        ));
    }
    if !opts.timeline_rows.is_empty() {
        detail_sheets.push(build_timeline_sheet(
            &opts.timeline_rows,
            opts.max_timeline_rows.max(1),
            opts.local_ioc_detail,
            locale,
        ));
    }
    detail_sheets.push(build_scan_overview_sheet(summary, opts.local_ioc_detail, locale));
    detail_sheets.push(build_glossary_sheet(summary, locale));

    let kpi_cards = build_kpi_cards(summary, &detail_sheets, locale);
    let charts = build_charts(summary, locale);
    let highlights = build_highlights(summary, opts.local_ioc_detail, locale);

    let window_text = opts.window_override.clone().unwrap_or_else(|| {
        format!(
            "{} ~ {} (buffer {}h)",
            summary.from_utc.as_deref().unwrap_or("ALL"),
            summary.to_utc.as_deref().unwrap_or("ALL"),
            summary.buffer_hours
        )
    });
    let planes_text = if summary.planes_detected.is_empty() {
        locale.pick("Unclassified", "미분류").to_string()
    } else {
        summary.planes_detected.join(", ")
    };
    let privacy_tag = if opts.local_ioc_detail {
        locale.pick(
            "OFFLINE ONLY · Raw IOCs Included (DO NOT Upload)",
            "오프라인 전용 · 원시 IOC 포함 (외부 업로드 금지)",
        )
    } else {
        locale.pick("Zero-PII Pseudonymized", "Zero-PII 가명화 경계")
    };
    let scope_text = opts
        .scope_override
        .clone()
        .unwrap_or_else(|| format!("{planes_text} | {privacy_tag}"));
    let title = opts.title_override.clone().unwrap_or_else(|| {
        locale
            .pick(
                "FDAI Security Log Forensics Report",
                "FDAI 보안 로그 포렌식 분석 보고서",
            )
            .to_string()
    });
    let subtitle = opts.subtitle_override.clone().unwrap_or_else(|| {
        if opts.local_ioc_detail {
            locale
                .pick(
                    "Local offline forensic workbook (raw IOCs included — keep inside tenant boundary)",
                    "오프라인 로컬 포렌식 보고서 (원시 IOC 포함 — 외부 공유·업로드 금지)",
                )
                .to_string()
        } else {
            locale
                .pick(
                    "Zero-PII streaming log analysis summary across Entra ID, M365, ARM, and custom planes",
                    "Entra ID · M365 · ARM · 커스텀 로그 스트리밍 분석 (Zero-PII 가명화 기준)",
                )
                .to_string()
        }
    });

    let measurement_state = if summary.total_rows_seen == 0 {
        MeasurementState::NotMeasured
    } else if summary.malformed_rows > 0 {
        MeasurementState::Partial
    } else {
        MeasurementState::Measured
    };

    let generated_at = if summary.generated_at_utc.trim().is_empty() {
        String::from("1970-01-01T00:00:00Z")
    } else {
        summary.generated_at_utc.clone()
    };

    let executive_narrative = build_executive_narrative(summary, opts.local_ioc_detail, locale);

    let spec = WorkbookSpec {
        schema_version: String::from(XLSX_WORKBOOK_SPEC_SCHEMA_VERSION),
        meta: WorkbookMeta {
            title,
            subtitle,
            organization: String::from("FDAI Autonomous Cloud Operations"),
            locale,
            window: window_text,
            scope: scope_text,
            generated_at,
            measurement_state,
            report_id: Some(format!(
                "fdai-log-{}",
                if summary.tool_version.trim().is_empty() {
                    "v1"
                } else {
                    summary.tool_version.trim()
                }
            )),
            source_digest: opts.source_digest.clone(),
        },
        summary: SummarySpec {
            sheet_name: Some(String::from("Summary")),
            executive_narrative,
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

fn build_kpi_cards(
    summary: &LogCliSummaryInput,
    sheets: &[DetailSheetSpec],
    locale: WorkbookLocale,
) -> Vec<KpiCardSpec> {
    let has_sheet = |id: &str| sheets.iter().any(|s| s.id == id);

    let signals_value = if has_sheet("categories") {
        let sum: usize = summary.category_counts.values().copied().sum();
        KpiValueSource::SheetSum {
            sheet_id: String::from("categories"),
            column: 1,
            cached_value: sum as f64,
        }
    } else {
        KpiValueSource::Static {
            value: CellValue::Integer(summary.signals_emitted as i64),
        }
    };
    let signals_tone = if summary.signals_emitted == 0 {
        Tone::Positive
    } else if summary.max_score_x100 >= 7_000 || summary.ap16_killchain_detected {
        Tone::Critical
    } else {
        Tone::Warning
    };

    let peak_score = f64::from(summary.max_score_x100) / 100.0;
    let score_tone = if summary.max_score_x100 >= 7_500 {
        Tone::Critical
    } else if summary.max_score_x100 >= 4_000 {
        Tone::Warning
    } else if summary.total_rows_seen == 0 {
        Tone::Neutral
    } else {
        Tone::Positive
    };

    let killchain_label = if summary.ap16_killchain_detected {
        locale.pick("DETECTED", "탐지됨")
    } else {
        locale.pick("Not Detected", "미탐지")
    };
    let killchain_tone = if summary.ap16_killchain_detected {
        Tone::Critical
    } else if summary.shared_ip_bridges > 0 || summary.shared_actor_bridges > 0 {
        Tone::Warning
    } else {
        Tone::Positive
    };

    let daily_anomaly_total: u64 = summary
        .daily_summary
        .values()
        .map(|b| b.anomaly_candidate_rows)
        .sum();
    let daily_anomaly_source = if has_sheet("daily_anomalies") {
        KpiValueSource::SheetSum {
            sheet_id: String::from("daily_anomalies"),
            column: 3,
            cached_value: daily_anomaly_total as f64,
        }
    } else {
        KpiValueSource::Static {
            value: CellValue::Integer(daily_anomaly_total as i64),
        }
    };

    let actors_source = if has_sheet("top_actors") {
        KpiValueSource::SheetCount {
            sheet_id: String::from("top_actors"),
            column: 0,
            cached_value: summary.top_pseudonymized_actors.len() as f64,
        }
    } else {
        KpiValueSource::Static {
            value: CellValue::Integer(summary.top_pseudonymized_actors.len() as i64),
        }
    };

    vec![
        KpiCardSpec {
            label: locale
                .pick("Security Signals", "탐지 보안 신호")
                .to_string(),
            value: signals_value,
            format: ValueFormat::Integer,
            delta_note: if locale == WorkbookLocale::Ko {
                format!(
                    "윈도우 행 {} / 전체 {} · 파일 {}건",
                    summary.in_window_rows, summary.total_rows_seen, summary.files_scanned
                )
            } else {
                format!(
                    "{} in-window / {} total rows · {} files",
                    summary.in_window_rows, summary.total_rows_seen, summary.files_scanned
                )
            },
            tone: signals_tone,
            target_sheet_id: has_sheet("categories").then(|| String::from("categories")),
        },
        KpiCardSpec {
            label: locale
                .pick("Peak Risk Score", "최고 위험 점수")
                .to_string(),
            value: if summary.total_rows_seen == 0 {
                KpiValueSource::Static {
                    value: CellValue::NotMeasured,
                }
            } else {
                KpiValueSource::Static {
                    value: CellValue::Float(peak_score),
                }
            },
            format: if summary.total_rows_seen == 0 {
                ValueFormat::NotMeasured
            } else {
                ValueFormat::Decimal
            },
            delta_note: if locale == WorkbookLocale::Ko {
                format!(
                    "확장 148 탐지 {}건 · Bitemporal 엣지 {}건",
                    summary.extended_148_findings_count, summary.bitemporal_edges_count
                )
            } else {
                format!(
                    "{} extended-148 findings · {} bitemporal edges",
                    summary.extended_148_findings_count, summary.bitemporal_edges_count
                )
            },
            tone: score_tone,
            target_sheet_id: has_sheet("plane_metrics").then(|| String::from("plane_metrics")),
        },
        KpiCardSpec {
            label: locale
                .pick("Cross-Plane Kill-Chain (AP-16)", "교차 킬체인 (AP-16)")
                .to_string(),
            value: KpiValueSource::Static {
                value: CellValue::text(killchain_label),
            },
            format: ValueFormat::Text,
            delta_note: if locale == WorkbookLocale::Ko {
                format!(
                    "공유 IP 브릿지 {}건 · 공유 행위자 {}건",
                    summary.shared_ip_bridges, summary.shared_actor_bridges
                )
            } else {
                format!(
                    "{} shared IP bridges · {} shared actor bridges",
                    summary.shared_ip_bridges, summary.shared_actor_bridges
                )
            },
            tone: killchain_tone,
            target_sheet_id: has_sheet("remediation").then(|| String::from("remediation")),
        },
        KpiCardSpec {
            label: locale
                .pick("Daily Anomaly Candidates", "일별 이상 후보 행")
                .to_string(),
            value: daily_anomaly_source,
            format: ValueFormat::Integer,
            delta_note: if locale == WorkbookLocale::Ko {
                format!(
                    "{}일 관측 · Pre-warm {}행 · 오류 {}행",
                    summary.daily_summary.len(),
                    summary.prewarm_rows,
                    summary.malformed_rows
                )
            } else {
                format!(
                    "{} day(s) observed · {} pre-warm · {} malformed",
                    summary.daily_summary.len(),
                    summary.prewarm_rows,
                    summary.malformed_rows
                )
            },
            tone: if daily_anomaly_total > 0 {
                Tone::Warning
            } else {
                Tone::Info
            },
            target_sheet_id: has_sheet("daily_anomalies").then(|| String::from("daily_anomalies")),
        },
        KpiCardSpec {
            label: locale
                .pick("Flagged Actors", "주요 탐지 행위자")
                .to_string(),
            value: actors_source,
            format: ValueFormat::Integer,
            delta_note: if locale == WorkbookLocale::Ko {
                format!(
                    "즉시 조치 체크리스트 {}건",
                    summary.remediation_checklist.len()
                )
            } else {
                format!(
                    "{} remediation checklist item(s)",
                    summary.remediation_checklist.len()
                )
            },
            tone: if summary.top_pseudonymized_actors.is_empty() {
                Tone::Neutral
            } else {
                Tone::Info
            },
            target_sheet_id: has_sheet("top_actors").then(|| String::from("top_actors")),
        },
    ]
}

fn build_charts(summary: &LogCliSummaryInput, locale: WorkbookLocale) -> Vec<ChartSpec> {
    let mut charts = Vec::new();

    if !summary.daily_summary.is_empty() {
        let mut days: Vec<(&String, &LogTimeBucketStatsInput)> =
            summary.daily_summary.iter().collect();
        if days.len() > 31 {
            days = days.split_off(days.len() - 31);
        }
        let categories: Vec<String> = days.iter().map(|(d, _)| (*d).clone()).collect();
        let anomalies: Vec<f64> = days
            .iter()
            .map(|(_, b)| b.anomaly_candidate_rows as f64)
            .collect();
        charts.push(ChartSpec {
            title: locale
                .pick("Daily Anomaly Candidate Trend", "일별 이상 후보 추이")
                .to_string(),
            subtitle: Some(
                locale
                    .pick(
                        "UTC daily anomaly candidate volume (highlights spike dates)",
                        "UTC 일자별 이상 후보 행 수 (스파이크 일자 식별)",
                    )
                    .to_string(),
            ),
            kind: ChartKind::Column,
            categories,
            series: vec![ChartSeriesSpec {
                name: locale.pick("Anomaly Candidates", "이상 후보 행").to_string(),
                values: anomalies,
                color_hex: Some(String::from("B8420E")),
            }],
            value_format: ValueFormat::Integer,
            show_data_labels: true,
        });
    }

    if !summary.category_counts.is_empty() {
        let mut items: Vec<(&String, usize)> = summary
            .category_counts
            .iter()
            .map(|(k, &v)| (k, v))
            .collect();
        items.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));

        let mut categories = Vec::new();
        let mut values = Vec::new();
        let mut other_sum: usize = 0;
        for (idx, (cat, count)) in items.into_iter().enumerate() {
            if idx < 7 {
                categories.push(cat.clone());
                values.push(count as f64);
            } else {
                other_sum = other_sum.saturating_add(count);
            }
        }
        if other_sum > 0 {
            categories.push(locale.pick("Other Categories", "기타 유형").to_string());
            values.push(other_sum as f64);
        }

        charts.push(ChartSpec {
            title: locale
                .pick("Detection Category Distribution", "탐지 유형별 분포")
                .to_string(),
            subtitle: Some(
                locale
                    .pick(
                        "Share of emitted security signals by category",
                        "탐지된 보안 신호의 유형별 구성 비중",
                    )
                    .to_string(),
            ),
            kind: ChartKind::Doughnut,
            categories,
            series: vec![ChartSeriesSpec {
                name: locale.pick("Signals", "신호 건수").to_string(),
                values,
                color_hex: Some(String::from("1B4B72")),
            }],
            value_format: ValueFormat::Integer,
            show_data_labels: true,
        });
    }

    charts
}

fn build_highlights(
    summary: &LogCliSummaryInput,
    local_ioc_detail: bool,
    locale: WorkbookLocale,
) -> Vec<HighlightItem> {
    let mut items = Vec::new();

    if summary.ap16_killchain_detected {
        items.push(HighlightItem {
            severity: Tone::Critical,
            category: locale.pick("Kill-Chain", "교차 킬체인").to_string(),
            headline: locale
                .pick(
                    "Cross-plane AP-16 kill-chain pattern detected",
                    "다중 플레인 AP-16 교차 킬체인 패턴 탐지",
                )
                .to_string(),
            detail: if locale == WorkbookLocale::Ko {
                format!(
                    "공유 IP 브릿지 {}건, 공유 행위자 브릿지 {}건, Bitemporal 상관 엣지 {}건이 확인되었습니다.",
                    summary.shared_ip_bridges,
                    summary.shared_actor_bridges,
                    summary.bitemporal_edges_count
                )
            } else {
                format!(
                    "{} shared IP bridge(s), {} shared actor bridge(s), and {} bitemporal edge(s) were correlated across planes.",
                    summary.shared_ip_bridges,
                    summary.shared_actor_bridges,
                    summary.bitemporal_edges_count
                )
            },
            recommended_action: locale
                .pick(
                    "Execute immediate containment checklist (revoke sessions, block shared IPs, inspect ARM/M365 persistence).",
                    "즉시 조치 체크리스트를 우선 실행하세요(세션 폐기, 공유 IP 차단, M365/ARM 지속성 점검).",
                )
                .to_string(),
            target_sheet_id: (!summary.remediation_checklist.is_empty())
                .then(|| String::from("remediation")),
        });
    }

    if let Some((top_cat, top_cnt)) = summary
        .category_counts
        .iter()
        .max_by(|a, b| a.1.cmp(b.1).then_with(|| b.0.cmp(a.0)))
    {
        let total: usize = summary.category_counts.values().copied().sum();
        let share_pct = if total > 0 {
            (*top_cnt as f64 / total as f64) * 100.0
        } else {
            0.0
        };
        items.push(HighlightItem {
            severity: if share_pct >= 50.0 && *top_cnt >= 5 {
                Tone::Warning
            } else {
                Tone::Info
            },
            category: locale.pick("Top Signal", "최다 탐지 유형").to_string(),
            headline: if locale == WorkbookLocale::Ko {
                format!("'{top_cat}' 유형이 전체 신호의 {share_pct:.1}%({top_cnt}건)를 차지")
            } else {
                format!("'{top_cat}' accounts for {share_pct:.1}% ({top_cnt}) of emitted signals")
            },
            detail: if locale == WorkbookLocale::Ko {
                format!(
                    "총 {}개 탐지 유형에서 {}건의 신호가 발생했습니다.",
                    summary.category_counts.len(),
                    total
                )
            } else {
                format!(
                    "{total} total signal(s) emitted across {} detection categories.",
                    summary.category_counts.len()
                )
            },
            recommended_action: locale
                .pick(
                    "Review category distribution and prioritize high-score actor sessions.",
                    "탐지 유형별 현황 시트에서 상위 유형과 연관 행위자 세션을 우선 검토하세요.",
                )
                .to_string(),
            target_sheet_id: Some(String::from("categories")),
        });
    }

    let spike_days = detect_spike_dates(&summary.daily_summary);
    if !spike_days.is_empty() {
        items.push(HighlightItem {
            severity: Tone::Warning,
            category: locale.pick("Spike Dates", "이상 급증 일자").to_string(),
            headline: if locale == WorkbookLocale::Ko {
                format!("이상 후보 급증 일자 {}건 식별 ({})", spike_days.len(), spike_days.join(", "))
            } else {
                format!("{} anomaly spike date(s) identified ({})", spike_days.len(), spike_days.join(", "))
            },
            detail: locale
                .pick(
                    "Daily anomaly candidate volume exceeded 2x the observed daily baseline median.",
                    "일별 이상 후보 행 수가 전체 관측 일자 중앙값의 2배를 초과했습니다.",
                )
                .to_string(),
            recommended_action: locale
                .pick(
                    "Narrow follow-up `fdai-log analyze --date <YYYY-MM-DD>` runs to the spike date(s).",
                    "급증 일자를 중심으로 `fdai-log analyze --date <YYYY-MM-DD>` 정밀 재분석을 수행하세요.",
                )
                .to_string(),
            target_sheet_id: Some(String::from("daily_anomalies")),
        });
    }

    if summary.malformed_rows > 0 {
        items.push(HighlightItem {
            severity: Tone::Warning,
            category: locale.pick("Data Quality", "파싱 품질").to_string(),
            headline: if locale == WorkbookLocale::Ko {
                format!("파싱 불가(Malformed) 로그 행 {}건 제외됨", summary.malformed_rows)
            } else {
                format!("{} malformed log row(s) skipped during streaming", summary.malformed_rows)
            },
            detail: locale
                .pick(
                    "Malformed lines are explicitly counted rather than silently coerced so coverage remains auditable.",
                    "손상된 로그 행은 임의로 보정하지 않고 명시적으로 집계하여 분석 신뢰도를 보존했습니다.",
                )
                .to_string(),
            recommended_action: locale
                .pick(
                    "Verify export encoding or truncated lines on the source log collector.",
                    "원본 로그 수집기의 인코딩 또는 잘린 행 여부를 점검하세요.",
                )
                .to_string(),
            target_sheet_id: Some(String::from("scan_overview")),
        });
    }

    if local_ioc_detail {
        items.push(HighlightItem {
            severity: Tone::Warning,
            category: locale.pick("Privacy Boundary", "보안 취급 경고").to_string(),
            headline: locale
                .pick(
                    "Offline forensic mode enabled — workbook contains raw IOCs",
                    "오프라인 포렌식 모드 활성화 — 원시 IOC(계정·IP) 포함",
                )
                .to_string(),
            detail: locale
                .pick(
                    "Generated with --local-ioc-detail for local incident response. Do not upload to external chat or untrusted storage.",
                    "`--local-ioc-detail` 옵션으로 생성되어 원시 UPN/IP가 포함되어 있습니다. 외부 채팅·공용 저장소에 업로드하지 마세요.",
                )
                .to_string(),
            recommended_action: locale
                .pick(
                    "Share only the Zero-PII summary workbook or JSON outside the local workstation.",
                    "외부 공유나 콘솔 AI 질의 시에는 기본 Zero-PII 가명화 보고서만 사용하세요.",
                )
                .to_string(),
            target_sheet_id: Some(String::from("scan_overview")),
        });
    }

    if items.is_empty() {
        items.push(HighlightItem {
            severity: Tone::Positive,
            category: locale.pick("Posture", "분석 상태").to_string(),
            headline: locale
                .pick(
                    "No high-risk security signals detected in selected window",
                    "선택한 분석 기간 내 고위험 보안 신호가 탐지되지 않았습니다",
                )
                .to_string(),
            detail: if locale == WorkbookLocale::Ko {
                format!(
                    "총 {}개 파일, {}행(윈도우 {}행)을 스트리밍 검증했습니다.",
                    summary.files_scanned, summary.total_rows_seen, summary.in_window_rows
                )
            } else {
                format!(
                    "Streamed {} file(s) and {} total row(s) ({} in-window).",
                    summary.files_scanned, summary.total_rows_seen, summary.in_window_rows
                )
            },
            recommended_action: locale
                .pick(
                    "Retain this workbook as baseline audit evidence.",
                    "이 보고서를 기간별 정상 베이스라인 감사 증적으로 보관하세요.",
                )
                .to_string(),
            target_sheet_id: Some(String::from("scan_overview")),
        });
    }

    items
}

fn build_executive_narrative(
    summary: &LogCliSummaryInput,
    local_ioc_detail: bool,
    locale: WorkbookLocale,
) -> String {
    let planes = if summary.planes_detected.is_empty() {
        locale.pick("none", "없음").to_string()
    } else {
        summary.planes_detected.join(", ")
    };
    let privacy = if local_ioc_detail {
        locale.pick(
            "OFFLINE LOCAL IOC MODE (DO NOT UPLOAD)",
            "오프라인 로컬 IOC 모드 (외부 업로드 금지)",
        )
    } else {
        locale.pick("Zero-PII pseudonymized", "Zero-PII 가명화 적용")
    };
    let peak = f64::from(summary.max_score_x100) / 100.0;
    if locale == WorkbookLocale::Ko {
        format!(
            "총 {}개 로그 파일에서 {}행(윈도우 내 {}행, Pre-warm {}행, 스킵 {}행, 오류 {}행)을 {}ms 만에 스트리밍 분석했습니다. 관측 플레인은 [{}]이며, 보안 신호 {}건(최고 위험 점수 {:.1}), 교차 킬체인(AP-16) {} 상태입니다. 프라이버시 경계: {}.",
            summary.files_scanned,
            summary.total_rows_seen,
            summary.in_window_rows,
            summary.prewarm_rows,
            summary.skipped_out_of_window_rows,
            summary.malformed_rows,
            summary.elapsed_ms,
            planes,
            summary.signals_emitted,
            peak,
            if summary.ap16_killchain_detected { "탐지됨" } else { "미탐지" },
            privacy
        )
    } else {
        format!(
            "Streamed {} row(s) across {} file(s) ({} in-window, {} pre-warm, {} skipped, {} malformed) in {} ms. Detected planes: [{}]. Emitted {} security signal(s) (peak risk score {:.1}); cross-plane AP-16 kill-chain: {}. Privacy boundary: {}.",
            summary.total_rows_seen,
            summary.files_scanned,
            summary.in_window_rows,
            summary.prewarm_rows,
            summary.skipped_out_of_window_rows,
            summary.malformed_rows,
            summary.elapsed_ms,
            planes,
            summary.signals_emitted,
            peak,
            if summary.ap16_killchain_detected { "DETECTED" } else { "not detected" },
            privacy
        )
    }
}

fn build_categories_sheet(summary: &LogCliSummaryInput, locale: WorkbookLocale) -> DetailSheetSpec {
    let mut entries: Vec<(&String, usize)> = summary
        .category_counts
        .iter()
        .map(|(k, &v)| (k, v))
        .collect();
    entries.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    let total: usize = entries.iter().map(|(_, c)| *c).sum();

    let rows = entries
        .into_iter()
        .map(|(cat, count)| {
            let share = if total > 0 {
                count as f64 / total as f64
            } else {
                0.0
            };
            let tier = classify_category_severity(cat, count, locale);
            let explanation = describe_category(cat, locale);
            let detail_text = format!("{} {}", explanation.description, explanation.triage_guidance);
            vec![
                CellValue::text(cat),
                CellValue::Integer(count as i64),
                CellValue::Float(share),
                CellValue::text(tier),
                CellValue::text(explanation.display_name),
                CellValue::text(&detail_text),
            ]
        })
        .collect();

    DetailSheetSpec {
        id: String::from("categories"),
        name: locale
            .pick("Detection Categories", "탐지 유형별 현황")
            .to_string(),
        title: locale
            .pick("Security Detection Category Breakdown", "보안 탐지 유형별 상세 현황")
            .to_string(),
        description: locale
            .pick(
                "Aggregated signal counts, portfolio share, triage severity, and meaning/action guidance by detection category.",
                "탐지 규칙 유형별 신호 건수, 전체 대비 비중, 우선 대응 등급 및 유형별 상세 의미·확인 가이드입니다.",
            )
            .to_string(),
        category: SheetCategory::Security,
        columns: vec![
            col(locale.pick("Detection Category", "탐지 유형"), ColumnKind::Text, Some(26.0), Some(42.0), false, ColumnTotal::Count),
            col(locale.pick("Signals", "탐지 건수"), ColumnKind::Integer, Some(13.0), Some(18.0), false, ColumnTotal::Sum),
            col(locale.pick("Share", "비중"), ColumnKind::DataBar, Some(14.0), Some(18.0), false, ColumnTotal::None),
            col(locale.pick("Triage Tier", "위험 등급"), ColumnKind::StatusBadge, Some(12.0), Some(16.0), false, ColumnTotal::None),
            col(locale.pick("Category Name", "유형명"), ColumnKind::Text, Some(24.0), Some(38.0), true, ColumnTotal::None),
            col(locale.pick("Description & Triage Guidance", "유형 설명 및 확인 포인트"), ColumnKind::Text, Some(48.0), Some(76.0), true, ColumnTotal::None),
        ],
        rows,
        freeze_header: true,
        show_totals_row: true,
    }
}

fn build_daily_anomalies_sheet(
    summary: &LogCliSummaryInput,
    locale: WorkbookLocale,
) -> DetailSheetSpec {
    let spikes = detect_spike_dates(&summary.daily_summary);
    let rows = summary
        .daily_summary
        .iter()
        .map(|(date, bucket)| {
            let ratio = if bucket.total_rows > 0 {
                (bucket.anomaly_candidate_rows as f64 / bucket.total_rows as f64).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let is_spike = spikes.iter().any(|d| d == date);
            let status = if is_spike {
                locale.pick("Critical", "급증")
            } else if bucket.anomaly_candidate_rows > 0 {
                locale.pick("Warning", "주의")
            } else {
                locale.pick("Normal", "정상")
            };
            let planes = bucket
                .planes
                .iter()
                .map(|(p, c)| format!("{p}:{c}"))
                .collect::<Vec<_>>()
                .join(", ");
            let mut hints: Vec<(&String, u64)> =
                bucket.hints.iter().map(|(h, &c)| (h, c)).collect();
            hints.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
            let hint_str = hints
                .into_iter()
                .take(4)
                .map(|(h, c)| format!("{h}({c})"))
                .collect::<Vec<_>>()
                .join(", ");
            vec![
                CellValue::text(date),
                CellValue::Integer(bucket.total_rows as i64),
                CellValue::Integer(bucket.benign_noise_rows as i64),
                CellValue::Integer(bucket.anomaly_candidate_rows as i64),
                CellValue::Float(ratio),
                CellValue::text(status),
                CellValue::text(if planes.is_empty() { "-" } else { &planes }),
                CellValue::text(if hint_str.is_empty() { "-" } else { &hint_str }),
            ]
        })
        .collect();

    DetailSheetSpec {
        id: String::from("daily_anomalies"),
        name: locale.pick("Daily Anomalies", "일별 이상 추이").to_string(),
        title: locale
            .pick("UTC Daily Volume & Anomaly Spike Histogram", "UTC 일별 로그 볼륨 및 이상 급증 추이")
            .to_string(),
        description: locale
            .pick(
                "Daily row volume, benign noise filtering, anomaly candidates (Anomaly Rate = Candidates / Total), and Spike flags (>= 2.5x median & >= 5 rows). Hint definitions are in 'Glossary & Guide'.",
                "일자별 전체 로그 행, 정상 노이즈, 이상 후보(이상 비율 = 이상 후보 ÷ 전체 행) 및 급증(기간 중위수 2.5배 이상·5건 이상) 판정입니다. 주요 이상 힌트 용어는 '유형·지표 설명' 시트를 참고하세요.",
            )
            .to_string(),
        category: SheetCategory::Operations,
        columns: vec![
            col(locale.pick("UTC Date", "UTC 날짜"), ColumnKind::Text, Some(13.0), Some(16.0), false, ColumnTotal::Count),
            col(locale.pick("Total Rows", "전체 행"), ColumnKind::Integer, Some(13.0), Some(18.0), false, ColumnTotal::Sum),
            col(locale.pick("Benign Noise", "정상 노이즈"), ColumnKind::Integer, Some(14.0), Some(18.0), false, ColumnTotal::Sum),
            col(locale.pick("Anomaly Candidates", "이상 후보"), ColumnKind::Integer, Some(16.0), Some(20.0), false, ColumnTotal::Sum),
            col(locale.pick("Anomaly Rate", "이상 비율"), ColumnKind::DataBar, Some(14.0), Some(18.0), false, ColumnTotal::Average),
            col(locale.pick("Spike Status", "상태"), ColumnKind::StatusBadge, Some(12.0), Some(16.0), false, ColumnTotal::None),
            col(locale.pick("Observed Planes", "관측 플레인"), ColumnKind::Text, Some(20.0), Some(34.0), true, ColumnTotal::None),
            col(locale.pick("Top Anomaly Hints", "주요 이상 힌트"), ColumnKind::Text, Some(26.0), Some(46.0), true, ColumnTotal::None),
        ],
        rows,
        freeze_header: true,
        show_totals_row: true,
    }
}

fn build_plane_metrics_sheet(
    summary: &LogCliSummaryInput,
    locale: WorkbookLocale,
) -> Option<DetailSheetSpec> {
    let mut rows: Vec<Vec<CellValue>> = Vec::new();
    let push_map = |rows: &mut Vec<Vec<CellValue>>, plane: &str, map: &BTreeMap<String, u64>| {
        for (metric, &val) in map {
            let tone_label = if val == 0 {
                locale.pick("Normal", "정상")
            } else if metric.to_ascii_lowercase().contains("fail")
                || metric.to_ascii_lowercase().contains("risk")
                || metric.to_ascii_lowercase().contains("threat")
                || metric.to_ascii_lowercase().contains("delete")
                || metric.to_ascii_lowercase().contains("grant")
            {
                locale.pick("Warning", "주의")
            } else {
                locale.pick("Observed", "관측")
            };
            let desc = describe_plane_metric(plane, metric, locale);
            rows.push(vec![
                CellValue::text(plane),
                CellValue::text(metric),
                CellValue::Integer(val as i64),
                CellValue::text(tone_label),
                CellValue::text(&desc),
            ]);
        }
    };

    push_map(&mut rows, "Entra ID", &summary.entra_metrics);
    push_map(&mut rows, "M365 Audit", &summary.m365_metrics);
    push_map(&mut rows, "Azure ARM", &summary.arm_metrics);

    if let Some(custom) = &summary.custom_summary {
        let mut custom_entries: Vec<(String, u64)> = vec![
            (String::from("rows_evaluated"), custom.rows_evaluated),
            (String::from("error_rows"), custom.error_rows),
            (String::from("warning_rows"), custom.warning_rows),
            (String::from("threat_matched_rows"), custom.threat_matched_rows),
        ];
        for (rule, &cnt) in &custom.threat_rule_hits {
            custom_entries.push((format!("rule:{rule}"), cnt));
        }
        for (metric, val) in custom_entries {
            let status = if metric.contains("threat") || metric.starts_with("rule:") {
                if val > 0 {
                    locale.pick("Critical", "치명")
                } else {
                    locale.pick("Normal", "정상")
                }
            } else if metric == "error_rows" && val > 0 {
                locale.pick("Warning", "주의")
            } else {
                locale.pick("Observed", "관측")
            };
            let desc = describe_plane_metric("Custom Log", &metric, locale);
            rows.push(vec![
                CellValue::text("Custom Log"),
                CellValue::text(&metric),
                CellValue::Integer(val as i64),
                CellValue::text(status),
                CellValue::text(&desc),
            ]);
        }
    }

    if rows.is_empty() {
        return None;
    }

    Some(DetailSheetSpec {
        id: String::from("plane_metrics"),
        name: locale.pick("Plane Metrics", "플레인별 지표").to_string(),
        title: locale
            .pick("Per-Plane Telemetry & Detection Counters", "플레인별 세부 탐지 지표")
            .to_string(),
        description: locale
            .pick(
                "Consolidated Entra ID, M365 Unified Audit, Azure ARM Activity, and custom log counters with metric definitions.",
                "Entra ID · M365 감사 · Azure ARM · 커스텀 로그의 세부 측정 지표 집계 및 각 지표의 의미 설명입니다.",
            )
            .to_string(),
        category: SheetCategory::Governance,
        columns: vec![
            col(locale.pick("Plane", "플레인"), ColumnKind::Text, Some(14.0), Some(18.0), false, ColumnTotal::Count),
            col(locale.pick("Metric Key", "지표명"), ColumnKind::Text, Some(28.0), Some(40.0), false, ColumnTotal::None),
            col(locale.pick("Count", "측정 건수"), ColumnKind::Integer, Some(14.0), Some(18.0), false, ColumnTotal::Sum),
            col(locale.pick("Status", "상태"), ColumnKind::StatusBadge, Some(12.0), Some(16.0), false, ColumnTotal::None),
            col(locale.pick("Metric Description", "지표 설명"), ColumnKind::Text, Some(46.0), Some(74.0), true, ColumnTotal::None),
        ],
        rows,
        freeze_header: true,
        show_totals_row: true,
    })
}

fn build_actors_sheet(
    summary: &LogCliSummaryInput,
    local_ioc_detail: bool,
    locale: WorkbookLocale,
) -> DetailSheetSpec {
    let rows = summary
        .top_pseudonymized_actors
        .iter()
        .map(|actor| {
            let cross_plane = actor.planes.len() >= 2;
            let risk = if cross_plane && actor.hit_count >= 5 {
                locale.pick("Critical", "치명")
            } else if cross_plane || actor.hit_count >= 10 {
                locale.pick("Warning", "주의")
            } else {
                locale.pick("Observed", "관측")
            };
            vec![
                CellValue::text(&actor.actor_hmac),
                CellValue::Integer(actor.hit_count as i64),
                CellValue::Integer(actor.planes.len() as i64),
                CellValue::text(if actor.planes.is_empty() {
                    "-"
                } else {
                    ""
                }),
                CellValue::text(risk),
            ]
        })
        .enumerate()
        .map(|(idx, mut row)| {
            if let Some(actor) = summary.top_pseudonymized_actors.get(idx) {
                if !actor.planes.is_empty() {
                    row[3] = CellValue::text(actor.planes.join(", "));
                }
            }
            row
        })
        .collect();

    DetailSheetSpec {
        id: String::from("top_actors"),
        name: locale.pick("Flagged Actors", "행위자 현황").to_string(),
        title: if local_ioc_detail {
            locale
                .pick("Top Flagged Actors (Pseudonymized Summary)", "주요 탐지 행위자 요약")
                .to_string()
        } else {
            locale
                .pick("Top Pseudonymized Actors (Zero-PII HMAC)", "주요 가명화 행위자 현황 (Zero-PII)")
                .to_string()
        },
        description: locale
            .pick(
                "Ephemeral HMAC-pseudonymized actor identifiers ranked by finding volume (Priority: Critical = >=2 planes & >=5 hits, Warning = >=2 planes or >=10 hits). Filter 'Forensic Timeline' by the same Actor HMAC.",
                "실행별 임시 HMAC으로 가명화된 행위자별 탐지 횟수 요약입니다(위험 등급: 치명=교차 플레인 2개↑ & 5건↑, 주의=교차 플레인 또는 10건↑). 동일한 행위자 ID로 '포렌식 타임라인'을 바로 필터링할 수 있습니다.",
            )
            .to_string(),
        category: SheetCategory::Security,
        columns: vec![
            col(locale.pick("Actor HMAC", "행위자 식별자 (HMAC)"), ColumnKind::Text, Some(24.0), Some(34.0), false, ColumnTotal::Count),
            col(locale.pick("Hit Count", "탐지 횟수"), ColumnKind::Integer, Some(13.0), Some(18.0), false, ColumnTotal::Sum),
            col(locale.pick("Plane Count", "연관 플레인 수"), ColumnKind::Integer, Some(14.0), Some(18.0), false, ColumnTotal::Average),
            col(locale.pick("Observed Planes", "연관 플레인"), ColumnKind::Text, Some(22.0), Some(36.0), true, ColumnTotal::None),
            col(locale.pick("Priority", "위험 등급"), ColumnKind::StatusBadge, Some(13.0), Some(18.0), false, ColumnTotal::None),
        ],
        rows,
        freeze_header: true,
        show_totals_row: true,
    }
}

fn build_remediation_sheet(
    summary: &LogCliSummaryInput,
    locale: WorkbookLocale,
) -> DetailSheetSpec {
    let rows = summary
        .remediation_checklist
        .iter()
        .enumerate()
        .map(|(idx, step)| {
            let prio = if idx == 0 && summary.ap16_killchain_detected {
                locale.pick("Critical", "긴급")
            } else if idx < 3 {
                locale.pick("Warning", "높음")
            } else {
                locale.pick("Normal", "보통")
            };
            let localized_step = localize_remediation_step(step, locale);
            vec![
                CellValue::Integer((idx + 1) as i64),
                CellValue::text(prio),
                CellValue::text(&localized_step),
                CellValue::text(locale.pick("Pending Review", "검토 대기")),
            ]
        })
        .collect();

    DetailSheetSpec {
        id: String::from("remediation"),
        name: locale
            .pick("Remediation", "즉시 조치 체크리스트")
            .to_string(),
        title: locale
            .pick("Immediate Containment & Remediation Checklist", "즉시 격리 및 보안 조치 체크리스트")
            .to_string(),
        description: locale
            .pick(
                "Actionable containment steps derived from detected planes and cross-plane signals.",
                "탐지된 플레인 및 교차 위협 신호를 기반으로 생성된 단계별 대응 체크리스트입니다.",
            )
            .to_string(),
        category: SheetCategory::Governance,
        columns: vec![
            col(locale.pick("#", "순번"), ColumnKind::Integer, Some(7.0), Some(10.0), false, ColumnTotal::Count),
            col(locale.pick("Priority", "우선순위"), ColumnKind::StatusBadge, Some(13.0), Some(18.0), false, ColumnTotal::None),
            col(locale.pick("Recommended Action", "권장 조치 항목"), ColumnKind::Text, Some(52.0), Some(84.0), true, ColumnTotal::None),
            col(locale.pick("Status", "진행 상태"), ColumnKind::StatusBadge, Some(16.0), Some(20.0), false, ColumnTotal::None),
        ],
        rows,
        freeze_header: true,
        show_totals_row: true,
    }
}

fn build_timeline_sheet(
    timeline_rows: &[LogForensicTimelineRow],
    max_rows: usize,
    local_ioc_detail: bool,
    locale: WorkbookLocale,
) -> DetailSheetSpec {
    let mut ordered: Vec<&LogForensicTimelineRow> = timeline_rows.iter().collect();
    ordered.sort_by(|a, b| a.timestamp_utc.cmp(&b.timestamp_utc));

    let rows = ordered
        .into_iter()
        .take(max_rows)
        .map(|row| {
            let sev_label = localize_severity_label(&row.severity, locale);
            let cat_meaning = describe_category(&row.category, locale).display_name;
            vec![
                CellValue::text(&row.timestamp_utc),
                CellValue::text(&row.plane),
                CellValue::text(&sev_label),
                CellValue::text(&row.category),
                CellValue::Float(f64::from(row.score_x100) / 100.0),
                CellValue::text(non_empty_or_dash(&row.actor)),
                CellValue::text(non_empty_or_dash(&row.ip_address)),
                CellValue::text(non_empty_or_dash(&row.country)),
                CellValue::text(non_empty_or_dash(&row.app_or_workload)),
                CellValue::text(non_empty_or_dash(&row.target_resource)),
                CellValue::text(non_empty_or_dash(&row.source_location)),
                CellValue::text(non_empty_or_dash(&row.detail)),
                CellValue::text(cat_meaning),
            ]
        })
        .collect();

    DetailSheetSpec {
        id: String::from("forensic_timeline"),
        name: locale
            .pick("Forensic Timeline", "포렌식 타임라인")
            .to_string(),
        title: if local_ioc_detail {
            locale
                .pick(
                    "Chronological Forensic Timeline (OFFLINE — Raw IOCs Included)",
                    "시계열 포렌식 타임라인 (오프라인 전용 — 원시 IOC 포함)",
                )
                .to_string()
        } else {
            locale
                .pick(
                    "Chronological Forensic Timeline (Zero-PII Pseudonymized)",
                    "시계열 포렌식 타임라인 (Zero-PII 가명화)",
                )
                .to_string()
        },
        description: if timeline_rows.len() > max_rows {
            if locale == WorkbookLocale::Ko {
                format!(
                    "전체 {}건 중 시간순 상위 {}건을 수록했습니다.",
                    timeline_rows.len(),
                    max_rows
                )
            } else {
                format!(
                    "Showing the first {max_rows} chronological events out of {} total.",
                    timeline_rows.len()
                )
            }
        } else {
            locale
                .pick(
                    "Chronologically ordered forensic evidence items across all analyzed planes.",
                    "모든 분석 플레인에서 추출된 시계열 포렌식 증적 타임라인입니다.",
                )
                .to_string()
        },
        category: SheetCategory::Security,
        columns: vec![
            col(locale.pick("UTC Timestamp", "UTC 시각"), ColumnKind::DateTime, Some(21.0), Some(25.0), false, ColumnTotal::Count),
            col(locale.pick("Plane", "플레인"), ColumnKind::Text, Some(12.0), Some(16.0), false, ColumnTotal::None),
            col(locale.pick("Severity", "심각도"), ColumnKind::StatusBadge, Some(12.0), Some(16.0), false, ColumnTotal::None),
            col(locale.pick("Category", "탐지 유형"), ColumnKind::Text, Some(22.0), Some(32.0), false, ColumnTotal::None),
            col(locale.pick("Risk Score", "위험 점수"), ColumnKind::Decimal, Some(12.0), Some(15.0), false, ColumnTotal::Average),
            col(locale.pick("Actor", "행위자"), ColumnKind::Text, Some(20.0), Some(32.0), false, ColumnTotal::None),
            col(locale.pick("IP Address", "IP 주소"), ColumnKind::Text, Some(16.0), Some(24.0), false, ColumnTotal::None),
            col(locale.pick("Country", "국가"), ColumnKind::Text, Some(10.0), Some(14.0), false, ColumnTotal::None),
            col(locale.pick("App / Workload", "앱 · 워크로드"), ColumnKind::Text, Some(18.0), Some(28.0), false, ColumnTotal::None),
            col(locale.pick("Target Resource", "대상 리소스"), ColumnKind::Text, Some(20.0), Some(34.0), true, ColumnTotal::None),
            col(locale.pick("Source", "원본 위치"), ColumnKind::Text, Some(18.0), Some(28.0), false, ColumnTotal::None),
            col(locale.pick("Detail", "상세 내용"), ColumnKind::Text, Some(34.0), Some(60.0), true, ColumnTotal::None),
            col(locale.pick("Category Meaning", "유형 의미"), ColumnKind::Text, Some(24.0), Some(38.0), true, ColumnTotal::None),
        ],
        rows,
        freeze_header: true,
        show_totals_row: true,
    }
}

fn build_scan_overview_sheet(
    summary: &LogCliSummaryInput,
    local_ioc_detail: bool,
    locale: WorkbookLocale,
) -> DetailSheetSpec {
    let rows = vec![
        kv_desc_row(locale.pick("Schema Version", "스키마 버전"), CellValue::text(non_empty_or_dash(&summary.schema)), describe_scan_field("schema", locale)),
        kv_desc_row(locale.pick("Tool Version", "도구 버전"), CellValue::text(non_empty_or_dash(&summary.tool_version)), describe_scan_field("tool_version", locale)),
        kv_desc_row(locale.pick("Generated At (UTC)", "생성 시각 (UTC)"), CellValue::text(non_empty_or_dash(&summary.generated_at_utc)), describe_scan_field("generated_at_utc", locale)),
        kv_desc_row(
            locale.pick("Privacy Boundary", "프라이버시 경계"),
            CellValue::text(if local_ioc_detail {
                locale.pick("offline_local_ioc_detail (DO NOT upload)", "오프라인 로컬 IOC 포함 (외부 업로드 금지)")
            } else {
                non_empty_or_dash(&summary.privacy_boundary)
            }),
            describe_scan_field("privacy_boundary", locale),
        ),
        kv_desc_row(locale.pick("Raw File Persisted", "원본 파일 저장 여부"), CellValue::Bool(summary.raw_file_persisted), describe_scan_field("raw_file_persisted", locale)),
        kv_desc_row(locale.pick("Window Start (UTC)", "분석 시작 (UTC)"), CellValue::text(summary.from_utc.as_deref().unwrap_or("ALL")), describe_scan_field("from_utc", locale)),
        kv_desc_row(locale.pick("Window End (UTC)", "분석 종료 (UTC)"), CellValue::text(summary.to_utc.as_deref().unwrap_or("ALL")), describe_scan_field("to_utc", locale)),
        kv_desc_row(locale.pick("Boundary Pre-warm Buffer (h)", "경계 Pre-warm 버퍼 (시간)"), CellValue::Integer(i64::from(summary.buffer_hours)), describe_scan_field("buffer_hours", locale)),
        kv_desc_row(locale.pick("Files Scanned", "스캔 파일 수"), CellValue::Integer(summary.files_scanned as i64), describe_scan_field("files_scanned", locale)),
        kv_desc_row(locale.pick("Total Rows Seen", "전체 스캔 행 수"), CellValue::Integer(summary.total_rows_seen as i64), describe_scan_field("total_rows_seen", locale)),
        kv_desc_row(locale.pick("In-Window Rows", "분석 윈도우 행 수"), CellValue::Integer(summary.in_window_rows as i64), describe_scan_field("in_window_rows", locale)),
        kv_desc_row(locale.pick("Pre-warm Context Rows", "Pre-warm 컨텍스트 행 수"), CellValue::Integer(summary.prewarm_rows as i64), describe_scan_field("prewarm_rows", locale)),
        kv_desc_row(locale.pick("Skipped Out-of-Window Rows", "윈도우 외 스킵 행 수"), CellValue::Integer(summary.skipped_out_of_window_rows as i64), describe_scan_field("skipped_out_of_window_rows", locale)),
        kv_desc_row(locale.pick("Malformed Rows", "파싱 불가(Malformed) 행 수"), CellValue::Integer(summary.malformed_rows as i64), describe_scan_field("malformed_rows", locale)),
        kv_desc_row(locale.pick("Elapsed Time (ms)", "분석 소요 시간 (ms)"), CellValue::Integer(summary.elapsed_ms as i64), describe_scan_field("elapsed_ms", locale)),
        kv_desc_row(locale.pick("Shared IP Bridges", "공유 IP 브릿지 수"), CellValue::Integer(summary.shared_ip_bridges as i64), describe_scan_field("shared_ip_bridges", locale)),
        kv_desc_row(locale.pick("Shared Actor Bridges", "공유 행위자 브릿지 수"), CellValue::Integer(summary.shared_actor_bridges as i64), describe_scan_field("shared_actor_bridges", locale)),
        kv_desc_row(locale.pick("Extended 148 Findings", "확장 148 위협 탐지 건수"), CellValue::Integer(summary.extended_148_findings_count as i64), describe_scan_field("extended_148_findings_count", locale)),
        kv_desc_row(locale.pick("Bitemporal Correlation Edges", "Bitemporal 상관 엣지 수"), CellValue::Integer(summary.bitemporal_edges_count as i64), describe_scan_field("bitemporal_edges_count", locale)),
    ];

    DetailSheetSpec {
        id: String::from("scan_overview"),
        name: locale.pick("Scan Overview", "스캔 실행 메타").to_string(),
        title: locale
            .pick("Streaming Scan Execution & Provenance Metadata", "스트리밍 로그 스캔 실행 및 증적 메타데이터")
            .to_string(),
        description: locale
            .pick(
                "Auditable execution counters, window boundaries, privacy controls, and field explanations for replay verification.",
                "감사 재현을 위한 스캔 행 수, 시간 경계, 프라이버시 통제 메타데이터 및 각 항목의 의미 설명입니다.",
            )
            .to_string(),
        category: SheetCategory::Inventory,
        columns: vec![
            col(locale.pick("Field", "항목"), ColumnKind::Text, Some(28.0), Some(38.0), false, ColumnTotal::Count),
            col(locale.pick("Value", "측정값"), ColumnKind::Text, Some(26.0), Some(46.0), true, ColumnTotal::None),
            col(locale.pick("Description", "항목 설명"), ColumnKind::Text, Some(48.0), Some(76.0), true, ColumnTotal::None),
        ],
        rows,
        freeze_header: true,
        show_totals_row: false,
    }
}

fn kv_desc_row(label: &str, value: CellValue, description: &str) -> Vec<CellValue> {
    let as_text = match value {
        CellValue::Text(s) => CellValue::Text(s),
        CellValue::Integer(n) => CellValue::Text(n.to_string()),
        CellValue::Float(f) => CellValue::Text(format!("{f:.2}")),
        CellValue::Bool(b) => CellValue::Text(if b { "true" } else { "false" }.to_string()),
        CellValue::NotMeasured => CellValue::NotMeasured,
        CellValue::Empty => CellValue::text("-"),
    };
    vec![
        CellValue::text(label),
        as_text,
        CellValue::text(description),
    ]
}

pub(super) fn col(
    header: &str,
    kind: ColumnKind,
    min_width: Option<f64>,
    max_width: Option<f64>,
    wrap_text: bool,
    total: ColumnTotal,
) -> ColumnSpec {
    ColumnSpec {
        header: header.to_string(),
        kind,
        min_width,
        max_width,
        wrap_text,
        total,
    }
}

fn non_empty_or_dash(raw: &str) -> &str {
    let trimmed = raw.trim();
    if trimmed.is_empty() { "-" } else { trimmed }
}

fn localize_severity_label(raw: &str, locale: WorkbookLocale) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "critical" => locale.pick("Critical", "치명").to_string(),
        "high" => locale.pick("High", "높음").to_string(),
        "medium" | "warning" => locale.pick("Medium", "주의").to_string(),
        "low" | "info" => locale.pick("Info", "관측").to_string(),
        "" => String::from("-"),
        _ => raw.trim().to_string(),
    }
}

fn localize_remediation_step(step: &str, locale: WorkbookLocale) -> String {
    if locale != WorkbookLocale::Ko {
        return step.to_string();
    }
    let low = step.trim().to_ascii_lowercase();
    if low.contains("revoke entra refresh tokens") {
        return String::from(
            "침해 의심 계정의 Entra 리프레시 토큰을 즉시 폐기하고 MFA 재등록을 강제하세요.",
        );
    }
    if low.contains("block legacy ropc") {
        return String::from(
            "레거시 ROPC 인증을 차단하고 AI 애플리케이션 영역에 피싱 저항 MFA를 강제하세요.",
        );
    }
    if low.contains("smart lockout") || low.contains("password-spray source ips") {
        return String::from(
            "Entra 스마트 잠금을 활성화하고 조건부 액세스 명명된 위치에서 패스워드 스프레이 출발지 IP를 차단한 뒤 영향 계정을 점검하세요.",
        );
    }
    if low.contains("impossible-travel") {
        return String::from(
            "불가능한 이동 탐지 세션을 사내 VPN/프록시 출구 IP와 대조하고 비정상 토큰 세션을 폐기하세요.",
        );
    }
    if low.contains("newly added entra application") || low.contains("service principal secrets") {
        return String::from(
            "신규 등록된 Entra 애플리케이션 및 서비스 주체 시크릿·인증서를 전수 감사하고 비인가 자격증명을 폐기하세요.",
        );
    }
    if low.contains("conditional access policy") || low.contains("federation trust") {
        return String::from(
            "비인가 조건부 액세스 정책 변경 또는 도메인 페더레이션 신뢰 설정 변조 내역을 즉시 검토·원복하세요.",
        );
    }
    if low.contains("security-info deletions") || low.contains("owner assignments") {
        return String::from(
            "MFA 보안 정보 삭제 이력과 비인가 애플리케이션·서비스 주체 소유자 추가 내역을 즉시 감사하세요.",
        );
    }
    if low.contains("inboxrule") || low.contains("transportrule") {
        return String::from(
            "의심스러운 Exchange InboxRule / TransportRule 자동 전달 또는 메일 숨김 규칙을 점검·제거하세요.",
        );
    }
    if low.contains("mailitemsaccessed") || low.contains("filedownloaded") {
        return String::from(
            "대량 메일 열람(MailItemsAccessed) 및 SharePoint 대량 다운로드 행위자의 유출 범위를 산정하고 DLP/IR 대응을 개시하세요.",
        );
    }
    if low.contains("listkeys") || low.contains("ap-16") {
        return String::from(
            "listKeys로 접근된 Cognitive Services / Storage 키를 즉시 회전하고 교차 구독 AI 배포(AP-16)를 감사하세요.",
        );
    }
    step.to_string()
}

fn classify_category_severity(category: &str, count: usize, locale: WorkbookLocale) -> &'static str {
    let lower = category.to_ascii_lowercase();
    if lower.contains("killchain")
        || lower.contains("ap16")
        || lower.contains("aitm")
        || lower.contains("exfil")
        || lower.contains("credential")
        || lower.contains("token")
        || lower.contains("privilege")
        || lower.contains("backdoor")
        || lower.contains("ransom")
        || lower.contains("compromise")
        || lower.contains("persistence")
        || lower.contains("secret")
        || lower.contains("breakout")
        || lower.contains("ca_policy")
        || lower.contains("mfa_method")
        || lower.contains("federation")
        || lower.contains("ephemeral")
        || lower.contains("bec")
        || lower.contains("role_escalation")
        || lower.contains("multi_ip_replay")
        || lower.contains("owner_to_cred")
        || lower.contains("oidc_fic")
        || lower.contains("named_location")
        || lower.contains("tap_backdoor")
        || lower.contains("elevate_access")
        || lower.contains("aks_admin_cred")
        || lower.contains("kudu_or_func_cred")
        || lower.contains("compute_exec")
        || lower.contains("apikey_dataplane")
        || lower.contains("policy_bypass")
        || lower.contains("mfa_block_to_sf")
        || lower.contains("highest_risk_vba")
        || lower.starts_with("extended_det_")
    {
        return locale.pick("Critical", "치명");
    }
    if lower.contains("spray")
        || lower.contains("brute")
        || lower.contains("travel")
        || lower.contains("forward")
        || lower.contains("inbox")
        || lower.contains("malicious")
        || lower.contains("anomal")
        || lower.contains("fatigue")
        || lower.contains("ropc")
        || lower.contains("oauth")
        || lower.contains("high_risk")
        || lower.contains("mfa_less")
        || lower.contains("owner_hijack")
        || lower.contains("dlp")
        || lower.contains("ca_block")
        || count >= 10
    {
        return locale.pick("Warning", "주의");
    }
    locale.pick("Info", "관측")
}

fn detect_spike_dates(daily: &BTreeMap<String, LogTimeBucketStatsInput>) -> Vec<String> {
    let mut counts: Vec<u64> = daily.values().map(|b| b.anomaly_candidate_rows).collect();
    if counts.len() < 2 {
        return Vec::new();
    }
    counts.sort_unstable();
    let median = counts[counts.len() / 2];
    let threshold = median.saturating_mul(2).max(3);
    daily
        .iter()
        .filter(|(_, bucket)| {
            bucket.anomaly_candidate_rows >= threshold && bucket.anomaly_candidate_rows > median
        })
        .map(|(date, _)| date.clone())
        .collect()
}

/// Fail-closed Zero-PII guard matching `fdai-log`'s outbound summary contract.
fn enforce_zero_pii_boundary(
    summary: &LogCliSummaryInput,
    timeline: &[LogForensicTimelineRow],
) -> Result<(), XlsxExportError> {
    let serialized = serde_json::to_value(summary).map_err(|err| {
        XlsxExportError::Validation(format!("failed to serialize summary for Zero-PII check: {err}"))
    })?;
    check_json_zero_pii(&serialized, "summary")?;

    for (idx, row) in timeline.iter().enumerate() {
        for (field, val) in [
            ("actor", row.actor.as_str()),
            ("ip_address", row.ip_address.as_str()),
            ("target_resource", row.target_resource.as_str()),
            ("source_location", row.source_location.as_str()),
            ("detail", row.detail.as_str()),
        ] {
            check_str_zero_pii(val, &format!("timeline[{idx}].{field}"))?;
        }
    }
    Ok(())
}

fn check_json_zero_pii(val: &serde_json::Value, path: &str) -> Result<(), XlsxExportError> {
    match val {
        serde_json::Value::String(s) => check_str_zero_pii(s, path),
        serde_json::Value::Array(arr) => {
            for (idx, item) in arr.iter().enumerate() {
                check_json_zero_pii(item, &format!("{path}[{idx}]"))?;
            }
            Ok(())
        }
        serde_json::Value::Object(map) => {
            for (k, v) in map {
                if k == "tool_version" || k == "schema" {
                    continue;
                }
                check_json_zero_pii(v, &format!("{path}.{k}"))?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn check_str_zero_pii(s: &str, path: &str) -> Result<(), XlsxExportError> {
    if contains_raw_email(s) {
        return Err(XlsxExportError::Validation(format!(
            "Zero-PII guard blocked raw email/UPN at '{path}' (pass local_ioc_detail=true only for offline reports)"
        )));
    }
    if contains_raw_ipv4(s) {
        return Err(XlsxExportError::Validation(format!(
            "Zero-PII guard blocked raw IPv4 address at '{path}' (pass local_ioc_detail=true only for offline reports)"
        )));
    }
    if contains_raw_ipv6(s) {
        return Err(XlsxExportError::Validation(format!(
            "Zero-PII guard blocked raw IPv6 address at '{path}' (pass local_ioc_detail=true only for offline reports)"
        )));
    }
    Ok(())
}

fn contains_raw_email(s: &str) -> bool {
    for tok in s.split_whitespace() {
        let cleaned = tok.trim_matches(|c: char| {
            matches!(c, '"' | '\'' | ',' | ';' | '(' | ')' | '[' | ']' | '<' | '>')
        });
        if let Some((local, domain)) = cleaned.split_once('@') {
            if !local.is_empty()
                && domain.contains('.')
                && domain.len() >= 4
                && !domain.starts_with('.')
                && !domain.ends_with('.')
            {
                return true;
            }
        }
    }
    false
}

fn contains_raw_ipv4(s: &str) -> bool {
    for tok in s.split(|c: char| !c.is_ascii_digit() && c != '.') {
        let parts: Vec<&str> = tok.split('.').collect();
        if parts.len() == 4
            && parts
                .iter()
                .all(|p| !p.is_empty() && p.len() <= 3 && p.parse::<u8>().is_ok())
        {
            return true;
        }
    }
    false
}

fn contains_raw_ipv6(s: &str) -> bool {
    for tok in s.split_whitespace() {
        let cleaned = tok.trim_matches(|c: char| {
            matches!(c, '"' | '\'' | ',' | ';' | '(' | ')' | '[' | ']' | '<' | '>')
        });
        if cleaned.len() < 4 || cleaned.contains('T') || cleaned.contains('t') {
            continue;
        }
        let colon_count = cleaned.bytes().filter(|&b| b == b':').count();
        if colon_count < 2 {
            continue;
        }
        let looks_hex_v6 = cleaned
            .bytes()
            .all(|b| b.is_ascii_hexdigit() || b == b':');
        if looks_hex_v6 && (cleaned.contains("::") || colon_count >= 5) {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests;
