// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Executive Excel (`.xlsx`) workbook builder for FDAI Security & Entra Log Forensics reports.
//!
//! Renders a bilingual (`Ko` / `En`) multi-sheet executive workbook using `fdai-contracts`'s
//! declarative [`WorkbookSpec`] and `fdai-xlsx-export`'s pure-Rust renderer:
//! - `Summary` executive dashboard with TOC, 6 KPI cards, native Excel charts, and highlights
//! - 8 structured detail sheets covering detection categories, daily anomalies, plane metrics,
//!   Zero-PII pseudonymized actors, SP secret lifecycle, 3-tier CVE/exposure risks,
//!   prioritized remediation checklist, and Entra error-code / policy glossary.
//!
//! Zero-PII & Honesty invariants:
//! - Uncollected Entra telemetry is reported as [`CellValue::NotMeasured`] (never fabricated as `0`).
//! - Confirmed CVEs/KEVs are strictly separated from exposure/attack-path risks and pre-check signals.
//! - All recommendations are advisory and preserve human approval boundaries.

use fdai_contracts::xlsx_workbook::{
    CellValue, ChartKind, ChartSeriesSpec, ChartSpec, ColumnKind, ColumnSpec, ColumnTotal,
    DetailSheetSpec, HighlightItem, KpiCardSpec, KpiValueSource, MeasurementState, SheetCategory,
    SummarySpec, Tone, ValueFormat, WorkbookLocale, WorkbookMeta, WorkbookSpec,
    XLSX_WORKBOOK_SPEC_SCHEMA_VERSION,
};
use fdai_xlsx_export::render_xlsx_bytes;
use serde_json::Value;

use super::wef_vector_pdf::en_risk_summary;

#[derive(Clone, Debug)]
struct CategoryRow {
    category: String,
    plane: String,
    severity: String,
    count: u64,
    recommended_action: String,
}

#[derive(Clone, Debug)]
struct DailyAnomalyRow {
    date: String,
    total_events: u64,
    high_risk_signals: u64,
    audit_changes: u64,
    spike: bool,
}

#[derive(Clone, Debug)]
struct ActorRow {
    actor_hmac: String,
    hit_count: u64,
    planes: String,
    primary_category: String,
}

#[derive(Clone, Debug)]
struct SpSecretRow {
    app_pseudonym: String,
    event_type: String,
    error_code: String,
    count: u64,
    severity: String,
    first_seen: String,
    last_seen: String,
    recommendation: String,
}

#[derive(Clone, Debug)]
struct RiskItemRow {
    tier_index: u8,
    severity: String,
    rule_or_id: String,
    resource: String,
    summary: String,
}

#[derive(Clone, Debug)]
struct RemediationRow {
    priority: String,
    category: String,
    title: String,
    action_plan: String,
    authority_boundary: String,
}

#[derive(Clone, Debug)]
struct ExtractedSecurityMetrics {
    window: String,
    scope: String,
    generated_at: String,
    entra_measured: bool,
    signins_evaluated: Option<u64>,
    audit_events_evaluated: Option<u64>,
    critical_signals: Option<u64>,
    high_signals: Option<u64>,
    medium_signals: Option<u64>,
    privileged_role_changes: Option<u64>,
    app_credential_changes: Option<u64>,
    ca_policy_changes: Option<u64>,
    confirmed_cve_count: u64,
    code_sec_crit_high: u64,
    exposure_risk_count: u64,
    precheck_signal_count: u64,
    /// False when the console could not read the risks, so the counts and the list lack some.
    risks_read: bool,
    /// Checks and findings that the workbook could not include.
    code_left_out: Option<String>,
    zero_pii_enforced: bool,
    audit_integrity_status: String,
    unobserved_sources: Vec<String>,
    categories: Vec<CategoryRow>,
    daily_anomalies: Vec<DailyAnomalyRow>,
    actors: Vec<ActorRow>,
    sp_secrets: Vec<SpSecretRow>,
    risks: Vec<RiskItemRow>,
    remediations: Vec<RemediationRow>,
}

/// Pure mapper transforming a security posture payload and an Entra log snapshot into a
/// canonical [`WorkbookSpec`] with an executive `Summary` sheet and 8 structured detail sheets.
pub(crate) fn build_security_report_workbook_spec(
    payload: &Value,
    entra_snapshot: &Value,
    locale: WorkbookLocale,
    is_sample: bool,
    content_sha: &str,
) -> WorkbookSpec {
    let metrics = extract_security_metrics(payload, entra_snapshot, locale);

    let measurement_state = if is_sample {
        MeasurementState::Sample
    } else if !metrics.entra_measured && metrics.risks.is_empty() {
        MeasurementState::NotMeasured
    } else if !metrics.entra_measured || !metrics.unobserved_sources.is_empty() {
        MeasurementState::Partial
    } else {
        MeasurementState::Measured
    };

    let sheets = vec![
        build_detection_categories_sheet(&metrics, locale),
        build_daily_anomalies_sheet(&metrics, locale),
        build_plane_metrics_sheet(&metrics, locale),
        build_top_actors_sheet(&metrics, locale),
        build_sp_secret_tracking_sheet(&metrics, locale),
        build_cve_and_exposure_sheet(&metrics, locale),
        build_remediation_checklist_sheet(&metrics, locale),
        sheets_and_tests::build_site_login_audit_sheet(payload, locale),
        build_glossary_guide_sheet(&metrics, locale),
    ]
    .into_iter()
    .chain(super::accepted_risks_sheet::accepted_risks_sheet(payload, locale))
    .collect::<Vec<_>>();

    let kpi_cards = build_kpi_cards(&metrics, locale);
    let charts = build_charts(&metrics, locale);
    let highlights = build_highlights(&metrics, locale);
    let narrative = build_executive_narrative(&metrics, is_sample, locale);

    let title = if is_sample {
        locale
            .pick(
                "FDAI Security & Entra Log Forensics Report (Sample)",
                "FDAI 보안 · Entra 로그인·감사 종합 분석 보고서 (예시)",
            )
            .to_string()
    } else {
        locale
            .pick(
                "FDAI Security & Entra Log Forensics Report",
                "FDAI 보안 · Entra 로그인·감사 종합 분석 보고서",
            )
            .to_string()
    };

    let subtitle = locale
        .pick(
            "Zero-PII security posture, Entra sign-in & directory audit forensics, and 3-tier risk governance (Read-Only Advisory)",
            "Zero-PII 보안 태세, Entra 로그인·디렉터리 감사 분석, 3계층 위험 분리 거버넌스 보고서 (읽기 전용 자문)",
        )
        .to_string();

    let scope_display = format!(
        "{} | {}",
        metrics.scope,
        if metrics.zero_pii_enforced {
            locale.pick("Zero-PII Boundary Verified", "Zero-PII 가명화 경계 검증")
        } else {
            locale.pick(
                "Privacy Boundary Review Required",
                "개인정보 경계 점검 필요",
            )
        }
    );

    let report_id = str_at(payload, &["report_id"])
        .or_else(|| str_at(payload, &["meta", "report_id"]))
        .map(ToString::to_string);

    let source_digest = if content_sha.trim().is_empty() {
        None
    } else {
        Some(content_sha.to_string())
    };

    WorkbookSpec {
        schema_version: String::from(XLSX_WORKBOOK_SPEC_SCHEMA_VERSION),
        meta: WorkbookMeta {
            title,
            subtitle,
            organization: String::from("FDAI Autonomous Cloud Operations"),
            locale,
            window: metrics.window,
            scope: scope_display,
            generated_at: metrics.generated_at,
            measurement_state,
            report_id,
            source_digest,
        },
        summary: SummarySpec {
            sheet_name: Some(locale.pick("Summary", "요약 대시보드").to_string()),
            executive_narrative: narrative,
            kpi_cards,
            highlights,
            charts,
            include_toc: true,
        },
        sheets,
    }
}

/// Builds and renders the Security & Entra Log Forensics Excel workbook to raw `.xlsx` bytes.
pub(crate) fn render_security_report_xlsx(
    payload: &Value,
    entra_snapshot: &Value,
    locale: WorkbookLocale,
    is_sample: bool,
    content_sha: &str,
) -> Result<Vec<u8>, String> {
    let spec = build_security_report_workbook_spec(
        payload,
        entra_snapshot,
        locale,
        is_sample,
        content_sha,
    );
    spec.validate()?;
    render_xlsx_bytes(&spec)
        .map(|rendered| rendered.bytes)
        .map_err(|err| err.to_string())
}

fn extract_security_metrics(
    payload: &Value,
    entra_snapshot: &Value,
    locale: WorkbookLocale,
) -> ExtractedSecurityMetrics {
    let window = str_at(payload, &["window"])
        .or_else(|| str_at(entra_snapshot, &["window"]))
        .unwrap_or("7d")
        .to_string();
    let scope = str_at(payload, &["scope"])
        .or_else(|| str_at(entra_snapshot, &["scope"]))
        .unwrap_or("all")
        .to_string();
    let generated_at = str_at(payload, &["generated_at"])
        .or_else(|| str_at(payload, &["generated_at_utc"]))
        .or_else(|| str_at(entra_snapshot, &["generated_at_utc"]))
        .or_else(|| str_at(entra_snapshot, &["generated_at"]))
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("1970-01-01T00:00:00Z")
        .to_string();

    let entra_state = str_at(entra_snapshot, &["measurement_state"])
        .unwrap_or("")
        .to_ascii_lowercase();

    let signins_evaluated = first_u64(
        entra_snapshot,
        &[
            &["signins_evaluated"],
            &["summary", "signins_evaluated"],
            &["entra_metrics", "signins_evaluated"],
            &["entra_metrics", "signin_rows"],
            &["in_window_rows"],
        ],
    );
    let audit_events_evaluated = first_u64(
        entra_snapshot,
        &[
            &["audit_events_evaluated"],
            &["summary", "audit_events_evaluated"],
            &["entra_metrics", "audit_events_evaluated"],
            &["entra_metrics", "audit_rows"],
        ],
    );
    let critical_signals = first_u64(
        entra_snapshot,
        &[
            &["critical_signals"],
            &["summary", "critical_signals"],
            &["severity_counts", "critical"],
        ],
    );
    let high_signals = first_u64(
        entra_snapshot,
        &[
            &["high_signals"],
            &["summary", "high_signals"],
            &["severity_counts", "high"],
        ],
    );
    let medium_signals = first_u64(
        entra_snapshot,
        &[
            &["medium_signals"],
            &["summary", "medium_signals"],
            &["severity_counts", "medium"],
        ],
    );
    let privileged_role_changes = first_u64(
        entra_snapshot,
        &[
            &["privileged_role_changes"],
            &["summary", "privileged_role_changes"],
            &["entra_metrics", "privileged_role_changes"],
        ],
    );
    let app_credential_changes = first_u64(
        entra_snapshot,
        &[
            &["app_credential_changes"],
            &["summary", "app_credential_changes"],
            &["entra_metrics", "app_credential_changes"],
        ],
    );
    let ca_policy_changes = first_u64(
        entra_snapshot,
        &[
            &["ca_policy_changes"],
            &["summary", "ca_policy_changes"],
            &["entra_metrics", "ca_policy_changes"],
        ],
    );

    let categories = extract_categories(entra_snapshot, locale);
    let daily_anomalies = extract_daily_anomalies(entra_snapshot);
    let actors = extract_actors(entra_snapshot);
    let sp_secrets = extract_sp_secrets(entra_snapshot, locale);
    let risks = extract_risks(payload, locale);

    let entra_measured = entra_state != "not-measured"
        && (signins_evaluated.is_some()
            || audit_events_evaluated.is_some()
            || !categories.is_empty()
            || !daily_anomalies.is_empty()
            || entra_state == "measured");

    let confirmed_cve_count = first_u64(
        payload,
        &[
            &["summary", "confirmed_cve_count"],
            &["summary", "confirmed_vulnerabilities"],
            &["security_summary", "confirmed_cve_count"],
        ],
    )
    .unwrap_or_else(|| risks.iter().filter(|r| r.tier_index == 1).count() as u64);

    let code_sec_crit_high = first_u64(
        payload,
        &[
            &["summary", "code_security_critical_high"],
            &["security_summary", "code_security_critical_high"],
        ],
    )
    .unwrap_or_else(|| {
        risks
            .iter()
            .filter(|r| {
                let s = r.severity.to_ascii_lowercase();
                s == "critical" || s == "high"
            })
            .count() as u64
    });

    let exposure_risk_count = first_u64(
        payload,
        &[
            &["summary", "exposure_risk_count"],
            &["security_summary", "exposure_risk_count"],
        ],
    )
    .unwrap_or_else(|| risks.iter().filter(|r| r.tier_index == 2).count() as u64);

    let precheck_signal_count = first_u64(
        payload,
        &[
            &["summary", "precheck_signal_count"],
            &["security_summary", "precheck_signal_count"],
        ],
    )
    .unwrap_or_else(|| risks.iter().filter(|r| r.tier_index == 3).count() as u64);

    let zero_pii_enforced = entra_snapshot
        .get("zero_pii_enforced")
        .and_then(Value::as_bool)
        .or_else(|| {
            entra_snapshot
                .get("privacy_boundary")
                .and_then(Value::as_str)
                .map(|s| s.to_ascii_lowercase().contains("zero"))
        })
        .unwrap_or(true);

    let audit_integrity_status = str_at(payload, &["integrity", "status"])
        .or_else(|| str_at(payload, &["summary", "audit_chain_integrity"]))
        .unwrap_or("not-measured")
        .to_string();

    let mut unobserved_sources = Vec::new();
    for arr_opt in [
        entra_snapshot
            .get("unobserved_sources")
            .and_then(Value::as_array),
        payload.get("unobserved_sources").and_then(Value::as_array),
    ]
    .into_iter()
    .flatten()
    {
        for entry in arr_opt {
            if let Some(s) = entry.as_str() {
                if !s.trim().is_empty() && !unobserved_sources.iter().any(|x| x == s) {
                    unobserved_sources.push(s.trim().to_string());
                }
            } else if let Some(name) = entry.get("source").and_then(Value::as_str) {
                let reason = entry
                    .get("reason")
                    .and_then(Value::as_str)
                    .unwrap_or("not-measured");
                let text = format!("{name} ({reason})");
                if !unobserved_sources.iter().any(|x| x == &text) {
                    unobserved_sources.push(text);
                }
            }
        }
    }
    if !entra_measured && unobserved_sources.is_empty() {
        unobserved_sources.push(
            locale
                .pick(
                    "Entra ID Sign-in & Directory Audit logs (not collected in this window)",
                    "Entra ID 로그인 · 디렉터리 감사 로그 (본 조회 구간 미수집)",
                )
                .to_string(),
        );
    }

    let remediations = extract_remediations(
        entra_snapshot,
        payload,
        &categories,
        &sp_secrets,
        &risks,
        locale,
    );

    ExtractedSecurityMetrics {
        window,
        scope,
        generated_at,
        entra_measured,
        signins_evaluated,
        audit_events_evaluated,
        critical_signals,
        high_signals,
        medium_signals,
        privileged_role_changes,
        app_credential_changes,
        ca_policy_changes,
        confirmed_cve_count,
        code_sec_crit_high,
        exposure_risk_count,
        precheck_signal_count,
        code_left_out: crate::repos::evidence::left_out_note(payload, locale == WorkbookLocale::En, true),
        risks_read: payload.pointer("/security_summary/risks_read") != Some(&Value::Bool(false)),
        zero_pii_enforced,
        audit_integrity_status,
        unobserved_sources,
        categories,
        daily_anomalies,
        actors,
        sp_secrets,
        risks,
        remediations,
    }
}

fn extract_categories(entra_snapshot: &Value, locale: WorkbookLocale) -> Vec<CategoryRow> {
    let mut rows = Vec::new();
    if let Some(arr) = entra_snapshot
        .get("detection_categories")
        .or_else(|| entra_snapshot.get("categories"))
        .and_then(Value::as_array)
    {
        for item in arr {
            let category = item
                .get("category")
                .or_else(|| item.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("unclassified")
                .to_string();
            let plane = item
                .get("plane")
                .and_then(Value::as_str)
                .map(ToString::to_string)
                .unwrap_or_else(|| infer_plane_from_category(&category));
            let severity = item
                .get("severity")
                .and_then(Value::as_str)
                .map(ToString::to_string)
                .unwrap_or_else(|| infer_severity_from_category(&category));
            let count = item
                .get("count")
                .or_else(|| item.get("event_count"))
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let recommended_action = item
                .get("recommended_action")
                .and_then(Value::as_str)
                .map(ToString::to_string)
                .unwrap_or_else(|| default_category_action(&category, locale));
            rows.push(CategoryRow {
                category,
                plane,
                severity,
                count,
                recommended_action,
            });
        }
    } else if let Some(map) = entra_snapshot
        .get("category_counts")
        .and_then(Value::as_object)
    {
        for (cat, val) in map {
            let count = val.as_u64().unwrap_or(0);
            rows.push(CategoryRow {
                category: cat.clone(),
                plane: infer_plane_from_category(cat),
                severity: infer_severity_from_category(cat),
                count,
                recommended_action: default_category_action(cat, locale),
            });
        }
    }
    rows.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then_with(|| a.category.cmp(&b.category))
    });
    rows
}

fn extract_daily_anomalies(entra_snapshot: &Value) -> Vec<DailyAnomalyRow> {
    let mut rows = Vec::new();
    if let Some(arr) = entra_snapshot
        .get("daily_summary")
        .or_else(|| entra_snapshot.get("daily_anomalies"))
        .and_then(Value::as_array)
    {
        for item in arr {
            let date = item
                .get("date")
                .or_else(|| item.get("day"))
                .and_then(Value::as_str)
                .unwrap_or("-")
                .to_string();
            let total_events = item
                .get("total_events")
                .or_else(|| item.get("total_rows"))
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let high_risk_signals = item
                .get("high_risk_signals")
                .or_else(|| item.get("anomaly_candidate_rows"))
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let audit_changes = item
                .get("audit_changes")
                .or_else(|| item.pointer("/planes/entra_audit"))
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let spike = item
                .get("spike")
                .or_else(|| item.get("is_spike"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            rows.push(DailyAnomalyRow {
                date,
                total_events,
                high_risk_signals,
                audit_changes,
                spike,
            });
        }
    } else if let Some(map) = entra_snapshot
        .get("daily_summary")
        .and_then(Value::as_object)
    {
        for (date, item) in map {
            let total_events = item
                .get("total_events")
                .or_else(|| item.get("total_rows"))
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let high_risk_signals = item
                .get("high_risk_signals")
                .or_else(|| item.get("anomaly_candidate_rows"))
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let audit_changes = item
                .get("audit_changes")
                .or_else(|| item.pointer("/planes/entra_audit"))
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let spike = item
                .get("spike")
                .or_else(|| item.get("is_spike"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            rows.push(DailyAnomalyRow {
                date: date.clone(),
                total_events,
                high_risk_signals,
                audit_changes,
                spike,
            });
        }
    }
    rows.sort_by(|a, b| a.date.cmp(&b.date));

    // Automatically mark statistical spikes when none were explicitly flagged and >= 3 days exist.
    if rows.len() >= 3 && !rows.iter().any(|r| r.spike) {
        let sum: u64 = rows.iter().map(|r| r.high_risk_signals).sum();
        let avg = sum as f64 / rows.len() as f64;
        if avg > 0.0 {
            for row in &mut rows {
                if (row.high_risk_signals as f64) >= (avg * 1.8).max(3.0) {
                    row.spike = true;
                }
            }
        }
    }
    rows
}

fn extract_actors(entra_snapshot: &Value) -> Vec<ActorRow> {
    let mut rows = Vec::new();
    if let Some(arr) = entra_snapshot
        .get("top_pseudonymized_actors")
        .or_else(|| entra_snapshot.get("top_actors"))
        .and_then(Value::as_array)
    {
        for item in arr {
            let actor_hmac = item
                .get("actor_hmac")
                .or_else(|| item.get("actor"))
                .and_then(Value::as_str)
                .unwrap_or("actor_unlabeled")
                .to_string();
            let hit_count = item
                .get("hit_count")
                .or_else(|| item.get("count"))
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let planes = item
                .get("planes")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .or_else(|| {
                    item.get("planes")
                        .and_then(Value::as_str)
                        .map(ToString::to_string)
                })
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| String::from("entra_signin"));
            let primary_category = item
                .get("primary_category")
                .or_else(|| item.get("category"))
                .and_then(Value::as_str)
                .unwrap_or("signin_anomaly")
                .to_string();
            rows.push(ActorRow {
                actor_hmac,
                hit_count,
                planes,
                primary_category,
            });
        }
    }
    rows.sort_by(|a, b| {
        b.hit_count
            .cmp(&a.hit_count)
            .then_with(|| a.actor_hmac.cmp(&b.actor_hmac))
    });
    rows
}

fn extract_sp_secrets(entra_snapshot: &Value, locale: WorkbookLocale) -> Vec<SpSecretRow> {
    let mut rows = Vec::new();
    if let Some(arr) = entra_snapshot
        .get("sp_secret_tracking")
        .and_then(Value::as_array)
    {
        for item in arr {
            let app_pseudonym = item
                .get("app_pseudonym")
                .or_else(|| item.get("sp_id"))
                .or_else(|| item.get("sp_name"))
                .and_then(Value::as_str)
                .unwrap_or("sp_unlabeled")
                .to_string();
            let invalid_7000215 = item
                .get("invalid_secret_7000215_count")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let expired_7000222 = item
                .get("expired_secret_7000222_count")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let event_type = item
                .get("event_type")
                .or_else(|| item.get("credential_kind"))
                .and_then(Value::as_str)
                .unwrap_or("credential_lifecycle")
                .to_string();
            let error_code = item
                .get("error_code")
                .and_then(Value::as_str)
                .map(ToString::to_string)
                .unwrap_or_else(|| {
                    if invalid_7000215 > 0 {
                        String::from("7000215")
                    } else if expired_7000222 > 0 {
                        String::from("7000222")
                    } else {
                        String::from("-")
                    }
                });
            let count = item
                .get("count")
                .and_then(Value::as_u64)
                .unwrap_or_else(|| {
                    let combined = invalid_7000215
                        + expired_7000222
                        + item
                            .get("sign_in_success_count")
                            .and_then(Value::as_u64)
                            .unwrap_or(0);
                    combined.max(1)
                });
            let severity = item
                .get("severity")
                .or_else(|| item.get("risk_tier"))
                .and_then(Value::as_str)
                .unwrap_or("medium")
                .to_string();
            let first_seen = item
                .get("first_seen")
                .or_else(|| item.get("added_at_utc"))
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("-")
                .to_string();
            let last_seen = item
                .get("last_seen")
                .or_else(|| item.get("removed_at_utc"))
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("-")
                .to_string();
            let recommendation = item
                .get("recommendation")
                .and_then(Value::as_str)
                .map(ToString::to_string)
                .unwrap_or_else(|| {
                    if error_code == "7000215" {
                        locale
                            .pick(
                                "Rotate invalid client secret and migrate to Managed Identity / Federated Credential",
                                "유효하지 않은 시크릿 교체 및 관리 ID · 연합 자격증명 전환 검토",
                            )
                            .to_string()
                    } else {
                        locale
                            .pick(
                                "Review credential addition audit trail and verify owner authorization",
                                "자격증명 추가 감사 이력 검토 및 소유자 승인 여부 확인",
                            )
                            .to_string()
                    }
                });
            rows.push(SpSecretRow {
                app_pseudonym,
                event_type,
                error_code,
                count,
                severity,
                first_seen,
                last_seen,
                recommendation,
            });
        }
    }
    rows
}

fn extract_risks(payload: &Value, locale: WorkbookLocale) -> Vec<RiskItemRow> {
    let mut rows = Vec::new();
    let problems = payload.get("problem_resources");

    if let Some(arr) = problems
        .and_then(|p| {
            p.get("confirmed_vulnerabilities")
                .or_else(|| p.get("vulnerabilities"))
                .or_else(|| p.get("cves"))
        })
        .and_then(Value::as_array)
    {
        for item in arr {
            rows.push(RiskItemRow {
                tier_index: 1,
                severity: item
                    .get("severity")
                    .and_then(Value::as_str)
                    .unwrap_or("unrated")
                    .to_string(),
                rule_or_id: item
                    .get("cve_id")
                    .or_else(|| item.get("id"))
                    .or_else(|| item.get("rule_id"))
                    .and_then(Value::as_str)
                    .unwrap_or("CVE-UNSPECIFIED")
                    .to_string(),
                resource: item
                    .get("resource")
                    .or_else(|| item.get("package"))
                    .or_else(|| item.get("target"))
                    .and_then(Value::as_str)
                    .unwrap_or("-")
                    .to_string(),
                summary: item
                    .get("summary")
                    .or_else(|| item.get("title"))
                    .and_then(Value::as_str)
                    .unwrap_or("-")
                    .to_string(),
            });
        }
    }

    if let Some(arr) = problems
        .and_then(|p| p.get("exposure_risks").or_else(|| p.get("attack_paths")))
        .and_then(Value::as_array)
    {
        for item in arr {
            rows.push(RiskItemRow {
                tier_index: 2,
                severity: item
                    .get("severity")
                    .and_then(Value::as_str)
                    .unwrap_or("high")
                    .to_string(),
                rule_or_id: item
                    .get("rule_id")
                    .or_else(|| item.get("id"))
                    .and_then(Value::as_str)
                    .unwrap_or("EXPOSURE")
                    .to_string(),
                resource: item
                    .get("resource")
                    .or_else(|| item.get("target_resource_ref"))
                    .and_then(Value::as_str)
                    .unwrap_or("-")
                    .to_string(),
                summary: item
                    .get("summary")
                    .or_else(|| item.get("title"))
                    .and_then(Value::as_str)
                    .unwrap_or("-")
                    .to_string(),
            });
        }
    }

    if let Some(arr) = problems
        .and_then(|p| p.get("precheck_signals"))
        .and_then(Value::as_array)
    {
        for item in arr {
            rows.push(RiskItemRow {
                tier_index: 3,
                severity: item
                    .get("severity")
                    .and_then(Value::as_str)
                    .unwrap_or("medium")
                    .to_string(),
                rule_or_id: item
                    .get("rule_id")
                    .or_else(|| item.get("id"))
                    .and_then(Value::as_str)
                    .unwrap_or("PRECHECK")
                    .to_string(),
                resource: item
                    .get("resource")
                    .or_else(|| item.get("target"))
                    .and_then(Value::as_str)
                    .unwrap_or("-")
                    .to_string(),
                summary: item
                    .get("summary")
                    .or_else(|| item.get("title"))
                    .and_then(Value::as_str)
                    .unwrap_or("-")
                    .to_string(),
            });
        }
    }

    if let Some(arr) = problems
        .and_then(|p| p.get("code_security"))
        .and_then(Value::as_array)
    {
        for item in arr {
            let rule_or_id = item
                .get("cve_id")
                .or_else(|| item.get("rule_id"))
                .or_else(|| item.get("id"))
                .and_then(Value::as_str)
                .unwrap_or("CODE-SEC")
                .to_string();
            let severity = item
                .get("severity")
                .and_then(Value::as_str)
                .unwrap_or("medium")
                .to_string();
            let upper = rule_or_id.to_ascii_uppercase();
            let sev_l = severity.to_ascii_lowercase();
            let tier_index = if upper.starts_with("CVE-") || upper.contains("KEV") {
                1
            } else if sev_l == "critical" || sev_l == "high" {
                2
            } else {
                3
            };
            let resource = item
                .get("resource")
                .or_else(|| item.get("file_path"))
                .or_else(|| item.get("target"))
                .and_then(Value::as_str)
                .unwrap_or("-")
                .to_string();
            let summary = item
                .get("title")
                .or_else(|| item.get("summary"))
                .or_else(|| item.get("message"))
                .and_then(Value::as_str)
                .unwrap_or("-")
                .to_string();
            rows.push(RiskItemRow {
                tier_index,
                severity,
                rule_or_id,
                resource,
                summary,
            });
        }
    }

    if locale == WorkbookLocale::En {
        for row in &mut rows {
            row.summary = en_risk_summary(&row.summary, row.tier_index);
        }
    }

    rows.sort_by(|a, b| {
        a.tier_index
            .cmp(&b.tier_index)
            .then_with(|| severity_rank(&a.severity).cmp(&severity_rank(&b.severity)))
            .then_with(|| a.rule_or_id.cmp(&b.rule_or_id))
    });
    rows
}

fn extract_remediations(
    entra_snapshot: &Value,
    payload: &Value,
    categories: &[CategoryRow],
    sp_secrets: &[SpSecretRow],
    risks: &[RiskItemRow],
    locale: WorkbookLocale,
) -> Vec<RemediationRow> {
    let default_boundary = locale
        .pick(
            "Operator Approval Required / Read-Only Advisory",
            "담당자 승인 필요 / 읽기 전용 자문",
        )
        .to_string();

    let mut rows = Vec::new();
    for arr_opt in [
        entra_snapshot
            .get("remediation_checklist")
            .and_then(Value::as_array),
        payload
            .get("remediation_checklist")
            .and_then(Value::as_array),
    ]
    .into_iter()
    .flatten()
    {
        for item in arr_opt {
            if let Some(text) = item.as_str() {
                if !text.trim().is_empty() {
                    rows.push(RemediationRow {
                        priority: String::from("P1"),
                        category: locale.pick("Entra Security", "Entra 보안").to_string(),
                        title: text.trim().to_string(),
                        action_plan: text.trim().to_string(),
                        authority_boundary: default_boundary.clone(),
                    });
                }
            } else if item.is_object() {
                rows.push(RemediationRow {
                    priority: item
                        .get("priority")
                        .and_then(Value::as_str)
                        .unwrap_or("P1")
                        .to_string(),
                    category: item
                        .get("category")
                        .and_then(Value::as_str)
                        .unwrap_or("Security")
                        .to_string(),
                    title: item
                        .get("title")
                        .and_then(Value::as_str)
                        .unwrap_or("-")
                        .to_string(),
                    action_plan: item
                        .get("action_plan")
                        .or_else(|| item.get("action"))
                        .and_then(Value::as_str)
                        .unwrap_or("-")
                        .to_string(),
                    authority_boundary: item
                        .get("authority_boundary")
                        .and_then(Value::as_str)
                        .map(ToString::to_string)
                        .unwrap_or_else(|| default_boundary.clone()),
                });
            }
        }
    }

    if rows.is_empty() {
        if risks.iter().any(|r| r.tier_index == 1) {
            rows.push(RemediationRow {
                priority: String::from("P0"),
                category: locale
                    .pick("Confirmed Vulnerability (CVE/KEV)", "확인된 취약점 (CVE·KEV)")
                    .to_string(),
                title: locale
                    .pick(
                        "Patch confirmed CVE/KEV packages and re-verify image digests",
                        "확인된 CVE·KEV 패키지 패치 및 컨테이너 이미지 다이제스트 재검증",
                    )
                    .to_string(),
                action_plan: locale
                    .pick(
                        "Upgrade vulnerable dependencies in CI, verify SBOM digest, and roll out after operator approval.",
                        "CI에서 취약 패키지를 업그레이드하고 SBOM 다이제스트 검증 후 담당자 승인을 거쳐 배포합니다.",
                    )
                    .to_string(),
                authority_boundary: default_boundary.clone(),
            });
        }
        if !sp_secrets.is_empty() {
            rows.push(RemediationRow {
                priority: String::from("P0"),
                category: locale
                    .pick("SP Secret & Credentials", "SP 시크릿 · 자격증명")
                    .to_string(),
                title: locale
                    .pick(
                        "Audit service principal credential additions and invalid secret bursts (7000215)",
                        "서비스 주체 자격증명 추가 및 유효하지 않은 시크릿 오류(7000215) 집중 점검",
                    )
                    .to_string(),
                action_plan: locale
                    .pick(
                        "Verify change tickets for newly added keys, revoke unused secrets, and plan Workload Identity migration.",
                        "신규 등록 키의 변경 승인을 확인하고 미사용 시크릿을 폐기하며 관리 ID·연합 자격증명 전환을 계획합니다.",
                    )
                    .to_string(),
                authority_boundary: default_boundary.clone(),
            });
        }
        if !categories.is_empty() {
            rows.push(RemediationRow {
                priority: String::from("P1"),
                category: locale
                    .pick("Entra Sign-in & Audit", "Entra 로그인 · 감사")
                    .to_string(),
                title: locale
                    .pick(
                        "Review top Entra detection categories and enforce Conditional Access MFA",
                        "상위 Entra 탐지 카테고리 검토 및 조건부 액세스 MFA 정책 점검",
                    )
                    .to_string(),
                action_plan: locale
                    .pick(
                        "Correlate high-frequency pseudonymized actor IDs inside tenant boundary and tighten CA policies.",
                        "테넌트 내부 경계에서 상위 가명화 액터 이력을 교차 확인하고 조건부 액세스 예외를 축소합니다.",
                    )
                    .to_string(),
                authority_boundary: default_boundary.clone(),
            });
        }
        if rows.is_empty() {
            rows.push(RemediationRow {
                priority: String::from("P2"),
                category: locale
                    .pick("Telemetry Readiness", "관측 수집 준비")
                    .to_string(),
                title: locale
                    .pick(
                        "Verify Entra ID sign-in & audit diagnostic export pipeline",
                        "Entra ID 로그인 · 디렉터리 감사 로그 수집 파이프라인 연결 점검",
                    )
                    .to_string(),
                action_plan: locale
                    .pick(
                        "Enable diagnostic settings for SignInLogs and AuditLogs so live anomaly metrics are measured.",
                        "SignInLogs 및 AuditLogs 진단 설정을 활성화하여 실측 이상 신호가 수집되도록 구성합니다.",
                    )
                    .to_string(),
                authority_boundary: default_boundary,
            });
        }
    }

    rows
}


mod sheets_and_tests;
use sheets_and_tests::{
    build_charts, build_cve_and_exposure_sheet, build_daily_anomalies_sheet,
    build_detection_categories_sheet, build_executive_narrative, build_glossary_guide_sheet,
    build_highlights, build_kpi_cards, build_plane_metrics_sheet,
    build_remediation_checklist_sheet, build_sp_secret_tracking_sheet, build_top_actors_sheet,
    default_category_action, first_u64, infer_plane_from_category, infer_severity_from_category,
    severity_rank, str_at,
};
