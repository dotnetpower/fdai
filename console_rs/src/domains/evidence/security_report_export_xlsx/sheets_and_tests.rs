// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#[allow(unused_imports)]
use super::*;

pub(super) fn build_kpi_cards(m: &ExtractedSecurityMetrics, locale: WorkbookLocale) -> Vec<KpiCardSpec> {
    let total_entra_events = if m.entra_measured {
        Some(m.signins_evaluated.unwrap_or(0) + m.audit_events_evaluated.unwrap_or(0))
    } else {
        None
    };

    let high_risk_signals = if m.entra_measured {
        let from_fields = m.critical_signals.unwrap_or(0) + m.high_signals.unwrap_or(0);
        if from_fields > 0 || m.critical_signals.is_some() || m.high_signals.is_some() {
            Some(from_fields)
        } else {
            let inferred: u64 = m
                .categories
                .iter()
                .filter(|c| {
                    let s = c.severity.to_ascii_lowercase();
                    s == "critical" || s == "high"
                })
                .map(|c| c.count)
                .sum();
            Some(inferred)
        }
    } else {
        None
    };

    let priv_and_cred_changes = if m.entra_measured
        && (m.privileged_role_changes.is_some()
            || m.app_credential_changes.is_some()
            || m.ca_policy_changes.is_some())
    {
        Some(
            m.privileged_role_changes.unwrap_or(0)
                + m.app_credential_changes.unwrap_or(0)
                + m.ca_policy_changes.unwrap_or(0),
        )
    } else {
        None
    };

    let integrity_label = match m.audit_integrity_status.as_str() {
        "verified" => locale.pick("Zero-PII · Verified", "Zero-PII · 무결성 검증"),
        "tampered" => locale.pick("Integrity Alert", "무결성 경고"),
        _ => locale.pick("Zero-PII · Advisory", "Zero-PII · 자문 기준"),
    };

    vec![
        KpiCardSpec {
            label: locale
                .pick("Entra Evaluated Events", "Entra 평가 이벤트")
                .to_string(),
            value: KpiValueSource::Static {
                value: total_entra_events
                    .map(|v| CellValue::Integer(v as i64))
                    .unwrap_or(CellValue::NotMeasured),
            },
            format: if total_entra_events.is_some() {
                ValueFormat::Integer
            } else {
                ValueFormat::NotMeasured
            },
            delta_note: match (m.signins_evaluated, m.audit_events_evaluated, locale) {
                (Some(s), Some(a), WorkbookLocale::Ko) => {
                    format!("로그인 {s}건 · 디렉터리 감사 {a}건")
                }
                (Some(s), Some(a), WorkbookLocale::En) => {
                    format!("Sign-ins {s} · Directory audit {a}")
                }
                _ => locale
                    .pick("Entra telemetry not collected", "Entra 로그 미수집")
                    .to_string(),
            },
            tone: if total_entra_events.is_some() {
                Tone::Info
            } else {
                Tone::Neutral
            },
            target_sheet_id: Some(String::from("detection_categories")),
        },
        KpiCardSpec {
            label: locale
                .pick("High-Risk Anomaly Signals", "고위험 이상 신호")
                .to_string(),
            value: KpiValueSource::Static {
                value: high_risk_signals
                    .map(|v| CellValue::Integer(v as i64))
                    .unwrap_or(CellValue::NotMeasured),
            },
            format: if high_risk_signals.is_some() {
                ValueFormat::Integer
            } else {
                ValueFormat::NotMeasured
            },
            delta_note: match (m.critical_signals, m.high_signals, locale) {
                (Some(c), Some(h), WorkbookLocale::Ko) => format!("긴급 {c}건 · 높음 {h}건"),
                (Some(c), Some(h), WorkbookLocale::En) => format!("Critical {c} · High {h}"),
                _ => locale
                    .pick(
                        "Measured when Entra stream active",
                        "Entra 수집 활성화 시 측정",
                    )
                    .to_string(),
            },
            tone: match high_risk_signals {
                Some(v) if v >= 10 => Tone::Critical,
                Some(v) if v > 0 => Tone::Warning,
                Some(_) => Tone::Positive,
                None => Tone::Neutral,
            },
            target_sheet_id: Some(String::from("daily_anomalies")),
        },
        KpiCardSpec {
            label: locale
                .pick("Role / App Cred / CA Changes", "권한 · 앱 자격증명 변경")
                .to_string(),
            value: KpiValueSource::Static {
                value: priv_and_cred_changes
                    .map(|v| CellValue::Integer(v as i64))
                    .unwrap_or(CellValue::NotMeasured),
            },
            format: if priv_and_cred_changes.is_some() {
                ValueFormat::Integer
            } else {
                ValueFormat::NotMeasured
            },
            delta_note: match locale {
                WorkbookLocale::Ko => format!(
                    "권한 {} · 앱 키 {} · CA 정책 {}",
                    opt_u64_label(m.privileged_role_changes, locale),
                    opt_u64_label(m.app_credential_changes, locale),
                    opt_u64_label(m.ca_policy_changes, locale),
                ),
                WorkbookLocale::En => format!(
                    "Role {} · App cred {} · CA {}",
                    opt_u64_label(m.privileged_role_changes, locale),
                    opt_u64_label(m.app_credential_changes, locale),
                    opt_u64_label(m.ca_policy_changes, locale),
                ),
            },
            tone: match priv_and_cred_changes {
                Some(v) if v >= 5 => Tone::Critical,
                Some(v) if v > 0 => Tone::Warning,
                Some(_) => Tone::Positive,
                None => Tone::Neutral,
            },
            target_sheet_id: Some(String::from("sp_secret_tracking")),
        },
        KpiCardSpec {
            label: locale
                .pick("Confirmed CVEs / Code Crit-High", "확인된 취약점 (CVE·KEV)")
                .to_string(),
            value: KpiValueSource::Static {
                value: CellValue::Integer(m.confirmed_cve_count as i64),
            },
            format: ValueFormat::Integer,
            delta_note: match locale {
                _ if !m.risks_read => risks_unread_note(locale).to_string(),
                WorkbookLocale::Ko => {
                    format!("코드 보안 중요·높음 {}건 별도 집계", m.code_sec_crit_high)
                }
                WorkbookLocale::En => {
                    format!("Code security critical/high: {}", m.code_sec_crit_high)
                }
            },
            tone: if m.confirmed_cve_count > 0 {
                Tone::Critical
            } else if m.code_sec_crit_high > 0 {
                Tone::Warning
            } else {
                Tone::Positive
            },
            target_sheet_id: Some(String::from("cve_and_exposure")),
        },
        KpiCardSpec {
            label: locale
                .pick(
                    "Exposure & Pre-Check Signals",
                    "노출 · 연계 위험 & 사전 점검",
                )
                .to_string(),
            value: KpiValueSource::Static {
                value: CellValue::Integer((m.exposure_risk_count + m.precheck_signal_count) as i64),
            },
            format: ValueFormat::Integer,
            delta_note: match locale {
                _ if !m.risks_read => risks_unread_note(locale).to_string(),
                WorkbookLocale::Ko => format!(
                    "노출·연계 위험 {}건 · 사전 점검 {}건",
                    m.exposure_risk_count, m.precheck_signal_count
                ),
                WorkbookLocale::En => format!(
                    "Exposure {} · Pre-check {}",
                    m.exposure_risk_count, m.precheck_signal_count
                ),
            },
            tone: if m.exposure_risk_count > 0 {
                Tone::Warning
            } else {
                Tone::Positive
            },
            target_sheet_id: Some(String::from("cve_and_exposure")),
        },
        KpiCardSpec {
            label: locale
                .pick("Zero-PII & Audit Integrity", "Zero-PII · 감사 무결성")
                .to_string(),
            value: KpiValueSource::Static {
                value: CellValue::text(integrity_label),
            },
            format: ValueFormat::Text,
            delta_note: match locale {
                WorkbookLocale::Ko => format!(
                    "미수집 소스 {}건 명시 · 읽기 전용 자문",
                    m.unobserved_sources.len()
                ),
                WorkbookLocale::En => format!(
                    "{} unobserved source(s) disclosed · Read-only",
                    m.unobserved_sources.len()
                ),
            },
            tone: if m.audit_integrity_status == "tampered" || !m.zero_pii_enforced {
                Tone::Critical
            } else if m.audit_integrity_status == "verified" && m.zero_pii_enforced {
                Tone::Positive
            } else {
                Tone::Info
            },
            target_sheet_id: Some(String::from("glossary_guide")),
        },
    ]
}

pub(super) fn build_charts(m: &ExtractedSecurityMetrics, locale: WorkbookLocale) -> Vec<ChartSpec> {
    let mut charts = Vec::new();

    if !m.categories.is_empty() {
        let mut labels = Vec::new();
        let mut counts = Vec::new();
        for row in m.categories.iter().take(10) {
            labels.push(localize_category_label(&row.category, locale));
            counts.push(row.count as f64);
        }
        charts.push(ChartSpec {
            title: locale
                .pick(
                    "Detection Category Distribution",
                    "탐지 카테고리별 보안 이벤트 분포",
                )
                .to_string(),
            subtitle: Some(
                locale
                    .pick(
                        "Entra sign-in, directory audit, and security posture categories",
                        "Entra 로그인 · 디렉터리 감사 · 보안 태세 상위 카테고리",
                    )
                    .to_string(),
            ),
            kind: ChartKind::Column,
            categories: labels,
            series: vec![ChartSeriesSpec {
                name: locale.pick("Events", "탐지 건수").to_string(),
                values: counts,
                color_hex: Some(String::from("#0F766E")),
            }],
            value_format: ValueFormat::Integer,
            show_data_labels: true,
        });
    }

    if !m.daily_anomalies.is_empty() {
        let dates: Vec<String> = m.daily_anomalies.iter().map(|d| d.date.clone()).collect();
        let anomalies: Vec<f64> = m
            .daily_anomalies
            .iter()
            .map(|d| d.high_risk_signals as f64)
            .collect();
        let audits: Vec<f64> = m
            .daily_anomalies
            .iter()
            .map(|d| d.audit_changes as f64)
            .collect();
        charts.push(ChartSpec {
            title: locale
                .pick(
                    "Daily Anomaly & Audit Spike Trend",
                    "일자별 고위험 이상 신호 · 감사 변경 추이",
                )
                .to_string(),
            subtitle: Some(
                locale
                    .pick(
                        "UTC daily bucket counts highlighting spike windows",
                        "UTC 일자 기준 고위험 신호 및 권한·앱 감사 변경 추세",
                    )
                    .to_string(),
            ),
            kind: if dates.len() >= 4 {
                ChartKind::Line
            } else {
                ChartKind::Column
            },
            categories: dates,
            series: vec![
                ChartSeriesSpec {
                    name: locale
                        .pick("High-Risk Signals", "고위험 이상 신호")
                        .to_string(),
                    values: anomalies,
                    color_hex: Some(String::from("#B91C1C")),
                },
                ChartSeriesSpec {
                    name: locale.pick("Audit Changes", "감사 변경").to_string(),
                    values: audits,
                    color_hex: Some(String::from("#6D28D9")),
                },
            ],
            value_format: ValueFormat::Integer,
            show_data_labels: true,
        });
    }

    let tier_buckets = [
        (
            locale
                .pick("Confirmed CVE/KEV", "① 확인된 취약점 (CVE·KEV)")
                .to_string(),
            m.confirmed_cve_count as f64,
        ),
        (
            locale
                .pick("Exposure & Attack-Path", "② 노출 · 연계 위험")
                .to_string(),
            m.exposure_risk_count as f64,
        ),
        (
            locale
                .pick("Pre-Check Signals", "③ 사전 점검 신호")
                .to_string(),
            m.precheck_signal_count as f64,
        ),
    ];
    let non_zero: Vec<(String, f64)> = tier_buckets.into_iter().filter(|(_, v)| *v > 0.0).collect();
    if non_zero.len() >= 2 {
        charts.push(ChartSpec {
            title: locale
                .pick(
                    "3-Tier Risk & Surface Breakdown",
                    "3계층 보안 위험 구성 비중",
                )
                .to_string(),
            subtitle: Some(
                locale
                    .pick(
                        "Strict separation between confirmed CVEs, exposure paths, and pre-checks",
                        "확인된 취약점과 노출·연계 위험, 사전 점검 신호의 엄격한 분리 집계",
                    )
                    .to_string(),
            ),
            kind: ChartKind::Doughnut,
            categories: non_zero.iter().map(|(k, _)| k.clone()).collect(),
            series: vec![ChartSeriesSpec {
                name: locale.pick("Items", "건수").to_string(),
                values: non_zero.iter().map(|(_, v)| *v).collect(),
                color_hex: None,
            }],
            value_format: ValueFormat::Integer,
            show_data_labels: true,
        });
    }

    charts
}

pub(super) fn build_highlights(m: &ExtractedSecurityMetrics, locale: WorkbookLocale) -> Vec<HighlightItem> {
    let mut items = Vec::new();

    if m.confirmed_cve_count > 0 {
        items.push(HighlightItem {
            severity: Tone::Critical,
            category: locale
                .pick("Confirmed CVE/KEV", "확인된 취약점 (CVE·KEV)")
                .to_string(),
            headline: match locale {
                WorkbookLocale::Ko => {
                    format!("확인된 등록 취약점(CVE·KEV) {}건이 식별되었습니다", m.confirmed_cve_count)
                }
                WorkbookLocale::En => {
                    format!(
                        "{} confirmed registered vulnerability (CVE/KEV) item(s) detected",
                        m.confirmed_cve_count
                    )
                }
            },
            detail: locale
                .pick(
                    "Confirmed CVEs are separated from exposure risks so patch prioritization remains verifiable.",
                    "확인된 취약점(CVE·KEV)은 노출·연계 위험과 분리 집계되어 우선 패치 근거로 바로 활용할 수 있습니다.",
                )
                .to_string(),
            recommended_action: locale
                .pick(
                    "Review CVE & Exposure Risks sheet and initiate operator-approved patch rollout.",
                    "'취약점 · 노출 위험' 시트에서 영향 자산을 확인하고 담당자 승인 후 패치를 적용하세요.",
                )
                .to_string(),
            target_sheet_id: Some(String::from("cve_and_exposure")),
        });
    }

    if let Some(top_cat) = m.categories.first() {
        let tone = match top_cat.severity.to_ascii_lowercase().as_str() {
            "critical" => Tone::Critical,
            "high" => Tone::Warning,
            _ => Tone::Info,
        };
        items.push(HighlightItem {
            severity: tone,
            category: locale.pick("Entra Signal", "Entra 탐지 신호").to_string(),
            headline: match locale {
                WorkbookLocale::Ko => format!(
                    "상위 탐지 카테고리 '{}' ({}건)",
                    localize_category_label(&top_cat.category, locale),
                    top_cat.count
                ),
                WorkbookLocale::En => format!(
                    "Top detection category '{}' ({} events)",
                    localize_category_label(&top_cat.category, locale),
                    top_cat.count
                ),
            },
            detail: top_cat.recommended_action.clone(),
            recommended_action: locale
                .pick(
                    "Inspect Detection Categories and Top Actors (Zero-PII) sheets for correlated bursts.",
                    "'탐지 카테고리' 및 '상위 액터 (가명화)' 시트에서 집중 발생 패턴을 확인하세요.",
                )
                .to_string(),
            target_sheet_id: Some(String::from("detection_categories")),
        });
    }

    let spike_days: Vec<&str> = m
        .daily_anomalies
        .iter()
        .filter(|d| d.spike)
        .map(|d| d.date.as_str())
        .collect();
    if !spike_days.is_empty() {
        items.push(HighlightItem {
            severity: Tone::Warning,
            category: locale.pick("Anomaly Spike", "이상 급증 구간").to_string(),
            headline: match locale {
                WorkbookLocale::Ko => {
                    format!("일자별 이상 급증 구간 {}일 감지 ({})", spike_days.len(), spike_days.join(", "))
                }
                WorkbookLocale::En => format!(
                    "Anomaly spike detected on {} day(s): {}",
                    spike_days.len(),
                    spike_days.join(", ")
                ),
            },
            detail: locale
                .pick(
                    "Daily high-risk anomaly counts exceeded the rolling baseline.",
                    "일별 고위험 이상 신호 건수가 기준 추세 대비 유의미하게 증가했습니다.",
                )
                .to_string(),
            recommended_action: locale
                .pick(
                    "Cross-check spike dates against planned deployments and directory role changes.",
                    "급증 일자와 배포 이력 및 디렉터리 권한 변경 내역을 대조 점검하세요.",
                )
                .to_string(),
            target_sheet_id: Some(String::from("daily_anomalies")),
        });
    }

    if !m.unobserved_sources.is_empty() {
        items.push(HighlightItem {
            severity: Tone::Info,
            category: locale.pick("Coverage Disclosure", "미수집 소스 명시").to_string(),
            headline: match locale {
                WorkbookLocale::Ko => format!(
                    "미수집 데이터 소스 {}건은 0으로 대체하지 않고 미측정으로 표기했습니다",
                    m.unobserved_sources.len()
                ),
                WorkbookLocale::En => format!(
                    "{} unobserved data source(s) explicitly marked Not Measured (never faked as 0)",
                    m.unobserved_sources.len()
                ),
            },
            detail: m.unobserved_sources.join("; "),
            recommended_action: locale
                .pick(
                    "Enable diagnostic log export for listed sources to achieve full measured coverage.",
                    "표기된 소스의 진단 로그 연동을 활성화하면 실측 기반 지표로 자동 전환됩니다.",
                )
                .to_string(),
            target_sheet_id: Some(String::from("glossary_guide")),
        });
    }

    if items.is_empty() {
        items.push(HighlightItem {
            severity: Tone::Positive,
            category: locale.pick("Posture", "보안 태세").to_string(),
            headline: locale
                .pick(
                    "Zero critical alerts recorded under Zero-PII verification boundary",
                    "Zero-PII 검증 경계 내에서 긴급 보안 경고가 탐지되지 않았습니다",
                )
                .to_string(),
            detail: locale
                .pick(
                    "All measured Entra and posture indicators remained within expected operating thresholds.",
                    "실측된 Entra 로그인 · 감사 및 보안 태세 지표가 정상 운영 임계치 이내로 유지되었습니다.",
                )
                .to_string(),
            recommended_action: locale
                .pick(
                    "Retain workbook with its SHA-256 digest for periodic security governance review.",
                    "정기 보안 거버넌스 검토 자료로 SHA-256 확인 코드와 함께 보관하세요.",
                )
                .to_string(),
            target_sheet_id: Some(String::from("plane_metrics")),
        });
    }

    items
}

pub(super) fn build_executive_narrative(
    m: &ExtractedSecurityMetrics,
    is_sample: bool,
    locale: WorkbookLocale,
) -> String {
    let sample_prefix = if is_sample {
        locale.pick("[SAMPLE PREVIEW] ", "[예시 데이터] ")
    } else {
        ""
    };
    let entra_clause = if m.entra_measured {
        let signins = m.signins_evaluated.unwrap_or(0);
        let audits = m.audit_events_evaluated.unwrap_or(0);
        let crit = m.critical_signals.unwrap_or(0);
        let high = m.high_signals.unwrap_or(0);
        match locale {
            WorkbookLocale::Ko => format!(
                "Entra 로그인 {signins}건 및 디렉터리 감사 {audits}건을 분석하여 긴급 {crit}건 · 높음 {high}건의 이상 신호를 식별했습니다."
            ),
            WorkbookLocale::En => format!(
                "Evaluated {signins} Entra sign-in events and {audits} directory audit events, identifying {crit} critical and {high} high anomaly signals."
            ),
        }
    } else {
        locale
            .pick(
                "Entra sign-in and directory audit streams were not collected in this window and are explicitly marked Not Measured.",
                "본 조회 구간에서는 Entra 로그인 · 디렉터리 감사 로그가 수집되지 않아 해당 지표를 0으로 대체하지 않고 미측정으로 표기했습니다.",
            )
            .to_string()
    };

    let risk_clause = match locale {
        WorkbookLocale::Ko => format!(
            "위험 항목은 ① 확인된 취약점(CVE·KEV) {}건, ② 노출 · 연계 위험 {}건, ③ 사전 점검 신호 {}건으로 분리 집계되었으며, 모든 사용자·앱 식별자는 Zero-PII 가명화 경계를 유지합니다.",
            m.confirmed_cve_count, m.exposure_risk_count, m.precheck_signal_count
        ),
        WorkbookLocale::En => format!(
            "Findings are strictly separated into Tier 1 confirmed CVEs/KEVs ({}), Tier 2 exposure & attack-path risks ({}), and Tier 3 pre-check signals ({}) under a Zero-PII pseudonymized boundary.",
            m.confirmed_cve_count, m.exposure_risk_count, m.precheck_signal_count
        ),
    };

    format!("{sample_prefix}{entra_clause} {risk_clause}")
}

pub(super) fn build_detection_categories_sheet(
    m: &ExtractedSecurityMetrics,
    locale: WorkbookLocale,
) -> DetailSheetSpec {
    let total_count: u64 = m.categories.iter().map(|c| c.count).sum();
    let mut rows: Vec<Vec<CellValue>> = m
        .categories
        .iter()
        .map(|row| {
            let share = if total_count > 0 {
                CellValue::Float(row.count as f64 / total_count as f64)
            } else {
                CellValue::NotMeasured
            };
            vec![
                CellValue::text(localize_category_label(&row.category, locale)),
                CellValue::text(localize_plane_label(&row.plane, locale)),
                CellValue::text(localize_severity(&row.severity, locale)),
                CellValue::Integer(row.count as i64),
                share,
                CellValue::text(row.recommended_action.clone()),
            ]
        })
        .collect();

    if rows.is_empty() {
        rows.push(vec![
            CellValue::text(locale.pick("Entra & Security Signals", "Entra · 보안 탐지 신호")),
            CellValue::text(locale.pick("Entra / Posture", "Entra / 보안 태세")),
            CellValue::text(if m.entra_measured {
                locale.pick("Info", "정상")
            } else {
                locale.pick("Not Measured", "미측정")
            }),
            if m.entra_measured {
                CellValue::Integer(0)
            } else {
                CellValue::NotMeasured
            },
            CellValue::NotMeasured,
            CellValue::text(if m.entra_measured {
                locale.pick(
                    "No anomaly categories triggered in the evaluated window.",
                    "조회 구간 내 탐지된 이상 카테고리가 없습니다.",
                )
            } else {
                locale.pick(
                    "Connect Entra SignInLogs and AuditLogs to populate detection categories.",
                    "Entra SignInLogs 및 AuditLogs 연동을 활성화하면 탐지 카테고리가 실측됩니다.",
                )
            }),
        ]);
    }

    DetailSheetSpec {
        id: String::from("detection_categories"),
        name: locale
            .pick("Detection Categories", "탐지 카테고리")
            .to_string(),
        title: locale
            .pick(
                "Entra & Security Detection Categories",
                "Entra · 보안 탐지 카테고리 분포",
            )
            .to_string(),
        description: locale
            .pick(
                "Grouped security anomaly categories across Entra sign-in, directory audit, and posture planes.",
                "Entra 로그인, 디렉터리 감사, 보안 태세 평면의 탐지 카테고리별 이벤트 건수와 권장 조치입니다.",
            )
            .to_string(),
        category: SheetCategory::Security,
        columns: vec![
            col_text(locale.pick("Category", "탐지 카테고리"), Some(28.0), ColumnTotal::Count),
            col_text(locale.pick("Plane", "평면"), Some(18.0), ColumnTotal::None),
            col_kind(locale.pick("Severity", "심각도"), ColumnKind::StatusBadge, ColumnTotal::None),
            col_kind(locale.pick("Event Count", "이벤트 수"), ColumnKind::Integer, ColumnTotal::Sum),
            col_kind(locale.pick("Share %", "비중 %"), ColumnKind::Percent, ColumnTotal::None),
            col_text(locale.pick("Recommended Action", "권장 조치"), Some(40.0), ColumnTotal::None),
        ],
        rows,
        freeze_header: true,
        show_totals_row: true,
    }
}

pub(super) fn build_daily_anomalies_sheet(
    m: &ExtractedSecurityMetrics,
    locale: WorkbookLocale,
) -> DetailSheetSpec {
    let mut rows: Vec<Vec<CellValue>> = m
        .daily_anomalies
        .iter()
        .map(|row| {
            vec![
                CellValue::text(row.date.clone()),
                CellValue::Integer(row.total_events as i64),
                CellValue::Integer(row.high_risk_signals as i64),
                CellValue::Integer(row.audit_changes as i64),
                CellValue::text(if row.spike {
                    locale.pick("SPIKE", "급증 감지")
                } else {
                    locale.pick("Normal", "정상")
                }),
            ]
        })
        .collect();

    if rows.is_empty() {
        rows.push(vec![
            CellValue::text("-"),
            CellValue::NotMeasured,
            CellValue::NotMeasured,
            CellValue::NotMeasured,
            CellValue::text(locale.pick("Not Measured", "미측정")),
        ]);
    }

    DetailSheetSpec {
        id: String::from("daily_anomalies"),
        name: locale
            .pick("Daily Anomaly Trend", "일자별 이상 추이")
            .to_string(),
        title: locale
            .pick(
                "Daily Entra Anomaly & Audit Spike Trend",
                "일자별 Entra 이상 신호 · 감사 변경 추이",
            )
            .to_string(),
        description: locale
            .pick(
                "UTC daily counts of evaluated events, high-risk anomaly signals, directory audit changes, and spike detection.",
                "UTC 일자 기준 평가 이벤트, 고위험 이상 신호, 디렉터리 감사 변경 건수 및 급증 구간 판정입니다.",
            )
            .to_string(),
        category: SheetCategory::Security,
        columns: vec![
            col_text(locale.pick("Date (UTC)", "일자 (UTC)"), Some(15.0), ColumnTotal::Count),
            col_kind(locale.pick("Total Events", "전체 이벤트"), ColumnKind::Integer, ColumnTotal::Sum),
            col_kind(locale.pick("High-Risk Signals", "고위험 신호"), ColumnKind::Integer, ColumnTotal::Sum),
            col_kind(locale.pick("Audit Changes", "감사 변경"), ColumnKind::Integer, ColumnTotal::Sum),
            col_kind(locale.pick("Spike Flag", "급증 여부"), ColumnKind::StatusBadge, ColumnTotal::None),
        ],
        rows,
        freeze_header: true,
        show_totals_row: true,
    }
}

pub(super) fn build_plane_metrics_sheet(
    m: &ExtractedSecurityMetrics,
    locale: WorkbookLocale,
) -> DetailSheetSpec {
    let rows = vec![
        vec![
            CellValue::text(locale.pick("Entra Sign-in", "Entra 로그인")),
            CellValue::text(locale.pick("Sign-in Events Evaluated", "평가된 로그인 이벤트")),
            m.signins_evaluated
                .map(|v| CellValue::Integer(v as i64))
                .unwrap_or(CellValue::NotMeasured),
            CellValue::text(if m.signins_evaluated.is_some() {
                locale.pick("Measured", "실측")
            } else {
                locale.pick("Not Measured", "미측정")
            }),
            CellValue::text(locale.pick(
                "Interactive and non-interactive sign-ins scanned under Zero-PII boundary",
                "Zero-PII 가명화 경계로 분석된 대화형 · 비대화형 로그인 건수",
            )),
        ],
        vec![
            CellValue::text(locale.pick("Entra Audit", "Entra 디렉터리 감사")),
            CellValue::text(locale.pick(
                "Directory Audit Events Evaluated",
                "평가된 디렉터리 감사 이벤트",
            )),
            m.audit_events_evaluated
                .map(|v| CellValue::Integer(v as i64))
                .unwrap_or(CellValue::NotMeasured),
            CellValue::text(if m.audit_events_evaluated.is_some() {
                locale.pick("Measured", "실측")
            } else {
                locale.pick("Not Measured", "미측정")
            }),
            CellValue::text(locale.pick(
                "Role assignment, app registration, and Conditional Access policy audit events",
                "권한 역할 할당, 앱 자격증명 변경, 조건부 액세스 정책 감사 이벤트",
            )),
        ],
        vec![
            CellValue::text(locale.pick("Entra Audit", "Entra 디렉터리 감사")),
            CellValue::text(locale.pick("Privileged Role Changes", "고권한 역할 변경")),
            m.privileged_role_changes
                .map(|v| CellValue::Integer(v as i64))
                .unwrap_or(CellValue::NotMeasured),
            CellValue::text(match m.privileged_role_changes {
                Some(v) if v > 0 => locale.pick("Review", "검토 필요"),
                Some(_) => locale.pick("Normal", "정상"),
                None => locale.pick("Not Measured", "미측정"),
            }),
            CellValue::text(locale.pick(
                "Global Admin, Privileged Role Admin, and directory elevation changes",
                "전역 관리자 및 고권한 디렉터리 역할 부여·변경 이벤트",
            )),
        ],
        vec![
            CellValue::text(locale.pick("Entra Audit", "Entra 디렉터리 감사")),
            CellValue::text(locale.pick(
                "App Credential & CA Policy Changes",
                "앱 자격증명 · CA 정책 변경",
            )),
            match (m.app_credential_changes, m.ca_policy_changes) {
                (Some(a), Some(c)) => CellValue::Integer((a + c) as i64),
                (Some(a), None) => CellValue::Integer(a as i64),
                (None, Some(c)) => CellValue::Integer(c as i64),
                (None, None) => CellValue::NotMeasured,
            },
            CellValue::text(match (m.app_credential_changes, m.ca_policy_changes) {
                (Some(a), Some(c)) if a + c > 0 => locale.pick("Review", "검토 필요"),
                (Some(_), _) | (_, Some(_)) => locale.pick("Normal", "정상"),
                (None, None) => locale.pick("Not Measured", "미측정"),
            }),
            CellValue::text(locale.pick(
                "Client secret/certificate additions and Conditional Access policy modifications",
                "앱 클라이언트 시크릿·인증서 추가 및 조건부 액세스 정책 수정 이력",
            )),
        ],
        vec![
            CellValue::text(locale.pick("Code Security", "코드 보안")),
            CellValue::text(locale.pick(
                "Confirmed Vulnerabilities (CVE/KEV)",
                "확인된 취약점 (CVE·KEV)",
            )),
            CellValue::Integer(m.confirmed_cve_count as i64),
            CellValue::text(if m.confirmed_cve_count > 0 {
                locale.pick("Critical", "긴급")
            } else {
                locale.pick("Normal", "정상")
            }),
            CellValue::text(locale.pick(
                "Strictly reserved for registered CVE / CISA KEV vulnerabilities",
                "공식 등록 CVE · CISA KEV 취약점만 별도 집계 (노출 위험과 분리)",
            )),
        ],
        vec![
            CellValue::text(locale.pick("Exposure & Posture", "노출 · 태세")),
            CellValue::text(locale.pick("Exposure & Attack-Path Risks", "노출 · 연계 위험")),
            CellValue::Integer(m.exposure_risk_count as i64),
            CellValue::text(if m.exposure_risk_count > 0 {
                locale.pick("Warning", "주의")
            } else {
                locale.pick("Normal", "정상")
            }),
            CellValue::text(locale.pick(
                "Public exposure, privilege chaining, and misconfiguration attack paths",
                "외부 노출, 권한 연계 경로 및 설정 위험 항목",
            )),
        ],
        vec![
            CellValue::text(locale.pick("Exposure & Posture", "노출 · 태세")),
            CellValue::text(locale.pick("Pre-Check Advisory Signals", "사전 점검 신호")),
            CellValue::Integer(m.precheck_signal_count as i64),
            CellValue::text(if m.precheck_signal_count > 0 {
                locale.pick("Advisory", "참고")
            } else {
                locale.pick("Normal", "정상")
            }),
            CellValue::text(locale.pick(
                "Preventive hygiene and hardening signals for proactive operator review",
                "사전 보안 강화 및 운영 위생 점검용 참고 신호",
            )),
        ],
    ];

    DetailSheetSpec {
        id: String::from("plane_metrics"),
        name: locale
            .pick("Plane Security Metrics", "평면별 보안 지표")
            .to_string(),
        title: locale
            .pick("Security Plane Metrics Overview", "보안 평면별 실측 지표 요약")
            .to_string(),
        description: locale
            .pick(
                "Consolidated telemetry across Entra Sign-in, Entra Audit, Code Security, and Exposure & Posture planes.",
                "Entra 로그인, Entra 디렉터리 감사, 코드 보안, 노출 · 태세 4개 평면의 핵심 보안 지표입니다.",
            )
            .to_string(),
        category: SheetCategory::Security,
        columns: vec![
            col_text(locale.pick("Plane", "평면"), Some(20.0), ColumnTotal::None),
            col_text(locale.pick("Metric", "지표 항목"), Some(30.0), ColumnTotal::Count),
            col_kind(locale.pick("Value", "측정값"), ColumnKind::Integer, ColumnTotal::None),
            col_kind(locale.pick("Status", "상태"), ColumnKind::StatusBadge, ColumnTotal::None),
            col_text(locale.pick("Interpretation", "해석 및 근거"), Some(44.0), ColumnTotal::None),
        ],
        rows,
        freeze_header: true,
        show_totals_row: false,
    }
}

pub(super) fn build_top_actors_sheet(m: &ExtractedSecurityMetrics, locale: WorkbookLocale) -> DetailSheetSpec {
    let boundary_label = locale.pick(
        "Zero-PII HMAC Pseudonym (No Raw UPN/Email/IP)",
        "Zero-PII HMAC 가명화 (원시 UPN·이메일·IP 미포함)",
    );
    let mut rows: Vec<Vec<CellValue>> = m
        .actors
        .iter()
        .enumerate()
        .map(|(idx, actor)| {
            vec![
                CellValue::Integer((idx + 1) as i64),
                CellValue::text(actor.actor_hmac.clone()),
                CellValue::Integer(actor.hit_count as i64),
                CellValue::text(actor.planes.clone()),
                CellValue::text(localize_category_label(&actor.primary_category, locale)),
                CellValue::text(boundary_label),
            ]
        })
        .collect();

    if rows.is_empty() {
        rows.push(vec![
            CellValue::NotMeasured,
            CellValue::text(
                locale.pick("No actor records in window", "조회 구간 내 액터 기록 없음"),
            ),
            if m.entra_measured {
                CellValue::Integer(0)
            } else {
                CellValue::NotMeasured
            },
            CellValue::text("-"),
            CellValue::text("-"),
            CellValue::text(boundary_label),
        ]);
    }

    DetailSheetSpec {
        id: String::from("top_actors"),
        name: locale
            .pick("Top Actors (Zero-PII)", "상위 액터 (가명화)")
            .to_string(),
        title: locale
            .pick(
                "Top Pseudonymized Actors (Zero-PII Boundary)",
                "상위 이상 활동 액터 목록 (Zero-PII 가명화)",
            )
            .to_string(),
        description: locale
            .pick(
                "High-frequency actors identified strictly via salted HMAC pseudonyms; raw PII never crosses the export boundary.",
                "고빈도 이상 활동 액터를 HMAC 가명 ID로만 표기하며 원시 이메일·UPN·IP는 내보내기 경계 밖으로 유출하지 않습니다.",
            )
            .to_string(),
        category: SheetCategory::Security,
        columns: vec![
            col_kind(locale.pick("Rank", "순위"), ColumnKind::Integer, ColumnTotal::None),
            col_text(locale.pick("Actor HMAC", "액터 가명 ID"), Some(24.0), ColumnTotal::Count),
            col_kind(locale.pick("Hit Count", "발생 건수"), ColumnKind::Integer, ColumnTotal::Sum),
            col_text(locale.pick("Planes", "관측 평면"), Some(20.0), ColumnTotal::None),
            col_text(locale.pick("Primary Category", "주요 탐지 카테고리"), Some(28.0), ColumnTotal::None),
            col_text(locale.pick("Privacy Boundary", "개인정보 보호 경계"), Some(34.0), ColumnTotal::None),
        ],
        rows,
        freeze_header: true,
        show_totals_row: true,
    }
}

pub(super) fn build_sp_secret_tracking_sheet(
    m: &ExtractedSecurityMetrics,
    locale: WorkbookLocale,
) -> DetailSheetSpec {
    let mut rows: Vec<Vec<CellValue>> = m
        .sp_secrets
        .iter()
        .map(|row| {
            vec![
                CellValue::text(row.app_pseudonym.clone()),
                CellValue::text(row.event_type.clone()),
                CellValue::text(row.error_code.clone()),
                CellValue::Integer(row.count as i64),
                CellValue::text(localize_severity(&row.severity, locale)),
                CellValue::text(row.first_seen.clone()),
                CellValue::text(row.last_seen.clone()),
                CellValue::text(row.recommendation.clone()),
            ]
        })
        .collect();

    if rows.is_empty() {
        rows.push(vec![
            CellValue::text(locale.pick("No SP credential anomalies", "SP 자격증명 이상 기록 없음")),
            CellValue::text("-"),
            CellValue::text("-"),
            if m.entra_measured {
                CellValue::Integer(0)
            } else {
                CellValue::NotMeasured
            },
            CellValue::text(if m.entra_measured {
                locale.pick("Normal", "정상")
            } else {
                locale.pick("Not Measured", "미측정")
            }),
            CellValue::text("-"),
            CellValue::text("-"),
            CellValue::text(locale.pick(
                "Prefer Managed Identity or OIDC Federated Identity Credentials over static client secrets.",
                "고정 클라이언트 시크릿 대신 관리 ID 또는 OIDC 연합 자격증명(FIC) 사용을 권장합니다.",
            )),
        ]);
    }

    DetailSheetSpec {
        id: String::from("sp_secret_tracking"),
        name: locale
            .pick("SP Secret & Credentials", "SP 시크릿 · 자격증명")
            .to_string(),
        title: locale
            .pick(
                "Service Principal Secret & Credential Lifecycle Tracking",
                "서비스 주체(SP) 시크릿 · 자격증명 수명주기 추적",
            )
            .to_string(),
        description: locale
            .pick(
                "Monitors client secret additions, invalid secret bursts (7000215), expired secret errors (7000222), and key lifecycle risks.",
                "클라이언트 시크릿 등록, 유효하지 않은 시크릿 오류(7000215), 만료 시크릿 오류(7000222)를 추적합니다.",
            )
            .to_string(),
        category: SheetCategory::Security,
        columns: vec![
            col_text(locale.pick("App Pseudonym", "앱 가명 ID"), Some(22.0), ColumnTotal::Count),
            col_text(locale.pick("Event Type", "이벤트 유형"), Some(20.0), ColumnTotal::None),
            col_text(locale.pick("Error Code", "오류 코드"), Some(14.0), ColumnTotal::None),
            col_kind(locale.pick("Count", "건수"), ColumnKind::Integer, ColumnTotal::Sum),
            col_kind(locale.pick("Severity", "심각도"), ColumnKind::StatusBadge, ColumnTotal::None),
            col_text(locale.pick("First Seen", "최초 관측"), Some(20.0), ColumnTotal::None),
            col_text(locale.pick("Last Seen", "최근 관측"), Some(20.0), ColumnTotal::None),
            col_text(locale.pick("Recommendation", "권장 조치"), Some(38.0), ColumnTotal::None),
        ],
        rows,
        freeze_header: true,
        show_totals_row: true,
    }
}

/// Shown instead of a statement that there is no risk, or how many there are.
fn risks_unread_note(locale: WorkbookLocale) -> &'static str {
    locale.pick("Not all risks could be read", "일부 위험을 읽지 못함")
}

pub(super) fn build_cve_and_exposure_sheet(
    m: &ExtractedSecurityMetrics,
    locale: WorkbookLocale,
) -> DetailSheetSpec {
    let listed = m.risks.len() as u64;
    let counted = m.confirmed_cve_count + m.exposure_risk_count + m.precheck_signal_count;
    let mut rows: Vec<Vec<CellValue>> = m
        .risks
        .iter()
        .map(|row| {
            vec![
                CellValue::text(tier_label(row.tier_index, locale)),
                CellValue::text(localize_severity(&row.severity, locale)),
                CellValue::text(row.rule_or_id.clone()),
                CellValue::text(row.resource.clone()),
                CellValue::text(row.summary.clone()),
            ]
        })
        .collect();

    if rows.is_empty() {
        rows.push(vec![
            CellValue::text(tier_label(3, locale)),
            CellValue::text(if m.risks_read { locale.pick("Info", "정상") } else { "-" }),
            CellValue::text("-"),
            CellValue::text("-"),
            CellValue::text(if !m.risks_read { risks_unread_note(locale) } else { locale.pick(
                "No open confirmed CVE/KEV or exposure risks recorded in this snapshot.",
                "본 스냅샷에서 확인된 취약점(CVE·KEV) 또는 노출 · 연계 위험 항목이 없습니다.",
            ) }),
        ]);
    }

    DetailSheetSpec {
        id: String::from("cve_and_exposure"),
        name: locale
            .pick("CVE & Exposure Risks", "취약점 · 노출 위험")
            .to_string(),
        title: locale
            .pick(
                "3-Tier Confirmed Vulnerabilities (CVE/KEV) & Exposure Risks",
                "3계층 확인된 취약점 (CVE·KEV) · 노출 및 연계 위험 목록",
            )
            .to_string(),
        description: locale
            .pick(
                "Separates registered CVEs/KEVs (Tier 1) from exposure & attack-path risks (Tier 2) and pre-check advisory signals (Tier 3).",
                "① 확인된 취약점(CVE·KEV), ② 노출 · 연계 위험, ③ 사전 점검 신호를 엄격히 분리하여 표기합니다.",
            )
            .to_string()
            + &if !m.risks_read {
                format!(" {}.", risks_unread_note(locale))
            } else if counted > listed {
                locale.pick(
                    &format!(" This sheet lists the first {listed} of {counted} items."),
                    &format!(" 전체 {counted}건 중 먼저 볼 {listed}건만 실었습니다."),
                )
                .to_string()
            } else {
                String::new()
            }
            + &m.code_left_out.as_ref().map(|note| format!(" {note}")).unwrap_or_default(),
        category: SheetCategory::Security,
        columns: vec![
            col_text(locale.pick("Risk Tier", "위험 계층"), Some(28.0), ColumnTotal::Count),
            col_kind(locale.pick("Severity", "심각도"), ColumnKind::StatusBadge, ColumnTotal::None),
            col_text(locale.pick("Rule / CVE ID", "규칙 · CVE ID"), Some(20.0), ColumnTotal::None),
            col_text(locale.pick("Resource", "대상 리소스"), Some(28.0), ColumnTotal::None),
            col_text(locale.pick("Summary", "요약 설명"), Some(44.0), ColumnTotal::None),
        ],
        rows,
        freeze_header: true,
        show_totals_row: true,
    }
}

pub(super) fn build_remediation_checklist_sheet(
    m: &ExtractedSecurityMetrics,
    locale: WorkbookLocale,
) -> DetailSheetSpec {
    let rows: Vec<Vec<CellValue>> = m
        .remediations
        .iter()
        .map(|row| {
            vec![
                CellValue::text(row.priority.clone()),
                CellValue::text(row.category.clone()),
                CellValue::text(row.title.clone()),
                CellValue::text(row.action_plan.clone()),
                CellValue::text(row.authority_boundary.clone()),
            ]
        })
        .collect();

    DetailSheetSpec {
        id: String::from("remediation_checklist"),
        name: locale
            .pick("Remediation Checklist", "보안 조치 체크리스트")
            .to_string(),
        title: locale
            .pick(
                "Prioritized Security Remediation Checklist",
                "우선순위별 보안 조치 체크리스트",
            )
            .to_string(),
        description: locale
            .pick(
                "Actionable P0/P1/P2 remediation steps. All state changes require explicit operator approval.",
                "P0/P1/P2 우선순위별 보안 권장 조치입니다. 모든 상태 변경 작업은 담당자의 명시적 승인이 필요합니다.",
            )
            .to_string(),
        category: SheetCategory::Governance,
        columns: vec![
            col_kind(locale.pick("Priority", "우선순위"), ColumnKind::StatusBadge, ColumnTotal::None),
            col_text(locale.pick("Category", "영역"), Some(22.0), ColumnTotal::Count),
            col_text(locale.pick("Title", "조치 항목"), Some(32.0), ColumnTotal::None),
            col_text(locale.pick("Action Plan", "세부 실행 가이드"), Some(44.0), ColumnTotal::None),
            col_text(locale.pick("Authority Boundary", "권한 경계"), Some(28.0), ColumnTotal::None),
        ],
        rows,
        freeze_header: true,
        show_totals_row: true,
    }
}

pub(super) fn build_site_login_audit_sheet(
    payload: &Value,
    locale: WorkbookLocale,
) -> DetailSheetSpec {
    let is_en = matches!(locale, WorkbookLocale::En);
    let mut rows: Vec<Vec<CellValue>> = Vec::new();
    if let Some(arr) = payload
        .get("site_login_captures")
        .and_then(|s| s.get("items"))
        .and_then(Value::as_array)
    {
        for item in arr {
            let name = if is_en {
                item.get("display_name_en")
                    .or_else(|| item.get("display_name_ko"))
                    .and_then(Value::as_str)
                    .unwrap_or("Site")
            } else {
                item.get("display_name_ko")
                    .or_else(|| item.get("display_name_en"))
                    .and_then(Value::as_str)
                    .unwrap_or("사이트")
            };
            let host = item
                .get("display_host")
                .or_else(|| item.get("target_url"))
                .and_then(Value::as_str)
                .unwrap_or("-");
            let status_label = if is_en {
                item.get("status_label_en")
                    .or_else(|| item.get("status"))
                    .and_then(Value::as_str)
                    .unwrap_or("Issue")
            } else {
                item.get("status_label_ko")
                    .or_else(|| item.get("status"))
                    .and_then(Value::as_str)
                    .unwrap_or("문제 감지")
            };
            let score = item
                .get("health_score")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let http_status = item
                .get("http_status")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let latency_ms = item
                .get("latency_ms")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let hdr_passed = item
                .get("security_headers")
                .and_then(|h| h.get("passed_count"))
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let hdr_total = item
                .get("security_headers")
                .and_then(|h| h.get("total_count"))
                .and_then(Value::as_u64)
                .unwrap_or(5);
            let verdict = if is_en {
                item.get("verdict_en")
                    .or_else(|| item.get("verdict_ko"))
                    .and_then(Value::as_str)
                    .unwrap_or("-")
            } else {
                item.get("verdict_ko")
                    .or_else(|| item.get("verdict_en"))
                    .and_then(Value::as_str)
                    .unwrap_or("-")
            };
            let findings_text = item
                .get("findings")
                .and_then(Value::as_array)
                .map(|fs| {
                    fs.iter()
                        .filter_map(|f| {
                            if is_en {
                                f.get("message_en").or_else(|| f.get("message_ko"))
                            } else {
                                f.get("message_ko").or_else(|| f.get("message_en"))
                            }
                            .and_then(Value::as_str)
                        })
                        .collect::<Vec<_>>()
                        .join(" / ")
                })
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| String::from(locale.pick("None", "이상 없음")));
            let sha = item
                .get("screenshot_sha256")
                .and_then(Value::as_str)
                .unwrap_or("-");
            let captured_at = item
                .get("captured_at_utc")
                .and_then(Value::as_str)
                .unwrap_or("-");
            rows.push(vec![
                CellValue::text(name),
                CellValue::text(host),
                CellValue::text(status_label),
                CellValue::Integer(score as i64),
                CellValue::Integer(http_status as i64),
                CellValue::Integer(latency_ms as i64),
                CellValue::text(format!("{hdr_passed}/{hdr_total}")),
                CellValue::text(verdict),
                CellValue::text(findings_text),
                CellValue::text(sha),
                CellValue::text(captured_at),
            ]);
        }
    }

    if rows.is_empty() {
        rows.push(vec![
            CellValue::text(locale.pick("Not measured yet", "미실행")),
            CellValue::text("-"),
            CellValue::text(locale.pick("Pending Scan", "스캔 대기")),
            CellValue::NotMeasured,
            CellValue::NotMeasured,
            CellValue::NotMeasured,
            CellValue::NotMeasured,
            CellValue::text(locale.pick(
                "Run 'Scan & Capture Login Screens' in Operational Reports (Section 08) to populate live site captures.",
                "운영 보고서 화면(섹션 08)에서 로그인 화면 스캔 · 캡처를 실행하면 결과가 자동 반영됩니다.",
            )),
            CellValue::text("-"),
            CellValue::text("-"),
            CellValue::text("-"),
        ]);
    }

    DetailSheetSpec {
        id: String::from("site_login_audit"),
        name: locale
            .pick("Site Login Audit", "사이트 로그인 점검")
            .to_string(),
        title: locale
            .pick(
                "Identified Site Login Screen Captures & Security Audit",
                "식별된 사이트 로그인 화면 캡처 · 정상/문제 점검 결과",
            )
            .to_string(),
        description: locale
            .pick(
                "Read-only HTTP status, security header, and headless browser screenshot audit per login surface.",
                "인벤토리에서 찾은 웹 사이트 로그인 화면의 HTTP 상태·보안 헤더·스크린샷 해시 점검 결과입니다.",
            )
            .to_string(),
        category: SheetCategory::Security,
        columns: vec![
            col_text(locale.pick("Site Name", "사이트명"), Some(28.0), ColumnTotal::Count),
            col_text(locale.pick("Host / URL", "호스트"), Some(26.0), ColumnTotal::None),
            col_kind(locale.pick("Verdict", "판정"), ColumnKind::StatusBadge, ColumnTotal::None),
            col_kind(locale.pick("Score", "점수"), ColumnKind::Integer, ColumnTotal::None),
            col_kind(locale.pick("HTTP", "HTTP"), ColumnKind::Integer, ColumnTotal::None),
            col_kind(locale.pick("Latency (ms)", "응답(ms)"), ColumnKind::Integer, ColumnTotal::None),
            col_text(locale.pick("Sec Headers", "보안 헤더"), Some(14.0), ColumnTotal::None),
            col_text(locale.pick("Summary Verdict", "종합 판정"), Some(38.0), ColumnTotal::None),
            col_text(locale.pick("Detected Findings", "탐지 결함 상세"), Some(44.0), ColumnTotal::None),
            col_text(locale.pick("Screenshot SHA-256", "스크린샷 해시"), Some(28.0), ColumnTotal::None),
            col_text(locale.pick("Captured (UTC)", "캡처 시각(UTC)"), Some(22.0), ColumnTotal::None),
        ],
        rows,
        freeze_header: true,
        show_totals_row: true,
    }
}

pub(super) fn build_glossary_guide_sheet(
    m: &ExtractedSecurityMetrics,
    locale: WorkbookLocale,
) -> DetailSheetSpec {
    let mut rows = vec![
        vec![
            CellValue::text("Entra 50126"),
            CellValue::text(locale.pick("Entra Error Code", "Entra 오류 코드")),
            CellValue::text(locale.pick(
                "Invalid username or password. Repeated bursts across actors indicate password spray or credential stuffing.",
                "잘못된 사용자 이름 또는 비밀번호. 다수 계정 대상 반복 발생 시 패스워드 스프레이 또는 자격증명 대입 공격 신호입니다.",
            )),
        ],
        vec![
            CellValue::text("Entra 50053"),
            CellValue::text(locale.pick("Entra Error Code", "Entra 오류 코드")),
            CellValue::text(locale.pick(
                "Smart Lockout triggered after repeated failed sign-ins. Inspect targeted pseudonymized actors and source patterns.",
                "반복된 로그인 실패로 스마트 잠금이 발동되었습니다. 대상 가명화 액터와 집중 시점을 점검하세요.",
            )),
        ],
        vec![
            CellValue::text("Entra 50076"),
            CellValue::text(locale.pick("Entra Error Code", "Entra 오류 코드")),
            CellValue::text(locale.pick(
                "Multi-Factor Authentication (MFA) required due to administrator policy or risk change. Repeated interruptions can signal MFA fatigue.",
                "관리자 정책 또는 위험 변경으로 다단계 인증(MFA)이 요구되었습니다. 단시간 반복 요청은 MFA 피로 공격 신호일 수 있습니다.",
            )),
        ],
        vec![
            CellValue::text("Entra 7000215"),
            CellValue::text(locale.pick("Entra Error Code", "Entra 오류 코드")),
            CellValue::text(locale.pick(
                "Invalid client secret provided for a Service Principal. Often indicates leaked/expired secret misuse or misconfigured rotation.",
                "서비스 주체(SP)에 유효하지 않은 클라이언트 시크릿이 전달되었습니다. 만료·오설정 또는 유출 키 재사용 가능성을 점검하세요.",
            )),
        ],
        vec![
            CellValue::text(locale.pick("Zero-PII Boundary", "Zero-PII 가명화 경계")),
            CellValue::text(locale.pick("Privacy Policy", "개인정보 보호 정책")),
            CellValue::text(locale.pick(
                "All user principals, emails, and raw client IPs are replaced with deterministic salted HMAC pseudonyms before export.",
                "모든 사용자 계정(UPN), 이메일, 원시 IP는 보고서 생성 전 규칙 기반 HMAC 가명 ID로 치환되어 외부로 노출되지 않습니다.",
            )),
        ],
        vec![
            CellValue::text(locale.pick("3-Tier Risk Separation", "3계층 위험 분리 기준")),
            CellValue::text(locale.pick("Classification", "위험 분류 기준")),
            CellValue::text(locale.pick(
                "Tier 1: Confirmed Vulnerabilities (CVE/KEV only); Tier 2: Exposure & Attack-Path Risk; Tier 3: Pre-Check Signals.",
                "① 확인된 취약점(공식 등록 CVE·KEV 한정) / ② 노출 · 연계 위험(외부 노출·권한 연계) / ③ 사전 점검 신호(예방적 위생 점검).",
            )),
        ],
        vec![
            CellValue::text(locale.pick("Honest Unobserved Disclosure", "미수집 항목 정직 표기")),
            CellValue::text(locale.pick("Measurement Policy", "측정 원칙")),
            CellValue::text(if m.unobserved_sources.is_empty() {
                locale
                    .pick(
                        "All configured security sources in this window reported measured telemetry.",
                        "본 조회 구간에 구성된 보안 데이터 소스가 모두 실측 데이터를 보고했습니다.",
                    )
                    .to_string()
            } else {
                match locale {
                    WorkbookLocale::Ko => format!(
                        "미수집 항목({}건)은 0으로 표기하지 않고 '미측정'으로 표시합니다: {}",
                        m.unobserved_sources.len(),
                        m.unobserved_sources.join(", ")
                    ),
                    WorkbookLocale::En => format!(
                        "{} unobserved source(s) are marked Not Measured (never faked as 0): {}",
                        m.unobserved_sources.len(),
                        m.unobserved_sources.join(", ")
                    ),
                }
            }),
        ],
    ];

    if let Some(med) = m.medium_signals {
        rows.push(vec![
            CellValue::text(locale.pick("Medium Anomaly Signals", "중간 심각도 이상 신호")),
            CellValue::text(locale.pick("Window Summary", "구간 참고 지표")),
            CellValue::text(match locale {
                WorkbookLocale::Ko => {
                    format!("조회 구간 내 중간(Medium) 이상 신호 {med}건이 별도 집계되었습니다.")
                }
                WorkbookLocale::En => {
                    format!("{med} medium-severity anomaly signal(s) were recorded in this window.")
                }
            }),
        ]);
    }

    DetailSheetSpec {
        id: String::from("glossary_guide"),
        name: locale.pick("Glossary & Guide", "용어집 · 안내").to_string(),
        title: locale
            .pick(
                "Entra Error Codes, Zero-PII Policy & Risk Classification Guide",
                "Entra 오류 코드 · Zero-PII 정책 · 3계층 분류 안내",
            )
            .to_string(),
        description: locale
            .pick(
                "Reference definitions for Entra sign-in error codes, privacy guarantees, 3-tier risk labels, and unobserved data disclosures.",
                "Entra 주요 오류 코드, Zero-PII 보호 경계, 3계층 위험 분리 기준 및 미수집 데이터 명시 원칙 안내입니다.",
            )
            .to_string(),
        category: SheetCategory::Governance,
        columns: vec![
            col_text(locale.pick("Term / Code", "용어 · 코드"), Some(24.0), ColumnTotal::Count),
            col_text(locale.pick("Group", "분류"), Some(20.0), ColumnTotal::None),
            col_text(locale.pick("Explanation", "상세 설명"), Some(60.0), ColumnTotal::None),
        ],
        rows,
        freeze_header: true,
        show_totals_row: false,
    }
}

pub(super) fn tier_label(tier_index: u8, locale: WorkbookLocale) -> &'static str {
    match (tier_index, locale) {
        (1, WorkbookLocale::Ko) => "① 확인된 취약점 (CVE·KEV)",
        (1, WorkbookLocale::En) => "Tier 1: Confirmed Vulnerability (CVE/KEV)",
        (2, WorkbookLocale::Ko) => "② 노출 · 연계 위험",
        (2, WorkbookLocale::En) => "Tier 2: Exposure & Attack-Path Risk",
        (_, WorkbookLocale::Ko) => "③ 사전 점검 신호",
        (_, WorkbookLocale::En) => "Tier 3: Pre-Check Signal",
    }
}

pub(super) fn localize_severity(raw: &str, locale: WorkbookLocale) -> &'static str {
    match (raw.trim().to_ascii_lowercase().as_str(), locale) {
        ("critical", WorkbookLocale::Ko) => "긴급",
        ("critical", WorkbookLocale::En) => "Critical",
        ("high", WorkbookLocale::Ko) => "높음",
        ("high", WorkbookLocale::En) => "High",
        ("medium", WorkbookLocale::Ko) => "보통",
        ("medium", WorkbookLocale::En) => "Medium",
        ("low", WorkbookLocale::Ko) => "낮음",
        ("low", WorkbookLocale::En) => "Low",
        ("unrated", WorkbookLocale::Ko) => "미분류",
        ("unrated", WorkbookLocale::En) => "Unrated",
        (_, WorkbookLocale::Ko) => "참고",
        (_, WorkbookLocale::En) => "Info",
    }
}

pub(super) fn localize_plane_label(raw: &str, locale: WorkbookLocale) -> &'static str {
    match (raw.trim().to_ascii_lowercase().as_str(), locale) {
        ("entra_signin" | "signin" | "entra sign-in", WorkbookLocale::Ko) => "Entra 로그인",
        ("entra_signin" | "signin" | "entra sign-in", WorkbookLocale::En) => "Entra Sign-in",
        ("entra_audit" | "audit" | "entra audit", WorkbookLocale::Ko) => "Entra 디렉터리 감사",
        ("entra_audit" | "audit" | "entra audit", WorkbookLocale::En) => "Entra Audit",
        ("code_security" | "code", WorkbookLocale::Ko) => "코드 보안",
        ("code_security" | "code", WorkbookLocale::En) => "Code Security",
        ("exposure" | "posture", WorkbookLocale::Ko) => "노출 · 태세",
        ("exposure" | "posture", WorkbookLocale::En) => "Exposure & Posture",
        (_, WorkbookLocale::Ko) => "보안 평면",
        (_, WorkbookLocale::En) => "Security Plane",
    }
}

pub(super) fn localize_category_label(raw: &str, locale: WorkbookLocale) -> String {
    match (raw.trim().to_ascii_lowercase().as_str(), locale) {
        ("password_spray", WorkbookLocale::Ko) => String::from("패스워드 스프레이 의심 (50126)"),
        ("password_spray", WorkbookLocale::En) => String::from("Password Spray Burst (50126)"),
        ("smart_lockout" | "lockout_50053", WorkbookLocale::Ko) => {
            String::from("스마트 잠금 집중 발생 (50053)")
        }
        ("smart_lockout" | "lockout_50053", WorkbookLocale::En) => {
            String::from("Smart Lockout Spike (50053)")
        }
        ("mfa_fatigue" | "mfa_50076", WorkbookLocale::Ko) => {
            String::from("MFA 반복 요청 / 피로 의심 (50076)")
        }
        ("mfa_fatigue" | "mfa_50076", WorkbookLocale::En) => {
            String::from("MFA Fatigue / Interruption (50076)")
        }
        ("sp_invalid_secret" | "invalid_secret_7000215", WorkbookLocale::Ko) => {
            String::from("SP 유효하지 않은 시크릿 오류 (7000215)")
        }
        ("sp_invalid_secret" | "invalid_secret_7000215", WorkbookLocale::En) => {
            String::from("SP Invalid Client Secret (7000215)")
        }
        ("privileged_role_change", WorkbookLocale::Ko) => String::from("고권한 디렉터리 역할 변경"),
        ("privileged_role_change", WorkbookLocale::En) => {
            String::from("Privileged Directory Role Change")
        }
        ("app_credential_addition", WorkbookLocale::Ko) => {
            String::from("앱 자격증명 / 시크릿 추가")
        }
        ("app_credential_addition", WorkbookLocale::En) => {
            String::from("App Credential / Secret Addition")
        }
        ("ca_policy_change", WorkbookLocale::Ko) => String::from("조건부 액세스(CA) 정책 변경"),
        ("ca_policy_change", WorkbookLocale::En) => {
            String::from("Conditional Access Policy Change")
        }
        ("impossible_travel", WorkbookLocale::Ko) => String::from("비정상 지역 이동 로그인"),
        ("impossible_travel", WorkbookLocale::En) => String::from("Impossible Travel Sign-in"),
        (other, _) => match crate::repos::operations::entra_log_monitor::history_category_name(other) {
            Some((ko, en, _)) => locale.pick(en, ko).to_string(),
            None => raw.to_string(),
        },
    }
}

pub(super) fn infer_plane_from_category(cat: &str) -> String {
    let l = cat.to_ascii_lowercase();
    if l.contains("role")
        || l.contains("policy")
        || l.contains("credential_add")
        || l.contains("audit")
    {
        String::from("entra_audit")
    } else if l.contains("cve") || l.contains("code") {
        String::from("code_security")
    } else if l.contains("exposure") || l.contains("path") {
        String::from("exposure")
    } else {
        String::from("entra_signin")
    }
}

pub(super) fn infer_severity_from_category(cat: &str) -> String {
    let l = cat.to_ascii_lowercase();
    if let Some((_, _, severity)) = crate::repos::operations::entra_log_monitor::history_category_name(&l) {
        return String::from(severity);
    }
    if l.contains("privileged")
        || l.contains("killchain")
        || l.contains("critical")
        || l.contains("ca_policy")
    {
        String::from("critical")
    } else if l.contains("spray")
        || l.contains("7000215")
        || l.contains("mfa")
        || l.contains("credential")
        || l.contains("travel")
    {
        String::from("high")
    } else if l.contains("lockout") || l.contains("50053") {
        String::from("medium")
    } else {
        String::from("low")
    }
}

pub(super) fn default_category_action(cat: &str, locale: WorkbookLocale) -> String {
    let l = cat.to_ascii_lowercase();
    if l.contains("spray") || l.contains("50126") {
        locale
            .pick(
                "Verify Smart Lockout thresholds and enforce phishing-resistant MFA",
                "스마트 잠금 임계치 점검 및 피싱 방지 MFA 적용 확인",
            )
            .to_string()
    } else if l.contains("role") || l.contains("policy") {
        locale
            .pick(
                "Confirm change ticket approval and verify PIM time-bound elevation",
                "변경 티켓 승인 이력 확인 및 PIM 한시적 권한 상승 준수 점검",
            )
            .to_string()
    } else if l.contains("7000215") || l.contains("secret") || l.contains("credential") {
        locale
            .pick(
                "Rotate affected client secret and migrate workload to Managed Identity",
                "대상 클라이언트 시크릿 교체 및 관리 ID 전환 검토",
            )
            .to_string()
    } else {
        locale
            .pick(
                "Review correlated pseudonymized actor activity within tenant boundary",
                "테넌트 내부 경계에서 연관 가명화 액터 이력을 교차 검토하세요",
            )
            .to_string()
    }
}

pub(super) fn severity_rank(raw: &str) -> u8 {
    match raw.trim().to_ascii_lowercase().as_str() {
        "critical" => 0,
        "high" => 1,
        "medium" => 2,
        "low" => 3,
        _ => 4,
    }
}

pub(super) fn opt_u64_label(val: Option<u64>, locale: WorkbookLocale) -> String {
    match val {
        Some(v) => v.to_string(),
        None => locale.pick("N/M", "미측정").to_string(),
    }
}

pub(super) fn col_text(header: &str, min_width: Option<f64>, total: ColumnTotal) -> ColumnSpec {
    let max_w = min_width.unwrap_or(50.0).max(50.0);
    ColumnSpec {
        header: header.to_string(),
        kind: ColumnKind::Text,
        min_width,
        max_width: Some(max_w),
        wrap_text: min_width.is_some_and(|w| w >= 28.0),
        total,
    }
}

pub(super) fn col_kind(header: &str, kind: ColumnKind, total: ColumnTotal) -> ColumnSpec {
    ColumnSpec {
        header: header.to_string(),
        kind,
        min_width: if matches!(kind, ColumnKind::DataBar | ColumnKind::StatusBadge) {
            Some(15.0)
        } else {
            None
        },
        max_width: None,
        wrap_text: false,
        total,
    }
}

pub(super) fn str_at<'a>(val: &'a Value, path: &[&str]) -> Option<&'a str> {
    let mut cur = val;
    for key in path {
        cur = cur.get(*key)?;
    }
    cur.as_str()
}

pub(super) fn u64_at(val: &Value, path: &[&str]) -> Option<u64> {
    let mut cur = val;
    for key in path {
        cur = cur.get(*key)?;
    }
    cur.as_u64()
}

pub(super) fn first_u64(val: &Value, paths: &[&[&str]]) -> Option<u64> {
    for path in paths {
        if let Some(n) = u64_at(val, path) {
            return Some(n);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample_payload() -> Value {
        json!({
            "window": "7d",
            "scope": "prod-kr-core",
            "generated_at": "2026-12-16T02:00:00Z",
            "integrity": { "status": "verified", "gaps": 0 },
            "problem_resources": {
                "confirmed_vulnerabilities": [
                    {
                        "cve_id": "CVE-2026-12345",
                        "severity": "critical",
                        "resource": "acr/fdai-api:v4.2.1",
                        "summary": "OpenSSL TLS parsing vulnerability in base container image"
                    }
                ],
                "exposure_risks": [
                    {
                        "rule_id": "EXP-NSG-001",
                        "severity": "high",
                        "resource": "nsg-edge-prod",
                        "summary": "Inbound management port exposed beyond bastion CIDR"
                    }
                ],
                "precheck_signals": [
                    {
                        "rule_id": "PRE-KV-009",
                        "severity": "medium",
                        "resource": "kv-ops-prod",
                        "summary": "Secret rotation reminder within 14 days"
                    }
                ]
            }
        })
    }

    fn sample_entra_snapshot() -> Value {
        json!({
            "measurement_state": "measured",
            "signins_evaluated": 14820,
            "audit_events_evaluated": 642,
            "critical_signals": 3,
            "high_signals": 11,
            "medium_signals": 19,
            "privileged_role_changes": 2,
            "app_credential_changes": 4,
            "ca_policy_changes": 1,
            "zero_pii_enforced": true,
            "category_counts": {
                "password_spray": 42,
                "sp_invalid_secret": 18,
                "mfa_fatigue": 9,
                "privileged_role_change": 2
            },
            "daily_summary": {
                "2026-12-10": { "total_events": 1900, "high_risk_signals": 2, "audit_changes": 1, "spike": false },
                "2026-12-11": { "total_events": 2150, "high_risk_signals": 1, "audit_changes": 0, "spike": false },
                "2026-12-12": { "total_events": 2840, "high_risk_signals": 8, "audit_changes": 4, "spike": true },
                "2026-12-13": { "total_events": 2010, "high_risk_signals": 3, "audit_changes": 2, "spike": false }
            },
            "top_pseudonymized_actors": [
                { "actor_hmac": "actor_9f4b2c10e8", "hit_count": 29, "planes": ["entra_signin"], "primary_category": "password_spray" },
                { "actor_hmac": "actor_3a1d77bc21", "hit_count": 12, "planes": ["entra_signin", "entra_audit"], "primary_category": "app_credential_addition" }
            ],
            "sp_secret_tracking": [
                {
                    "app_pseudonym": "sp_7c2e91af04",
                    "event_type": "client_secret",
                    "error_code": "7000215",
                    "count": 18,
                    "severity": "high",
                    "first_seen": "2026-12-11T04:10:00Z",
                    "last_seen": "2026-12-12T19:45:00Z"
                }
            ]
        })
    }

    #[test]
    fn a_shortened_risk_sheet_says_how_many_it_leaves_out() -> Result<(), Box<dyn std::error::Error>> {
        let mut payload = sample_payload();
        let entra = sample_entra_snapshot();
        for (precheck, note) in [(1, false), (700, true)] {
            payload["security_summary"] = json!({
                "confirmed_cve_count": 1, "exposure_risk_count": 1, "precheck_signal_count": precheck,
            });
            let spec = build_security_report_workbook_spec(&payload, &entra, WorkbookLocale::Ko, false, "sha256:0");
            let sheet = spec.sheets.iter().find(|s| s.id == "cve_and_exposure").ok_or("sheet")?;
            assert_eq!(sheet.description.contains("전체 702건 중 먼저 볼 3건만"), note, "{}", sheet.description);
        }
        payload["security_summary"] = json!({ "risks_read": false, "confirmed_cve_count": 0 });
        payload["problem_resources"] = json!({});
        let spec = build_security_report_workbook_spec(&payload, &entra, WorkbookLocale::Ko, false, "sha256:0");
        let text = format!("{:?}", spec);
        assert!(text.contains("일부 위험을 읽지 못함") && !text.contains("위험 항목이 없습니다"), "{text}");
        Ok(())
    }

    #[test]
    fn an_english_workbook_has_no_korean_risk_text() {
        let mut payload = sample_payload();
        payload["problem_resources"] = json!({
            "vulnerabilities": [{ "cve_id": "CVE-2026-1", "severity": "unrated", "resource": "Azure Defender for Cloud",
                "summary": "Defender for Cloud ARG securityresources에서 관측된 공식 취약점 (CVE-2026-1)" }],
            "exposure_risks": [{ "rule_id": "r-1", "severity": "high", "resource": "vm-1", "summary": "공용 IP에서 도달 가능" }],
            "code_security": [{ "rule_id": "CVE-2026-2", "severity": "high", "file_path": "Cargo.lock",
                "title": "취약한 의존성 패키지 (P1 · 기한 14일)" }],
        });
        let summaries = |locale| {
            super::super::extract_risks(&payload, locale).into_iter().map(|r| r.summary).collect::<Vec<_>>()
        };
        assert_eq!(summaries(WorkbookLocale::En), [
            "Vulnerable dependency package (P1 · due in 14d)",
            "Official vulnerability reported by Defender for Cloud (CVE-2026-1)",
            "Exposure risk finding",
        ]);
        assert!(summaries(WorkbookLocale::Ko).contains(&String::from("공용 IP에서 도달 가능")));
    }

    #[test]
    fn renders_korean_and_english_workbooks_with_eight_detail_sheets(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let payload = sample_payload();
        let entra = sample_entra_snapshot();
        let sha = "sha256:0123456789abcdef0123456789abcdef";

        for locale in [WorkbookLocale::Ko, WorkbookLocale::En] {
            let spec = build_security_report_workbook_spec(&payload, &entra, locale, false, sha);
            spec.validate().map_err(std::io::Error::other)?;
            assert!(spec.sheets.len() >= 8);
            assert_eq!(spec.summary.kpi_cards.len(), 6);
            assert!(spec.summary.charts.len() >= 2);
            assert!(spec.summary.include_toc);

            let bytes = render_security_report_xlsx(&payload, &entra, locale, false, sha)
                .map_err(std::io::Error::other)?;
            assert!(bytes.len() > 2_000);
            assert_eq!(&bytes[..4], b"PK\x03\x04");
        }
        Ok(())
    }

    #[test]
    fn uncollected_entra_snapshot_uses_honest_not_measured_cells(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let payload = json!({
            "window": "7d",
            "scope": "all",
            "generated_at": "2026-12-16T02:00:00Z"
        });
        let uncollected = json!({
            "measurement_state": "not-measured"
        });

        let spec = build_security_report_workbook_spec(
            &payload,
            &uncollected,
            WorkbookLocale::Ko,
            false,
            "sha256:deadbeef",
        );
        spec.validate().map_err(std::io::Error::other)?;
        assert_eq!(spec.meta.measurement_state, MeasurementState::NotMeasured);

        let first_kpi = spec
            .summary
            .kpi_cards
            .first()
            .ok_or_else(|| std::io::Error::other("missing first KPI card"))?;
        assert_eq!(first_kpi.format, ValueFormat::NotMeasured);
        assert_eq!(
            first_kpi.value,
            KpiValueSource::Static {
                value: CellValue::NotMeasured
            }
        );

        let bytes = render_security_report_xlsx(
            &payload,
            &uncollected,
            WorkbookLocale::Ko,
            false,
            "sha256:deadbeef",
        )
        .map_err(std::io::Error::other)?;
        assert_eq!(&bytes[..4], b"PK\x03\x04");
        Ok(())
    }
}
