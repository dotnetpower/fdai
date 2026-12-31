// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_contracts::xlsx_workbook::{
    CellValue, ChartKind, ChartSeriesSpec, ChartSpec, ColumnKind, ColumnSpec, ColumnTotal,
    DetailSheetSpec, HighlightItem, KpiCardSpec, KpiValueSource, MeasurementState, SheetCategory,
    SummarySpec, Tone, ValueFormat, WorkbookLocale, WorkbookMeta, WorkbookSpec,
    XLSX_WORKBOOK_SPEC_SCHEMA_VERSION,
};

/// Builds a rich, customer-agnostic multi-subscription Azure executive analysis workbook sample
/// so stakeholders can inspect Summary dashboard typography, formula-backed KPI cards, native
/// charts, conditional data bars, pastel badges, CJK column sizing, and bidirectional navigation
/// directly in Excel.
#[must_use]
pub fn build_executive_sample_spec(locale: WorkbookLocale) -> WorkbookSpec {
    let p = |en: &str, ko: &str| locale.pick(en, ko).to_string();

    let incidents_rows = sample_incidents_rows(locale);
    let finops_rows = sample_finops_rows(locale);
    let health_rows = sample_subscription_health_rows(locale);
    let audit_rows = sample_audit_evidence_rows(locale);

    let critical_token = p("Critical", "긴급");
    let total_incidents = incidents_rows.len() as f64;
    let critical_count = incidents_rows
        .iter()
        .filter(|r| matches!(r.get(2), Some(CellValue::Text(s)) if s == &critical_token))
        .count() as f64;
    let total_savings: f64 = finops_rows
        .iter()
        .filter_map(|r| match r.get(5) {
            Some(CellValue::Float(v)) => Some(*v),
            Some(CellValue::Integer(v)) => Some(*v as f64),
            _ => None,
        })
        .sum();
    let (score_sum, score_n) = health_rows
        .iter()
        .filter_map(|r| match r.get(4) {
            Some(CellValue::Float(v)) => Some(*v),
            _ => None,
        })
        .fold((0.0_f64, 0_usize), |(acc, n), v| (acc + v, n + 1));
    let avg_posture = if score_n == 0 {
        0.0
    } else {
        score_sum / (score_n as f64)
    };

    WorkbookSpec {
        schema_version: String::from(XLSX_WORKBOOK_SPEC_SCHEMA_VERSION),
        meta: WorkbookMeta {
            title: p(
                "FDAI Executive Cloud Operations & Governance Analysis",
                "FDAI 멀티구독 클라우드 운영 · 보안 · 비용 종합 분석 리포트",
            ),
            subtitle: p(
                "Multi-Subscription Azure Resilience, Exposure & Chain Risk, FinOps Optimization, and Audit Evidence",
                "54개 Azure 구독 실시간 안정성 · 노출 및 연계 위험 · FinOps 최적화 · 자율 안전장치 감사 증적 요약",
            ),
            organization: String::from("FDAI Control Plane"),
            locale,
            window: String::from("30d"),
            scope: p("54 Connected Subscriptions", "전체 연결 구독 (54개)"),
            generated_at: String::from("2026-12-15T03:00:00Z"),
            measurement_state: MeasurementState::Sample,
            report_id: Some(String::from("sample-exec-2026-12")),
            source_digest: None,
        },
        summary: SummarySpec {
            sheet_name: Some(String::from("Summary")),
            executive_narrative: p(
                "Across 54 connected Azure subscriptions over the last 30 days, deterministic pre-outage signals prevented 19 potential service disruptions while 3 critical exposure and stability items still require operator action. Verified right-sizing and idle reservation adjustments identify $184,600/yr in annualized savings; 2 legacy subscriptions without FOCUS cost export remain explicitly marked as Not Measured rather than substituted with $0.",
                "최근 30일간 연결된 54개 Azure 구독을 실시간 감지한 결과, 사전 장애 예방 신호로 19건의 잠재 장애를 선제 차단했으며 현재 즉시 조치가 필요한 긴급 항목은 3건입니다. 실측 기반 FinOps 분석으로 연간 $184,600 규모의 비용 절감 기회를 확인했고, FOCUS 비용 내보내기가 미연결된 2개 레거시 구독은 $0으로 가정하지 않고 미측정 상태로 분리 표기했습니다.",
            ),
            kpi_cards: vec![
                KpiCardSpec {
                    label: p("MONITORED SUBSCRIPTIONS", "실시간 감시 구독 수"),
                    value: KpiValueSource::Static {
                        value: CellValue::Integer(54),
                    },
                    format: ValueFormat::Integer,
                    delta_note: p("100% live event-stream coverage", "전 구독 실시간 상태 감지 활성"),
                    tone: Tone::Positive,
                    target_sheet_id: Some(String::from("subscription_health")),
                },
                KpiCardSpec {
                    label: p("ACTIVE FINDINGS & SIGNALS", "탐지된 운영 · 보안 항목"),
                    value: KpiValueSource::SheetCount {
                        sheet_id: String::from("incidents_risks"),
                        column: 0,
                        cached_value: total_incidents,
                    },
                    format: ValueFormat::Integer,
                    delta_note: p("-22% vs prior 30-day window", "이전 30일 대비 22% 감소"),
                    tone: Tone::Info,
                    target_sheet_id: Some(String::from("incidents_risks")),
                },
                KpiCardSpec {
                    label: p("CRITICAL PRIORITY ITEMS", "긴급 우선순위 조치 항목"),
                    value: KpiValueSource::SheetCountIf {
                        sheet_id: String::from("incidents_risks"),
                        column: 2,
                        criteria: critical_token,
                        cached_value: critical_count,
                    },
                    format: ValueFormat::Integer,
                    delta_note: p("Immediate steward review required", "담당 운영자 즉시 확인 필요"),
                    tone: Tone::Critical,
                    target_sheet_id: Some(String::from("incidents_risks")),
                },
                KpiCardSpec {
                    label: p("VERIFIED ANNUAL SAVINGS", "실측 연간 비용 절감 잠재액"),
                    value: KpiValueSource::SheetSum {
                        sheet_id: String::from("finops_savings"),
                        column: 5,
                        cached_value: total_savings,
                    },
                    format: ValueFormat::CurrencyUsd,
                    delta_note: p("Measured retail pricing basis", "실측 단가 기준 (미측정 제외)"),
                    tone: Tone::Positive,
                    target_sheet_id: Some(String::from("finops_savings")),
                },
                KpiCardSpec {
                    label: p("AVG SECURITY GUARD SCORE", "평균 보안 가드 준수율"),
                    value: KpiValueSource::SheetAverage {
                        sheet_id: String::from("subscription_health"),
                        column: 4,
                        cached_value: avg_posture,
                    },
                    format: ValueFormat::Percent,
                    delta_note: p("+3.8% improvement over 30d", "최근 30일 +3.8%p 개선"),
                    tone: Tone::Positive,
                    target_sheet_id: Some(String::from("subscription_health")),
                },
                KpiCardSpec {
                    label: p("LEGACY FOCUS COST EXPORT", "레거시 구독 FOCUS 비용"),
                    value: KpiValueSource::Static {
                        value: CellValue::NotMeasured,
                    },
                    format: ValueFormat::NotMeasured,
                    delta_note: p("2 subscriptions pending export grant", "2개 구독 내보내기 권한 연동 대기"),
                    tone: Tone::Neutral,
                    target_sheet_id: Some(String::from("finops_savings")),
                },
            ],
            highlights: vec![
                HighlightItem {
                    severity: Tone::Critical,
                    category: p("Exposure & Chain Risk", "노출 · 연계 위험"),
                    headline: p(
                        "Public Key Vault endpoint chained with over-privileged Managed Identity in prod-payments-01",
                        "prod-payments-01 구독 Key Vault 공용 접근 + 과권한 관리 ID 연계 위험 감지",
                    ),
                    detail: p(
                        "Private Endpoint disabled during hotfix; identity holds Key Vault Administrator role.",
                        "긴급 패치 중 Private Endpoint 비활성화 및 Administrator 권한 유지 확인.",
                    ),
                    recommended_action: p(
                        "Re-enable Private Endpoint and scope RBAC to Secrets User via HIL approval.",
                        "HIL 승인 후 Private Endpoint 복구 및 Secrets User 최소 권한 축소.",
                    ),
                    target_sheet_id: Some(String::from("incidents_risks")),
                },
                HighlightItem {
                    severity: Tone::Critical,
                    category: p("Resilience / SLO", "장애 예방 · SLO"),
                    headline: p(
                        "AKS node pool ephemeral OS disk saturation trend detected 4 hours before eviction",
                        "AKS 노드 풀 OS 디스크 포화 추세 조기 감지 (Pod 축출 4시간 전 경보)",
                    ),
                    detail: p(
                        "Container image cache growth reached 88.6% across 6 worker nodes in koreacentral.",
                        "koreacentral 6개 워커 노드의 컨테이너 이미지 캐시 사용률 88.6% 도달.",
                    ),
                    recommended_action: p(
                        "Trigger audited image GC runbook with blast-radius cap of 1 node at a time.",
                        "노드 1대 단위 영향 범위 제한으로 감사된 이미지 GC 런북 실행.",
                    ),
                    target_sheet_id: Some(String::from("incidents_risks")),
                },
                HighlightItem {
                    severity: Tone::Positive,
                    category: p("FinOps Optimization", "비용 최적화"),
                    headline: p(
                        "Non-production SQL Hyperscale and unattached Premium SSDs account for 61% of identified savings",
                        "비운영 SQL Hyperscale 및 미연결 Premium SSD가 전체 절감액의 61% 차지",
                    ),
                    detail: p(
                        "$112,800/yr recoverable across 4 dev/staging subscriptions with zero production SLO impact.",
                        "운영 SLO 영향 없이 개발/스테이징 4개 구독에서 연 $112,800 즉시 절감 가능.",
                    ),
                    recommended_action: p(
                        "Apply scheduled scale-down policy and orphan disk snapshot-then-delete workflow.",
                        "비운영 자동 축소 정책 및 스냅샷 후 미연결 디스크 정리 워크플로우 적용.",
                    ),
                    target_sheet_id: Some(String::from("finops_savings")),
                },
                HighlightItem {
                    severity: Tone::Info,
                    category: p("Governance & Audit", "거버넌스 · 감사"),
                    headline: p(
                        "100% of executed actions passed all 7 autonomous safeguards and independent effect verification",
                        "실행된 자율 조치 100%가 7대 안전장치 및 독립 효과 검증 통과",
                    ),
                    detail: p(
                        "Zero hash-chain integrity gaps across 1,482 recorded audit ledger entries in 30d.",
                        "최근 30일 1,482건의 감사 원장 해시 체인 무결성 결손 0건 확인.",
                    ),
                    recommended_action: p(
                        "Promote 2 mature shadow-mode cost hygiene rules after steward sign-off.",
                        "섀도우 모드에서 검증 완료된 비용 정리 규칙 2건의 운영 전환 검토.",
                    ),
                    target_sheet_id: Some(String::from("audit_evidence")),
                },
            ],
            charts: vec![
                ChartSpec {
                    title: p(
                        "Monthly Outage Prevention vs Escalated Incidents",
                        "월별 사전 장애 예방 vs 에스컬레이션 추이",
                    ),
                    subtitle: Some(p("Last 6 months", "최근 6개월")),
                    kind: ChartKind::Column,
                    categories: vec![
                        String::from("2026-07"),
                        String::from("2026-08"),
                        String::from("2026-09"),
                        String::from("2026-10"),
                        String::from("2026-11"),
                        String::from("2026-12"),
                    ],
                    series: vec![
                        ChartSeriesSpec {
                            name: p("Proactively Prevented", "사전 장애 예방"),
                            values: vec![11.0, 14.0, 15.0, 17.0, 18.0, 19.0],
                            color_hex: Some(String::from("#0F766E")),
                        },
                        ChartSeriesSpec {
                            name: p("Escalated to Operator", "운영자 에스컬레이션"),
                            values: vec![9.0, 8.0, 6.0, 5.0, 4.0, 3.0],
                            color_hex: Some(String::from("#5B328A")),
                        },
                    ],
                    value_format: ValueFormat::Integer,
                    show_data_labels: true,
                },
                ChartSpec {
                    title: p("Findings Distribution by Category", "영역별 탐지 항목 분포"),
                    subtitle: Some(p("Current 30d window", "최근 30일")),
                    kind: ChartKind::Doughnut,
                    categories: vec![
                        p("Exposure & Chain Risk", "노출 · 연계 위험"),
                        p("Resilience / SLO", "안정성 · SLO"),
                        p("FinOps Waste", "비용 비효율"),
                        p("Changed settings", "기준과 달라진 설정"),
                    ],
                    series: vec![ChartSeriesSpec {
                        name: p("Findings", "건수"),
                        values: vec![4.0, 3.0, 3.0, 2.0],
                        color_hex: None,
                    }],
                    value_format: ValueFormat::Integer,
                    show_data_labels: true,
                },
                ChartSpec {
                    title: p(
                        "Top Annualized FinOps Savings by Workload ($ USD)",
                        "워크로드별 연간 비용 절감 잠재액 상위 ($ USD)",
                    ),
                    subtitle: Some(p("Measured scopes only", "실측 구독 기준")),
                    kind: ChartKind::Bar,
                    categories: vec![
                        p("Non-Prod SQL Hyperscale", "비운영 SQL Hyperscale"),
                        p("Oversized AKS Node Pools", "과할당 AKS 노드 풀"),
                        p("Unattached Premium SSDs", "미연결 Premium SSD"),
                        p("Idle App Service Plans", "유휴 App Service 플랜"),
                        p("Log Analytics Retention", "Log Analytics 보존 최적화"),
                    ],
                    series: vec![ChartSeriesSpec {
                        name: p("Annual Savings ($)", "연간 절감액 ($)"),
                        values: vec![64_200.0, 48_600.0, 31_400.0, 24_800.0, 15_600.0],
                        color_hex: Some(String::from("#0F766E")),
                    }],
                    value_format: ValueFormat::CurrencyUsd,
                    show_data_labels: true,
                },
            ],
            include_toc: true,
        },
        sheets: vec![
            DetailSheetSpec {
                id: String::from("incidents_risks"),
                name: String::from("01_Incidents_Risks"),
                title: p(
                    "01. Incidents, Pre-Outage Signals & Exposure Risks",
                    "01. 장애 예방 신호 및 노출 · 연계 위험 상세",
                ),
                description: p(
                    "Prioritized operational incidents, proactive pre-outage signals, and security exposure chains across connected subscriptions.",
                    "연결된 구독 전반에서 탐지된 사전 장애 예방 신호, 운영 인시던트, 보안 노출 · 연계 위험 항목의 전체 목록입니다.",
                ),
                category: SheetCategory::Security,
                columns: vec![
                    col_text(&p("Signal ID", "항목 ID"), Some(14.0), Some(18.0), false, ColumnTotal::Count),
                    col_text(&p("Subscription", "구독"), Some(18.0), Some(24.0), false, ColumnTotal::None),
                    col_kind(&p("Severity", "중요도"), ColumnKind::StatusBadge, Some(12.0), Some(15.0), false, ColumnTotal::None),
                    col_text(&p("Domain", "분류"), Some(18.0), Some(24.0), false, ColumnTotal::None),
                    col_text(&p("Summary", "탐지 요약"), Some(34.0), Some(48.0), true, ColumnTotal::None),
                    col_text(&p("Resource", "대상 리소스"), Some(22.0), Some(30.0), false, ColumnTotal::None),
                    col_kind(&p("Status", "처리 상태"), ColumnKind::StatusBadge, Some(14.0), Some(18.0), false, ColumnTotal::None),
                    col_kind(&p("Detected (UTC)", "탐지 시각 (UTC)"), ColumnKind::DateTime, Some(19.0), Some(22.0), false, ColumnTotal::None),
                ],
                rows: incidents_rows,
                freeze_header: true,
                show_totals_row: true,
            },
            DetailSheetSpec {
                id: String::from("finops_savings"),
                name: String::from("02_FinOps_Savings"),
                title: p(
                    "02. FinOps Cost Governance & Savings Opportunities",
                    "02. FinOps 비용 거버넌스 및 절감 기회 상세",
                ),
                description: p(
                    "Measured Azure cost optimization recommendations with pricing basis and carbon impact; unmeasured FOCUS scopes stay explicit.",
                    "실측 단가 기반 Azure 비용 최적화 권장 사항 항목과 탄소 절감 효과입니다. 미수집 FOCUS 구독은 0으로 대체하지 않고 미측정 표기합니다.",
                ),
                category: SheetCategory::Cost,
                columns: vec![
                    col_text(&p("Opportunity ID", "권장 사항 ID"), Some(14.0), Some(18.0), false, ColumnTotal::Count),
                    col_text(&p("Subscription", "구독"), Some(18.0), Some(24.0), false, ColumnTotal::None),
                    col_text(&p("Workload / Service", "워크로드 · 서비스"), Some(22.0), Some(30.0), false, ColumnTotal::None),
                    col_kind(&p("Impact", "영향도"), ColumnKind::StatusBadge, Some(12.0), Some(15.0), false, ColumnTotal::None),
                    col_kind(&p("Resources", "대상 수"), ColumnKind::Integer, Some(11.0), Some(14.0), false, ColumnTotal::Sum),
                    col_kind(&p("Annual Savings ($)", "연간 절감액 ($)"), ColumnKind::CurrencyUsd, Some(18.0), Some(22.0), false, ColumnTotal::Sum),
                    col_kind(&p("CO2e Saved (kg/yr)", "연간 탄소 절감 (kg)"), ColumnKind::Integer, Some(17.0), Some(20.0), false, ColumnTotal::Sum),
                    col_text(&p("Recommended Action", "권장 조치"), Some(32.0), Some(46.0), true, ColumnTotal::None),
                ],
                rows: finops_rows,
                freeze_header: true,
                show_totals_row: true,
            },
            DetailSheetSpec {
                id: String::from("subscription_health"),
                name: String::from("03_Subscription_Health"),
                title: p(
                    "03. Multi-Subscription Health, SLO & Security Guard Posture",
                    "03. 구독별 가용성 · SLO · 보안 가드 현황",
                ),
                description: p(
                    "Per-subscription real-time telemetry coverage, SLO availability, security guard compliance score (data bar), and the number of changed settings.",
                    "주요 구독별 실시간 텔레메트리 커버리지, SLO 가용성, 보안 가드 준수율(데이터 막대), 기준과 달라진 설정 현황입니다.",
                ),
                category: SheetCategory::Inventory,
                columns: vec![
                    col_text(&p("Subscription", "구독명"), Some(20.0), Some(26.0), false, ColumnTotal::Count),
                    col_text(&p("Environment", "환경"), Some(12.0), Some(15.0), false, ColumnTotal::None),
                    col_kind(&p("Assets", "관리 자산 수"), ColumnKind::Integer, Some(12.0), Some(15.0), false, ColumnTotal::Sum),
                    col_kind(&p("SLO Availability", "SLO 가용성"), ColumnKind::Percent, Some(15.0), Some(18.0), false, ColumnTotal::Average),
                    col_kind(&p("Security Guard Score", "보안 가드 점수"), ColumnKind::DataBar, Some(18.0), Some(22.0), false, ColumnTotal::Average),
                    col_kind(&p("Telemetry Coverage", "관측 커버리지"), ColumnKind::DataBar, Some(18.0), Some(22.0), false, ColumnTotal::Average),
                    col_kind(&p("Open changes", "달라진 설정 수"), ColumnKind::Integer, Some(13.0), Some(16.0), false, ColumnTotal::Sum),
                    col_kind(&p("Health Status", "종합 상태"), ColumnKind::StatusBadge, Some(14.0), Some(18.0), false, ColumnTotal::None),
                ],
                rows: health_rows,
                freeze_header: true,
                show_totals_row: true,
            },
            DetailSheetSpec {
                id: String::from("audit_evidence"),
                name: String::from("04_Audit_Evidence"),
                title: p(
                    "04. Autonomous Safeguard & Effect-Verification Audit Ledger",
                    "04. 자율 안전장치 및 독립 효과 검증 감사 원장",
                ),
                description: p(
                    "Immutable two-phase audit entries recording tier, approval mode, idempotency key, and post-action independent verification outcome.",
                    "티어(T0/T1/T2), 승인 방식, 멱등성 키, 사후 독립 효과 검증 결과를 기록한 감사 원장 샘플입니다.",
                ),
                category: SheetCategory::Governance,
                columns: vec![
                    col_text(&p("Audit ID", "감사 ID"), Some(14.0), Some(18.0), false, ColumnTotal::Count),
                    col_text(&p("Tier", "판단 티어"), Some(10.0), Some(12.0), false, ColumnTotal::None),
                    col_text(&p("Action Type", "작업 유형"), Some(24.0), Some(30.0), false, ColumnTotal::None),
                    col_text(&p("Target Scope", "대상 범위"), Some(20.0), Some(26.0), false, ColumnTotal::None),
                    col_text(&p("Execution Mode", "실행 모드"), Some(15.0), Some(18.0), false, ColumnTotal::None),
                    col_kind(&p("Verification", "효과 검증"), ColumnKind::StatusBadge, Some(15.0), Some(18.0), false, ColumnTotal::None),
                    col_text(&p("Rollback Contract", "롤백 계약"), Some(18.0), Some(22.0), false, ColumnTotal::None),
                    col_kind(&p("Recorded (UTC)", "기록 시각 (UTC)"), ColumnKind::DateTime, Some(19.0), Some(22.0), false, ColumnTotal::None),
                ],
                rows: audit_rows,
                freeze_header: true,
                show_totals_row: true,
            },
        ],
    }
}

fn col_text(
    header: &str,
    min_width: Option<f64>,
    max_width: Option<f64>,
    wrap_text: bool,
    total: ColumnTotal,
) -> ColumnSpec {
    col_kind(header, ColumnKind::Text, min_width, max_width, wrap_text, total)
}

fn col_kind(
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

fn sample_incidents_rows(locale: WorkbookLocale) -> Vec<Vec<CellValue>> {
    let p = |en: &str, ko: &str| CellValue::text(locale.pick(en, ko));
    vec![
        vec![
            CellValue::text("SIG-2401"),
            CellValue::text("prod-payments-01"),
            p("Critical", "긴급"),
            p("Exposure & Chain Risk", "노출 · 연계 위험"),
            p("Key Vault public access enabled with over-privileged Managed Identity", "Key Vault 공용 접근 허용 + 과권한 관리 ID 연계"),
            CellValue::text("kv-pay-prod-krc"),
            p("Pending Approval", "승인 대기"),
            CellValue::text("2026-12-15 01:42"),
        ],
        vec![
            CellValue::text("SIG-2402"),
            CellValue::text("prod-commerce-01"),
            p("Critical", "긴급"),
            p("Resilience / SLO", "안정성 · SLO"),
            p("AKS worker node ephemeral OS disk usage reached 88.6% (eviction forecast 4h)", "AKS 워커 노드 OS 디스크 사용률 88.6% (4시간 내 축출 예측)"),
            CellValue::text("aks-comm-prod-krc"),
            p("In Progress", "조치 진행"),
            CellValue::text("2026-12-15 00:55"),
        ],
        vec![
            CellValue::text("SIG-2403"),
            CellValue::text("prod-identity-core"),
            p("Critical", "긴급"),
            p("Exposure & Chain Risk", "노출 · 연계 위험"),
            p("Conditional Access exclusion added to break-glass service principal", "비상 서비스 주체에 조건부 액세스 예외 규칙 추가 감지"),
            CellValue::text("sp-breakglass-ops"),
            p("Pending Approval", "승인 대기"),
            CellValue::text("2026-12-14 22:18"),
        ],
        vec![
            CellValue::text("SIG-2404"),
            CellValue::text("prod-data-lake-02"),
            p("High", "높음"),
            p("Exposure & Chain Risk", "노출 · 연계 위험"),
            p("Storage account SAS token expiry exceeds 90-day governance baseline", "스토리지 계정 SAS 토큰 만료 기간 90일 거버넌스 기준 초과"),
            CellValue::text("stdatalakeprod02"),
            p("Warning", "주의"),
            CellValue::text("2026-12-14 19:05"),
        ],
        vec![
            CellValue::text("SIG-2405"),
            CellValue::text("prod-api-gateway"),
            p("High", "높음"),
            p("Resilience / SLO", "안정성 · SLO"),
            p("APIM backend p99 latency increase (+142ms) correlated with DNS resolver timeout", "APIM 백엔드 p99 지연(+142ms) 및 DNS 리졸버 타임아웃 상관 감지"),
            CellValue::text("apim-edge-prod-01"),
            p("Prevented", "사전 예방"),
            CellValue::text("2026-12-14 15:30"),
        ],
        vec![
            CellValue::text("SIG-2406"),
            CellValue::text("prod-messaging-01"),
            p("High", "높음"),
            p("Resilience / SLO", "안정성 · SLO"),
            p("Service Bus dead-letter queue depth spiked 6.4x after schema rollout", "스키마 배포 직후 Service Bus DLQ 적체량 6.4배 급증"),
            CellValue::text("sb-orders-prod-01"),
            p("Resolved", "조치 완료"),
            CellValue::text("2026-12-14 11:20"),
        ],
        vec![
            CellValue::text("SIG-2407"),
            CellValue::text("stg-analytics-03"),
            p("Medium", "보통"),
            p("Changed settings", "기준과 달라진 설정"),
            p("NSG outbound rule modified outside Terraform IaC pipeline", "Terraform IaC 파이프라인 외부에서 NSG 아웃바운드 규칙 변경"),
            CellValue::text("nsg-analytics-stg"),
            p("Shadow", "섀도우 검증"),
            CellValue::text("2026-12-13 18:10"),
        ],
        vec![
            CellValue::text("SIG-2408"),
            CellValue::text("prod-search-01"),
            p("Medium", "보통"),
            p("Exposure & Chain Risk", "노출 · 연계 위험"),
            p("TLS 1.2 minimum policy change detected on secondary custom domain", "보조 커스텀 도메인 TLS 1.2 최소 버전 정책이 기준과 달라짐"),
            CellValue::text("afd-search-prod"),
            p("Resolved", "조치 완료"),
            CellValue::text("2026-12-13 09:45"),
        ],
        vec![
            CellValue::text("SIG-2409"),
            CellValue::text("dev-ai-sandbox"),
            p("Low", "낮음"),
            p("FinOps Waste", "비용 비효율"),
            p("GPU VM scale set remained idle (<2% utilization) for 112 consecutive hours", "GPU VMSS 112시간 연속 유휴 상태(사용률 2% 미만) 지속"),
            CellValue::text("vmss-gpu-dev-01"),
            p("Prevented", "사전 예방"),
            CellValue::text("2026-12-12 20:15"),
        ],
        vec![
            CellValue::text("SIG-2410"),
            CellValue::text("prod-billing-02"),
            p("Medium", "보통"),
            p("Changed settings", "기준과 달라진 설정"),
            p("PostgreSQL backup retention lowered from 35 days to 14 days", "PostgreSQL 백업 보존 기간 35일 -> 14일 하향 변경 감지"),
            CellValue::text("psql-billing-prod"),
            p("Resolved", "조치 완료"),
            CellValue::text("2026-12-12 07:32"),
        ],
        vec![
            CellValue::text("SIG-2411"),
            CellValue::text("stg-commerce-02"),
            p("Low", "낮음"),
            p("FinOps Waste", "비용 비효율"),
            p("38 unattached Premium SSD managed disks older than 45 days", "45일 이상 미연결 상태인 Premium SSD 관리 디스크 38개 탐지"),
            CellValue::text("rg-comm-stg-disks"),
            p("Shadow", "섀도우 검증"),
            CellValue::text("2026-12-11 14:00"),
        ],
        vec![
            CellValue::text("SIG-2412"),
            CellValue::text("prod-core-net"),
            p("Low", "낮음"),
            p("FinOps Waste", "비용 비효율"),
            p("Redundant NAT Gateway public IP prefixes unused for 30 days", "30일간 트래픽 없는 중복 NAT Gateway 공용 IP 프리픽스 확인"),
            CellValue::text("nat-core-krc-02"),
            p("Healthy", "양호"),
            CellValue::text("2026-12-10 16:40"),
        ],
    ]
}

fn sample_finops_rows(locale: WorkbookLocale) -> Vec<Vec<CellValue>> {
    let p = |en: &str, ko: &str| CellValue::text(locale.pick(en, ko));
    vec![
        vec![
            CellValue::text("FIN-101"),
            CellValue::text("stg-commerce-02"),
            p("Azure SQL Hyperscale (Non-Prod)", "Azure SQL Hyperscale (비운영)"),
            p("High", "높음"),
            CellValue::Integer(6),
            CellValue::Float(64_200.0),
            CellValue::Integer(4_180),
            p("Switch non-prod instances to Serverless auto-pause outside business hours", "비운영 인스턴스 업무 외 시간 Serverless 자동 일시중지 전환"),
        ],
        vec![
            CellValue::text("FIN-102"),
            CellValue::text("prod-commerce-01"),
            p("AKS Worker Node Pools", "AKS 워커 노드 풀"),
            p("High", "높음"),
            CellValue::Integer(14),
            CellValue::Float(48_600.0),
            CellValue::Integer(3_520),
            p("Right-size D16s_v5 -> D8s_v5 based on 30d p95 CPU (31%) and memory (42%)", "30일 p95 CPU(31%)·메모리(42%) 기준 D16s_v5 -> D8s_v5 적정화"),
        ],
        vec![
            CellValue::text("FIN-103"),
            CellValue::text("stg-analytics-03"),
            p("Unattached Premium SSD Disks", "미연결 Premium SSD 디스크"),
            p("Medium", "보통"),
            CellValue::Integer(38),
            CellValue::Float(31_400.0),
            CellValue::Integer(1_260),
            p("Create archive snapshot and remove unattached disks older than 45d", "아카이브 스냅샷 생성 후 45일 초과 미연결 디스크 정리"),
        ],
        vec![
            CellValue::text("FIN-104"),
            CellValue::text("dev-portal-01"),
            p("Idle App Service Plans (P3v3)", "유휴 App Service 플랜 (P3v3)"),
            p("Medium", "보통"),
            CellValue::Integer(9),
            CellValue::Float(24_800.0),
            CellValue::Integer(1_640),
            p("Consolidate 9 low-traffic dev apps onto 2 shared P1v3 plans", "저트래픽 개발 앱 9개를 공용 P1v3 플랜 2개로 통합"),
        ],
        vec![
            CellValue::text("FIN-105"),
            CellValue::text("prod-observability"),
            p("Log Analytics Table Tiering", "Log Analytics 테이블 티어링"),
            p("Low", "낮음"),
            CellValue::Integer(5),
            CellValue::Float(15_600.0),
            CellValue::Integer(890),
            p("Move verbose ingress diagnostic logs to Basic/Auxiliary tier after 14d", "대용량 인그레스 진단 로그 14일 이후 Basic/Auxiliary 티어 전환"),
        ],
        vec![
            CellValue::text("FIN-106"),
            CellValue::text("legacy-erp-01"),
            p("Legacy FOCUS Cost Export Scope", "레거시 구독 FOCUS 비용 내보내기"),
            p("Info", "정보"),
            CellValue::Integer(2),
            CellValue::NotMeasured,
            CellValue::NotMeasured,
            p("Enable FOCUS cost export storage grant before estimating savings", "절감액 산정 전 FOCUS 비용 내보내기 스토리지 권한 연동 필요"),
        ],
    ]
}

fn sample_subscription_health_rows(locale: WorkbookLocale) -> Vec<Vec<CellValue>> {
    let p = |en: &str, ko: &str| CellValue::text(locale.pick(en, ko));
    vec![
        vec![
            CellValue::text("prod-payments-01"),
            p("Production", "운영"),
            CellValue::Integer(412),
            CellValue::Float(0.9998),
            CellValue::Float(0.812),
            CellValue::Float(0.985),
            CellValue::Integer(2),
            p("Warning", "주의"),
        ],
        vec![
            CellValue::text("prod-commerce-01"),
            p("Production", "운영"),
            CellValue::Integer(684),
            CellValue::Float(0.9995),
            CellValue::Float(0.884),
            CellValue::Float(0.991),
            CellValue::Integer(1),
            p("Warning", "주의"),
        ],
        vec![
            CellValue::text("prod-identity-core"),
            p("Production", "운영"),
            CellValue::Integer(198),
            CellValue::Float(0.9999),
            CellValue::Float(0.845),
            CellValue::Float(1.000),
            CellValue::Integer(1),
            p("Warning", "주의"),
        ],
        vec![
            CellValue::text("prod-api-gateway"),
            p("Production", "운영"),
            CellValue::Integer(326),
            CellValue::Float(0.9997),
            CellValue::Float(0.932),
            CellValue::Float(0.978),
            CellValue::Integer(0),
            p("Healthy", "정상"),
        ],
        vec![
            CellValue::text("prod-data-lake-02"),
            p("Production", "운영"),
            CellValue::Integer(519),
            CellValue::Float(0.9994),
            CellValue::Float(0.861),
            CellValue::Float(0.954),
            CellValue::Integer(3),
            p("Healthy", "정상"),
        ],
        vec![
            CellValue::text("prod-messaging-01"),
            p("Production", "운영"),
            CellValue::Integer(241),
            CellValue::Float(0.9996),
            CellValue::Float(0.918),
            CellValue::Float(0.982),
            CellValue::Integer(0),
            p("Healthy", "정상"),
        ],
        vec![
            CellValue::text("prod-billing-02"),
            p("Production", "운영"),
            CellValue::Integer(289),
            CellValue::Float(0.9999),
            CellValue::Float(0.905),
            CellValue::Float(0.968),
            CellValue::Integer(1),
            p("Healthy", "정상"),
        ],
        vec![
            CellValue::text("stg-commerce-02"),
            p("Staging", "스테이징"),
            CellValue::Integer(374),
            CellValue::Float(0.9982),
            CellValue::Float(0.842),
            CellValue::Float(0.912),
            CellValue::Integer(4),
            p("Healthy", "정상"),
        ],
        vec![
            CellValue::text("stg-analytics-03"),
            p("Staging", "스테이징"),
            CellValue::Integer(295),
            CellValue::Float(0.9979),
            CellValue::Float(0.829),
            CellValue::Float(0.896),
            CellValue::Integer(5),
            p("Healthy", "정상"),
        ],
        vec![
            CellValue::text("dev-ai-sandbox"),
            p("Development", "개발"),
            CellValue::Integer(163),
            CellValue::Float(0.9950),
            CellValue::Float(0.912),
            CellValue::Float(0.875),
            CellValue::Integer(2),
            p("Healthy", "정상"),
        ],
    ]
}

fn sample_audit_evidence_rows(locale: WorkbookLocale) -> Vec<Vec<CellValue>> {
    let p = |en: &str, ko: &str| CellValue::text(locale.pick(en, ko));
    vec![
        vec![
            CellValue::text("AUD-9801"),
            CellValue::text("T0"),
            CellValue::text("apim.dns_cache_refresh"),
            CellValue::text("prod-api-gateway"),
            p("Enforce (Standing)", "실행 (사전 승인)"),
            p("Verified", "검증 완료"),
            CellValue::text("state_forward_only"),
            CellValue::text("2026-12-14 15:34"),
        ],
        vec![
            CellValue::text("AUD-9802"),
            CellValue::text("T1"),
            CellValue::text("servicebus.dlq_replay_bounded"),
            CellValue::text("prod-messaging-01"),
            p("Enforce (HIL)", "실행 (HIL 승인)"),
            p("Verified", "검증 완료"),
            CellValue::text("scripted"),
            CellValue::text("2026-12-14 11:36"),
        ],
        vec![
            CellValue::text("AUD-9803"),
            CellValue::text("T1"),
            CellValue::text("keyvault.restore_private_endpoint"),
            CellValue::text("prod-payments-01"),
            p("HIL Pending", "HIL 승인 대기"),
            p("Pending", "대기 중"),
            CellValue::text("pr_revert"),
            CellValue::text("2026-12-15 01:45"),
        ],
        vec![
            CellValue::text("AUD-9804"),
            CellValue::text("T0"),
            CellValue::text("finops.idle_gpu_vmss_deallocate"),
            CellValue::text("dev-ai-sandbox"),
            p("Enforce (Standing)", "실행 (사전 승인)"),
            p("Verified", "검증 완료"),
            CellValue::text("scripted"),
            CellValue::text("2026-12-12 20:20"),
        ],
        vec![
            CellValue::text("AUD-9805"),
            CellValue::text("T1"),
            CellValue::text("disk.orphan_snapshot_and_delete"),
            CellValue::text("stg-commerce-02"),
            p("Shadow Mode", "섀도우 모드"),
            p("Shadow", "섀도우 검증"),
            CellValue::text("snapshot_restore"),
            CellValue::text("2026-12-11 14:12"),
        ],
        vec![
            CellValue::text("AUD-9806"),
            CellValue::text("T0"),
            CellValue::text("postgres.restore_backup_retention"),
            CellValue::text("prod-billing-02"),
            p("Enforce (HIL)", "실행 (HIL 승인)"),
            p("Verified", "검증 완료"),
            CellValue::text("pitr"),
            CellValue::text("2026-12-12 07:50"),
        ],
    ]
}
