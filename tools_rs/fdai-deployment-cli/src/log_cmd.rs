//! Unified `fdaictl log` subcommand integrating `fdai-log`'s Pure-Rust streaming security log
//! analyzer with `fdaictl`'s cryptographic entitlement / 30-day Trial gate and optional
//! VS Code GitHub Copilot CLI Zero-PII advisory bridge.
//!
//! Cross-platform: works identically on Linux and Windows.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::fs;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

use fdai_contracts::xlsx_workbook::WorkbookLocale;
use fdai_log::engine::{
    load_watchlists_from_files, run_analyze, run_inspect, AnalyzeOptions, InspectOptions,
};
use fdai_log::reader::CustomColumnMap;
use fdai_log::report::{
    parse_report_locale, render_csv_timeline, render_html_report, render_markdown_report,
    write_xlsx_report, write_zero_pii_summary_json,
};
use fdai_log::time_util::resolve_date_time_window;

use crate::copilot_bridge::{
    detect_copilot_environment, run_copilot_advisory, CopilotCliMode, CopilotProbeConfig,
    DEFAULT_COPILOT_TIMEOUT_SECS,
};
use crate::entitlement::{
    enforce_active_entitlement, resolve_entitlement, EntitlementDecision, EntitlementMode,
    EntitlementResolveConfig,
};

pub const LOG_CLI_USAGE: &str = r#"fdaictl log — Pure-Rust streaming security log analyzer (Windows & Linux)

Zero-upload, bounded-memory analyzer for multi-hundred-GB Entra ID Sign-in,
Microsoft 365 / Purview Unified Audit, Azure ARM Activity, and custom logs.

Usage:
  fdaictl log inspect <paths...> [--hourly] [--json] [--no-cache] [--quiet]
  fdaictl log interactive <paths...> [--no-cache] [--lang ko|en] [--copilot off|auto|on] [--copilot-timeout <secs>]
  fdaictl log analyze <paths...> [OPTIONS]

Analyze Options:
  --date <YYYY-MM-DD | START..END | all>  Filter by UTC date or inclusive date range
  --time-range <HH:MM-HH:MM>              Optional UTC time range within selected date(s)
  --from <ISO-8601>                       Explicit UTC start timestamp
  --to <ISO-8601>                         Explicit UTC end timestamp
  --buffer-hours <N>                      Pre-warm boundary context window in hours (default: 12)
  --report-html <path>                    Write self-contained interactive HTML report
  --report-md <path>                      Write Markdown forensic report
  --report-csv <path>                     Write RFC-4180 forensic timeline CSV
  --report-xlsx <path>                    Write Executive Excel (.xlsx) workbook
  --lang <ko|en>                          Report locale for --report-xlsx (default: ko)
  --summary-json <path>                   Write Zero-PII JSON (fdai.log_cli_summary.v1)
  --local-ioc-detail                      Reveal raw UPN/IP in OFFLINE HTML/MD/CSV/XLSX reports
  --max-actors <N>                        Bounded actor table ceiling (default: 65536)
  --max-ips <N>                           Bounded IP table ceiling (default: 65536)
  --ts-col <name>                         Custom log timestamp column name
  --actor-col <name>                      Custom log actor column name
  --ip-col <name>                         Custom log IP column name
  --severity-col <name>                   Custom log severity column name
  --no-cache                              Bypass .fdai-idx.json sidecar cache
  --quiet                                 Suppress stderr progress lines

Copilot CLI Advisory Options (Zero-PII summary only; advisory-only):
  --copilot <off|auto|on>                 Copilot CLI integration (default: off for analyze; auto for interactive)
  --copilot-prompt <question>             Custom advisory question for Copilot CLI (analyze only)
  --copilot-timeout <secs>                Timeout in seconds for Copilot CLI call (default: 60)

Entitlement & 30-day Trial:
  - Verified `secrets/integrity-signing-key.pem` or signed `FDAI_LICENSE_TOKEN` enables full mode.
  - Without a key or token, `fdaictl` runs a durable 30-day local Trial.
  - After 30-day Trial expiry, `log inspect` remains available while `log analyze`/`interactive` require a license.
"#;

/// Entry point for `fdaictl log ...`.
pub fn run_log_cli(args: &[String]) -> Result<String, String> {
    if args.is_empty() || args.iter().any(|a| matches!(a.as_str(), "--help" | "-h" | "help")) {
        return Ok(String::from(LOG_CLI_USAGE));
    }

    match args[0].as_str() {
        // `log inspect` is metadata/coverage inspection and remains allowed even after Trial expiry.
        "inspect" => run_log_inspect(&args[1..]),
        "analyze" => run_log_analyze_with_cfg(
            &args[1..],
            &EntitlementResolveConfig::from_env(),
            &CopilotProbeConfig::from_env(),
        ),
        "interactive" => run_log_interactive(&args[1..]),
        other if !other.starts_with('-') => run_log_interactive(args),
        other => Err(format!(
            "unknown log subcommand `{other}` (expected `inspect`, `analyze`, or `interactive`; run `fdaictl log --help`)"
        )),
    }
}

fn run_log_inspect(args: &[String]) -> Result<String, String> {
    let mut forwarded = Vec::with_capacity(args.len() + 1);
    forwarded.push(String::from("inspect"));
    forwarded.extend_from_slice(args);
    fdai_log::run_cli(&forwarded)?;
    Ok(String::new())
}

fn emit_trial_banner_if_needed(decision: &EntitlementDecision, quiet: bool) {
    if !quiet && decision.mode == EntitlementMode::TrialActive {
        eprintln!("[fdaictl] {}", decision.notice);
    }
}

fn prepare_output_path(path: &Path) -> Result<(), String> {
    if let Ok(meta) = fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            return Err(format!(
                "refusing to overwrite symlink output path `{}`",
                path.display()
            ));
        }
    }
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| {
                format!(
                    "failed to create output directory `{}`: {e}",
                    parent.display()
                )
            })?;
        }
    }
    Ok(())
}

fn take_flag_value(
    args: &[String],
    idx: &mut usize,
    inline_val: Option<&str>,
    flag: &str,
) -> Result<String, String> {
    if let Some(v) = inline_val {
        if v.is_empty() {
            return Err(format!("missing value for {flag}"));
        }
        return Ok(v.to_string());
    }
    *idx += 1;
    args.get(*idx)
        .cloned()
        .ok_or_else(|| format!("missing value for {flag}"))
}

pub fn run_log_analyze_with_cfg(
    args: &[String],
    entitlement_cfg: &EntitlementResolveConfig,
    copilot_cfg: &CopilotProbeConfig,
) -> Result<String, String> {
    let decision = resolve_entitlement(entitlement_cfg)?;
    if !decision.allows_execution {
        return Err(format!(
            "`fdaictl log analyze` blocked ({}): {}",
            decision.mode.as_str(),
            decision.notice
        ));
    }

    let mut inputs: Vec<PathBuf> = Vec::new();
    let mut date_spec: Option<String> = None;
    let mut time_range: Option<String> = None;
    let mut from_iso: Option<String> = None;
    let mut to_iso: Option<String> = None;
    let mut buffer_hours: u32 = 12;
    let mut max_actors: usize = 65_536;
    let mut max_ips: usize = 65_536;
    let mut local_ioc_detail = false;
    let mut no_cache = false;
    let mut quiet = false;
    let mut report_html: Option<PathBuf> = None;
    let mut report_md: Option<PathBuf> = None;
    let mut report_csv: Option<PathBuf> = None;
    let mut report_xlsx: Option<PathBuf> = None;
    let mut report_locale = WorkbookLocale::Ko;
    let mut summary_json: Option<PathBuf> = None;
    let mut ioc_file: Option<PathBuf> = None;
    let mut blocked_ip_file: Option<PathBuf> = None;
    let mut corp_nat_ips: Vec<String> = Vec::new();
    let mut custom_cols = CustomColumnMap::default();
    let mut copilot_mode = CopilotCliMode::Off;
    let mut copilot_mode_explicit = false;
    let mut copilot_prompt: Option<String> = None;
    let mut copilot_timeout_secs = DEFAULT_COPILOT_TIMEOUT_SECS;

    let mut i = 0_usize;
    while i < args.len() {
        let cur = args[i].as_str();
        let (flag, inline_val) = if cur.starts_with("--") {
            match cur.split_once('=') {
                Some((k, v)) => (k, Some(v)),
                None => (cur, None),
            }
        } else {
            (cur, None)
        };
        match flag {
            "--date" => date_spec = Some(take_flag_value(args, &mut i, inline_val, "--date")?),
            "--time-range" => {
                time_range = Some(take_flag_value(args, &mut i, inline_val, "--time-range")?)
            }
            "--from" => from_iso = Some(take_flag_value(args, &mut i, inline_val, "--from")?),
            "--to" => to_iso = Some(take_flag_value(args, &mut i, inline_val, "--to")?),
            "--buffer-hours" => {
                let v = take_flag_value(args, &mut i, inline_val, "--buffer-hours")?;
                buffer_hours = v
                    .parse::<u32>()
                    .map_err(|_| format!("invalid --buffer-hours: {v}"))?;
            }
            "--max-actors" => {
                let v = take_flag_value(args, &mut i, inline_val, "--max-actors")?;
                max_actors = v
                    .parse::<usize>()
                    .map_err(|_| format!("invalid --max-actors: {v}"))?;
            }
            "--max-ips" => {
                let v = take_flag_value(args, &mut i, inline_val, "--max-ips")?;
                max_ips = v
                    .parse::<usize>()
                    .map_err(|_| format!("invalid --max-ips: {v}"))?;
            }
            "--report-html" => {
                report_html = Some(PathBuf::from(take_flag_value(
                    args,
                    &mut i,
                    inline_val,
                    "--report-html",
                )?))
            }
            "--report-md" => {
                report_md = Some(PathBuf::from(take_flag_value(
                    args,
                    &mut i,
                    inline_val,
                    "--report-md",
                )?))
            }
            "--report-csv" => {
                report_csv = Some(PathBuf::from(take_flag_value(
                    args,
                    &mut i,
                    inline_val,
                    "--report-csv",
                )?))
            }
            "--report-xlsx" => {
                report_xlsx = Some(PathBuf::from(take_flag_value(
                    args,
                    &mut i,
                    inline_val,
                    "--report-xlsx",
                )?))
            }
            "--lang" => {
                let v = take_flag_value(args, &mut i, inline_val, "--lang")?;
                report_locale = parse_report_locale(&v)?;
            }
            "--summary-json" => {
                summary_json = Some(PathBuf::from(take_flag_value(
                    args,
                    &mut i,
                    inline_val,
                    "--summary-json",
                )?))
            }
            "--ts-col" => {
                custom_cols.ts_col = Some(take_flag_value(args, &mut i, inline_val, "--ts-col")?)
            }
            "--actor-col" => {
                custom_cols.actor_col =
                    Some(take_flag_value(args, &mut i, inline_val, "--actor-col")?)
            }
            "--ip-col" => {
                custom_cols.ip_col = Some(take_flag_value(args, &mut i, inline_val, "--ip-col")?)
            }
            "--severity-col" => {
                custom_cols.severity_col =
                    Some(take_flag_value(args, &mut i, inline_val, "--severity-col")?)
            }
            "--ioc-file" => {
                ioc_file = Some(PathBuf::from(take_flag_value(
                    args,
                    &mut i,
                    inline_val,
                    "--ioc-file",
                )?))
            }
            "--blocked-ip-file" => {
                blocked_ip_file = Some(PathBuf::from(take_flag_value(
                    args,
                    &mut i,
                    inline_val,
                    "--blocked-ip-file",
                )?))
            }
            "--corp-nat-ip" => corp_nat_ips.push(take_flag_value(
                args,
                &mut i,
                inline_val,
                "--corp-nat-ip",
            )?),
            "--copilot" => {
                let v = take_flag_value(args, &mut i, inline_val, "--copilot")?;
                copilot_mode = CopilotCliMode::parse_flag(&v)?;
                copilot_mode_explicit = true;
            }
            "--copilot-prompt" => {
                copilot_prompt = Some(take_flag_value(
                    args,
                    &mut i,
                    inline_val,
                    "--copilot-prompt",
                )?)
            }
            "--copilot-timeout" => {
                let v = take_flag_value(args, &mut i, inline_val, "--copilot-timeout")?;
                copilot_timeout_secs = v
                    .parse::<u64>()
                    .map_err(|_| format!("invalid --copilot-timeout: {v}"))?;
            }
            "--local-ioc-detail" if inline_val.is_none() => local_ioc_detail = true,
            "--no-cache" if inline_val.is_none() => no_cache = true,
            "--quiet" if inline_val.is_none() => quiet = true,
            s if s.starts_with('-') && s != "-" => {
                return Err(format!("unknown `fdaictl log analyze` flag: {cur}"));
            }
            s => inputs.push(PathBuf::from(s)),
        }
        i += 1;
    }

    if copilot_prompt.is_some() {
        if copilot_mode_explicit && copilot_mode == CopilotCliMode::Off {
            return Err(String::from(
                "`--copilot-prompt` cannot be combined with explicit `--copilot off`",
            ));
        }
        if !copilot_mode_explicit {
            copilot_mode = CopilotCliMode::Auto;
        }
    }

    if inputs.is_empty() {
        return Err(String::from(
            "`fdaictl log analyze` requires at least one file or directory path",
        ));
    }

    emit_trial_banner_if_needed(&decision, quiet);

    let (from_ms, to_ms) = resolve_date_time_window(
        date_spec.as_deref(),
        time_range.as_deref(),
        from_iso.as_deref(),
        to_iso.as_deref(),
    )?;

    let watchlists = load_watchlists_from_files(
        ioc_file.as_deref(),
        blocked_ip_file.as_deref(),
        &corp_nat_ips,
    )?;

    let bundle = run_analyze(&AnalyzeOptions {
        inputs,
        from_ms,
        to_ms,
        buffer_hours,
        max_actors,
        max_ips,
        local_ioc_detail,
        no_cache,
        quiet,
        custom_cols,
        watchlists,
    })?;

    let mut output_sections = Vec::new();
    let md = render_markdown_report(&bundle);
    if let Some(ref p) = report_md {
        prepare_output_path(p)?;
        fs::write(p, &md).map_err(|e| format!("failed to write `{}`: {e}", p.display()))?;
    } else {
        output_sections.push(md);
    }
    if let Some(ref p) = report_html {
        prepare_output_path(p)?;
        let html = render_html_report(&bundle);
        fs::write(p, html).map_err(|e| format!("failed to write `{}`: {e}", p.display()))?;
    }
    if let Some(ref p) = report_csv {
        prepare_output_path(p)?;
        let csv = render_csv_timeline(&bundle);
        fs::write(p, csv).map_err(|e| format!("failed to write `{}`: {e}", p.display()))?;
    }
    if let Some(ref p) = report_xlsx {
        prepare_output_path(p)?;
        let _ = write_xlsx_report(p, &bundle, report_locale)?;
    }
    if let Some(ref p) = summary_json {
        prepare_output_path(p)?;
        write_zero_pii_summary_json(p, &bundle.summary)?;
    }

    if copilot_mode != CopilotCliMode::Off {
        let summary_str = serde_json::to_string(&bundle.summary)
            .map_err(|e| format!("failed to serialize Zero-PII summary JSON: {e}"))?;
        let adv = run_copilot_advisory(
            copilot_mode,
            &summary_str,
            copilot_prompt.as_deref(),
            copilot_cfg,
            copilot_timeout_secs,
        )?;
        if adv.invoked {
            output_sections.push(format!(
                "\n## Copilot CLI Advisory Analysis (Zero-PII · Advisory-Only)\n\n{}",
                adv.output
            ));
        } else if let Some(notice) = adv.fallback_notice {
            if !quiet {
                eprintln!("[fdaictl copilot] {notice}");
            }
        }
    }

    Ok(output_sections.join("\n"))
}

fn run_log_interactive(args: &[String]) -> Result<String, String> {
    let decision = enforce_active_entitlement("log interactive")?;
    emit_trial_banner_if_needed(&decision, false);

    let mut inputs: Vec<PathBuf> = Vec::new();
    let mut no_cache = false;
    let mut copilot_mode = CopilotCliMode::Auto;
    let mut report_locale = WorkbookLocale::Ko;
    let mut copilot_timeout_secs = DEFAULT_COPILOT_TIMEOUT_SECS;

    let mut i = 0_usize;
    while i < args.len() {
        let cur = args[i].as_str();
        let (flag, inline_val) = if cur.starts_with("--") {
            match cur.split_once('=') {
                Some((k, v)) => (k, Some(v)),
                None => (cur, None),
            }
        } else {
            (cur, None)
        };
        match flag {
            "--no-cache" if inline_val.is_none() => no_cache = true,
            "--lang" => {
                let val = take_flag_value(args, &mut i, inline_val, "--lang")?;
                report_locale = parse_report_locale(&val)?;
            }
            "--copilot" => {
                let val = take_flag_value(args, &mut i, inline_val, "--copilot")?;
                copilot_mode = CopilotCliMode::parse_flag(&val)?;
            }
            "--copilot-timeout" => {
                let val = take_flag_value(args, &mut i, inline_val, "--copilot-timeout")?;
                copilot_timeout_secs = val
                    .parse::<u64>()
                    .map_err(|_| format!("invalid --copilot-timeout: {val}"))?;
            }
            s if s.starts_with('-') && s != "-" => {
                return Err(format!("unknown `fdaictl log interactive` flag: {cur}"));
            }
            s => inputs.push(PathBuf::from(s)),
        }
        i += 1;
    }

    if inputs.is_empty() {
        return Err(String::from(
            "`fdaictl log interactive` requires at least one file or directory path",
        ));
    }

    let idx = run_inspect(&InspectOptions {
        inputs: inputs.clone(),
        hourly: false,
        no_cache,
        quiet: false,
    })?;
    print!("{}", idx.render_terminal_table(false));

    let stdin = io::stdin();
    let mut reader = stdin.lock();
    let mut stdout = io::stdout();

    let spikes = idx.spike_dates();
    let default_date = spikes
        .first()
        .cloned()
        .or_else(|| idx.daily_buckets.keys().next_back().cloned())
        .unwrap_or_else(|| String::from("all"));

    let date_in = prompt_line(
        &mut reader,
        &mut stdout,
        &format!(
            "\nSelect date or range (YYYY-MM-DD, YYYY-MM-DD..YYYY-MM-DD, or all) [default: {default_date}]: "
        ),
    )?;
    let chosen_date = if date_in.is_empty() {
        default_date
    } else {
        date_in
    };

    let time_in = prompt_line(
        &mut reader,
        &mut stdout,
        "Optional UTC time range (HH:MM-HH:MM) [Enter = full day]: ",
    )?;
    let time_opt = if time_in.is_empty() {
        None
    } else {
        Some(time_in.as_str())
    };

    let (from_ms, to_ms) = resolve_date_time_window(Some(&chosen_date), time_opt, None, None)?;

    let ioc_in = prompt_line(
        &mut reader,
        &mut stdout,
        "Include raw local IOCs (UPN/IP) in offline HTML/MD/XLSX report? [y/N]: ",
    )?;
    let local_ioc_detail = matches!(ioc_in.to_ascii_lowercase().as_str(), "y" | "yes");

    let out_prefix = prompt_line(
        &mut reader,
        &mut stdout,
        "Output file prefix [default: ./fdai-log-report]: ",
    )?;
    let prefix = if out_prefix.is_empty() {
        String::from("./fdai-log-report")
    } else {
        out_prefix
    };

    let bundle = run_analyze(&AnalyzeOptions {
        inputs,
        from_ms,
        to_ms,
        buffer_hours: 12,
        max_actors: 65_536,
        max_ips: 65_536,
        local_ioc_detail,
        no_cache,
        quiet: false,
        custom_cols: CustomColumnMap::default(),
        watchlists: Default::default(),
    })?;

    let md = render_markdown_report(&bundle);
    let html = render_html_report(&bundle);
    let md_path = PathBuf::from(format!("{prefix}.md"));
    let html_path = PathBuf::from(format!("{prefix}.html"));
    let xlsx_path = PathBuf::from(format!("{prefix}.xlsx"));
    let json_path = PathBuf::from(format!("{prefix}-summary.json"));

    prepare_output_path(&md_path)?;
    prepare_output_path(&html_path)?;
    prepare_output_path(&xlsx_path)?;
    prepare_output_path(&json_path)?;
    fs::write(&md_path, &md).map_err(|e| format!("failed to write markdown report: {e}"))?;
    fs::write(&html_path, &html).map_err(|e| format!("failed to write html report: {e}"))?;
    let _ = write_xlsx_report(&xlsx_path, &bundle, report_locale)?;
    write_zero_pii_summary_json(&json_path, &bundle.summary)?;

    println!("\n=== Analysis Complete ===");
    println!("  Entitlement    : {}", decision.mode.as_str());
    println!(
        "  Rows evaluated : {} in-window ({} total seen)",
        bundle.summary.in_window_rows, bundle.summary.total_rows_seen
    );
    println!(
        "  Signals emitted: {} (max score {})",
        bundle.summary.signals_emitted, bundle.summary.max_score_x100
    );
    println!("  Markdown report: {}", md_path.display());
    println!("  HTML report    : {}", html_path.display());
    println!("  Excel report   : {}", xlsx_path.display());
    println!(
        "  Zero-PII JSON  : {} (safe to attach into FDAI Console /chat)",
        json_path.display()
    );

    if copilot_mode != CopilotCliMode::Off {
        let copilot_cfg = CopilotProbeConfig::from_env();
        let status = detect_copilot_environment(&copilot_cfg);
        let offer_copilot = match copilot_mode {
            CopilotCliMode::On => status.cli_available,
            CopilotCliMode::Auto => status.ready_for_auto,
            CopilotCliMode::Off => false,
        };
        if offer_copilot {
            let yn = prompt_line(
                &mut reader,
                &mut stdout,
                "\nVS Code GitHub Copilot CLI detected. Ask Copilot CLI for Zero-PII advisory analysis? [y/N]: ",
            )?;
            if matches!(yn.to_ascii_lowercase().as_str(), "y" | "yes") {
                let summary_str = serde_json::to_string(&bundle.summary)
                    .map_err(|e| format!("failed to serialize Zero-PII summary JSON: {e}"))?;
                loop {
                    let q = prompt_line(
                        &mut reader,
                        &mut stdout,
                        "Copilot question (Enter for executive summary, or 'q' to finish): ",
                    )?;
                    if matches!(q.to_ascii_lowercase().as_str(), "q" | "quit" | "exit") {
                        break;
                    }
                    let q_opt = if q.is_empty() { None } else { Some(q.as_str()) };
                    match run_copilot_advisory(
                        CopilotCliMode::On,
                        &summary_str,
                        q_opt,
                        &copilot_cfg,
                        copilot_timeout_secs,
                    ) {
                        Ok(adv) => {
                            println!(
                                "\n--- Copilot CLI Advisory (Zero-PII) ---\n{}\n---------------------------------------",
                                adv.output
                            );
                        }
                        Err(err) => {
                            eprintln!("[fdaictl copilot] {err}");
                            break;
                        }
                    }
                    let again = prompt_line(
                        &mut reader,
                        &mut stdout,
                        "Ask another Copilot follow-up question? [y/N]: ",
                    )?;
                    if !matches!(again.to_ascii_lowercase().as_str(), "y" | "yes") {
                        break;
                    }
                }
            }
        } else {
            eprintln!("[fdaictl copilot] {}", status.note);
        }
    }

    Ok(String::new())
}

fn prompt_line<R: BufRead, W: Write>(
    reader: &mut R,
    writer: &mut W,
    prompt: &str,
) -> Result<String, String> {
    writer
        .write_all(prompt.as_bytes())
        .and_then(|()| writer.flush())
        .map_err(|e| format!("prompt write error: {e}"))?;
    let mut line = String::new();
    let _ = reader
        .read_line(&mut line)
        .map_err(|e| format!("prompt read error: {e}"))?;
    Ok(line.trim().to_string())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::entitlement::TRIAL_DURATION_SECS;

    fn write_sample_entra_jsonl(dir: &std::path::Path) -> PathBuf {
        let p = dir.join("entra-sample.jsonl");
        let lines = concat!(
            "{\"createdDateTime\":\"2026-10-01T08:00:00Z\",\"userPrincipalName\":\"alice@contoso.invalid\",\"ipAddress\":\"198.51.100.10\",\"location\":{\"countryOrRegion\":\"KR\"},\"appDisplayName\":\"Azure Portal\",\"status\":{\"errorCode\":0}}\n",
            "{\"createdDateTime\":\"2026-10-01T08:05:00Z\",\"userPrincipalName\":\"alice@contoso.invalid\",\"ipAddress\":\"203.0.113.99\",\"location\":{\"countryOrRegion\":\"US\"},\"appDisplayName\":\"Azure Portal\",\"status\":{\"errorCode\":0}}\n"
        );
        fs::write(&p, lines).unwrap();
        p
    }

    #[test]
    fn log_analyze_runs_under_active_trial_and_blocks_after_30_day_expiry() {
        let tmp = std::env::temp_dir().join(format!("fdai_log_cmd_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let sample = write_sample_entra_jsonl(&tmp);
        let summary_out = tmp.join("summary.json");
        let html_out = tmp.join("report.html");
        let xlsx_out = tmp.join("report.xlsx");
        let trial_path = tmp.join("trial-state.json");
        let base_t = 1_760_000_000_i64;

        let active_cfg = EntitlementResolveConfig {
            search_root: Some(tmp.clone()),
            trial_state_path: Some(trial_path.clone()),
            now_unix_s_override: Some(base_t),
            ..Default::default()
        };
        let copilot_cfg = CopilotProbeConfig {
            env_override: Some(vec![]),
            extension_roots_override: Some(vec![]),
            explicit_cli_bin_override: None,
            skip_gh_extension_exec_check: true,
        };

        let args = vec![
            sample.display().to_string(),
            String::from("--summary-json"),
            summary_out.display().to_string(),
            String::from("--report-html"),
            html_out.display().to_string(),
            String::from("--report-xlsx"),
            xlsx_out.display().to_string(),
            String::from("--quiet"),
        ];
        let md = run_log_analyze_with_cfg(&args, &active_cfg, &copilot_cfg)
            .expect("log analyze must succeed under active 30-day trial");
        assert!(!md.is_empty());
        assert!(summary_out.is_file());
        assert!(html_out.is_file());
        assert!(xlsx_out.is_file());

        // After 30 days: analyze MUST be blocked while inspect stays allowed.
        let expired_cfg = EntitlementResolveConfig {
            now_unix_s_override: Some(base_t + TRIAL_DURATION_SECS + 10),
            ..active_cfg
        };
        let err = run_log_analyze_with_cfg(&args, &expired_cfg, &copilot_cfg)
            .expect_err("log analyze must block after 30-day trial expiry");
        assert!(err.contains("trial-expired"));

        let inspect_out = run_log_inspect(&[
            sample.display().to_string(),
            String::from("--json"),
            String::from("--quiet"),
        ]);
        assert!(inspect_out.is_ok());

        let _ = fs::remove_dir_all(&tmp);
    }

    #[cfg(unix)]
    #[test]
    fn log_analyze_with_mock_copilot_cli_invokes_zero_pii_advisory() {
        use std::os::unix::fs::PermissionsExt;

        let tmp =
            std::env::temp_dir().join(format!("fdai_log_cmd_copilot_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let sample = write_sample_entra_jsonl(&tmp);
        let mock_cli = tmp.join("mock-copilot.sh");
        fs::write(&mock_cli, "#!/bin/sh\necho \"MOCK_COPILOT_TRIAGE_OK\"\n").unwrap();
        fs::set_permissions(&mock_cli, fs::Permissions::from_mode(0o755)).unwrap();

        let ent_cfg = EntitlementResolveConfig {
            search_root: Some(tmp.clone()),
            trial_state_path: Some(tmp.join("trial.json")),
            now_unix_s_override: Some(1_760_000_000),
            ..Default::default()
        };
        let copilot_cfg = CopilotProbeConfig {
            env_override: Some(vec![(String::from("TERM_PROGRAM"), String::from("vscode"))]),
            extension_roots_override: Some(vec![]),
            explicit_cli_bin_override: Some(mock_cli),
            skip_gh_extension_exec_check: true,
        };
        let args = vec![
            sample.display().to_string(),
            String::from("--copilot"),
            String::from("auto"),
            String::from("--copilot-prompt"),
            String::from("Give top containment actions"),
            String::from("--quiet"),
        ];
        let out = run_log_analyze_with_cfg(&args, &ent_cfg, &copilot_cfg)
            .expect("log analyze with --copilot auto must succeed");
        assert!(out.contains("MOCK_COPILOT_TRIAGE_OK"));

        // `--copilot-prompt=...` without `--copilot` auto-promotes to Auto and creates nested report dirs.
        let nested_html = tmp.join("nested").join("dir").join("report.html");
        let auto_args = vec![
            sample.display().to_string(),
            format!("--report-html={}", nested_html.display()),
            String::from("--copilot-prompt=Prioritize containment"),
            String::from("--lang=en"),
            String::from("--quiet"),
        ];
        let out_auto = run_log_analyze_with_cfg(&auto_args, &ent_cfg, &copilot_cfg)
            .expect("copilot-prompt must auto-promote to Auto and create nested dirs");
        assert!(out_auto.contains("MOCK_COPILOT_TRIAGE_OK"));
        assert!(nested_html.is_file());

        // Explicit `--copilot=off` + `--copilot-prompt` must error rather than silently dropping the prompt.
        let conflict_args = vec![
            sample.display().to_string(),
            String::from("--copilot=off"),
            String::from("--copilot-prompt=Should fail"),
        ];
        let conflict_err = run_log_analyze_with_cfg(&conflict_args, &ent_cfg, &copilot_cfg)
            .expect_err("explicit --copilot off with --copilot-prompt must error");
        assert!(conflict_err.contains("--copilot-prompt"));

        let _ = fs::remove_dir_all(&tmp);
    }
}
