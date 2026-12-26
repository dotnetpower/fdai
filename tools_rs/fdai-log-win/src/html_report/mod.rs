//! Standalone single-file offline HTML security report generator for `fdai-log-win`.
//!
//! Produces a self-contained, zero-CDN, XSS-proof `.html` executive & forensic report with:
//! - Executive overview of analyzed log sources and server-by-server problem summary at the top
//! - Dependency-ordered P0 -> P1 -> P2 -> P3 Remediation Roadmap with interactive progress bar
//! - Inline SVG Risk Gauge, Attack Path Diagram, Kill-Chain Heatmap, Daily Trend, and Log Coverage
//! - Plain-language explanations for every detected attack pattern, MITRE stage, and security term
//! - Instant custom hover tooltips (`data-tip`) for truncated text, file paths, hashes, and SVG nodes
#![forbid(unsafe_code)]
#![deny(clippy::all)]

mod integrity_panel;
mod styles;
mod svg_charts;

use std::path::{Path, PathBuf};

use fdai_contracts::xlsx_workbook::WorkbookLocale;
use ring::digest::{digest, SHA256};

use crate::cli_ui::{format_bytes, format_u64_commas, DISCLAIMER_EN, DISCLAIMER_KO};
use crate::glossary::{
    ordered_glossary_entries, stage_label_and_explanation, summarize_affected_servers,
    summarize_analyzed_logs, ServerStatusLevel,
};
use crate::model::{BreachVerdict, MaskScope, OnPremAnalysisReport, Severity};
use crate::ontology_inference::EpistemicStatus;
use crate::rules_catalog::{lookup_rule, lookup_rule_display};
use crate::text_reports::write_bytes_safe;
use crate::xlsx_report::Masker;

use self::styles::{REPORT_CSP, REPORT_CSS};
use self::svg_charts::{
    escape_xml, render_alert_compression_svg, render_daily_trend_svg, render_killchain_heatmap_svg,
    render_ontology_graph_svg, render_risk_gauge_svg, render_telemetry_coverage_svg,
};

/// Options controlling standalone offline HTML rendering.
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
        BreachVerdict::InsufficientEvidence => "pill-med",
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

/// Render a truncated inline span that reveals the full text instantaneously on hover/focus.
fn render_trunc_tip(text: &str, extra_cls: &str, threshold_chars: usize) -> String {
    let escaped = escape_xml(text);
    if text.chars().count() > threshold_chars {
        format!(
            r##"<span class="trunc {extra_cls} tip-trigger" tabindex="0" data-tip="{escaped}">{escaped}</span>"##
        )
    } else if extra_cls.is_empty() {
        escaped
    } else {
        format!(r##"<span class="{extra_cls}">{escaped}</span>"##)
    }
}

/// Render a cell-width truncated block (`max-width: 100%`) for fixed-layout tables so tables never
/// overflow horizontally while hovering/focusing reveals the full text immediately.
fn render_cell_trunc_tip(text: &str, extra_cls: &str, threshold_chars: usize) -> String {
    let escaped = escape_xml(text);
    if text.chars().count() > threshold_chars {
        format!(
            r##"<span class="cell-trunc {extra_cls} tip-trigger" tabindex="0" data-tip="{escaped}">{escaped}</span>"##
        )
    } else if extra_cls.is_empty() {
        escaped
    } else {
        format!(r##"<span class="{extra_cls}">{escaped}</span>"##)
    }
}

/// Escape untrusted text strictly (XSS-proof) while converting paired inline backticks (`` `cmd` ``)
/// into refined `<code class="ic">cmd</code>` chips so raw markdown ticks never appear in HTML.
fn render_rich_text(text: &str) -> String {
    if !text.contains('`') {
        return escape_xml(text);
    }
    let parts: Vec<&str> = text.split('`').collect();
    if parts.len() < 3 {
        return escape_xml(text);
    }
    let mut out = String::with_capacity(text.len() + 32);
    let last_even = if parts.len() % 2 == 1 {
        parts.len()
    } else {
        parts.len() - 1
    };
    for (idx, seg) in parts.iter().enumerate() {
        if idx < last_even && idx % 2 == 1 && !seg.is_empty() {
            out.push_str(r#"<code class="ic">"#);
            out.push_str(&escape_xml(seg));
            out.push_str("</code>");
        } else {
            if idx == last_even {
                out.push('`');
            }
            out.push_str(&escape_xml(seg));
        }
    }
    out
}

/// Render up to 5 representative raw-field evidence samples in a compact collapsible HTML panel
/// so an operator can verify true-positive vs false-positive within 5 seconds.
fn render_sample_evidence_html(
    samples: &[crate::model::SampleEvidence],
    masker: &Masker,
    loc: WorkbookLocale,
) -> String {
    if samples.is_empty() {
        return String::new();
    }
    let mut rows = String::new();
    for s in samples.iter().take(5) {
        let mut fields: Vec<String> = Vec::new();
        if !s.timestamp_utc.is_empty() && s.timestamp_utc != "unknown" {
            fields.push(format!("<strong>Time:</strong> {}", escape_xml(&s.timestamp_utc)));
        }
        if let Some(eid) = s.event_id {
            fields.push(format!("<strong>EventID:</strong> {eid}"));
        }
        if !s.channel.is_empty() {
            fields.push(format!("<strong>Channel:</strong> {}", escape_xml(&s.channel)));
        }
        if !s.host.is_empty() {
            fields.push(format!("<strong>Host:</strong> {}", escape_xml(&masker.mask_host(&s.host))));
        }
        if !s.actor.is_empty() {
            fields.push(format!("<strong>Actor:</strong> {}", escape_xml(&masker.mask_account(&s.actor))));
        }
        if !s.source_ip.is_empty() {
            fields.push(format!("<strong>IP:</strong> {}", escape_xml(&masker.mask_ip(&s.source_ip))));
        }
        if !s.process_name.is_empty() {
            fields.push(format!("<strong>Process:</strong> {}", escape_xml(&s.process_name)));
        }
        if !s.target_object.is_empty() {
            fields.push(format!("<strong>Target:</strong> {}", escape_xml(&s.target_object)));
        }
        if !s.access_mask.is_empty() {
            fields.push(format!("<strong>AccessMask:</strong> {}", escape_xml(&s.access_mask)));
        }
        if !s.guid.is_empty() {
            fields.push(format!("<strong>GUID:</strong> {}", escape_xml(&s.guid)));
        }
        if !s.status_code.is_empty() {
            fields.push(format!("<strong>Status:</strong> {}", escape_xml(&s.status_code)));
        }
        rows.push_str(&format!(
            "<li class=\"mono\" style=\"font-size:11.5px;line-height:1.5;margin:4px 0;word-break:break-all;\">{}</li>",
            fields.join(" · ")
        ));
    }
    format!(
        r##"<details style="margin-top:8px;border:1px solid #e2e8f0;border-radius:8px;padding:6px 10px;background:#f8fafc;">
  <summary style="cursor:pointer;font-size:12px;font-weight:600;color:#334155;">{} ({})</summary>
  <ul style="margin:6px 0 2px 16px;padding:0;">{rows}</ul>
</details>"##,
        escape_xml(loc.pick("Sample Raw Evidence (5s Verification)", "대표 원본 증거 발췌 (원본 필드 5초 검증)")),
        samples.len().min(5),
    )
}

/// Build a natural top-of-report executive sentence describing what logs were analyzed and which
/// servers have problems.
fn build_hero_summary(
    report: &OnPremAnalysisReport,
    log_groups: &[crate::glossary::LogFormatSummary],
    servers: &[crate::glossary::ServerOverviewRow],
    loc: WorkbookLocale,
) -> String {
    let log_types: Vec<String> = log_groups
        .iter()
        .take(4)
        .map(|g| format!("{}({}개)", g.label, g.file_count))
        .collect();
    let log_types_en: Vec<String> = log_groups
        .iter()
        .take(4)
        .map(|g| format!("{} ({})", g.label, g.file_count))
        .collect();
    let crit_servers: Vec<&str> = servers
        .iter()
        .filter(|s| s.status == ServerStatusLevel::Critical)
        .map(|s| s.host_display.as_str())
        .take(5)
        .collect();
    let high_servers: Vec<&str> = servers
        .iter()
        .filter(|s| s.status == ServerStatusLevel::High)
        .map(|s| s.host_display.as_str())
        .take(5)
        .collect();

    match loc {
        WorkbookLocale::Ko => {
            let log_part = if log_types.is_empty() {
                format!("총 {}개 파일({}건 이벤트)을 분석했습니다.", report.files_scanned, format_u64_commas(report.in_window_events))
            } else {
                format!(
                    "{} 등 총 {}개 로그 파일({}건 이벤트)을 분석했습니다.",
                    log_types.join(", "),
                    report.files_scanned,
                    format_u64_commas(report.in_window_events)
                )
            };
            let srv_part = if !crit_servers.is_empty() {
                format!(
                    " {} 서버에서 긴급 검증이 필요한 보안 신호가 관측됐습니다.{} 격리 여부를 결정하기 전에 원본 증거와 승인된 작업을 확인하세요.",
                    crit_servers.join(", "),
                    if high_servers.is_empty() {
                        String::new()
                    } else {
                        format!(", {} 서버도 추가 정밀 점검 대상입니다.", high_servers.join(", "))
                    }
                )
            } else if !high_servers.is_empty() {
                format!(
                    " {} 서버에서 정밀 확인이 필요한 이상 징후가 관측되었습니다. 원본 로그와 대조해 정상 작업 여부를 확인하세요.",
                    high_servers.join(", ")
                )
            } else if !servers.is_empty() {
                let sample: Vec<&str> = servers.iter().take(4).map(|s| s.host_display.as_str()).collect();
                format!(
                    " 분석된 {} 등 총 {}대 서버에서 실제 침해 실행 흔적은 확인되지 않았습니다.",
                    sample.join(", "),
                    servers.len()
                )
            } else {
                String::from(" 분석 범위 내에서 실제 침해 실행 흔적은 확인되지 않았습니다.")
            };
            format!("{log_part}{srv_part}")
        }
        WorkbookLocale::En => {
            let log_part = if log_types_en.is_empty() {
                format!(
                    "Analyzed {} log file(s) ({} events).",
                    report.files_scanned,
                    format_u64_commas(report.in_window_events)
                )
            } else {
                format!(
                    "Analyzed {} across {} file(s) ({} events).",
                    log_types_en.join(", "),
                    report.files_scanned,
                    format_u64_commas(report.in_window_events)
                )
            };
            let srv_part = if !crit_servers.is_empty() {
                format!(
                    " Security indicators on {} require urgent verification. Check original evidence and authorization before deciding on containment.",
                    crit_servers.join(", ")
                )
            } else if !high_servers.is_empty() {
                format!(
                    " Suspicious activity requiring verification was found on {}.",
                    high_servers.join(", ")
                )
            } else {
                String::from(" No confirmed intrusion execution was observed across the analyzed servers.")
            };
            format!("{log_part}{srv_part}")
        }
    }
}

/// Render a complete standalone single-file offline HTML security report.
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

    let log_groups = summarize_analyzed_logs(report, loc);
    let server_rows = summarize_affected_servers(report, &masker, loc);

    let title = loc.pick(
        "FDAI On-Premises Security Incident Analysis Report",
        "FDAI 온프레미스 보안 침해사고 정밀 분석 보고서",
    );
    let lead = build_hero_summary(report, &log_groups, &server_rows, loc);
    let verdict_lbl = report.verdict.label(loc);
    let v_cls = verdict_pill_class(report.verdict);
    let gauge_svg = render_risk_gauge_svg(onto.overall_risk_score, loc);
    let graph_svg = render_ontology_graph_svg(&onto.nodes, &onto.edges, &masker, loc);
    let compression_svg = render_alert_compression_svg(report, loc);
    let stage_svg = render_killchain_heatmap_svg(report, loc);
    let daily_svg = render_daily_trend_svg(&report.daily_buckets, loc);
    let telemetry_svg = render_telemetry_coverage_svg(report, loc);

    let window_disp = match (report.from_utc.as_deref(), report.to_utc.as_deref()) {
        (Some(f), Some(t)) => format!("{f} ~ {t}"),
        (Some(f), None) => format!("{f} ~ latest"),
        (None, Some(t)) => format!("earliest ~ {t}"),
        (None, None) => loc.pick("Full collected period", "수집 로그 전체 기간").to_string(),
    };

    let mut html = String::with_capacity(64 * 1024);
    html.push_str(&format!(
        r##"<!DOCTYPE html>
<html lang="{lang_attr}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="{REPORT_CSP}">
<title>{}</title>
<style>{REPORT_CSS}</style>
</head>
<body>
<div class="page">
  <header class="masthead">
    <div class="masthead-brand"><span class="brand-mark">F</span>{}</div>
    <div class="masthead-meta">
      <span class="masthead-chip">Round #{}</span>
      <span class="masthead-chip">{}</span>
      <span class="masthead-chip">{} {} · {} {}</span>
      <span class="masthead-chip">v{}</span>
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
        <span class="pill"><span class="dot"></span>{} {} · {} {} · {} {} · {} {}</span>
      </div>
    </div>
    <div class="gauge-card">
      {gauge_svg}
      <div class="gauge-caption">{}</div>
    </div>
  </section>

  <div class="notice-banner" role="note">
    <span class="notice-badge">{}</span>
    <span>{}</span>
  </div>
"##,
        escape_xml(title),
        escape_xml(loc.pick(
            "FDAI Security Forensics · Incident Analysis Report",
            "FDAI 보안 침해사고 정밀 분석 보고서"
        )),
        report.analysis_round.max(1),
        escape_xml(&report.generated_at_utc),
        format_u64_commas(report.files_scanned as u64),
        loc.pick("files", "개 파일"),
        format_u64_commas(report.in_window_events),
        loc.pick("events", "건 이벤트"),
        escape_xml(&report.tool_version),
        escape_xml(loc.pick(
            "ON-PREMISES WINDOWS · AD · EXCHANGE · IIS SECURITY REPORT",
            "온프레미스 Windows · AD · Exchange · IIS 통합 보안 진단"
        )),
        escape_xml(title),
        escape_xml(&lead),
        escape_xml(verdict_lbl),
        escape_xml(loc.pick("Masking", "개인정보 마스킹")),
        escape_xml(opts.mask_scope.label(loc)),
        loc.pick("CRITICAL", "긴급"),
        report.critical_count,
        loc.pick("HIGH", "높음"),
        report.high_count,
        loc.pick("MEDIUM", "보통"),
        report.medium_count,
        loc.pick("LOW", "낮음"),
        report.low_count,
        escape_xml(loc.pick("Overall Security Risk Index", "종합 보안 위험도 지수")),
        escape_xml(loc.pick("Reference Notice", "참고용 안내")),
        escape_xml(loc.pick(DISCLAIMER_EN, DISCLAIMER_KO)),
    ));

    // Top Executive Overview: Analyzed Logs + Server-by-Server Problem Summary
    let problem_srv_cnt = server_rows
        .iter()
        .filter(|s| matches!(s.status, ServerStatusLevel::Critical | ServerStatusLevel::High))
        .count();
    html.push_str(&format!(
        r##"  <section class="overview-section" id="overview">
    <div class="overview-head">
      <h2>{}</h2>
      <span class="overview-sub">{}: {} · {} {} · {} {}</span>
    </div>
    <div class="log-summary-strip">
"##,
        escape_xml(loc.pick(
            "Executive Summary — Analyzed Logs & Affected Servers",
            "한눈에 보는 분석 요약 — 분석 대상 로그 및 서버별 문제 현황"
        )),
        escape_xml(loc.pick("Analysis Window", "분석 기간")),
        escape_xml(&window_disp),
        server_rows.len(),
        loc.pick("server(s) analyzed", "대 서버 분석"),
        problem_srv_cnt,
        loc.pick("requiring attention", "대 조치·점검 필요"),
    ));
    if log_groups.is_empty() {
        html.push_str(&format!(
            r##"      <div class="log-pill-card">
        <div class="log-pill-title">{}</div>
        <div class="log-pill-meta">{} files · {} events</div>
      </div>
"##,
            escape_xml(loc.pick("Analyzed Log Sources", "분석된 로그 파일")),
            report.files_scanned,
            format_u64_commas(report.in_window_events),
        ));
    } else {
        for lg in &log_groups {
            html.push_str(&format!(
                r##"      <div class="log-pill-card">
        <div class="log-pill-title">{}</div>
        <div class="log-pill-meta">{} {} · {} {} · {}</div>
      </div>
"##,
                escape_xml(&lg.label),
                lg.file_count,
                loc.pick("file(s)", "개 파일"),
                format_u64_commas(lg.events_seen),
                loc.pick("events", "건"),
                escape_xml(&format_bytes(lg.total_bytes)),
            ));
        }
    }
    html.push_str("    </div>\n");

    if server_rows.is_empty() {
        html.push_str(&format!(
            r##"    <div class="ep-rationale" style="margin:0;"><span class="pill pill-ok"><span class="dot"></span>{}</span> {}</div>
"##,
            escape_xml(loc.pick("No Affected Servers", "문제 서버 없음")),
            escape_xml(loc.pick(
                "No specific server host reported intrusion indicators in the analyzed logs.",
                "분석된 로그에서 보안 침해 문제가 확인된 서버가 없습니다."
            )),
        ));
    } else {
        html.push_str(&format!(
            r##"    <div class="table-scroll">
      <table class="data-table">
        <colgroup>
          <col style="width:15%">
          <col style="width:12%">
          <col style="width:7%">
          <col style="width:24%">
          <col style="width:20%">
          <col style="width:22%">
        </colgroup>
        <thead>
          <tr>
            <th>{}</th>
            <th>{}</th>
            <th class="num">{}</th>
            <th>{}</th>
            <th>{}</th>
            <th>{}</th>
          </tr>
        </thead>
        <tbody>
"##,
            escape_xml(loc.pick("Server / Host", "서버명 (호스트)")),
            escape_xml(loc.pick("Status", "진단 상태")),
            escape_xml(loc.pick("Risk", "위험도")),
            escape_xml(loc.pick("Key Problem Summary", "확인된 핵심 문제")),
            escape_xml(loc.pick("Detected Attack Patterns", "주요 탐지 패턴")),
            escape_xml(loc.pick("Recommended First Action", "최우선 권장 조치")),
        ));
        for srv in server_rows.iter().take(25) {
            let p_cls = srv.status.pill_class();
            let issue_txt = redact(&srv.issue_summary);
            let pattern_txt = redact(&srv.top_patterns);
            let action_txt = redact(&srv.first_action);
            html.push_str(&format!(
                r##"          <tr>
            <td class="mono"><strong>{}</strong></td>
            <td><span class="pill {p_cls}"><span class="dot"></span>{}</span></td>
            <td class="num"><strong>{}</strong></td>
            <td>{}</td>
            <td>{}</td>
            <td>{}</td>
          </tr>
"##,
                render_cell_trunc_tip(&srv.host_display, "", 22),
                escape_xml(srv.status.label(loc)),
                srv.risk_score,
                render_cell_trunc_tip(&issue_txt, "", 32),
                render_cell_trunc_tip(&pattern_txt, "", 26),
                render_cell_trunc_tip(&action_txt, "", 28),
            ));
        }
        html.push_str("        </tbody>\n      </table>\n    </div>\n");
    }
    html.push_str("  </section>\n");

    // Automatic Deduplication Notice (when sibling .evtx + .evtx.zip or overlapping EVTX records were skipped)
    if report.duplicate_files_skipped > 0 || report.duplicate_events_skipped > 0 {
        html.push_str(&format!(
            r##"  <div class="panel" style="margin-bottom:16px;">
    <strong>{}</strong>: {}
  </div>
"##,
            escape_xml(loc.pick("Automatic Deduplication Applied", "자동 중복 제거 적용 안내")),
            escape_xml(loc.pick(
                &format!(
                    "Skipped {} duplicate file/archive member(s) (e.g., sibling .evtx + .evtx.zip) and {} overlapping EVTX record(s) to guarantee accurate non-duplicated metrics.",
                    report.duplicate_files_skipped, report.duplicate_events_skipped
                ),
                &format!(
                    "동일 폴더 내 중복 파일/압축 아카이브 멤버(.evtx + .evtx.zip 등) {}건 및 중복 EVTX 레코드 {}건을 자동 제외하여 2배 중복 계수를 방지했습니다.",
                    report.duplicate_files_skipped, report.duplicate_events_skipped
                ),
            )),
        ));
    }

    // Pre-Ransomware 6-Stage Early-Warning & Read-Only PowerShell Investigation Toolkit
    if !onto.pre_ransomware_stages.is_empty() {
        let mut stage_chips = String::new();
        let observed_keys: std::collections::BTreeSet<&str> = onto
            .pre_ransomware_stages
            .iter()
            .filter_map(|s| s.split('|').next())
            .collect();
        let all_stages = [
            ("recon_spray", "1. AD 정찰·열거", "1. AD Recon/Spray"),
            ("cred_tier0", "2. 자격증명·Tier-0", "2. Creds/Tier-0"),
            ("defense_evasion", "3. 백신·백업 무력화", "3. Defense/Backup"),
            ("rmm_exfil", "4. RMM·유출", "4. RMM/Exfil"),
            ("mass_deploy_prep", "5. GPO·SYSVOL 배포준비", "5. GPO/Lateral Prep"),
            ("encryption_impact", "6. 암호화·파괴", "6. Encryption/Wiper"),
        ];
        for (k, ko, en) in all_stages {
            let hit = observed_keys.contains(k);
            let cls = if hit { "pill pill-crit" } else { "pill pill-ok" };
            let state = if hit {
                loc.pick("Observed", "관측됨")
            } else {
                loc.pick("Not seen", "미관측")
            };
            stage_chips.push_str(&format!(
                r##"<span class="{cls}"><span class="dot"></span>{} · {}</span> "##,
                escape_xml(loc.pick(en, ko)),
                escape_xml(state),
            ));
        }
        html.push_str(&format!(
            r##"  <div class="panel" style="margin-bottom:16px;">
    <h3 class="panel-title">{} ({}/6)</h3>
    <div class="tag-strip" style="margin-bottom:10px;">{stage_chips}</div>
    <p class="muted" style="margin:0 0 8px 0;">{}</p>
    <div class="mono" style="font-size:12px;background:#f8fafc;border:1px solid #e2e8f0;border-radius:8px;padding:10px;overflow-x:auto;white-space:pre-wrap;">{}</div>
  </div>
"##,
            escape_xml(loc.pick(
                "Pre-Ransomware Kill-Chain Early-Warning Tracker & Read-Only Triage Toolkit",
                "랜섬웨어 전조 6단계 조기경보 현황 · 읽기전용 PowerShell 현장 조사 가이드"
            )),
            onto.pre_ransomware_stages.len(),
            escape_xml(loc.pick(
                "Generate and execute the 100% read-only tailored PowerShell triage & additional log collection scripts on Domain Controllers/suspect hosts, then ingest the resulting folder in Round 2:",
                "아래 명령으로 의심 계정·IP·호스트가 자동 반영된 100% 읽기전용 PowerShell 현장 조사 및 추가 로그 수집 스크립트를 생성·실행한 뒤, 생성 폴더를 Round-2 재분석에 투입하세요:"
            )),
            escape_xml(
                "fdai-log-win.exe analyze <logs_dir> --emit-collect-script collect_extra.ps1 --emit-triage-script investigate_incident.ps1\n# Round-2 unified re-analysis after running scripts on DC / target servers:\nfdai-log-win.exe analyze <logs_dir> --extra-input <fdai_triage_folder> --report-xlsx round2_report.xlsx"
            ),
        ));
    }
    html.push_str(&format!(
        r##"  <div class="kpi-grid">
    <div class="kpi-card">
      <div class="kpi-label">{}</div>
      <div class="kpi-value">{}</div>
      <div class="kpi-sub">{} {}</div>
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
      <div class="kpi-value">{}%</div>
      <div class="kpi-sub">{} {} · {} {}</div>
    </div>
  </div>
"##,
        escape_xml(loc.pick("Correlated Security Incidents", "정리된 주요 보안 사건")),
        onto.deduplicated_episode_count,
        escape_xml(loc.pick("Consolidated from raw detections:", "원본 탐지 이벤트 통합:")),
        format_u64_commas(onto.raw_alerts_evaluated),
        escape_xml(loc.pick("Immediate Action / Investigation", "즉시 대응 / 정밀 점검")),
        onto.confirmed_intrusion_episodes,
        onto.suspected_compromise_episodes,
        escape_xml(loc.pick("Affected servers", "조치 필요 서버")),
        problem_srv_cnt,
        escape_xml(loc.pick("Extracted IoCs", "차단 참고 IoC")),
        report.extracted_iocs.len(),
        escape_xml(loc.pick("Blocked / Routine Operational", "방어 성공(차단) / 일반 오류")),
        onto.deflected_probe_episodes,
        onto.operational_noise_episodes,
        escape_xml(loc.pick(
            "Separated from active compromises (no execution impact)",
            "실제 실행 영향이 없는 시도·운영 오류를 별도 분류"
        )),
        escape_xml(loc.pick("Log Coverage Completeness", "6대 보안 로그 점검률")),
        onto.telemetry_completeness_pct,
        escape_xml(loc.pick("Checks run", "수행 검사 항목")),
        report.inspection_checklist.len(),
        escape_xml(loc.pick("Additional logs recommended", "추가 수집 권장")),
        report.missing_log_requests.len(),
    ));

    // Quick navigation bar
    html.push_str(&format!(
        r##"  <nav class="toc-bar" aria-label="Sections">
    <a class="toc-link" href="#overview">00 · {}</a>
    <a class="toc-link" href="#playbook">01 · {}</a>
    <a class="toc-link" href="#attack-map">02 · {}</a>
    <a class="toc-link" href="#killchain">03 · {}</a>
    <a class="toc-link" href="#incidents">04 · {}</a>
    <a class="toc-link" href="#patterns">05 · {}</a>
    <a class="toc-link" href="#coverage">06 · {}</a>
    <a class="toc-link" href="#glossary">07 · {}</a>
  </nav>
"##,
        escape_xml(loc.pick("Logs & Servers", "로그·서버 요약")),
        escape_xml(loc.pick("Action Roadmap", "최우선 조치")),
        escape_xml(loc.pick("Attack Path Map", "공격 경로 도식")),
        escape_xml(loc.pick("Kill-Chain & Trend", "공격 단계·추이")),
        escape_xml(loc.pick("Security Incidents", "주요 사건 분석")),
        escape_xml(loc.pick("Patterns & IoCs", "탐지 패턴 해설")),
        escape_xml(loc.pick("Log Coverage", "로그 점검 범위")),
        escape_xml(loc.pick("Terms & Guide", "용어·패턴 사전")),
    ));

    // Chapter 01: Priority Remediation Roadmap
    let p0_cnt = onto.priority_remediations.iter().filter(|r| r.priority == "P0").count();
    let p1_cnt = onto.priority_remediations.iter().filter(|r| r.priority == "P1").count();
    let p2_cnt = onto.priority_remediations.iter().filter(|r| r.priority == "P2").count();
    let p3_cnt = onto.priority_remediations.iter().filter(|r| r.priority == "P3").count();
    let total_steps: usize = onto
        .priority_remediations
        .iter()
        .map(|r| r.concrete_steps_ko.len())
        .sum();

    html.push_str(&format!(
        r##"  <section class="chapter" id="playbook">
    <div class="chapter-head">
      <h2>{}</h2>
      <span class="chapter-num">01 · RESPONSE PRIORITY</span>
    </div>
    <p class="chapter-desc">{}</p>
    <div class="priority-rail">
      <div class="priority-tier">
        <div class="priority-tier-head"><span class="pill pill-crit"><span class="dot"></span>P0</span><span class="priority-tier-sla">{}</span></div>
        <div class="priority-tier-count">{}</div>
      </div>
      <div class="priority-tier">
        <div class="priority-tier-head"><span class="pill pill-high"><span class="dot"></span>P1</span><span class="priority-tier-sla">{}</span></div>
        <div class="priority-tier-count">{}</div>
      </div>
      <div class="priority-tier">
        <div class="priority-tier-head"><span class="pill pill-med"><span class="dot"></span>P2</span><span class="priority-tier-sla">{}</span></div>
        <div class="priority-tier-count">{}</div>
      </div>
      <div class="priority-tier">
        <div class="priority-tier-head"><span class="pill pill-ok"><span class="dot"></span>P3</span><span class="priority-tier-sla">{}</span></div>
        <div class="priority-tier-count">{}</div>
      </div>
    </div>
    <div class="progress-bar-wrap">
      <span class="progress-label">{}</span>
      <div class="progress-track"><div class="progress-fill" id="play-progress-fill"></div></div>
      <span class="progress-stat" id="play-progress-stat">0 / {total_steps} (0%)</span>
    </div>
    <div class="playbook-list">
"##,
        escape_xml(loc.pick(
            "What to Fix First — Prioritized Response Roadmap",
            "어떤 문제부터 조치해야 하는가 — 우선순위 대응 로드맵"
        )),
        escape_xml(loc.pick(
            "Ordered by verified execution impact and blast radius (P0 Immediate -> P1 Verify -> P2 Harden -> P3 Hygiene). Check off each step as completed.",
            "실제 실행 영향과 확산 위험도를 기준으로 P0(즉시 격리) → P1(긴급 검증) → P2(방어 강화) → P3(상시 관리) 순으로 정리했습니다. 완료한 항목을 체크하며 진행할 수 있습니다."
        )),
        escape_xml(loc.pick("<= 15m Contain", "15분 이내 격리")),
        p0_cnt,
        escape_xml(loc.pick("<= 1h Verify", "1시간 이내 검증")),
        p1_cnt,
        escape_xml(loc.pick("<= 24h Harden", "24시간 방어강화")),
        p2_cnt,
        escape_xml(loc.pick("Weekly Hygiene", "상시 감사유지")),
        p3_cnt,
        escape_xml(loc.pick("Remediation Progress", "조치 완료 진행률")),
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
        // fdai-ignore: fdai-ql/rust-xss-format reason=log text goes through escape_xml or render_rich_text; the rest is fixed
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
            render_rich_text(&why_txt),
        ));
        for (s_idx, st) in steps.iter().enumerate() {
            let cid = format!("chk-{}-{s_idx}", item.order);
            // fdai-ignore: fdai-ql/rust-xss-format reason=log text goes through escape_xml or render_rich_text; the rest is fixed
            html.push_str(&format!(
                r##"          <li><input type="checkbox" id="{cid}" data-play><label for="{cid}">{}</label></li>
"##,
                render_rich_text(&redact(st))
            ));
        }
        html.push_str(&format!(
            r##"        </ul>
        <div class="play-footer">
          <span>{}: {}</span>
          <span>{}: {}</span>
        </div>
      </article>
"##,
            escape_xml(loc.pick("Target Scope", "조치 대상")),
            render_trunc_tip(&masked_scope, "mono-chip", 42),
            escape_xml(loc.pick("Completion Check", "완료 확인 기준")),
            render_rich_text(&verify_txt),
        ));
    }
    html.push_str("    </div>\n  </section>\n");

    // Chapter 02: Attack Path Relationship Diagram & Risk Driver Breakdown
    html.push_str(&format!(
        r##"  <section class="chapter" id="attack-map">
    <div class="chapter-head">
      <h2>{}</h2>
      <span class="chapter-num">02 · ATTACK PATH &amp; RISK DRIVERS</span>
    </div>
    <p class="chapter-desc">{}</p>
    <div class="panel">
      <div class="svg-wrap">{graph_svg}</div>
    </div>
    <div class="panel">
      <div class="svg-wrap">{compression_svg}</div>
    </div>
  </section>
"##,
        escape_xml(loc.pick(
            "Attack Path Relationship Map & Risk Drivers",
            "공격 경로 · 자산 연관 도식 및 위험 요인 분석"
        )),
        escape_xml(loc.pick(
            "Visualizes how external IPs, web endpoints, accounts, and internal servers (AD DC / Exchange) connect from left to right. Hover any node for full details.",
            "출발지 IP·웹 경로·계정·대상 서버(AD DC/Exchange 포함)·침해 영향을 좌→우 흐름으로 시각화했습니다. 회색 점선은 차단된 무영향 시도, 빨강/주황 실선은 실행 확인 또는 고위험 연관 경로이며 각 노드에 마우스를 올리면 전체 정보를 확인할 수 있습니다."
        )),
    ));

    // Chapter 03: Attack Lifecycle Heatmap & Daily Trend
    html.push_str(&format!(
        r##"  <section class="chapter" id="killchain">
    <div class="chapter-head">
      <h2>{}</h2>
      <span class="chapter-num">03 · ATTACK LIFECYCLE &amp; TIMELINE</span>
    </div>
    <p class="chapter-desc">{}</p>
    <div class="panel">
      <div class="svg-wrap">{stage_svg}</div>
    </div>
"##,
        escape_xml(loc.pick(
            "MITRE ATT&CK Stage Heatmap & Daily Timeline",
            "공격 단계별(MITRE ATT&CK) 탐지 현황 및 일자별 추이"
        )),
        escape_xml(loc.pick(
            "Hover any stage box to read what that attack phase means.",
            "해킹 공격의 8개 진행 단계별 탐지 건수입니다. 각 단계 박스에 마우스를 올리면 해당 단계의 의미와 위험성을 바로 확인할 수 있습니다."
        )),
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

    // Chapter 04: Prioritized Security Incidents (with interactive status filter & rich tag tooltips)
    html.push_str(&format!(
        r##"  <section class="chapter" id="incidents">
    <div class="chapter-head">
      <h2>{}</h2>
      <span class="chapter-num">04 · PRIORITIZED INCIDENTS</span>
    </div>
    <p class="chapter-desc">{}</p>
    <div class="filter-bar" role="group" aria-label="Incident filter">
      <button class="filter-btn active" data-ep-filter="all">{} ({})</button>
      <button class="filter-btn" data-ep-filter="confirmed">{} ({})</button>
      <button class="filter-btn" data-ep-filter="suspected">{} ({})</button>
      <button class="filter-btn" data-ep-filter="deflected">{} ({})</button>
      <button class="filter-btn" data-ep-filter="noise">{} ({})</button>
    </div>
    <div class="episode-grid">
"##,
        escape_xml(loc.pick("Prioritized Security Incidents", "주요 보안 사건 상세 분석")),
        escape_xml(loc.pick(
            "Related alerts sharing the same source IP or account are grouped into one clear incident. Hover stage or rule badges to see detailed explanations.",
            "동일 공격자 IP 또는 계정에서 발생한 반복 탐지를 사건 단위로 묶어 정리했습니다. 단계·규칙 태그에 마우스를 올리면 각 공격 기법의 상세 설명이 즉시 표시됩니다."
        )),
        escape_xml(loc.pick("All", "전체")),
        onto.episodes.len(),
        escape_xml(loc.pick("Immediate Action", "즉시 대응 필요")),
        onto.confirmed_intrusion_episodes,
        escape_xml(loc.pick("Needs Investigation", "정밀 점검 필요")),
        onto.suspected_compromise_episodes,
        escape_xml(loc.pick("Blocked (No Impact)", "방어 성공(차단)")),
        onto.deflected_probe_episodes,
        escape_xml(loc.pick("Operational / Routine", "일반 운영 오류")),
        onto.operational_noise_episodes,
    ));
    if onto.episodes.is_empty() {
        html.push_str(&format!(
            r##"      <div class="panel"><span class="pill pill-ok"><span class="dot"></span>{}</span></div>
"##,
            escape_xml(loc.pick(
                "Zero security incidents observed across the analyzed log window.",
                "분석 대상 로그에서 보안 침해 사건이 탐지되지 않았습니다."
            ))
        ));
    } else {
        for ep in &onto.episodes {
            let e_cls = epistemic_pill_class(ep.epistemic_status);
            let s_cls = severity_pill_class(ep.severity);
            let e_key = ep.epistemic_status.filter_key();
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
                    .take(6)
                    .map(|h| masker.mask_host(h))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            let mut tags_html = String::new();
            let mut seen_stage_labels: std::collections::BTreeSet<&'static str> =
                std::collections::BTreeSet::new();
            for st in ep.mitre_stages.iter().take(6) {
                let (st_name, st_desc) = stage_label_and_explanation(st, loc);
                if !seen_stage_labels.insert(st_name) {
                    continue;
                }
                let tip = format!("{st_name}: {st_desc}");
                tags_html.push_str(&format!(
                    r##"<span class="tag-chip tip-trigger" tabindex="0" data-tip="{}">{}</span>"##,
                    escape_xml(&tip),
                    escape_xml(st_name)
                ));
            }
            for r in ep.rule_ids.iter().take(6) {
                let (t_en, t_ko, _mitre, w_en, w_ko) = lookup_rule_display(r);
                let tip = format!(
                    "[{r}] {}\n{}",
                    loc.pick(&t_en, &t_ko),
                    loc.pick(&w_en, &w_ko)
                );
                tags_html.push_str(&format!(
                    r##"<span class="tag-chip tip-trigger" tabindex="0" data-tip="{}">{}</span>"##,
                    escape_xml(&tip),
                    escape_xml(r)
                ));
            }
            // fdai-ignore: fdai-ql/rust-xss-format reason=log text goes through escape_xml or render_rich_text; the rest is fixed
            html.push_str(&format!(
                r##"      <article class="ep-card" data-ep-status="{e_key}">
        <div class="ep-head">
          <h3 class="ep-title">[{}] {}</h3>
          <div class="pill-row">
            <span class="pill {e_cls}"><span class="dot"></span>{}</span>
            <span class="pill {s_cls}">{} · {}/100</span>
          </div>
        </div>
        <div class="ep-meta">
          <span>{}: <strong>{}</strong></span>
          <span>{}: {}</span>
          <span>{}: {}</span>
          <span>{}: {} ~ {}</span>
        </div>
        <div class="tag-strip">{tags_html}</div>
        <div class="ep-rationale"><strong>{}:</strong> {}</div>
        <div style="font-size:13.5px;"><strong>{}:</strong> {}</div>
        {}
      </article>
"##,
                escape_xml(&ep.episode_id),
                escape_xml(&title_txt),
                escape_xml(e_lbl),
                escape_xml(&ep.severity.as_str().to_ascii_uppercase()),
                ep.risk_score,
                escape_xml(loc.pick("Key Subject", "핵심 행위 주체")),
                escape_xml(&masked_pivot),
                escape_xml(loc.pick("Affected Servers", "관련 서버")),
                render_trunc_tip(&masked_hosts, "trunc-sm", 26),
                escape_xml(loc.pick("Matched Events", "연관 이벤트")),
                format_u64_commas(ep.raw_alert_count),
                escape_xml(loc.pick("Timeframe", "발생 기간")),
                escape_xml(&ep.first_seen_display),
                escape_xml(&ep.last_seen_display),
                escape_xml(loc.pick("Assessment Details", "분석 판정 근거")),
                render_rich_text(&rationale),
                escape_xml(loc.pick("Recommended First Action", "권장 1차 조치")),
                render_rich_text(&first_step),
                render_sample_evidence_html(&ep.sample_evidence, &masker, loc),
            ));
        }
    }
    html.push_str("    </div>\n  </section>\n");

    // Chapter 05: Detected Attack Patterns with Plain-Language Explanations, IoCs & Evidence Integrity
    html.push_str(&format!(
        r##"  <section class="chapter" id="patterns">
    <div class="chapter-head">
      <h2>{}</h2>
      <span class="chapter-num">05 · PATTERNS, IOCS &amp; EVIDENCE</span>
    </div>
    <p class="chapter-desc">{}</p>
"##,
        escape_xml(loc.pick(
            "Detected Attack Patterns (Detailed Guide), Reference IoCs & Analyzed Files",
            "탐지된 공격 패턴 상세 해설 · 차단 참고 IoC · 분석 파일 무결성"
        )),
        escape_xml(loc.pick(
            "Every triggered pattern includes plain-language explanations of how it works, its risk impact, how to distinguish legitimate activity, and immediate containment steps.",
            "탐지된 각 공격 패턴에 대해 '무슨 공격인지 · 왜 위험한지 · 정상 작업 구분 기준 · 즉시 조치 방법'을 쉽게 정리했습니다. 말줄임된 경로·해시·명령어는 마우스를 올리면 전체 내용이 즉시 표시됩니다."
        )),
    ));

    if !report.rule_summaries.is_empty() {
        html.push_str(&format!(
            r##"    <div class="panel">
      <div class="table-controls">
        <h3 class="panel-title" style="margin:0;">{} ({})</h3>
        <input class="search-input" type="search" id="rule-filter" placeholder="{}">
      </div>
      <div class="table-scroll">
      <table id="rules-table">
        <thead>
          <tr>
            <th>{}</th>
            <th>{}</th>
            <th>{}</th>
            <th>{}</th>
            <th class="num">{}</th>
          </tr>
        </thead>
        <tbody>
"##,
            escape_xml(loc.pick("Triggered Attack Patterns", "탐지된 공격 패턴 상세 해설")),
            report.rule_summaries.len(),
            escape_xml(loc.pick("Search pattern, MITRE ID, or description...", "공격 패턴명, 규칙 ID, MITRE 검색...")),
            escape_xml(loc.pick("Severity", "심각도")),
            escape_xml(loc.pick("Rule / MITRE", "규칙 · MITRE")),
            escape_xml(loc.pick("Pattern & Explanation", "공격 패턴 및 상세 설명")),
            escape_xml(loc.pick("Legitimate Check & Action", "정상 구분 기준 및 조치 방법")),
            escape_xml(loc.pick("Hits", "건수")),
        ));
        for rs in report.rule_summaries.iter().take(50) {
            let spec = lookup_rule(&rs.rule_id);
            let (disp_en, disp_ko, disp_mitre, disp_what_en, disp_what_ko) =
                lookup_rule_display(&rs.rule_id);
            let title_disp = loc.pick(&disp_en, &disp_ko);
            let what_txt = loc.pick(&disp_what_en, &disp_what_ko);
            let sev = rs.severity.unwrap_or(spec.severity);
            let s_cls = severity_pill_class(sev);
            let impact_txt = spec.impact(loc);
            let check_txt = spec.fp_check(loc);
            let rem_txt = spec.remediation(loc);
            let full_explain_tip = format!(
                "[{}] {title_disp}\n• {}: {what_txt}\n• {}: {impact_txt}",
                rs.rule_id,
                loc.pick("Mechanism", "공격 원리"),
                loc.pick("Impact", "위험 영향"),
            );
            // fdai-ignore: fdai-ql/rust-xss-format reason=log text goes through escape_xml or render_rich_text; the rest is fixed
            html.push_str(&format!(
                r##"          <tr>
            <td><span class="pill {s_cls}"><span class="dot"></span>{}</span></td>
            <td class="mono"><strong>{}</strong><div class="muted">{} · {}</div></td>
            <td>
              <div><strong class="tip-trigger" tabindex="0" data-tip="{}">{}</strong></div>
              <div class="pattern-detail-sub">{}</div>
              <div class="pattern-meta-row"><span><strong>{}:</strong> {}</span></div>
              {}
            </td>
            <td>
              <div class="pattern-detail-sub" style="margin-top:0;"><strong>{}:</strong> {}</div>
              <div class="pattern-detail-sub"><strong>{}:</strong> {}</div>
            </td>
            <td class="num"><strong>{}</strong></td>
          </tr>
"##,
                escape_xml(&sev.as_str().to_ascii_uppercase()),
                escape_xml(&rs.rule_id),
                escape_xml(&disp_mitre),
                escape_xml(spec.mitre_tactic),
                escape_xml(&full_explain_tip),
                escape_xml(title_disp),
                render_rich_text(what_txt),
                escape_xml(loc.pick("Risk", "위험 영향")),
                render_rich_text(impact_txt),
                render_sample_evidence_html(&rs.sample_evidence, &masker, loc),
                escape_xml(loc.pick("Check", "정상 구분")),
                render_rich_text(check_txt),
                escape_xml(loc.pick("Action", "권장 조치")),
                render_rich_text(rem_txt),
                format_u64_commas(rs.count),
            ));
        }
        html.push_str("        </tbody>\n      </table>\n      </div>\n    </div>\n");
    }

    if !report.extracted_iocs.is_empty() {
        html.push_str(&format!(
            r##"    <div class="panel">
      <h3 class="panel-title">{} ({})</h3>
      <div class="table-scroll">
      <table>
        <thead>
          <tr>
            <th>{}</th>
            <th>{}</th>
            <th>{}</th>
            <th class="num">{}</th>
            <th>{}</th>
            <th></th>
          </tr>
        </thead>
        <tbody>
"##,
            escape_xml(loc.pick("Extracted Reference IoCs (Blocking & Investigation)", "추출된 침해 지표 (IoC · 방화벽/AD/EDR 차단 참고)")),
            report.extracted_iocs.len(),
            escape_xml(loc.pick("Type", "유형")),
            escape_xml(loc.pick("Indicator Value", "침해 지표 값")),
            escape_xml(loc.pick("Severity", "심각도")),
            escape_xml(loc.pick("Hits", "건수")),
            escape_xml(loc.pick("Recommended Action", "권장 조치")),
        ));
        for ioc in report.extracted_iocs.iter().take(35) {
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
            <td><span class="pill {s_cls}"><span class="dot"></span>{}</span></td>
            <td class="num">{}</td>
            <td>{}</td>
            <td><button class="copy-btn" data-copy="{}">{}</button></td>
          </tr>
"##,
                escape_xml(&ioc.ioc_type),
                render_trunc_tip(&masked_val, "", 38),
                escape_xml(&ioc.severity.as_str().to_ascii_uppercase()),
                format_u64_commas(ioc.hit_count),
                render_trunc_tip(&action, "trunc-wide", 58),
                escape_xml(&masked_val),
                escape_xml(loc.pick("Copy", "복사")),
            ));
        }
        html.push_str("        </tbody>\n      </table>\n      </div>\n    </div>\n");
    }

    // Analyzed Evidence Files Table
    html.push_str(&format!(
        r##"    <div class="panel">
      <h3 class="panel-title">{} ({})</h3>
      <div class="table-scroll">
      <table>
        <thead>
          <tr>
            <th>{}</th>
            <th>{}</th>
            <th class="num">{}</th>
            <th class="num">{}</th>
            <th>{}</th>
            <th>SHA-256</th>
          </tr>
        </thead>
        <tbody>
"##,
        escape_xml(loc.pick("Analyzed Evidence Files (SHA-256 Integrity)", "분석한 원본 로그 파일 목록 및 무결성 (SHA-256)")),
        report.file_coverage.len(),
        escape_xml(loc.pick("File Path", "파일 경로")),
        escape_xml(loc.pick("Log Type", "로그 유형")),
        escape_xml(loc.pick("Events", "이벤트 수")),
        escape_xml(loc.pick("Size", "용량")),
        escape_xml(loc.pick("Status", "상태")),
    ));
    for fc in report.file_coverage.iter().take(50) {
        let sha_short = &fc.sha256_hex[..16.min(fc.sha256_hex.len())];
        let fmt_lbl = crate::glossary::format_display_label(&fc.format, loc);
        html.push_str(&format!(
            r##"          <tr>
            <td class="mono">{}</td>
            <td>{}</td>
            <td class="num">{}</td>
            <td class="num">{}</td>
            <td>{}</td>
            <td class="mono muted"><span class="tip-trigger" tabindex="0" data-tip="SHA-256: {}">{}…</span></td>
          </tr>
"##,
            render_trunc_tip(&fc.path, "trunc-wide", 48),
            escape_xml(fmt_lbl),
            format_u64_commas(fc.events_seen),
            escape_xml(&format_bytes(fc.file_size_bytes)),
            escape_xml(&fc.status),
            escape_xml(&fc.sha256_hex),
            escape_xml(sha_short),
        ));
    }
    html.push_str("        </tbody>\n      </table>\n      </div>\n    </div>\n  </section>\n");

    // Chapter 06: Log Coverage, Separated Low-Impact Events & Recommended Additional Logs
    html.push_str(&format!(
        r##"  <section class="chapter" id="coverage">
    <div class="chapter-head">
      <h2>{}</h2>
      <span class="chapter-num">06 · LOG COVERAGE ({}%)</span>
    </div>
    <p class="chapter-desc">{}</p>
"##,
        escape_xml(loc.pick(
            "Log Coverage Matrix & Additional Recommended Logs",
            "로그 점검 범위 현황 및 추가 확인 권장 사항"
        )),
        onto.telemetry_completeness_pct,
        escape_xml(loc.pick(
            "Shows which of the 6 core on-premises security log layers were included, which attempts were blocked without impact, and which additional logs help complete the investigation.",
            "온프레미스 6대 핵심 보안 로그 중 이번 분석에 포함된 범위와, 실제 영향 없이 차단·분리된 내역 및 추가 확보를 권장하는 로그 목록입니다."
        )),
    ));
    if !telemetry_svg.is_empty() {
        html.push_str(&format!(
            r##"    <div class="panel">
      <div style="display:flex;justify-content:space-between;align-items:baseline;margin-bottom:10px;gap:12px;flex-wrap:wrap;">
        <h3 class="panel-title" style="margin:0;">{}</h3>
        <span class="pill pill-accent"><span class="dot"></span>{}: {}%</span>
      </div>
      <div class="svg-wrap">{telemetry_svg}</div>
    </div>
"##,
            escape_xml(loc.pick("6-Layer On-Premises Log Coverage Status", "온프레미스 6대 핵심 보안 로그 수집 현황")),
            escape_xml(loc.pick("Coverage", "점검 충족률")),
            onto.telemetry_completeness_pct,
        ));
    }
    html.push_str(&format!(
        r##"    <div class="panel">
      <h3 class="panel-title">{} ({})</h3>
"##,
        escape_xml(loc.pick("Multi-Layer Correlated Detections", "다계층 연관 공격 탐지 내역")),
        onto.cross_layer_inferences.len(),
    ));
    if onto.cross_layer_inferences.is_empty() {
        html.push_str(&format!(
            "<p class=\"muted\" style=\"font-size:13px;margin:0;\">{}</p>",
            escape_xml(loc.pick(
                "No multi-layer chained intrusion patterns were detected across separate log sources.",
                "서로 다른 로그 계층(웹·호스트·AD)을 넘나드는 연쇄 침해 패턴은 발견되지 않았습니다."
            ))
        ));
    } else {
        html.push_str("      <div class=\"insight-grid\">\n");
        for inf in &onto.cross_layer_inferences {
            let p_cls = severity_pill_class(inf.severity);
            let title_txt = redact(loc.pick(&inf.title_en, &inf.title_ko));
            let reason = redact(loc.pick(&inf.reasoning_en, &inf.reasoning_ko));
            html.push_str(&format!(
                r##"        <div class="ep-rationale" style="margin:0;">
          <div style="margin-bottom:6px;display:flex;align-items:center;gap:8px;flex-wrap:wrap;"><span class="pill {p_cls}"><span class="dot"></span>{}</span> <strong>{}</strong></div>
          <div>{}</div>
        </div>
"##,
                escape_xml(&inf.severity.as_str().to_ascii_uppercase()),
                escape_xml(&title_txt),
                render_rich_text(&reason),
            ));
        }
        html.push_str("      </div>\n");
    }
    html.push_str("    </div>\n");

    html.push_str(&format!(
        r##"    <div class="panel">
      <h3 class="panel-title">{} ({})</h3>
"##,
        escape_xml(loc.pick("Blocked Attempts & Operational Errors (No Compromise)", "차단된 시도 · 일반 운영 오류 분류 내역")),
        onto.refutations.len(),
    ));
    if onto.refutations.is_empty() {
        html.push_str(&format!(
            "<p class=\"muted\" style=\"font-size:13px;margin:0;\">{}</p>",
            escape_xml(loc.pick(
                "No blocked or routine operational items required separate classification.",
                "별도 분리된 차단 시도 또는 일반 운영 오류 항목이 없습니다."
            ))
        ));
    } else {
        html.push_str("      <div class=\"insight-grid\">\n");
        for r in onto.refutations.iter().take(12) {
            let subj = mask_by_kind(&masker, &r.subject_mask_kind, &r.subject);
            let reason = redact(loc.pick(&r.reason_en, &r.reason_ko));
            html.push_str(&format!(
                r##"        <div class="ep-rationale" style="margin:0;">
          <div class="mono" style="font-weight:700;margin-bottom:4px;color:var(--ink);">{} · {} ({}건)</div>
          <div>{}</div>
        </div>
"##,
                escape_xml(&r.refutation_id),
                escape_xml(&subj),
                r.raw_alert_count,
                render_rich_text(&reason)
            ));
        }
        html.push_str("      </div>\n");
    }
    html.push_str("    </div>\n");

    if !report.missing_log_requests.is_empty() {
        html.push_str(&format!(
            r##"    <div class="panel">
      <h3 class="panel-title">{} ({})</h3>
      <div class="table-scroll">
      <table class="data-table">
        <colgroup>
          <col style="width:10%">
          <col style="width:15%">
          <col style="width:20%">
          <col style="width:27%">
          <col style="width:28%">
        </colgroup>
        <thead>
          <tr>
            <th>{}</th>
            <th>{}</th>
            <th>{}</th>
            <th>{}</th>
            <th>{}</th>
          </tr>
        </thead>
        <tbody>
"##,
            escape_xml(loc.pick("Recommended Additional Logs for Complete Verification", "정밀 교차 확인을 위한 추가 수집 권장 로그")),
            report.missing_log_requests.len(),
            escape_xml(loc.pick("Priority", "우선순위")),
            escape_xml(loc.pick("Target Servers", "대상 서버")),
            escape_xml(loc.pick("Recommended Log Type", "추가 권장 로그")),
            escape_xml(loc.pick("Reason", "권장 사유")),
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
            <td><span class="pill {p_cls}"><span class="dot"></span>{}</span></td>
            <td class="mono">{}</td>
            <td><strong>{}</strong></td>
            <td>{}</td>
            <td><div class="cmd-cell">{} <button class="copy-btn" data-copy="{}">{}</button></div></td>
          </tr>
"##,
                escape_xml(&req.priority),
                render_cell_trunc_tip(&hosts, "", 20),
                escape_xml(log_type),
                render_cell_trunc_tip(&reason, "", 38),
                render_cell_trunc_tip(&req.collection_command, "mono-chip", 26),
                escape_xml(&req.collection_command),
                escape_xml(loc.pick("Copy", "복사")),
            ));
        }
        html.push_str("        </tbody>\n      </table>\n      </div>\n    </div>\n");
    }
    html.push_str("  </section>\n");

    // Chapter 07: Security Terms & Attack Pattern Reference Guide (Glossary)
    let glossary_items = ordered_glossary_entries(report);
    html.push_str(&format!(
        r##"  <section class="chapter" id="glossary">
    <div class="chapter-head">
      <h2>{}</h2>
      <span class="chapter-num">07 · SECURITY TERMS &amp; PATTERN GUIDE</span>
    </div>
    <div class="table-controls">
      <p class="chapter-desc" style="margin:0;">{}</p>
      <input class="search-input" type="search" id="glossary-filter" placeholder="{}">
    </div>
    <div class="glossary-grid" id="glossary-grid">
"##,
        escape_xml(loc.pick(
            "Security Terms, Attack Patterns & Key Event ID Guide",
            "주요 보안 용어 · 공격 패턴 · 핵심 이벤트 ID 상세 해설"
        )),
        escape_xml(loc.pick(
            "Plain-language guide to report terms, Windows/AD/Exchange/Web attack techniques, and critical Windows Event IDs. Patterns detected in this run are highlighted first.",
            "보고서에 등장하는 보안 전문 용어, 주요 온프레미스 공격 기법, 핵심 Windows 이벤트 ID의 의미와 대응 방법을 알기 쉽게 정리했습니다. 이번 분석에서 탐지된 패턴을 우선 강조해 보여줍니다."
        )),
        escape_xml(loc.pick("Search term, attack pattern, or Event ID...", "용어, 공격 기법, 이벤트 ID 검색...")),
    ));
    for (entry, is_detected) in glossary_items {
        let card_cls = if is_detected {
            "glossary-card is-detected"
        } else {
            "glossary-card"
        };
        let cat = loc.pick(entry.category_en, entry.category_ko);
        let term = loc.pick(entry.term_en, entry.term_ko);
        let summary = loc.pick(entry.summary_en, entry.summary_ko);
        let risk = loc.pick(entry.risk_en, entry.risk_ko);
        let action = loc.pick(entry.action_en, entry.action_ko);
        let badge_html = if is_detected {
            format!(
                r##"<span class="pill pill-high"><span class="dot"></span>{}</span>"##,
                escape_xml(loc.pick("Detected in this run", "이번 분석에서 탐지됨"))
            )
        } else {
            format!(r##"<span class="pill">{}</span>"##, escape_xml(cat))
        };
        html.push_str(&format!(
            r##"      <article class="{card_cls}" data-glossary-card>
        <div class="glossary-head">
          <h3 class="glossary-term">{}</h3>
          {badge_html}
        </div>
        <p class="glossary-body">{}</p>
        <div class="glossary-meta">
          <div><strong>{}:</strong> {}</div>
          <div><strong>{}:</strong> {}</div>
        </div>
      </article>
"##,
            escape_xml(term),
            render_rich_text(summary),
            escape_xml(loc.pick("Why it matters", "위험성")),
            render_rich_text(risk),
            escape_xml(loc.pick("How to respond", "확인 · 대응")),
            render_rich_text(action),
        ));
    }
    html.push_str(&integrity_panel::render(&report.evidence_integrity, loc));
    html.push_str("    </div>\n  </section>\n");

    // Invariant Defense Proof-Carrying 4-State Verdict, Min-Cut & Canary Section
    let sd = &report.invariant_defense;
    if !sd.consolidated_incidents.is_empty()
        || !sd.epistemic_probe_plans.is_empty()
        || !sd.blind_spots.is_empty()
    {
        html.push_str(&format!(
            r##"  <section class="card" id="invariant-defense">
    <div class="sec-head">
      <h2>{}</h2>
      <span class="chip">PROVEN_VIOLATION: {} · EPISTEMIC_INCONCLUSIVE: {} · PROVEN_BENIGN: {} · BLIND_SPOT: {} · W1={:.2} · Invariants={}</span>
    </div>
    <table class="tbl">
      <thead><tr><th>{}</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th></tr></thead>
      <tbody>
"##,
            escape_xml(loc.pick(
                "Invariant Defense — Proof-Carrying 4-State Verdicts & Min-Cut Containment",
                "불변식 기반 정밀 탐지 — 증명서 기반 4상태 판정 · 최소 차단 경로",
            )),
            sd.confirmed_attack_count,
            sd.abstained_probe_count,
            sd.refuted_benign_count,
            sd.blind_spot_count,
            sd.topology_betti.exact_wasserstein_1_distance,
            sd.formal_invariants_hold,
            escape_xml(loc.pick("Incident", "인시던트")),
            escape_xml(loc.pick("4-State Verdict", "4상태 판정")),
            escape_xml(loc.pick("Proof Witnesses / e-value", "증명서 / e-value")),
            escape_xml(loc.pick("Min-Cut Containment", "최소 차단 경로")),
            escape_xml(loc.pick("Root-Cause Summary", "근본원인 요약")),
        ));
        for inc in &sd.consolidated_incidents {
            let cut_txt = inc.containment_plan.as_ref().map_or_else(
                || String::from("-"),
                |p| {
                    format!(
                        "{} cut(s), residual={} (global_dinic={})",
                        p.cuts.len(),
                        p.residual_attack_paths_after,
                        p.is_global_dinic_min_cut
                    )
                },
            );
            let nar = loc.pick(&inc.narrative_en, &inc.narrative_ko);
            html.push_str(&format!(
                "        <tr><td>{}</td><td><span class=\"badge\">{}</span></td><td>{} witness(es) · e={:.1}</td><td>{}</td><td>{}</td></tr>\n",
                escape_xml(&inc.incident_id),
                escape_xml(inc.decision.epistemic_code()),
                inc.proof_witnesses.len(),
                inc.aci_e_value,
                escape_xml(&cut_txt),
                escape_xml(nar),
            ));
        }
        html.push_str("      </tbody>\n    </table>\n  </section>\n");
    }

    // Colophon + Singleton Instant Tooltip Element + Vanilla JS (zero external scripts)
    html.push_str(&format!(
        r##"  <footer class="colophon">
    <span>FDAI On-Premises Security Log Analyzer (<code class="ic">fdai-log-win</code> v{}) · Offline Single-File Report</span>
    <span>{}</span>
  </footer>
</div>
<div id="fdai-tooltip" role="tooltip" aria-hidden="true"></div>
<script>
(function(){{
  // 1. Live remediation progress bar
  var cbs = document.querySelectorAll('input[data-play]');
  function updateProgress() {{
    var total = cbs.length;
    var done = 0;
    cbs.forEach(function(c){{ if (c.checked) done++; }});
    var pct = total > 0 ? Math.round((done * 100) / total) : 0;
    var fill = document.getElementById('play-progress-fill');
    var stat = document.getElementById('play-progress-stat');
    if (fill) fill.style.width = pct + '%';
    if (stat) stat.textContent = done + ' / ' + total + ' (' + pct + '%)';
  }}
  cbs.forEach(function(cb){{
    cb.addEventListener('change', function(){{
      var lbl = document.querySelector('label[for="' + cb.id + '"]');
      if (lbl) lbl.classList.toggle('done', cb.checked);
      updateProgress();
    }});
  }});
  updateProgress();

  // 2. Incident status filter buttons
  document.querySelectorAll('button[data-ep-filter]').forEach(function(btn){{
    btn.addEventListener('click', function(){{
      var mode = btn.getAttribute('data-ep-filter') || 'all';
      document.querySelectorAll('button[data-ep-filter]').forEach(function(b){{
        b.classList.toggle('active', b === btn);
      }});
      document.querySelectorAll('article[data-ep-status]').forEach(function(card){{
        var st = card.getAttribute('data-ep-status') || '';
        card.style.display = (mode === 'all' || st === mode) ? '' : 'none';
      }});
    }});
  }});

  // 3. Pattern table & Glossary live search
  var rf = document.getElementById('rule-filter');
  if (rf) {{
    rf.addEventListener('input', function(){{
      var q = rf.value.toLowerCase();
      document.querySelectorAll('#rules-table tbody tr').forEach(function(tr){{
        tr.style.display = tr.textContent.toLowerCase().indexOf(q) !== -1 ? '' : 'none';
      }});
    }});
  }}
  var gf = document.getElementById('glossary-filter');
  if (gf) {{
    gf.addEventListener('input', function(){{
      var q = gf.value.toLowerCase();
      document.querySelectorAll('[data-glossary-card]').forEach(function(card){{
        card.style.display = card.textContent.toLowerCase().indexOf(q) !== -1 ? '' : 'none';
      }});
    }});
  }}

  // 4. Copy buttons
  document.querySelectorAll('button[data-copy]').forEach(function(btn){{
    btn.addEventListener('click', function(){{
      var val = btn.getAttribute('data-copy') || '';
      if (navigator.clipboard && navigator.clipboard.writeText) {{
        navigator.clipboard.writeText(val).then(function(){{
          var orig = btn.textContent;
          btn.textContent = '✓';
          setTimeout(function(){{ btn.textContent = orig; }}, 1200);
        }});
      }}
    }});
  }});

  // 5. Instant custom hover/focus tooltip for truncated values, badges, and SVG nodes
  var tip = document.getElementById('fdai-tooltip');
  var activeEl = null;
  function positionTip(x, y) {{
    if (!tip) return;
    var pad = 14;
    var rect = tip.getBoundingClientRect();
    var left = x + 14;
    var top = y + 16;
    if (left + rect.width > window.innerWidth - pad) {{
      left = Math.max(pad, x - rect.width - 14);
    }}
    if (top + rect.height > window.innerHeight - pad) {{
      top = Math.max(pad, y - rect.height - 14);
    }}
    tip.style.left = left + 'px';
    tip.style.top = top + 'px';
  }}
  function showTip(el, x, y) {{
    if (!tip || !el) return;
    var txt = el.getAttribute('data-tip');
    if (!txt) return;
    activeEl = el;
    tip.textContent = txt;
    tip.setAttribute('aria-hidden', 'false');
    tip.classList.add('visible');
    positionTip(x, y);
  }}
  function hideTip() {{
    if (!tip) return;
    activeEl = null;
    tip.classList.remove('visible');
    tip.setAttribute('aria-hidden', 'true');
  }}
  document.addEventListener('mouseover', function(e){{
    var t = e.target && e.target.closest ? e.target.closest('[data-tip]') : null;
    if (t) {{ showTip(t, e.clientX, e.clientY); }}
  }});
  document.addEventListener('mousemove', function(e){{
    if (activeEl) {{ positionTip(e.clientX, e.clientY); }}
  }});
  document.addEventListener('mouseout', function(e){{
    if (!activeEl) return;
    var rel = e.relatedTarget;
    if (!rel || !activeEl.contains(rel)) {{ hideTip(); }}
  }});
  document.addEventListener('focusin', function(e){{
    var t = e.target && e.target.closest ? e.target.closest('[data-tip]') : null;
    if (t) {{
      var r = t.getBoundingClientRect();
      showTip(t, r.left, r.bottom);
    }}
  }});
  document.addEventListener('focusout', hideTip);
  window.addEventListener('scroll', hideTip, true);
  document.addEventListener('keydown', function(e){{ if (e.key === 'Escape') hideTip(); }});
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
