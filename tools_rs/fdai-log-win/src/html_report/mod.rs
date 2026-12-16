//! Standalone single-file editorial HTML briefing generator for `fdai-log-win`.
//!
//! Produces a self-contained, zero-CDN, XSS-proof `.html` executive & forensic report with:
//! - Magazine-grade archival editorial layout (print-to-PDF ready)
//! - Inline SVG composite Risk Gauge (`0..100`), Ontology Causal Attack Graph,
//!   8-Stage Kill-Chain Heatmap, and Daily Volume/Severity Trend
//! - Dependency-ordered P0 -> P1 -> P2 -> P3 Remediation Playbook with interactive checkboxes
//! - Transparent Ontology FP/FN/Over-Alerting Verification & Evidence Chain-of-Custody
#![forbid(unsafe_code)]
#![deny(clippy::all)]

mod styles;
mod svg_charts;

use std::path::{Path, PathBuf};

use fdai_contracts::xlsx_workbook::WorkbookLocale;
use ring::digest::{digest, SHA256};

use crate::cli_ui::{format_bytes, format_u64_commas, DISCLAIMER_EN, DISCLAIMER_KO};
use crate::model::{BreachVerdict, MaskScope, OnPremAnalysisReport, Severity};
use crate::ontology_inference::EpistemicStatus;
use crate::rules_catalog::lookup_rule;
use crate::text_reports::write_bytes_safe;
use crate::xlsx_report::Masker;

use self::styles::EDITORIAL_CSS;
use self::svg_charts::{
    escape_xml, render_daily_trend_svg, render_killchain_heatmap_svg, render_ontology_graph_svg,
    render_risk_gauge_svg,
};

/// Options controlling standalone editorial HTML rendering.
#[derive(Clone, Debug)]
pub struct HtmlReportOptions {
    pub locale: WorkbookLocale,
    pub mask_scope: MaskScope,
    pub scope_label: Option<String>,
}

impl Default for HtmlReportOptions {
    fn default() -> Self {
        Self {
            locale: WorkbookLocale::Ko,
            mask_scope: MaskScope::None,
            scope_label: None,
        }
    }
}

fn verdict_pill_class(v: BreachVerdict) -> &'static str {
    match v {
        BreachVerdict::LikelyCompromised => "pill-crit",
        BreachVerdict::HighRiskIndicators => "pill-high",
        BreachVerdict::SuspiciousActivity => "pill-med",
        BreachVerdict::NoMajorIndicators => "pill-ok",
    }
}

fn severity_pill_class(s: Severity) -> &'static str {
    match s {
        Severity::Critical => "pill-crit",
        Severity::High => "pill-high",
        Severity::Medium => "pill-med",
        Severity::Low => "pill-accent",
    }
}

fn priority_pill_class(prio: &str) -> &'static str {
    match prio {
        "P0" | "CRITICAL" => "pill-crit",
        "P1" | "HIGH" => "pill-high",
        "P2" | "MEDIUM" => "pill-med",
        _ => "pill-ok",
    }
}

fn epistemic_pill_class(st: EpistemicStatus) -> &'static str {
    match st {
        EpistemicStatus::ConfirmedIntrusion => "pill-crit",
        EpistemicStatus::SuspectedCompromise => "pill-high",
        EpistemicStatus::DeflectedProbe => "pill-med",
        EpistemicStatus::OperationalOrBenign => "pill-ok",
    }
}

fn mask_by_kind(masker: &Masker, kind: &str, raw: &str) -> String {
    match kind {
        "IP" => masker.mask_ip(raw),
        "USER" => masker.mask_account(raw),
        "HOST" => masker.mask_host(raw),
        _ => raw.to_string(),
    }
}

/// Render a complete standalone single-file HTML editorial briefing.
#[must_use]
pub fn render_onprem_html_report(report: &OnPremAnalysisReport, opts: &HtmlReportOptions) -> String {
    let loc = opts.locale;
    let masker = Masker::new(opts.mask_scope, report.total_events_seen);
    let onto = &report.ontology_inference;
    let lang_attr = loc.pick("en", "ko");

    // Collect known sensitive entities so free-text narratives also strictly obey MaskScope.
    let mut known_ips: Vec<String> = report.ip_profiles.iter().map(|p| p.ip.clone()).collect();
    for ioc in &report.extracted_iocs {
        if ioc.ioc_type == "IP" && !known_ips.contains(&ioc.value) {
            known_ips.push(ioc.value.clone());
        }
    }
    for ep in &onto.episodes {
        if ep.pivot_mask_kind == "IP" && !known_ips.contains(&ep.pivot_token) {
            known_ips.push(ep.pivot_token.clone());
        }
    }
    let mut known_accounts: Vec<String> = report.actor_profiles.iter().map(|p| p.actor.clone()).collect();
    for ep in &onto.episodes {
        if ep.pivot_mask_kind == "USER" && !known_accounts.contains(&ep.pivot_token) {
            known_accounts.push(ep.pivot_token.clone());
        }
    }
    let known_hosts: Vec<String> = report.host_profiles.iter().map(|p| p.host.clone()).collect();
    let redact = |s: &str| masker.redact_text(s, &known_ips, &known_accounts, &known_hosts);

    let title = loc.pick(
        "FDAI On-Premises Intrusion & Ontology Diagnostic Briefing",
        "FDAI 온프레미스 보안 로그 · 온톨로지 진단 브리핑",
    );
    let lead = loc.pick(&onto.quality_summary_en, &onto.quality_summary_ko);
    let verdict_lbl = report.verdict.label(loc);
    let v_cls = verdict_pill_class(report.verdict);
    let gauge_svg = render_risk_gauge_svg(onto.overall_risk_score, loc);
    let graph_svg = render_ontology_graph_svg(&onto.nodes, &onto.edges, &masker, loc);
    let stage_svg = render_killchain_heatmap_svg(report, loc);
    let daily_svg = render_daily_trend_svg(&report.daily_buckets, loc);

    let mut html = String::with_capacity(48 * 1024);
    html.push_str(&format!(
        r##"<!DOCTYPE html>
<html lang="{lang_attr}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; img-src data:;">
<title>{}</title>
<style>{EDITORIAL_CSS}</style>
</head>
<body>
<div class="page">
  <header class="masthead">
    <div class="masthead-brand">FDAI Security Forensics · Editorial Diagnostic Briefing</div>
    <div class="masthead-meta">
      <span>Round #{}</span>
      <span>{}</span>
      <span>{} {} · {} {}</span>
      <span>v{}</span>
    </div>
  </header>

  <section class="hero">
    <div>
      <div class="kicker">{}</div>
      <h1>{}</h1>
      <p class="hero-lead">{}</p>
      <div class="pill-row">
        <span class="pill {v_cls}"><span class="dot"></span>{}</span>
        <span class="pill pill-accent"><span class="dot"></span>{}: {}</span>
        <span class="pill"><span class="dot"></span>CRITICAL {} · HIGH {} · MEDIUM {} · LOW {}</span>
      </div>
    </div>
    <div class="gauge-card">
      {gauge_svg}
      <div class="gauge-caption">{}</div>
    </div>
  </section>

  <div class="notice-banner" role="note">
    <span class="notice-badge">ⓘ {}</span>
    <span>{}</span>
  </div>
"##,
        escape_xml(title),
        report.analysis_round.max(1),
        escape_xml(&report.generated_at_utc),
        format_u64_commas(report.files_scanned as u64),
        loc.pick("files", "개 파일"),
        format_u64_commas(report.in_window_events),
        loc.pick("events", "건 이벤트"),
        escape_xml(&report.tool_version),
        escape_xml(loc.pick("ONTOLOGY-GROUNDED SECURITY ASSESSMENT", "온톨로지 인과 추론 기반 보안 진단")),
        escape_xml(title),
        escape_xml(lead),
        escape_xml(verdict_lbl),
        escape_xml(loc.pick("Masking", "마스킹")),
        escape_xml(opts.mask_scope.label(loc)),
        report.critical_count,
        report.high_count,
        report.medium_count,
        report.low_count,
        escape_xml(loc.pick("Composite Ontology Risk Index", "온톨로지 종합 위험 지수")),
        escape_xml(loc.pick("Reference Notice", "참고용 안내")),
        escape_xml(loc.pick(DISCLAIMER_EN, DISCLAIMER_KO)),
    ));

    // KPI Strip
    html.push_str(&format!(
        r##"  <div class="kpi-grid">
    <div class="kpi-card">
      <div class="kpi-label">{}</div>
      <div class="kpi-value">{} → {}</div>
      <div class="kpi-sub">{} {:.1}%</div>
    </div>
    <div class="kpi-card">
      <div class="kpi-label">{}</div>
      <div class="kpi-value">{} / {}</div>
      <div class="kpi-sub">{} {} · {} {}</div>
    </div>
    <div class="kpi-card">
      <div class="kpi-label">{}</div>
      <div class="kpi-value">{} / {}</div>
      <div class="kpi-sub">{}</div>
    </div>
    <div class="kpi-card">
      <div class="kpi-label">{}</div>
      <div class="kpi-value">{}</div>
      <div class="kpi-sub">{} {} · {} {}</div>
    </div>
  </div>
"##,
        escape_xml(loc.pick("Over-Alert Compression", "과탐 억제 (원본 → 에피소드)")),
        format_u64_commas(onto.raw_alerts_evaluated),
        onto.deduplicated_episode_count,
        escape_xml(loc.pick("Noise reduction", "경보 노이즈 압축률")),
        onto.over_alert_reduction_pct,
        escape_xml(loc.pick("Confirmed / Suspected", "확정 침해 / 의심 에피소드")),
        onto.confirmed_intrusion_episodes,
        onto.suspected_compromise_episodes,
        escape_xml(loc.pick("Deflected probes", "차단된 외부 시도")),
        onto.deflected_probe_episodes,
        escape_xml(loc.pick("Noise", "운영 노이즈")),
        onto.operational_noise_episodes,
        escape_xml(loc.pick("FP Refuted / FN Recovered", "오탐 억제 / 미탐 교차복구")),
        format_u64_commas(onto.fp_refuted_alerts),
        onto.fn_recovered_inferences,
        escape_xml(loc.pick("Semantic contradiction + cross-layer synthesis", "HTTP/내부패턴 반증 + 다계층 연쇄 추론")),
        escape_xml(loc.pick("Evidence Blind Spots", "증거 공백 · 추가 로그 요청")),
        onto.evidence_blind_spots,
        escape_xml(loc.pick("Checked rules", "수행 검사 항목")),
        report.inspection_checklist.len(),
        escape_xml(loc.pick("IoCs", "추출 IoC")),
        report.extracted_iocs.len(),
    ));

    // Quick navigation bar
    html.push_str(&format!(
        r##"  <nav class="toc-bar" aria-label="Sections">
    <a class="toc-link" href="#playbook">01 · {}</a>
    <a class="toc-link" href="#ontology-graph">02 · {}</a>
    <a class="toc-link" href="#killchain">03 · {}</a>
    <a class="toc-link" href="#episodes">04 · {}</a>
    <a class="toc-link" href="#qa-audit">05 · {}</a>
    <a class="toc-link" href="#evidence">06 · {}</a>
  </nav>
"##,
        escape_xml(loc.pick("Action Priority", "최우선 조치 로드맵")),
        escape_xml(loc.pick("Attack Pattern Graph", "공격 패턴 도식")),
        escape_xml(loc.pick("Kill-Chain Heatmap", "킬체인 · 추이")),
        escape_xml(loc.pick("Causal Episodes", "인과 에피소드")),
        escape_xml(loc.pick("FP/FN Verification", "오탐/미탐 검증")),
        escape_xml(loc.pick("Evidence & IoCs", "핵심 증거 · IoC")),
    ));

    // Chapter 01: Priority Remediation Playbook ("어떤 문제부터 조치해야 하는가?")
    html.push_str(&format!(
        r##"  <section class="chapter" id="playbook">
    <div class="chapter-head">
      <h2>{}</h2>
      <span class="chapter-num">CHAPTER 01 · RESPONSE PRIORITY</span>
    </div>
    <p class="chapter-desc">{}</p>
    <div class="playbook-list">
"##,
        escape_xml(loc.pick("What to Fix First — Dependency-Ordered Action Plan", "어떤 문제부터 조치해야 하는가 — 우선순위 대응 로드맵")),
        escape_xml(loc.pick(
            "Ordered strictly by verified execution impact and blast radius (P0 Immediate -> P1 Verify -> P2 Harden -> P3 Hygiene). Check off steps as you complete them.",
            "실행 효과 검증 여부와 확산 반경을 기준으로 P0(즉시 격리) → P1(긴급 검증) → P2(방어 강화) → P3(상시 관리) 순으로 정렬했습니다. 완료한 항목을 체크하며 조치할 수 있습니다."
        )),
    ));
    for item in &onto.priority_remediations {
        let p_cls = priority_pill_class(&item.priority);
        let sla = loc.pick(&item.sla_en, &item.sla_ko);
        let cat = loc.pick(&item.category_en, &item.category_ko);
        let title_txt = redact(loc.pick(&item.title_en, &item.title_ko));
        let why_txt = redact(loc.pick(&item.why_now_en, &item.why_now_ko));
        let verify_txt = redact(loc.pick(&item.verification_check_en, &item.verification_check_ko));
        let masked_scope = redact(&mask_by_kind(&masker, &item.target_mask_kind, &item.target_scope));
        let steps = match loc {
            WorkbookLocale::Ko => &item.concrete_steps_ko,
            WorkbookLocale::En => &item.concrete_steps_en,
        };
        html.push_str(&format!(
            r##"      <article class="play-card">
        <div class="play-top">
          <div class="play-title-group">
            <span class="play-order">STEP {:02}</span>
            <span class="pill {p_cls}"><span class="dot"></span>{} · {}</span>
            <h3 class="play-title">{}</h3>
          </div>
          <span class="pill">{}</span>
        </div>
        <p class="play-why">{}</p>
        <ul class="play-steps">
"##,
            item.order,
            escape_xml(&item.priority),
            escape_xml(sla),
            escape_xml(&title_txt),
            escape_xml(cat),
            escape_xml(&why_txt),
        ));
        for (s_idx, st) in steps.iter().enumerate() {
            let cid = format!("chk-{}-{s_idx}", item.order);
            html.push_str(&format!(
                r##"          <li><input type="checkbox" id="{cid}" data-play><label for="{cid}">{}</label></li>
"##,
                escape_xml(&redact(st))
            ));
        }
        html.push_str(&format!(
            r##"        </ul>
        <div class="play-footer">
          <span>{}: <span class="mono-chip">{}</span></span>
          <span>{}: {}</span>
        </div>
      </article>
"##,
            escape_xml(loc.pick("Target Scope", "조치 대상")),
            escape_xml(&masked_scope),
            escape_xml(loc.pick("Completion Check", "완료 확인 기준")),
            escape_xml(&verify_txt),
        ));
    }
    html.push_str("    </div>\n  </section>\n");

    // Chapter 02: Ontology Causal Attack Pattern Diagram
    html.push_str(&format!(
        r##"  <section class="chapter" id="ontology-graph">
    <div class="chapter-head">
      <h2>{}</h2>
      <span class="chapter-num">CHAPTER 02 · ONTOLOGY TOPOLOGY</span>
    </div>
    <p class="chapter-desc">{}</p>
    <div class="panel">
      <div class="svg-wrap">{graph_svg}</div>
    </div>
  </section>
"##,
        escape_xml(loc.pick("Ontology Attack Pattern & Entity Relationship Diagram", "온톨로지 공격 패턴 · 엔티티 인과 도식")),
        escape_xml(loc.pick(
            "Maps external/internal sources to web endpoints, accounts, servers, and impact. Dashed gray edges indicate deflected 3xx/4xx probes; solid red/amber edges indicate verified execution or cross-layer escalation.",
            "출발지 IP·웹 경로·계정·대상 서버(DC/Exchange 포함)·침해 영향을 좌→우 인과 흐름으로 도식화했습니다. 회색 점선은 HTTP 3xx/4xx로 차단·리다이렉트된 무영향 시도, 빨강/주황 실선은 실행 확인 또는 고위험 연쇄 경로입니다."
        )),
    ));

    // Chapter 03: Kill-Chain Stage Heatmap & Daily Trend
    html.push_str(&format!(
        r##"  <section class="chapter" id="killchain">
    <div class="chapter-head">
      <h2>{}</h2>
      <span class="chapter-num">CHAPTER 03 · ATTACK PROGRESSION</span>
    </div>
    <div class="panel">
      <div class="svg-wrap">{stage_svg}</div>
    </div>
"##,
        escape_xml(loc.pick("Kill-Chain Stage Heatmap & Daily Timeline", "MITRE 킬체인 단계별 위험도 & 일자별 추이")),
    ));
    if !daily_svg.is_empty() {
        html.push_str(&format!(
            r##"    <div class="panel">
      <div class="svg-wrap">{daily_svg}</div>
    </div>
"##
        ));
    }
    html.push_str("  </section>\n");

    // Chapter 04: Deduplicated Ontology Causal Episodes
    html.push_str(&format!(
        r##"  <section class="chapter" id="episodes">
    <div class="chapter-head">
      <h2>{}</h2>
      <span class="chapter-num">CHAPTER 04 · CAUSAL EPISODES</span>
    </div>
    <p class="chapter-desc">{}</p>
    <div class="episode-grid">
"##,
        escape_xml(loc.pick("Deduplicated Causal Attack Episodes", "온톨로지 인과 클러스터링 공격 에피소드")),
        escape_xml(loc.pick(
            "Repetitive alerts sharing the same attacker pivot are compressed into one episode with explicit epistemic verification rationale.",
            "동일 공격 피벗(IP/계정/서버)에서 발생한 반복 경보를 1개의 인과 에피소드로 압축하고, 침해 확정 또는 오탐·차단 판정 근거를 투명하게 제시합니다."
        )),
    ));
    if onto.episodes.is_empty() {
        html.push_str(&format!(
            r##"      <div class="panel"><span class="pill pill-ok"><span class="dot"></span>{}</span></div>
"##,
            escape_xml(loc.pick(
                "Zero intrusion episodes observed across the analyzed log window.",
                "분석 대상 로그에서 침해 의심 에피소드가 탐지되지 않았습니다."
            ))
        ));
    } else {
        for ep in &onto.episodes {
            let e_cls = epistemic_pill_class(ep.epistemic_status);
            let s_cls = severity_pill_class(ep.severity);
            let e_lbl = match loc {
                WorkbookLocale::Ko => ep.epistemic_status.label_ko(),
                WorkbookLocale::En => ep.epistemic_status.label_en(),
            };
            let title_txt = redact(loc.pick(&ep.title_en, &ep.title_ko));
            let rationale = redact(loc.pick(&ep.verification_rationale_en, &ep.verification_rationale_ko));
            let first_step = redact(loc.pick(&ep.recommended_first_step_en, &ep.recommended_first_step_ko));
            let masked_pivot = mask_by_kind(&masker, &ep.pivot_mask_kind, &ep.pivot_token);
            let masked_hosts = if ep.affected_hosts.is_empty() {
                String::from("-")
            } else {
                ep.affected_hosts
                    .iter()
                    .take(4)
                    .map(|h| masker.mask_host(h))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            html.push_str(&format!(
                r##"      <article class="ep-card">
        <div class="ep-head">
          <h3 class="ep-title">[{}] {}</h3>
          <div class="pill-row">
            <span class="pill {e_cls}"><span class="dot"></span>{}</span>
            <span class="pill {s_cls}">{} · Risk {}/100</span>
          </div>
        </div>
        <div class="ep-meta">
          <span>Pivot: {}</span>
          <span>Hosts: {}</span>
          <span>Raw Hits: {}</span>
          <span>Window: {} .. {}</span>
        </div>
        <div class="ep-rationale"><strong>{}:</strong> {}</div>
        <div style="font-size:13px;"><strong>{}:</strong> {}</div>
      </article>
"##,
                escape_xml(&ep.episode_id),
                escape_xml(&title_txt),
                escape_xml(e_lbl),
                escape_xml(&ep.severity.as_str().to_ascii_uppercase()),
                ep.risk_score,
                escape_xml(&masked_pivot),
                escape_xml(&masked_hosts),
                ep.raw_alert_count,
                escape_xml(&ep.first_seen_display),
                escape_xml(&ep.last_seen_display),
                escape_xml(loc.pick("Ontology Verification", "온톨로지 판정 근거")),
                escape_xml(&rationale),
                escape_xml(loc.pick("First Action", "권장 1차 조치")),
                escape_xml(&first_step),
            ));
        }
    }
    html.push_str("    </div>\n  </section>\n");

    // Chapter 05: Transparent FP Refutation, FN Recovery, & Evidence Gaps
    html.push_str(&format!(
        r##"  <section class="chapter" id="qa-audit">
    <div class="chapter-head">
      <h2>{}</h2>
      <span class="chapter-num">CHAPTER 05 · FP / FN / COVERAGE AUDIT</span>
    </div>
    <div class="two-col">
      <div class="panel">
        <h3 style="font-family:var(--serif);margin:0 0 10px;font-size:17px;">{} ({})</h3>
"##,
        escape_xml(loc.pick("False-Positive Refutation & False-Negative Cross-Layer Audit", "오탐 억제 · 미탐 교차복구 · 증거 공백 검증")),
        escape_xml(loc.pick("False-Positive / Deflected Probe Refutations", "오탐 · 무영향 차단 판정 내역")),
        onto.refutations.len(),
    ));
    if onto.refutations.is_empty() {
        html.push_str(&format!(
            "<p class=\"muted\" style=\"font-size:13px;\">{}</p>",
            escape_xml(loc.pick("No alerts required false-positive refutation.", "오탐으로 분리된 차단/노이즈 경보가 없습니다."))
        ));
    } else {
        for r in onto.refutations.iter().take(10) {
            let subj = mask_by_kind(&masker, &r.subject_mask_kind, &r.subject);
            let reason = redact(loc.pick(&r.reason_en, &r.reason_ko));
            html.push_str(&format!(
                r##"        <div class="ep-rationale">
          <div class="mono" style="font-weight:700;margin-bottom:4px;">{} · {} ({}x)</div>
          <div>{}</div>
        </div>
"##,
                escape_xml(&r.refutation_id),
                escape_xml(&subj),
                r.raw_alert_count,
                escape_xml(&reason)
            ));
        }
    }
    html.push_str(&format!(
        r##"      </div>
      <div class="panel">
        <h3 style="font-family:var(--serif);margin:0 0 10px;font-size:17px;">{} ({})</h3>
"##,
        escape_xml(loc.pick("Cross-Layer False-Negative Recoveries", "교차 계층 미탐 복구 추론")),
        onto.cross_layer_inferences.len(),
    ));
    if onto.cross_layer_inferences.is_empty() {
        html.push_str(&format!(
            "<p class=\"muted\" style=\"font-size:13px;\">{}</p>",
            escape_xml(loc.pick("No hidden cross-layer intrusion chains were inferred.", "단일 규칙 외 교차 계층 연쇄 침해 추론 항목이 없습니다."))
        ));
    } else {
        for inf in &onto.cross_layer_inferences {
            let p_cls = severity_pill_class(inf.severity);
            let title_txt = redact(loc.pick(&inf.title_en, &inf.title_ko));
            let reason = redact(loc.pick(&inf.reasoning_en, &inf.reasoning_ko));
            html.push_str(&format!(
                r##"        <div class="ep-rationale">
          <div style="margin-bottom:4px;"><span class="pill {p_cls}">{}</span> <strong>{}</strong></div>
          <div>{}</div>
        </div>
"##,
                escape_xml(&inf.inference_id),
                escape_xml(&title_txt),
                escape_xml(&reason),
            ));
        }
    }
    html.push_str("      </div>\n    </div>\n");

    if !report.missing_log_requests.is_empty() {
        html.push_str(&format!(
            r##"    <div class="panel">
      <h3 style="font-family:var(--serif);margin:0 0 10px;font-size:17px;">{} ({})</h3>
      <div class="table-scroll">
      <table>
        <thead><tr><th>Priority</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th></tr></thead>
        <tbody>
"##,
            escape_xml(loc.pick("Requested Corroborating Logs (Eliminate Blind Spots)", "미탐 방지를 위한 추가 수집 요청 로그")),
            report.missing_log_requests.len(),
            escape_xml(loc.pick("Target Hosts", "대상 서버")),
            escape_xml(loc.pick("Missing Log Type", "누락 로그 유형")),
            escape_xml(loc.pick("Reason", "요청 근거")),
            escape_xml(loc.pick("Read-Only Collection Command", "읽기전용 수집 명령")),
        ));
        for req in &report.missing_log_requests {
            let p_cls = priority_pill_class(&req.priority);
            let hosts = req
                .target_hosts
                .iter()
                .map(|h| masker.mask_host(h))
                .collect::<Vec<_>>()
                .join(", ");
            let log_type = loc.pick(&req.missing_log_type_en, &req.missing_log_type_ko);
            let reason = redact(loc.pick(&req.trigger_summary_en, &req.trigger_summary_ko));
            html.push_str(&format!(
                r##"          <tr>
            <td><span class="pill {p_cls}">{}</span></td>
            <td class="mono">{}</td>
            <td><strong>{}</strong></td>
            <td>{}</td>
            <td><span class="mono-chip">{}</span> <button class="copy-btn" data-copy="{}">Copy</button></td>
          </tr>
"##,
                escape_xml(&req.priority),
                escape_xml(&hosts),
                escape_xml(log_type),
                escape_xml(&reason),
                escape_xml(&req.collection_command),
                escape_xml(&req.collection_command),
            ));
        }
        html.push_str("        </tbody>\n      </table>\n      </div>\n    </div>\n");
    }
    html.push_str("  </section>\n");

    // Chapter 06: Triggered Rules, Actionable IoCs, and Evidence File Chain-of-Custody
    html.push_str(&format!(
        r##"  <section class="chapter" id="evidence">
    <div class="chapter-head">
      <h2>{}</h2>
      <span class="chapter-num">CHAPTER 06 · EVIDENCE &amp; CHAIN OF CUSTODY</span>
    </div>
"##,
        escape_xml(loc.pick("Key Detections, Extracted IoCs & Evidence Integrity", "상위 탐지 규칙 · 추출 IoC · 증거 파일 무결성")),
    ));

    if !report.rule_summaries.is_empty() {
        html.push_str(&format!(
            r##"    <div class="panel">
      <div class="table-controls">
        <h3 style="font-family:var(--serif);margin:0;font-size:17px;">{} ({})</h3>
        <input class="search-input" type="search" id="rule-filter" placeholder="{}">
      </div>
      <div class="table-scroll">
      <table id="rules-table">
        <thead><tr><th>Severity</th><th>Rule ID</th><th>MITRE</th><th>{}</th><th class="num">Hits</th></tr></thead>
        <tbody>
"##,
            escape_xml(loc.pick("Triggered Detection Rules", "탐지된 규칙 요약")),
            report.rule_summaries.len(),
            escape_xml(loc.pick("Filter rules...", "규칙 ID 또는 설명 검색...")),
            escape_xml(loc.pick("Description", "탐지 설명")),
        ));
        for rs in report.rule_summaries.iter().take(40) {
            let spec = lookup_rule(&rs.rule_id);
            let sev = rs.severity.unwrap_or(spec.severity);
            let s_cls = severity_pill_class(sev);
            html.push_str(&format!(
                r##"          <tr>
            <td><span class="pill {s_cls}">{}</span></td>
            <td class="mono">{}</td>
            <td class="mono">{}</td>
            <td>{}</td>
            <td class="num">{}</td>
          </tr>
"##,
                escape_xml(&sev.as_str().to_ascii_uppercase()),
                escape_xml(&rs.rule_id),
                escape_xml(spec.mitre_id),
                escape_xml(spec.title(loc)),
                format_u64_commas(rs.count),
            ));
        }
        html.push_str("        </tbody>\n      </table>\n      </div>\n    </div>\n");
    }

    if !report.extracted_iocs.is_empty() {
        html.push_str(&format!(
            r##"    <div class="panel">
      <h3 style="font-family:var(--serif);margin:0 0 12px;font-size:17px;">{} ({})</h3>
      <div class="table-scroll">
      <table>
        <thead><tr><th>Type</th><th>Value</th><th>Severity</th><th class="num">Hits</th><th>{}</th><th></th></tr></thead>
        <tbody>
"##,
            escape_xml(loc.pick("Extracted Reference IoCs", "추출된 참고 IoC 목록")),
            report.extracted_iocs.len(),
            escape_xml(loc.pick("Recommended Action", "권장 조치")),
        ));
        for ioc in report.extracted_iocs.iter().take(30) {
            let s_cls = severity_pill_class(ioc.severity);
            let masked_val = match ioc.ioc_type.as_str() {
                "IP" => masker.mask_ip(&ioc.value),
                "ACCOUNT" => masker.mask_account(&ioc.value),
                "HOST" => masker.mask_host(&ioc.value),
                _ => ioc.value.clone(),
            };
            let action = redact(loc.pick(&ioc.recommended_action_en, &ioc.recommended_action_ko));
            html.push_str(&format!(
                r##"          <tr>
            <td class="mono">{}</td>
            <td class="mono"><strong>{}</strong></td>
            <td><span class="pill {s_cls}">{}</span></td>
            <td class="num">{}</td>
            <td>{}</td>
            <td><button class="copy-btn" data-copy="{}">Copy</button></td>
          </tr>
"##,
                escape_xml(&ioc.ioc_type),
                escape_xml(&masked_val),
                escape_xml(&ioc.severity.as_str().to_ascii_uppercase()),
                format_u64_commas(ioc.hit_count),
                escape_xml(&action),
                escape_xml(&masked_val),
            ));
        }
        html.push_str("        </tbody>\n      </table>\n      </div>\n    </div>\n");
    }

    // Evidence Chain-of-Custody Table
    html.push_str(&format!(
        r##"    <div class="panel">
      <h3 style="font-family:var(--serif);margin:0 0 12px;font-size:17px;">{} ({})</h3>
      <div class="table-scroll">
      <table>
        <thead><tr><th>{}</th><th>Format</th><th class="num">Events</th><th class="num">Size</th><th>Status</th><th>SHA-256</th></tr></thead>
        <tbody>
"##,
        escape_xml(loc.pick("Analyzed Evidence Files (SHA-256 Chain of Custody)", "분석 증거 파일 무결성 (SHA-256)")),
        report.file_coverage.len(),
        escape_xml(loc.pick("File", "파일명")),
    ));
    for fc in report.file_coverage.iter().take(40) {
        let sha_short = &fc.sha256_hex[..16.min(fc.sha256_hex.len())];
        html.push_str(&format!(
            r##"          <tr>
            <td class="mono">{}</td>
            <td>{}</td>
            <td class="num">{}</td>
            <td class="num">{}</td>
            <td>{}</td>
            <td class="mono muted">{}…</td>
          </tr>
"##,
            escape_xml(&fc.path),
            escape_xml(&fc.format),
            format_u64_commas(fc.events_seen),
            escape_xml(&format_bytes(fc.file_size_bytes)),
            escape_xml(&fc.status),
            escape_xml(sha_short),
        ));
    }
    html.push_str("        </tbody>\n      </table>\n      </div>\n    </div>\n  </section>\n");

    // Colophon + Inline Vanilla JS (zero external scripts)
    html.push_str(&format!(
        r##"  <footer class="colophon">
    <span>FDAI On-Premises Log Analyzer (`fdai-log-win` v{}) · Offline Single-File Editorial Report</span>
    <span>ⓘ {}</span>
  </footer>
</div>
<script>
(function(){{
  document.querySelectorAll('input[data-play]').forEach(function(cb){{
    cb.addEventListener('change', function(){{
      var lbl = document.querySelector('label[for="' + cb.id + '"]');
      if (lbl) lbl.classList.toggle('done', cb.checked);
    }});
  }});
  var rf = document.getElementById('rule-filter');
  if (rf) {{
    rf.addEventListener('input', function(){{
      var q = rf.value.toLowerCase();
      document.querySelectorAll('#rules-table tbody tr').forEach(function(tr){{
        tr.style.display = tr.textContent.toLowerCase().indexOf(q) !== -1 ? '' : 'none';
      }});
    }});
  }}
  document.querySelectorAll('button[data-copy]').forEach(function(btn){{
    btn.addEventListener('click', function(){{
      var val = btn.getAttribute('data-copy') || '';
      if (navigator.clipboard && navigator.clipboard.writeText) {{
        navigator.clipboard.writeText(val).then(function(){{
          var orig = btn.textContent;
          btn.textContent = 'Copied';
          setTimeout(function(){{ btn.textContent = orig; }}, 1200);
        }});
      }}
    }});
  }});
}})();
</script>
</body>
</html>
"##,
        escape_xml(&report.tool_version),
        escape_xml(loc.pick(DISCLAIMER_EN, DISCLAIMER_KO)),
    ));

    html
}

/// Fault-tolerant single-file HTML report writer with locked-file suffix fallback.
/// Returns `(actual_path, bytes_written, sha256_hex)`.
pub fn write_onprem_html_report_resilient(
    report: &OnPremAnalysisReport,
    opts: &HtmlReportOptions,
    out_path: &Path,
) -> Result<(PathBuf, usize, String), String> {
    let html = render_onprem_html_report(report, opts);
    let bytes = html.as_bytes();
    let d = digest(&SHA256, bytes);
    let sha_hex: String = d.as_ref().iter().map(|b| format!("{b:02x}")).collect();

    if write_bytes_safe(out_path, bytes).is_ok() {
        return Ok((out_path.to_path_buf(), bytes.len(), sha_hex));
    }
    let stem = out_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("fdai-log-win-report");
    let parent = out_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    for attempt in 1..=20 {
        let alt = parent.join(format!("{stem}_{attempt}.html"));
        if write_bytes_safe(&alt, bytes).is_ok() {
            return Ok((alt, bytes.len(), sha_hex));
        }
    }
    Err(format!(
        "failed to save HTML report to `{}`",
        out_path.display()
    ))
}
