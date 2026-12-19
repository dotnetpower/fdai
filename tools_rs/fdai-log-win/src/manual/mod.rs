//! Standalone, zero-dependency, print-ready single-file HTML manual generator for `fdai-log-win`.
//! Built directly from live Rust SSOT (`all_onprem_rules()`, `LogDomain`, `CHAIN-001..010`,
//! consistency criteria, and version/date release milestones) so the manual stays aligned with the binary.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

pub mod changelog;
pub mod ops_reference;
pub mod plain_guide;
pub mod styles;
pub mod svg_diagrams;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use fdai_contracts::xlsx_workbook::WorkbookLocale;

use crate::manual::changelog::{
    rule_release_meta, MANUAL_BUILD_DATE, MANUAL_VERSION, RELEASE_MILESTONES,
};
use crate::manual::ops_reference::{
    playbook_for_attack, render_audit_policy_block, render_decision_scenarios_block,
    render_sec_06_cli, render_sec_07_tuning, render_sec_08_reports_faq,
};
use crate::manual::plain_guide::{
    plain_analogy_for_rule, ATTACK_TYPE_GUIDES, CHAIN_RULE_GUIDES, CONSERVATION_LAW_GUIDES,
    EPISTEMIC_VERDICT_GUIDES, LOG_DOMAIN_GUIDES,
};
use crate::manual::styles::MANUAL_CSS;
use crate::manual::svg_diagrams::{
    svg_four_state_verdict, svg_killchain_map, svg_log_domains_matrix, svg_pipeline_overview,
    svg_six_conservation_laws,
};
use crate::model::{LogDomain, Severity};
use crate::rules_catalog::{all_onprem_rules, RuleSpec};
use crate::text_reports::write_bytes_safe;

pub(crate) fn esc(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 16);
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
    out
}

fn severity_tag_html(sev: Severity, loc: WorkbookLocale) -> String {
    let (cls, shape, lbl) = match sev {
        Severity::Critical => ("sev-critical", "●", loc.pick("Critical", "긴급")),
        Severity::High => ("sev-high", "▲", loc.pick("High", "높음")),
        Severity::Medium => ("sev-medium", "◆", loc.pick("Medium", "주의")),
        Severity::Low => ("sev-low", "■", loc.pick("Low", "참고")),
    };
    format!(r#"<span class="sev-tag {cls}">{shape} {lbl}</span>"#)
}

fn severity_key(sev: Severity) -> &'static str {
    match sev {
        Severity::Critical => "critical",
        Severity::High => "high",
        Severity::Medium => "medium",
        Severity::Low => "low",
    }
}

/// Write the standalone single-file HTML manual to `out_path` and return bytes written.
pub fn write_manual_html(out_path: &Path, locale: WorkbookLocale) -> Result<usize, String> {
    let html = render_manual_html(locale);
    let len = html.len();
    write_bytes_safe(out_path, html.as_bytes())?;
    Ok(len)
}

/// Render the complete self-contained single-file HTML manual.
#[must_use]
pub fn render_manual_html(loc: WorkbookLocale) -> String {
    let rules: Vec<&'static RuleSpec> = all_onprem_rules().collect();
    let total_rules = rules.len();
    let total_chains = CHAIN_RULE_GUIDES.len();
    let total_laws = CONSERVATION_LAW_GUIDES.len();
    let total_domains = LOG_DOMAIN_GUIDES.len();
    let total_catalog = total_rules + total_chains + total_laws;

    let mut domain_counts: BTreeMap<LogDomain, (usize, usize, usize)> = BTreeMap::new();
    for r in &rules {
        let entry = domain_counts.entry(r.domain).or_insert((0, 0, 0));
        entry.0 += 1;
        if matches!(r.severity, Severity::Critical) {
            entry.1 += 1;
        } else if matches!(r.severity, Severity::High) {
            entry.2 += 1;
        }
    }

    let html_lang = loc.pick("en", "ko");
    let page_title = match loc {
        WorkbookLocale::En => {
            format!("fdai-log-win v{MANUAL_VERSION} — Technical Reference Manual")
        }
        WorkbookLocale::Ko => {
            format!("fdai-log-win v{MANUAL_VERSION} — 사용 및 탐지 항목 매뉴얼")
        }
    };

    let mut out = String::with_capacity(280_000);
    let _ = writeln!(
        out,
        r#"<!DOCTYPE html>
<html lang="{html_lang}" data-version="{MANUAL_VERSION}" data-build-date="{MANUAL_BUILD_DATE}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title}</title>
<style>{MANUAL_CSS}</style>
</head>
<body>
<div class="app-shell">"#,
        title = esc(&page_title)
    );

    render_sidebar(&mut out, loc, total_domains, total_catalog);

    out.push_str(r#"<main class="main-col">"#);

    render_print_cover_and_toc(
        &mut out,
        loc,
        total_domains,
        total_rules,
        total_chains,
        total_laws,
    );
    render_utility_bar(&mut out, loc);
    render_doc_header(
        &mut out,
        loc,
        total_domains,
        total_rules,
        total_chains,
        total_laws,
    );

    render_sec_01_intro(&mut out, loc);
    render_sec_02_logs(&mut out, loc, &domain_counts);
    render_sec_03_attacks(&mut out, loc);
    render_sec_04_methods(&mut out, loc);
    render_sec_05_catalog(&mut out, loc, &rules, &domain_counts, total_catalog);
    render_sec_06_cli(&mut out, loc);
    render_sec_07_tuning(&mut out, loc);
    render_sec_08_reports_faq(&mut out, loc);
    render_sec_09_releases(&mut out, loc);

    render_footer(&mut out, loc);

    out.push_str("</main></div>\n");
    render_inline_script(&mut out, loc);
    out.push_str("</body>\n</html>\n");
    out
}

fn render_sidebar(
    out: &mut String,
    loc: WorkbookLocale,
    total_domains: usize,
    total_catalog: usize,
) {
    let _ = writeln!(
        out,
        r##"<aside class="sidebar no-print" aria-label="Manual Navigation">
  <div class="brand-block">
    <div class="brand-kicker">Technical Reference</div>
    <div class="brand-title">fdai-log-win</div>
    <div class="brand-meta">v{MANUAL_VERSION} · {MANUAL_BUILD_DATE}</div>
  </div>

  <div class="side-group">{grp_toc}</div>
  <ul class="side-nav" id="toc-menu">
    <li><a href="#sec-intro"><span><span class="nav-idx">01</span>{n1}</span></a></li>
    <li><a href="#sec-logs"><span><span class="nav-idx">02</span>{n2}</span><span class="ver-date-sub">{total_domains}</span></a></li>
    <li><a href="#sec-attacks"><span><span class="nav-idx">03</span>{n3}</span></a></li>
    <li><a href="#sec-methods"><span><span class="nav-idx">04</span>{n4}</span></a></li>
    <li><a href="#sec-catalog"><span><span class="nav-idx">05</span>{n5}</span><span class="ver-date-sub">{total_catalog}</span></a></li>
    <li><a href="#sec-ops"><span><span class="nav-idx">06</span>{n6}</span></a></li>
    <li><a href="#sec-tuning"><span><span class="nav-idx">07</span>{n7}</span></a></li>
    <li><a href="#sec-reports"><span><span class="nav-idx">08</span>{n8}</span></a></li>
    <li><a href="#sec-releases"><span><span class="nav-idx">09</span>{n9}</span></a></li>
  </ul>

  <div class="side-group">{grp_ver}</div>
  <ul class="side-nav" id="version-menu">
    <li>
      <button type="button" class="ver-nav-btn active" data-ver="all">
        <span>{lbl_all}</span>
        <span class="ver-date-sub">{total_catalog}</span>
      </button>
    </li>"##,
        grp_toc = loc.pick("Contents", "목차"),
        n1 = loc.pick("Overview & Principles", "개요 및 동작 원칙"),
        n2 = loc.pick("Audit & Log Sources", "사전 준비 · 지원 로그"),
        n3 = loc.pick("Attacks & Playbooks", "공격 유형 · 대응 절차"),
        n4 = loc.pick("Detection & Results", "탐지 원리 · 결과 해석"),
        n5 = loc.pick("Detection Catalog", "전체 탐지 항목 사전"),
        n6 = loc.pick("CLI & Execution", "실행 방법 · CLI 옵션"),
        n7 = loc.pick("Tuning & Allowlist", "오탐 조정 · 환경 설정"),
        n8 = loc.pick("Reports, FAQ & Glossary", "보고서 · 문제 해결"),
        n9 = loc.pick("Release History", "버전 · 날짜별 이력"),
        grp_ver = loc.pick("Filter by Version", "버전 · 날짜 필터"),
        lbl_all = loc.pick("All Versions", "전체 누적 보기"),
    );

    for m in RELEASE_MILESTONES {
        let _ = writeln!(
            out,
            r#"    <li>
      <button type="button" class="ver-nav-btn" data-ver="{ver}">
        <span>v{ver}</span>
        <span class="ver-date-sub">{date}</span>
      </button>
    </li>"#,
            ver = esc(m.version),
            date = esc(m.date),
        );
    }

    let _ = writeln!(
        out,
        r#"  </ul>

  <div class="side-print-box">
    <button type="button" class="btn" id="btn-print-summary">{btn_ps}</button>
    <button type="button" class="btn" id="btn-print-full">{btn_pf}</button>
  </div>
</aside>"#,
        btn_ps = loc.pick("Print Summary (A4)", "요약 인쇄 (A4)"),
        btn_pf = loc.pick("Print Full Catalog", "전체 인쇄 (154건 포함)"),
    );
}

fn render_print_cover_and_toc(
    out: &mut String,
    loc: WorkbookLocale,
    total_domains: usize,
    total_rules: usize,
    total_chains: usize,
    total_laws: usize,
) {
    let total_all = total_rules + total_chains + total_laws;
    let _ = writeln!(
        out,
        r#"<section class="print-only print-cover">
  <div>
    <div class="print-cover-kicker">TECHNICAL REFERENCE MANUAL</div>
    <h1>fdai-log-win</h1>
    <p class="print-cover-sub">{sub}</p>
    <table class="print-cover-meta">
      <tr><th>{k_ver}</th><td>v{MANUAL_VERSION}</td></tr>
      <tr><th>{k_date}</th><td>{MANUAL_BUILD_DATE}</td></tr>
      <tr><th>{k_dom}</th><td>{total_domains} {u_dom}</td></tr>
      <tr><th>{k_det}</th><td>{total_all} ({total_rules} {u_r} · {total_chains} {u_ch} · {total_laws} {u_law})</td></tr>
      <tr><th>{k_env}</th><td>{v_env}</td></tr>
    </table>
  </div>
  <div class="print-cover-foot">
    {foot}
  </div>
</section>

<section class="print-only print-toc">
  <h2>{toc_h}</h2>
  <ol>
    <li><span>01. {t1}</span><span>{s1}</span></li>
    <li><span>02. {t2}</span><span>{s2}</span></li>
    <li><span>03. {t3}</span><span>{s3}</span></li>
    <li><span>04. {t4}</span><span>{s4}</span></li>
    <li><span>05. {t5}</span><span>{s5}</span></li>
    <li><span>06. {t6}</span><span>{s6}</span></li>
    <li><span>07. {t7}</span><span>{s7}</span></li>
    <li><span>08. {t8}</span><span>{s8}</span></li>
    <li><span>09. {t9}</span><span>{s9}</span></li>
  </ol>
</section>"#,
        sub = loc.pick(
            "Local Read-Only Security Log Analyzer for Windows, Active Directory, Exchange & On-Premises Servers",
            "Windows · Active Directory · Exchange 및 온프레미스 서버용 로컬 읽기 전용 보안 로그 분석기 매뉴얼"
        ),
        k_ver = loc.pick("Version", "버전"),
        k_date = loc.pick("Document Date", "문서 기준일"),
        k_dom = loc.pick("Supported Log Domains", "지원 로그 도메인"),
        u_dom = loc.pick("domains", "개 도메인"),
        k_det = loc.pick("Detection Items", "탐지 항목"),
        u_r = loc.pick("rules", "개 단일 규칙"),
        u_ch = loc.pick("chains", "개 연쇄 규칙"),
        u_law = loc.pick("consistency criteria", "개 일관성 기준"),
        k_env = loc.pick("Operating Mode", "동작 방식"),
        v_env = loc.pick(
            "Standalone local execution · Read-only file access · No network transfer",
            "로컬 단독 실행 · 원본 로그 읽기 전용 · 외부 네트워크 통신 없음"
        ),
        foot = loc.pick(
            "Generated directly from the fdai-log-win rule catalog. Print Summary hides individual rule details; Full Print includes all items.",
            "fdai-log-win 내장 규칙 카탈로그 기준으로 생성된 문서입니다. 요약 인쇄는 도메인 요약표까지, 전체 인쇄는 개별 탐지 항목 상세까지 포함합니다."
        ),
        toc_h = loc.pick("Table of Contents", "목차"),
        t1 = loc.pick("Overview & Operating Principles", "개요 및 동작 원칙"),
        s1 = loc.pick("Pipeline · Permissions · Integrity", "처리 흐름 · 권한 · 무결성"),
        t2 = loc.pick("Audit Policies & Supported Log Sources", "사전 준비 및 지원 로그 (11개 도메인)"),
        s2 = loc.pick("14 Core Events · 11 Domains", "감사 정책 14종 · 11개 도메인"),
        t3 = loc.pick("Common Attack Types & Response Playbooks", "주요 공격 유형 및 현장 대응 플레이북"),
        s3 = loc.pick("7 Patterns · 4-Step Playbooks", "7가지 침해 패턴 · 4단계 대응"),
        t4 = loc.pick("Detection Principles & Result States", "탐지 원리와 결과 해석"),
        s4 = loc.pick("4 States · Scenarios · 6 Criteria · 10 Chains", "4분류 · 실사례 · 6기준 · 10연쇄"),
        t5 = loc.pick("Full Detection Catalog", "전체 탐지 항목 사전"),
        s5 = loc.pick("154 Detection Items", "전체 154개 항목"),
        t6 = loc.pick("Field Execution & Full CLI Reference", "실행 방법 및 전체 CLI 옵션"),
        s6 = loc.pick("Subcommands · 7 Recipes · 30 Options", "서브커맨드 · 7레시피 · 전체 옵션"),
        t7 = loc.pick("Environment Tuning, Allowlists & Offline IoCs", "오탐 조정 및 환경 맞춤 설정"),
        s7 = loc.pick("--profile · --allowlist · --ioc-file", "프로파일 · 허용목록 · 오프라인 IoC"),
        t8 = loc.pick("Output Reports, Masking, FAQ & Glossary", "출력 보고서 읽는 법 및 문제 해결"),
        s8 = loc.pick("Artifacts · 5-Min Guide · FAQ · Glossary", "산출물 · 5분 점검 · FAQ · 용어"),
        t9 = loc.pick("Release History by Version & Date", "버전 · 날짜별 변경 이력"),
        s9 = loc.pick("v0.1.0 – v0.1.2", "v0.1.0 ~ v0.1.2"),
    );
}

fn render_utility_bar(out: &mut String, loc: WorkbookLocale) {
    let _ = writeln!(
        out,
        r#"<div class="util-bar no-print">
  <div class="util-status">
    <span id="active-ver-indicator">{view_all}</span>
    <button type="button" class="util-reset" id="btn-clear-ver" hidden>{reset_lbl}</button>
  </div>
  <div class="util-actions">
    <button type="button" class="btn" id="btn-top-print-summary">{btn_ps}</button>
    <button type="button" class="btn" id="btn-top-print-full">{btn_pf}</button>
  </div>
</div>"#,
        view_all = loc.pick("Scope: All versions (v0.1.2 cumulative)", "현재 보기: 전체 버전 누적 (v0.1.2 기준)"),
        reset_lbl = loc.pick("Show all versions", "전체 보기로 전환"),
        btn_ps = loc.pick("Print Summary", "요약 인쇄"),
        btn_pf = loc.pick("Print Full", "전체 인쇄"),
    );
}

fn render_doc_header(
    out: &mut String,
    loc: WorkbookLocale,
    total_domains: usize,
    total_rules: usize,
    total_chains: usize,
    total_laws: usize,
) {
    let total_all = total_rules + total_chains + total_laws;
    let _ = writeln!(
        out,
        r#"<header class="doc-header">
  <div class="doc-category">{cat}</div>
  <h1>{h1}</h1>
  <p class="doc-lead">{lead}</p>
  <div class="doc-meta-strip">
    <div>
      <div class="meta-cell-lbl">{m1_l}</div>
      <div class="meta-cell-val">v{MANUAL_VERSION} ({MANUAL_BUILD_DATE})</div>
    </div>
    <div>
      <div class="meta-cell-lbl">{m2_l}</div>
      <div class="meta-cell-val">{total_domains}{u_dom}</div>
    </div>
    <div>
      <div class="meta-cell-lbl">{m3_l}</div>
      <div class="meta-cell-val">{total_all}{u_all} ({total_rules} / {total_chains} / {total_laws})</div>
    </div>
    <div>
      <div class="meta-cell-lbl">{m4_l}</div>
      <div class="meta-cell-val">{m4_v}</div>
    </div>
  </div>
</header>"#,
        cat = loc.pick("Technical Reference · Windows & On-Premises Log Analysis", "기술 레퍼런스 · 온프레미스 서버 로그 분석"),
        h1 = loc.pick("fdai-log-win User & Detection Manual", "fdai-log-win 사용 및 탐지 항목 매뉴얼"),
        lead = loc.pick(
            "Reference documentation covering supported server log formats, common intrusion patterns, detection criteria, and the complete list of built-in detection items.",
            "fdai-log-win이 읽을 수 있는 서버 로그 종류, 주요 침해 유형의 발생 원리, 탐지 기준과 결과 해석 방법, 그리고 내장된 전체 탐지 항목을 정리한 기술 참고 문서입니다."
        ),
        m1_l = loc.pick("Version & Date", "버전 · 기준일"),
        m2_l = loc.pick("Supported Logs", "지원 로그 도메인"),
        u_dom = loc.pick(" domains", "개 도메인"),
        m3_l = loc.pick("Detection Items (Rule / Chain / Check)", "탐지 항목 (규칙 / 연쇄 / 기준)"),
        u_all = loc.pick(" items", "건"),
        m4_l = loc.pick("Execution Mode", "동작 방식"),
        m4_v = loc.pick("Local · Read-Only", "로컬 실행 · 읽기 전용"),
    );
}

fn render_sec_01_intro(out: &mut String, loc: WorkbookLocale) {
    let svg = svg_pipeline_overview(loc);
    let _ = writeln!(
        out,
        r#"<section id="sec-intro" class="doc-section">
  <div class="sec-head">
    <div class="sec-kicker">SECTION 01</div>
    <h2>{title}</h2>
  </div>
  <p class="sec-intro">{lead}</p>
  <figure class="diagram-figure">
    {svg}
    <figcaption class="diagram-caption">{cap}</figcaption>
  </figure>
  <div class="principle-grid">
    <div class="principle-item">
      <h3>{c1_t}</h3>
      <p>{c1_p}</p>
    </div>
    <div class="principle-item">
      <h3>{c2_t}</h3>
      <p>{c2_p}</p>
    </div>
    <div class="principle-item">
      <h3>{c3_t}</h3>
      <p>{c3_p}</p>
    </div>
  </div>

  <h3 class="sub-heading">{h_env}</h3>
  <table class="manual-table">
    <thead>
      <tr>
        <th style="width:24%;">{e_k}</th>
        <th style="width:76%;">{e_v}</th>
      </tr>
    </thead>
    <tbody>
      <tr><td><strong>{e1_k}</strong></td><td>{e1_v}</td></tr>
      <tr><td><strong>{e2_k}</strong></td><td>{e2_v}</td></tr>
      <tr><td><strong>{e3_k}</strong></td><td>{e3_v}</td></tr>
      <tr><td><strong>{e4_k}</strong></td><td>{e4_v}</td></tr>
    </tbody>
  </table>
</section>"#,
        title = loc.pick("Overview & Operating Principles", "개요 및 동작 원칙"),
        lead = loc.pick(
            "fdai-log-win is a single-executable log analysis utility for Windows servers, Active Directory, Exchange Server, web servers, Linux, databases, and network perimeter logs. It reads collected logs locally, correlates related events across systems, and generates structured Excel and HTML reports.",
            "fdai-log-win은 Windows 서버, Active Directory, Exchange 메일 서버, 웹 서버, Linux, 데이터베이스, 방화벽·VPN 로그를 로컬에서 직접 읽어 보안 침해 흔적을 점검하는 단일 실행 파일 도구입니다. 여러 서버의 로그를 시간순으로 연결해 Excel(.xlsx)과 HTML 보고서로 정리합니다."
        ),
        cap = loc.pick(
            "Input logs are normalized locally, evaluated across single rules, chains, and consistency checks, then exported as reports.",
            "입력 로그를 로컬에서 정규화한 뒤 단일 규칙·연쇄 분석·교차 일관성 검증을 거쳐 보고서로 출력합니다."
        ),
        c1_t = loc.pick("Local Offline Execution", "로컬 단독 실행"),
        c1_p = loc.pick(
            "Analysis runs strictly on the local machine using the specified files. The tool does not send logs, telemetry, or account data over external networks, so it works identically in air-gapped environments.",
            "지정한 로컬 파일만 사용해 분석을 수행하며 외부 서버로 로그나 계정 정보를 전송하지 않습니다. 인터넷이 분리된 내부망에서도 동일한 방식으로 동작합니다."
        ),
        c2_t = loc.pick("Read-Only & No Installation", "원본 읽기 전용 · 무설치"),
        c2_p = loc.pick(
            "No agent, Windows service, or registry modification is required. Live .evtx logs are opened in shared read-only mode so original evidence files are not altered.",
            "별도 에이전트 설치, 서비스 등록, 레지스트리 변경 없이 단일 실행 파일로 동작합니다. 사용 중인 Windows .evtx 파일도 공유 읽기 모드로 열어 원본을 수정하지 않습니다."
        ),
        c3_t = loc.pick("Evidence Integrity & Masking", "증적 무결성 및 가명화"),
        c3_p = loc.pick(
            "Records SHA-256 hashes of every analyzed input file in the report custody sheet. IP addresses and account names can be pseudonymized via --mask-scope for external sharing.",
            "분석한 모든 원본 로그 파일의 SHA-256 해시를 보고서 증거 보관 시트에 자동 기록합니다. 외부 공유 시 --mask-scope 옵션으로 IP와 계정명을 일관되게 가명화할 수 있습니다."
        ),
        h_env = loc.pick("1.1 Execution Environment & Permission Requirements", "1.1 실행 환경 및 권한 요건"),
        e_k = loc.pick("Item", "항목"),
        e_v = loc.pick("Specification", "기준"),
        e1_k = loc.pick("Supported OS", "지원 운영체제"),
        e1_v = loc.pick("Windows Server 2012 R2 – 2025, Windows 10/11 (x64 static binary, no external runtime or VC++ redistributable required)", "Windows Server 2012 R2 ~ 2025, Windows 10/11 (x64 정적 단일 실행 파일, 별도 런타임·VC++ 재배포 패키지 불필요)"),
        e2_k = loc.pick("Required Privileges", "필요 권한"),
        e2_v = loc.pick("Standard user account for copied folders or .zip archives; Administrator console recommended only when reading live C:\\Windows\\System32\\winevt\\Logs\\Security.evtx via --windows-preset", "복사된 로그 폴더·압축 파일(.zip) 분석은 일반 사용자 권한으로 실행 가능. 실행 중인 서버의 Security.evtx 직접 읽기(--windows-preset) 시에만 관리자 권한 필요"),
        e3_k = loc.pick("Network & Telemetry", "네트워크 · 외부 전송"),
        e3_v = loc.pick("Zero outbound network connections; fully operational in air-gapped and segmented environments", "외부 네트워크 통신 없음. 폐쇄망·망분리 환경에서 동일하게 동작"),
        e4_k = loc.pick("Diagnostic Notice", "활용 시 유의사항"),
        e4_v = loc.pick("Automated results serve as diagnostic guidance; confirm high-severity findings against raw logs and operational change records before taking destructive remediation", "자동 분석 결과는 현장 조사를 돕는 진단 근거입니다. 차단·격리·계정 초기화 등 영향이 큰 조치 전에는 원본 로그와 사내 변경관리 이력을 함께 확인하세요"),
    );
}

fn render_sec_02_logs(
    out: &mut String,
    loc: WorkbookLocale,
    domain_counts: &BTreeMap<LogDomain, (usize, usize, usize)>,
) {
    let svg = svg_log_domains_matrix(loc);
    let _ = writeln!(
        out,
        r#"<section id="sec-logs" class="doc-section page-break-before">
  <div class="sec-head">
    <div class="sec-kicker">SECTION 02</div>
    <h2>{title}</h2>
  </div>
  <p class="sec-intro">{lead}</p>
  <figure class="diagram-figure">
    {svg}
    <figcaption class="diagram-caption">{cap}</figcaption>
  </figure>"#,
        title = loc.pick("Audit Policies & Supported Log Sources (11 Domains)", "사전 준비 및 지원 로그 (11개 도메인)"),
        lead = loc.pick(
            "Verify key Windows/AD/IIS audit policies before collecting logs, then pass a folder, files, or compressed archives (.zip, .gz, .tar, .tgz). The analyzer automatically identifies the log domain, encoding (UTF-8, UTF-16, CP949), and timestamp format.",
            "로그 수집 전 필수 감사 정책을 확인한 뒤, 수집한 폴더나 압축 파일(.zip, .gz, .tar, .tgz)을 그대로 입력하면 11개 도메인 형식과 문자 인코딩(UTF-8, UTF-16, CP949), 시각 형식을 자동으로 판별해 함께 분석합니다."
        ),
        cap = loc.pick(
            "Grouping logs from perimeter, internal servers, and Domain Controllers in one folder enables cross-layer timeline correlation.",
            "외부 접점, 내부 서버, 도메인 컨트롤러 로그를 한 폴더에 모아 분석하면 계층 간 이동 흐름을 함께 추적할 수 있습니다."
        ),
    );

    render_audit_policy_block(out, loc);

    let _ = writeln!(
        out,
        r#"  <h3 class="sub-heading">{h_dom}</h3>
  <div class="entry-list">"#,
        h_dom = loc.pick("2.2 Detailed Guide by Log Domain (11 Domains)", "2.2 도메인별 지원 로그 및 수집 경로 상세 (11개 도메인)"),
    );

    for g in LOG_DOMAIN_GUIDES {
        let count = domain_counts.get(&g.domain).map_or(0, |c| c.0);
        let _ = writeln!(
            out,
            r#"    <article class="entry-item">
      <div class="entry-head">
        <h3 class="entry-title">{title}</h3>
        <span class="entry-meta">{tag} · v{ver} ({date}) · {count}{u_r}</span>
      </div>
      <p class="entry-summary">{summary}</p>
      <dl class="kv-grid">
        <dt>{l_fmt}</dt><dd>{fmt}</dd>
        <dt>{l_cat}</dt><dd>{cat}</dd>
        <dt>{l_tip}</dt><dd>{tip}</dd>
        <dt>{l_path}</dt><dd><code class="path-code">{paths}</code></dd>
      </dl>
    </article>"#,
            title = esc(loc.pick(g.title_en, g.title_ko)),
            tag = esc(g.short_tag),
            ver = esc(g.since_version),
            date = esc(g.since_date),
            u_r = loc.pick(" rules", "개 규칙"),
            summary = esc(loc.pick(g.plain_summary_en, g.plain_summary_ko)),
            l_fmt = loc.pick("Formats", "지원 형식"),
            fmt = esc(g.formats),
            l_cat = loc.pick("Key Detections", "주요 확인 항목"),
            cat = esc(loc.pick(g.catches_en, g.catches_ko)),
            l_tip = loc.pick("Collection Note", "수집 참고"),
            tip = esc(loc.pick(g.tip_en, g.tip_ko)),
            l_path = loc.pick("Typical Path", "대표 경로"),
            paths = esc(g.sample_paths),
        );
    }

    out.push_str("  </div>\n</section>\n");
}

fn render_sec_03_attacks(out: &mut String, loc: WorkbookLocale) {
    let svg = svg_killchain_map(loc);
    let _ = writeln!(
        out,
        r#"<section id="sec-attacks" class="doc-section page-break-before">
  <div class="sec-head">
    <div class="sec-kicker">SECTION 03</div>
    <h2>{title}</h2>
  </div>
  <p class="sec-intro">{lead}</p>
  <figure class="diagram-figure">
    {svg}
    <figcaption class="diagram-caption">{cap}</figcaption>
  </figure>

  <div class="entry-list">"#,
        title = loc.pick("Common Attack Types & Field Response Playbooks", "주요 공격 유형 및 현장 대응 플레이북"),
        lead = loc.pick(
            "Server intrusions typically unfold across multiple stages rather than a single event. Below are the seven main attack patterns analyzed by fdai-log-win, paired with four-step field response procedures.",
            "서버 침해는 단발성 사건보다 여러 단계를 거쳐 진행되는 경우가 많습니다. 아래는 fdai-log-win이 중점적으로 확인하는 7가지 공격 유형의 쉬운 설명과 탐지 시 즉시 참고할 수 있는 4단계 현장 대응 절차입니다."
        ),
        cap = loc.pick(
            "Each stage leaves different traces across web, host, and directory logs; correlating them helps separate actual intrusions from isolated noise.",
            "침투 단계마다 흔적이 남는 로그 종류가 다르므로 여러 로그를 연결해 보면 단순 잡음과 실제 침투를 구분하기 쉬워집니다."
        ),
    );

    for atk in ATTACK_TYPE_GUIDES {
        let _ = writeln!(
            out,
            r#"    <article class="entry-item">
      <div class="entry-head">
        <h3 class="entry-title">{title}</h3>
        <span class="entry-meta">{stage}</span>
      </div>
      <div class="note-box"><span class="note-label">{l_easy}</span>{analogy}</div>
      <dl class="kv-grid">
        <dt>{l_how}</dt><dd>{how}</dd>
        <dt>{l_det}</dt><dd>{det}</dd>
        <dt>{l_src}</dt><dd>{src}</dd>
        <dt>{l_ref}</dt><dd><code>{rep}</code></dd>
      </dl>"#,
            title = esc(loc.pick(atk.title_en, atk.title_ko)),
            stage = esc(atk.stage_label),
            l_easy = loc.pick("In Plain Terms", "쉬운 이해"),
            analogy = esc(loc.pick(atk.analogy_en, atk.analogy_ko)),
            l_how = loc.pick("How It Occurs", "발생 방식"),
            how = esc(loc.pick(atk.how_it_happens_en, atk.how_it_happens_ko)),
            l_det = loc.pick("What Logs Show", "탐지 단서"),
            det = esc(loc.pick(atk.how_detected_en, atk.how_detected_ko)),
            l_src = loc.pick("Related Logs", "관련 로그"),
            src = esc(atk.log_sources),
            l_ref = loc.pick("Related Rules", "관련 규칙"),
            rep = esc(atk.representative_rules),
        );

        if let Some(pb) = playbook_for_attack(atk.id) {
            let _ = writeln!(
                out,
                r#"      <div class="playbook-box">
        <div class="playbook-title">{pb_h}</div>
        <div class="playbook-grid">
          <div class="playbook-step"><span class="playbook-step-lbl">01 · {l1}</span>{s1}</div>
          <div class="playbook-step"><span class="playbook-step-lbl">02 · {l2}</span>{s2}</div>
          <div class="playbook-step"><span class="playbook-step-lbl">03 · {l3}</span>{s3}</div>
          <div class="playbook-step"><span class="playbook-step-lbl">04 · {l4}</span>{s4}</div>
        </div>
      </div>"#,
                pb_h = loc.pick("Field Response Playbook (Verify -> Contain -> Preserve -> Recover)", "현장 대응 절차 (사실 확인 → 초기 격리 → 증거 보전 → 복구)"),
                l1 = loc.pick("VERIFY", "사실 확인 · 오탐 배제"),
                s1 = esc(pb.verify(loc)),
                l2 = loc.pick("CONTAIN", "초기 격리 · 확산 차단"),
                s2 = esc(pb.contain(loc)),
                l3 = loc.pick("PRESERVE", "증거 보전 · 추가 수집"),
                s3 = esc(pb.preserve(loc)),
                l4 = loc.pick("RECOVER", "복구 및 재발 방지"),
                s4 = esc(pb.recover(loc)),
            );
        }

        out.push_str("    </article>\n");
    }

    out.push_str("  </div>\n</section>\n");
}

fn render_sec_04_methods(out: &mut String, loc: WorkbookLocale) {
    let svg_verdict = svg_four_state_verdict(loc);
    let svg_laws = svg_six_conservation_laws(loc);

    let _ = writeln!(
        out,
        r#"<section id="sec-methods" class="doc-section page-break-before">
  <div class="sec-head">
    <div class="sec-kicker">SECTION 04</div>
    <h2>{title}</h2>
  </div>
  <p class="sec-intro">{lead}</p>

  <h3 class="sub-heading">{h_layers}</h3>
  <table class="manual-table">
    <thead>
      <tr>
        <th style="width:20%;">{th1}</th>
        <th style="width:34%;">{th2}</th>
        <th style="width:30%;">{th3}</th>
        <th style="width:16%;">{th4}</th>
      </tr>
    </thead>
    <tbody>
      <tr>
        <td><strong>{m1_n}</strong></td>
        <td>{m1_a}</td>
        <td>{m1_b}</td>
        <td class="mono">v0.1.0+ · 138{u_r}</td>
      </tr>
      <tr>
        <td><strong>{m2_n}</strong></td>
        <td>{m2_a}</td>
        <td>{m2_b}</td>
        <td class="mono">v0.1.0+ · 10{u_ch}</td>
      </tr>
      <tr>
        <td><strong>{m3_n}</strong></td>
        <td>{m3_a}</td>
        <td>{m3_b}</td>
        <td class="mono">v0.1.0+</td>
      </tr>
      <tr>
        <td><strong>{m4_n}</strong></td>
        <td>{m4_a}</td>
        <td>{m4_b}</td>
        <td class="mono">v0.1.2 · 6{u_law}</td>
      </tr>
    </tbody>
  </table>

  <h3 class="sub-heading">{h_v4}</h3>
  <p class="sub-intro">{p_v4}</p>
  <figure class="diagram-figure">
    {svg_verdict}
  </figure>
  <div class="verdict-grid">"#,
        title = loc.pick("Detection Principles & Reading Results", "탐지 원리와 결과 읽는 법"),
        lead = loc.pick(
            "Single log lines alone can be misleading. fdai-log-win combines four complementary layers—single-event rules, multi-stage chains, cross-host correlation, and cross-log consistency checks—and reports each finding under one of four clear result categories.",
            "단일 로그 한 줄만 보고 판단하면 정상 운영 작업을 오탐하거나 복합 침투를 놓치기 쉽습니다. fdai-log-win은 단일 규칙, 다단계 연쇄, 교차 계층 연결, 로그 일관성 확인의 4가지 단계를 함께 적용해 결과를 4가지 상태로 분류합니다."
        ),
        h_layers = loc.pick("4.1 Four Analysis Layers", "4.1 4단계 분석 구조"),
        th1 = loc.pick("Analysis Layer", "분석 단계"),
        th2 = loc.pick("What It Inspects", "확인 대상"),
        th3 = loc.pick("Purpose", "역할"),
        th4 = loc.pick("Introduced", "도입 · 규모"),
        m1_n = loc.pick("1. Single-Event Rules", "1. 단일 규칙 검사"),
        m1_a = loc.pick("Known event IDs, command patterns, web exploit paths, and IoCs.", "알려진 이벤트 ID, 위험 명령어 패턴, 웹 취약점 경로, 침해 지표(IoC)를 점검합니다."),
        m1_b = loc.pick("Identifies individual suspicious actions quickly.", "개별 로그에서 나타나는 대표적인 침해 징후를 식별합니다."),
        u_r = loc.pick("", "건"),
        m2_n = loc.pick("2. Multi-Stage Chains", "2. 다단계 연쇄 분석"),
        m2_a = loc.pick("Sequences linking recon, access, credential theft, lateral movement, and impact.", "탐색 → 침투 → 권한 확보 → 내부 이동 → 파괴로 이어지는 연속 흐름을 점검합니다."),
        m2_b = loc.pick("Separates connected attacks from isolated background probes.", "단발성 스캔과 실제 진행 중인 침해를 구분합니다."),
        u_ch = loc.pick("", "건"),
        m3_n = loc.pick("3. Cross-Layer Correlation", "3. 교차 계층 연결"),
        m3_a = loc.pick("Shared IPs, accounts, hosts, and logon sessions across web, host, and AD logs.", "웹·메일·Windows·Linux·AD 로그 간에 공통으로 나타나는 IP, 계정, 호스트, 세션(LUID)을 연결합니다."),
        m3_b = loc.pick("Reconstructs the end-to-end timeline and isolates shared jump-host activity.", "외부 유입부터 내부 이동까지의 타임라인을 구성하고 공용 계정 잡음을 분리합니다."),
        m4_n = loc.pick("4. Consistency Criteria", "4. 로그 일관성 검증"),
        m4_a = loc.pick("Structural contradictions such as missing prior logins, sequence gaps, or silent blind spots.", "선행 원인 부재, 순번 결손, 시각 모순, 누적 반출량, 호스트·방화벽 로그 불일치를 확인합니다."),
        m4_b = loc.pick("Flags unknown patterns and distinguishes missing logs from clean states.", "알려지지 않은 변형 행위를 보완 탐지하고 로그 부재 구간을 별도로 구분합니다."),
        u_law = loc.pick("", "개"),
        h_v4 = loc.pick("4.2 Four Result Classifications", "4.2 분석 결과 4가지 분류"),
        p_v4 = loc.pick(
            "Rather than forcing every event into a binary Alert/Safe label, the analyzer separates confirmed evidence, normal operations, ambiguous cases requiring follow-up, and periods where logs are missing.",
            "모든 결과를 단순히 '위험' 또는 '안전'으로 이분하지 않습니다. 근거가 부족한 경우와 로그 자체가 없는 경우를 분리해 표시함으로써 불필요한 오탐과 누락 판단을 줄입니다."
        ),
    );

    for v in EPISTEMIC_VERDICT_GUIDES {
        let _ = writeln!(
            out,
            r#"    <article class="verdict-item">
      <div class="verdict-head">
        <span class="verdict-title"><span class="{cls}">{shape}</span> {title}</span>
        <span class="verdict-code">{code}</span>
      </div>
      <p>{meaning}</p>
      <p><strong>{l_act}:</strong> {action}</p>
    </article>"#,
            cls = v.sev_class,
            shape = v.shape,
            title = esc(loc.pick(v.title_en, v.title_ko)),
            code = v.code,
            meaning = esc(loc.pick(v.meaning_en, v.meaning_ko)),
            l_act = loc.pick("Recommended Step", "권장 확인"),
            action = esc(loc.pick(v.action_en, v.action_ko)),
        );
    }

    out.push_str("  </div>\n");

    render_decision_scenarios_block(out, loc);

    let _ = writeln!(
        out,
        r#"  <h3 class="sub-heading">{h_laws}</h3>
  <p class="sub-intro">{p_laws}</p>
  <figure class="diagram-figure">
    {svg_laws}
  </figure>
  <div class="criteria-grid">"#,
        h_laws = loc.pick("4.3 Six Cross-Log Consistency Criteria (v0.1.2)", "4.3 6가지 로그 일관성 확인 기준 (v0.1.2)"),
        p_laws = loc.pick(
            "These six checks look for structural contradictions across logs instead of relying solely on fixed signature strings.",
            "고정된 문자열 패턴에만 의존하지 않고, 정상적인 시스템 동작이라면 성립해야 할 6가지 앞뒤 일관성을 교차 대조합니다."
        ),
    );

    for law in CONSERVATION_LAW_GUIDES {
        let _ = writeln!(
            out,
            r#"    <article class="criteria-item">
      <div class="criteria-head">
        <span class="criteria-num">{code}</span>
        <span class="criteria-id">{id}</span>
      </div>
      <h4>{title}</h4>
      <p>{analogy}</p>
      <p><strong>{l_chk}:</strong> {checks}</p>
      <p><strong>{l_cat}:</strong> {catches}</p>
    </article>"#,
            code = esc(law.code),
            id = esc(law.id),
            title = esc(loc.pick(law.title_en, law.title_ko)),
            analogy = esc(loc.pick(law.analogy_en, law.analogy_ko)),
            l_chk = loc.pick("Check", "검사 내용"),
            checks = esc(loc.pick(law.checks_en, law.checks_ko)),
            l_cat = loc.pick("Applies To", "주요 확인 대상"),
            catches = esc(loc.pick(law.catches_en, law.catches_ko)),
        );
    }

    let _ = writeln!(
        out,
        r#"  </div>

  <h3 class="sub-heading">{h_ch}</h3>
  <p class="sub-intro">{p_ch}</p>
  <table class="manual-table">
    <thead>
      <tr>
        <th style="width:15%;">{th_id}</th>
        <th style="width:24%;">{th_name}</th>
        <th style="width:37%;">{th_desc}</th>
        <th style="width:14%;">{th_layer}</th>
        <th style="width:10%;">{th_ver}</th>
      </tr>
    </thead>
    <tbody>"#,
        h_ch = loc.pick("4.4 Multi-Stage Correlation Chains (CHAIN-001 – CHAIN-010)", "4.4 다단계 연쇄 탐지 항목 (CHAIN-001 ~ CHAIN-010)"),
        p_ch = loc.pick(
            "When related events occur across stages or servers for the same IP, account, or host, they are grouped into one of the following ten correlation chains.",
            "동일 IP·계정·호스트에서 여러 단계의 의심 행위가 이어질 때 아래 10가지 연쇄 항목으로 묶어 전체 흐름을 한 번에 확인할 수 있게 표시합니다."
        ),
        th_id = loc.pick("Chain ID", "연쇄 ID"),
        th_name = loc.pick("Pattern", "연쇄 항목"),
        th_desc = loc.pick("Explanation & Detection Condition", "설명 및 연결 조건"),
        th_layer = loc.pick("Log Layers", "연결 계층"),
        th_ver = loc.pick("Version", "버전"),
    );

    for ch in CHAIN_RULE_GUIDES {
        let sev_enum = if ch.severity == "Critical" {
            Severity::Critical
        } else {
            Severity::High
        };
        let _ = writeln!(
            out,
            r#"      <tr>
        <td><code>{id}</code><br>{sev}</td>
        <td><strong>{title}</strong><br><span class="cell-mono cell-muted">MITRE {mitre}</span></td>
        <td><div class="cell-primary">{analogy}</div><div class="cell-sub">{detail}</div></td>
        <td>{layers}</td>
        <td class="cell-mono">v{ver}<br><span class="cell-muted">{date}</span></td>
      </tr>"#,
            id = ch.id,
            sev = severity_tag_html(sev_enum, loc),
            title = esc(loc.pick(ch.title_en, ch.title_ko)),
            mitre = esc(ch.mitre),
            analogy = esc(loc.pick(ch.analogy_en, ch.analogy_ko)),
            detail = esc(loc.pick(ch.detail_en, ch.detail_ko)),
            layers = esc(ch.layers),
            ver = ch.since_version,
            date = ch.since_date,
        );
    }

    out.push_str("    </tbody>\n  </table>\n</section>\n");
}

fn render_sec_05_catalog(
    out: &mut String,
    loc: WorkbookLocale,
    rules: &[&'static RuleSpec],
    domain_counts: &BTreeMap<LogDomain, (usize, usize, usize)>,
    total_catalog: usize,
) {
    let _ = writeln!(
        out,
        r#"<section id="sec-catalog" class="doc-section page-break-before">
  <div class="sec-head">
    <div class="sec-kicker">SECTION 05</div>
    <h2>{title}</h2>
  </div>
  <p class="sec-intro">{lead}</p>

  <table class="manual-table">
    <thead>
      <tr>
        <th>{th_dom}</th>
        <th class="num-col" style="width:12%;">{th_cnt}</th>
        <th class="num-col" style="width:12%;">{th_crit}</th>
        <th class="num-col" style="width:12%;">{th_high}</th>
        <th style="width:22%;">{th_since}</th>
      </tr>
    </thead>
    <tbody>"#,
        title = loc.pick(
            "Complete Detection Item Catalog",
            "전체 탐지 항목 사전 (총 154건: 규칙 138 · 연쇄 10 · 기준 6)"
        ),
        lead = loc.pick(
            "Every built-in detection rule and consistency check loaded from the analyzer catalog. Use the filters below to narrow by keyword, log domain, severity, or release version. Click any row to view its description, false-positive check, and recommended verification steps.",
            "분석기에 내장된 전체 탐지 항목을 빠짐없이 정리한 목록입니다. 검색어·로그 도메인·심각도·도입 버전으로 필터링할 수 있으며, 각 행을 클릭하면 상세 설명, 정상 업무 구별법, 우선 점검 사항이 펼쳐집니다."
        ),
        th_dom = loc.pick("Log Domain / Category", "로그 도메인 / 분류"),
        th_cnt = loc.pick("Total", "항목 수"),
        th_crit = loc.pick("Critical", "● 긴급"),
        th_high = loc.pick("High", "▲ 높음"),
        th_since = loc.pick("Introduced (Version · Date)", "도입 버전 · 날짜"),
    );

    for g in LOG_DOMAIN_GUIDES {
        let (cnt, crit, high) = domain_counts.get(&g.domain).copied().unwrap_or((0, 0, 0));
        if cnt == 0 {
            continue;
        }
        let _ = writeln!(
            out,
            r#"      <tr>
        <td>{lbl}</td>
        <td class="num-col">{cnt}</td>
        <td class="num-col">{crit}</td>
        <td class="num-col">{high}</td>
        <td class="cell-mono">v{ver} · {date}</td>
      </tr>"#,
            lbl = esc(g.domain.label(loc)),
            ver = g.since_version,
            date = g.since_date,
        );
    }

    let _ = writeln!(
        out,
        r#"      <tr>
        <td>{ch_lbl}</td>
        <td class="num-col">{ch_cnt}</td>
        <td class="num-col">7</td>
        <td class="num-col">3</td>
        <td class="cell-mono">v0.1.0 ~ v0.1.1 · 2026-12-17</td>
      </tr>
      <tr>
        <td>{v3_lbl}</td>
        <td class="num-col">{v3_cnt}</td>
        <td class="num-col">6</td>
        <td class="num-col">0</td>
        <td class="cell-mono">v0.1.2 · 2026-12-17</td>
      </tr>
      <tr class="row-total">
        <td>{tot_lbl}</td>
        <td class="num-col">{total_catalog}</td>
        <td class="num-col">—</td>
        <td class="num-col">—</td>
        <td class="cell-mono">v{MANUAL_VERSION} · {MANUAL_BUILD_DATE}</td>
      </tr>
    </tbody>
  </table>

  <p class="print-only print-summary-note">
    {sum_note}
  </p>

  <div class="filter-bar no-print" aria-label="Rule Filters">
    <input type="search" id="rule-search" placeholder="{ph_search}">
    <select id="filter-domain" aria-label="Domain filter">
      <option value="all">{opt_all_dom}</option>"#,
        ch_lbl = loc.pick("Multi-Stage Correlation Chains (CHAIN-001..010)", "다단계 연쇄 탐지 (CHAIN-001 ~ CHAIN-010)"),
        ch_cnt = CHAIN_RULE_GUIDES.len(),
        v3_lbl = loc.pick("Cross-Log Consistency Criteria (01..06)", "로그 일관성 확인 기준 (기준 01 ~ 06)"),
        v3_cnt = CONSERVATION_LAW_GUIDES.len(),
        tot_lbl = loc.pick("Total Built-In Detection Items", "전체 내장 탐지 항목 합계"),
        sum_note = loc.pick(
            "Summary Print Mode: Individual rule details are omitted. Use Full Print to include all 144 detailed items.",
            "요약 인쇄 모드: 개별 규칙 상세 목록은 생략되었습니다. 전체 상세 목록을 인쇄하려면 '전체 인쇄'를 선택하세요."
        ),
        ph_search = loc.pick(
            "Search rule ID, attack name, MITRE, keyword...",
            "규칙 ID, 공격명, MITRE, 키워드 검색 (예: DCSync, 랜섬웨어, 4662, 웹셸)..."
        ),
        opt_all_dom = loc.pick("All Log Domains", "전체 로그 도메인"),
    );

    for g in LOG_DOMAIN_GUIDES {
        let _ = writeln!(
            out,
            r#"      <option value="{val}">{lbl}</option>"#,
            val = g.domain.as_str(),
            lbl = esc(g.domain.label(loc)),
        );
    }

    let _ = writeln!(
        out,
        r#"      <option value="consistency_criteria">{opt_v3}</option>
    </select>
    <select id="filter-severity" aria-label="Severity filter">
      <option value="all">{opt_all_sev}</option>
      <option value="critical">● {s_crit}</option>
      <option value="high">▲ {s_high}</option>
      <option value="medium">◆ {s_med}</option>
      <option value="low">■ {s_low}</option>
    </select>
    <select id="filter-version" aria-label="Version filter">
      <option value="all">{opt_all_ver}</option>
      <option value="0.1.2">v0.1.2 (2026-12-17)</option>
      <option value="0.1.1">v0.1.1 (2026-12-17)</option>
      <option value="0.1.0">v0.1.0 (2026-12-17)</option>
    </select>
    <div style="display:flex;gap:6px;">
      <button type="button" class="btn" id="btn-expand-all">{b_exp}</button>
      <button type="button" class="btn" id="btn-collapse-all">{b_col}</button>
    </div>
  </div>

  <div class="filter-status no-print">
    <span id="rule-count-label">{showing} <strong>{r_cnt}</strong> / {r_cnt}</span>
    <button type="button" class="util-reset" id="btn-reset-filters">{b_rst}</button>
  </div>

  <div class="rule-list" id="rule-accordion-list">"#,
        opt_v3 = loc.pick("Cross-Log Consistency Criteria", "로그 일관성 확인 기준"),
        opt_all_sev = loc.pick("All Severities", "전체 심각도"),
        s_crit = loc.pick("Critical", "긴급"),
        s_high = loc.pick("High", "높음"),
        s_med = loc.pick("Medium", "주의"),
        s_low = loc.pick("Low", "참고"),
        opt_all_ver = loc.pick("All Versions", "전체 버전"),
        b_exp = loc.pick("Expand", "모두 펼치기"),
        b_col = loc.pick("Collapse", "모두 접기"),
        showing = loc.pick("Showing items:", "표시 항목:"),
        r_cnt = rules.len() + CONSERVATION_LAW_GUIDES.len(),
        b_rst = loc.pick("Reset filters", "필터 초기화"),
    );

    // Six Cross-Log Consistency Criteria (v0.1.2)
    for law in CONSERVATION_LAW_GUIDES {
        let title = loc.pick(law.title_en, law.title_ko);
        let analogy = loc.pick(law.analogy_en, law.analogy_ko);
        let checks = loc.pick(law.checks_en, law.checks_ko);
        let catches = loc.pick(law.catches_en, law.catches_ko);
        let search_blob = format!(
            "{} {} {} {} {} consistency 0.1.2",
            law.id, law.code, title, analogy, catches
        )
        .to_ascii_lowercase();

        let _ = writeln!(
            out,
            r#"    <details class="rule-item" data-domain="consistency_criteria" data-severity="critical" data-version="0.1.2" data-search="{search}">
      <summary>
        <span class="rule-id">{id}</span>
        {sev}
        <span class="rule-title">{title}</span>
        <span class="rule-meta">{tag} · v0.1.2</span>
      </summary>
      <div class="rule-body">
        <div class="note-box"><span class="note-label">{l_sum}</span>{analogy}</div>
        <div class="rule-detail-grid">
          <div class="rule-field"><div class="rule-field-lbl">{l_chk}</div><div>{checks}</div></div>
          <div class="rule-field"><div class="rule-field-lbl">{l_cat}</div><div>{catches}</div></div>
        </div>
      </div>
    </details>"#,
            search = esc(&search_blob),
            id = law.id,
            sev = severity_tag_html(Severity::Critical, loc),
            title = esc(title),
            tag = loc.pick("Consistency Check", "일관성 기준"),
            l_sum = loc.pick("Summary", "개요"),
            analogy = esc(analogy),
            l_chk = loc.pick("Inspection Logic", "확인 내용"),
            checks = esc(checks),
            l_cat = loc.pick("Target Cases", "주요 적용 사례"),
            catches = esc(catches),
        );
    }

    // All 138 built-in RuleSpec items from live SSOT
    for r in rules {
        let (ver, date) = rule_release_meta(r.id);
        let title = r.title(loc);
        let analogy = plain_analogy_for_rule(r, loc);
        let what = r.what(loc);
        let impact = r.impact(loc);
        let fp = r.fp_check(loc);
        let remed = r.remediation(loc);
        let dom_lbl = r.domain.label(loc);
        let search_blob = format!(
            "{} {} {} {} {} {} {} {} {}",
            r.id, r.mitre_id, r.mitre_tactic, dom_lbl, r.title_en, r.title_ko, what, analogy, ver
        )
        .to_ascii_lowercase();

        let _ = writeln!(
            out,
            r#"    <details class="rule-item" data-domain="{dom}" data-severity="{sev_k}" data-version="{ver}" data-search="{search}">
      <summary>
        <span class="rule-id">{id}</span>
        {sev_tag}
        <span class="rule-title">{title}</span>
        <span class="rule-meta">{dom_lbl} · {mitre} · v{ver} ({date})</span>
      </summary>
      <div class="rule-body">
        <div class="note-box"><span class="note-label">{l_sum}</span>{analogy}</div>
        <div class="rule-detail-grid">
          <div class="rule-field"><div class="rule-field-lbl">{l_what}</div><div>{what}</div></div>
          <div class="rule-field"><div class="rule-field-lbl">{l_imp}</div><div>{impact}</div></div>
          <div class="rule-field"><div class="rule-field-lbl">{l_fp}</div><div>{fp}</div></div>
          <div class="rule-field"><div class="rule-field-lbl">{l_rem}</div><div>{remed}</div></div>
        </div>
      </div>
    </details>"#,
            dom = r.domain.as_str(),
            sev_k = severity_key(r.severity),
            ver = ver,
            search = esc(&search_blob),
            id = esc(r.id),
            sev_tag = severity_tag_html(r.severity, loc),
            title = esc(title),
            dom_lbl = esc(dom_lbl),
            mitre = esc(r.mitre_id),
            date = date,
            l_sum = loc.pick("Summary", "요약"),
            analogy = esc(analogy),
            l_what = loc.pick("Detection Condition", "탐지 대상 및 조건"),
            what = esc(what),
            l_imp = loc.pick("Potential Impact", "영향 범위"),
            impact = esc(impact),
            l_fp = loc.pick("False-Positive Verification", "정상 업무 구별법"),
            fp = esc(fp),
            l_rem = loc.pick("Recommended Next Steps", "발견 시 점검 사항"),
            remed = esc(remed),
        );
    }

    out.push_str("  </div>\n</section>\n");
}

fn render_sec_09_releases(out: &mut String, loc: WorkbookLocale) {
    let _ = writeln!(
        out,
        r#"<section id="sec-releases" class="doc-section page-break-before">
  <div class="sec-head">
    <div class="sec-kicker">SECTION 09</div>
    <h2>{title}</h2>
  </div>
  <p class="sec-intro">{lead}</p>
  <div>"#,
        title = loc.pick("Release History by Version & Date", "버전 · 날짜별 변경 이력"),
        lead = loc.pick(
            "Chronological record of log parsers, detection rules, and analysis features introduced in each version. Selecting a version in the left menu filters the detection catalog accordingly.",
            "각 버전과 날짜 기준으로 추가된 로그 파서, 탐지 항목, 분석 기능을 정리했습니다. 좌측 버전 필터나 아래 버튼을 선택하면 해당 버전에서 도입된 탐지 항목만 모아 볼 수 있습니다."
        ),
    );

    for m in RELEASE_MILESTONES {
        let _ = writeln!(
            out,
            r#"    <article id="{id}" class="release-item" data-release-ver="{ver}">
      <div class="release-head">
        <div>
          <span class="release-ver">v{ver}</span>
          <span class="release-date">{date}</span>
        </div>
        <button type="button" class="btn ver-filter-btn no-print" data-filter-ver="{ver}">{btn_lbl}</button>
      </div>
      <h3>{title}</h3>
      <p>{summary}</p>
      <ul class="release-bullets">"#,
            id = esc(m.id),
            ver = esc(m.version),
            date = esc(m.date),
            btn_lbl = loc.pick("View items from this version", "이 버전 도입 항목 보기"),
            title = esc(m.title(loc)),
            summary = esc(m.summary(loc)),
        );
        for h in m.highlights(loc) {
            let _ = writeln!(out, "        <li>{}</li>", esc(h));
        }
        let _ = writeln!(
            out,
            r#"      </ul>
      <div class="release-scope">
        <div><strong>{l_log}:</strong> {logs}</div>
        <div><strong>{l_det}:</strong> {det}</div>
      </div>
    </article>"#,
            l_log = loc.pick("Log Parsers", "지원 로그 범위"),
            logs = esc(m.log_additions(loc)),
            l_det = loc.pick("Detection Additions", "탐지 항목 범위"),
            det = esc(m.detection_scope(loc)),
        );
    }

    out.push_str("  </div>\n</section>\n");
}

fn render_footer(out: &mut String, loc: WorkbookLocale) {
    let _ = writeln!(
        out,
        r#"<footer class="footer-bar">
  <span>fdai-log-win v{MANUAL_VERSION} · {MANUAL_BUILD_DATE}</span>
  <span>{right}</span>
</footer>"#,
        right = loc.pick(
            "Self-contained HTML reference · Built from the fdai-log-win rule catalog",
            "단일 HTML 참고 문서 · fdai-log-win 내장 규칙 카탈로그 기준 생성"
        ),
    );
}

fn render_inline_script(out: &mut String, loc: WorkbookLocale) {
    let showing_prefix = loc.pick("Showing items:", "표시 항목:");
    let view_all_lbl = loc.pick(
        "Scope: All versions (v0.1.2 cumulative)",
        "현재 보기: 전체 버전 누적 (v0.1.2 기준)",
    );
    let view_ver_tpl = loc.pick(
        "Scope: Items introduced in v{v}",
        "현재 보기: v{v} 도입 항목 기준",
    );

    let _ = writeln!(
        out,
        r##"<script>
(function () {{
  "use strict";
  var searchEl = document.getElementById("rule-search");
  var domEl = document.getElementById("filter-domain");
  var sevEl = document.getElementById("filter-severity");
  var verEl = document.getElementById("filter-version");
  var listEl = document.getElementById("rule-accordion-list");
  var countEl = document.getElementById("rule-count-label");
  var indEl = document.getElementById("active-ver-indicator");
  var clearVerBtn = document.getElementById("btn-clear-ver");
  var verBtns = document.querySelectorAll(".ver-nav-btn");
  var items = listEl ? Array.prototype.slice.call(listEl.querySelectorAll("details.rule-item")) : [];
  var total = items.length;

  function applyFilters() {{
    var q = (searchEl && searchEl.value ? searchEl.value : "").trim().toLowerCase();
    var dom = domEl ? domEl.value : "all";
    var sev = sevEl ? sevEl.value : "all";
    var ver = verEl ? verEl.value : "all";
    var visible = 0;

    for (var i = 0; i < items.length; i++) {{
      var el = items[i];
      var okDom = (dom === "all") || (el.getAttribute("data-domain") === dom);
      var okSev = (sev === "all") || (el.getAttribute("data-severity") === sev);
      var okVer = (ver === "all") || (el.getAttribute("data-version") === ver);
      var okQ = (!q) || ((el.getAttribute("data-search") || "").indexOf(q) !== -1);
      var show = okDom && okSev && okVer && okQ;
      el.hidden = !show;
      if (show) visible++;
    }}

    if (countEl) {{
      countEl.innerHTML = "{showing_prefix} <strong>" + visible + "</strong> / " + total;
    }}
    if (indEl) {{
      indEl.textContent = (ver === "all") ? "{view_all_lbl}" : "{view_ver_tpl}".replace("{{v}}", ver);
    }}
    if (clearVerBtn) {{
      clearVerBtn.hidden = (ver === "all");
    }}
    for (var j = 0; j < verBtns.length; j++) {{
      verBtns[j].classList.toggle("active", verBtns[j].getAttribute("data-ver") === ver);
    }}
    var relCards = document.querySelectorAll(".release-item");
    for (var k = 0; k < relCards.length; k++) {{
      relCards[k].classList.toggle("highlighted", ver !== "all" && relCards[k].getAttribute("data-release-ver") === ver);
    }}
  }}

  function selectVersion(ver, scrollTargetId) {{
    if (verEl) verEl.value = ver;
    applyFilters();
    if (scrollTargetId) {{
      var t = document.getElementById(scrollTargetId);
      if (t) t.scrollIntoView({{ behavior: "smooth", block: "start" }});
    }}
  }}

  if (searchEl) searchEl.addEventListener("input", applyFilters);
  if (domEl) domEl.addEventListener("change", applyFilters);
  if (sevEl) sevEl.addEventListener("change", applyFilters);
  if (verEl) verEl.addEventListener("change", applyFilters);

  for (var i = 0; i < verBtns.length; i++) {{
    (function (btn) {{
      btn.addEventListener("click", function () {{
        var v = btn.getAttribute("data-ver") || "all";
        selectVersion(v, v === "all" ? "sec-intro" : "sec-catalog");
      }});
    }})(verBtns[i]);
  }}

  var relBtns = document.querySelectorAll(".ver-filter-btn");
  for (var r = 0; r < relBtns.length; r++) {{
    (function (btn) {{
      btn.addEventListener("click", function () {{
        var v = btn.getAttribute("data-filter-ver") || "all";
        selectVersion(v, "sec-catalog");
      }});
    }})(relBtns[r]);
  }}

  var btnReset = document.getElementById("btn-reset-filters");
  if (btnReset) {{
    btnReset.addEventListener("click", function () {{
      if (searchEl) searchEl.value = "";
      if (domEl) domEl.value = "all";
      if (sevEl) sevEl.value = "all";
      if (verEl) verEl.value = "all";
      applyFilters();
    }});
  }}

  if (clearVerBtn) {{
    clearVerBtn.addEventListener("click", function () {{
      selectVersion("all", null);
    }});
  }}

  var btnExp = document.getElementById("btn-expand-all");
  if (btnExp) {{
    btnExp.addEventListener("click", function () {{
      for (var i = 0; i < items.length; i++) {{
        if (!items[i].hidden) items[i].open = true;
      }}
    }});
  }}

  var btnCol = document.getElementById("btn-collapse-all");
  if (btnCol) {{
    btnCol.addEventListener("click", function () {{
      for (var i = 0; i < items.length; i++) items[i].open = false;
    }});
  }}

  /* Print helpers: expand visible <details> automatically for Full Print */
  var prePrintOpenState = [];
  function beforeFullPrint() {{
    prePrintOpenState = [];
    for (var i = 0; i < items.length; i++) {{
      prePrintOpenState.push(items[i].open);
      if (!document.body.classList.contains("print-summary-mode") && !items[i].hidden) {{
        items[i].open = true;
      }}
    }}
  }}
  function afterFullPrint() {{
    for (var i = 0; i < items.length && i < prePrintOpenState.length; i++) {{
      items[i].open = prePrintOpenState[i];
    }}
    document.body.classList.remove("print-summary-mode");
  }}
  window.addEventListener("beforeprint", beforeFullPrint);
  window.addEventListener("afterprint", afterFullPrint);

  function triggerPrint(summaryMode) {{
    if (summaryMode) {{
      document.body.classList.add("print-summary-mode");
    }} else {{
      document.body.classList.remove("print-summary-mode");
    }}
    beforeFullPrint();
    window.print();
  }}

  ["btn-print-summary", "btn-top-print-summary"].forEach(function (id) {{
    var b = document.getElementById(id);
    if (b) b.addEventListener("click", function () {{ triggerPrint(true); }});
  }});
  ["btn-print-full", "btn-top-print-full"].forEach(function (id) {{
    var b = document.getElementById(id);
    if (b) b.addEventListener("click", function () {{ triggerPrint(false); }});
  }});

  /* ScrollSpy for chapter links */
  var sections = Array.prototype.slice.call(document.querySelectorAll("section.doc-section[id]"));
  var navLinks = Array.prototype.slice.call(document.querySelectorAll("#toc-menu a"));
  function updateSpy() {{
    var y = window.scrollY + 110;
    var activeIdx = 0;
    for (var i = 0; i < sections.length; i++) {{
      if (sections[i].offsetTop <= y) activeIdx = i;
    }}
    for (var j = 0; j < navLinks.length; j++) {{
      navLinks[j].classList.toggle("active", j === activeIdx);
    }}
  }}
  window.addEventListener("scroll", updateSpy, {{ passive: true }});
  updateSpy();
}})();
</script>"##
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standalone_manual_covers_all_ssot_rules_chains_domains_and_laws() {
        let html = render_manual_html(WorkbookLocale::Ko);
        assert!(html.starts_with("<!DOCTYPE html>"));
        assert!(html.contains(MANUAL_VERSION));
        assert!(html.contains(MANUAL_BUILD_DATE));
        assert!(html.contains("@media print"));
        assert!(html.contains("print-cover"));
        assert!(html.contains("print-summary-mode"));

        // All 138 built-in rules must appear without omission.
        let mut rule_count = 0usize;
        for r in all_onprem_rules() {
            assert!(
                html.contains(r.id),
                "Manual is missing built-in rule {}",
                r.id
            );
            rule_count += 1;
        }
        assert!(rule_count >= 138, "Expected >=138 built-in rules, got {rule_count}");

        // All 10 multi-stage chain rules and 6 consistency criteria must appear.
        for ch in CHAIN_RULE_GUIDES {
            assert!(html.contains(ch.id), "Manual missing chain {}", ch.id);
        }
        for law in CONSERVATION_LAW_GUIDES {
            assert!(html.contains(law.id), "Manual missing criterion {}", law.id);
        }
        for v in EPISTEMIC_VERDICT_GUIDES {
            assert!(html.contains(v.code), "Manual missing verdict {}", v.code);
        }

        // All 6 inline SVG diagrams must be present.
        assert_eq!(
            html.matches(r#"class="manual-svg""#).count(),
            6,
            "Expected exactly 6 inline SVG visual diagrams"
        );
    }

    #[test]
    fn standalone_manual_is_fully_offline_zero_external_assets_and_bilingual() {
        for loc in [WorkbookLocale::Ko, WorkbookLocale::En] {
            let html = render_manual_html(loc);
            assert!(!html.contains("<script src="));
            assert!(!html.contains("<link rel=\"stylesheet\""));
            assert!(!html.contains("https://fonts."));
            assert!(!html.contains("https://cdn."));
            assert!(html.contains("PROVEN_VIOLATION"));
            assert!(html.contains("OBSERVABILITY_BLIND_SPOT"));
        }
    }

    #[test]
    fn standalone_manual_contains_no_hype_or_emoji_clutter() {
        let forbidden = [
            "오탐·미탐·과탐을 원천 차단",
            "외부 전송 0%",
            "완벽 방어",
            "폐쇄망 완벽",
            "100% 잡아",
            "오탐률 0%",
            "4.5배",
            "Singularity Defense",
            "정형 무결함",
            "거짓 보고",
            "끝입니다",
            "물리 보존 법칙",
            "🗣️",
            "🔎",
            "⚠️",
            "✅",
            "🛡️",
            "🖨️",
            "📄",
        ];
        for loc in [WorkbookLocale::Ko, WorkbookLocale::En] {
            let html = render_manual_html(loc);
            for term in forbidden {
                assert!(
                    !html.contains(term),
                    "Manual must stay calm and factual; found forbidden term `{term}`"
                );
            }
        }
    }

    #[test]
    fn standalone_manual_has_no_color_sidebar_highlights() {
        for loc in [WorkbookLocale::Ko, WorkbookLocale::En] {
            let html = render_manual_html(loc);
            for forbidden_style in [
                "#eef3f8",
                "#23456b",
                "border-left-color:",
                "btn-accent",
                "--accent-soft",
            ] {
                assert!(
                    !html.contains(forbidden_style),
                    "Manual must not contain color highlight styling `{forbidden_style}`"
                );
            }
        }
    }

    #[test]
    fn standalone_manual_includes_complete_operational_reference() {
        for loc in [WorkbookLocale::Ko, WorkbookLocale::En] {
            let html = render_manual_html(loc);
            for required in [
                "SECTION 01",
                "SECTION 02",
                "SECTION 03",
                "SECTION 04",
                "SECTION 05",
                "SECTION 06",
                "SECTION 07",
                "SECTION 08",
                "SECTION 09",
                "4662",
                "4688",
                "4104",
                "--profile",
                "--allowlist",
                "--ioc-file",
                "--emit-triage-script",
                "--export-ioc",
                "fdai.log_win_dfir.v4",
                "1131f6ad",
                "playbook-grid",
                "faq-item",
            ] {
                assert!(
                    html.contains(required),
                    "Manual missing operational reference element `{required}`"
                );
            }
            assert_eq!(
                html.matches(r#"class="playbook-grid""#).count(),
                ATTACK_TYPE_GUIDES.len(),
                "Every attack archetype must render its 4-step field response playbook"
            );
            for atk in ATTACK_TYPE_GUIDES {
                assert!(
                    playbook_for_attack(atk.id).is_some(),
                    "Missing playbook for attack archetype `{}`",
                    atk.id
                );
            }
        }
    }

    #[test]
    fn standalone_manual_meets_web_standard_typography_and_contrast() {
        for loc in [WorkbookLocale::Ko, WorkbookLocale::En] {
            let html = render_manual_html(loc);
            // Web-standard 16px (1rem) root/body typography and accessible focus styling.
            assert!(html.contains("font-size: 100%;"));
            assert!(html.contains("font-size: 1rem;"));
            assert!(html.contains(":focus-visible"));
            // High-contrast WCAG AAA ink palette (no sub-4.5:1 muted grays).
            assert!(html.contains("--ink-muted: #475569;"));
            assert!(!html.contains("#767f8c"));
            // Forbid microscopic screen font sizes (<13px CSS or <11.5px SVG).
            for tiny in [
                "font-size: 10.5px",
                "font-size: 11px",
                "font-size: 11.5px",
                "font-size: 11.8px",
                "font-size:11px",
                "font-size:11.5px",
                "font-size:11.8px",
                "font-size=\"9.5\"",
                "font-size=\"10\"",
                "font-size=\"10.5\"",
                "font-size=\"11\"",
            ] {
                assert!(
                    !html.contains(tiny),
                    "Manual must not contain sub-standard tiny font `{tiny}`"
                );
            }
        }
    }
}
