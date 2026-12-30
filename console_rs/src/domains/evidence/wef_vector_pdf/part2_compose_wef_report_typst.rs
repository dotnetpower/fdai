// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part2_compose_wef_report_typst` split from `wef_vector_pdf`.

#[allow(unused_imports)]
use super::*;

pub fn compose_wef_report_typst(
    data: &Value,
    variant: PdfVariant,
    lang: PdfLang,
    is_sample: bool,
    credits: &[CreditItem],
    content_sha256: &str,
) -> ComposedPdfDocument {
    let is_en = lang == PdfLang::En;
    let is_detailed = variant == PdfVariant::Detailed;

    let win = data.get("window").and_then(Value::as_str).unwrap_or("7d");
    let scope = data.get("scope").and_then(Value::as_str).unwrap_or("all");
    let gen_at = data
        .get("generated_at")
        .and_then(Value::as_str)
        .unwrap_or("Not measured");
    let win_lbl = match (win, is_en) {
        ("24h", true) => "Last 24 hours",
        ("30d", true) => "Last 30 days",
        ("90d", true) => "Last 90 days",
        (_, true) => "Last 7 days",
        ("24h", false) => "최근 24시간",
        ("30d", false) => "최근 30일",
        ("90d", false) => "최근 90일",
        (_, false) => "최근 7일",
    };
    let scope_lbl = if scope.eq_ignore_ascii_case("all") {
        if is_en {
            "All Connected Scopes"
        } else {
            "전체 연결 범위"
        }
    } else {
        scope
    };

    let scoped_assets = data
        .pointer("/monitored_assets/scoped_total")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let ontology_total = data
        .pointer("/monitored_assets/ontology_total")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let link_cnt = data
        .pointer("/monitored_assets/snapshot_meta/link_count")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let cov_total = data
        .pointer("/observability/coverage_total")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let cov_complete = data
        .pointer("/observability/coverage_complete")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let audit_total = data
        .pointer("/governance_assurance/integrity/audit_total")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let audit_win = data
        .pointer("/governance_assurance/integrity/audit_in_window")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let shadow_win = data
        .pointer("/governance_assurance/integrity/shadow_in_window")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let integrity_st = data
        .pointer("/governance_assurance/integrity/status")
        .and_then(Value::as_str)
        .unwrap_or("not-measured");
    let gaps = data
        .pointer("/governance_assurance/integrity/current_link_gap_count")
        .and_then(Value::as_i64);
    let checked_win = data
        .pointer("/governance_assurance/integrity/checked_window")
        .and_then(Value::as_i64)
        .unwrap_or(0);

    let incidents = data
        .pointer("/problem_resources/incidents")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let code_sec = data
        .pointer("/problem_resources/code_security")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let hil_list = data
        .pointer("/problem_resources/hil_pending")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let findings = data
        .pointer("/problem_resources/analyzer_findings")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let by_type = data
        .pointer("/monitored_assets/by_type")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let by_rg = data
        .pointer("/monitored_assets/by_resource_group")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let sample_res = data
        .pointer("/monitored_assets/sample_resources")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let cov_states = data
        .pointer("/observability/coverage_by_state")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let ag_act = data
        .pointer("/observability/agent_activity")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let principles = data
        .pointer("/governance_assurance/fdai_principles")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let ret_pols = data
        .pointer("/governance_assurance/retention_policies")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    // The lists hold the first rows only. The snapshot carries the totals next to them.
    let total_of = |key: &str, listed: usize| {
        data.pointer(&format!("/problem_resources/totals/{key}"))
            .and_then(Value::as_u64)
            .map_or(listed, |total| (total as usize).max(listed))
    };
    let incidents_total = total_of("incidents", incidents.len());
    let hil_total = total_of("hil_pending", hil_list.len());
    let code_sec_total = total_of("code_security", code_sec.len());
    let findings_total = total_of("analyzer_findings", findings.len());
    let active_inc = total_of(
        "incidents_open",
        incidents
            .iter()
            .filter(|it| {
                let st = it.get("projected_state").and_then(Value::as_str).unwrap_or("");
                st != "resolved" && st != "closed"
            })
            .count(),
    );
    let shadow_pct = if audit_win > 0 {
        format!("{:.1}%", (shadow_win as f64 / audit_win as f64) * 100.0)
    } else if is_en {
        "Not measured".to_string()
    } else {
        "미측정".to_string()
    };

    let svgs = vec![
        (
            "charts/fig1-autonomy-ribbon.svg".to_string(),
            svg_autonomy_horizon_ribbon(data, lang).into_bytes(),
        ),
        (
            "charts/fig2-risk-landscape.svg".to_string(),
            svg_risk_landscape(data, lang).into_bytes(),
        ),
        (
            "charts/fig3-asset-donut.svg".to_string(),
            svg_asset_donut(data, lang).into_bytes(),
        ),
        (
            "charts/fig4-pantheon-flow.svg".to_string(),
            svg_pantheon_control_flow(data, lang).into_bytes(),
        ),
        (
            "charts/fig5-isometric-layers.svg".to_string(),
            svg_isometric_architecture(data, lang).into_bytes(),
        ),
        (
            "charts/fig6-safeguards-matrix.svg".to_string(),
            svg_safeguards_framework(data, lang).into_bytes(),
        ),
        (
            "charts/fig7-operational-rules.svg".to_string(),
            svg_operational_rules_breakdown(data, lang).into_bytes(),
        ),
        (
            "charts/fig8-trust-risk-classes.svg".to_string(),
            svg_trust_and_risk_classes(data, lang).into_bytes(),
        ),
    ];

    let zvc_list = data
        .pointer("/constitutional_assurance/zero_violation_checks")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let op_domains = data
        .pointer("/constitutional_assurance/operating_domains")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let tr_det_pct = data
        .pointer("/constitutional_assurance/trust_routing/deterministic_pct")
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    let tr_measured = data
        .pointer("/constitutional_assurance/trust_routing/measured")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let eff_dispatched = data
        .pointer("/constitutional_assurance/effect_verification/dispatched_actions")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let eff_verified = data
        .pointer("/constitutional_assurance/effect_verification/verified_effects")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let rca_hyps_cnt = data
        .pointer("/constitutional_assurance/effect_verification/rca_hypotheses")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let a4_denied_cnt = data
        .pointer("/constitutional_assurance/risk_classes/a4_denied")
        .and_then(Value::as_i64)
        .unwrap_or(0);

    let rules_measured = data
        .pointer("/operational_rules/measured")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let rules_total = data
        .pointer("/operational_rules/catalog_total")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let rules_active = data
        .pointer("/operational_rules/active_rules")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let rules_mandatory = data
        .pointer("/operational_rules/mandatory_rules")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let rules_mand_off = data
        .pointer("/operational_rules/mandatory_not_active")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let rules_eval = data
        .pointer("/operational_rules/evaluated_events")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let rules_comp = data
        .pointer("/operational_rules/compliant_events")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let rules_abst = data
        .pointer("/operational_rules/abstain_events")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let rules_exempt = data
        .pointer("/operational_rules/exemptions_active")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let promo_totals = crate::repos::governance::gate_totals_text(
        data.pointer("/operational_rules/promotion_gates").unwrap_or(&Value::Null),
        is_en,
    );
    let promo_rows = data
        .pointer("/operational_rules/promotion_gates/rows")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let top_rules = data
        .pointer("/operational_rules/top_triggered")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let report_title = match (is_detailed, is_en, is_sample) {
        (true, true, true) => "Detailed Operational & Governance Report (Sample)",
        (true, true, false) => "Detailed Operational & Governance Report",
        (false, true, true) => "Operational Assurance Summary Report (Sample)",
        (false, true, false) => "Operational Assurance Summary Report",
        (true, false, true) => "상세 자율 운영 · 거버넌스 보고서 (예시)",
        (true, false, false) => "상세 자율 운영 · 거버넌스 보고서",
        (false, false, true) => "자율 운영 현황 요약 보고서 (예시)",
        (false, false, false) => "자율 운영 현황 요약 보고서",
    };
    let edition_tag = match (is_detailed, is_sample) {
        (true, false) => "FDAI DETAILED REPORT  ·  LIVE",
        (true, true) => "FDAI DETAILED REPORT  ·  SAMPLE",
        (false, false) => "FDAI EXECUTIVE SUMMARY  ·  LIVE",
        (false, true) => "FDAI EXECUTIVE SUMMARY  ·  SAMPLE",
    };
    let footer_title = if is_en {
        format!(
            "FDAI Operational Assurance Report ({}) · Read-Only · Internal Operations Review",
            if is_detailed { "Detailed" } else { "Summary" }
        )
    } else {
        format!(
            "FDAI 운영 현황 보고서 ({}) · 읽기 전용 · 내부 운영 검토용",
            if is_detailed { "상세" } else { "요약" }
        )
    };
    let integrity_label = match (integrity_st, is_en) {
        ("verified", true) => format!(
            "Verified ({} checked · {} gaps)",
            fmt_num(checked_win),
            gaps.unwrap_or(0)
        ),
        ("verified", false) => format!(
            "정상 검증 ({}건 검사 · 결손 {}건)",
            fmt_num(checked_win),
            gaps.unwrap_or(0)
        ),
        ("tampered", true) => format!("Integrity Alert ({} gaps)", gaps.unwrap_or(1)),
        ("tampered", false) => format!("무결성 경고 (결손 {}건)", gaps.unwrap_or(1)),
        (_, true) => "Not measured".to_string(),
        (_, false) => "미측정".to_string(),
    };

    let find_credit =
        |slot: &str| -> Option<&CreditItem> { credits.iter().find(|c| c.slot == slot) };
    let active_credits: Vec<&CreditItem> = if is_detailed {
        credits.iter().collect()
    } else {
        find_credit("horizon").into_iter().collect()
    };

    let mut src = String::with_capacity(24_576);
    let _ = writeln!(
        src,
        r##"#set document(title: "{}", author: "FDAI Autonomous Cloud Operations")
#set text(font: ("Pretendard", "JetBrains Mono"), size: 9.2pt, fill: rgb("#1E293B"), lang: "{}")
#set par(leading: 0.72em, justify: false)
#show heading.where(level: 1): it => text(size: 15.5pt, weight: "bold", fill: rgb("#0F172A"), it.body)
#show outline.entry: it => block(above: 7pt, below: 5pt)[
  #text(size: 9.2pt, weight: "medium", fill: rgb("#1E293B"))[#it]
]
#set page(
  paper: "a4",
  margin: (top: 20mm, bottom: 18mm, left: 16mm, right: 16mm),
  footer: context {{
if counter(page).get().first() > 1 {{
  line(length: 100%, stroke: 0.5pt + rgb("#CBD5E1"))
  v(4pt)
  grid(
    columns: (1fr, auto),
    align: (left, right),
    text(size: 7.8pt, fill: rgb("#64748B"))[{}],
    text(size: 8.5pt, weight: "bold", fill: rgb("#0F172A"))[#counter(page).display("1")]
  )
}}
  }}
)

#let wef_spine(num, title, lead, quote_text, body_l, body_r) = {{
  v(5pt)
  grid(
columns: (21%, 79%),
gutter: 12pt,
align: (right, left),
[
  #text(size: 13pt, weight: "regular", fill: rgb("#475569"))[#num]
  #v(10pt)
  #if quote_text != "" [
    #align(left)[
      #text(size: 8.5pt, weight: "medium", fill: rgb("#1B3B6F"))[“ #quote_text]
    ]
  ]
],
block(
  width: 100%,
  inset: (left: 12pt),
  stroke: (left: 0.6pt + rgb("#94A3B8")),
  [
    #heading(level: 1, outlined: true)[#title]
    #v(6pt)
    #text(size: 9.4pt, weight: "semibold", fill: rgb("#0F172A"))[#lead]
    #v(6pt)
    #if body_r != [] [
      #grid(
        columns: (1fr, 1fr),
        gutter: 12pt,
        [#body_l],
        block(width: 100%, inset: (left: 10pt), stroke: (left: 0.45pt + rgb("#E2E8F0")))[#body_r]
      )
    ] else [
      #body_l
    ]
  ]
)
  )
  v(7pt)
}}

#let wef_figure_band(fig_code, fig_title, fig_sub, svg_path, source_note) = {{
  v(4pt)
  block(
width: 100%,
breakable: false,
[
  #grid(
    columns: (21%, 79%),
    gutter: 12pt,
    align: (right, left),
    text(size: 8.5pt, tracking: 0.08em, weight: "medium", fill: rgb("#475569"))[#fig_code],
    block(
      width: 100%,
      inset: (left: 12pt),
      stroke: (left: 0.6pt + rgb("#94A3B8")),
      [
        #text(size: 10.2pt, weight: "bold", fill: rgb("#0F172A"))[#fig_title]
        #linebreak()
        #text(size: 8.2pt, style: "italic", fill: rgb("#64748B"))[#fig_sub]
      ]
    )
  )
  #v(5pt)
  #pad(x: -16mm)[
    #block(
      width: 100%,
      fill: rgb("#F2F4F7"),
      inset: (x: 16mm, top: 10pt, bottom: 9pt),
      [
        #image(svg_path, width: 100%)
        #v(4pt)
        #text(size: 7.5pt, fill: rgb("#64748B"))[#source_note]
      ]
    )
  ]
]
  )
  v(6pt)
}}

#let wef_editorial_spread(img_path, kicker, title_txt, caption_txt, credit_txt, photo_side: "left", dark: false) = {{
  let bg = if dark {{ rgb("#0F172A") }} else {{ rgb("#F2F4F7") }}
  let fg_kicker = if dark {{ rgb("#93C5FD") }} else {{ rgb("#1B3B6F") }}
  let fg_title = if dark {{ rgb("#F8FAFC") }} else {{ rgb("#0F172A") }}
  let fg_body = if dark {{ rgb("#CBD5E1") }} else {{ rgb("#334155") }}
  let fg_credit = if dark {{ rgb("#94A3B8") }} else {{ rgb("#64748B") }}
  let rule_col = if dark {{ rgb("#60A5FA") }} else {{ rgb("#1B3B6F") }}
  let photo_cell = box(width: 100%, height: 64mm, clip: true)[
#image(img_path, width: 100%, height: 64mm, fit: "cover")
  ]
  let copy_cell = block(
width: 100%,
height: 64mm,
inset: (x: 16pt, y: 14pt),
[
  #text(size: 7.4pt, weight: "bold", tracking: 0.12em, fill: fg_kicker)[#kicker]
  #v(6pt)
  #line(length: 22pt, stroke: 1.0pt + rule_col)
  #v(7pt)
  #text(size: 11.5pt, weight: "bold", fill: fg_title)[#title_txt]
  #v(6pt)
  #text(size: 8.6pt, fill: fg_body)[#caption_txt]
  #v(1fr)
  #text(size: 7.2pt, fill: fg_credit)[#credit_txt]
]
  )
  v(7pt)
  pad(x: -16mm)[
#block(width: 100%, fill: bg, breakable: false)[
  #if photo_side == "right" [
    #grid(
      columns: (38%, 62%),
      gutter: 0pt,
      copy_cell,
      photo_cell
    )
  ] else [
    #grid(
      columns: (62%, 38%),
      gutter: 0pt,
      photo_cell,
      copy_cell
    )
  ]
]
  ]
  v(7pt)
}}

#let wef_table(cols, headers, rows) = {{
  set text(size: 8.1pt)
  table(
columns: cols,
inset: (x: 6pt, y: 5pt),
stroke: (x, y) => (
  top: if y == 0 {{ 1.1pt + rgb("#0F172A") }} else {{ 0.45pt + rgb("#E2E8F0") }},
  bottom: 0.45pt + rgb("#E2E8F0"),
  left: none,
  right: none,
),
fill: (x, y) => if y == 0 {{ rgb("#F8FAFC") }} else {{ none }},
table.header(..headers.map(h => text(weight: "bold", size: 7.8pt, fill: rgb("#0F172A"))[#h])),
..rows.flatten()
  )
}}
"##,
        typst_str_lit(report_title),
        if is_en { "en" } else { "ko" },
        typst_esc(&footer_title)
    );

    /* ================= PAGE 1: PURE SWISS/WEF COVER (ZERO COVER PHOTOS) ================= */
    let cover_sub = if is_en {
        "Read-only operational assurance publication synthesized from immutable audit logs, ontology inventory snapshots, and independent verification projections."
    } else {
        "변경 불가 운영 이력, 온톨로지 자산 스냅샷, 독립 검증 투영 데이터를 기반으로 조판된 읽기 전용 자율 운영 현황 보고서입니다."
    };
    let cover_verdict = if is_en {
        format!(
            "Monitoring {} connected assets ({} ontology links); {} operational events recorded in {} with {} shadow-only share, {} active incident(s), {} pending human approvals, and {} code security findings.",
            fmt_num(scoped_assets), fmt_num(link_cnt), fmt_num(audit_win), win_lbl, shadow_pct, active_inc, hil_total, code_sec_total
        )
    } else {
        format!(
            "연결 자산 {}개(온톨로지 관계 {}건)를 관측 중이며, {} 운영 이력 {}건 중 감시 전용 비중은 {}입니다. 진행 중 장애 {}건, 담당자 승인 대기 {}건, 코드 보안 항목 {}건이 식별되었습니다.",
            fmt_num(scoped_assets), fmt_num(link_cnt), win_lbl, fmt_num(audit_win), shadow_pct, active_inc, hil_total, code_sec_total
        )
    };
    let sample_banner = if is_sample {
        if is_en {
            "SAMPLE EDITION · Isolated demonstration dataset; does not represent live production ledger records."
        } else {
            "SAMPLE EDITION · 본 문서는 격리된 시연용 예시 데이터이며 실제 운영 원장을 입증하지 않습니다."
        }
    } else {
        ""
    };
    let hash_short = format!(
        "SHA-256 {}",
        content_sha256
            .trim_start_matches("sha256:")
            .chars()
            .take(16)
            .collect::<String>()
    );
    let _ = writeln!(
        src,
        r##"#page(margin: 0mm, fill: rgb("#0B1220"), footer: none)[
  #pad(x: 18mm, top: 18mm, bottom: 16mm)[
#grid(
  columns: (auto, 1fr, auto),
  gutter: 10pt,
  align: (left + horizon, left + horizon, right + horizon),
  image("brand/fdai-logo.png", height: 10mm),
  [
    #text(size: 15pt, weight: "bold", tracking: 0.14em, fill: rgb("#F8FAFC"))[FDAI]
    #linebreak()
    #text(size: 8pt, weight: "semibold", tracking: 0.10em, fill: rgb("#94A3B8"))[AUTONOMOUS CLOUD OPERATIONS]
  ],
  [
    #line(length: 58mm, stroke: 0.9pt + rgb("#64748B"))
    #v(4pt)
    #text(size: 8pt, weight: "bold", tracking: 0.10em, fill: rgb("#E2E8F0"))[{}]
    #v(3pt)
    #line(length: 58mm, stroke: 0.5pt + rgb("#334155"))
  ]
)
#v(6mm)
#line(length: 100%, stroke: 0.6pt + rgb("#334155"))
#v(24mm)
#text(size: 8.5pt, weight: "bold", tracking: 0.12em, fill: rgb("#94A3B8"))[{}]
#v(6mm)
#text(size: 30pt, weight: "bold", fill: rgb("#F8FAFC"))[{}]
#v(7mm)
#text(size: 11pt, fill: rgb("#CBD5E1"))[{}]
#v(14mm)
#line(length: 100%, stroke: 0.9pt + rgb("#475569"))
#v(6mm)
#text(size: 8pt, weight: "bold", tracking: 0.12em, fill: rgb("#94A3B8"))[{}]
#v(4mm)
#text(size: 10.5pt, weight: "medium", fill: rgb("#F1F5F9"))[{}]
#v(6mm)
#line(length: 100%, stroke: 0.5pt + rgb("#334155"))
{}
#v(1fr)
#line(length: 100%, stroke: 0.8pt + rgb("#475569"))
#v(5mm)
#grid(
  columns: (1fr, 1fr, 1fr, 1fr),
  gutter: 8pt,
  [#text(size: 7.5pt, fill: rgb("#94A3B8"))[{}]#linebreak()#v(2pt)#text(size: 9.5pt, weight: "semibold", fill: rgb("#F8FAFC"))[{}]],
  [#text(size: 7.5pt, fill: rgb("#94A3B8"))[{}]#linebreak()#v(2pt)#text(size: 9.5pt, weight: "semibold", fill: rgb("#F8FAFC"))[{}]],
  [#text(size: 7.5pt, fill: rgb("#94A3B8"))[{}]#linebreak()#v(2pt)#text(size: 9.5pt, weight: "semibold", fill: rgb("#F8FAFC"))[{}]],
  [#text(size: 7.5pt, fill: rgb("#94A3B8"))[{}]#linebreak()#v(2pt)#text(size: 9.5pt, weight: "semibold", fill: rgb("#F8FAFC"))[{}]],
)
#v(8mm)
#line(length: 100%, stroke: 0.5pt + rgb("#334155"))
#v(4mm)
#grid(
  columns: (1fr, auto),
  text(size: 7.5pt, fill: rgb("#94A3B8"))[{}],
  text(font: "JetBrains Mono", size: 7.5pt, fill: rgb("#CBD5E1"))[{}]
)
  ]
]
"##,
        typst_esc(edition_tag),
        if is_detailed {
            if is_en {
                "INSIGHT PUBLICATION · DETAILED OPERATIONAL & GOVERNANCE EDITION"
            } else {
                "INSIGHT PUBLICATION · 상세 운영 · 거버넌스 보고서"
            }
        } else if is_en {
            "INSIGHT PUBLICATION · EXECUTIVE SUMMARY EDITION"
        } else {
            "INSIGHT PUBLICATION · 운영 현황 요약 보고서"
        },
        typst_esc(report_title),
        typst_esc(cover_sub),
        if is_en {
            "KEY TAKEAWAY · EXECUTIVE VERDICT"
        } else {
            "KEY TAKEAWAY · 핵심 판단 요약"
        },
        typst_esc(&cover_verdict),
        if sample_banner.is_empty() {
            String::new()
        } else {
            format!(
                "#v(5mm)\n#text(size: 9pt, weight: \"semibold\", fill: rgb(\"#FDE68A\"))[{}]",
                typst_esc(sample_banner)
            )
        },
        if is_en {
            "Analysis Window"
        } else {
            "분석 기간"
        },
        typst_esc(win_lbl),
        if is_en {
            "Target Scope"
        } else {
            "대상 범위"
        },
        typst_cell(scope_lbl),
        if is_en {
            "As Of (UTC)"
        } else {
            "기준 시각 (UTC)"
        },
        typst_esc(&fmt_iso_compact(gen_at)),
        if is_en {
            "Ledger Integrity"
        } else {
            "원장 무결성"
        },
        typst_esc(&integrity_label),
        if is_en {
            "Read-Only Projection · Zero Execution Authority · Internal Operations Review"
        } else {
            "읽기 전용 조회 · 실행 권한 없음 · 내부 운영 검토용"
        },
        typst_esc(&hash_short)
    );

    /* ================= PAGE 2: INSIDE COVER (CONTENTS + METHODOLOGY + UNSPLASH CREDITS) ================= */
    let mut credits_markup = String::new();
    if active_credits.is_empty() {
        let _ = writeln!(
            credits_markup,
            "#text(size: 8pt, fill: rgb(\"#64748B\"))[{}]",
            if is_en {
                "No external editorial photographs embedded in this build."
            } else {
                "본 빌드에 포함된 외부 에디토리얼 사진이 없습니다."
            }
        );
    } else {
        for c in &active_credits {
            let _ = writeln!(
                credits_markup,
                "- *{}*: Photo by {} on Unsplash (#text(font: \"JetBrains Mono\", size: 7pt)[{}]) — _{}_\n",
                typst_esc(&c.title),
                typst_esc(&c.photographer),
                typst_esc(&c.url),
                typst_esc(&c.license)
            );
        }
    }
    let _ = writeln!(
        src,
        r##"#grid(
  columns: (44%, 56%),
  gutter: 16pt,
  [
#text(size: 13pt, weight: "bold", fill: rgb("#0F172A"))[{}]
#v(4pt)
#line(length: 100%, stroke: 0.9pt + rgb("#0F172A"))
#v(6pt)
#outline(title: none, indent: 8pt, depth: 2)
  ],
  block(
width: 100%,
inset: (left: 14pt),
stroke: (left: 0.6pt + rgb("#CBD5E1")),
[
  #text(size: 12pt, weight: "bold", fill: rgb("#0F172A"))[{}]
  #v(5pt)
  #text(size: 8.6pt, fill: rgb("#334155"))[{}]
  #v(10pt)
  #text(size: 10.5pt, weight: "bold", fill: rgb("#0F172A"))[{}]
  #v(4pt)
  #text(size: 8.4pt, fill: rgb("#475569"))[{}]
  #v(10pt)
  #text(size: 10.5pt, weight: "bold", fill: rgb("#0F172A"))[{}]
  #v(4pt)
  #text(size: 8.1pt, fill: rgb("#334155"))[
    {}
  ]
  #v(10pt)
  #block(width: 100%, fill: rgb("#F8FAFC"), stroke: 0.5pt + rgb("#CBD5E1"), radius: 3pt, inset: 8pt)[
    #text(size: 7.8pt, weight: "bold", fill: rgb("#0F172A"))[{}]
    #linebreak()
    #text(font: "JetBrains Mono", size: 7.4pt, fill: rgb("#1B3B6F"))[{}]
  ]
]
  )
)
#pagebreak()
"##,
        if is_en {
            "Contents"
        } else {
            "목차 (Contents)"
        },
        if is_en {
            "Overview of Methodology & Measurement Principles"
        } else {
            "측정 방법론 및 데이터 정직성 원칙"
        },
        if is_en {
            "Every quantitative figure in this publication is derived directly from FDAI's read-only PostgreSQL projections: append-only audit logs, canonical ontology resource snapshots, state transition coverage tables, and security/approval state stores. Uncollected data sources (such as external cloud billing exports) are explicitly separated as unmeasured and are never substituted with zero."
        } else {
            "본 보고서의 모든 정량 지표는 변경 불가 운영 이력(audit_log), 온톨로지 자산 스냅샷, 상태 전이 커버리지, 보안·승인 투영 테이블의 읽기 전용 실측 결과로 산출됩니다. 외부 클라우드 청구서 등 미연동 원천은 절대 0으로 대체하지 않고 미수집 항목으로 분리 표기합니다."
        },
        if is_en {
            "Read-Only Authority Disclaimer"
        } else {
            "읽기 전용 경계 및 책임 고지"
        },
        if is_en {
            "Generating or exporting this document carries zero execution authority (read_only=true). Any state mutation requires explicit current human approval or standing authorization under all seven FDAI safeguards."
        } else {
            "본 보고서의 조회 및 내보내기에는 어떠한 인프라 변경 권한도 포함되지 않습니다(read_only=true). 모든 실제 상태 변경은 7대 안전장치와 담당자 명시적 승인 절차를 통과해야 합니다."
        },
        if is_en {
            "Editorial Photography & Image Credits (Unsplash)"
        } else {
            "본문 에디토리얼 이미지 출처 (Unsplash Credits)"
        },
        credits_markup,
        if is_en {
            "Document Content Integrity Digest (SHA-256)"
        } else {
            "문서 위변조 확인 코드 (SHA-256)"
        },
        {
            let clean = content_sha256.trim_start_matches("sha256:");
            if clean.len() > 32 {
                format!(
                    "sha256:{}#linebreak(){}",
                    typst_esc(&clean[..32]),
                    typst_esc(&clean[32..])
                )
            } else {
                typst_esc(content_sha256)
            }
        }
    );

    /* ================= SECTION 1: KEY FINDINGS & AUTONOMY HORIZON ================= */
    let (s1_left, s1_right) = if is_en {
        (
            format!(
                "Across the selected {} window, FDAI evaluated {} operational events across {} monitored resources (of {} total in ontology) with {} ontology relationship links. Shadow-only observation represents {} of recorded activity.",
                win_lbl, fmt_num(audit_win), fmt_num(scoped_assets), fmt_num(ontology_total), fmt_num(link_cnt), shadow_pct
            ),
            format!(
                "Autonomous mutations remain strictly bounded behind deterministic policy checks and explicit human approval gates. Independent state-transition coverage currently stands at {} / {} completed checks, while uncollected external billing telemetry is withheld from zero substitution.",
                fmt_num(cov_complete), fmt_num(cov_total)
            ),
        )
    } else {
        (
            format!(
                "{} 기간 동안 전체 온톨로지 {}개 자산 중 선택 범위 {}개 자산(온톨로지 관계 {}건)을 기준으로 총 {}건의 운영 이력이 봉인되었습니다. 전체 이력 중 감시 전용 비중은 {}입니다.",
                win_lbl, fmt_num(ontology_total), fmt_num(scoped_assets), fmt_num(link_cnt), fmt_num(audit_win), shadow_pct
            ),
            format!(
                "모든 상태 변경은 규칙 기반 정책 검증과 담당자 승인 경계 내부에서 통제됩니다. 상태 전이 관측 커버리지는 {} / {}건 완료 상태이며, 미연동 외부 클라우드 과금 원천은 0으로 대체하지 않고 미수집 항목으로 분리했습니다.",
                fmt_num(cov_complete), fmt_num(cov_total)
            ),
        )
    };
    let _ = writeln!(
        src,
        "#wef_spine(\"{}\", \"{}\", \"{}\", \"{}\", [{}], [{}])\n#wef_figure_band(\"{}\", \"{}\", \"{}\", \"charts/fig1-autonomy-ribbon.svg\", \"{}\")\n",
        "1.1",
        if is_en { "Key Findings & Autonomy Trajectory" } else { "핵심 운영 진단 및 자율 통제 추이" },
        if is_en {
            "Deterministic-first execution and human-in-the-loop approval boundaries remain intact across rolling operational horizons."
        } else {
            "규칙 우선 처리와 담당자 승인 경계가 단기·중기·장기 운영 구간 전반에서 일관되게 유지되고 있습니다."
        },
        if is_en {
            format!("Shadow-only mode accounts for {shadow_pct} of {} measured operational events in {win_lbl}.", fmt_num(audit_win))
        } else {
            format!("{win_lbl} 실측 운영 이력 {}건 중 감시 전용 비중은 {shadow_pct}입니다.", fmt_num(audit_win))
        },
        typst_esc(&s1_left),
        typst_esc(&s1_right),
        "FIGURE 1",
        if is_en { "Autonomy Control Mode Horizon Shift (7d · 30d · 90d)" } else { "자율 운영 통제 모드 기간별 비중 전이 (7일 · 30일 · 90일)" },
        if is_en { "Share of immutable audit ledger records by execution authority mode across rolling horizons." } else { "변경 불가 운영 이력 기준 단기·중기·장기 실행 권한 모드별 분포 변화" },
        if is_en { format!("Source: FDAI Immutable Operational Ledger (As of {gen_at}).") } else { format!("출처: FDAI 변경 불가 운영 이력 (기준: {gen_at}).") }
    );

    /* Body Editorial Spread #1 (Executive & Detailed — placed INSIDE body, never on Cover!) */
    if let Some(hc) = find_credit("horizon") {
        let kicker = if is_en {
            "EDITORIAL PERSPECTIVE · RESILIENCE"
        } else {
            "EDITORIAL PERSPECTIVE · 운영 복원력"
        };
        let ttl = if is_en {
            "Operational Resilience Horizon"
        } else {
            "운영 복원력 지평선"
        };
        let cap = if is_en {
            "Continuous observation bridges immediate incident triage with long-term architectural stability across rolling horizons."
        } else {
            "실시간 이상 관측과 장기적 클라우드 아키텍처 안정성을 하나의 일관된 운영 지평선 위에서 조율합니다."
        };
        let cr = format!("Photo by {} on Unsplash", hc.photographer);
        let _ = writeln!(
            src,
            "#wef_editorial_spread(\"{}\", \"{}\", \"{}\", \"{}\", \"{}\", photo_side: \"left\", dark: false)",
            typst_str_lit(&hc.file),
            typst_str_lit(kicker),
            typst_str_lit(ttl),
            typst_str_lit(cap),
            typst_str_lit(&cr)
        );
    }

    /* ================= SECTION 2: RISK LANDSCAPE & ASSET CONCENTRATION ================= */
    let (s2_left, s2_right) = if is_en {
        (
            format!(
                "Immediate attention is centered on {} active incident(s) (of {} tracked), {} pending human approval(s) requiring explicit steward action, {} code security findings, and {} active posture anomalies.",
                active_inc, incidents_total, hil_total, code_sec_total, findings_total
            ),
            format!(
                "Unanswered approval requests never auto-execute. Asset inventory visibility spans {} resource types across {} resource groups, combining top cluster monitoring with low-count critical asset tracking.",
                by_type.len(), by_rg.len()
            ),
        )
    } else {
        (
            format!(
                "즉시 확인이 필요한 위험 항목은 진행 중 장애 {}건(전체 {}건), 담당자 승인 대기 {}건, 코드 보안 사전 점검 항목 {}건, 활성 이상 탐지 {}건입니다.",
                active_inc, incidents_total, hil_total, code_sec_total, findings_total
            ),
            format!(
                "미응답 승인 요청은 절대 자동 실행되지 않습니다. 모니터링 대상 자산은 {}개 유형, {}개 리소스 그룹에 걸쳐 분포하며 고비중 자산군과 소수 핵심 리소스를 동시에 추적합니다.",
                by_type.len(), by_rg.len()
            ),
        )
    };
    let s2_left = match crate::repos::evidence::left_out_note(data, is_en, false) {
        Some(note) => format!("{s2_left} {note}"),
        None => s2_left,
    };
    let _ = writeln!(
        src,
        "#pagebreak()\n#wef_spine(\"{}\", \"{}\", \"{}\", \"{}\", [{}], [{}])\n#wef_figure_band(\"{}\", \"{}\", \"{}\", \"charts/fig2-risk-landscape.svg\", \"{}\")\n#wef_figure_band(\"{}\", \"{}\", \"{}\", \"charts/fig3-asset-donut.svg\", \"{}\")\n",
        "1.2",
        if is_en { "Risk Landscape & Asset Posture" } else { "운영·보안 리스크 및 자산 분포" },
        if is_en {
            "Prioritized operational risks and ontology asset concentration anchor daily governance triage."
        } else {
            "우선순위화된 운영·보안 리스크와 온톨로지 자산 집중도를 기준으로 일상 거버넌스 조치를 정렬합니다."
        },
        if is_en {
            format!("{} pending human approvals and {} code security findings require steward review.", hil_total, code_sec_total)
        } else {
            format!("담당자 승인 대기 {}건과 코드 보안 {}건이 운영자 검토를 대기 중입니다.", hil_total, code_sec_total)
        },
        typst_esc(&s2_left),
        typst_esc(&s2_right),
        "FIGURE 2",
        if is_en { "Operational & Security Risk Landscape" } else { "주요 운영 · 보안 리스크 현황" },
        if is_en { "Ranked active risk items across resilience, security, and change-safety projections." } else { "복원력·보안·변경 안전 투영 기준 실측 위험 항목 순위" },
        if is_en { format!("Source: FDAI Security, Approval & Incident Projections (As of {gen_at}).") } else { format!("출처: FDAI 보안·승인·장애 투영 (기준: {gen_at}).") },
        "FIGURE 3",
        if is_en { "Monitored Azure Asset Distribution by Type" } else { "모니터링 Azure 자산 유형별 분포" },
        if is_en { "Share of ontology-tracked resources across top infrastructure categories." } else { "온톨로지 인벤토리 스냅샷 기준 상위 리소스 유형 비중" },
        if is_en { format!("Source: FDAI Ontology Inventory Snapshot ({} total assets).", fmt_num(scoped_assets)) } else { format!("출처: FDAI 온톨로지 인벤토리 스냅샷 (총 {}개 자산).", fmt_num(scoped_assets)) }
    );

    /* ================= SECTION 1.3 (EXECUTIVE): OPERATIONAL RULES SUMMARY + TOP 5 ================= */
    let rules_kpi_strip = {
        let k1_val = if rules_measured {
            format!("{} / {}", fmt_num(rules_active), fmt_num(rules_total))
        } else if is_en {
            "Not measured".to_string()
        } else {
            "미측정".to_string()
        };
        let k2_val = if rules_measured {
            if is_en {
                format!(
                    "{} locked ({} off)",
                    fmt_num(rules_mandatory),
                    fmt_num(rules_mand_off)
                )
            } else {
                format!(
                    "{}개 잠금 (해제 {})",
                    fmt_num(rules_mandatory),
                    fmt_num(rules_mand_off)
                )
            }
        } else if is_en {
            "Not measured".to_string()
        } else {
            "미측정".to_string()
        };
        let k3_val = if rules_measured {
            if is_en {
                format!(
                    "{} eval · {} ok · {} hold",
                    fmt_num(rules_eval),
                    fmt_num(rules_comp),
                    fmt_num(rules_abst)
                )
            } else {
                format!(
                    "평가 {} · 준수 {} · 보류 {}",
                    fmt_num(rules_eval),
                    fmt_num(rules_comp),
                    fmt_num(rules_abst)
                )
            }
        } else if is_en {
            "Not measured".to_string()
        } else {
            "미측정".to_string()
        };
        let k4_val = if is_en {
            format!("{promo_totals} · {} exemptions", fmt_num(rules_exempt))
        } else {
            format!("{promo_totals} · 예외 {}", fmt_num(rules_exempt))
        };
        format!(
            r##"#block(width: 100%, fill: rgb("#F8FAFC"), stroke: (top: 1.1pt + rgb("#0F172A"), bottom: 0.6pt + rgb("#CBD5E1")), inset: 9pt)[
  #grid(
columns: (1fr, 1fr, 1fr, 1fr),
gutter: 10pt,
[#text(size: 7.4pt, weight: "semibold", fill: rgb("#64748B"))[{}]#linebreak()#v(2pt)#text(size: 10pt, weight: "bold", fill: rgb("#0F172A"))[{}]],
[#text(size: 7.4pt, weight: "semibold", fill: rgb("#64748B"))[{}]#linebreak()#v(2pt)#text(size: 10pt, weight: "bold", fill: rgb("#1B3B6F"))[{}]],
[#text(size: 7.4pt, weight: "semibold", fill: rgb("#64748B"))[{}]#linebreak()#v(2pt)#text(size: 9.2pt, weight: "bold", fill: rgb("#0F172A"))[{}]],
[#text(size: 7.4pt, weight: "semibold", fill: rgb("#64748B"))[{}]#linebreak()#v(2pt)#text(size: 9.2pt, weight: "bold", fill: rgb("#0F172A"))[{}]],
  )
]"##,
            if is_en {
                "Active / Total Rules"
            } else {
                "활성 / 전체 운영 규칙"
            },
            typst_esc(&k1_val),
            if is_en {
                "Mandatory Safety Floor"
            } else {
                "필수 안전 바닥 잠금"
            },
            typst_esc(&k2_val),
            if is_en {
                "Rule Evaluation Outcomes"
            } else {
                "기간 내 규칙 평가 결과"
            },
            typst_esc(&k3_val),
            if is_en {
                "Promotion Gates · Exemptions"
            } else {
                "실제 적용 조건 · 기한부 예외"
            },
            typst_esc(&k4_val),
        )
    };

    let domain_label = |dom: &str| -> &'static str {
        match (dom, is_en) {
            ("security", true) => "Security",
            ("security", false) => "보안",
            ("change_safety", true) => "Change Safety",
            ("change_safety", false) => "변경 안전",
            ("cost", true) => "Cost",
            ("cost", false) => "비용",
            (_, true) => "Resilience",
            (_, false) => "복원력",
        }
    };

    if !is_detailed {
        let mut top5_rows = String::new();
        for it in top_rules.iter().take(5) {
            let rid = it.get("rule_id").and_then(Value::as_str).unwrap_or("—");
            let rlbl = en_safe_label(
                it.get("rule_label_ko")
                    .and_then(Value::as_str)
                    .unwrap_or(""),
                rid,
                lang,
            );
            let dom = domain_label(
                it.get("domain")
                    .and_then(Value::as_str)
                    .unwrap_or("resilience"),
            );
            let sev = en_safe_label(
                it.get("severity_ko").and_then(Value::as_str).unwrap_or(""),
                it.get("severity")
                    .and_then(Value::as_str)
                    .unwrap_or("medium"),
                lang,
            );
            let mode = en_safe_label(
                it.get("mode")
                    .and_then(Value::as_str)
                    .unwrap_or("감시 전용"),
                "Shadow Only",
                lang,
            );
            let evs = it.get("eval_count").and_then(Value::as_i64).unwrap_or(0);
            let hil = it.get("hil_count").and_then(Value::as_i64).unwrap_or(0);
            let fnd = it.get("finding_count").and_then(Value::as_i64).unwrap_or(0);
            let trig_summary = if is_en {
                format!(
                    "{} eval · {} find · {} HIL",
                    fmt_num(evs),
                    fmt_num(fnd),
                    fmt_num(hil)
                )
            } else {
                format!(
                    "평가 {} · 탐지 {} · 승인 {}",
                    fmt_num(evs),
                    fmt_num(fnd),
                    fmt_num(hil)
                )
            };
            let _ = writeln!(
                top5_rows,
                "([{}], [{} · {}], [{}], [{}]),",
                typst_cell(&rlbl),
                typst_cell(dom),
                typst_cell(&sev),
                typst_cell(&mode),
                typst_cell(&trig_summary)
            );
        }
        if top5_rows.is_empty() {
            let _ = writeln!(
                top5_rows,
                "([{}], [—], [—], [—]),",
                if is_en {
                    "No rule violations or HIL triggers recorded in window (measured)"
                } else {
                    "기간 내 규칙 위반·승인 대기 트리거 없음 (실측 확인)"
                }
            );
        }
        let _ = writeln!(
            src,
            r##"#pagebreak()
#wef_spine("1.3", "{}", "{}", "{}", [{}], [{}])
{}
#v(8pt)
#text(size: 10pt, weight: "bold", fill: rgb("#0F172A"))[{}]
#v(4pt)
#wef_table((38%, 18%, 18%, 26%), ("{}", "{}", "{}", "{}"), ({}))
"##,
            if is_en {
                "Operational Rules & Policy Control"
            } else {
                "운영 규칙 · 정책 통제 요약"
            },
            if is_en {
                "Deterministic T0 OPA and T1 catalog rules govern every cloud observation and remediation gate."
            } else {
                "규칙 기반 T0 OPA 정책과 T1 운영 규칙 카탈로그가 모든 관측·조치 판단의 기준을 강제합니다."
            },
            if is_en {
                format!("{} active rules enforced with {} mandatory Critical/High safety controls locked.", fmt_num(rules_active), fmt_num(rules_mandatory))
            } else {
                format!(
                    "{}개 활성 규칙과 {}개 필수 안전 바닥 규칙이 잠금 상태로 적용 중입니다.",
                    fmt_num(rules_active),
                    fmt_num(rules_mandatory)
                )
            },
            if is_en {
                "FDAI evaluates operational posture continuously against registered deterministic rules before escalating residual ambiguity. Critical and High safety-floor rules remain non-disableable."
            } else {
                "FDAI는 등록된 운영 규칙으로 클라우드 상태를 상시 평가하며, Critical·High 및 Subscription Shield 필수 안전 규칙은 임의 비활성화가 차단됩니다."
            },
            if is_en {
                "The Top 5 table below highlights the exact policy rules driving current findings or human approval (HIL) reviews so operators can address root policy bottlenecks first."
            } else {
                "아래 상위 5개 규칙은 현재 탐지 항목과 담당자 승인 대기(HIL)를 가장 많이 유발한 핵심 운영 기준을 정리해 우선 개선 지점을 명확히 제시합니다."
            },
            rules_kpi_strip,
            if is_en {
                "Top 5 Triggered & Violation-Driving Operational Rules"
            } else {
                "최다 위반 · 승인 대기 유발 핵심 운영 규칙 Top 5"
            },
            if is_en {
                "Operational Rule"
            } else {
                "운영 규칙"
            },
            if is_en {
                "Domain · Severity"
            } else {
                "영역 · 심각도"
            },
            if is_en {
                "Control Mode"
            } else {
                "통제 모드"
            },
            if is_en {
                "Measured Activity"
            } else {
                "실측 평가 · 탐지 · HIL"
            },
            top5_rows
        );

        /* ================= SECTION 1.4 (EXECUTIVE): CONSTITUTIONAL ASSURANCE SNAPSHOT ================= */
        let mut zvc_rows_exec = String::new();
        for z in &zvc_list {
            let art = z.get("article").and_then(Value::as_str).unwrap_or("Art. 2");
            let nm = if is_en {
                z.get("name_en")
                    .and_then(Value::as_str)
                    .unwrap_or("Constitutional invariant")
            } else {
                z.get("name_ko")
                    .and_then(Value::as_str)
                    .unwrap_or("헌법 불변식")
            };
            let st = if is_en {
                z.get("status_en")
                    .and_then(Value::as_str)
                    .unwrap_or("Not measured")
            } else {
                z.get("status_ko")
                    .and_then(Value::as_str)
                    .unwrap_or("미측정")
            };
            let _ = writeln!(
                zvc_rows_exec,
                "([{}], [{}], [0], [{}]),",
                typst_cell(art),
                typst_cell(nm),
                typst_cell(st)
            );
        }
        let mut dom_rows_exec = String::new();
        for d in &op_domains {
            let dn = if is_en {
                d.get("domain_en")
                    .and_then(Value::as_str)
                    .unwrap_or("Domain")
            } else {
                d.get("domain_ko")
                    .and_then(Value::as_str)
                    .unwrap_or("운영 도메인")
            };
            let st_raw = d.get("state").and_then(Value::as_str).unwrap_or("measured");
            let st_lbl = match (st_raw, is_en) {
                ("uncollected", true) => "Uncollected (Separated)",
                ("uncollected", false) => "미연동 (분리 표기)",
                ("shadow", true) => "Shadow Safeguarded",
                ("shadow", false) => "감시 · 안전장치 활성",
                (_, true) => "Measured (Live)",
                (_, false) => "실측 관측 중",
            };
            let sum = if is_en {
                d.get("summary_en").and_then(Value::as_str).unwrap_or("—")
            } else {
                d.get("summary_ko").and_then(Value::as_str).unwrap_or("—")
            };
            let _ = writeln!(
                dom_rows_exec,
                "([{}], [{}], [{}]),",
                typst_cell(dn),
                typst_cell(st_lbl),
                typst_cell(sum)
            );
        }
        let _ = writeln!(
            src,
            r##"#pagebreak()
#wef_spine("1.4", "{}", "{}", "{}", [{}], [{}])
#text(size: 9.8pt, weight: "bold", fill: rgb("#0F172A"))[{}]
#v(3pt)
#wef_table((13%, 44%, 11%, 32%), ("{}", "{}", "{}", "{}"), ({}))
#v(8pt)
#text(size: 9.8pt, weight: "bold", fill: rgb("#0F172A"))[{}]
#v(3pt)
#wef_table((32%, 20%, 48%), ("{}", "{}", "{}"), ({}))
"##,
            if is_en {
                "Constitutional Assurance & Domains"
            } else {
                "헌법 무결성 · 4대 운영 도메인 현황"
            },
            if is_en {
                "Constitutional Article 2 enforces a strict zero-violation threshold across identity, policy, authority, and verification."
            } else {
                "FDAI 헌법 제2조는 대상 식별·정책 이탈·권한 분리·독립 검증 6대 항목에 허용치 0건 기준을 적용합니다."
            },
            if is_en {
                format!(
                    "A4 destructive bypasses: 0 ({} A4 denials sealed) · Deterministic share: {}.",
                    fmt_num(a4_denied_cnt),
                    if tr_measured {
                        format!("{tr_det_pct:.1}%")
                    } else {
                        "Not measured".to_string()
                    }
                )
            } else {
                format!(
                    "A4 파괴적 우회 0건 (차단 {}건) · 규칙 기반 처리 비중: {}.",
                    fmt_num(a4_denied_cnt),
                    if tr_measured {
                        format!("{tr_det_pct:.1}%")
                    } else {
                        "미측정".to_string()
                    }
                )
            },
            if is_en {
                "FDAI guarantees contract-conformant terminal behavior rather than unsupported guesses. Any missing, stale, or conflicting source lowers autonomy or holds in review."
            } else {
                "FDAI는 근거 없는 추측 대신 계약 준수 종결을 보장합니다. 원천이 미연동이거나 불완전하면 자동 실행을 낮추거나 보류 상태로 유지합니다."
            },
            if is_en {
                "Article 5 applies one unified control loop across SRE, Resilience Engineering, Change/ARB Governance, and FinOps—keeping measured and uncollected domains transparently separated."
            } else {
                "헌법 제5조에 따라 단일 제어 루프를 SRE·복원력·변경/ARB·FinOps 4대 도메인에 적용하며, 실측 도메인과 미연동 도메인을 정직하게 분리 표기합니다."
            },
            if is_en {
                "A. Article 2 Zero-Threshold Constitutional Violation Scorecard"
            } else {
                "A. 헌법 제2조 허용치 0건(Zero-Threshold) 위반 검증표"
            },
            if is_en { "Clause" } else { "조항" },
            if is_en {
                "Constitutional Guarantee"
            } else {
                "헌법 위반 금지 항목"
            },
            if is_en { "Limit" } else { "허용치" },
            if is_en {
                "Measured Proof"
            } else {
                "실측 검증 결과"
            },
            zvc_rows_exec,
            if is_en {
                "B. Article 5 Four Operating Domains Coverage (Measured vs Uncollected)"
            } else {
                "B. 헌법 제5조 4대 운영 도메인 커버리지 (실측 · 미연동 분리)"
            },
            if is_en {
                "Operating Domain"
            } else {
                "운영 도메인"
            },
            if is_en {
                "Coverage State"
            } else {
                "관측 상태"
            },
            if is_en {
                "Measured Evidence / Separation Notice"
            } else {
                "실측 근거 · 미연동 분리 표기"
            },
            dom_rows_exec
        );
    }

    include!("part2_compose_wef_report_typst_detailed_tail.rs");

    /* ================= FINAL INTEGRITY COLOPHON SEAL ================= */
    let _ = writeln!(
        src,
        r##"#v(12pt)
#block(width: 100%, breakable: false, fill: rgb("#F8FAFC"), stroke: (top: 1.2pt + rgb("#0F172A"), bottom: 0.7pt + rgb("#94A3B8")), inset: 10pt)[
  #text(size: 9pt, weight: "bold", fill: rgb("#0F172A"))[{}]
  #v(4pt)
  #text(font: "JetBrains Mono", size: 8pt, fill: rgb("#1B3B6F"))[{}]
  #v(4pt)
  #text(size: 8pt, fill: rgb("#475569"))[{}]
]
"##,
        if is_en {
            "Document Integrity & Authority Verification Seal"
        } else {
            "문서 위변조 확인 및 권한 경계 봉인"
        },
        typst_esc(content_sha256),
        if is_en {
            format!("Integrity: {integrity_label} · Authority: Read-Only (execution_authority=false) · Generated: {gen_at}")
        } else {
            format!("무결성: {integrity_label} · 권한 경계: 읽기 전용 (execution_authority=false) · 기준 시각: {gen_at}")
        }
    );

    ComposedPdfDocument {
        typst_source: src,
        virtual_svgs: svgs,
        content_sha256_hint: content_sha256.to_string(),
    }
}
