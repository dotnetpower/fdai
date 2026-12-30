// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! WEF-editorial Typst vector PDF composer for FDAI Security & Entra Log Forensics reports.
//!
//! Produces a self-contained [`ComposedPdfDocument`] (Typst source + inline vector SVG charts)
//! matching the `part2_compose_wef_report_typst` visual system:
//! - Palette: `#0F172A` ink, `#0F766E` teal, `#6D28D9` violet, `#B91C1C` crimson, `#B45309` amber
//! - Bundled fonts: `Pretendard` + `JetBrains Mono` (`console_rs/src/pdf_engine.rs`)
//! - Brand logo: `brand/fdai-logo.png`
//! - Zero ellipsis truncation (strictly forbidden; full soft-wrapped cells via `typst_cell`)
//! - Honest `미수집` / `Not measured` rendering when Entra telemetry is uncollected.

use serde_json::Value;
use std::fmt::Write as _;

use super::{
    en_risk_summary, typst_cell, typst_esc, typst_str_lit, xml_esc, ComposedPdfDocument, PdfLang,
    PdfVariant,
};

#[derive(Clone, Debug)]
struct PdfCategoryRow {
    category: String,
    plane: String,
    severity: String,
    count: u64,
    action: String,
}

#[derive(Clone, Debug)]
struct PdfDailyRow {
    date: String,
    total_events: u64,
    high_risk_signals: u64,
    audit_changes: u64,
    spike: bool,
}

#[derive(Clone, Debug)]
struct PdfActorRow {
    actor_hmac: String,
    hit_count: u64,
    planes: String,
    primary_category: String,
}

#[derive(Clone, Debug)]
struct PdfSpSecretRow {
    app_pseudonym: String,
    event_type: String,
    error_code: String,
    count: u64,
    severity: String,
    last_seen: String,
}

#[derive(Clone, Debug)]
struct PdfRiskRow {
    tier_index: u8,
    severity: String,
    rule_id: String,
    resource: String,
    summary: String,
}

#[derive(Clone, Debug)]
struct PdfRemediationRow {
    priority: String,
    category: String,
    title: String,
    action_plan: String,
}

#[derive(Clone, Debug)]
struct PdfEventRow {
    timestamp_utc: String,
    plane: String,
    severity: String,
    category: String,
    actor_hmac: String,
    detail: String,
}

#[derive(Clone, Debug)]
struct PdfSiteLoginCapture {
    display_name: String,
    display_host: String,
    resource_type: String,
    status: String,
    status_label: String,
    health_score: u8,
    http_status: u16,
    latency_ms: u64,
    headers_summary: String,
    verdict: String,
    findings: Vec<String>,
    screenshot_asset_path: Option<String>,
    screenshot_sha256: String,
    captured_at_utc: String,
}

struct SecurityPdfModel {
    window: String,
    scope: String,
    generated_at: String,
    entra_measured: bool,
    signins_evaluated: Option<u64>,
    audit_events_evaluated: Option<u64>,
    critical_signals: Option<u64>,
    high_signals: Option<u64>,
    privileged_role_changes: Option<u64>,
    app_credential_changes: Option<u64>,
    ca_policy_changes: Option<u64>,
    confirmed_cve_count: u64,
    exposure_risk_count: u64,
    precheck_signal_count: u64,
    /// False when the console could not read the risks, so the counts and the list lack some.
    risks_read: bool,
    /// Checks and findings that the report could not include.
    code_left_out: Option<String>,
    zero_pii_enforced: bool,
    integrity_status: String,
    unobserved_sources: Vec<String>,
    data_sources: Vec<String>,
    categories: Vec<PdfCategoryRow>,
    daily_trend: Vec<PdfDailyRow>,
    actors: Vec<PdfActorRow>,
    sp_secrets: Vec<PdfSpSecretRow>,
    risks: Vec<PdfRiskRow>,
    remediations: Vec<PdfRemediationRow>,
    recent_events: Vec<PdfEventRow>,
    site_captures: Vec<PdfSiteLoginCapture>,
}

/// Composes a WEF-editorial Typst vector PDF document for `security-posture-live` and
/// Entra ID sign-in / directory audit log forensics.
#[cfg_attr(not(test), allow(dead_code))]
pub fn compose_security_report_typst(
    data: &Value,
    entra_snapshot: &Value,
    variant: PdfVariant,
    lang: PdfLang,
    is_sample: bool,
    content_sha256: &str,
) -> ComposedPdfDocument {
    compose_security_report_typst_with_captures(
        data,
        entra_snapshot,
        variant,
        lang,
        is_sample,
        content_sha256,
        Vec::new(),
    )
}

/// Composes the security report PDF while also embedding real captured site login PNGs
/// as virtual Typst assets (`captures/<site_id>.png`).
pub fn compose_security_report_typst_with_captures(
    data: &Value,
    entra_snapshot: &Value,
    variant: PdfVariant,
    lang: PdfLang,
    is_sample: bool,
    content_sha256: &str,
    site_pngs: Vec<(String, Vec<u8>)>,
) -> ComposedPdfDocument {
    let is_en = lang == PdfLang::En;
    let is_detailed = variant == PdfVariant::Detailed;
    let available_assets: std::collections::HashSet<String> =
        site_pngs.iter().map(|(p, _)| p.clone()).collect();
    let model = extract_pdf_model(data, entra_snapshot, is_en, &available_assets);

    let svg_categories = build_svg_security_categories(&model, is_en);
    let svg_daily = build_svg_entra_daily_trend(&model, is_en);
    let svg_tiers = build_svg_risk_tiers(&model, is_en);

    let mut virtual_svgs = vec![
        (
            String::from("charts/security_categories.svg"),
            svg_categories.into_bytes(),
        ),
        (
            String::from("charts/entra_daily_trend.svg"),
            svg_daily.into_bytes(),
        ),
        (
            String::from("charts/risk_tiers.svg"),
            svg_tiers.into_bytes(),
        ),
    ];
    virtual_svgs.extend(site_pngs);

    let report_title = match (is_en, is_sample) {
        (true, true) => "FDAI Security & Entra Log Forensics Report (Sample)",
        (true, false) => "FDAI Security & Entra Log Forensics Report",
        (false, true) => "FDAI 보안 · Entra 로그인·감사 종합 분석 보고서 (예시)",
        (false, false) => "FDAI 보안 · Entra 로그인·감사 종합 분석 보고서",
    };
    let cover_subtitle = if is_en {
        "Zero-PII Entra sign-in & directory audit forensics, 3-tier risk governance, and prioritized remediation briefing."
    } else {
        "Zero-PII 가명화 기준 Entra 로그인 · 디렉터리 감사 포렌식, 3계층 보안 위험 분리 및 우선순위 조치 보고서입니다."
    };
    let edition_badge = match (is_detailed, is_sample) {
        (true, false) => "SECURITY DETAILED  ·  LIVE",
        (true, true) => "SECURITY DETAILED  ·  SAMPLE",
        (false, false) => "SECURITY EXECUTIVE  ·  LIVE",
        (false, true) => "SECURITY EXECUTIVE  ·  SAMPLE",
    };
    let footer_label = if is_en {
        format!(
            "FDAI Security & Entra Forensics ({}) · Zero-PII · Read-Only Advisory",
            if is_detailed { "Detailed" } else { "Executive" }
        )
    } else {
        format!(
            "FDAI 보안 · Entra 로그인·감사 보고서 ({}) · Zero-PII · 읽기 전용 자문",
            if is_detailed { "상세" } else { "요약" }
        )
    };
    let hash_hex = content_sha256.trim_start_matches("sha256:");
    let hash_display = format!("SHA-256 {}", hash_hex);

    let mut src = String::with_capacity(28_672);

    let _ = writeln!(
        src,
        r##"#set document(title: "{}", author: "FDAI Autonomous Cloud Operations")
#set text(font: ("Pretendard", "JetBrains Mono"), size: 9pt, fill: rgb("#1E293B"), lang: "{}")
#set par(leading: 0.72em, justify: false)
#show heading.where(level: 1): it => text(size: 14.5pt, weight: "bold", fill: rgb("#0F172A"), it.body)
#set page(
  paper: "a4",
  margin: (top: 18mm, bottom: 17mm, left: 15mm, right: 15mm),
  footer: context {{
    if counter(page).get().first() > 1 {{
      line(length: 100%, stroke: 0.5pt + rgb("#CBD5E1"))
      v(4pt)
      grid(
        columns: (1fr, auto),
        align: (left, right),
        text(size: 7.5pt, fill: rgb("#64748B"))[{}],
        text(size: 8.2pt, weight: "bold", fill: rgb("#0F172A"))[#counter(page).display("1")]
      )
    }}
  }}
)

#let sec_band(code, title, subtitle) = {{
  v(8pt)
  block(
    width: 100%,
    breakable: false,
    inset: (bottom: 5pt),
    stroke: (bottom: 0.75pt + rgb("#CBD5E1")),
    [
      #grid(
        columns: (auto, 1fr),
        gutter: 8pt,
        align: (left + top, left + top),
        pad(top: 1pt)[
          #block(
            fill: rgb("#F0FDFA"),
            stroke: 0.6pt + rgb("#99F6E4"),
            inset: (x: 6pt, y: 2.5pt),
            radius: 2pt,
            text(size: 8.5pt, weight: "bold", fill: rgb("#0F766E"))[#code],
          )
        ],
        [
          #text(size: 13pt, weight: "bold", fill: rgb("#0F172A"))[#title]
          #if subtitle != "" [
            #linebreak()
            #text(size: 8.2pt, fill: rgb("#64748B"))[#subtitle]
          ]
        ]
      )
    ]
  )
  v(6pt)
}}

#let kpi_tile(label, val, note, accent) = {{
  block(
    width: 100%,
    fill: rgb("#F8FAFC"),
    stroke: (top: 2pt + rgb(accent), rest: 0.5pt + rgb("#E2E8F0")),
    inset: (x: 8pt, y: 7pt),
    radius: 2pt,
    [
      #text(size: 7.3pt, weight: "semibold", fill: rgb("#64748B"))[#label]
      #v(3pt)
      #text(size: 14.5pt, weight: "bold", fill: rgb("#0F172A"))[#val]
      #v(2pt)
      #text(size: 7.2pt, fill: rgb("#475569"))[#note]
    ]
  )
}}

#let fig_card(fig_code, title, subtitle, svg_path) = {{
  block(
    width: 100%,
    breakable: false,
    fill: rgb("#F8FAFC"),
    stroke: 0.5pt + rgb("#CBD5E1"),
    inset: (x: 10pt, y: 8pt),
    radius: 2pt,
    [
      #grid(
        columns: (auto, 1fr),
        gutter: 8pt,
        text(size: 7.8pt, weight: "bold", fill: rgb("#0F766E"))[#fig_code],
        [
          #text(size: 9.8pt, weight: "bold", fill: rgb("#0F172A"))[#title]
          #linebreak()
          #text(size: 7.8pt, fill: rgb("#64748B"))[#subtitle]
        ]
      )
      #v(5pt)
      #image(svg_path, width: 100%)
    ]
  )
  v(6pt)
}}
"##,
        typst_str_lit(report_title),
        if is_en { "en" } else { "ko" },
        typst_esc(&footer_label),
    );

    // Cover Page
    let zero_pii_badge = if model.zero_pii_enforced {
        if is_en {
            "ZERO-PII VERIFIED · HMAC PSEUDONYMIZED"
        } else {
            "ZERO-PII 경계 검증 · HMAC 가명화 적용"
        }
    } else if is_en {
        "PRIVACY BOUNDARY REVIEW REQUIRED"
    } else {
        "개인정보 경계 점검 필요"
    };

    let sample_banner = if is_sample {
        let msg = if is_en {
            "SAMPLE EDITION: Isolated demonstration dataset; does not represent live production telemetry."
        } else {
            "예시 데이터(SAMPLE): 시연용 격리 데이터이며 실제 운영 환경의 실측 기록을 입증하지 않습니다."
        };
        format!(
            "#v(6mm)\n#block(width: 100%, fill: rgb(\"#451A03\"), stroke: 0.6pt + rgb(\"#B45309\"), inset: 8pt, radius: 2pt)[#text(size: 8.5pt, weight: \"semibold\", fill: rgb(\"#FDE68A\"))[{}]]",
            typst_esc(msg)
        )
    } else {
        String::new()
    };

    let cover_summary = build_cover_verdict(&model, is_en);
    let mode_label = if is_sample {
        if is_en {
            "Sample Preview"
        } else {
            "예시 미리보기"
        }
    } else if model.entra_measured {
        if is_en {
            "Live Measured"
        } else {
            "실측 (라이브)"
        }
    } else if is_en {
        "Partial / Entra Uncollected"
    } else {
        "부분 측정 (Entra 미수집)"
    };

    let _ = writeln!(
        src,
        r##"#page(margin: 0mm, fill: rgb("#0B1220"), footer: none)[
  #pad(x: 17mm, top: 17mm, bottom: 15mm)[
    #grid(
      columns: (auto, 1fr, auto),
      gutter: 10pt,
      align: (left + horizon, left + horizon, right + horizon),
      image("brand/fdai-logo.png", height: 10mm),
      [
        #text(size: 14pt, weight: "bold", tracking: 0.14em, fill: rgb("#F8FAFC"))[FDAI]
        #linebreak()
        #text(size: 7.8pt, weight: "semibold", tracking: 0.10em, fill: rgb("#94A3B8"))[AUTONOMOUS CLOUD OPERATIONS]
      ],
      [
        #block(
          fill: rgb("#134E4A"),
          stroke: 0.7pt + rgb("#0F766E"),
          inset: (x: 8pt, y: 4pt),
          radius: 2pt,
          text(size: 7.6pt, weight: "bold", tracking: 0.08em, fill: rgb("#CCFBF1"))[{}]
        )
      ]
    )
    #v(6mm)
    #line(length: 100%, stroke: 0.6pt + rgb("#334155"))
    #v(18mm)
    #block(
      fill: rgb("#1E1B4B"),
      stroke: 0.6pt + rgb("#6D28D9"),
      inset: (x: 9pt, y: 4pt),
      radius: 2pt,
      text(size: 7.8pt, weight: "bold", tracking: 0.08em, fill: rgb("#DDD6FE"))[{}]
    )
    #v(8mm)
    #text(size: 25pt, weight: "bold", fill: rgb("#F8FAFC"))[{}]
    #v(6mm)
    #text(size: 10.5pt, fill: rgb("#CBD5E1"))[{}]
    #v(12mm)
    #line(length: 100%, stroke: 0.9pt + rgb("#0F766E"))
    #v(6mm)
    #text(size: 8pt, weight: "bold", tracking: 0.10em, fill: rgb("#5EEAD4"))[{}]
    #v(3mm)
    #text(size: 10pt, weight: "medium", fill: rgb("#F1F5F9"))[{}]
    {}
    #v(1fr)
    #line(length: 100%, stroke: 0.7pt + rgb("#475569"))
    #v(5mm)
    #grid(
      columns: (1fr, 1fr, 1fr, 1fr),
      gutter: 8pt,
      [#text(size: 7.4pt, fill: rgb("#94A3B8"))[{}]#linebreak()#v(2pt)#text(size: 9pt, weight: "semibold", fill: rgb("#F8FAFC"))[{}]],
      [#text(size: 7.4pt, fill: rgb("#94A3B8"))[{}]#linebreak()#v(2pt)#text(size: 9pt, weight: "semibold", fill: rgb("#F8FAFC"))[{}]],
      [#text(size: 7.4pt, fill: rgb("#94A3B8"))[{}]#linebreak()#v(2pt)#text(size: 9pt, weight: "semibold", fill: rgb("#F8FAFC"))[{}]],
      [#text(size: 7.4pt, fill: rgb("#94A3B8"))[{}]#linebreak()#v(2pt)#text(size: 9pt, weight: "semibold", fill: rgb("#F8FAFC"))[{}]],
    )
    #v(7mm)
    #line(length: 100%, stroke: 0.5pt + rgb("#334155"))
    #v(4mm)
    #grid(
      columns: (1fr, auto),
      text(size: 7.3pt, fill: rgb("#94A3B8"))[{}],
      text(font: "JetBrains Mono", size: 7.2pt, fill: rgb("#CBD5E1"))[{}]
    )
  ]
]
"##,
        typst_esc(edition_badge),
        typst_esc(zero_pii_badge),
        typst_esc(report_title),
        typst_esc(cover_subtitle),
        if is_en {
            "EXECUTIVE BRIEFING"
        } else {
            "핵심 요약 브리핑"
        },
        typst_esc(&cover_summary),
        sample_banner,
        if is_en { "WINDOW" } else { "조회 구간" },
        typst_esc(&model.window),
        if is_en { "SCOPE" } else { "대상 범위" },
        typst_cell(&model.scope),
        if is_en {
            "MEASUREMENT MODE"
        } else {
            "측정 상태"
        },
        typst_esc(mode_label),
        if is_en {
            "GENERATED (UTC)"
        } else {
            "생성 시각 (UTC)"
        },
        typst_esc(&fmt_iso_clean(&model.generated_at)),
        if is_en {
            "Read-Only Security Governance Artifact · Human Approval Required for Any Remediation"
        } else {
            "읽기 전용 보안 거버넌스 보고서 · 모든 상태 변경 조치는 담당자 승인 후 실행"
        },
        typst_cell(&hash_display),
    );

    // Page 2: Executive Summary & 6-Tile KPI Strip
    let _ = writeln!(
        src,
        "#sec_band(\"01\", \"{}\", \"{}\")",
        typst_str_lit(if is_en {
            "Executive Summary & Security KPI Strip"
        } else {
            "보안 현황 요약 및 핵심 지표 (KPI)"
        }),
        typst_str_lit(if is_en {
            "Uncollected sources are marked Not measured and never fabricated as zero."
        } else {
            "수집되지 않은 데이터 소스는 0으로 대체하지 않고 '미수집'으로 정직하게 표기합니다."
        }),
    );

    let not_measured_lbl = if is_en { "Not measured" } else { "미수집" };
    let entra_total_str = if model.entra_measured {
        fmt_u64(model.signins_evaluated.unwrap_or(0) + model.audit_events_evaluated.unwrap_or(0))
    } else {
        not_measured_lbl.to_string()
    };
    let entra_total_note = match (model.signins_evaluated, model.audit_events_evaluated) {
        (Some(s), Some(a)) if is_en => format!("Sign-ins {} · Audit {}", fmt_u64(s), fmt_u64(a)),
        (Some(s), Some(a)) => format!("로그인 {}건 · 감사 {}건", fmt_u64(s), fmt_u64(a)),
        _ => {
            if is_en {
                String::from("Entra logs uncollected")
            } else {
                String::from("Entra 로그 미수집")
            }
        }
    };

    let high_risk_str = if model.entra_measured {
        let sum = model.critical_signals.unwrap_or(0) + model.high_signals.unwrap_or(0);
        fmt_u64(sum)
    } else {
        not_measured_lbl.to_string()
    };
    let high_risk_note = match (model.critical_signals, model.high_signals) {
        (Some(c), Some(h)) if is_en => format!("Critical {} · High {}", fmt_u64(c), fmt_u64(h)),
        (Some(c), Some(h)) => format!("긴급 {}건 · 높음 {}건", fmt_u64(c), fmt_u64(h)),
        _ => {
            if is_en {
                String::from("Awaiting Entra telemetry")
            } else {
                String::from("Entra 수집 대기")
            }
        }
    };

    let priv_cred_opt = if model.entra_measured
        && (model.privileged_role_changes.is_some()
            || model.app_credential_changes.is_some()
            || model.ca_policy_changes.is_some())
    {
        Some(
            model.privileged_role_changes.unwrap_or(0)
                + model.app_credential_changes.unwrap_or(0)
                + model.ca_policy_changes.unwrap_or(0),
        )
    } else {
        None
    };
    let priv_cred_str = priv_cred_opt
        .map(fmt_u64)
        .unwrap_or_else(|| not_measured_lbl.to_string());
    let priv_cred_note = if is_en {
        format!(
            "Role {} · App {} · CA {}",
            opt_num_label(model.privileged_role_changes, is_en),
            opt_num_label(model.app_credential_changes, is_en),
            opt_num_label(model.ca_policy_changes, is_en),
        )
    } else {
        format!(
            "권한 {} · 앱 키 {} · CA {}",
            opt_num_label(model.privileged_role_changes, is_en),
            opt_num_label(model.app_credential_changes, is_en),
            opt_num_label(model.ca_policy_changes, is_en),
        )
    };

    let cve_str = fmt_u64(model.confirmed_cve_count);
    let cve_note = if !model.risks_read {
        risks_unread_note(is_en)
    } else if is_en {
        "Tier 1 registered CVE / KEV only"
    } else {
        "① 공식 등록 CVE · KEV 한정"
    };

    let exposure_str = fmt_u64(model.exposure_risk_count);
    let exposure_note = if !model.risks_read {
        risks_unread_note(is_en).to_string()
    } else if is_en {
        format!(
            "Tier 3 pre-check signals: {}",
            fmt_u64(model.precheck_signal_count)
        )
    } else {
        format!(
            "③ 사전 점검 신호 {}건 별도 집계",
            fmt_u64(model.precheck_signal_count)
        )
    };

    let boundary_str = if model.zero_pii_enforced {
        if is_en {
            "Zero-PII"
        } else {
            "Zero-PII 준수"
        }
    } else if is_en {
        "Review"
    } else {
        "점검 필요"
    };
    let boundary_note = match (model.integrity_status.as_str(), is_en) {
        ("verified", true) => "Audit chain verified · HMAC actors",
        ("verified", false) => "감사 체인 검증 · HMAC 가명화",
        ("tampered", true) => "Audit integrity alert detected",
        ("tampered", false) => "감사 체인 무결성 경고 감지",
        (_, true) => "HMAC pseudonymized · Read-only",
        (_, false) => "HMAC 가명화 · 읽기 전용 자문",
    };

    let _ = writeln!(
        src,
        r##"#grid(
  columns: (1fr, 1fr, 1fr),
  gutter: 8pt,
  kpi_tile("{}", "{}", "{}", "#0F766E"),
  kpi_tile("{}", "{}", "{}", "#B91C1C"),
  kpi_tile("{}", "{}", "{}", "#6D28D9"),
  kpi_tile("{}", "{}", "{}", "#B91C1C"),
  kpi_tile("{}", "{}", "{}", "#B45309"),
  kpi_tile("{}", "{}", "{}", "#0F172A"),
)
#v(8pt)
"##,
        typst_str_lit(if is_en {
            "Entra Evaluated Events"
        } else {
            "Entra 평가 이벤트"
        }),
        typst_str_lit(&entra_total_str),
        typst_str_lit(&entra_total_note),
        typst_str_lit(if is_en {
            "High-Risk Anomaly Signals"
        } else {
            "고위험 이상 신호"
        }),
        typst_str_lit(&high_risk_str),
        typst_str_lit(&high_risk_note),
        typst_str_lit(if is_en {
            "Role / App Cred / CA Changes"
        } else {
            "권한 · 앱 자격증명 변경"
        }),
        typst_str_lit(&priv_cred_str),
        typst_str_lit(&priv_cred_note),
        typst_str_lit(if is_en {
            "Confirmed CVEs (Tier 1)"
        } else {
            "확인된 취약점 (CVE·KEV)"
        }),
        typst_str_lit(&cve_str),
        typst_str_lit(cve_note),
        typst_str_lit(if is_en {
            "Exposure & Attack-Path (Tier 2)"
        } else {
            "노출 · 연계 위험 (2계층)"
        }),
        typst_str_lit(&exposure_str),
        typst_str_lit(&exposure_note),
        typst_str_lit(if is_en {
            "Privacy & Audit Integrity"
        } else {
            "Zero-PII · 무결성 경계"
        }),
        typst_str_lit(boundary_str),
        typst_str_lit(boundary_note),
    );

    // Visual Analytics: 3 Vector SVG Charts
    let _ = writeln!(
        src,
        r##"#fig_card("FIG 01", "{}", "{}", "charts/security_categories.svg")
#fig_card("FIG 02", "{}", "{}", "charts/entra_daily_trend.svg")
#fig_card("FIG 03", "{}", "{}", "charts/risk_tiers.svg")
"##,
        typst_str_lit(if is_en {
            "Top Detection Categories (Entra Sign-in, Audit & Security Posture)"
        } else {
            "상위 보안 탐지 카테고리 분포 (Entra 로그인 · 디렉터리 감사 · 보안 태세)"
        }),
        typst_str_lit(if is_en {
            "Horizontal bar distribution of evaluated security signals"
        } else {
            "평가된 보안 이상 신호의 카테고리별 건수 비교"
        }),
        typst_str_lit(if is_en {
            "Daily Entra Sign-in & Directory Audit Anomaly Trend"
        } else {
            "일자별 Entra 로그인 · 감사 이상 신호 추이"
        }),
        typst_str_lit(if is_en {
            "Spike days are highlighted in crimson (#B91C1C)"
        } else {
            "급증 감지 일자는 크림슨(#B91C1C) 막대로 강조 표기됩니다"
        }),
        typst_str_lit(if is_en {
            "3-Tier Risk Separation Overview"
        } else {
            "3계층 보안 위험 분리 집계"
        }),
        typst_str_lit(if is_en {
            "Tier 1 Confirmed CVE/KEV vs Tier 2 Exposure & Attack-Path Risk vs Tier 3 Pre-Check Signals"
        } else {
            "① 확인된 취약점(CVE·KEV) / ② 노출 · 연계 위험 / ③ 사전 점검 신호 분리 현황"
        }),
    );

    // Section 02: Entra Sign-in & Directory Audit Signal Breakdown Table
    let _ = writeln!(
        src,
        "#sec_band(\"02\", \"{}\", \"{}\")",
        typst_str_lit(if is_en {
            "Entra Sign-in & Directory Audit Signal Breakdown"
        } else {
            "Entra 로그인 · 디렉터리 감사 탐지 신호 상세"
        }),
        typst_str_lit(if is_en {
            "All values rendered in full with soft-wrap formatting."
        } else {
            "모든 카테고리 및 권장 조치 항목은 생략 없이 전체 내용을 줄바꿈하여 표시합니다."
        }),
    );
    write_categories_table(&mut src, &model, is_en);

    // Section 03: Top Pseudonymized Actors & SP Credential Tracking
    let _ = writeln!(
        src,
        "#sec_band(\"03\", \"{}\", \"{}\")",
        typst_str_lit(if is_en {
            "Top Pseudonymized Actors & SP Credential Tracking"
        } else {
            "상위 가명화 액터 및 서비스 주체(SP) 자격증명 추적"
        }),
        typst_str_lit(if is_en {
            "Strict Zero-PII boundary: raw UPNs, emails, and source IPs are replaced by HMAC pseudonyms."
        } else {
            "엄격한 Zero-PII 경계 적용: 원시 UPN, 이메일, IP는 HMAC 가명 ID로 치환되어 표시됩니다."
        }),
    );
    write_actors_table(&mut src, &model, is_en);
    write_sp_secrets_table(&mut src, &model, is_en);

    // Section 04: Confirmed Vulnerabilities (CVE/KEV) & Exposure / Attack-Path Risks
    let _ = writeln!(
        src,
        "#sec_band(\"04\", \"{}\", \"{}\")",
        typst_str_lit(if is_en {
            "Confirmed Vulnerabilities (CVE/KEV) & Exposure Risks"
        } else {
            "확인된 취약점 (CVE·KEV) 및 노출 · 연계 위험"
        }),
        typst_str_lit(if is_en {
            "Registered vulnerabilities (Tier 1) are cleanly separated from exposure risks (Tier 2) and pre-check signals (Tier 3)."
        } else {
            "공식 등록 CVE·KEV(1계층)와 노출 · 연계 위험(2계층), 사전 점검 신호(3계층)를 명확히 구분합니다."
        }),
    );
    write_risks_table(&mut src, &model, is_en);

    // Section 05: Prioritized Security Remediation Checklist
    let _ = writeln!(
        src,
        "#sec_band(\"05\", \"{}\", \"{}\")",
        typst_str_lit(if is_en {
            "Prioritized Security Remediation Checklist (P0 / P1 / P2)"
        } else {
            "우선순위별 보안 조치 체크리스트 (P0 / P1 / P2)"
        }),
        typst_str_lit(if is_en {
            "Read-only advisory guidance; every operational change requires explicit human approval."
        } else {
            "읽기 전용 권장 조치 목록이며 모든 실제 변경 작업은 담당자의 명시적 승인을 거쳐 수행합니다."
        }),
    );
    write_remediation_table(&mut src, &model, is_en);

    // Section 06: Identified Site Login Screen Visual Captures & Health Verdict
    let _ = writeln!(
        src,
        "#pagebreak()\n#sec_band(\"06\", \"{}\", \"{}\")",
        typst_str_lit(if is_en {
            "Identified Site Login Screen Captures & Health Verdict"
        } else {
            "식별된 사이트 로그인 화면 캡처 · 정상/문제 점검"
        }),
        typst_str_lit(if is_en {
            "Read-only headless browser captures with HTTP availability, security header, and login surface diagnostics."
        } else {
            "읽기 전용 헤드리스 브라우저로 로그인 화면을 실제 캡처하고 HTTP 가용성·보안 헤더·노출 위험을 판정합니다."
        }),
    );
    write_site_login_captures_section(&mut src, &model, is_en);

    // Detailed-only appendix sections
    if is_detailed {
        let _ = writeln!(
            src,
            "#pagebreak()\n#sec_band(\"07\", \"{}\", \"{}\")",
            typst_str_lit(if is_en {
                "Recent Entra Anomaly Events (Up to 30 Records)"
            } else {
                "최근 Entra 이상 이벤트 상세 기록 (최대 30건)"
            }),
            typst_str_lit(if is_en {
                "Chronological Zero-PII event records for forensic review."
            } else {
                "포렌식 검토를 위한 Zero-PII 가명화 기준 최근 이상 이벤트 목록입니다."
            }),
        );
        write_recent_events_table(&mut src, &model, is_en);

        let _ = writeln!(
            src,
            "#sec_band(\"08\", \"{}\", \"{}\")",
            typst_str_lit(if is_en {
                "Entra Error Code & 3-Tier Risk Glossary"
            } else {
                "Entra 오류 코드 및 3계층 위험 분류 용어집"
            }),
            typst_str_lit(if is_en {
                "Key reference codes for sign-in diagnostics and risk classification governance."
            } else {
                "로그인 진단 주요 오류 코드와 보안 위험 3계층 분리 기준 안내입니다."
            }),
        );
        write_glossary_table(&mut src, is_en);

        let _ = writeln!(
            src,
            "#sec_band(\"09\", \"{}\", \"{}\")",
            typst_str_lit(if is_en {
                "Data Sources, Honest Unobserved Items & SHA-256 Provenance"
            } else {
                "데이터 소스, 미수집 항목 명시 및 SHA-256 무결성 검증 정보"
            }),
            typst_str_lit(if is_en {
                "Complete auditability and boundary disclosure for external governance handover."
            } else {
                "거버넌스 인수인계를 위한 데이터 출처, 미수집 소스 및 무결성 해시 정보입니다."
            }),
        );
        write_provenance_section(&mut src, &model, &hash_display, is_en);
    }

    ComposedPdfDocument {
        typst_source: src,
        virtual_svgs,
        content_sha256_hint: content_sha256.to_string(),
    }
}

fn write_categories_table(src: &mut String, model: &SecurityPdfModel, is_en: bool) {
    let _ = writeln!(
        src,
        r##"#table(
  columns: (22%, 14%, 11%, 10%, 43%),
  inset: (x: 5pt, y: 4.5pt),
  stroke: 0.4pt + rgb("#CBD5E1"),
  fill: (_, y) => if y == 0 {{ rgb("#0F172A") }} else if calc.odd(y) {{ rgb("#FFFFFF") }} else {{ rgb("#F8FAFC") }},
  align: (left, left, center, right, left),
  table.header(
    text(size: 7.8pt, weight: "bold", fill: white)[{}],
    text(size: 7.8pt, weight: "bold", fill: white)[{}],
    text(size: 7.8pt, weight: "bold", fill: white)[{}],
    text(size: 7.8pt, weight: "bold", fill: white)[{}],
    text(size: 7.8pt, weight: "bold", fill: white)[{}],
  ),"##,
        if is_en {
            "Category"
        } else {
            "탐지 카테고리"
        },
        if is_en { "Plane" } else { "평면" },
        if is_en { "Severity" } else { "심각도" },
        if is_en { "Count" } else { "건수" },
        if is_en {
            "Recommended Action"
        } else {
            "권장 조치"
        },
    );

    if model.categories.is_empty() {
        let msg = if model.entra_measured {
            if is_en {
                "No anomaly categories triggered in the evaluated window."
            } else {
                "조회 구간 내 탐지된 이상 카테고리가 없습니다."
            }
        } else if is_en {
            "Not measured: Entra sign-in and directory audit streams were not collected."
        } else {
            "미수집: 본 조회 구간에서 Entra 로그인 · 디렉터리 감사 로그가 수집되지 않았습니다."
        };
        let _ = writeln!(
            src,
            "  table.cell(colspan: 5)[#text(size: 8.2pt, fill: rgb(\"#475569\"))[{}]],",
            typst_cell(msg)
        );
    } else {
        for row in &model.categories {
            let sev_color = severity_hex(&row.severity);
            let _ = writeln!(
                src,
                "  text(size: 8pt, weight: \"semibold\")[{}], text(size: 7.8pt)[{}], text(size: 7.8pt, weight: \"bold\", fill: rgb(\"{}\"))[{}], text(font: \"JetBrains Mono\", size: 8pt)[{}], text(size: 7.8pt)[{}],",
                typst_cell(&localize_category(&row.category, is_en)),
                typst_cell(&localize_plane(&row.plane, is_en)),
                sev_color,
                typst_cell(localize_severity(&row.severity, is_en)),
                typst_esc(&fmt_u64(row.count)),
                typst_cell(&row.action),
            );
        }
    }
    let _ = writeln!(src, ")\n#v(6pt)");
}

fn write_actors_table(src: &mut String, model: &SecurityPdfModel, is_en: bool) {
    let _ = writeln!(
        src,
        "#text(size: 9.2pt, weight: \"bold\", fill: rgb(\"#0F172A\"))[{}]\n#v(3pt)",
        if is_en {
            "Top Pseudonymized Actors (Zero-PII HMAC IDs)"
        } else {
            "상위 가명화 액터 목록 (Zero-PII HMAC ID)"
        }
    );
    let _ = writeln!(
        src,
        r##"#table(
  columns: (8%, 27%, 12%, 21%, 32%),
  inset: (x: 5pt, y: 4.5pt),
  stroke: 0.4pt + rgb("#CBD5E1"),
  fill: (_, y) => if y == 0 {{ rgb("#1E293B") }} else if calc.odd(y) {{ rgb("#FFFFFF") }} else {{ rgb("#F8FAFC") }},
  align: (center, left, right, left, left),
  table.header(
    text(size: 7.8pt, weight: "bold", fill: white)[{}],
    text(size: 7.8pt, weight: "bold", fill: white)[{}],
    text(size: 7.8pt, weight: "bold", fill: white)[{}],
    text(size: 7.8pt, weight: "bold", fill: white)[{}],
    text(size: 7.8pt, weight: "bold", fill: white)[{}],
  ),"##,
        if is_en { "Rank" } else { "순위" },
        if is_en {
            "Actor HMAC"
        } else {
            "액터 가명 ID"
        },
        if is_en { "Hits" } else { "건수" },
        if is_en { "Planes" } else { "관측 평면" },
        if is_en {
            "Primary Category"
        } else {
            "주요 탐지 카테고리"
        },
    );

    if model.actors.is_empty() {
        let msg = if model.entra_measured {
            if is_en {
                "No high-frequency actor anomalies recorded in this window."
            } else {
                "조회 구간 내 상위 이상 활동 액터가 식별되지 않았습니다."
            }
        } else if is_en {
            "Not measured (Entra sign-in telemetry uncollected)."
        } else {
            "미수집 (Entra 로그인 로그 미연동)."
        };
        let _ = writeln!(
            src,
            "  table.cell(colspan: 5)[#text(size: 8.2pt, fill: rgb(\"#475569\"))[{}]],",
            typst_cell(msg)
        );
    } else {
        for (idx, actor) in model.actors.iter().take(12).enumerate() {
            let _ = writeln!(
                src,
                "  text(size: 8pt)[{}], text(font: \"JetBrains Mono\", size: 7.8pt)[{}], text(font: \"JetBrains Mono\", size: 8pt)[{}], text(size: 7.8pt)[{}], text(size: 7.8pt)[{}],",
                idx + 1,
                typst_cell(&actor.actor_hmac),
                typst_esc(&fmt_u64(actor.hit_count)),
                typst_cell(&actor.planes),
                typst_cell(&localize_category(&actor.primary_category, is_en)),
            );
        }
    }
    let _ = writeln!(src, ")\n#v(6pt)");
}

fn write_sp_secrets_table(src: &mut String, model: &SecurityPdfModel, is_en: bool) {
    let _ = writeln!(
        src,
        "#text(size: 9.2pt, weight: \"bold\", fill: rgb(\"#0F172A\"))[{}]\n#v(3pt)",
        if is_en {
            "Service Principal Secret & Credential Lifecycle"
        } else {
            "서비스 주체(SP) 시크릿 · 자격증명 수명주기 추적"
        }
    );
    let _ = writeln!(
        src,
        r##"#table(
  columns: (24%, 18%, 13%, 10%, 13%, 22%),
  inset: (x: 5pt, y: 4.5pt),
  stroke: 0.4pt + rgb("#CBD5E1"),
  fill: (_, y) => if y == 0 {{ rgb("#1E293B") }} else if calc.odd(y) {{ rgb("#FFFFFF") }} else {{ rgb("#F8FAFC") }},
  align: (left, left, center, right, center, left),
  table.header(
    text(size: 7.8pt, weight: "bold", fill: white)[{}],
    text(size: 7.8pt, weight: "bold", fill: white)[{}],
    text(size: 7.8pt, weight: "bold", fill: white)[{}],
    text(size: 7.8pt, weight: "bold", fill: white)[{}],
    text(size: 7.8pt, weight: "bold", fill: white)[{}],
    text(size: 7.8pt, weight: "bold", fill: white)[{}],
  ),"##,
        if is_en {
            "App Pseudonym"
        } else {
            "앱 가명 ID"
        },
        if is_en {
            "Event Type"
        } else {
            "이벤트 유형"
        },
        if is_en { "Error Code" } else { "오류 코드" },
        if is_en { "Count" } else { "건수" },
        if is_en { "Severity" } else { "심각도" },
        if is_en {
            "Last Seen (UTC)"
        } else {
            "최근 관측 (UTC)"
        },
    );

    if model.sp_secrets.is_empty() {
        let msg = if model.entra_measured {
            if is_en {
                "No Service Principal secret anomalies or 7000215 errors detected."
            } else {
                "서비스 주체 시크릿 이상 또는 7000215 오류가 탐지되지 않았습니다."
            }
        } else if is_en {
            "Not measured (Entra application credential audit stream uncollected)."
        } else {
            "미수집 (Entra 앱 자격증명 감사 로그 미연동)."
        };
        let _ = writeln!(
            src,
            "  table.cell(colspan: 6)[#text(size: 8.2pt, fill: rgb(\"#475569\"))[{}]],",
            typst_cell(msg)
        );
    } else {
        for row in model.sp_secrets.iter().take(12) {
            let _ = writeln!(
                src,
                "  text(font: \"JetBrains Mono\", size: 7.8pt)[{}], text(size: 7.8pt)[{}], text(font: \"JetBrains Mono\", size: 7.8pt)[{}], text(font: \"JetBrains Mono\", size: 8pt)[{}], text(size: 7.8pt, weight: \"bold\", fill: rgb(\"{}\"))[{}], text(font: \"JetBrains Mono\", size: 7.5pt)[{}],",
                typst_cell(&row.app_pseudonym),
                typst_cell(&row.event_type),
                typst_cell(&row.error_code),
                typst_esc(&fmt_u64(row.count)),
                severity_hex(&row.severity),
                typst_cell(localize_severity(&row.severity, is_en)),
                typst_cell(&fmt_iso_clean(&row.last_seen)),
            );
        }
    }
    let _ = writeln!(src, ")\n#v(6pt)");
}

fn write_risks_table(src: &mut String, model: &SecurityPdfModel, is_en: bool) {
    let _ = writeln!(
        src,
        r##"#table(
  columns: (21%, 10%, 16%, 21%, 32%),
  inset: (x: 5pt, y: 4.5pt),
  stroke: 0.4pt + rgb("#CBD5E1"),
  fill: (_, y) => if y == 0 {{ rgb("#0F172A") }} else if calc.odd(y) {{ rgb("#FFFFFF") }} else {{ rgb("#F8FAFC") }},
  align: (left, center, left, left, left),
  table.header(
    text(size: 7.8pt, weight: "bold", fill: white)[{}],
    text(size: 7.8pt, weight: "bold", fill: white)[{}],
    text(size: 7.8pt, weight: "bold", fill: white)[{}],
    text(size: 7.8pt, weight: "bold", fill: white)[{}],
    text(size: 7.8pt, weight: "bold", fill: white)[{}],
  ),"##,
        if is_en { "Risk Tier" } else { "위험 계층" },
        if is_en { "Severity" } else { "심각도" },
        if is_en {
            "Rule / CVE ID"
        } else {
            "규칙 · CVE ID"
        },
        if is_en {
            "Target Resource"
        } else {
            "대상 리소스"
        },
        if is_en { "Summary" } else { "요약 설명" },
    );

    if model.risks.is_empty() {
        let msg = if !model.risks_read {
            risks_unread_note(is_en)
        } else if is_en {
            "No confirmed CVE/KEV, exposure, or pre-check items recorded in this snapshot."
        } else {
            "본 스냅샷에서 확인된 취약점(CVE·KEV), 노출 · 연계 위험, 사전 점검 항목이 없습니다."
        };
        let _ = writeln!(
            src,
            "  table.cell(colspan: 5)[#text(size: 8.2pt, fill: rgb(\"#475569\"))[{}]],",
            typst_cell(msg)
        );
    } else {
        for row in model.risks.iter().take(LISTED_RISKS) {
            let tier_hex = match row.tier_index {
                1 => "#B91C1C",
                2 => "#B45309",
                _ => "#6D28D9",
            };
            let _ = writeln!(
                src,
                "  text(size: 7.8pt, weight: \"semibold\", fill: rgb(\"{}\"))[{}], text(size: 7.8pt, weight: \"bold\", fill: rgb(\"{}\"))[{}], text(font: \"JetBrains Mono\", size: 7.6pt)[{}], text(font: \"JetBrains Mono\", size: 7.5pt)[{}], text(size: 7.8pt)[{}],",
                tier_hex,
                typst_cell(tier_label_pdf(row.tier_index, is_en)),
                severity_hex(&row.severity),
                typst_cell(localize_severity(&row.severity, is_en)),
                typst_cell(&row.rule_id),
                typst_cell(&row.resource),
                typst_cell(&row.summary),
            );
        }
        if let Some(note) = risks_left_out_note(model, is_en) {
            let _ = writeln!(
                src,
                "  table.cell(colspan: 5)[#text(size: 7.8pt, fill: rgb(\"#475569\"))[{}]],",
                typst_cell(&note)
            );
        }
    }
    if let Some(note) = &model.code_left_out {
        let _ = writeln!(
            src,
            "  table.cell(colspan: 5)[#text(size: 7.8pt, fill: rgb(\"#475569\"))[{}]],",
            typst_cell(note)
        );
    }
    let _ = writeln!(src, ")\n#v(6pt)");
}

/// Risks that the table lists.
const LISTED_RISKS: usize = 24;

/// Shown instead of a statement that there is no risk, or how many there are.
fn risks_unread_note(is_en: bool) -> &'static str {
    if is_en { "Not all risks could be read" } else { "일부 위험을 읽지 못함" }
}

/// Says that the table lists only the first risks. The complete counts are in the summary, by kind.
fn risks_left_out_note(model: &SecurityPdfModel, is_en: bool) -> Option<String> {
    if !model.risks_read {
        return Some(risks_unread_note(is_en).to_string());
    }
    let listed = model.risks.len().min(LISTED_RISKS);
    let counted =
        model.confirmed_cve_count + model.exposure_risk_count + model.precheck_signal_count;
    (model.risks.len() > listed || counted > listed as u64).then(|| {
        if is_en {
            format!("This table lists the first {listed} risks only. The summary has the complete counts.")
        } else {
            format!("먼저 볼 위험 {listed}건만 표시했습니다. 전체 건수는 요약에 있습니다.")
        }
    })
}

fn write_remediation_table(src: &mut String, model: &SecurityPdfModel, is_en: bool) {
    let _ = writeln!(
        src,
        r##"#table(
  columns: (9%, 19%, 28%, 44%),
  inset: (x: 5pt, y: 4.5pt),
  stroke: 0.4pt + rgb("#CBD5E1"),
  fill: (_, y) => if y == 0 {{ rgb("#0F766E") }} else if calc.odd(y) {{ rgb("#FFFFFF") }} else {{ rgb("#F8FAFC") }},
  align: (center, left, left, left),
  table.header(
    text(size: 7.8pt, weight: "bold", fill: white)[{}],
    text(size: 7.8pt, weight: "bold", fill: white)[{}],
    text(size: 7.8pt, weight: "bold", fill: white)[{}],
    text(size: 7.8pt, weight: "bold", fill: white)[{}],
  ),"##,
        if is_en { "Priority" } else { "우선순위" },
        if is_en { "Category" } else { "영역" },
        if is_en {
            "Remediation Item"
        } else {
            "조치 항목"
        },
        if is_en {
            "Execution Guidance (Operator Approval Required)"
        } else {
            "실행 가이드 (담당자 승인 필요)"
        },
    );

    for row in &model.remediations {
        let p_hex = match row.priority.as_str() {
            "P0" => "#B91C1C",
            "P1" => "#B45309",
            _ => "#0F766E",
        };
        let _ = writeln!(
            src,
            "  text(size: 8pt, weight: \"bold\", fill: rgb(\"{}\"))[{}], text(size: 7.8pt)[{}], text(size: 8pt, weight: \"semibold\")[{}], text(size: 7.8pt)[{}],",
            p_hex,
            typst_cell(&row.priority),
            typst_cell(&row.category),
            typst_cell(&row.title),
            typst_cell(&row.action_plan),
        );
    }
    let _ = writeln!(src, ")\n#v(6pt)");
}

fn write_site_login_captures_section(src: &mut String, model: &SecurityPdfModel, is_en: bool) {
    if model.site_captures.is_empty() {
        let msg = if is_en {
            "Not measured yet: run 'Scan & Capture Login Screens' in Operational Reports (Section 08) to capture the login pages of the sites found in the inventory and embed the screenshots here."
        } else {
            "아직 캡처가 실행되지 않았습니다. 운영 보고서 화면(섹션 08)에서 '지금 로그인 화면 스캔 · 캡처'를 실행하면 인벤토리에서 찾은 사이트의 로그인 화면 스크린샷과 정상/문제 판정이 여기에 들어갑니다."
        };
        let _ = writeln!(
            src,
            "#block(width: 100%, fill: rgb(\"#F8FAFC\"), stroke: 0.6pt + rgb(\"#CBD5E1\"), inset: 10pt, radius: 3pt)[#text(size: 8.5pt, fill: rgb(\"#475569\"))[{}]]\n#v(6pt)",
            typst_cell(msg)
        );
        return;
    }

    let healthy_cnt = model
        .site_captures
        .iter()
        .filter(|s| s.status == "healthy")
        .count();
    let issue_cnt = model
        .site_captures
        .iter()
        .filter(|s| s.status == "issue")
        .count();
    let warn_cnt = model
        .site_captures
        .iter()
        .filter(|s| s.status == "warning")
        .count();

    let summary_line = if is_en {
        format!(
            "Inspected {} login surfaces: {} Healthy · {} Issue Detected · {} Needs Attention",
            model.site_captures.len(),
            healthy_cnt,
            issue_cnt,
            warn_cnt
        )
    } else {
        format!(
            "총 {}개 로그인 화면 점검 완료: 정상 {}건 · 문제 감지 {}건 · 주의 필요 {}건",
            model.site_captures.len(),
            healthy_cnt,
            issue_cnt,
            warn_cnt
        )
    };
    let _ = writeln!(
        src,
        "#block(width: 100%, fill: rgb(\"#F8FAFC\"), stroke: 0.5pt + rgb(\"#CBD5E1\"), inset: (x: 9pt, y: 6pt), radius: 2pt)[#text(size: 8.5pt, weight: \"semibold\", fill: rgb(\"#0F172A\"))[{}]]\n#v(6pt)",
        typst_cell(&summary_line)
    );

    for site in &model.site_captures {
        let (badge_bg, badge_stroke, badge_fg) = match site.status.as_str() {
            "healthy" => ("#F0FDF4", "#86EFAC", "#166534"),
            "warning" => ("#FFFBEB", "#FCD34D", "#92400E"),
            _ => ("#FEF2F2", "#FCA5A5", "#991B1B"),
        };
        let badge_text = format!("{} · {}/100", site.status_label, site.health_score);
        let meta_line = if is_en {
            format!(
                "Host: {}  |  Resource: {}  |  HTTP {}  |  {}ms  |  Headers {}",
                site.display_host,
                site.resource_type,
                site.http_status,
                site.latency_ms,
                site.headers_summary
            )
        } else {
            format!(
                "호스트: {}  |  유형: {}  |  HTTP {}  |  {}ms  |  보안 헤더 {}",
                site.display_host,
                site.resource_type,
                site.http_status,
                site.latency_ms,
                site.headers_summary
            )
        };

        let left_cell = if let Some(asset_path) = &site.screenshot_asset_path {
            format!(
                "block(width: 100%, stroke: 0.6pt + rgb(\"#CBD5E1\"), radius: 2pt, clip: true)[#image(\"{}\", width: 100%)]",
                typst_str_lit(asset_path)
            )
        } else {
            let empty_msg = if is_en {
                "Screenshot not captured in this environment"
            } else {
                "현재 환경에서 스크린샷이 캡처되지 않았습니다"
            };
            format!(
                "block(width: 100%, fill: rgb(\"#F8FAFC\"), stroke: 0.6pt + rgb(\"#CBD5E1\"), inset: 14pt, radius: 2pt)[#text(size: 8pt, fill: rgb(\"#64748B\"))[{}]]",
                typst_cell(empty_msg)
            )
        };

        let mut findings_block = String::new();
        if site.findings.is_empty() {
            let ok_note = if is_en {
                "All evaluated HTTP availability, SSO, and security header checks passed."
            } else {
                "HTTP 가용성, SSO 인증 구성 및 보안 헤더 점검 항목을 모두 충족했습니다."
            };
            let _ = writeln!(
                findings_block,
                "#text(size: 7.8pt, fill: rgb(\"#166534\"))[{}]",
                typst_cell(ok_note)
            );
        } else {
            for f in site.findings.iter().take(5) {
                let _ = writeln!(
                    findings_block,
                    "- #text(size: 7.7pt, fill: rgb(\"#334155\"))[{}]",
                    typst_cell(f)
                );
            }
        }

        let digest_line = if site.screenshot_sha256.is_empty() {
            format!("Captured UTC: {}", site.captured_at_utc)
        } else {
            let short_sha: String = site.screenshot_sha256.chars().take(23).collect();
            format!("{}  |  UTC {}", short_sha, site.captured_at_utc)
        };

        let _ = writeln!(
            src,
            r##"#block(
  width: 100%,
  breakable: false,
  fill: rgb("#FFFFFF"),
  stroke: 0.6pt + rgb("#CBD5E1"),
  inset: 8pt,
  radius: 3pt,
  [
    #grid(
      columns: (43%, 1fr),
      gutter: 10pt,
      align: (left + top, left + top),
      {left_cell},
      [
        #grid(
          columns: (1fr, auto),
          gutter: 6pt,
          align: (left + horizon, right + horizon),
          text(size: 9.5pt, weight: "bold", fill: rgb("#0F172A"))[{title}],
          block(
            fill: rgb("{badge_bg}"),
            stroke: 0.6pt + rgb("{badge_stroke}"),
            inset: (x: 6pt, y: 2.5pt),
            radius: 2pt,
            text(size: 7.6pt, weight: "bold", fill: rgb("{badge_fg}"))[{badge_text}]
          )
        )
        #v(3pt)
        #text(font: "JetBrains Mono", size: 7.0pt, fill: rgb("#475569"))[{meta_line}]
        #v(4pt)
        #text(size: 8.1pt, weight: "semibold", fill: rgb("#0F172A"))[{verdict}]
        #v(3pt)
        {findings_block}
        #v(4pt)
        #text(font: "JetBrains Mono", size: 6.8pt, fill: rgb("#64748B"))[{digest_line}]
      ]
    )
  ]
)
#v(6pt)"##,
            left_cell = left_cell,
            title = typst_cell(&site.display_name),
            badge_bg = badge_bg,
            badge_stroke = badge_stroke,
            badge_fg = badge_fg,
            badge_text = typst_cell(&badge_text),
            meta_line = typst_cell(&meta_line),
            verdict = typst_cell(&site.verdict),
            findings_block = findings_block,
            digest_line = typst_cell(&digest_line),
        );
    }
}

fn write_recent_events_table(src: &mut String, model: &SecurityPdfModel, is_en: bool) {
    let _ = writeln!(
        src,
        r##"#table(
  columns: (17%, 12%, 9%, 18%, 16%, 28%),
  inset: (x: 4.5pt, y: 4pt),
  stroke: 0.4pt + rgb("#CBD5E1"),
  fill: (_, y) => if y == 0 {{ rgb("#0F172A") }} else if calc.odd(y) {{ rgb("#FFFFFF") }} else {{ rgb("#F8FAFC") }},
  align: (left, left, center, left, left, left),
  table.header(
    text(size: 7.4pt, weight: "bold", fill: white)[{}],
    text(size: 7.4pt, weight: "bold", fill: white)[{}],
    text(size: 7.4pt, weight: "bold", fill: white)[{}],
    text(size: 7.4pt, weight: "bold", fill: white)[{}],
    text(size: 7.4pt, weight: "bold", fill: white)[{}],
    text(size: 7.4pt, weight: "bold", fill: white)[{}],
  ),"##,
        if is_en {
            "Timestamp (UTC)"
        } else {
            "시각 (UTC)"
        },
        if is_en { "Plane" } else { "평면" },
        if is_en { "Severity" } else { "심각도" },
        if is_en {
            "Category"
        } else {
            "탐지 카테고리"
        },
        if is_en {
            "Actor HMAC"
        } else {
            "액터 가명 ID"
        },
        if is_en { "Detail" } else { "상세 내용" },
    );

    if model.recent_events.is_empty() {
        let msg = if model.entra_measured {
            if is_en {
                "No individual Entra anomaly timeline rows were attached to this snapshot."
            } else {
                "본 스냅샷에 개별 Entra 이상 타임라인 행이 첨부되지 않았습니다."
            }
        } else if is_en {
            "Not measured: Entra sign-in and audit log streams were not collected."
        } else {
            "미수집: Entra 로그인 및 감사 로그 스트림이 수집되지 않았습니다."
        };
        let _ = writeln!(
            src,
            "  table.cell(colspan: 6)[#text(size: 8pt, fill: rgb(\"#475569\"))[{}]],",
            typst_cell(msg)
        );
    } else {
        for ev in model.recent_events.iter().take(30) {
            let _ = writeln!(
                src,
                "  text(font: \"JetBrains Mono\", size: 7.1pt)[{}], text(size: 7.4pt)[{}], text(size: 7.4pt, weight: \"bold\", fill: rgb(\"{}\"))[{}], text(size: 7.4pt)[{}], text(font: \"JetBrains Mono\", size: 7.2pt)[{}], text(size: 7.4pt)[{}],",
                typst_cell(&fmt_iso_clean(&ev.timestamp_utc)),
                typst_cell(&localize_plane(&ev.plane, is_en)),
                severity_hex(&ev.severity),
                typst_cell(localize_severity(&ev.severity, is_en)),
                typst_cell(&localize_category(&ev.category, is_en)),
                typst_cell(&ev.actor_hmac),
                typst_cell(&ev.detail),
            );
        }
    }
    let _ = writeln!(src, ")\n#v(6pt)");
}

fn write_glossary_table(src: &mut String, is_en: bool) {
    let entries: &[(&str, &str)] = if is_en {
        &[
            (
                "Entra 50126",
                "Invalid username or password. Multi-actor bursts indicate password spray or credential stuffing.",
            ),
            (
                "Entra 50053",
                "Smart Lockout triggered by repeated failed sign-in attempts.",
            ),
            (
                "Entra 50076",
                "MFA challenge required due to policy or risk signal. Rapid repeats can indicate MFA fatigue.",
            ),
            (
                "Entra 7000215",
                "Invalid client secret for a Service Principal. Check secret expiry, rotation drift, or misuse.",
            ),
            (
                "Tier 1: Confirmed Vulnerability (CVE/KEV)",
                "Strictly reserved for registered CVE or CISA KEV vulnerabilities verified against package/image catalogs.",
            ),
            (
                "Tier 2: Exposure & Attack-Path Risk",
                "Public network exposure, privilege chaining, and misconfiguration risks distinct from registered CVEs.",
            ),
            (
                "Tier 3: Pre-Check Signals",
                "Preventive operational hygiene and configuration review signals for proactive hardening.",
            ),
        ]
    } else {
        &[
            (
                "Entra 50126",
                "잘못된 사용자 이름 또는 비밀번호 오류입니다. 다수 계정 대상 집중 발생 시 패스워드 스프레이 신호로 분류합니다.",
            ),
            (
                "Entra 50053",
                "반복된 로그인 실패로 스마트 잠금이 발동된 상태입니다.",
            ),
            (
                "Entra 50076",
                "조건부 액세스 또는 위험 신호로 다단계 인증(MFA)이 요구된 이벤트입니다. 단시간 반복 시 MFA 피로 공격을 점검합니다.",
            ),
            (
                "Entra 7000215",
                "서비스 주체(SP)에 유효하지 않은 클라이언트 시크릿이 전달된 오류입니다. 만료, 교체 누락 또는 유출 키 사용을 확인합니다.",
            ),
            (
                "① 확인된 취약점 (CVE·KEV)",
                "공식 등록 CVE 또는 CISA KEV 목록과 대조 확인된 취약점에만 한정하여 사용합니다.",
            ),
            (
                "② 노출 · 연계 위험",
                "외부 네트워크 노출, 권한 상승 연계 경로 등 설정·구조 기반 위험으로 등록 CVE와 분리 관리합니다.",
            ),
            (
                "③ 사전 점검 신호",
                "사전 보안 강화 및 운영 위생 점검을 위한 예방적 권장 사항 신호입니다.",
            ),
        ]
    };

    let _ = writeln!(
        src,
        r##"#table(
  columns: (28%, 72%),
  inset: (x: 5pt, y: 4.5pt),
  stroke: 0.4pt + rgb("#CBD5E1"),
  fill: (_, y) => if y == 0 {{ rgb("#1E293B") }} else if calc.odd(y) {{ rgb("#FFFFFF") }} else {{ rgb("#F8FAFC") }},
  table.header(
    text(size: 7.8pt, weight: "bold", fill: white)[{}],
    text(size: 7.8pt, weight: "bold", fill: white)[{}],
  ),"##,
        if is_en {
            "Term / Code"
        } else {
            "용어 · 코드"
        },
        if is_en {
            "Definition & Operational Meaning"
        } else {
            "정의 및 운영 해석"
        },
    );

    for (term, desc) in entries {
        let _ = writeln!(
            src,
            "  text(size: 8pt, weight: \"semibold\")[{}], text(size: 7.8pt)[{}],",
            typst_cell(term),
            typst_cell(desc),
        );
    }
    let _ = writeln!(src, ")\n#v(6pt)");
}

fn write_provenance_section(
    src: &mut String,
    model: &SecurityPdfModel,
    hash_display: &str,
    is_en: bool,
) {
    let sources_text = if model.data_sources.is_empty() {
        if is_en {
            String::from(
                "FDAI Security Posture Snapshot, Entra ID Sign-in & Directory Audit Forensics",
            )
        } else {
            String::from("FDAI 보안 태세 스냅샷, Entra ID 로그인 · 디렉터리 감사 포렌식")
        }
    } else {
        model.data_sources.join(", ")
    };

    let unobserved_text = if model.unobserved_sources.is_empty() {
        if is_en {
            String::from("None (all configured telemetry streams measured in this window)")
        } else {
            String::from("없음 (본 조회 구간에 구성된 보안 데이터 소스가 모두 실측됨)")
        }
    } else {
        model.unobserved_sources.join("; ")
    };

    let _ = writeln!(
        src,
        r##"#block(
  width: 100%,
  fill: rgb("#F8FAFC"),
  stroke: 0.6pt + rgb("#94A3B8"),
  inset: 9pt,
  radius: 2pt,
  [
    #grid(
      columns: (28%, 72%),
      column-gutter: 8pt,
      row-gutter: 5pt,
      text(size: 8pt, weight: "bold", fill: rgb("#0F172A"))[{}],
      text(size: 8pt, fill: rgb("#334155"))[{}],
      text(size: 8pt, weight: "bold", fill: rgb("#0F172A"))[{}],
      text(size: 8pt, fill: rgb("#B45309"))[{}],
      text(size: 8pt, weight: "bold", fill: rgb("#0F172A"))[{}],
      text(size: 8pt, fill: rgb("#0F766E"))[{}],
      text(size: 8pt, weight: "bold", fill: rgb("#0F172A"))[{}],
      text(font: "JetBrains Mono", size: 7.6pt, fill: rgb("#0F172A"))[{}],
    )
  ]
)"##,
        if is_en {
            "Observed Data Sources"
        } else {
            "관측 데이터 소스"
        },
        typst_cell(&sources_text),
        if is_en {
            "Unobserved Sources (Honest Disclosure)"
        } else {
            "미수집 소스 (정직 명시)"
        },
        typst_cell(&unobserved_text),
        if is_en {
            "Authority & Privacy Boundary"
        } else {
            "권한 · 개인정보 경계"
        },
        typst_cell(if is_en {
            "Read-Only Advisory Report · Zero-PII HMAC Pseudonymized · Execution Authority: None"
        } else {
            "읽기 전용 자문 보고서 · Zero-PII HMAC 가명화 적용 · 실행 권한 없음"
        }),
        if is_en {
            "Content Verification Digest"
        } else {
            "콘텐츠 무결성 해시"
        },
        typst_cell(hash_display),
    );
}


mod model_and_charts;
use model_and_charts::{
    build_cover_verdict, build_svg_entra_daily_trend, build_svg_risk_tiers,
    build_svg_security_categories, extract_pdf_model, fmt_iso_clean, fmt_u64,
    localize_category, localize_plane, localize_severity, opt_num_label, severity_hex,
    tier_label_pdf,
};
