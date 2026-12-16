//! Standalone Pure-Rust On-Premises Windows / Active Directory / Exchange Server DFIR
//! intrusion log analyzer CLI (`fdai-log-win`).
//!
//! Intentionally built as a separate binary from `fdai-log` so Azure/M365 cloud log analysis
//! stays lean while Windows incident responders get a dedicated portable `.exe` with binary
//! `.evtx` parsing, Active Directory / Exchange / IIS intrusion detection, kill-chain correlation,
//! and executive Korean/English Excel (`.xlsx`) reporting.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

pub mod detectors;
pub mod evtx_parser;
pub mod model;
pub mod parsers;
pub mod reader;
pub mod rules_catalog;
pub mod text_reports;
pub mod time_util;
pub mod xlsx_report;

use std::path::PathBuf;

use fdai_contracts::xlsx_workbook::WorkbookLocale;

use crate::detectors::{run_onprem_analysis, AnalyzeOptions};
use crate::reader::{expand_input_paths, resolve_windows_preset_paths};
use crate::text_reports::{
    render_csv_timeline, render_markdown_report, render_terminal_summary, write_bytes_safe,
    write_onprem_xlsx_report,
};
use crate::time_util::resolve_date_time_window;
use crate::xlsx_report::XlsxReportOptions;

pub const CLI_USAGE: &str = r#"FDAI On-Premises Windows / AD / Exchange Intrusion Analyzer (fdai-log-win)

Standalone, zero-upload, read-only Pure-Rust DFIR CLI for suspected compromised Windows
servers, Active Directory Domain Controllers, and Exchange / IIS servers.

USAGE:
  fdai-log-win analyze <paths...> --report-xlsx <report.xlsx> [OPTIONS]
  fdai-log-win analyze --windows-preset <events|ad|exchange|iis|all> --report-xlsx <report.xlsx> [OPTIONS]
  fdai-log-win inspect <paths...> [--json] [--quiet]
  fdai-log-win presets

ANALYZE OPTIONS:
  --report-xlsx <path>                    Write executive DFIR Excel (.xlsx) workbook with explanations & charts
  --report-md <path>                      Write Markdown forensic report
  --report-csv <path>                     Write RFC-4180 forensic timeline CSV
  --report-json <path>                    Write full structured JSON report (fdai.log_win_dfir.v1)
  --windows-preset <list>                 Auto-discover live Windows read-only log paths: events,ad,exchange,iis,all
  --date <YYYY-MM-DD | START..END | all>  Filter by UTC date or inclusive date range
  --time-range <HH:MM-HH:MM>              Optional UTC time range within selected date(s)
  --from <ISO-8601>                       Explicit UTC start timestamp
  --to <ISO-8601>                         Explicit UTC end timestamp
  --lang <ko|en>                          Report explanation language (default: ko)
  --mask-pii                              Pseudonymize hostnames/accounts/IPs in Excel report for external sharing
  --max-timeline <N>                      Maximum forensic timeline rows in Excel (default: 5000)
  --scope <label>                         Custom investigation scope label shown in Excel header
  --quiet                                 Suppress stderr scan progress lines

SUPPORTED INPUTS (Read-Only, Windows Share-Mode Safe):
  Binary Windows Event Logs (.evtx - Security, System, PowerShell, Sysmon, Directory Service, ADCS, Defender),
  wevtutil / Event Viewer XML (.xml), IIS W3C Extended Logs (.log), Exchange Server CSV logs
  (HttpProxy, MessageTracking, CmdletInfra, EWS, OWA, ECP, SMTP), Winlogbeat / EvtxECmd JSONL & CSV,
  UTF-16LE/BE & UTF-8 text, recursive folders, stdin (-), .gz, .tar, .tar.gz / .tgz, .zip
"#;

pub fn run_cli(args: &[String]) -> Result<(), String> {
    if args.is_empty() || args.iter().any(|a| a == "-h" || a == "--help") {
        print!("{CLI_USAGE}");
        return Ok(());
    }
    if args.iter().any(|a| a == "-V" || a == "--version") {
        println!("fdai-log-win {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }

    match args[0].as_str() {
        "analyze" => run_analyze_cmd(&args[1..]),
        "inspect" => run_inspect_cmd(&args[1..]),
        "presets" => run_presets_cmd(),
        other if !other.starts_with('-') => run_analyze_cmd(args),
        other => Err(format!("unknown subcommand `{other}` (use --help)")),
    }
}

fn run_presets_cmd() -> Result<(), String> {
    println!("Windows Live Read-Only Log Presets (--windows-preset):");
    for name in ["events", "ad", "iis", "exchange", "all"] {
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
        from_ms: None,
        to_ms: None,
        max_timeline_rows: 200,
        quiet,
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
    let mut report_md: Option<PathBuf> = None;
    let mut report_csv: Option<PathBuf> = None;
    let mut report_json: Option<PathBuf> = None;
    let mut locale = WorkbookLocale::Ko;
    let mut mask_pii = false;
    let mut max_timeline_rows: usize = 5_000;
    let mut scope_label: Option<String> = None;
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
            "--report-xlsx" => {
                i += 1;
                report_xlsx = Some(PathBuf::from(take_val(args, i, "--report-xlsx")?));
            }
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
            "--mask-pii" => mask_pii = true,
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

    let (from_ms, to_ms) = resolve_date_time_window(
        date_spec.as_deref(),
        time_range.as_deref(),
        from_iso.as_deref(),
        to_iso.as_deref(),
    )?;

    let report = run_onprem_analysis(&AnalyzeOptions {
        inputs,
        from_ms,
        to_ms,
        max_timeline_rows,
        quiet,
    })?;

    if !quiet {
        print!("{}", render_terminal_summary(&report, locale));
    }

    if let Some(xlsx_path) = report_xlsx {
        let (bytes, sha, sheets) = write_onprem_xlsx_report(
            &report,
            &XlsxReportOptions {
                locale,
                mask_pii,
                max_timeline_rows,
                scope_label,
            },
            &xlsx_path,
        )?;
        if !quiet {
            println!(
                "[fdai-log-win] Excel report written: {} ({} bytes, {} sheets, sha256={})",
                xlsx_path.display(),
                bytes,
                sheets,
                &sha[..16.min(sha.len())]
            );
        }
    }

    if let Some(md_path) = report_md {
        let md = render_markdown_report(&report, locale);
        write_bytes_safe(&md_path, md.as_bytes())?;
        if !quiet {
            println!("[fdai-log-win] Markdown report written: {}", md_path.display());
        }
    }

    if let Some(csv_path) = report_csv {
        let csv = render_csv_timeline(&report, locale);
        write_bytes_safe(&csv_path, csv.as_bytes())?;
        if !quiet {
            println!("[fdai-log-win] CSV timeline written: {}", csv_path.display());
        }
    }

    if let Some(json_path) = report_json {
        let json = serde_json::to_string_pretty(&report)
            .map_err(|e| format!("failed to serialize JSON report: {e}"))?;
        write_bytes_safe(&json_path, json.as_bytes())?;
        if !quiet {
            println!("[fdai-log-win] JSON report written: {}", json_path.display());
        }
    }

    Ok(())
}

fn take_val(args: &[String], idx: usize, flag: &str) -> Result<String, String> {
    args.get(idx)
        .cloned()
        .ok_or_else(|| format!("missing value for {flag}"))
}
