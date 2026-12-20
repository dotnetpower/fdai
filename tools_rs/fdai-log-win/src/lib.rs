//! Standalone Pure-Rust On-Premises Windows / Active Directory / Exchange Server DFIR
//! intrusion log analyzer CLI (`fdai-log-win`).
//!
//! Intentionally built as a separate binary from `fdai-log` so Azure/M365 cloud log analysis
//! stays lean while Windows incident responders get a dedicated portable `.exe` with binary
//! `.evtx` parsing, Active Directory / Exchange / IIS intrusion detection, kill-chain correlation,
//! and executive Korean/English Excel (`.xlsx`) reporting.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

pub mod cli_ui;
pub mod collector_script;
pub mod corroboration;
pub mod cp949;
pub mod detectors;
pub mod evtx_parser;
pub mod glossary;
pub mod html_report;
pub mod integrity;
pub mod manual;
pub mod model;
mod observation;
mod observation_outbox;
pub mod ontology_inference;
pub mod parsers;
pub mod parsers_multi_os;
pub mod reader;
pub mod rules_catalog;
pub mod invariant_defense;
pub mod stats;
pub mod storyline;
pub mod text_reports;
pub mod time_util;
pub mod xlsx_report;

use std::collections::BTreeSet;
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use fdai_contracts::xlsx_workbook::WorkbookLocale;

use crate::cli_ui::{format_bytes, open_file_in_os, Palette};
use crate::collector_script::{render_windows_collector_ps1, render_windows_triage_ps1};
use crate::detectors::{run_onprem_analysis, AnalyzeOptions};
use crate::html_report::{write_onprem_html_report_resilient, HtmlReportOptions};
use crate::model::{MaskScope, OnPremAnalysisReport};
use crate::reader::{
    discover_logs_in_dir, expand_input_paths, expand_input_paths_tolerant,
    resolve_windows_preset_paths,
};
use crate::text_reports::{
    render_csv_timeline, render_ioc_csv, render_markdown_report, render_terminal_summary_styled,
    write_bytes_safe, write_onprem_xlsx_report_resilient,
};
use crate::time_util::{parse_tz_offset_minutes, resolve_date_time_window, unix_ms_to_iso_utc};
use crate::xlsx_report::XlsxReportOptions;

pub const CLI_USAGE: &str = r#"FDAI On-Premises Windows / AD / Exchange / IIS / HTTPERR Analyzer (fdai-log-win)

Standalone, zero-upload, read-only offline security log & operational health analyzer for
Windows servers, Active Directory Domain Controllers, Exchange Server, IIS W3C, and HTTPERR.
Note: Automated analysis output is provided for diagnostic reference only; verify final
intrusion conclusions against raw logs and corroborating evidence.

USAGE:
  fdai-log-win analyze <paths...> --report-xlsx <report.xlsx> [OPTIONS]
  fdai-log-win analyze --windows-preset <events|ad|exchange|iis|httperr|all> --report-xlsx <report.xlsx> [OPTIONS]
  fdai-log-win inspect <paths...> [--json] [--quiet]
  fdai-log-win outbox enqueue <directory> <batch-id> <observation.json> <receiver-key.hex>
  fdai-log-win outbox status <directory> <batch-id>
  fdai-log-win outbox acknowledge <directory> <receipt.json>
  fdai-log-win manual [--out <fdai-log-win-manual.html>] [--lang <ko|en>]
  fdai-log-win presets

ANALYZE OPTIONS:
  --report-xlsx <path>                    Write executive Excel (.xlsx) workbook (also emits sibling .html unless --no-html)
  --report-html <path>                    Write standalone single-file HTML security report (.html)
  --no-html                               Skip automatic sibling .html generation when using --report-xlsx
  --report-md <path>                      Write Markdown forensic report
  --report-csv <path>                     Write RFC-4180 forensic timeline CSV
  --report-json <path>                    Write full structured JSON report (fdai.log_win_dfir.v4)
  --report-observation-json <path>        Write a minimal local JSON summary for review routing
  --extra-input <path>                    Additional suspect log file/folder/archive to merge (repeatable)
  --export-ioc <path.csv>                 Export deduplicated actionable IoCs (IP/Account/URI/Host) as CSV
  --export-invariant-receipts <path>      Export verified ConservationViolationReceipts JSON for hybrid Cloud fusion
  --ingest-probe-result <path>            Feed back read-only probe results JSON for Closed-Loop Bayesian convergence
  --mode <offline-dfir|live-companion>    Execution plane mode (default: offline-dfir Mode A; live-companion Mode B)
  --emit-collect-script <path.ps1>        Write read-only PowerShell script to collect missing corroborating logs
  --emit-triage-script <path.ps1>         Write tailored read-only PowerShell Pre-Ransomware & AD live triage script
  --windows-preset <list>                 Auto-discover live Windows read-only paths: events,ad,exchange,iis,httperr,all
  --date <YYYY-MM-DD | START..END | all>  Filter by UTC date or inclusive date range
  --time-range <HH:MM-HH:MM>              Optional UTC time range within selected date(s)
  --from <ISO-8601>                       Explicit UTC start timestamp
  --to <ISO-8601>                         Explicit UTC end timestamp
  --tz <utc|kst|+09:00|-05:00>            Display & hourly-bucket timezone offset (default: utc)
  --dc-hosts <DC01,DC02>                  Explicit Domain Controller hostnames (auto-inferred when omitted)
  --require-channel <HOST=CHANNEL>       Require dated events for this host and channel (repeatable)
  --top <N>                               Top-N rows for IIS URL/IP/UA rankings (default: 20)
  --lang <ko|en>                          Report explanation language (default: ko)
  --mask-pii                              Mask both IPs and account names (same as --mask-scope all)
  --no-mask-pii                           Do not mask IPs/accounts (skip interactive prompt)
  --mask-scope <none|all|ip|account>      Granular masking control (interactive TTY prompts when omitted)
  --non-interactive, -y                   Never prompt interactively; defaults to no masking unless --mask-pii
  --ioc-file <path>                       Offline Threat Intel IoC list (IPs/domains/hashes/URLs)
  --allowlist <path>                      Trusted scanner/NAT/maintenance IP or account allowlist
  --profile <path>                        Enterprise AD baseline profile (JSON or key:value: dc/exchange/vdi/nat/sync_account/backup_account)
  --max-timeline <N>                      Maximum forensic timeline/attribution rows in Excel (default: 5000)
  --scope <label>                         Custom investigation scope label shown in Excel/HTML report header
  --quiet                                 Suppress stderr progress lines and interactive prompts

SUPPORTED INPUTS (Read-Only, Windows Share-Mode Safe):
  Binary Windows Event Logs (.evtx), Event Viewer XML/CSV (EN/KO, UTF-8/UTF-16/CP949),
  IIS W3C (IIS 6~10, XFF), HTTPERR, Exchange Server (2010~SE), Apache/Nginx Access,
  Linux (auth.log/secure/auditd/syslog/cron), Database (MSSQL/Postgres/MySQL/Oracle/Redis/Mongo),
  VPN/Firewall (CEF/LEEF/Syslog/RADIUS), ESXi/Hyper-V/Backup/K8s/Vault/DNS, folders, stdin (-), .gz/.tar/.tgz/.zip
"#;

pub fn run_cli(args: &[String]) -> Result<(), String> {
    if args.iter().any(|a| a == "-h" || a == "--help") {
        print!("{CLI_USAGE}");
        return Ok(());
    }
    if args.iter().any(|a| a == "-V" || a == "--version") {
        println!("fdai-log-win {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if args.is_empty() {
        if io::stdin().is_terminal() {
            return run_interactive_zero_arg();
        }
        print!("{CLI_USAGE}");
        return Ok(());
    }

    match args[0].as_str() {
        "analyze" => run_analyze_cmd(&args[1..]),
        "inspect" => run_inspect_cmd(&args[1..]),
        "outbox" => observation_outbox::run(&args[1..]),
        "manual" => run_manual_cmd(&args[1..]),
        "presets" => run_presets_cmd(),
        other if !other.starts_with('-') => run_analyze_cmd(args),
        other => Err(format!("unknown subcommand `{other}` (use --help)")),
    }
}

/// Interactive zero-argument launcher (e.g. double-clicking `fdai-log-win.exe` on Windows):
/// 1) Auto-scans the executable's directory for log files and lets the user confirm it OR pick another folder/file.
/// 2) Prompts whether to mask IPs / accounts / hostnames.
/// 3) Streams logs with live progress and writes a timestamped Excel report (with locked-file fallback).
/// 4) Offers opening the Excel report directly, collecting missing logs, or merging additional server logs.
fn run_interactive_zero_arg() -> Result<(), String> {
    let locale = WorkbookLocale::Ko;
    let ui = Palette::auto();
    let mut stderr = io::stderr();
    let _ = write!(stderr, "{}", ui.render_startup_banner(env!("CARGO_PKG_VERSION")));

    let exe_dir = resolve_exe_directory();
    let auto_logs = discover_logs_in_dir(&exe_dir);

    let (mut input_sources, output_dir) =
        match prompt_target_selection_interactive(&exe_dir, &auto_logs, &ui) {
            Some(picked) => picked,
            None => {
                let _ = writeln!(stderr, "\n  {} 분석을 취소하고 종료합니다.", ui.muted("•"));
                return Ok(());
            }
        };

    let mask_scope = prompt_mask_scope_interactive(locale, &ui);

    // Multi-round interactive investigation loop:
    // After each analysis round, display any missing corroborating logs and allow the operator to:
    //   1) Press `O` to open the generated Excel report immediately
    //   2) Supply additional suspect log folders/files/archives (cumulative multi-source merge & re-run)
    //   3) Press `R` to re-scan the existing folder(s) after copying newly collected logs into them
    //   4) Press `C` to generate a 100% read-only PowerShell collection script for the missing logs
    //   5) Press Enter or `Q` to finish
    let mut round: u32 = 1;
    loop {
        let report_xlsx = build_default_xlsx_path(&output_dir, round);
        let _ = writeln!(
            stderr,
            "\n{} {}",
            ui.step(&format!("▸ [3/3] 로그 분석 및 보고서 생성 (회차 #{round})")),
            ui.muted(&format!("· 입력 소스 {}개", input_sources.len()))
        );
        let _ = writeln!(
            stderr,
            "  {} {}",
            ui.muted("저장 예정:"),
            ui.accent(&report_xlsx.display().to_string())
        );

        let report = run_onprem_analysis(&AnalyzeOptions {
            inputs: input_sources.clone(),
            tz_offset_min: 9 * 60,
            tz_label: String::from("+09:00"),
            analysis_round: round,
            ..AnalyzeOptions::default()
        })?;

        print!("{}", render_terminal_summary_styled(&report, locale, ui.color));

        let _ = writeln!(
            stderr,
            "{} {}",
            ui.step("[4/4]"),
            ui.muted("Excel 보고서 및 단일 HTML 분석 보고서 생성 중...")
        );
        let (actual_path, bytes, sha, sheets) = write_onprem_xlsx_report_resilient(
            &report,
            &XlsxReportOptions {
                locale,
                mask_scope,
                max_timeline_rows: 5_000,
                scope_label: None,
            },
            &report_xlsx,
        )?;
        let report_html = actual_path.with_extension("html");
        let (actual_html_path, html_bytes, html_sha) = write_onprem_html_report_resilient(
            &report,
            &HtmlReportOptions {
                locale,
                mask_scope,
                scope_label: None,
            },
            &report_html,
        )?;
        println!(
            "\n  {} {}\n    {} {} {}\n    {} {} {}\n    {} 마스킹: {} · XLSX SHA-256: {} · HTML SHA-256: {}",
            ui.ok("✓"),
            ui.bold(&format!("보고서 저장 완료 (회차 #{round})")),
            ui.muted("Excel:"),
            ui.accent(&actual_path.display().to_string()),
            ui.muted(&format!("({}, {}개 시트)", format_bytes(bytes as u64), sheets)),
            ui.muted("HTML :"),
            ui.accent(&actual_html_path.display().to_string()),
            ui.muted(&format!("({}, 단일 파일 오프라인 브리핑)", format_bytes(html_bytes as u64))),
            ui.muted("정보 :"),
            mask_scope.label(locale),
            ui.muted(&sha[..16.min(sha.len())]),
            ui.muted(&html_sha[..16.min(html_sha.len())]),
        );

        match prompt_additional_logs_followup(
            &report,
            &output_dir,
            Some(&actual_path),
            Some(&actual_html_path),
            &mut input_sources,
            locale,
            &ui,
        ) {
            FollowupAction::ReRun => {
                round = round.saturating_add(1);
            }
            FollowupAction::Done => break,
        }
    }
    Ok(())
}

/// Resolve the directory containing the running `fdai-log-win(.exe)` binary, falling back to CWD.
#[must_use]
pub fn resolve_exe_directory() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            if parent.is_dir() {
                return parent.to_path_buf();
            }
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

/// Clean user-pasted or Windows Explorer drag-and-dropped path strings (strip quotes/whitespace).
#[must_use]
pub fn normalize_pasted_path(raw: &str) -> String {
    let mut s = raw.trim();
    if (s.starts_with('"') && s.ends_with('"') && s.len() >= 2)
        || (s.starts_with('\'') && s.ends_with('\'') && s.len() >= 2)
    {
        s = &s[1..s.len() - 1];
    }
    s.trim().to_string()
}

/// Parse one or more user-supplied paths separated by `;`, `,`, or multiple quoted drag-and-drop paths.
/// Preserves spaces inside quoted Windows paths such as `"C:\Case Logs\Web01" "C:\Case Logs\DC01"`.
#[must_use]
pub fn parse_multi_input_paths(raw: &str) -> Vec<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    // First split by `;` if present (safe on Windows paths containing spaces and commas)
    let mut raw_tokens: Vec<String> = Vec::new();
    if trimmed.contains(';') {
        for part in trimmed.split(';') {
            let clean = normalize_pasted_path(part);
            if !clean.is_empty() {
                raw_tokens.push(clean);
            }
        }
    } else if trimmed.matches('"').count() >= 4 {
        // Multiple quoted Explorer drag-and-drop items: `"C:\dir a" "C:\dir b"`
        let mut cur = String::new();
        let mut in_quote = false;
        for ch in trimmed.chars() {
            if ch == '"' {
                if in_quote {
                    let c = cur.trim().to_string();
                    if !c.is_empty() {
                        raw_tokens.push(c);
                    }
                    cur.clear();
                    in_quote = false;
                } else {
                    in_quote = true;
                }
            } else if in_quote {
                cur.push(ch);
            }
        }
    } else {
        let single = normalize_pasted_path(trimmed);
        let single_path = PathBuf::from(&single);
        if single_path.exists() || !single.contains(',') {
            if !single.is_empty() {
                raw_tokens.push(single);
            }
        } else {
            for part in single.split(',') {
                let clean = normalize_pasted_path(part);
                if !clean.is_empty() {
                    raw_tokens.push(clean);
                }
            }
        }
    }
    raw_tokens.into_iter().map(PathBuf::from).collect()
}

/// Merge newly supplied source paths into `existing` without duplicates; returns newly added count.
pub fn merge_unique_paths(existing: &mut Vec<PathBuf>, extra: Vec<PathBuf>) -> usize {
    let mut seen: BTreeSet<String> = existing
        .iter()
        .map(|p| p.to_string_lossy().to_ascii_lowercase())
        .collect();
    let mut added = 0usize;
    for p in extra {
        let key = p.to_string_lossy().to_ascii_lowercase();
        if seen.insert(key) {
            existing.push(p);
            added += 1;
        }
    }
    added
}

enum FollowupAction {
    ReRun,
    Done,
}

fn prompt_additional_logs_followup(
    report: &OnPremAnalysisReport,
    output_dir: &Path,
    last_xlsx_path: Option<&Path>,
    last_html_path: Option<&Path>,
    input_sources: &mut Vec<PathBuf>,
    locale: WorkbookLocale,
    ui: &Palette,
) -> FollowupAction {
    let mut stderr = io::stderr();
    loop {
        let _ = writeln!(stderr);
        if !report.missing_log_requests.is_empty() {
            let crit_cnt = report
                .missing_log_requests
                .iter()
                .filter(|r| r.priority == "CRITICAL")
                .count();
            let _ = writeln!(
                stderr,
                "{} {}",
                ui.notice("▸ 추가 로그 교차 검증 안내"),
                ui.muted(&format!(
                    "(누락 로그 {}건 · 긴급 {}건 — 추가 로그 확보 후 통합 재분석 가능)",
                    report.missing_log_requests.len(),
                    crit_cnt
                ))
            );
        } else {
            let _ = writeln!(
                stderr,
                "{} {}",
                ui.step("▸ 다음 작업 선택"),
                ui.muted("(다른 서버 로그를 추가해 통합 재분석할 수도 있습니다)")
            );
        }
        if let Some(html) = last_html_path {
            let name = html
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| html.display().to_string());
            let _ = writeln!(
                stderr,
                "    {}  HTML 정밀 분석 보고서 브라우저로 바로 열기 {}",
                ui.ok("[H]"),
                ui.muted(&format!("({name})"))
            );
        }
        if let Some(xlsx) = last_xlsx_path {
            let name = xlsx
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| xlsx.display().to_string());
            let _ = writeln!(
                stderr,
                "    {}  방금 생성된 Excel 보고서 바로 열기 {}",
                ui.ok("[O]"),
                ui.muted(&format!("({name})"))
            );
        }
        let _ = writeln!(
            stderr,
            "    {}  추가 로그 폴더/파일(.zip·.evtx·.log) 경로 입력 {}",
            ui.accent("[경로]"),
            ui.muted("(드래그&드롭 · 여러 경로는 `;` 구분)")
        );
        let _ = writeln!(
            stderr,
            "    {}  기존 폴더에 로그 복사 후 다시 스캔하여 재분석",
            ui.accent("[R]")
        );
        let _ = writeln!(
            stderr,
            "    {}  누락 로그 수집용 읽기전용 PowerShell 스크립트(.ps1) 생성",
            ui.accent("[C]")
        );
        let _ = writeln!(
            stderr,
            "    {}  현재 결과로 종료",
            ui.muted("[Enter / Q]")
        );
        let _ = write!(stderr, "  {} ", ui.prompt("▸ 선택 또는 추가 로그 경로 입력 >"));
        let _ = stderr.flush();

        let mut buf = String::new();
        if io::stdin().read_line(&mut buf).is_err() {
            return FollowupAction::Done;
        }
        let trimmed = buf.trim();
        if trimmed.is_empty()
            || matches!(trimmed.to_ascii_lowercase().as_str(), "q" | "quit" | "exit" | "n" | "no")
        {
            return FollowupAction::Done;
        }
        if matches!(trimmed.to_ascii_lowercase().as_str(), "h" | "html") {
            if let Some(html) = last_html_path {
                match open_file_in_os(html) {
                    Ok(()) => {
                        let _ = writeln!(
                            stderr,
                            "  {} HTML 분석 보고서를 브라우저에서 여는 중입니다: {}",
                            ui.ok("✓"),
                            ui.accent(&html.display().to_string())
                        );
                    }
                    Err(e) => {
                        let _ = writeln!(
                            stderr,
                            "  {} 자동 열기에 실패했습니다 ({e}). 파일 탐색기에서 직접 열어 주세요.",
                            ui.med("[안내]")
                        );
                    }
                }
                continue;
            }
        }
        if matches!(trimmed.to_ascii_lowercase().as_str(), "o" | "open") {
            if let Some(xlsx) = last_xlsx_path {
                match open_file_in_os(xlsx) {
                    Ok(()) => {
                        let _ = writeln!(
                            stderr,
                            "  {} Excel 보고서를 여는 중입니다: {}",
                            ui.ok("✓"),
                            ui.accent(&xlsx.display().to_string())
                        );
                    }
                    Err(e) => {
                        let _ = writeln!(
                            stderr,
                            "  {} 자동 열기에 실패했습니다 ({e}). 파일 탐색기에서 직접 열어 주세요.",
                            ui.med("[안내]")
                        );
                    }
                }
                continue;
            }
        }
        if matches!(trimmed.to_ascii_lowercase().as_str(), "r" | "rescan" | "retry") {
            let _ = writeln!(
                stderr,
                "  {} 기존 입력 경로({}개)를 다시 스캔하여 통합 재분석을 시작합니다.",
                ui.ok("✓"),
                input_sources.len()
            );
            return FollowupAction::ReRun;
        }
        if matches!(trimmed.to_ascii_lowercase().as_str(), "c" | "collect" | "script") {
            let ps1_path = build_default_collector_script_path(output_dir);
            let ps1 = render_windows_collector_ps1(report);
            match write_bytes_safe(&ps1_path, ps1.as_bytes()) {
                Ok(_) => {
                    println!(
                        "\n  {} {}\n    {} {}\n    {}",
                        ui.ok("✓"),
                        ui.bold("읽기전용 수집 스크립트 생성 완료"),
                        ui.muted("파일:"),
                        ui.accent(&ps1_path.display().to_string()),
                        ui.muted("대상 Windows 서버에서 관리자 PowerShell로 실행한 뒤, 생성된 폴더를 여기에 입력하세요.")
                    );
                }
                Err(e) => {
                    let _ = writeln!(stderr, "  {} 스크립트 저장 실패: {e}", ui.crit("[오류]"));
                }
            }
            continue;
        }

        let candidates = parse_multi_input_paths(trimmed);
        let mut valid_paths: Vec<PathBuf> = Vec::new();
        for cand in candidates {
            if !cand.exists() {
                let _ = writeln!(
                    stderr,
                    "  {} 경로를 찾을 수 없습니다: `{}`",
                    ui.med("[확인]"),
                    cand.display()
                );
                continue;
            }
            let (found, _) = expand_input_paths_tolerant(std::slice::from_ref(&cand));
            if found.is_empty() {
                let _ = writeln!(
                    stderr,
                    "  {} `{}` 에서 읽을 수 있는 로그 파일을 찾지 못했습니다.",
                    ui.med("[확인]"),
                    cand.display()
                );
                continue;
            }
            let _ = writeln!(
                stderr,
                "  {} 추가 로그 소스 확인: {} ({}개 파일)",
                ui.ok("✓"),
                ui.accent(&cand.display().to_string()),
                found.len()
            );
            valid_paths.push(cand);
        }

        if valid_paths.is_empty() {
            let _ = writeln!(
                stderr,
                "  {} 유효한 추가 로그가 없습니다. 경로를 다시 입력하거나 Enter를 눌러 종료하세요.",
                ui.muted("•")
            );
            continue;
        }
        let added = merge_unique_paths(input_sources, valid_paths);
        let _ = writeln!(
            stderr,
            "  {} {}개 신규 소스를 기존 로그에 병합했습니다 (총 {}개 소스). 통합 재분석을 시작합니다...",
            ui.ok("✓"),
            added,
            input_sources.len()
        );
        let _ = locale;
        return FollowupAction::ReRun;
    }
}

/// Interactive step [1/3]: shows auto-discovered logs in the executable folder (if any)
/// while always allowing the operator to specify another folder/file path (or drag-and-drop).
fn prompt_target_selection_interactive(
    exe_dir: &Path,
    auto_logs: &[PathBuf],
    ui: &Palette,
) -> Option<(Vec<PathBuf>, PathBuf)> {
    let mut stderr = io::stderr();
    let _ = writeln!(stderr, "\n{}", ui.step("▸ [1/3] 분석 대상 로그 선택"));

    if !auto_logs.is_empty() {
        let _ = writeln!(
            stderr,
            "  {} 현재 폴더에서 분석 가능한 로그 {}개를 자동으로 찾았습니다.",
            ui.ok("✓"),
            ui.bold(&auto_logs.len().to_string())
        );
        let _ = writeln!(
            stderr,
            "    {} {}",
            ui.muted("폴더:"),
            ui.accent(&exe_dir.display().to_string())
        );
        const PREVIEW_MAX: usize = 6;
        for path in auto_logs.iter().take(PREVIEW_MAX) {
            let rel = path
                .strip_prefix(exe_dir)
                .unwrap_or(path)
                .display()
                .to_string();
            let size_label = std::fs::metadata(path)
                .map(|m| format_bytes(m.len()))
                .unwrap_or_else(|_| String::from("-"));
            let _ = writeln!(
                stderr,
                "      {} {} {}",
                ui.muted("•"),
                rel,
                ui.muted(&format!("({size_label})"))
            );
        }
        if auto_logs.len() > PREVIEW_MAX {
            let _ = writeln!(
                stderr,
                "      {}",
                ui.muted(&format!("… 외 {}개 파일", auto_logs.len() - PREVIEW_MAX))
            );
        }
        let _ = writeln!(
            stderr,
            "\n  {} 이 폴더를 바로 분석하려면 {} 를 누르세요.",
            ui.muted("안내:"),
            ui.bold("[Enter]")
        );
        let _ = writeln!(
            stderr,
            "        다른 폴더나 파일의 로그를 분석하려면 경로를 입력하거나 탐색기에서 드래그&드롭하세요."
        );
        let _ = writeln!(
            stderr,
            "        {}",
            ui.muted("(여러 폴더/파일은 `;` 로 구분 · 취소 = q)")
        );
    } else {
        let _ = writeln!(
            stderr,
            "  {} 현재 실행 경로({})에 분석할 로그 파일이 없습니다.",
            ui.med("•"),
            ui.accent(&exe_dir.display().to_string())
        );
        let _ = writeln!(
            stderr,
            "    분석할 로그 폴더·파일(.evtx / .log / .zip 등) 경로를 입력하거나 탐색기에서 드래그&드롭하세요."
        );
        let _ = writeln!(
            stderr,
            "    {}",
            ui.muted("(여러 서버 로그를 한 번에 분석하려면 `;` 로 구분 · 취소 = q)")
        );
    }

    loop {
        if !auto_logs.is_empty() {
            let _ = write!(
                stderr,
                "  {} ",
                ui.prompt("▸ Enter = 현재 폴더 분석 / 다른 경로 입력 >")
            );
        } else {
            let _ = write!(stderr, "  {} ", ui.prompt("▸ 분석 대상 경로 입력 >"));
        }
        let _ = stderr.flush();

        let mut buf = String::new();
        if io::stdin().read_line(&mut buf).is_err() {
            return None;
        }
        let raw_trimmed = buf.trim();
        if raw_trimmed.is_empty() {
            if !auto_logs.is_empty() {
                let _ = writeln!(
                    stderr,
                    "  {} 현재 폴더({})의 로그 {}개를 분석 대상으로 선택했습니다.",
                    ui.ok("✓"),
                    ui.accent(&exe_dir.display().to_string()),
                    auto_logs.len()
                );
                return Some((vec![exe_dir.to_path_buf()], exe_dir.to_path_buf()));
            }
            let _ = writeln!(
                stderr,
                "  {} 경로가 비어 있습니다. 폴더/파일 경로를 입력하거나 q를 눌러 종료하세요.",
                ui.med("[확인]")
            );
            continue;
        }
        if matches!(raw_trimmed.to_ascii_lowercase().as_str(), "q" | "quit" | "exit") {
            return None;
        }
        if let Some(picked) = validate_user_target_paths(raw_trimmed, exe_dir, ui) {
            return Some(picked);
        }
    }
}

fn validate_user_target_paths(
    raw_trimmed: &str,
    default_out_dir: &Path,
    ui: &Palette,
) -> Option<(Vec<PathBuf>, PathBuf)> {
    let mut stderr = io::stderr();
    let candidates = parse_multi_input_paths(raw_trimmed);
    let mut valid_sources: Vec<PathBuf> = Vec::new();
    let mut total_files = 0usize;
    for candidate in candidates {
        if !candidate.exists() {
            let _ = writeln!(
                stderr,
                "  {} 경로를 찾을 수 없습니다: `{}` (오타를 확인 후 다시 입력하세요)",
                ui.med("[확인]"),
                candidate.display()
            );
            continue;
        }
        let (found, warns) = expand_input_paths_tolerant(std::slice::from_ref(&candidate));
        if found.is_empty() {
            let detail = warns
                .first()
                .cloned()
                .unwrap_or_else(|| String::from("읽을 수 있는 로그 파일이 0개입니다."));
            let _ = writeln!(
                stderr,
                "  {} `{}` 에서 분석할 로그를 찾지 못했습니다 ({detail}).",
                ui.med("[확인]"),
                candidate.display()
            );
            continue;
        }
        total_files += found.len();
        valid_sources.push(candidate);
    }
    if valid_sources.is_empty() {
        let _ = writeln!(
            stderr,
            "  {} 분석 가능한 로그가 있는 경로를 다시 입력하세요.",
            ui.muted("•")
        );
        return None;
    }
    let first = &valid_sources[0];
    let out_dir = if first.is_dir() {
        first.clone()
    } else {
        first
            .parent()
            .filter(|p| p.is_dir())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| default_out_dir.to_path_buf())
    };
    let _ = writeln!(
        stderr,
        "  {} 대상 소스 {}개 확인 완료 (총 {}개 로그 파일 발견)",
        ui.ok("✓"),
        valid_sources.len(),
        ui.bold(&total_files.to_string())
    );
    Some((valid_sources, out_dir))
}

fn current_kst_stamp() -> String {
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let iso = unix_ms_to_iso_utc(now_ms + 9 * 3_600_000);
    let stamp: String = iso.chars().filter(|c| c.is_ascii_digit()).take(14).collect();
    if stamp.len() >= 14 {
        format!("{}_{}", &stamp[..8], &stamp[8..14])
    } else {
        String::from("latest")
    }
}

fn build_default_xlsx_path(dir: &Path, round: u32) -> PathBuf {
    let suffix = current_kst_stamp();
    if round <= 1 {
        dir.join(format!("fdai-log-win-report_{suffix}.xlsx"))
    } else {
        dir.join(format!("fdai-log-win-report_{suffix}_round{round}.xlsx"))
    }
}

fn build_default_collector_script_path(dir: &Path) -> PathBuf {
    let suffix = current_kst_stamp();
    dir.join(format!("fdai_collect_additional_logs_{suffix}.ps1"))
}

fn run_manual_cmd(args: &[String]) -> Result<(), String> {
    let mut out_path: Option<PathBuf> = None;
    let mut locale = WorkbookLocale::Ko;
    let mut quiet = false;
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--out" | "-o" => {
                i += 1;
                out_path = Some(PathBuf::from(take_val(args, i, "--out")?));
            }
            "--lang" => {
                i += 1;
                let v = take_val(args, i, "--lang")?;
                locale = WorkbookLocale::parse_code(&v)?;
            }
            "--quiet" | "-q" => quiet = true,
            other if !other.starts_with('-') && out_path.is_none() => {
                out_path = Some(PathBuf::from(other));
            }
            other => return Err(format!("unknown manual option `{other}` (use --help)")),
        }
        i += 1;
    }

    let target = out_path.unwrap_or_else(|| {
        PathBuf::from(format!(
            "fdai-log-win-{}-manual.html",
            env!("CARGO_PKG_VERSION")
        ))
    });
    let bytes = crate::manual::write_manual_html(&target, locale)?;
    if !quiet {
        println!(
            "Wrote standalone single-file HTML manual ({} bytes): {}",
            bytes,
            target.display()
        );
    }
    Ok(())
}

fn run_presets_cmd() -> Result<(), String> {
    println!("Windows Live Read-Only Log Presets (--windows-preset):");
    for name in ["events", "ad", "iis", "httperr", "exchange", "all"] {
        let found = resolve_windows_preset_paths(name);
        println!("  - {name:<10}: {} existing path(s)", found.len());
        for p in found {
            println!("      {}", p.display());
        }
    }
    Ok(())
}

fn run_inspect_cmd(args: &[String]) -> Result<(), String> {
    let mut inputs: Vec<PathBuf> = Vec::new();
    let mut as_json = false;
    let mut quiet = false;
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => as_json = true,
            "--quiet" => quiet = true,
            "--windows-preset" => {
                i += 1;
                let preset = args
                    .get(i)
                    .ok_or_else(|| String::from("--windows-preset requires a value"))?;
                inputs.extend(resolve_windows_preset_paths(preset));
            }
            s if s.starts_with('-') && s != "-" => {
                return Err(format!("unknown inspect flag: {s}"));
            }
            s => inputs.push(PathBuf::from(s)),
        }
        i += 1;
    }
    if inputs.is_empty() {
        return Err(String::from(
            "inspect requires at least one file/directory path or --windows-preset",
        ));
    }
    let expanded = expand_input_paths(&inputs)?;
    let report = run_onprem_analysis(&AnalyzeOptions {
        inputs: expanded,
        max_timeline_rows: 200,
        quiet,
        ..AnalyzeOptions::default()
    })?;
    if as_json {
        let json = serde_json::to_string_pretty(&report.file_coverage)
            .map_err(|e| format!("failed to serialize inspect output: {e}"))?;
        println!("{json}");
    } else {
        println!(
            "Inspected {} file(s) / {} total events:",
            report.files_scanned, report.in_window_events
        );
        for fc in &report.file_coverage {
            println!(
                "  [{:<14}] {:>8} events | {:>5} alerts | {}",
                fc.format, fc.events_seen, fc.findings_emitted, fc.path
            );
        }
    }
    Ok(())
}

fn run_analyze_cmd(args: &[String]) -> Result<(), String> {
    let mut inputs: Vec<PathBuf> = Vec::new();
    let mut date_spec: Option<String> = None;
    let mut time_range: Option<String> = None;
    let mut from_iso: Option<String> = None;
    let mut to_iso: Option<String> = None;
    let mut report_xlsx: Option<PathBuf> = None;
    let mut report_html: Option<PathBuf> = None;
    let mut no_html = false;
    let mut report_md: Option<PathBuf> = None;
    let mut report_csv: Option<PathBuf> = None;
    let mut report_json: Option<PathBuf> = None;
    let mut report_observation_json: Option<PathBuf> = None;
    let mut export_ioc: Option<PathBuf> = None;
    let mut emit_collect_script: Option<PathBuf> = None;
    let mut emit_triage_script: Option<PathBuf> = None;
    let mut locale = WorkbookLocale::Ko;
    let mut explicit_mask_scope: Option<MaskScope> = None;
    let mut non_interactive = false;
    let mut tz_spec = String::from("utc");
    let mut dc_hosts: Vec<String> = Vec::new();
    let mut required_channels: Vec<(String, String)> = Vec::new();
    let mut top_n: usize = 20;
    let mut max_timeline_rows: usize = 5_000;
    let mut scope_label: Option<String> = None;
    let mut ioc_file: Option<PathBuf> = None;
    let mut allowlist_file: Option<PathBuf> = None;
    let mut profile_file: Option<PathBuf> = None;
    let mut export_invariant_receipts: Option<PathBuf> = None;
    let mut probe_results_file: Option<PathBuf> = None;
    let mut execution_plane = fdai_contracts::invariant_defense::ExecutionPlane::OnPremOfflineDfir;
    let mut quiet = false;

    let mut i = 0usize;
    while i < args.len() {
        let flag = args[i].as_str();
        match flag {
            "--date" => {
                i += 1;
                date_spec = Some(take_val(args, i, "--date")?);
            }
            "--time-range" => {
                i += 1;
                time_range = Some(take_val(args, i, "--time-range")?);
            }
            "--from" => {
                i += 1;
                from_iso = Some(take_val(args, i, "--from")?);
            }
            "--to" => {
                i += 1;
                to_iso = Some(take_val(args, i, "--to")?);
            }
            "--tz" => {
                i += 1;
                tz_spec = take_val(args, i, "--tz")?;
            }
            "--dc-hosts" => {
                i += 1;
                let v = take_val(args, i, "--dc-hosts")?;
                dc_hosts.extend(
                    v.split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty()),
                );
            }
            "--require-channel" => {
                i += 1;
                let raw = take_val(args, i, "--require-channel")?;
                let (host, channel) = raw.split_once('=')
                    .ok_or_else(|| String::from("--require-channel expects HOST=CHANNEL"))?;
                required_channels.push((host.to_owned(), channel.to_owned()));
            }
            "--top" => {
                i += 1;
                let v = take_val(args, i, "--top")?;
                top_n = v
                    .parse::<usize>()
                    .map_err(|_| format!("invalid --top value `{v}`"))?;
            }
            "--report-xlsx" => {
                i += 1;
                report_xlsx = Some(PathBuf::from(take_val(args, i, "--report-xlsx")?));
            }
            "--report-html" => {
                i += 1;
                report_html = Some(PathBuf::from(take_val(args, i, "--report-html")?));
            }
            "--no-html" => no_html = true,
            "--report-md" => {
                i += 1;
                report_md = Some(PathBuf::from(take_val(args, i, "--report-md")?));
            }
            "--report-csv" => {
                i += 1;
                report_csv = Some(PathBuf::from(take_val(args, i, "--report-csv")?));
            }
            "--report-json" => {
                i += 1;
                report_json = Some(PathBuf::from(take_val(args, i, "--report-json")?));
            }
            "--report-observation-json" => {
                i += 1;
                report_observation_json =
                    Some(PathBuf::from(take_val(args, i, "--report-observation-json")?));
            }
            "--extra-input" => {
                i += 1;
                let extra_raw = take_val(args, i, "--extra-input")?;
                inputs.extend(parse_multi_input_paths(&extra_raw));
            }
            "--export-ioc" => {
                i += 1;
                export_ioc = Some(PathBuf::from(take_val(args, i, "--export-ioc")?));
            }
            "--export-invariant-receipts" => {
                i += 1;
                export_invariant_receipts = Some(PathBuf::from(take_val(
                    args,
                    i,
                    "--export-invariant-receipts",
                )?));
            }
            "--ingest-probe-result" => {
                i += 1;
                probe_results_file = Some(PathBuf::from(take_val(
                    args,
                    i,
                    "--ingest-probe-result",
                )?));
            }
            "--mode" => {
                i += 1;
                let v = take_val(args, i, "--mode")?.to_ascii_lowercase();
                execution_plane = match v.as_str() {
                    "offline-dfir" | "mode-a" | "offline" => {
                        fdai_contracts::invariant_defense::ExecutionPlane::OnPremOfflineDfir
                    }
                    "live-companion" | "mode-b" | "companion" => {
                        fdai_contracts::invariant_defense::ExecutionPlane::OnPremLiveCompanion
                    }
                    _ => {
                        return Err(format!(
                            "invalid --mode `{v}` (expected offline-dfir or live-companion)"
                        ));
                    }
                };
            }
            "--emit-collect-script" => {
                i += 1;
                emit_collect_script = Some(PathBuf::from(take_val(args, i, "--emit-collect-script")?));
            }
            "--emit-triage-script" => {
                i += 1;
                emit_triage_script = Some(PathBuf::from(take_val(args, i, "--emit-triage-script")?));
            }
            "--lang" => {
                i += 1;
                let v = take_val(args, i, "--lang")?;
                locale = WorkbookLocale::parse_code(&v)?;
            }
            "--windows-preset" => {
                i += 1;
                let preset = take_val(args, i, "--windows-preset")?;
                let discovered = resolve_windows_preset_paths(&preset);
                if discovered.is_empty() {
                    return Err(format!(
                        "no existing Windows log directories found for --windows-preset `{preset}`"
                    ));
                }
                inputs.extend(discovered);
            }
            "--mask-pii" => explicit_mask_scope = Some(MaskScope::All),
            "--no-mask-pii" => explicit_mask_scope = Some(MaskScope::None),
            "--mask-scope" => {
                i += 1;
                let v = take_val(args, i, "--mask-scope")?;
                explicit_mask_scope = Some(parse_mask_scope_flag(&v)?);
            }
            "--non-interactive" | "-y" => non_interactive = true,
            "--max-timeline" => {
                i += 1;
                let v = take_val(args, i, "--max-timeline")?;
                max_timeline_rows = v
                    .parse::<usize>()
                    .map_err(|_| format!("invalid --max-timeline value `{v}`"))?;
            }
            "--scope" => {
                i += 1;
                scope_label = Some(take_val(args, i, "--scope")?);
            }
            "--ioc-file" => {
                i += 1;
                ioc_file = Some(PathBuf::from(take_val(args, i, "--ioc-file")?));
            }
            "--allowlist" => {
                i += 1;
                allowlist_file = Some(PathBuf::from(take_val(args, i, "--allowlist")?));
            }
            "--profile" => {
                i += 1;
                profile_file = Some(PathBuf::from(take_val(args, i, "--profile")?));
            }
            "--quiet" => quiet = true,
            s if s.starts_with('-') && s != "-" => {
                return Err(format!("unknown analyze flag: {s} (use --help)"));
            }
            s => inputs.push(PathBuf::from(s)),
        }
        i += 1;
    }

    if inputs.is_empty() {
        return Err(String::from(
            "analyze requires at least one log file/directory path or --windows-preset",
        ));
    }

    let (tz_offset_min, tz_label) = parse_tz_offset_minutes(&tz_spec)?;
    let (from_ms, to_ms) = resolve_date_time_window(
        date_spec.as_deref(),
        time_range.as_deref(),
        from_iso.as_deref(),
        to_iso.as_deref(),
    )?;

    let ui = Palette::auto();
    // Ask the operator interactively whether to mask IPs/accounts when running in a TTY
    // and no explicit masking flag was supplied (never blocks piped/CI/non-interactive runs).
    let mask_scope = match explicit_mask_scope {
        Some(scope) => scope,
        None if !non_interactive && !quiet && io::stdin().is_terminal() => {
            prompt_mask_scope_interactive(locale, &ui)
        }
        None => MaskScope::None,
    };

    let mut round: u32 = 1;
    let default_out_dir = report_xlsx
        .as_ref()
        .and_then(|p| p.parent())
        .filter(|p| p.is_dir())
        .map(Path::to_path_buf)
        .unwrap_or_else(resolve_exe_directory);

    loop {
        let report = run_onprem_analysis(&AnalyzeOptions {
            inputs: inputs.clone(),
            from_ms,
            to_ms,
            tz_offset_min,
            tz_label: tz_label.clone(),
            dc_hosts: dc_hosts.clone(),
            required_channels: required_channels.clone(),
            top_n,
            max_timeline_rows,
            ioc_file: ioc_file.clone(),
            allowlist_file: allowlist_file.clone(),
            profile_file: profile_file.clone(),
            analysis_round: round,
            execution_plane,
            probe_results_file: probe_results_file.clone(),
            quiet,
        })?;

        if !quiet {
            let stdout_color = ui.color && io::stdout().is_terminal();
            print!("{}", render_terminal_summary_styled(&report, locale, stdout_color));
        }

        let mut saved_xlsx_path: Option<PathBuf> = None;
        let mut saved_html_path: Option<PathBuf> = None;
        if let Some(ref xlsx_path) = report_xlsx {
            let target_xlsx = if round <= 1 {
                xlsx_path.clone()
            } else {
                let stem = xlsx_path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("fdai-log-win-report");
                let parent = xlsx_path.parent().unwrap_or_else(|| Path::new("."));
                parent.join(format!("{stem}_round{round}.xlsx"))
            };
            let (actual_path, bytes, sha, sheets) = write_onprem_xlsx_report_resilient(
                &report,
                &XlsxReportOptions {
                    locale,
                    mask_scope,
                    max_timeline_rows,
                    scope_label: scope_label.clone(),
                },
                &target_xlsx,
            )?;
            if !quiet {
                println!(
                    "[fdai-log-win] Excel report written: {} ({}, {} sheets, masking={}, sha256={})",
                    actual_path.display(),
                    format_bytes(bytes as u64),
                    sheets,
                    mask_scope.label(locale),
                    &sha[..16.min(sha.len())]
                );
            }
            saved_xlsx_path = Some(actual_path);
        }

        let effective_html_target = if let Some(ref explicit_html) = report_html {
            Some(if round <= 1 {
                explicit_html.clone()
            } else {
                let stem = explicit_html
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("fdai-log-win-report");
                let parent = explicit_html.parent().unwrap_or_else(|| Path::new("."));
                parent.join(format!("{stem}_round{round}.html"))
            })
        } else if !no_html {
            saved_xlsx_path.as_ref().map(|p| p.with_extension("html"))
        } else {
            None
        };
        if let Some(target_html) = effective_html_target {
            let (actual_html, html_bytes, html_sha) = write_onprem_html_report_resilient(
                &report,
                &HtmlReportOptions {
                    locale,
                    mask_scope,
                    scope_label: scope_label.clone(),
                },
                &target_html,
            )?;
            if !quiet {
                println!(
                    "[fdai-log-win] HTML report written: {} ({}, masking={}, sha256={})",
                    actual_html.display(),
                    format_bytes(html_bytes as u64),
                    mask_scope.label(locale),
                    &html_sha[..16.min(html_sha.len())]
                );
            }
            saved_html_path = Some(actual_html);
        }

        if let Some(ref md_path) = report_md {
            let md = render_markdown_report(&report, locale);
            write_bytes_safe(md_path, md.as_bytes())?;
            if !quiet {
                println!("[fdai-log-win] Markdown report written: {}", md_path.display());
            }
        }

        if let Some(ref csv_path) = report_csv {
            let csv = render_csv_timeline(&report, locale);
            write_bytes_safe(csv_path, csv.as_bytes())?;
            if !quiet {
                println!("[fdai-log-win] CSV timeline written: {}", csv_path.display());
            }
        }

        if let Some(ref json_path) = report_json {
            let json = serde_json::to_string_pretty(&report)
                .map_err(|e| format!("failed to serialize JSON report: {e}"))?;
            write_bytes_safe(json_path, json.as_bytes())?;
            if !quiet {
                println!("[fdai-log-win] JSON report written: {}", json_path.display());
            }
        }

        if let Some(ref path) = report_observation_json {
            let json = serde_json::to_vec_pretty(&observation::Observation::from_report(&report))
                .map_err(|e| format!("failed to serialize observation JSON: {e}"))?;
            write_bytes_safe(path, &json)?;
            if !quiet {
                println!("[fdai-log-win] Observation JSON written: {}", path.display());
            }
        }

        if let Some(ref ioc_out_path) = export_ioc {
            let ioc_csv = render_ioc_csv(&report, locale);
            write_bytes_safe(ioc_out_path, ioc_csv.as_bytes())?;
            if !quiet {
                println!(
                    "[fdai-log-win] Actionable IoC CSV written: {} ({} IoCs)",
                    ioc_out_path.display(),
                    report.extracted_iocs.len()
                );
            }
        }

        if let Some(ref rec_out_path) = export_invariant_receipts {
            let receipts = crate::invariant_defense::collect_exportable_conservation_receipts(
                &report.invariant_defense,
            );
            let json = serde_json::to_string_pretty(&receipts)
                .map_err(|e| format!("failed to serialize invariant receipts: {e}"))?;
            write_bytes_safe(rec_out_path, json.as_bytes())?;
            if !quiet {
                println!(
                    "[fdai-log-win] Invariant conservation receipts written: {} ({} receipts)",
                    rec_out_path.display(),
                    receipts.len()
                );
            }
        }

        if let Some(ref ps1_path) = emit_collect_script {
            let ps1 = render_windows_collector_ps1(&report);
            write_bytes_safe(ps1_path, ps1.as_bytes())?;
            if !quiet {
                println!(
                    "[fdai-log-win] Read-only collector script written: {}",
                    ps1_path.display()
                );
            }
        }

        if let Some(ref triage_path) = emit_triage_script {
            let ps1 = render_windows_triage_ps1(&report);
            write_bytes_safe(triage_path, ps1.as_bytes())?;
            if !quiet {
                println!(
                    "[fdai-log-win] Tailored read-only live triage script written: {}",
                    triage_path.display()
                );
            }
        }

        if !non_interactive && !quiet && io::stdin().is_terminal() && !report.missing_log_requests.is_empty() {
            match prompt_additional_logs_followup(
                &report,
                &default_out_dir,
                saved_xlsx_path.as_deref(),
                saved_html_path.as_deref(),
                &mut inputs,
                locale,
                &ui,
            ) {
                FollowupAction::ReRun => {
                    round = round.saturating_add(1);
                    continue;
                }
                FollowupAction::Done => break,
            }
        }
        break;
    }

    Ok(())
}

/// Parse `--mask-scope <none|all|ip|account>`.
pub fn parse_mask_scope_flag(raw: &str) -> Result<MaskScope, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "none" | "off" | "no" | "false" => Ok(MaskScope::None),
        "all" | "both" | "yes" | "true" => Ok(MaskScope::All),
        "ip" | "ips" | "ip_only" => Ok(MaskScope::IpOnly),
        "account" | "accounts" | "user" | "account_only" => Ok(MaskScope::AccountOnly),
        other => Err(format!(
            "invalid --mask-scope `{other}` (expected: none, all, ip, account)"
        )),
    }
}

/// Parse interactive menu input (`1`..`4`, `y`/`n`, `ip`, `account`) into a [`MaskScope`].
#[must_use]
pub fn parse_interactive_mask_choice(input: &str) -> MaskScope {
    match input.trim().to_ascii_lowercase().as_str() {
        "" | "1" | "n" | "no" | "none" => MaskScope::None,
        "2" | "y" | "yes" | "all" => MaskScope::All,
        "3" | "ip" | "ips" => MaskScope::IpOnly,
        "4" | "account" | "user" => MaskScope::AccountOnly,
        _ => MaskScope::None,
    }
}

fn prompt_mask_scope_interactive(locale: WorkbookLocale, ui: &Palette) -> MaskScope {
    let mut stderr = io::stderr();
    match locale {
        WorkbookLocale::Ko => {
            let _ = writeln!(stderr, "\n{}", ui.step("▸ [2/3] 개인정보 · 민감정보 마스킹 설정"));
            let _ = writeln!(
                stderr,
                "  {}",
                ui.muted("보고서에 포함되는 IP 주소·계정명·호스트명의 가명화 여부를 선택하세요.")
            );
            let _ = writeln!(
                stderr,
                "    {}  {}  {}",
                ui.ok("[1]"),
                ui.bold("원본 그대로 출력"),
                ui.muted("내부 포렌식·정밀 조사 권장 (기본값)")
            );
            let _ = writeln!(
                stderr,
                "    {}  전체 마스킹       {}",
                ui.accent("[2]"),
                ui.muted("IP·계정·호스트명 가명화 (외부 공유/경영진 보고용)")
            );
            let _ = writeln!(stderr, "    {}  IP 주소만 마스킹", ui.accent("[3]"));
            let _ = writeln!(stderr, "    {}  계정명만 마스킹", ui.accent("[4]"));
            let _ = write!(stderr, "  {} ", ui.prompt("▸ 선택 [1-4, Enter=1] >"));
        }
        WorkbookLocale::En => {
            let _ = writeln!(stderr, "\n{}", ui.step("▸ [2/3] PII / Sensitive Identifier Masking"));
            let _ = writeln!(
                stderr,
                "  {}",
                ui.muted("Choose whether to pseudonymize IP addresses, accounts, and hostnames in reports.")
            );
            let _ = writeln!(
                stderr,
                "    {}  {}  {}",
                ui.ok("[1]"),
                ui.bold("Keep raw values"),
                ui.muted("Recommended for internal forensic review (default)")
            );
            let _ = writeln!(
                stderr,
                "    {}  Mask all         {}",
                ui.accent("[2]"),
                ui.muted("Pseudonymize IPs, accounts, and hostnames (external sharing)")
            );
            let _ = writeln!(stderr, "    {}  Mask IP addresses only", ui.accent("[3]"));
            let _ = writeln!(stderr, "    {}  Mask account names only", ui.accent("[4]"));
            let _ = write!(stderr, "  {} ", ui.prompt("▸ Choice [1-4, Enter=1] >"));
        }
    }
    let _ = stderr.flush();
    let mut buf = String::new();
    if io::stdin().read_line(&mut buf).is_ok() {
        let chosen = parse_interactive_mask_choice(&buf);
        let _ = writeln!(
            stderr,
            "  {} {}: {}",
            ui.ok("✓"),
            locale.pick("Masking mode", "선택된 마스킹 모드"),
            ui.bold(chosen.label(locale))
        );
        chosen
    } else {
        MaskScope::None
    }
}

fn take_val(args: &[String], idx: usize, flag: &str) -> Result<String, String> {
    args.get(idx)
        .cloned()
        .ok_or_else(|| format!("missing value for {flag}"))
}
