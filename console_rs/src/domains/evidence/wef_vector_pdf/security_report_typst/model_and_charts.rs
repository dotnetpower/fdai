// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#[allow(unused_imports)]
use super::*;

pub(super) fn build_svg_security_categories(model: &SecurityPdfModel, is_en: bool) -> String {
    let w = 720_u32;
    let items: Vec<&PdfCategoryRow> = model.categories.iter().take(7).collect();
    if items.is_empty() {
        let msg = if model.entra_measured {
            if is_en {
                "No detection categories triggered in this window"
            } else {
                "조회 구간 내 탐지된 이상 카테고리가 없습니다"
            }
        } else if is_en {
            "Not measured: Entra sign-in & directory audit logs not collected"
        } else {
            "미수집: Entra 로그인 · 디렉터리 감사 로그가 수집되지 않았습니다"
        };
        return format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} 96" width="{w}" height="96">
  <rect x="0" y="0" width="{w}" height="96" fill="#FFFFFF" stroke="#E2E8F0" rx="4"/>
  <text x="360" y="52" text-anchor="middle" font-family="Pretendard, Noto Sans KR, Inter, sans-serif" font-size="13" fill="#64748B">{}</text>
</svg>"##,
            xml_esc(msg)
        );
    }

    let row_h = 30_u32;
    let pad_top = 18_u32;
    let pad_bot = 16_u32;
    let h = pad_top + (items.len() as u32) * row_h + pad_bot;
    let max_val = items.iter().map(|i| i.count).max().unwrap_or(1).max(1);
    let label_x = 240_u32;
    let bar_max_w = 390_u32;

    let mut svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" height="{h}">
  <rect x="0" y="0" width="{w}" height="{h}" fill="#FFFFFF" rx="4"/>
"##
    );

    for (idx, item) in items.iter().enumerate() {
        let y = pad_top + (idx as u32) * row_h;
        let bar_w = ((item.count as f64 / max_val as f64) * bar_max_w as f64)
            .round()
            .max(4.0) as u32;
        let fill = severity_hex(&item.severity);
        let label = concise_svg_category(&item.category, is_en);
        let _ = writeln!(
            svg,
            r##"  <text x="{}" y="{}" text-anchor="end" font-family="Pretendard, Noto Sans KR, Inter, sans-serif" font-size="11.5" fill="#1E293B">{}</text>
  <rect x="{}" y="{}" width="{}" height="16" fill="#F1F5F9" rx="2"/>
  <rect x="{}" y="{}" width="{}" height="16" fill="{}" rx="2"/>
  <text x="{}" y="{}" font-family="JetBrains Mono, monospace" font-size="11.5" font-weight="600" fill="#0F172A">{}</text>"##,
            label_x - 10,
            y + 13,
            xml_esc(&label),
            label_x,
            y + 1,
            bar_max_w,
            label_x,
            y + 1,
            bar_w,
            fill,
            label_x + bar_w + 8,
            y + 13,
            xml_esc(&fmt_u64(item.count)),
        );
    }

    svg.push_str("</svg>");
    svg
}

pub(super) fn build_svg_entra_daily_trend(model: &SecurityPdfModel, is_en: bool) -> String {
    let w = 720_u32;
    let h = 165_u32;
    if model.daily_trend.is_empty() {
        let msg = if is_en {
            "Not measured: daily Entra anomaly buckets not collected in this window"
        } else {
            "미수집: 일자별 Entra 로그인 · 감사 이상 추이 데이터가 수집되지 않았습니다"
        };
        return format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} 96" width="{w}" height="96">
  <rect x="0" y="0" width="{w}" height="96" fill="#FFFFFF" stroke="#E2E8F0" rx="4"/>
  <text x="360" y="52" text-anchor="middle" font-family="Pretendard, Noto Sans KR, Inter, sans-serif" font-size="13" fill="#64748B">{}</text>
</svg>"##,
            xml_esc(msg)
        );
    }

    let items: Vec<&PdfDailyRow> = model.daily_trend.iter().rev().take(14).rev().collect();
    let total_window_events: u64 = items.iter().map(|d| d.total_events).sum();
    let max_val = items
        .iter()
        .map(|d| d.high_risk_signals.max(d.audit_changes))
        .max()
        .unwrap_or(1)
        .max(1);

    let plot_x = 46_u32;
    let plot_y = 24_u32;
    let plot_w = 646_u32;
    let plot_h = 104_u32;
    let slot_w = (plot_w as f64) / (items.len() as f64);

    let mut svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" height="{h}">
  <rect x="0" y="0" width="{w}" height="{h}" fill="#FFFFFF" rx="4"/>
  <line x1="{plot_x}" y1="{}" x2="{}" y2="{}" stroke="#CBD5E1" stroke-width="1"/>
  <line x1="{plot_x}" y1="{plot_y}" x2="{}" y2="{plot_y}" stroke="#E2E8F0" stroke-dasharray="3,3" stroke-width="1"/>
  <text x="{}" y="15" font-family="Pretendard, Noto Sans KR, Inter, sans-serif" font-size="10.5" fill="#0F766E">■ {}</text>
  <text x="{}" y="15" font-family="Pretendard, Noto Sans KR, Inter, sans-serif" font-size="10.5" fill="#B91C1C">■ {}</text>
  <text x="{}" y="15" font-family="Pretendard, Noto Sans KR, Inter, sans-serif" font-size="10.5" fill="#6D28D9">■ {}</text>
  <text x="{}" y="15" text-anchor="end" font-family="JetBrains Mono, monospace" font-size="10" fill="#475569">{}</text>
"##,
        plot_y + plot_h,
        plot_x + plot_w,
        plot_y + plot_h,
        plot_x + plot_w,
        plot_x,
        xml_esc(if is_en {
            "Normal Day Signals"
        } else {
            "일반 일자 신호"
        }),
        plot_x + 148,
        xml_esc(if is_en {
            "Spike Day"
        } else {
            "급증 감지 일자"
        }),
        plot_x + 272,
        xml_esc(if is_en {
            "Audit Changes"
        } else {
            "디렉터리 감사 변경"
        }),
        plot_x + plot_w,
        xml_esc(&if is_en {
            format!("Total events: {}", fmt_u64(total_window_events))
        } else {
            format!("구간 전체 이벤트: {}건", fmt_u64(total_window_events))
        }),
    );

    for (idx, row) in items.iter().enumerate() {
        let base_x = plot_x as f64 + (idx as f64) * slot_w;
        let pair_w = (slot_w * 0.68).clamp(10.0, 36.0);
        let sig_w = (pair_w * 0.58).max(5.0);
        let aud_w = (pair_w * 0.36).max(4.0);
        let start_x = base_x + (slot_w - pair_w) / 2.0;

        let sig_h = ((row.high_risk_signals as f64 / max_val as f64) * (plot_h as f64 - 8.0))
            .round()
            .max(if row.high_risk_signals > 0 { 4.0 } else { 1.0 });
        let aud_h = ((row.audit_changes as f64 / max_val as f64) * (plot_h as f64 - 8.0))
            .round()
            .max(if row.audit_changes > 0 { 4.0 } else { 1.0 });

        let sig_y = (plot_y + plot_h) as f64 - sig_h;
        let aud_y = (plot_y + plot_h) as f64 - aud_h;
        let sig_fill = if row.spike { "#B91C1C" } else { "#0F766E" };
        let short_date = if row.date.len() >= 10 {
            &row.date[5..10]
        } else {
            row.date.as_str()
        };

        let _ = writeln!(
            svg,
            r##"  <rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" fill="{}" rx="2"/>
  <rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" fill="#6D28D9" rx="2"/>
  <text x="{:.1}" y="{:.1}" text-anchor="middle" font-family="JetBrains Mono, monospace" font-size="9.5" fill="#0F172A">{}</text>
  <text x="{:.1}" y="{}" text-anchor="middle" font-family="JetBrains Mono, monospace" font-size="9.5" fill="#475569">{}</text>"##,
            start_x,
            sig_y,
            sig_w,
            sig_h,
            sig_fill,
            start_x + sig_w + 2.0,
            aud_y,
            aud_w,
            aud_h,
            start_x + sig_w / 2.0,
            (sig_y - 3.0).max(plot_y as f64),
            row.high_risk_signals,
            base_x + slot_w / 2.0,
            plot_y + plot_h + 15,
            xml_esc(short_date),
        );
    }

    svg.push_str("</svg>");
    svg
}

pub(super) fn build_svg_risk_tiers(model: &SecurityPdfModel, is_en: bool) -> String {
    let w = 720_u32;
    let h = 116_u32;
    let t1 = model.confirmed_cve_count;
    let t2 = model.exposure_risk_count;
    let t3 = model.precheck_signal_count;
    let total = t1 + t2 + t3;

    let bar_x = 24_u32;
    let bar_y = 22_u32;
    let bar_w = 672_u32;
    let bar_h = 24_u32;

    let mut svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" height="{h}">
  <rect x="0" y="0" width="{w}" height="{h}" fill="#FFFFFF" rx="4"/>
  <rect x="{bar_x}" y="{bar_y}" width="{bar_w}" height="{bar_h}" fill="#F1F5F9" rx="4"/>
"##
    );

    if total > 0 {
        let mut cursor = bar_x as f64;
        for (count, color) in [(t1, "#B91C1C"), (t2, "#B45309"), (t3, "#6D28D9")] {
            if count > 0 {
                let seg_w = ((count as f64 / total as f64) * bar_w as f64).max(6.0);
                let _ = writeln!(
                    svg,
                    r##"  <rect x="{:.1}" y="{bar_y}" width="{:.1}" height="{bar_h}" fill="{color}"/>"##,
                    cursor, seg_w
                );
                cursor += seg_w;
            }
        }
    } else {
        let _ = writeln!(
            svg,
            r##"  <text x="360" y="38" text-anchor="middle" font-family="Pretendard, Noto Sans KR, Inter, sans-serif" font-size="11.5" fill="#64748B">{}</text>"##,
            xml_esc(if is_en {
                "Zero active risk items across all three tiers"
            } else {
                "3개 계층 모두 활성 위험 항목 0건"
            })
        );
    }

    let cards = [
        (
            24_u32,
            "#B91C1C",
            if is_en {
                "Tier 1 · Confirmed CVE/KEV"
            } else {
                "① 확인된 취약점 (CVE·KEV)"
            },
            t1,
        ),
        (
            252_u32,
            "#B45309",
            if is_en {
                "Tier 2 · Exposure & Path Risk"
            } else {
                "② 노출 · 연계 위험"
            },
            t2,
        ),
        (
            480_u32,
            "#6D28D9",
            if is_en {
                "Tier 3 · Pre-Check Signals"
            } else {
                "③ 사전 점검 신호"
            },
            t3,
        ),
    ];

    for (x, color, label, val) in cards {
        let _ = writeln!(
            svg,
            r##"  <rect x="{x}" y="60" width="216" height="44" fill="#F8FAFC" stroke="#E2E8F0" rx="3"/>
  <rect x="{x}" y="60" width="5" height="44" fill="{color}" rx="1"/>
  <text x="{}" y="77" font-family="Pretendard, Noto Sans KR, Inter, sans-serif" font-size="11" font-weight="600" fill="#334155">{}</text>
  <text x="{}" y="96" font-family="JetBrains Mono, monospace" font-size="15" font-weight="700" fill="#0F172A">{}</text>"##,
            x + 14,
            xml_esc(label),
            x + 14,
            xml_esc(&fmt_u64(val)),
        );
    }

    svg.push_str("</svg>");
    svg
}

pub(super) fn build_cover_verdict(model: &SecurityPdfModel, is_en: bool) -> String {
    if !model.entra_measured {
        if is_en {
            format!(
                "Entra sign-in and directory audit logs were not collected in window '{}' (marked Not measured). Posture analysis identified {} confirmed CVE/KEV item(s), {} exposure & attack-path risk(s), and {} pre-check signal(s).",
                model.window,
                fmt_u64(model.confirmed_cve_count),
                fmt_u64(model.exposure_risk_count),
                fmt_u64(model.precheck_signal_count),
            )
        } else {
            format!(
                "조회 구간 '{}'에서 Entra 로그인 · 디렉터리 감사 로그는 미수집 상태입니다(0으로 대체하지 않고 미수집 표기). 보안 태세 점검 결과 확인된 취약점(CVE·KEV) {}건, 노출 · 연계 위험 {}건, 사전 점검 신호 {}건이 집계되었습니다.",
                model.window,
                fmt_u64(model.confirmed_cve_count),
                fmt_u64(model.exposure_risk_count),
                fmt_u64(model.precheck_signal_count),
            )
        }
    } else {
        let signins = model.signins_evaluated.unwrap_or(0);
        let audits = model.audit_events_evaluated.unwrap_or(0);
        let crit = model.critical_signals.unwrap_or(0);
        let high = model.high_signals.unwrap_or(0);
        if is_en {
            format!(
                "Evaluated {} Entra sign-ins and {} directory audit events under Zero-PII pseudonymization ({} critical, {} high signals). Risk inventory records {} confirmed CVE/KEV item(s), {} exposure & attack-path risk(s), and {} pre-check signal(s).",
                fmt_u64(signins),
                fmt_u64(audits),
                fmt_u64(crit),
                fmt_u64(high),
                fmt_u64(model.confirmed_cve_count),
                fmt_u64(model.exposure_risk_count),
                fmt_u64(model.precheck_signal_count),
            )
        } else {
            format!(
                "Zero-PII 가명화 경계로 Entra 로그인 {}건과 디렉터리 감사 {}건을 분석하여 긴급 {}건 · 높음 {}건의 이상 신호를 식별했습니다. 보안 위험은 확인된 취약점(CVE·KEV) {}건, 노출 · 연계 위험 {}건, 사전 점검 신호 {}건으로 분리 집계되었습니다.",
                fmt_u64(signins),
                fmt_u64(audits),
                fmt_u64(crit),
                fmt_u64(high),
                fmt_u64(model.confirmed_cve_count),
                fmt_u64(model.exposure_risk_count),
                fmt_u64(model.precheck_signal_count),
            )
        }
    }
}

/// A lower value is more urgent.
fn severity_order(severity: &str) -> u8 {
    match severity.trim().to_ascii_lowercase().as_str() {
        "critical" => 0,
        "high" | "error" => 1,
        "medium" | "moderate" | "warning" => 2,
        "low" => 3,
        _ => 4,
    }
}

pub(super) fn extract_pdf_model(
    data: &Value,
    entra_snapshot: &Value,
    is_en: bool,
    available_assets: &std::collections::HashSet<String>,
) -> SecurityPdfModel {
    let window = str_at(data, &["window"])
        .or_else(|| str_at(entra_snapshot, &["window"]))
        .unwrap_or("7d")
        .to_string();
    let scope = str_at(data, &["scope"])
        .or_else(|| str_at(entra_snapshot, &["scope"]))
        .unwrap_or("all")
        .to_string();
    let generated_at = str_at(data, &["generated_at"])
        .or_else(|| str_at(data, &["generated_at_utc"]))
        .or_else(|| str_at(entra_snapshot, &["generated_at_utc"]))
        .or_else(|| str_at(entra_snapshot, &["generated_at"]))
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
            &["in_window_rows"],
        ],
    );
    let audit_events_evaluated = first_u64(
        entra_snapshot,
        &[
            &["audit_events_evaluated"],
            &["summary", "audit_events_evaluated"],
            &["entra_metrics", "audit_events_evaluated"],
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
    let privileged_role_changes = first_u64(
        entra_snapshot,
        &[
            &["privileged_role_changes"],
            &["entra_metrics", "privileged_role_changes"],
        ],
    );
    let app_credential_changes = first_u64(
        entra_snapshot,
        &[
            &["app_credential_changes"],
            &["entra_metrics", "app_credential_changes"],
        ],
    );
    let ca_policy_changes = first_u64(
        entra_snapshot,
        &[
            &["ca_policy_changes"],
            &["entra_metrics", "ca_policy_changes"],
        ],
    );

    let mut categories = Vec::new();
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
                .unwrap_or_else(|| infer_plane(&category));
            let severity = item
                .get("severity")
                .and_then(Value::as_str)
                .map(ToString::to_string)
                .unwrap_or_else(|| infer_severity(&category));
            let count = item
                .get("count")
                .or_else(|| item.get("event_count"))
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let action = item
                .get("recommended_action")
                .and_then(Value::as_str)
                .map(ToString::to_string)
                .unwrap_or_else(|| default_action(&category, is_en));
            categories.push(PdfCategoryRow {
                category,
                plane,
                severity,
                count,
                action,
            });
        }
    } else if let Some(map) = entra_snapshot
        .get("category_counts")
        .and_then(Value::as_object)
    {
        for (cat, v) in map {
            categories.push(PdfCategoryRow {
                category: cat.clone(),
                plane: infer_plane(cat),
                severity: infer_severity(cat),
                count: v.as_u64().unwrap_or(0),
                action: default_action(cat, is_en),
            });
        }
    }
    categories.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then_with(|| a.category.cmp(&b.category))
    });

    let mut daily_trend = Vec::new();
    if let Some(arr) = entra_snapshot
        .get("daily_summary")
        .or_else(|| entra_snapshot.get("daily_anomalies"))
        .and_then(Value::as_array)
    {
        for item in arr {
            daily_trend.push(PdfDailyRow {
                date: item
                    .get("date")
                    .and_then(Value::as_str)
                    .unwrap_or("-")
                    .to_string(),
                total_events: item
                    .get("total_events")
                    .or_else(|| item.get("total_rows"))
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
                high_risk_signals: item
                    .get("high_risk_signals")
                    .or_else(|| item.get("anomaly_candidate_rows"))
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
                audit_changes: item
                    .get("audit_changes")
                    .or_else(|| item.pointer("/planes/entra_audit"))
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
                spike: item
                    .get("spike")
                    .or_else(|| item.get("is_spike"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            });
        }
    } else if let Some(map) = entra_snapshot
        .get("daily_summary")
        .and_then(Value::as_object)
    {
        for (date, item) in map {
            daily_trend.push(PdfDailyRow {
                date: date.clone(),
                total_events: item
                    .get("total_events")
                    .or_else(|| item.get("total_rows"))
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
                high_risk_signals: item
                    .get("high_risk_signals")
                    .or_else(|| item.get("anomaly_candidate_rows"))
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
                audit_changes: item
                    .get("audit_changes")
                    .or_else(|| item.pointer("/planes/entra_audit"))
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
                spike: item
                    .get("spike")
                    .or_else(|| item.get("is_spike"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            });
        }
    }
    daily_trend.sort_by(|a, b| a.date.cmp(&b.date));

    let mut actors = Vec::new();
    if let Some(arr) = entra_snapshot
        .get("top_pseudonymized_actors")
        .or_else(|| entra_snapshot.get("top_actors"))
        .and_then(Value::as_array)
    {
        for item in arr {
            let planes = item
                .get("planes")
                .and_then(Value::as_array)
                .map(|p| {
                    p.iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .or_else(|| {
                    item.get("planes")
                        .and_then(Value::as_str)
                        .map(ToString::to_string)
                })
                .unwrap_or_else(|| String::from("entra_signin"));
            actors.push(PdfActorRow {
                actor_hmac: item
                    .get("actor_hmac")
                    .or_else(|| item.get("actor"))
                    .and_then(Value::as_str)
                    .unwrap_or("actor_unlabeled")
                    .to_string(),
                hit_count: item
                    .get("hit_count")
                    .or_else(|| item.get("count"))
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
                planes,
                primary_category: item
                    .get("primary_category")
                    .or_else(|| item.get("category"))
                    .and_then(Value::as_str)
                    .unwrap_or("signin_anomaly")
                    .to_string(),
            });
        }
    }

    let mut sp_secrets = Vec::new();
    if let Some(arr) = entra_snapshot
        .get("sp_secret_tracking")
        .and_then(Value::as_array)
    {
        for item in arr {
            let inv = item
                .get("invalid_secret_7000215_count")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let exp = item
                .get("expired_secret_7000222_count")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let error_code = item
                .get("error_code")
                .and_then(Value::as_str)
                .map(ToString::to_string)
                .unwrap_or_else(|| {
                    if inv > 0 {
                        String::from("7000215")
                    } else if exp > 0 {
                        String::from("7000222")
                    } else {
                        String::from("-")
                    }
                });
            sp_secrets.push(PdfSpSecretRow {
                app_pseudonym: item
                    .get("app_pseudonym")
                    .or_else(|| item.get("sp_id"))
                    .or_else(|| item.get("sp_name"))
                    .and_then(Value::as_str)
                    .unwrap_or("sp_unlabeled")
                    .to_string(),
                event_type: item
                    .get("event_type")
                    .or_else(|| item.get("credential_kind"))
                    .and_then(Value::as_str)
                    .unwrap_or("client_secret")
                    .to_string(),
                error_code,
                count: item
                    .get("count")
                    .and_then(Value::as_u64)
                    .unwrap_or((inv + exp).max(1)),
                severity: item
                    .get("severity")
                    .or_else(|| item.get("risk_tier"))
                    .and_then(Value::as_str)
                    .unwrap_or("medium")
                    .to_string(),
                last_seen: item
                    .get("last_seen")
                    .or_else(|| item.get("added_at_utc"))
                    .and_then(Value::as_str)
                    .unwrap_or("-")
                    .to_string(),
            });
        }
    }

    let mut risks = Vec::new();
    let problems = data.get("problem_resources");
    if let Some(arr) = problems
        .and_then(|p| {
            p.get("confirmed_vulnerabilities")
                .or_else(|| p.get("vulnerabilities"))
                .or_else(|| p.get("cves"))
        })
        .and_then(Value::as_array)
    {
        for item in arr {
            risks.push(PdfRiskRow {
                tier_index: 1,
                severity: item
                    .get("severity")
                    .and_then(Value::as_str)
                    .unwrap_or("unrated")
                    .to_string(),
                rule_id: item
                    .get("cve_id")
                    .or_else(|| item.get("id"))
                    .and_then(Value::as_str)
                    .unwrap_or("CVE")
                    .to_string(),
                resource: item
                    .get("resource")
                    .or_else(|| item.get("package"))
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
            risks.push(PdfRiskRow {
                tier_index: 2,
                severity: item
                    .get("severity")
                    .and_then(Value::as_str)
                    .unwrap_or("high")
                    .to_string(),
                rule_id: item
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
            risks.push(PdfRiskRow {
                tier_index: 3,
                severity: item
                    .get("severity")
                    .and_then(Value::as_str)
                    .unwrap_or("medium")
                    .to_string(),
                rule_id: item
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
            let rule_id = item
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
            let upper = rule_id.to_ascii_uppercase();
            let sev_l = severity.to_ascii_lowercase();
            let tier_index = if upper.starts_with("CVE-") || upper.contains("KEV") {
                1
            } else if sev_l == "critical" || sev_l == "high" {
                2
            } else {
                3
            };
            risks.push(PdfRiskRow {
                tier_index,
                severity,
                rule_id,
                resource: item
                    .get("resource")
                    .or_else(|| item.get("file_path"))
                    .and_then(Value::as_str)
                    .unwrap_or("-")
                    .to_string(),
                summary: item
                    .get("title")
                    .or_else(|| item.get("summary"))
                    .and_then(Value::as_str)
                    .unwrap_or("-")
                    .to_string(),
            });
        }
    }

    // The table shows the first rows only, so the most urgent of every source come first.
    risks.sort_by_key(|row| (row.tier_index, severity_order(&row.severity)));
    if is_en {
        for row in &mut risks {
            row.summary = en_risk_summary(&row.summary, row.tier_index);
        }
    }

    let mut recent_events = Vec::new();
    if let Some(arr) = entra_snapshot
        .get("recent_events")
        .or_else(|| entra_snapshot.get("anomaly_events"))
        .or_else(|| entra_snapshot.get("timeline_rows"))
        .and_then(Value::as_array)
    {
        for item in arr.iter().take(30) {
            recent_events.push(PdfEventRow {
                timestamp_utc: item
                    .get("timestamp_utc")
                    .or_else(|| item.get("timestamp"))
                    .and_then(Value::as_str)
                    .unwrap_or("-")
                    .to_string(),
                plane: item
                    .get("plane")
                    .and_then(Value::as_str)
                    .unwrap_or("entra_signin")
                    .to_string(),
                severity: item
                    .get("severity")
                    .and_then(Value::as_str)
                    .unwrap_or("medium")
                    .to_string(),
                category: item
                    .get("category")
                    .and_then(Value::as_str)
                    .unwrap_or("signin_anomaly")
                    .to_string(),
                actor_hmac: item
                    .get("actor_hmac")
                    .or_else(|| item.get("actor"))
                    .and_then(Value::as_str)
                    .unwrap_or("actor_unlabeled")
                    .to_string(),
                detail: item
                    .get("detail")
                    .or_else(|| item.get("summary"))
                    .and_then(Value::as_str)
                    .unwrap_or("-")
                    .to_string(),
            });
        }
    }

    let entra_measured = entra_state != "not-measured"
        && (signins_evaluated.is_some()
            || audit_events_evaluated.is_some()
            || !categories.is_empty()
            || !daily_trend.is_empty()
            || entra_state == "measured");

    let confirmed_cve_count = first_u64(
        data,
        &[
            &["summary", "confirmed_cve_count"],
            &["security_summary", "confirmed_cve_count"],
        ],
    )
    .unwrap_or_else(|| risks.iter().filter(|r| r.tier_index == 1).count() as u64);
    let exposure_risk_count = first_u64(
        data,
        &[
            &["summary", "exposure_risk_count"],
            &["security_summary", "exposure_risk_count"],
        ],
    )
    .unwrap_or_else(|| risks.iter().filter(|r| r.tier_index == 2).count() as u64);
    let precheck_signal_count = first_u64(
        data,
        &[
            &["summary", "precheck_signal_count"],
            &["security_summary", "precheck_signal_count"],
        ],
    )
    .unwrap_or_else(|| risks.iter().filter(|r| r.tier_index == 3).count() as u64);

    let mut remediations = Vec::new();
    for arr_opt in [
        entra_snapshot
            .get("remediation_checklist")
            .and_then(Value::as_array),
        data.get("remediation_checklist").and_then(Value::as_array),
    ]
    .into_iter()
    .flatten()
    {
        for item in arr_opt {
            if let Some(s) = item.as_str() {
                if !s.trim().is_empty() {
                    remediations.push(PdfRemediationRow {
                        priority: String::from("P1"),
                        category: if is_en {
                            String::from("Entra Security")
                        } else {
                            String::from("Entra 보안")
                        },
                        title: s.trim().to_string(),
                        action_plan: s.trim().to_string(),
                    });
                }
            } else if item.is_object() {
                let title_str = if is_en {
                    item.get("title_en")
                        .or_else(|| item.get("title"))
                        .or_else(|| item.get("title_ko"))
                } else {
                    item.get("title_ko")
                        .or_else(|| item.get("title"))
                        .or_else(|| item.get("title_en"))
                }
                .and_then(Value::as_str)
                .unwrap_or("-")
                .to_string();
                let action_str = if is_en {
                    item.get("action_en")
                        .or_else(|| item.get("action_plan"))
                        .or_else(|| item.get("action"))
                        .or_else(|| item.get("action_ko"))
                } else {
                    item.get("action_ko")
                        .or_else(|| item.get("action_plan"))
                        .or_else(|| item.get("action"))
                        .or_else(|| item.get("action_en"))
                }
                .and_then(Value::as_str)
                .unwrap_or("-")
                .to_string();
                remediations.push(PdfRemediationRow {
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
                    title: title_str,
                    action_plan: action_str,
                });
            }
        }
    }
    if remediations.is_empty() {
        if confirmed_cve_count > 0 {
            remediations.push(PdfRemediationRow {
                priority: String::from("P0"),
                category: if is_en { String::from("Confirmed CVE/KEV") } else { String::from("확인된 취약점 (CVE·KEV)") },
                title: if is_en {
                    String::from("Patch confirmed CVE/KEV dependencies and verify image digests")
                } else {
                    String::from("확인된 CVE·KEV 패키지 패치 및 이미지 다이제스트 재검증")
                },
                action_plan: if is_en {
                    String::from("Upgrade affected packages in CI, confirm SBOM verification, and deploy after operator approval.")
                } else {
                    String::from("CI에서 영향 패키지를 업그레이드하고 SBOM 검증을 마친 뒤 담당자 승인을 받아 배포합니다.")
                },
            });
        }
        if !sp_secrets.is_empty() {
            remediations.push(PdfRemediationRow {
                priority: String::from("P0"),
                category: if is_en { String::from("SP Credentials") } else { String::from("SP 자격증명") },
                title: if is_en {
                    String::from("Rotate invalid Service Principal secrets (7000215) and audit additions")
                } else {
                    String::from("유효하지 않은 서비스 주체 시크릿(7000215) 교체 및 등록 감사")
                },
                action_plan: if is_en {
                    String::from("Confirm key owner tickets, revoke unused secrets, and migrate to Managed Identity or OIDC FIC.")
                } else {
                    String::from("키 등록 승인 이력을 확인하고 미사용 시크릿을 폐기하며 관리 ID 또는 OIDC 연합 자격증명으로 전환합니다.")
                },
            });
        }
        remediations.push(PdfRemediationRow {
            priority: String::from("P1"),
            category: if is_en { String::from("Entra & Posture") } else { String::from("Entra · 보안 태세") },
            title: if is_en {
                String::from("Review Conditional Access MFA coverage and telemetry collection")
            } else {
                String::from("조건부 액세스 MFA 적용 범위 및 로그 수집 상태 정기 점검")
            },
            action_plan: if is_en {
                String::from("Ensure SignInLogs and AuditLogs export cleanly and review high-risk pseudonymized actor trends.")
            } else {
                String::from("SignInLogs 및 AuditLogs 진단 내보내기 상태를 점검하고 상위 가명화 액터 추세를 검토합니다.")
            },
        });
    }

    let mut unobserved_sources = Vec::new();
    for arr_opt in [
        entra_snapshot
            .get("unobserved_sources")
            .and_then(Value::as_array),
        data.get("unobserved_sources").and_then(Value::as_array),
    ]
    .into_iter()
    .flatten()
    {
        for v in arr_opt {
            if let Some(s) = v.as_str() {
                if !s.trim().is_empty() {
                    unobserved_sources.push(s.trim().to_string());
                }
            }
        }
    }
    if !entra_measured && unobserved_sources.is_empty() {
        unobserved_sources.push(if is_en {
            String::from("Entra ID SignInLogs & AuditLogs (not collected in this window)")
        } else {
            String::from("Entra ID 로그인 · 디렉터리 감사 로그 (본 조회 구간 미수집)")
        });
    }

    let mut data_sources = Vec::new();
    if let Some(arr) = entra_snapshot.get("data_sources").and_then(Value::as_array) {
        for v in arr {
            if let Some(s) = v.as_str() {
                if !s.trim().is_empty() {
                    data_sources.push(s.trim().to_string());
                }
            }
        }
    }

    let zero_pii_enforced = entra_snapshot
        .get("zero_pii_enforced")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let integrity_status = str_at(data, &["integrity", "status"])
        .unwrap_or("not-measured")
        .to_string();

    let mut site_captures = Vec::new();
    if let Some(arr) = data
        .get("site_login_captures")
        .and_then(|s| s.get("items"))
        .and_then(Value::as_array)
    {
        for item in arr.iter().take(8) {
            let site_id = item
                .get("site_id")
                .and_then(Value::as_str)
                .unwrap_or("site")
                .to_string();
            let candidate_asset = format!("captures/{site_id}.png");
            let screenshot_asset_path = if available_assets.contains(&candidate_asset) {
                Some(candidate_asset)
            } else {
                None
            };
            let sec_passed = item
                .get("security_headers")
                .and_then(|h| h.get("passed_count"))
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let sec_total = item
                .get("security_headers")
                .and_then(|h| h.get("total_count"))
                .and_then(Value::as_u64)
                .unwrap_or(5);
            let findings: Vec<String> = item
                .get("findings")
                .and_then(Value::as_array)
                .map(|fs| {
                    fs.iter()
                        .filter_map(|f| {
                            let sev = f
                                .get("severity")
                                .and_then(Value::as_str)
                                .unwrap_or("info")
                                .to_ascii_uppercase();
                            let msg = if is_en {
                                f.get("message_en")
                                    .or_else(|| f.get("message_ko"))
                                    .and_then(Value::as_str)
                            } else {
                                f.get("message_ko")
                                    .or_else(|| f.get("message_en"))
                                    .and_then(Value::as_str)
                            }?;
                            Some(format!("[{sev}] {msg}"))
                        })
                        .collect()
                })
                .unwrap_or_default();
            site_captures.push(PdfSiteLoginCapture {
                display_name: if is_en {
                    item.get("display_name_en")
                        .or_else(|| item.get("display_name_ko"))
                        .and_then(Value::as_str)
                        .unwrap_or("Site")
                } else {
                    item.get("display_name_ko")
                        .or_else(|| item.get("display_name_en"))
                        .and_then(Value::as_str)
                        .unwrap_or("사이트")
                }
                .to_string(),
                display_host: item
                    .get("display_host")
                    .or_else(|| item.get("target_url"))
                    .and_then(Value::as_str)
                    .unwrap_or("-")
                    .to_string(),
                resource_type: item
                    .get("resource_type")
                    .and_then(Value::as_str)
                    .unwrap_or("web")
                    .to_string(),
                status: item
                    .get("status")
                    .and_then(Value::as_str)
                    .unwrap_or("issue")
                    .to_string(),
                status_label: if is_en {
                    item.get("status_label_en")
                        .or_else(|| item.get("status"))
                        .and_then(Value::as_str)
                        .unwrap_or("Issue")
                } else {
                    item.get("status_label_ko")
                        .or_else(|| item.get("status"))
                        .and_then(Value::as_str)
                        .unwrap_or("문제 감지")
                }
                .to_string(),
                health_score: item
                    .get("health_score")
                    .and_then(Value::as_u64)
                    .unwrap_or(0)
                    .min(100) as u8,
                http_status: item
                    .get("http_status")
                    .and_then(Value::as_u64)
                    .unwrap_or(0) as u16,
                latency_ms: item.get("latency_ms").and_then(Value::as_u64).unwrap_or(0),
                headers_summary: format!("{sec_passed}/{sec_total}"),
                verdict: if is_en {
                    item.get("verdict_en")
                        .or_else(|| item.get("verdict_ko"))
                        .and_then(Value::as_str)
                        .unwrap_or("-")
                } else {
                    item.get("verdict_ko")
                        .or_else(|| item.get("verdict_en"))
                        .and_then(Value::as_str)
                        .unwrap_or("-")
                }
                .to_string(),
                findings,
                screenshot_asset_path,
                screenshot_sha256: item
                    .get("screenshot_sha256")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                captured_at_utc: item
                    .get("captured_at_utc")
                    .and_then(Value::as_str)
                    .unwrap_or("-")
                    .to_string(),
            });
        }
    }

    SecurityPdfModel {
        window,
        scope,
        generated_at,
        entra_measured,
        signins_evaluated,
        audit_events_evaluated,
        critical_signals,
        high_signals,
        privileged_role_changes,
        app_credential_changes,
        ca_policy_changes,
        confirmed_cve_count,
        exposure_risk_count,
        precheck_signal_count,
        code_left_out: crate::repos::evidence::left_out_note(data, is_en, false),
        risks_read: data.pointer("/security_summary/risks_read") != Some(&Value::Bool(false)),
        zero_pii_enforced,
        integrity_status,
        unobserved_sources,
        data_sources,
        categories,
        daily_trend,
        actors,
        sp_secrets,
        risks,
        remediations,
        recent_events,
        site_captures,
    }
}

pub(super) fn tier_label_pdf(tier_index: u8, is_en: bool) -> &'static str {
    match (tier_index, is_en) {
        (1, true) => "Tier 1: Confirmed CVE/KEV",
        (1, false) => "① 확인된 취약점 (CVE·KEV)",
        (2, true) => "Tier 2: Exposure & Path Risk",
        (2, false) => "② 노출 · 연계 위험",
        (_, true) => "Tier 3: Pre-Check Signal",
        (_, false) => "③ 사전 점검 신호",
    }
}

pub(super) fn localize_severity(raw: &str, is_en: bool) -> &'static str {
    match (raw.trim().to_ascii_lowercase().as_str(), is_en) {
        ("critical", true) => "Critical",
        ("critical", false) => "긴급",
        ("high", true) => "High",
        ("high", false) => "높음",
        ("medium", true) => "Medium",
        ("medium", false) => "보통",
        ("low", true) => "Low",
        ("low", false) => "낮음",
        ("unrated", true) => "Unrated",
        ("unrated", false) => "미분류",
        (_, true) => "Info",
        (_, false) => "참고",
    }
}

pub(super) fn severity_hex(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "critical" => "#B91C1C",
        "high" => "#B45309",
        "medium" => "#6D28D9",
        "low" => "#0F766E",
        _ => "#475569",
    }
}

pub(super) fn localize_plane(raw: &str, is_en: bool) -> String {
    match (raw.trim().to_ascii_lowercase().as_str(), is_en) {
        ("entra_signin" | "signin", true) => String::from("Entra Sign-in"),
        ("entra_signin" | "signin", false) => String::from("Entra 로그인"),
        ("entra_audit" | "audit", true) => String::from("Entra Audit"),
        ("entra_audit" | "audit", false) => String::from("Entra 감사"),
        ("code_security" | "code", true) => String::from("Code Security"),
        ("code_security" | "code", false) => String::from("코드 보안"),
        ("exposure" | "posture", true) => String::from("Exposure"),
        ("exposure" | "posture", false) => String::from("노출 · 태세"),
        _ => raw.to_string(),
    }
}

pub(super) fn localize_category(raw: &str, is_en: bool) -> String {
    match (raw.trim().to_ascii_lowercase().as_str(), is_en) {
        ("password_spray", true) => String::from("Password Spray Burst (50126)"),
        ("password_spray", false) => String::from("패스워드 스프레이 의심 (50126)"),
        ("smart_lockout" | "lockout_50053", true) => String::from("Smart Lockout Spike (50053)"),
        ("smart_lockout" | "lockout_50053", false) => String::from("스마트 잠금 집중 발생 (50053)"),
        ("mfa_fatigue" | "mfa_50076", true) => String::from("MFA Fatigue / Interruption (50076)"),
        ("mfa_fatigue" | "mfa_50076", false) => String::from("MFA 반복 요청 / 피로 의심 (50076)"),
        ("sp_invalid_secret" | "invalid_secret_7000215", true) => {
            String::from("SP Invalid Client Secret (7000215)")
        }
        ("sp_invalid_secret" | "invalid_secret_7000215", false) => {
            String::from("SP 유효하지 않은 시크릿 (7000215)")
        }
        ("privileged_role_change", true) => String::from("Privileged Directory Role Change"),
        ("privileged_role_change", false) => String::from("고권한 디렉터리 역할 변경"),
        ("app_credential_addition", true) => String::from("App Credential / Secret Addition"),
        ("app_credential_addition", false) => String::from("앱 자격증명 / 시크릿 추가"),
        ("ca_policy_change", true) => String::from("Conditional Access Policy Change"),
        ("ca_policy_change", false) => String::from("조건부 액세스(CA) 정책 변경"),
        (other, _) => match crate::repos::operations::entra_log_monitor::history_category_name(other) {
            Some((ko, en, _)) => String::from(if is_en { en } else { ko }),
            None => raw.to_string(),
        },
    }
}

pub(super) fn concise_svg_category(raw: &str, is_en: bool) -> String {
    localize_category(raw, is_en)
}

pub(super) fn infer_plane(cat: &str) -> String {
    let l = cat.to_ascii_lowercase();
    if l.contains("role")
        || l.contains("policy")
        || l.contains("credential_add")
        || l.contains("audit")
    {
        String::from("entra_audit")
    } else if l.contains("cve") || l.contains("code") {
        String::from("code_security")
    } else if l.contains("exposure") {
        String::from("exposure")
    } else {
        String::from("entra_signin")
    }
}

pub(super) fn infer_severity(cat: &str) -> String {
    let l = cat.to_ascii_lowercase();
    if let Some((_, _, severity)) = crate::repos::operations::entra_log_monitor::history_category_name(&l) {
        return String::from(severity);
    }
    if l.contains("privileged") || l.contains("critical") || l.contains("ca_policy") {
        String::from("critical")
    } else if l.contains("spray")
        || l.contains("7000215")
        || l.contains("mfa")
        || l.contains("credential")
    {
        String::from("high")
    } else if l.contains("lockout") || l.contains("50053") {
        String::from("medium")
    } else {
        String::from("low")
    }
}

pub(super) fn default_action(cat: &str, is_en: bool) -> String {
    let l = cat.to_ascii_lowercase();
    if l.contains("spray") || l.contains("50126") {
        if is_en {
            String::from("Verify Smart Lockout thresholds and enforce phishing-resistant MFA")
        } else {
            String::from("스마트 잠금 임계치 확인 및 피싱 방지 MFA 적용 점검")
        }
    } else if l.contains("7000215") || l.contains("secret") {
        if is_en {
            String::from("Rotate affected secret and migrate to Managed Identity or OIDC FIC")
        } else {
            String::from("대상 클라이언트 시크릿 교체 및 관리 ID · OIDC 연합 자격증명 전환 검토")
        }
    } else if l.contains("role") || l.contains("policy") {
        if is_en {
            String::from("Confirm change approval ticket and PIM time-bound elevation")
        } else {
            String::from("변경 승인 티켓 및 PIM 한시적 권한 상승 준수 여부 확인")
        }
    } else if is_en {
        String::from("Correlate pseudonymized actor history inside tenant boundary")
    } else {
        String::from("테넌트 내부 경계에서 가명화 액터 이력을 교차 확인하세요")
    }
}

pub(super) fn fmt_u64(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    let len = digits.len();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (len - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

pub(super) fn opt_num_label(v: Option<u64>, is_en: bool) -> String {
    match v {
        Some(n) => fmt_u64(n),
        None => {
            if is_en {
                String::from("N/M")
            } else {
                String::from("미수집")
            }
        }
    }
}

pub(super) fn fmt_iso_clean(raw: &str) -> String {
    let s = raw.trim();
    if s.len() >= 16 && s.as_bytes().get(10) == Some(&b'T') {
        return format!("{} {} UTC", &s[..10], &s[11..16]);
    }
    if s.is_empty() {
        String::from("-")
    } else {
        s.to_string()
    }
}

pub(super) fn str_at<'a>(val: &'a Value, path: &[&str]) -> Option<&'a str> {
    let mut cur = val;
    for key in path {
        cur = cur.get(*key)?;
    }
    cur.as_str()
}

pub(super) fn first_u64(val: &Value, paths: &[&[&str]]) -> Option<u64> {
    for path in paths {
        let mut matched = Some(val);
        for key in *path {
            matched = matched.and_then(|node| node.get(*key));
        }
        if let Some(n) = matched.and_then(Value::as_u64) {
            return Some(n);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pdf_engine::{compile_typst_to_pdf, VirtualAsset};
    use serde_json::json;

    fn fixture_data() -> Value {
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
                        "summary": "Base image TLS parser vulnerability requiring container rebuild"
                    }
                ],
                "exposure_risks": [
                    {
                        "rule_id": "EXP-NSG-001",
                        "severity": "high",
                        "resource": "nsg-edge-prod",
                        "summary": "Management port reachable outside bastion subnet"
                    }
                ],
                "precheck_signals": [
                    {
                        "rule_id": "PRE-KV-009",
                        "severity": "medium",
                        "resource": "kv-ops-prod",
                        "summary": "Scheduled secret rotation due within 14 days"
                    }
                ]
            }
        })
    }

    fn fixture_entra() -> Value {
        json!({
            "measurement_state": "measured",
            "signins_evaluated": 14820,
            "audit_events_evaluated": 642,
            "critical_signals": 3,
            "high_signals": 11,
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
                { "actor_hmac": "actor_9f4b2c10e8", "hit_count": 29, "planes": ["entra_signin"], "primary_category": "password_spray" }
            ],
            "sp_secret_tracking": [
                {
                    "app_pseudonym": "sp_7c2e91af04",
                    "event_type": "client_secret",
                    "error_code": "7000215",
                    "count": 18,
                    "severity": "high",
                    "last_seen": "2026-12-12T19:45:00Z"
                }
            ],
            "recent_events": [
                {
                    "timestamp_utc": "2026-12-12T19:45:00Z",
                    "plane": "entra_signin",
                    "severity": "high",
                    "category": "sp_invalid_secret",
                    "actor_hmac": "sp_7c2e91af04",
                    "detail": "Repeated 7000215 invalid client secret authentication failure"
                }
            ]
        })
    }

    #[test]
    fn compiles_executive_and_detailed_pdfs_in_ko_and_en_without_ellipsis(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let data = fixture_data();
        let entra = fixture_entra();
        let sha = "sha256:abcdef0123456789abcdef0123456789";

        let banned_terms = [
            "\u{2026}",
            "...",
            "\u{2014}",
            "철통방어",
            "관측 사각지대",
            "보안 사각지대",
            "미지 취약점",
            "0-Day 렌즈",
            "감사 원장",
            "조회 전용 투영",
            "HIL",
        ];

        for variant in [PdfVariant::Executive, PdfVariant::Detailed] {
            for lang in [PdfLang::Ko, PdfLang::En] {
                let doc = compose_security_report_typst(&data, &entra, variant, lang, false, sha);
                assert_eq!(doc.virtual_svgs.len(), 3);
                assert!(
                    !doc.typst_source.contains("columns: (15%, 85%)"),
                    "Section header must stay flush-left with tables rather than indented 15%"
                );
                assert!(
                    doc.typst_source.contains("align: (left + top, left + top)"),
                    "Section header grid must align code badge and title flush-left"
                );

                for term in banned_terms {
                    assert!(
                        !doc.typst_source.contains(term),
                        "Typst source must not contain forbidden token '{term}'"
                    );
                    for (path, svg_bytes) in &doc.virtual_svgs {
                        let svg_text = String::from_utf8_lossy(svg_bytes);
                        assert!(
                            !svg_text.contains(term),
                            "SVG {path} must not contain forbidden token '{term}'"
                        );
                    }
                }

                let assets: Vec<VirtualAsset> = doc
                    .virtual_svgs
                    .iter()
                    .map(|(path, bytes)| VirtualAsset {
                        path: path.clone(),
                        bytes: bytes.clone(),
                    })
                    .collect();
                let pdf = compile_typst_to_pdf(&doc.typst_source, &assets)
                    .map_err(std::io::Error::other)?;
                assert!(pdf.starts_with(b"%PDF-"));
                assert!(pdf.len() > 8_000);
            }
        }
        Ok(())
    }

    #[test]
    fn uncollected_entra_renders_honest_not_measured_pdf() -> Result<(), Box<dyn std::error::Error>>
    {
        let data =
            json!({ "window": "7d", "scope": "all", "generated_at": "2026-12-16T02:00:00Z" });
        let entra = json!({ "measurement_state": "not-measured" });

        let doc_ko = compose_security_report_typst(
            &data,
            &entra,
            PdfVariant::Executive,
            PdfLang::Ko,
            false,
            "sha256:11223344",
        );
        assert!(doc_ko.typst_source.contains("미수집"));
        let assets: Vec<VirtualAsset> = doc_ko
            .virtual_svgs
            .iter()
            .map(|(path, bytes)| VirtualAsset {
                path: path.clone(),
                bytes: bytes.clone(),
            })
            .collect();
        let pdf =
            compile_typst_to_pdf(&doc_ko.typst_source, &assets).map_err(std::io::Error::other)?;
        assert!(pdf.starts_with(b"%PDF-"));
        Ok(())
    }
}
