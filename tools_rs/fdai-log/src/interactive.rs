// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Interactive terminal date/time picker workflow for `fdai-log interactive <paths...>`.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::io::{self, BufRead, Write};
use std::path::PathBuf;

use fdai_contracts::xlsx_workbook::WorkbookLocale;

use crate::engine::{run_analyze, run_inspect, AnalyzeOptions, InspectOptions};
use crate::reader::CustomColumnMap;
use crate::report::{
    render_html_report, render_markdown_report, write_xlsx_report, write_zero_pii_summary_json,
};
use crate::time_util::resolve_date_time_window;

pub fn run_interactive_session(inputs: Vec<PathBuf>, no_cache: bool) -> Result<(), String> {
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

    let (from_ms, to_ms) =
        resolve_date_time_window(Some(&chosen_date), time_opt, None, None)?;

    let ioc_in = prompt_line(
        &mut reader,
        &mut stdout,
        "Include raw local IOCs (UPN/IP) in offline HTML/MD report? [y/N]: ",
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
        ..AnalyzeOptions::default()
    })?;

    let md = render_markdown_report(&bundle);
    let html = render_html_report(&bundle);
    let md_path = PathBuf::from(format!("{prefix}.md"));
    let html_path = PathBuf::from(format!("{prefix}.html"));
    let xlsx_path = PathBuf::from(format!("{prefix}.xlsx"));
    let json_path = PathBuf::from(format!("{prefix}-summary.json"));

    std::fs::write(&md_path, &md).map_err(|e| format!("failed to write markdown report: {e}"))?;
    std::fs::write(&html_path, &html).map_err(|e| format!("failed to write html report: {e}"))?;
    let _ = write_xlsx_report(&xlsx_path, &bundle, WorkbookLocale::Ko)?;
    write_zero_pii_summary_json(&json_path, &bundle.summary)?;

    println!("\n=== Analysis Complete ===");
    println!("  Rows evaluated : {} in-window ({} total seen)", bundle.summary.in_window_rows, bundle.summary.total_rows_seen);
    println!("  Signals emitted: {} (max score {})", bundle.summary.signals_emitted, bundle.summary.max_score_x100);
    println!("  Markdown report: {}", md_path.display());
    println!("  HTML report    : {}", html_path.display());
    println!("  Excel report   : {}", xlsx_path.display());
    println!("  Zero-PII JSON  : {} (safe to attach into FDAI Console /chat)", json_path.display());
    Ok(())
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
