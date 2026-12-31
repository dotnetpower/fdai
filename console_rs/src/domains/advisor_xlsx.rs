// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust Excel (`.xlsx`) workbook builder for FDAI Advisor (`GET /api/v1/advisor/export?format=xlsx`).
//!
//! Separated from `advisor.rs` to respect the 2,000-line SRP ceiling while sharing `fdai-xlsx-export`
//! directly with Evidence Reports and `fdaictl`.

use std::collections::BTreeMap;

use fdai_contracts::xlsx_workbook::{
    CellValue, ChartKind, ChartSeriesSpec, ChartSpec, ColumnKind, ColumnSpec, ColumnTotal,
    DetailSheetSpec, HighlightItem, KpiCardSpec, KpiValueSource, MeasurementState, SheetCategory,
    SummarySpec, Tone, ValueFormat, WorkbookLocale, WorkbookMeta, WorkbookSpec,
    XLSX_WORKBOOK_SPEC_SCHEMA_VERSION,
};

use crate::repos::advisor::{sum_measured_savings, EvaluatedRuleSummary, EvaluationSnapshot};

/// Builds a canonical executive [`WorkbookSpec`] from an Advisor evaluation snapshot.
pub(crate) fn build_advisor_workbook_spec(
    snap: &EvaluationSnapshot,
    rules: &[&EvaluatedRuleSummary],
    pillar_filter: &str,
    locale: WorkbookLocale,
) -> WorkbookSpec {
    let total_active: usize = rules.iter().map(|r| r.active_count).sum();
    let total_evaluated: usize = rules.iter().map(|r| r.total_evaluated).sum();
    let total_savings = sum_measured_savings(rules.iter().map(|r| r.total_yearly_savings_usd))
        .filter(|_| snap.measured);
    let unmeasured_savings: usize = rules.iter().map(|r| r.savings_unmeasured_count).sum();

    let rec_sheet = build_recommendations_sheet(rules, locale);
    let (pillar_sheet, pillar_chart) = build_pillar_summary_sheet(snap, rules, locale);
    let impact_chart = build_impact_doughnut(rules, locale);
    let highlights = build_advisor_highlights(rules, snap.measured, locale);

    let overall_cell = match (snap.measured, snap.overall_score_pct) {
        (true, Some(score)) => CellValue::Float((score / 100.0).clamp(0.0, 1.0)),
        _ => CellValue::NotMeasured,
    };
    let overall_fmt = if matches!(overall_cell, CellValue::Float(_)) {
        ValueFormat::Percent
    } else {
        ValueFormat::NotMeasured
    };
    let overall_tone = match (snap.measured, snap.overall_score_pct) {
        (true, Some(s)) if s >= 85.0 => Tone::Positive,
        (true, Some(s)) if s >= 70.0 => Tone::Info,
        (true, Some(_)) => Tone::Warning,
        _ => Tone::Neutral,
    };

    let kpi_cards = vec![
        KpiCardSpec {
            label: locale
                .pick("Well-Architected Score", "5대 영역 종합 점수")
                .to_string(),
            value: KpiValueSource::Static {
                value: overall_cell,
            },
            format: overall_fmt,
            delta_note: if snap.measured {
                match locale {
                    WorkbookLocale::Ko => {
                        format!("실측 리소스 {}개 기준", snap.total_inventory_resources)
                    }
                    WorkbookLocale::En => {
                        format!("Across {} measured resources", snap.total_inventory_resources)
                    }
                }
            } else {
                locale
                    .pick(
                        "Not measured (live inventory unconfigured)",
                        "미측정 (실측 인벤토리 미연동)",
                    )
                    .to_string()
            },
            tone: overall_tone,
            target_sheet_id: Some(String::from("pillar_summary")),
        },
        KpiCardSpec {
            label: locale
                .pick("Active Recommendations", "활성 권장 조치")
                .to_string(),
            value: KpiValueSource::SheetSum {
                sheet_id: String::from("recommendations"),
                column: 5,
                cached_value: total_active as f64,
            },
            format: ValueFormat::Integer,
            delta_note: match locale {
                WorkbookLocale::Ko => format!("전체 {}개 규칙 · 평가 {}건", rules.len(), total_evaluated),
                WorkbookLocale::En => format!("{} rules · {} evaluated", rules.len(), total_evaluated),
            },
            tone: if total_active == 0 {
                Tone::Positive
            } else {
                Tone::Warning
            },
            target_sheet_id: Some(String::from("recommendations")),
        },
        KpiCardSpec {
            label: locale
                .pick("Annual Savings (USD)", "연간 절감액 (USD)")
                .to_string(),
            value: match total_savings {
                Some(usd) => KpiValueSource::SheetSum {
                    sheet_id: String::from("recommendations"),
                    column: 9,
                    cached_value: usd,
                },
                None => KpiValueSource::Static {
                    value: CellValue::NotMeasured,
                },
            },
            format: if total_savings.is_some() {
                ValueFormat::CurrencyUsd
            } else {
                ValueFormat::NotMeasured
            },
            delta_note: match locale {
                WorkbookLocale::Ko => format!(
                    "실제 비용이 있는 리소스만 계산 · 절감액을 측정하지 못한 항목 {unmeasured_savings}건"
                ),
                WorkbookLocale::En => format!(
                    "Only resources with a measured cost; {unmeasured_savings} finding(s) not measured"
                ),
            },
            tone: Tone::Info,
            target_sheet_id: Some(String::from("recommendations")),
        },
    ];

    let mut charts = Vec::new();
    if let Some(c) = pillar_chart {
        charts.push(c);
    }
    if let Some(c) = impact_chart {
        charts.push(c);
    }

    let savings_text = match (total_savings, locale) {
        (Some(usd), WorkbookLocale::Ko) => format!("실제 비용으로 계산한 연간 절감액은 ${usd:.2}"),
        (Some(usd), WorkbookLocale::En) => {
            format!("annual savings of ${usd:.2} computed from measured cost")
        }
        (None, WorkbookLocale::Ko) => String::from("연간 절감액은 미측정"),
        (None, WorkbookLocale::En) => String::from("annual savings not measured"),
    };
    let narrative = match (locale, snap.measured) {
        (WorkbookLocale::Ko, true) => format!(
            "필터 '{pillar_filter}' 기준 Azure Well-Architected 5대 영역(신뢰성·보안·비용·운영·성능) 실측 평가 결과입니다. 총 {}개 규칙에서 활성 개선 항목 {}건이 식별되었으며, {savings_text}입니다.",
            rules.len(),
            total_active
        ),
        (WorkbookLocale::Ko, false) => format!(
            "필터 '{pillar_filter}' 기준 Advisor 규칙 카탈로그({}개 규칙) 내보내기입니다. 현재 라이브 인벤토리 데이터베이스가 연결되지 않아 점수와 비용 지표는 0으로 대체하지 않고 '미측정'으로 정직하게 표기했습니다.",
            rules.len()
        ),
        (WorkbookLocale::En, true) => format!(
            "Measured Azure Well-Architected evaluation (filter: '{pillar_filter}') across {} rules. Identified {} active recommendation instance(s) with {savings_text}.",
            rules.len(),
            total_active
        ),
        (WorkbookLocale::En, false) => format!(
            "Advisor rule catalog export ({} rules, filter: '{pillar_filter}'). Live inventory database is unconfigured, so scores and cost figures are explicitly marked Not Measured rather than substituted with zero.",
            rules.len()
        ),
    };

    WorkbookSpec {
        schema_version: XLSX_WORKBOOK_SPEC_SCHEMA_VERSION.to_string(),
        meta: WorkbookMeta {
            title: locale
                .pick(
                    "FDAI Well-Architected Advisor Report",
                    "FDAI 아키텍처 권장 조치 (Advisor) 보고서",
                )
                .to_string(),
            subtitle: match locale {
                WorkbookLocale::Ko => {
                    format!("5대 영역 필터: {pillar_filter} · 규칙 {}개 · 읽기 전용 스냅샷", rules.len())
                }
                WorkbookLocale::En => {
                    format!("Pillar filter: {pillar_filter} · {} rules · Read-only snapshot", rules.len())
                }
            },
            organization: String::from("FDAI Autonomous Operations Control Plane"),
            locale,
            window: locale.pick("Point-in-time", "실시간 스냅샷").to_string(),
            scope: pillar_filter.to_string(),
            generated_at: if snap.observed_at.trim().is_empty() {
                String::from("1970-01-01T00:00:00Z")
            } else {
                snap.observed_at.clone()
            },
            measurement_state: if snap.measured {
                MeasurementState::Measured
            } else {
                MeasurementState::NotMeasured
            },
            report_id: snap.snapshot_id.clone(),
            source_digest: None,
        },
        summary: SummarySpec {
            sheet_name: Some(String::from("Summary")),
            executive_narrative: narrative,
            kpi_cards,
            highlights,
            charts,
            include_toc: true,
        },
        sheets: vec![rec_sheet, pillar_sheet],
    }
}

fn savings_cell(savings: Option<f64>) -> CellValue {
    savings.map_or(CellValue::NotMeasured, CellValue::Float)
}

/// The saving part of a highlight, for cost rules only: the other rules promise no saving.
fn savings_note(rule: &EvaluatedRuleSummary, locale: WorkbookLocale) -> String {
    match rule.total_yearly_savings_usd {
        Some(usd) => match locale {
            WorkbookLocale::Ko => format!("연간 절감 ${usd:.0} · "),
            WorkbookLocale::En => format!("${usd:.0}/yr saving · "),
        },
        None if rule.savings_unmeasured_count > 0 => locale
            .pick("saving not measured · ", "절감액 미측정 · ")
            .to_string(),
        None => String::new(),
    }
}

fn build_recommendations_sheet(
    rules: &[&EvaluatedRuleSummary],
    locale: WorkbookLocale,
) -> DetailSheetSpec {
    let rows: Vec<Vec<CellValue>> = rules
        .iter()
        .map(|r| {
            let title = match locale {
                WorkbookLocale::Ko => r.title_ko.as_str(),
                WorkbookLocale::En => r.title_en.as_str(),
            };
            let completion = if r.total_evaluated > 0 {
                CellValue::Float((r.completion_pct / 100.0).clamp(0.0, 1.0))
            } else {
                CellValue::NotMeasured
            };
            vec![
                CellValue::text(&r.id),
                CellValue::text(pillar_label(&r.pillar, locale)),
                CellValue::text(impact_label(&r.impact, locale)),
                CellValue::text(title),
                CellValue::text(&r.owner_agent),
                CellValue::Integer(r.active_count as i64),
                CellValue::Integer(r.total_evaluated as i64),
                completion,
                CellValue::Float((r.potential_score_increase_pct / 100.0).clamp(0.0, 1.0)),
                savings_cell(r.total_yearly_savings_usd),
                CellValue::text(&r.waf_ref),
                CellValue::text(r.retirement_date.as_deref().unwrap_or("-")),
            ]
        })
        .collect();

    DetailSheetSpec {
        id: String::from("recommendations"),
        name: locale
            .pick("Recommendations", "권장 조치 목록")
            .to_string(),
        title: locale
            .pick(
                "Well-Architected Recommendations & Savings Ledger",
                "Azure Well-Architected 권장 조치 · 절감 상세 목록",
            )
            .to_string(),
        description: locale
            .pick(
                "Per-rule impact severity, active vs evaluated resource counts, completion progress bars, and annual USD savings.",
                "규칙별 영향도 배지, 활성/평가 리소스 건수, 준수 완료율(데이터 바), 연간 절감액을 정리했습니다.",
            )
            .to_string(),
        category: SheetCategory::Operations,
        columns: vec![
            col_spec(locale.pick("Rule ID", "규칙 ID"), ColumnKind::Text, Some(24.0), false, ColumnTotal::Count),
            col_spec(locale.pick("Pillar", "영역"), ColumnKind::Text, Some(15.0), false, ColumnTotal::None),
            col_spec(locale.pick("Impact", "영향도"), ColumnKind::StatusBadge, Some(14.0), false, ColumnTotal::None),
            col_spec(locale.pick("Recommendation", "권장 조치"), ColumnKind::Text, Some(38.0), true, ColumnTotal::None),
            col_spec(locale.pick("Owner Agent", "담당 에이전트"), ColumnKind::Text, Some(14.0), false, ColumnTotal::None),
            col_spec(locale.pick("Active", "활성 리소스"), ColumnKind::Integer, None, false, ColumnTotal::Sum),
            col_spec(locale.pick("Evaluated", "평가 리소스"), ColumnKind::Integer, None, false, ColumnTotal::Sum),
            col_spec(locale.pick("Completion", "완료율"), ColumnKind::DataBar, Some(15.0), false, ColumnTotal::Average),
            col_spec(locale.pick("Score Lift", "점수 상승"), ColumnKind::Percent, None, false, ColumnTotal::Sum),
            col_spec(locale.pick("Annual Savings", "연간 절감"), ColumnKind::CurrencyUsd, Some(16.0), false, ColumnTotal::Sum),
            col_spec(locale.pick("WAF Ref", "WAF 참조"), ColumnKind::Text, Some(20.0), false, ColumnTotal::None),
            col_spec(locale.pick("Retirement", "은퇴 예정일"), ColumnKind::Text, Some(14.0), false, ColumnTotal::None),
        ],
        rows,
        freeze_header: true,
        show_totals_row: true,
    }
}

fn build_pillar_summary_sheet(
    snap: &EvaluationSnapshot,
    rules: &[&EvaluatedRuleSummary],
    locale: WorkbookLocale,
) -> (DetailSheetSpec, Option<ChartSpec>) {
    struct Agg {
        rules_count: usize,
        active: usize,
        evaluated: usize,
        savings: Option<f64>,
        score_lift: f64,
    }
    let mut by_pillar: BTreeMap<String, Agg> = BTreeMap::new();
    for r in rules {
        let entry = by_pillar.entry(r.pillar.clone()).or_insert(Agg {
            rules_count: 0,
            active: 0,
            evaluated: 0,
            savings: None,
            score_lift: 0.0,
        });
        entry.rules_count += 1;
        entry.active += r.active_count;
        entry.evaluated += r.total_evaluated;
        entry.savings = sum_measured_savings([entry.savings, r.total_yearly_savings_usd].into_iter());
        entry.score_lift += r.potential_score_increase_pct;
    }

    let mut rows = Vec::new();
    let mut chart_cats = Vec::new();
    let mut chart_active = Vec::new();
    let mut chart_scores = Vec::new();

    for (pillar, agg) in &by_pillar {
        let label = pillar_label(pillar, locale).to_string();
        let score_pct = snap
            .pillar_scores
            .get(pillar)
            .and_then(|v| v.get("score_pct"))
            .and_then(serde_json::Value::as_f64);
        let score_cell = match (snap.measured, score_pct) {
            (true, Some(s)) => CellValue::Float((s / 100.0).clamp(0.0, 1.0)),
            _ => CellValue::NotMeasured,
        };
        rows.push(vec![
            CellValue::text(&label),
            CellValue::Integer(agg.rules_count as i64),
            CellValue::Integer(agg.active as i64),
            CellValue::Integer(agg.evaluated as i64),
            score_cell,
            CellValue::Float((agg.score_lift / 100.0).clamp(0.0, 1.0)),
            savings_cell(agg.savings.filter(|_| snap.measured)),
        ]);
        chart_cats.push(label);
        chart_active.push(agg.active as f64);
        if let Some(s) = score_pct {
            chart_scores.push(s / 100.0);
        }
    }

    let chart = if !chart_cats.is_empty() {
        if snap.measured && chart_scores.len() == chart_cats.len() {
            Some(ChartSpec {
                title: locale
                    .pick("Well-Architected Score by Pillar", "5대 영역별 실측 점수")
                    .to_string(),
                subtitle: None,
                kind: ChartKind::Column,
                categories: chart_cats,
                series: vec![ChartSeriesSpec {
                    name: locale.pick("Score (%)", "점수 (%)").to_string(),
                    values: chart_scores,
                    color_hex: Some(String::from("#0F766E")),
                }],
                value_format: ValueFormat::Percent,
                show_data_labels: true,
            })
        } else {
            Some(ChartSpec {
                title: locale
                    .pick("Recommendations by Pillar", "5대 영역별 규칙 분포")
                    .to_string(),
                subtitle: None,
                kind: ChartKind::Column,
                categories: chart_cats,
                series: vec![ChartSeriesSpec {
                    name: locale.pick("Active Items", "활성 권장").to_string(),
                    values: chart_active,
                    color_hex: Some(String::from("#5B328A")),
                }],
                value_format: ValueFormat::Integer,
                show_data_labels: true,
            })
        }
    } else {
        None
    };

    let sheet = DetailSheetSpec {
        id: String::from("pillar_summary"),
        name: locale
            .pick("Pillar Summary", "5대 영역 요약")
            .to_string(),
        title: locale
            .pick(
                "Well-Architected 5-Pillar Scorecard Summary",
                "Azure Well-Architected 5대 영역 스코어카드 요약",
            )
            .to_string(),
        description: locale
            .pick(
                "Aggregated rule counts, active resources, pillar scores, and annual savings by Well-Architected pillar.",
                "신뢰성·보안·비용·운영·성능 5대 영역별 규칙 수, 활성 리소스, 점수(데이터 바), 연간 절감 합계를 집계했습니다.",
            )
            .to_string(),
        category: SheetCategory::Governance,
        columns: vec![
            col_spec(locale.pick("Pillar", "영역"), ColumnKind::Text, Some(18.0), false, ColumnTotal::Count),
            col_spec(locale.pick("Rules", "규칙 수"), ColumnKind::Integer, None, false, ColumnTotal::Sum),
            col_spec(locale.pick("Active Resources", "활성 리소스"), ColumnKind::Integer, None, false, ColumnTotal::Sum),
            col_spec(locale.pick("Evaluated", "평가 리소스"), ColumnKind::Integer, None, false, ColumnTotal::Sum),
            col_spec(locale.pick("Pillar Score", "영역 점수"), ColumnKind::DataBar, Some(15.0), false, ColumnTotal::Average),
            col_spec(locale.pick("Potential Lift", "점수 상승 여력"), ColumnKind::Percent, None, false, ColumnTotal::Sum),
            col_spec(locale.pick("Annual Savings", "연간 절감"), ColumnKind::CurrencyUsd, Some(16.0), false, ColumnTotal::Sum),
        ],
        rows,
        freeze_header: true,
        show_totals_row: true,
    };

    (sheet, chart)
}

fn build_impact_doughnut(
    rules: &[&EvaluatedRuleSummary],
    locale: WorkbookLocale,
) -> Option<ChartSpec> {
    let mut counts: BTreeMap<&'static str, usize> = BTreeMap::new();
    for r in rules {
        let label = impact_label(&r.impact, locale);
        *counts.entry(label).or_insert(0) += 1;
    }
    if counts.len() < 2 {
        return None;
    }
    let categories: Vec<String> = counts.keys().map(|k| (*k).to_string()).collect();
    let values: Vec<f64> = counts.values().map(|&v| v as f64).collect();
    Some(ChartSpec {
        title: locale
            .pick("Rule Distribution by Impact", "영향도별 권장 규칙 비중")
            .to_string(),
        subtitle: None,
        kind: ChartKind::Doughnut,
        categories,
        series: vec![ChartSeriesSpec {
            name: locale.pick("Rules", "규칙 수").to_string(),
            values,
            color_hex: None,
        }],
        value_format: ValueFormat::Integer,
        show_data_labels: true,
    })
}

fn build_advisor_highlights(
    rules: &[&EvaluatedRuleSummary],
    measured: bool,
    locale: WorkbookLocale,
) -> Vec<HighlightItem> {
    let mut prioritized: Vec<&EvaluatedRuleSummary> = rules.to_vec();
    prioritized.sort_by(|a, b| {
        b.active_count
            .cmp(&a.active_count)
            .then_with(|| {
                b.total_yearly_savings_usd
                    .partial_cmp(&a.total_yearly_savings_usd)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .then_with(|| a.id.cmp(&b.id))
    });

    let mut items: Vec<HighlightItem> = prioritized
        .into_iter()
        .take(4)
        .map(|r| {
            let title = match locale {
                WorkbookLocale::Ko => r.title_ko.as_str(),
                WorkbookLocale::En => r.title_en.as_str(),
            };
            let sev = match r.impact.to_ascii_lowercase().as_str() {
                "high" | "critical" => Tone::Critical,
                "medium" => Tone::Warning,
                _ => Tone::Info,
            };
            HighlightItem {
                severity: sev,
                category: pillar_label(&r.pillar, locale).to_string(),
                headline: title.to_string(),
                detail: if measured {
                    match locale {
                        WorkbookLocale::Ko => format!(
                            "활성 리소스 {}건 · {}담당 {}",
                            r.active_count, savings_note(r, locale), r.owner_agent
                        ),
                        WorkbookLocale::En => format!(
                            "{} active resources · {}owner {}",
                            r.active_count, savings_note(r, locale), r.owner_agent
                        ),
                    }
                } else {
                    match locale {
                        WorkbookLocale::Ko => format!("WAF 기준 {} · 담당 {}", r.waf_ref, r.owner_agent),
                        WorkbookLocale::En => format!("WAF ref {} · owner {}", r.waf_ref, r.owner_agent),
                    }
                },
                recommended_action: match locale {
                    WorkbookLocale::Ko => r.remediation_ko.clone(),
                    WorkbookLocale::En => {
                        format!("Review {} ({}) in FDAI Governance > Rules.", r.id, r.waf_ref)
                    }
                },
                target_sheet_id: Some(String::from("recommendations")),
            }
        })
        .collect();

    if items.is_empty() {
        items.push(HighlightItem {
            severity: Tone::Positive,
            category: locale.pick("Advisor", "권장 조치").to_string(),
            headline: locale
                .pick(
                    "No open Well-Architected recommendations for the selected filter",
                    "선택한 필터 기준 활성 권장 조치가 없습니다",
                )
                .to_string(),
            detail: locale
                .pick(
                    "All evaluated resources currently satisfy the selected rules.",
                    "평가 대상 리소스가 선택한 규칙 기준을 충족하고 있습니다.",
                )
                .to_string(),
            recommended_action: locale
                .pick(
                    "Widen pillar or resource-group filters to review full portfolio coverage.",
                    "전체 포트폴리오 점검을 위해 영역 또는 리소스 그룹 필터를 확장하세요.",
                )
                .to_string(),
            target_sheet_id: Some(String::from("pillar_summary")),
        });
    }

    items
}

fn pillar_label(raw: &str, locale: WorkbookLocale) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "reliability" => locale.pick("Reliability", "신뢰성"),
        "security" => locale.pick("Security", "보안"),
        "cost" => locale.pick("Cost", "비용"),
        "operational_excellence" | "operations" => locale.pick("Operations", "운영 우수성"),
        "performance" => locale.pick("Performance", "성능 효율성"),
        _ => locale.pick("Other", "기타"),
    }
}

fn impact_label(raw: &str, locale: WorkbookLocale) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "critical" => locale.pick("Critical", "긴급"),
        "high" => locale.pick("High", "높음"),
        "medium" => locale.pick("Medium", "보통"),
        "low" => locale.pick("Low", "낮음"),
        _ => locale.pick("Info", "정보"),
    }
}

fn col_spec(
    header: &str,
    kind: ColumnKind,
    min_width: Option<f64>,
    wrap_text: bool,
    total: ColumnTotal,
) -> ColumnSpec {
    ColumnSpec {
        header: header.to_string(),
        kind,
        min_width,
        max_width: if wrap_text { Some(46.0) } else { None },
        wrap_text,
        total,
    }
}
