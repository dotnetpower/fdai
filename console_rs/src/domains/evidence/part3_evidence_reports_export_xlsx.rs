// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part3_evidence_reports_export_xlsx` for Evidence Reports Excel (`.xlsx`) export.
//!
//! Serves `GET /api/v1/evidence/reports/export.xlsx` using the shared `fdai-xlsx-export` renderer
//! (identical WCAG 2.1 AAA Editorial palette, live Summary formulas, native charts, and structured
//! detail sheets as `fdaictl report`).

use axum::{
    extract::State,
    http::{header, HeaderMap, HeaderName, HeaderValue, StatusCode, Uri},
    response::Response,
};
use fdai_contracts::xlsx_workbook::{
    CellValue, ChartKind, ChartSeriesSpec, ChartSpec, ColumnKind, ColumnSpec, ColumnTotal,
    DetailSheetSpec, HighlightItem, KpiCardSpec, KpiValueSource, MeasurementState, SheetCategory,
    SummarySpec, Tone, ValueFormat, WorkbookLocale, WorkbookMeta, WorkbookSpec,
    XLSX_WORKBOOK_SPEC_SCHEMA_VERSION,
};
use fdai_xlsx_export::{render_xlsx_bytes, XLSX_CONTENT_TYPE};
use serde_json::{json, Value};

use super::*;

pub(super) async fn api_evidence_reports_export_xlsx(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    let pairs = parse_query_pairs(uri.query());
    if let Err(err) = validate_enum_param(&pairs, "window", &REPORT_ALLOWED_WINDOWS) {
        return err.into_response();
    }
    if let Err(err) = validate_enum_param(&pairs, "lang", &["ko", "en"]) {
        return err.into_response();
    }
    if let Err(err) = validate_enum_param(&pairs, "mode", &["live"]) {
        return err.into_response();
    }
    if let Err(err) = validate_optional_identifier(&pairs, "scope", "invalid_scope") {
        return err.into_response();
    }
    if let Err(err) = validate_optional_identifier(&pairs, "report_id", "invalid_report_id") {
        return err.into_response();
    }

    let win = find_query(&pairs, "window").unwrap_or("7d").to_string();
    let sc = find_query(&pairs, "scope").unwrap_or("all").to_string();
    let locale = match find_query(&pairs, "lang").unwrap_or("ko") {
        "en" => WorkbookLocale::En,
        _ => WorkbookLocale::Ko,
    };
    let report_id = find_query(&pairs, "report_id").map(ToString::to_string);

    if !state.db.is_configured() {
        return json_api_response(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({
                "schema_version": SCHEMA_VERSION,
                "domain": "evidence",
                "panel": "reports",
                "measurement_state": "not-measured",
                "reason": "postgres_unconfigured",
                "read_only": true,
                "execution_authority": false
            }),
        );
    }
    let mut live_payload = crate::repos::evidence::fetch_reports_detailed(
        &state.db,
        Some(&win),
        Some(&sc),
        report_id.as_deref(),
    )
    .await;
    if !is_db_measured(&live_payload) {
        return json_api_response(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({
                "schema_version": SCHEMA_VERSION,
                "domain": "evidence",
                "panel": "reports",
                "measurement_state": "not-measured",
                "reason": live_payload
                    .get("reason")
                    .and_then(Value::as_str)
                    .unwrap_or("postgres_unreachable"),
                "read_only": true,
                "execution_authority": false
            }),
        );
    }
    enrich_operational_rules_from_upstream(&state, extract_auth(&headers), &mut live_payload)
        .await;
    let payload = live_payload;

    let canonical_bytes = serde_json::to_vec(&payload).unwrap_or_default();
    let content_sha = format!("sha256:{}", wef_vector_pdf::sha256_hex(&canonical_bytes));
    let lang_slug = match locale {
        WorkbookLocale::En => "en",
        WorkbookLocale::Ko => "ko",
    };

    static XLSX_RESULT_CACHE: std::sync::OnceLock<
        crate::perf_http::SingleflightTtlCache<String, hyper::body::Bytes>,
    > = std::sync::OnceLock::new();
    let xlsx_cache = XLSX_RESULT_CACHE.get_or_init(|| {
        crate::perf_http::SingleflightTtlCache::new(std::time::Duration::from_secs(60), 8)
    });
    let is_security_report = report_id.as_deref() == Some("security-posture-live");
    let entra_snapshot = if is_security_report {
        crate::repos::operations::entra_log_monitor::load_latest_entra_snapshot_value(
            &state.db,
            &win,
        )
        .await
    } else {
        Value::Null
    };
    let site_captures = if is_security_report {
        let capture_dir =
            crate::repos::evidence::site_login_probe::default_capture_dir(&state.workspace_root);
        crate::repos::evidence::site_login_probe::load_latest_site_login_captures(
            &state.db,
            &capture_dir,
        )
        .await
    } else {
        Value::Null
    };
    let mut payload = payload;
    if is_security_report {
        if let Some(obj) = payload.as_object_mut() {
            obj.insert(String::from("site_login_captures"), site_captures.clone());
        }
    }
    let capture_ts = site_captures
        .get("captured_at_utc")
        .and_then(Value::as_str)
        .unwrap_or("");
    let report_slug = if is_security_report {
        "security"
    } else {
        "evidence"
    };
    let cache_key = format!("{report_slug}:{lang_slug}:{content_sha}:{capture_ts}");

    let payload_for_render = payload.clone();
    let entra_for_render = entra_snapshot.clone();
    let content_sha_for_spec = content_sha.clone();
    let xlsx_result: Result<hyper::body::Bytes, String> = xlsx_cache
        .get_or_try_load(cache_key, false, || async move {
            let rendered = tokio::task::spawn_blocking(move || {
                let spec = if is_security_report {
                    super::security_report_export_xlsx::build_security_report_workbook_spec(
                        &payload_for_render,
                        &entra_for_render,
                        locale,
                        false,
                        &content_sha_for_spec,
                    )
                } else {
                    build_evidence_report_workbook_spec(
                        &payload_for_render,
                        locale,
                        false,
                        &content_sha_for_spec,
                    )
                };
                render_xlsx_bytes(&spec).map(|r| r.bytes)
            })
            .await
            .map_err(|err| format!("xlsx_render_join_error: {err}"))?
            .map_err(|err| err.to_string())?;
            Ok(hyper::body::Bytes::from(rendered))
        })
        .await;

    let xlsx_bytes = match xlsx_result {
        Ok(bytes) => bytes,
        Err(err) => {
            return json_api_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({
                    "schema_version": SCHEMA_VERSION,
                    "domain": "evidence",
                    "panel": "reports",
                    "error": "xlsx_render_failed",
                    "detail": err,
                    "read_only": true,
                    "execution_authority": false
                }),
            );
        }
    };

    let safe_win = win
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect::<String>();
    let filename = format!("fdai-evidence-report-{safe_win}-{lang_slug}.xlsx");
    let disposition = format!("attachment; filename=\"{filename}\"");

    let mut resp = Response::new(axum::body::Body::from(xlsx_bytes));
    *resp.status_mut() = StatusCode::OK;
    let resp_headers = resp.headers_mut();
    resp_headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(XLSX_CONTENT_TYPE),
    );
    if let Ok(val) = HeaderValue::from_str(&disposition) {
        resp_headers.insert(header::CONTENT_DISPOSITION, val);
    }
    resp_headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=30"),
    );
    resp_headers.insert(
        HeaderName::from_static("x-fdai-xlsx-engine"),
        HeaderValue::from_static("rust-xlsxwriter"),
    );
    if let Ok(val) = HeaderValue::from_str(&content_sha) {
        resp_headers.insert(HeaderName::from_static("x-fdai-content-sha256"), val);
    }
    resp_headers.insert(
        HeaderName::from_static("x-fdai-measurement-state"),
        HeaderValue::from_static("measured"),
    );
    resp
}

/// Pure mapper transforming an Evidence detailed-report JSON payload into a canonical
/// [`WorkbookSpec`] with a Summary executive dashboard and 4 structured detail sheets.
pub(crate) fn build_evidence_report_workbook_spec(
    payload: &Value,
    locale: WorkbookLocale,
    is_sample: bool,
    content_sha: &str,
) -> WorkbookSpec {
    let window = str_at(payload, &["window"]).unwrap_or("7d").to_string();
    let scope = str_at(payload, &["scope"]).unwrap_or("all").to_string();
    let generated_at = str_at(payload, &["generated_at"])
        .unwrap_or("2026-01-01T00:00:00Z")
        .to_string();
    let report_id = str_at(payload, &["report_id"]).map(ToString::to_string);

    let rules_obj = payload.get("operational_rules");
    let const_obj = payload.get("constitutional_assurance");
    let trust_obj = const_obj.and_then(|c| c.get("trust_routing"));
    let eff_obj = const_obj.and_then(|c| c.get("effect_verification"));
    let assets_obj = payload.get("monitored_assets");
    let problems_obj = payload.get("problem_resources");
    let gov_obj = payload.get("governance_assurance");

    let active_rules = u64_at(rules_obj, "active_rules").unwrap_or(0);
    let catalog_total = u64_at(rules_obj, "catalog_total").unwrap_or(0);
    let evaluated_events = u64_at(rules_obj, "evaluated_events").unwrap_or(0);
    let det_pct = f64_at(trust_obj, "deterministic_pct").map(|v| v / 100.0);
    let scoped_assets = u64_at(assets_obj, "scoped_total").unwrap_or(0);
    let dispatched = u64_at(eff_obj, "dispatched_actions").unwrap_or(0);
    let verified = u64_at(eff_obj, "verified_effects").unwrap_or(0);
    let open_incidents = u64_at(eff_obj, "incidents_open").unwrap_or(0);

    let rules_sheet = build_operational_rules_sheet(rules_obj, locale);
    let problems_sheet = build_problem_resources_sheet(
        problems_obj,
        crate::repos::evidence::left_out_note(payload, locale == WorkbookLocale::En, true),
        locale,
    );
    let assets_sheet = build_monitored_assets_sheet(assets_obj, locale);
    let governance_sheet = build_governance_assurance_sheet(const_obj, gov_obj, rules_obj, locale);

    let problem_count = problems_sheet.rows.len();
    // The sheet lists the first items only. The snapshot carries the totals next to its lists.
    let problem_totals = problems_obj.and_then(|p| p.get("totals"));
    let problem_total = ["incidents", "hil_pending", "code_security", "analyzer_findings"]
        .iter()
        .filter_map(|key| u64_at(problem_totals, key))
        .sum::<u64>()
        .max(problem_count as u64);
    let zvc = ZeroViolationChecks::read(const_obj);

    let kpi_cards = vec![
        KpiCardSpec {
            label: locale.pick("Active Rules", "활성 운영 규칙").to_string(),
            value: KpiValueSource::Static {
                value: CellValue::Integer(active_rules as i64),
            },
            format: ValueFormat::Integer,
            delta_note: match locale {
                WorkbookLocale::Ko => {
                    format!("전체 {catalog_total}개 중 활성 · {evaluated_events}건 평가")
                }
                WorkbookLocale::En => {
                    format!("Of {catalog_total} cataloged · {evaluated_events} evals")
                }
            },
            tone: Tone::Info,
            target_sheet_id: Some(String::from("operational_rules")),
        },
        KpiCardSpec {
            label: locale
                .pick("Deterministic Handling (T0/T1)", "규칙 기반 처리율 (T0/T1)")
                .to_string(),
            value: KpiValueSource::Static {
                value: det_pct.map(CellValue::Float).unwrap_or(CellValue::NotMeasured),
            },
            format: if det_pct.is_some() {
                ValueFormat::Percent
            } else {
                ValueFormat::NotMeasured
            },
            delta_note: locale
                .pick(
                    "Rule & policy resolved before T2 escalation",
                    "T2 호출 전 규칙 기반 정책·규칙 우선 해결",
                )
                .to_string(),
            tone: match det_pct {
                Some(p) if p >= 0.95 => Tone::Positive,
                Some(p) if p >= 0.85 => Tone::Info,
                Some(_) => Tone::Warning,
                None => Tone::Neutral,
            },
            target_sheet_id: Some(String::from("operational_rules")),
        },
        KpiCardSpec {
            label: locale.pick("Monitored Assets", "모니터링 자산").to_string(),
            value: KpiValueSource::Static {
                value: CellValue::Integer(scoped_assets as i64),
            },
            format: ValueFormat::Integer,
            delta_note: match locale {
                WorkbookLocale::Ko => format!("범위 '{scope}' 기준 온톨로지 실측"),
                WorkbookLocale::En => format!("Ontology-grounded within scope '{scope}'"),
            },
            tone: Tone::Info,
            target_sheet_id: Some(String::from("monitored_assets")),
        },
        KpiCardSpec {
            label: locale
                .pick("Effect Verification Rate", "독립 효과 검증률")
                .to_string(),
            value: KpiValueSource::Static {
                value: if dispatched > 0 {
                    CellValue::Float(verified as f64 / dispatched as f64)
                } else {
                    CellValue::NotMeasured
                },
            },
            format: if dispatched > 0 {
                ValueFormat::Percent
            } else {
                ValueFormat::NotMeasured
            },
            delta_note: match locale {
                WorkbookLocale::Ko => format!("독립 검증 {verified}/{dispatched}건 완료"),
                WorkbookLocale::En => format!("{verified}/{dispatched} actions verified"),
            },
            tone: if dispatched > 0 && verified == dispatched {
                Tone::Positive
            } else if dispatched == 0 {
                Tone::Neutral
            } else {
                Tone::Warning
            },
            target_sheet_id: Some(String::from("governance_assurance")),
        },
        KpiCardSpec {
            label: locale
                .pick("Attention Findings & Incidents", "주의 항목 · 진행 중 장애")
                .to_string(),
            value: if problem_total > problem_count as u64 {
                KpiValueSource::Static { value: CellValue::Integer(problem_total as i64) }
            } else {
                KpiValueSource::SheetCount {
                    sheet_id: String::from("problem_resources"),
                    column: 0,
                    cached_value: problem_count as f64,
                }
            },
            format: ValueFormat::Integer,
            delta_note: match locale {
                WorkbookLocale::Ko => format!("진행 중 운영 장애 {open_incidents}건 포함"),
                WorkbookLocale::En => format!("Includes {open_incidents} open incident(s)"),
            },
            tone: if open_incidents > 0 {
                Tone::Critical
            } else if problem_total > 0 {
                Tone::Warning
            } else {
                Tone::Positive
            },
            target_sheet_id: Some(String::from("problem_resources")),
        },
        KpiCardSpec {
            label: locale
                .pick("Constitutional Zero-Violation", "거버넌스 무위반 점검")
                .to_string(),
            value: KpiValueSource::Static {
                value: if zvc.counted > 0 {
                    CellValue::Integer(zvc.violations as i64)
                } else {
                    CellValue::NotMeasured
                },
            },
            format: if zvc.counted > 0 { ValueFormat::Integer } else { ValueFormat::NotMeasured },
            delta_note: match locale {
                WorkbookLocale::Ko => format!("{}개 항목 중 {}개에서 센 위반 건수", zvc.total, zvc.counted),
                WorkbookLocale::En => format!("Violations in {} of {} checks that were counted", zvc.counted, zvc.total),
            },
            tone: if zvc.violations > 0 {
                Tone::Critical
            } else if zvc.all_zero() {
                Tone::Positive
            } else {
                Tone::Neutral
            },
            target_sheet_id: Some(String::from("governance_assurance")),
        },
    ];

    let charts = build_evidence_charts(rules_obj, assets_obj, locale);
    let highlights = build_evidence_highlights(problems_obj, const_obj, gov_obj, locale);

    let narrative = match locale {
        WorkbookLocale::Ko => format!(
            "기간 '{window}' · 범위 '{scope}' 기준 FDAI 운영 감사 보고서입니다. 온톨로지 실측 자산 {scoped_assets}개와 활성 운영 규칙 {active_rules}개를 기준으로 총 {evaluated_events}건의 이벤트를 평가했으며, 독립 효과 검증은 {verified}/{dispatched}건 완료되었습니다. 진행 중 장애는 {open_incidents}건, 주의 항목은 모두 {problem_total}건이며, 상세 시트에서 {problem_count}건을 필터링·검토할 수 있습니다."
        ),
        WorkbookLocale::En => format!(
            "FDAI executive operations & evidence report for window '{window}' and scope '{scope}'. Evaluated {evaluated_events} events across {scoped_assets} ontology-grounded assets and {active_rules} active rules, with {verified}/{dispatched} independent effect verifications completed. There are {open_incidents} open incidents and {problem_total} attention items, {problem_count} of them listed in the detail sheets."
        ),
    };

    WorkbookSpec {
        schema_version: XLSX_WORKBOOK_SPEC_SCHEMA_VERSION.to_string(),
        meta: WorkbookMeta {
            title: locale
                .pick(
                    "FDAI Operations & Evidence Executive Report",
                    "FDAI 운영 · 감사 종합 보고서",
                )
                .to_string(),
            subtitle: match locale {
                WorkbookLocale::Ko => {
                    format!("기간: {window} · 범위: {scope} · 읽기 전용 감사 스냅샷")
                }
                WorkbookLocale::En => {
                    format!("Window: {window} · Scope: {scope} · Read-only audit snapshot")
                }
            },
            organization: String::from("FDAI Autonomous Operations Control Plane"),
            locale,
            window,
            scope,
            generated_at,
            measurement_state: if is_sample {
                MeasurementState::Sample
            } else {
                MeasurementState::Measured
            },
            report_id,
            source_digest: Some(content_sha.to_string()),
        },
        summary: SummarySpec {
            sheet_name: Some(String::from("Summary")),
            executive_narrative: narrative,
            kpi_cards,
            highlights,
            charts,
            include_toc: true,
        },
        sheets: vec![
            rules_sheet,
            problems_sheet,
            assets_sheet,
            governance_sheet,
        ]
        .into_iter()
        .chain(super::accepted_risks_sheet::accepted_risks_sheet(payload, locale))
        .collect(),
    }
}

/// The text of `key`. An English workbook gets its English wording, or `fallback` when there is none.
pub(super) fn in_locale(item: &Value, key: &str, fallback: &str, locale: WorkbookLocale) -> String {
    let text = item.get(key).and_then(Value::as_str).unwrap_or("-");
    let lang = match locale {
        WorkbookLocale::Ko => wef_vector_pdf::PdfLang::Ko,
        WorkbookLocale::En => wef_vector_pdf::PdfLang::En,
    };
    wef_vector_pdf::en_safe_label(text, fallback, lang)
}

fn build_operational_rules_sheet(
    rules_obj: Option<&Value>,
    locale: WorkbookLocale,
) -> DetailSheetSpec {
    let mut rows: Vec<Vec<CellValue>> = Vec::new();
    if let Some(arr) = rules_obj
        .and_then(|r| r.get("top_triggered"))
        .and_then(Value::as_array)
    {
        for item in arr {
            let eval_cnt = item.get("eval_count").and_then(Value::as_u64).unwrap_or(0);
            let comp_cnt = item
                .get("compliant_count")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let viol_cnt = item
                .get("violation_count")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let hil_cnt = item.get("hil_count").and_then(Value::as_u64).unwrap_or(0);
            let rate = if eval_cnt > 0 {
                CellValue::Float(comp_cnt as f64 / eval_cnt as f64)
            } else {
                CellValue::NotMeasured
            };
            let sev = match locale {
                WorkbookLocale::Ko => item
                    .get("severity_ko")
                    .and_then(Value::as_str)
                    .or_else(|| item.get("severity").and_then(Value::as_str))
                    .unwrap_or("보통"),
                WorkbookLocale::En => item
                    .get("severity")
                    .and_then(Value::as_str)
                    .unwrap_or("medium"),
            };
            let label = match locale {
                WorkbookLocale::Ko => item
                    .get("rule_label_ko")
                    .and_then(Value::as_str)
                    .or_else(|| item.get("rule_id").and_then(Value::as_str))
                    .unwrap_or("-"),
                WorkbookLocale::En => item
                    .get("rule_id")
                    .and_then(Value::as_str)
                    .unwrap_or("-"),
            };
            rows.push(vec![
                CellValue::text(item.get("rule_id").and_then(Value::as_str).unwrap_or("-")),
                CellValue::text(label),
                CellValue::text(item.get("domain").and_then(Value::as_str).unwrap_or("-")),
                CellValue::text(item.get("engine").and_then(Value::as_str).unwrap_or("T0")),
                CellValue::text(sev),
                CellValue::Integer(eval_cnt as i64),
                CellValue::Integer(viol_cnt as i64),
                CellValue::Integer(hil_cnt as i64),
                rate,
            ]);
        }
    }

    DetailSheetSpec {
        id: String::from("operational_rules"),
        name: locale
            .pick("Operational Rules", "운영 규칙 현황")
            .to_string(),
        title: locale
            .pick(
                "Top Evaluated Operational & Policy Rules",
                "주요 평가 운영 규칙 · 정책 준수 현황",
            )
            .to_string(),
        description: locale
            .pick(
                "Deterministic T0/T1 rule evaluation volume, violations, pending human approvals, and compliance ratio.",
                "규칙 기반 T0/T1 규칙별 평가 건수, 위반·승인 대기 건수, 준수율(데이터 바) 상세 내역입니다.",
            )
            .to_string(),
        category: SheetCategory::Governance,
        columns: vec![
            col_text(locale.pick("Rule ID", "규칙 ID"), Some(28.0), ColumnTotal::Count),
            col_text(locale.pick("Rule Name", "규칙명"), Some(30.0), ColumnTotal::None),
            col_text(locale.pick("Domain", "영역"), Some(16.0), ColumnTotal::None),
            col_text(locale.pick("Engine", "엔진"), Some(14.0), ColumnTotal::None),
            col_kind(
                locale.pick("Severity", "심각도"),
                ColumnKind::StatusBadge,
                ColumnTotal::None,
            ),
            col_kind(
                locale.pick("Evaluations", "평가 건수"),
                ColumnKind::Integer,
                ColumnTotal::Sum,
            ),
            col_kind(
                locale.pick("Violations", "위반 건수"),
                ColumnKind::Integer,
                ColumnTotal::Sum,
            ),
            col_kind(
                locale.pick("HIL Pending", "승인 대기"),
                ColumnKind::Integer,
                ColumnTotal::Sum,
            ),
            col_kind(
                locale.pick("Compliance Rate", "준수율"),
                ColumnKind::DataBar,
                ColumnTotal::Average,
            ),
        ],
        rows,
        freeze_header: true,
        show_totals_row: true,
    }
}

fn build_problem_resources_sheet(
    problems_obj: Option<&Value>,
    left_out: Option<String>,
    locale: WorkbookLocale,
) -> DetailSheetSpec {
    let mut rows: Vec<Vec<CellValue>> = Vec::new();
    if let Some(p) = problems_obj {
        if let Some(arr) = p.get("incidents").and_then(Value::as_array) {
            for item in arr {
                rows.push(vec![
                    CellValue::text(locale.pick("Incident", "운영 장애")),
                    CellValue::text(item.get("id").and_then(Value::as_str).unwrap_or("-")),
                    CellValue::text(
                        item.get("projected_severity")
                            .and_then(Value::as_str)
                            .unwrap_or("high"),
                    ),
                    CellValue::text(
                        item.get("projected_state")
                            .and_then(Value::as_str)
                            .unwrap_or("-"),
                    ),
                    CellValue::text(in_locale(item, "title", "Operational incident", locale)),
                    CellValue::text(
                        item.get("canonical_opened_at")
                            .and_then(Value::as_str)
                            .unwrap_or("-"),
                    ),
                ]);
            }
        }
        if let Some(arr) = p.get("hil_pending").and_then(Value::as_array) {
            for item in arr {
                rows.push(vec![
                    CellValue::text(locale.pick("HIL Approval", "승인 대기 (HIL)")),
                    CellValue::text(
                        item.get("target_resource_ref")
                            .and_then(Value::as_str)
                            .unwrap_or("-"),
                    ),
                    CellValue::text(
                        item.get("severity").and_then(Value::as_str).unwrap_or("high"),
                    ),
                    CellValue::text(locale.pick("Pending", "승인 대기")),
                    CellValue::text(
                        item.get(locale.pick("rule_id", "rule_label_ko"))
                            .and_then(Value::as_str)
                            .filter(|label| !label.is_empty())
                            .or_else(|| item.get("action_type").and_then(Value::as_str))
                            .unwrap_or("-"),
                    ),
                    CellValue::text(
                        item.get("expires_at")
                            .and_then(Value::as_str)
                            .unwrap_or("-"),
                    ),
                ]);
            }
        }
        if let Some(arr) = p.get("code_security").and_then(Value::as_array) {
            for item in arr {
                rows.push(vec![
                    CellValue::text(locale.pick("Code Security", "코드 보안 사전 점검")),
                    CellValue::text(item.get("repo").and_then(Value::as_str).unwrap_or("-")),
                    CellValue::text(
                        item.get("severity").and_then(Value::as_str).unwrap_or("high"),
                    ),
                    CellValue::text(item.get("rule_id").and_then(Value::as_str).unwrap_or("-")),
                    CellValue::text(in_locale(item, "title", "Code security finding", locale)),
                    CellValue::text(
                        item.get("file_path")
                            .and_then(Value::as_str)
                            .unwrap_or("-"),
                    ),
                ]);
            }
        }
        if let Some(arr) = p.get("analyzer_findings").and_then(Value::as_array) {
            for item in arr {
                rows.push(vec![
                    CellValue::text(locale.pick("Exposure / Signal", "노출 · 연계 위험")),
                    CellValue::text(
                        item.get("resource_ref")
                            .and_then(Value::as_str)
                            .unwrap_or("-"),
                    ),
                    CellValue::text(
                        item.get("severity").and_then(Value::as_str).unwrap_or("high"),
                    ),
                    CellValue::text(item.get("rule_id").and_then(Value::as_str).unwrap_or("-")),
                    CellValue::text(in_locale(item, "summary", "Configuration or exposure finding", locale)),
                    CellValue::text("-"),
                ]);
            }
        }
    }

    DetailSheetSpec {
        id: String::from("problem_resources"),
        name: locale
            .pick("Problem Resources", "주의 리소스 · 장애")
            .to_string(),
        title: locale
            .pick(
                "Active Incidents, Pending Approvals & Security Signals",
                "진행 중 장애 · 승인 대기 · 노출·연계 위험 목록",
            )
            .to_string(),
        description: locale
            .pick(
                "Consolidated operational attention queue across incidents, HIL approvals, code security, and posture anomalies.",
                "운영 장애, 담당자 승인 대기(HIL), 코드 보안 사전 점검 항목, 노출·연계 위험을 통합 정리했습니다.",
            )
            .to_string()
            + &left_out.map(|note| format!(" {note}")).unwrap_or_default(),
        category: SheetCategory::Security,
        columns: vec![
            col_text(locale.pick("Category", "분류"), Some(20.0), ColumnTotal::Count),
            col_text(
                locale.pick("Target / ID", "대상 리소스 · ID"),
                Some(22.0),
                ColumnTotal::None,
            ),
            col_kind(
                locale.pick("Severity", "심각도"),
                ColumnKind::StatusBadge,
                ColumnTotal::None,
            ),
            col_text(
                locale.pick("State / Rule", "상태 · 기준"),
                Some(20.0),
                ColumnTotal::None,
            ),
            col_text(locale.pick("Summary", "요약 내용"), Some(44.0), ColumnTotal::None),
            col_text(
                locale.pick("Timestamp / Ref", "발생 시각 · 경로"),
                Some(24.0),
                ColumnTotal::None,
            ),
        ],
        rows,
        freeze_header: true,
        show_totals_row: true,
    }
}

fn build_monitored_assets_sheet(
    assets_obj: Option<&Value>,
    locale: WorkbookLocale,
) -> DetailSheetSpec {
    let mut rows: Vec<Vec<CellValue>> = Vec::new();
    if let Some(arr) = assets_obj
        .and_then(|a| a.get("by_type"))
        .and_then(Value::as_array)
    {
        for item in arr {
            let count = item.get("count").and_then(Value::as_u64).unwrap_or(0);
            let share = item
                .get("share_pct")
                .and_then(Value::as_f64)
                .map(|v| CellValue::Float(v / 100.0))
                .unwrap_or(CellValue::NotMeasured);
            let label = match locale {
                WorkbookLocale::Ko => item
                    .get("type_label_ko")
                    .and_then(Value::as_str)
                    .or_else(|| item.get("type").and_then(Value::as_str))
                    .unwrap_or("-"),
                WorkbookLocale::En => item.get("type").and_then(Value::as_str).unwrap_or("-"),
            };
            rows.push(vec![
                CellValue::text(item.get("type").and_then(Value::as_str).unwrap_or("-")),
                CellValue::text(label),
                CellValue::Integer(count as i64),
                share,
            ]);
        }
    }

    DetailSheetSpec {
        id: String::from("monitored_assets"),
        name: locale
            .pick("Monitored Assets", "모니터링 자산")
            .to_string(),
        title: locale
            .pick(
                "Ontology-Grounded Asset Distribution by Type",
                "온톨로지 기반 모니터링 자산 유형별 분포",
            )
            .to_string(),
        description: locale
            .pick(
                "Live inventory distribution grounded in FDAI's canonical operating ontology.",
                "FDAI 표준 운영 온톨로지에 실측 등록된 자산 유형별 수량과 점유율(데이터 바)입니다.",
            )
            .to_string(),
        category: SheetCategory::Inventory,
        columns: vec![
            col_text(
                locale.pick("Ontology Type", "온톨로지 유형"),
                Some(24.0),
                ColumnTotal::Count,
            ),
            col_text(locale.pick("Display Name", "표시명"), Some(28.0), ColumnTotal::None),
            col_kind(
                locale.pick("Asset Count", "자산 수"),
                ColumnKind::Integer,
                ColumnTotal::Sum,
            ),
            col_kind(
                locale.pick("Portfolio Share", "비중"),
                ColumnKind::DataBar,
                ColumnTotal::Sum,
            ),
        ],
        rows,
        freeze_header: true,
        show_totals_row: true,
    }
}

fn build_governance_assurance_sheet(
    const_obj: Option<&Value>,
    gov_obj: Option<&Value>,
    rules_obj: Option<&Value>,
    locale: WorkbookLocale,
) -> DetailSheetSpec {
    let mut rows: Vec<Vec<CellValue>> = Vec::new();
    if let Some(arr) = const_obj
        .and_then(|c| c.get("zero_violation_checks"))
        .and_then(Value::as_array)
    {
        for item in arr {
            let count = item.get("count").and_then(Value::as_u64);
            let name = match locale {
                WorkbookLocale::Ko => item
                    .get("name_ko")
                    .and_then(Value::as_str)
                    .or_else(|| item.get("name_en").and_then(Value::as_str))
                    .unwrap_or("-"),
                WorkbookLocale::En => item
                    .get("name_en")
                    .and_then(Value::as_str)
                    .or_else(|| item.get("name_ko").and_then(Value::as_str))
                    .unwrap_or("-"),
            };
            let status_detail = match locale {
                WorkbookLocale::Ko => item
                    .get("status_ko")
                    .and_then(Value::as_str)
                    .or_else(|| item.get("status_en").and_then(Value::as_str))
                    .unwrap_or("-"),
                WorkbookLocale::En => item
                    .get("status_en")
                    .and_then(Value::as_str)
                    .or_else(|| item.get("status_ko").and_then(Value::as_str))
                    .unwrap_or("-"),
            };
            rows.push(vec![
                CellValue::text(item.get("id").and_then(Value::as_str).unwrap_or("ZVC")),
                CellValue::text(item.get("article").and_then(Value::as_str).unwrap_or("-")),
                CellValue::text(name),
                match count {
                    Some(0) => CellValue::text(locale.pick("Passed", "준수")),
                    Some(_) => CellValue::text(locale.pick("Critical", "위반")),
                    None => CellValue::NotMeasured,
                },
                CellValue::text(status_detail),
            ]);
        }
    }

    if let Some(arr) = gov_obj
        .and_then(|g| g.get("fdai_principles"))
        .and_then(Value::as_array)
    {
        for item in arr {
            rows.push(vec![
                CellValue::text(item.get("id").and_then(Value::as_str).unwrap_or("-")),
                CellValue::text(locale.pick("Principle", "원칙")),
                CellValue::text(in_locale(item, "principle", "Operating principle", locale)),
                CellValue::text(in_locale(item, "status", "OK", locale)),
                CellValue::text(match locale {
                    WorkbookLocale::En if item.get("evidence_en").is_some() => {
                        item["evidence_en"].as_str().unwrap_or("-").to_string()
                    }
                    _ => in_locale(item, "evidence", "-", locale),
                }),
            ]);
        }
    }

    if let Some(arr) = rules_obj
        .and_then(|r| r.get("promotion_gates"))
        .and_then(|g| g.get("rows"))
        .and_then(Value::as_array)
    {
        for item in arr {
            let name = item
                .get("action_type_name")
                .and_then(Value::as_str)
                .unwrap_or("-");
            let en = locale.pick("en", "ko") == "en";
            rows.push(vec![
                CellValue::text("GATE"),
                CellValue::text(locale.pick("Promotion Gate", "실제 적용 조건")),
                CellValue::text(name),
                CellValue::text(crate::repos::governance::gate_state_text(item, en)),
                CellValue::text(crate::repos::governance::gate_evidence_text(item, en)),
            ]);
        }
    }

    DetailSheetSpec {
        id: String::from("governance_assurance"),
        name: locale
            .pick("Governance & Assurance", "거버넌스 · 원칙 점검")
            .to_string(),
        title: locale
            .pick(
                "Constitutional Zero-Violation & Promotion Gate Verification",
                "FDAI 거버넌스 무위반 점검 · 실제 적용 조건 현황",
            )
            .to_string(),
        description: locale
            .pick(
                "Zero-violation controls, core operating principles, and ActionType promotion gates. A control that was not counted reads Not measured.",
                "무위반 통제, 핵심 운영 원칙의 근거, ActionType 실제 적용 조건 상태입니다. 위반을 세지 않은 통제는 미측정으로 표시합니다.",
            )
            .to_string(),
        category: SheetCategory::Governance,
        columns: vec![
            col_text(locale.pick("Check ID", "점검 ID"), Some(14.0), ColumnTotal::Count),
            col_text(locale.pick("Reference", "조항 · 구분"), Some(18.0), ColumnTotal::None),
            col_text(locale.pick("Control", "점검 항목"), Some(34.0), ColumnTotal::None),
            col_kind(
                locale.pick("Status", "상태"),
                ColumnKind::StatusBadge,
                ColumnTotal::None,
            ),
            col_text(
                locale.pick("Measured Evidence", "실측 근거"),
                Some(44.0),
                ColumnTotal::None,
            ),
        ],
        rows,
        freeze_header: true,
        show_totals_row: true,
    }
}

fn build_evidence_charts(
    rules_obj: Option<&Value>,
    assets_obj: Option<&Value>,
    locale: WorkbookLocale,
) -> Vec<ChartSpec> {
    let mut charts = Vec::new();

    if let Some(arr) = rules_obj
        .and_then(|r| r.get("by_domain"))
        .and_then(Value::as_array)
    {
        let mut categories = Vec::new();
        let mut events = Vec::new();
        let mut findings = Vec::new();
        for item in arr {
            let label = match locale {
                WorkbookLocale::Ko => item
                    .get("label_ko")
                    .and_then(Value::as_str)
                    .or_else(|| item.get("domain").and_then(Value::as_str))
                    .unwrap_or("-"),
                WorkbookLocale::En => item
                    .get("label_en")
                    .and_then(Value::as_str)
                    .or_else(|| item.get("domain").and_then(Value::as_str))
                    .unwrap_or("-"),
            };
            categories.push(label.to_string());
            events.push(item.get("events").and_then(Value::as_f64).unwrap_or(0.0));
            findings.push(item.get("findings").and_then(Value::as_f64).unwrap_or(0.0));
        }
        if !categories.is_empty() {
            charts.push(ChartSpec {
                title: locale
                    .pick(
                        "Evaluated Events by Operating Domain",
                        "운영 영역별 정책 평가 이벤트",
                    )
                    .to_string(),
                subtitle: None,
                kind: ChartKind::Column,
                categories,
                series: vec![
                    ChartSeriesSpec {
                        name: locale.pick("Evaluated Events", "평가 이벤트").to_string(),
                        values: events,
                        color_hex: Some(String::from("#0F766E")),
                    },
                    ChartSeriesSpec {
                        name: locale.pick("Findings", "탐지 항목").to_string(),
                        values: findings,
                        color_hex: Some(String::from("#5B328A")),
                    },
                ],
                value_format: ValueFormat::Integer,
                show_data_labels: true,
            });
        }
    }

    if let Some(arr) = assets_obj
        .and_then(|a| a.get("by_type"))
        .and_then(Value::as_array)
    {
        let mut categories = Vec::new();
        let mut counts = Vec::new();
        for item in arr.iter().take(6) {
            let label = match locale {
                WorkbookLocale::Ko => item
                    .get("type_label_ko")
                    .and_then(Value::as_str)
                    .or_else(|| item.get("type").and_then(Value::as_str))
                    .unwrap_or("-"),
                WorkbookLocale::En => item.get("type").and_then(Value::as_str).unwrap_or("-"),
            };
            categories.push(label.to_string());
            counts.push(item.get("count").and_then(Value::as_f64).unwrap_or(0.0));
        }
        if categories.len() >= 2 {
            charts.push(ChartSpec {
                title: locale
                    .pick("Monitored Asset Composition", "모니터링 자산 유형 비중")
                    .to_string(),
                subtitle: None,
                kind: ChartKind::Doughnut,
                categories,
                series: vec![ChartSeriesSpec {
                    name: locale.pick("Assets", "자산 수").to_string(),
                    values: counts,
                    color_hex: None,
                }],
                value_format: ValueFormat::Integer,
                show_data_labels: true,
            });
        }
    }

    charts
}

/// The zero-violation checks of the payload. A check without a count was not measured.
struct ZeroViolationChecks {
    total: usize,
    counted: usize,
    violations: u64,
}

impl ZeroViolationChecks {
    fn read(const_obj: Option<&Value>) -> Self {
        let checks = const_obj
            .and_then(|c| c.get("zero_violation_checks"))
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice);
        let counts: Vec<u64> = checks
            .iter()
            .filter_map(|v| v.get("count").and_then(Value::as_u64))
            .collect();
        Self { total: checks.len(), counted: counts.len(), violations: counts.iter().sum() }
    }

    fn all_zero(&self) -> bool {
        self.total > 0 && self.counted == self.total && self.violations == 0
    }
}

/// What the report really checked of the audit chain. It says "no gap" only for the records that were read.
fn audit_chain_sentence(gov_obj: Option<&Value>, locale: WorkbookLocale) -> String {
    let integrity = gov_obj.and_then(|g| g.get("integrity"));
    let checked = u64_at(integrity, "checked_window").unwrap_or(0);
    match integrity.and_then(|i| i.get("status")).and_then(Value::as_str) {
        Some("verified") if checked > 0 => {
            let all = u64_at(integrity, "audit_total").is_some_and(|total| checked >= total);
            match (locale, all) {
                (WorkbookLocale::Ko, true) => format!("감사 기록 전체 {checked}건의 연결을 검사했고 끊긴 곳이 없습니다."),
                (WorkbookLocale::Ko, false) => format!("감사 기록 최근 {checked}건의 연결을 검사했고 끊긴 곳이 없습니다."),
                (WorkbookLocale::En, true) => format!("The links of all {checked} audit records were checked and none is broken."),
                (WorkbookLocale::En, false) => format!("The links of the latest {checked} audit records were checked and none is broken."),
            }
        }
        Some("tampered") => locale
            .pick("The check of the audit chain found broken links.", "감사 체인 검사에서 끊긴 연결을 찾았습니다.")
            .to_string(),
        _ => locale
            .pick("The audit chain was not checked for this report.", "이 보고서에서는 감사 체인을 검사하지 않았습니다.")
            .to_string(),
    }
}

fn build_evidence_highlights(
    problems_obj: Option<&Value>,
    const_obj: Option<&Value>,
    gov_obj: Option<&Value>,
    locale: WorkbookLocale,
) -> Vec<HighlightItem> {
    let mut items = Vec::new();
    let zvc = ZeroViolationChecks::read(const_obj);
    if zvc.violations > 0 {
        items.push(HighlightItem {
            severity: Tone::Critical,
            category: locale.pick("Assurance", "거버넌스").to_string(),
            headline: match locale {
                WorkbookLocale::Ko => format!("무위반 통제에서 위반 {}건이 나왔습니다", zvc.violations),
                WorkbookLocale::En => format!("{} violation(s) of the zero-violation controls", zvc.violations),
            },
            detail: audit_chain_sentence(gov_obj, locale),
            recommended_action: locale
                .pick(
                    "Inspect the controls marked Critical in the Governance & Assurance sheet.",
                    "거버넌스 · 원칙 점검 시트에서 위반으로 표시된 항목을 확인하세요.",
                )
                .to_string(),
            target_sheet_id: Some(String::from("governance_assurance")),
        });
    }
    if let Some(p) = problems_obj {
        if let Some(inc) = p
            .get("incidents")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
        {
            let title = in_locale(inc, "title", "Operational incident", locale);
            let id = inc.get("id").and_then(Value::as_str).unwrap_or("INC");
            items.push(HighlightItem {
                severity: Tone::Critical,
                category: locale.pick("Incident", "운영 장애").to_string(),
                headline: format!("{id}: {title}"),
                detail: locale
                    .pick(
                        "Tracked in operational incident ledger with correlated RCA evidence.",
                        "운영 장애 원장에 기록되어 RCA 근거와 함께 추적 중입니다.",
                    )
                    .to_string(),
                recommended_action: locale
                    .pick(
                        "Inspect Problem Resources sheet and verify rollback/mitigation status.",
                        "주의 리소스 · 장애 시트에서 완화 상태 및 영향 범위를 확인하세요.",
                    )
                    .to_string(),
                target_sheet_id: Some(String::from("problem_resources")),
            });
        }
        if let Some(hil) = p
            .get("hil_pending")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
        {
            let target = hil
                .get("target_resource_ref")
                .and_then(Value::as_str)
                .unwrap_or("-");
            let action = hil
                .get("action_type")
                .and_then(Value::as_str)
                .unwrap_or("-");
            items.push(HighlightItem {
                severity: Tone::Warning,
                category: locale.pick("Approval Gate", "담당자 승인").to_string(),
                headline: match locale {
                    WorkbookLocale::Ko => format!("승인 대기: {target} ({action})"),
                    WorkbookLocale::En => format!("Pending human approval: {target} ({action})"),
                },
                detail: locale
                    .pick(
                        "No state mutation is dispatched until explicit human approval is recorded.",
                        "명시적 담당자 승인 전에는 어떠한 리소스 변경도 실행되지 않습니다.",
                    )
                    .to_string(),
                recommended_action: locale
                    .pick(
                        "Review dry-run & rollback plan in Console Approvals before approving.",
                        "콘솔 승인 화면에서 사전 모의 실행 및 롤백 계획을 검토 후 승인 여부를 결정하세요.",
                    )
                    .to_string(),
                target_sheet_id: Some(String::from("problem_resources")),
            });
        }
    }

    if let Some(domains) = const_obj
        .and_then(|c| c.get("operating_domains"))
        .and_then(Value::as_array)
    {
        for dom in domains {
            if dom.get("state").and_then(Value::as_str) == Some("uncollected") {
                let d_name = match locale {
                    WorkbookLocale::Ko => dom
                        .get("domain_ko")
                        .and_then(Value::as_str)
                        .unwrap_or("FinOps"),
                    WorkbookLocale::En => dom
                        .get("domain_en")
                        .and_then(Value::as_str)
                        .unwrap_or("FinOps"),
                };
                let summary = match locale {
                    WorkbookLocale::Ko => dom.get("summary_ko").and_then(Value::as_str).unwrap_or("-"),
                    WorkbookLocale::En => dom.get("summary_en").and_then(Value::as_str).unwrap_or("-"),
                };
                items.push(HighlightItem {
                    severity: Tone::Info,
                    category: locale.pick("Not Measured", "미측정 경계").to_string(),
                    headline: format!("{d_name}"),
                    detail: summary.to_string(),
                    recommended_action: locale
                        .pick(
                            "Connect FOCUS billing export in Settings > Integrations for measured cost visibility.",
                            "실측 비용 가시성 확보를 위해 설정 > 연동 메뉴에서 FOCUS 청구서 내보내기를 연결하세요.",
                        )
                        .to_string(),
                    target_sheet_id: Some(String::from("governance_assurance")),
                });
            }
        }
    }

    if items.is_empty() {
        items.push(HighlightItem {
            severity: if zvc.all_zero() { Tone::Positive } else { Tone::Info },
            category: locale.pick("Assurance", "거버넌스").to_string(),
            headline: match (locale, zvc.counted) {
                (WorkbookLocale::Ko, 0) => String::from("주의 항목은 없지만 무위반 통제는 측정하지 않았습니다"),
                (WorkbookLocale::En, 0) => String::from("No attention item, but the zero-violation controls were not measured"),
                (WorkbookLocale::Ko, n) => format!("무위반 통제 {}개 중 측정한 {n}개에서 위반이 없습니다", zvc.total),
                (WorkbookLocale::En, n) => format!("No violation in the {n} of {} zero-violation controls that were measured", zvc.total),
            },
            detail: audit_chain_sentence(gov_obj, locale),
            recommended_action: locale
                .pick(
                    "Archive workbook with its X-FDAI-Content-SHA256 header for audit handover.",
                    "응답 헤더의 SHA-256 확인 코드와 함께 감사 인수인계 자료로 보관하세요.",
                )
                .to_string(),
            target_sheet_id: Some(String::from("governance_assurance")),
        });
    }

    items
}

pub(super) fn col_text(header: &str, min_width: Option<f64>, total: ColumnTotal) -> ColumnSpec {
    ColumnSpec {
        header: header.to_string(),
        kind: ColumnKind::Text,
        min_width,
        max_width: Some(46.0),
        wrap_text: min_width.is_some_and(|w| w >= 30.0),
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

fn str_at<'a>(val: &'a Value, path: &[&str]) -> Option<&'a str> {
    let mut cur = val;
    for key in path {
        cur = cur.get(*key)?;
    }
    cur.as_str()
}

fn u64_at(obj: Option<&Value>, key: &str) -> Option<u64> {
    obj.and_then(|v| v.get(key)).and_then(Value::as_u64)
}

fn f64_at(obj: Option<&Value>, key: &str) -> Option<f64> {
    obj.and_then(|v| v.get(key)).and_then(Value::as_f64)
}
