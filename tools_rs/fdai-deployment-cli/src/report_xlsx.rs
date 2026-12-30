// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![forbid(unsafe_code)]
#![deny(clippy::all)]

//! Pure-Rust `fdaictl report` subcommand handler for executive `.xlsx` generation.
//! Shares `fdai-contracts::xlsx_workbook::WorkbookSpec` and `fdai-xlsx-export` directly with
//! Console Web so CLI and browser downloads produce identical workbooks.

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use fdai_contracts::xlsx_workbook::{WorkbookLocale, WorkbookSpec};
use fdai_xlsx_export::analyze::{
    analyze_bytes_to_workbook_spec, AnalyzeOptions, InputFormat,
};
use fdai_xlsx_export::sample::build_executive_sample_spec;
use fdai_xlsx_export::write_xlsx_atomic;

const REPORT_HELP: &str = "\
fdaictl report - Generate executive Excel (.xlsx) reports with Summary dashboard & detail sheets

Usage:
  fdaictl report sample --out <path.xlsx> [--lang ko|en] [--force] [--emit-spec <path.json>] [--output json]
  fdaictl report render --spec <path.json|-> --out <path.xlsx> [--lang ko|en] [--force] [--output json]
  fdaictl report analyze <input|-> --out <path.xlsx> [--format auto|csv|tsv|json|jsonl] [--lang ko|en] [OPTIONS]
  fdaictl analyze <input|-> --out <path.xlsx> [--format auto|csv|tsv|json|jsonl] [--lang ko|en] [OPTIONS]

Subcommands:
  sample   Generate a rich multi-subscription sample workbook to preview FDAI XLSX design quality
  render   Render a declarative WorkbookSpec JSON (file or '-' for stdin) into an executive .xlsx
  analyze  Analyze CSV/TSV/JSON/JSONL data into an executive Summary dashboard + structured detail sheets

Options:
  --out <path>          Destination .xlsx path (required; fails closed if file exists without --force)
  --spec <path|->       Input WorkbookSpec JSON file path, or '-' to read from stdin (render only)
  --in <path|->         Input dataset path (or pass positionally after 'analyze'; '-' reads stdin)
  --format <fmt>        Input format: auto|csv|tsv|json|jsonl (default: auto, analyze only)
  --title <text>        Custom report title (analyze only)
  --subtitle <text>     Custom report subtitle (analyze only)
  --scope <text>        Custom report scope label (analyze only)
  --window <text>       Custom report time window label (analyze only)
  --sheet-name <name>   Custom primary detail sheet name (analyze only)
  --lang <ko|en>        Workbook locale (default: ko for sample/analyze; preserves spec locale for render)
  --emit-spec <path>    Also write the generated WorkbookSpec JSON to <path> (sample/analyze)
  --force               Overwrite an existing --out file atomically
  --output <text|json>  Output format for CLI receipt (default: text)
  --help, -h            Show this help message
";

/// Entry point for `fdaictl report ...`.
pub fn run_report_cli(args: &[String]) -> Result<String, String> {
    run_report_cli_with_entitlement(args, &crate::entitlement::EntitlementResolveConfig::from_env())
}

pub fn run_report_cli_with_entitlement(
    args: &[String],
    ent_cfg: &crate::entitlement::EntitlementResolveConfig,
) -> Result<String, String> {
    if args.is_empty() || matches!(args[0].as_str(), "--help" | "-h" | "help") {
        return Ok(String::from(REPORT_HELP));
    }

    match args[0].as_str() {
        "sample" => {
            if !args[1..].iter().any(|a| matches!(a.as_str(), "--help" | "-h")) {
                enforce_entitlement_with_cfg("report sample", ent_cfg)?;
            }
            run_report_sample(&args[1..])
        }
        "render" => {
            if !args[1..].iter().any(|a| matches!(a.as_str(), "--help" | "-h")) {
                enforce_entitlement_with_cfg("report render", ent_cfg)?;
            }
            run_report_render(&args[1..])
        }
        "analyze" => run_analyze_cli_with_entitlement(&args[1..], ent_cfg),
        other => Err(format!(
            "unknown report subcommand '{other}' (expected 'sample', 'render', or 'analyze'; run 'fdaictl report --help')"
        )),
    }
}

fn enforce_entitlement_with_cfg(
    command_label: &str,
    ent_cfg: &crate::entitlement::EntitlementResolveConfig,
) -> Result<(), String> {
    let decision = crate::entitlement::resolve_entitlement(ent_cfg)?;
    if !decision.allows_execution {
        return Err(format!(
            "`fdaictl {command_label}` blocked ({}): {}",
            decision.mode.as_str(),
            decision.notice
        ));
    }
    Ok(())
}

/// Entry point for `fdaictl analyze <input|-> --out <path.xlsx> [OPTIONS]`.
pub fn run_analyze_cli(args: &[String]) -> Result<String, String> {
    run_analyze_cli_with_entitlement(args, &crate::entitlement::EntitlementResolveConfig::from_env())
}

pub fn run_analyze_cli_with_entitlement(
    args: &[String],
    ent_cfg: &crate::entitlement::EntitlementResolveConfig,
) -> Result<String, String> {
    if args.is_empty() || args.iter().any(|a| matches!(a.as_str(), "--help" | "-h" | "help")) {
        return Ok(String::from(REPORT_HELP));
    }
    enforce_entitlement_with_cfg("analyze", ent_cfg)?;

    let mut input_src: Option<String> = None;
    let mut out_path: Option<PathBuf> = None;
    let mut emit_spec_path: Option<PathBuf> = None;
    let mut format = InputFormat::Auto;
    let mut locale = WorkbookLocale::Ko;
    let mut title: Option<String> = None;
    let mut subtitle: Option<String> = None;
    let mut scope: Option<String> = None;
    let mut window: Option<String> = None;
    let mut sheet_name: Option<String> = None;
    let mut force = false;
    let mut json_output = false;

    let mut i = 0_usize;
    while i < args.len() {
        match args[i].as_str() {
            "--in" | "-i" => {
                let val = next_arg(args, &mut i, "--in")?;
                input_src = Some(val.to_string());
            }
            "--out" | "-o" => {
                let val = next_arg(args, &mut i, "--out")?;
                out_path = Some(PathBuf::from(val));
            }
            "--format" => {
                let val = next_arg(args, &mut i, "--format")?;
                format = InputFormat::parse_code(val)?;
            }
            "--lang" => {
                let val = next_arg(args, &mut i, "--lang")?;
                locale = WorkbookLocale::parse_code(val)?;
            }
            "--title" => {
                let val = next_arg(args, &mut i, "--title")?;
                title = Some(val.to_string());
            }
            "--subtitle" => {
                let val = next_arg(args, &mut i, "--subtitle")?;
                subtitle = Some(val.to_string());
            }
            "--scope" => {
                let val = next_arg(args, &mut i, "--scope")?;
                scope = Some(val.to_string());
            }
            "--window" => {
                let val = next_arg(args, &mut i, "--window")?;
                window = Some(val.to_string());
            }
            "--sheet-name" => {
                let val = next_arg(args, &mut i, "--sheet-name")?;
                sheet_name = Some(val.to_string());
            }
            "--emit-spec" => {
                let val = next_arg(args, &mut i, "--emit-spec")?;
                emit_spec_path = Some(PathBuf::from(val));
            }
            "--force" => {
                force = true;
            }
            "--output" => {
                let val = next_arg(args, &mut i, "--output")?;
                json_output = parse_output_format(val)?;
            }
            other if !other.starts_with('-') || other == "-" => {
                if input_src.is_some() {
                    return Err(format!(
                        "unexpected extra positional argument '{other}' for 'fdaictl analyze'"
                    ));
                }
                input_src = Some(other.to_string());
            }
            other => {
                return Err(format!("unknown option '{other}' for 'fdaictl analyze'"));
            }
        }
        i += 1;
    }

    let src = input_src.ok_or_else(|| {
        String::from("missing input dataset path (pass '<file>' or '-' for stdin)")
    })?;
    let out = out_path.ok_or_else(|| {
        String::from("missing required '--out <path.xlsx>' option for 'fdaictl analyze'")
    })?;

    let (raw_bytes, source_name) = if src == "-" {
        let mut buf = Vec::new();
        io::stdin()
            .read_to_end(&mut buf)
            .map_err(|err| format!("failed to read dataset from stdin: {err}"))?;
        (buf, String::from("stdin"))
    } else {
        let bytes = fs::read(&src)
            .map_err(|err| format!("failed to read dataset '{src}': {err}"))?;
        let display_name = Path::new(&src)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&src)
            .to_string();
        (bytes, display_name)
    };

    let opts = AnalyzeOptions {
        source_name,
        format,
        locale,
        title,
        subtitle,
        scope,
        window,
        sheet_name,
        generated_at: current_utc_iso8601(),
    };

    let spec = analyze_bytes_to_workbook_spec(&raw_bytes, &opts).map_err(|err| err.to_string())?;
    if let Some(spec_path) = emit_spec_path.as_deref() {
        write_spec_json(&spec, spec_path, force)?;
    }
    let receipt = write_xlsx_atomic(&spec, &out, force).map_err(|err| err.to_string())?;
    format_receipt(&receipt, json_output)
}

fn current_utc_iso8601() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    // Civil-date conversion from Unix epoch seconds (Howard Hinnant's algorithm, pure std).
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3600;
    let minute = (rem % 3600) / 60;
    let second = rem % 60;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(month <= 2);

    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

fn run_report_sample(args: &[String]) -> Result<String, String> {
    if args.iter().any(|a| matches!(a.as_str(), "--help" | "-h")) {
        return Ok(String::from(REPORT_HELP));
    }

    let mut out_path: Option<PathBuf> = None;
    let mut emit_spec_path: Option<PathBuf> = None;
    let mut locale = WorkbookLocale::Ko;
    let mut force = false;
    let mut json_output = false;

    let mut i = 0_usize;
    while i < args.len() {
        match args[i].as_str() {
            "--out" | "-o" => {
                let val = next_arg(args, &mut i, "--out")?;
                out_path = Some(PathBuf::from(val));
            }
            "--emit-spec" => {
                let val = next_arg(args, &mut i, "--emit-spec")?;
                emit_spec_path = Some(PathBuf::from(val));
            }
            "--lang" => {
                let val = next_arg(args, &mut i, "--lang")?;
                locale = WorkbookLocale::parse_code(val)?;
            }
            "--force" => {
                force = true;
            }
            "--output" => {
                let val = next_arg(args, &mut i, "--output")?;
                json_output = parse_output_format(val)?;
            }
            other => {
                return Err(format!("unknown option '{other}' for 'fdaictl report sample'"));
            }
        }
        i += 1;
    }

    let out = out_path.ok_or_else(|| {
        String::from("missing required '--out <path.xlsx>' option for 'fdaictl report sample'")
    })?;

    let spec = build_executive_sample_spec(locale);
    if let Some(spec_path) = emit_spec_path.as_deref() {
        write_spec_json(&spec, spec_path, force)?;
    }

    let receipt = write_xlsx_atomic(&spec, &out, force).map_err(|err| err.to_string())?;
    format_receipt(&receipt, json_output)
}

fn run_report_render(args: &[String]) -> Result<String, String> {
    if args.iter().any(|a| matches!(a.as_str(), "--help" | "-h")) {
        return Ok(String::from(REPORT_HELP));
    }

    let mut spec_src: Option<String> = None;
    let mut out_path: Option<PathBuf> = None;
    let mut locale_override: Option<WorkbookLocale> = None;
    let mut force = false;
    let mut json_output = false;

    let mut i = 0_usize;
    while i < args.len() {
        match args[i].as_str() {
            "--spec" => {
                let val = next_arg(args, &mut i, "--spec")?;
                spec_src = Some(val.to_string());
            }
            "--out" | "-o" => {
                let val = next_arg(args, &mut i, "--out")?;
                out_path = Some(PathBuf::from(val));
            }
            "--lang" => {
                let val = next_arg(args, &mut i, "--lang")?;
                locale_override = Some(WorkbookLocale::parse_code(val)?);
            }
            "--force" => {
                force = true;
            }
            "--output" => {
                let val = next_arg(args, &mut i, "--output")?;
                json_output = parse_output_format(val)?;
            }
            other => {
                return Err(format!("unknown option '{other}' for 'fdaictl report render'"));
            }
        }
        i += 1;
    }

    let src = spec_src.ok_or_else(|| {
        String::from("missing required '--spec <path.json|->' option for 'fdaictl report render'")
    })?;
    let out = out_path.ok_or_else(|| {
        String::from("missing required '--out <path.xlsx>' option for 'fdaictl report render'")
    })?;

    let raw_json = if src == "-" {
        let mut buf = String::new();
        io::stdin()
            .read_to_string(&mut buf)
            .map_err(|err| format!("failed to read WorkbookSpec JSON from stdin: {err}"))?;
        buf
    } else {
        fs::read_to_string(&src)
            .map_err(|err| format!("failed to read WorkbookSpec JSON '{src}': {err}"))?
    };

    let mut spec: WorkbookSpec = serde_json::from_str(&raw_json)
        .map_err(|err| format!("failed to parse WorkbookSpec JSON: {err}"))?;
    if let Some(loc) = locale_override {
        spec.meta.locale = loc;
    }

    let receipt = write_xlsx_atomic(&spec, &out, force).map_err(|err| err.to_string())?;
    format_receipt(&receipt, json_output)
}

fn next_arg<'a>(args: &'a [String], idx: &mut usize, flag: &str) -> Result<&'a str, String> {
    let next = *idx + 1;
    if next >= args.len() {
        return Err(format!("option '{flag}' requires a value"));
    }
    *idx = next;
    Ok(args[next].as_str())
}

fn parse_output_format(raw: &str) -> Result<bool, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "text" => Ok(false),
        "json" => Ok(true),
        other => Err(format!(
            "unsupported --output format '{other}' (expected 'text' or 'json')"
        )),
    }
}

fn write_spec_json(spec: &WorkbookSpec, path: &Path, force: bool) -> Result<(), String> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)
            .map_err(|err| format!("failed to create directory '{}': {err}", parent.display()))?;
    }
    let pretty = serde_json::to_string_pretty(spec)
        .map_err(|err| format!("failed to serialize WorkbookSpec JSON: {err}"))?;
    let failed =
        |err: std::io::Error| format!("failed to write WorkbookSpec JSON '{}': {err}", path.display());
    if force {
        return fs::write(path, pretty).map_err(failed);
    }
    // One step, so a file that appears in the meantime is not overwritten.
    let mut file = match fs::OpenOptions::new().write(true).create_new(true).open(path) {
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
            return Err(format!(
                "spec output path '{}' already exists (pass --force to overwrite)",
                path.display()
            ));
        }
        opened => opened.map_err(failed)?,
    };
    std::io::Write::write_all(&mut file, pretty.as_bytes()).map_err(failed)
}

fn format_receipt(
    receipt: &fdai_xlsx_export::WrittenWorkbookReceipt,
    json_output: bool,
) -> Result<String, String> {
    if json_output {
        serde_json::to_string_pretty(receipt)
            .map_err(|err| format!("failed to serialize receipt JSON: {err}"))
    } else {
        Ok(format!(
            "XLSX_EXPORT_OK path={} bytes={} sheets={} rows={} charts={} locale={} state={} sha256={}",
            receipt.path,
            receipt.bytes_written,
            receipt.sheet_names.join(","),
            receipt.total_detail_rows,
            receipt.chart_count,
            receipt.locale,
            receipt.measurement_state,
            receipt.sha256,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!("fdai-xlsx-cli-{tag}-{}-{nanos}", std::process::id()))
    }

    #[test]
    fn report_sample_and_render_roundtrip_with_fail_closed_overwrite() {
        let dir = unique_temp_dir("roundtrip");
        let xlsx_path = dir.join("sample-ko.xlsx");
        let spec_path = dir.join("sample-ko.json");
        let rerender_path = dir.join("rerender-en.xlsx");

        let args = vec![
            String::from("sample"),
            String::from("--out"),
            xlsx_path.display().to_string(),
            String::from("--lang"),
            String::from("ko"),
            String::from("--emit-spec"),
            spec_path.display().to_string(),
            String::from("--output"),
            String::from("json"),
        ];
        let trial_cfg = crate::entitlement::EntitlementResolveConfig {
            search_root: Some(dir.clone()),
            trial_state_path: Some(dir.join("trial-state.json")),
            now_unix_s_override: Some(1_760_000_000),
            ..Default::default()
        };
        let out = run_report_cli_with_entitlement(&args, &trial_cfg);
        assert!(out.is_ok(), "sample command failed: {out:?}");
        assert!(xlsx_path.is_file());
        assert!(spec_path.is_file());

        // Second write without --force must fail closed.
        let dup = run_report_cli_with_entitlement(&args, &trial_cfg);
        assert!(dup.is_err());

        // Render from emitted WorkbookSpec JSON into a fresh English workbook.
        let render_args = vec![
            String::from("render"),
            String::from("--spec"),
            spec_path.display().to_string(),
            String::from("--out"),
            rerender_path.display().to_string(),
            String::from("--lang"),
            String::from("en"),
        ];
        let rendered = run_report_cli_with_entitlement(&render_args, &trial_cfg);
        assert!(rendered.is_ok(), "render command failed: {rendered:?}");
        assert!(rerender_path.is_file());

        // Expired 30-day trial MUST block `report sample`.
        let expired_cfg = crate::entitlement::EntitlementResolveConfig {
            now_unix_s_override: Some(1_760_000_000 + crate::entitlement::TRIAL_DURATION_SECS + 5),
            ..trial_cfg
        };
        let blocked = run_report_cli_with_entitlement(&args, &expired_cfg);
        assert!(blocked.is_err());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn analyze_cli_generates_executive_xlsx_from_csv_and_json() {
        let dir = unique_temp_dir("analyze");
        assert!(fs::create_dir_all(&dir).is_ok());

        let csv_path = dir.join("subs.csv");
        let csv_body = "\
subscription,region,status,monthly_cost_usd,availability_pct
sub-kr-01,koreacentral,정상,14500.0,99.95
sub-kr-02,koreacentral,주의,8200.5,98.40
sub-jp-01,japaneast,치명,19800.0,93.10
sub-us-01,eastus,정상,Not Measured,99.90
";
        assert!(fs::write(&csv_path, csv_body).is_ok());

        let xlsx_path = dir.join("subs-analysis.xlsx");
        let spec_path = dir.join("subs-analysis.spec.json");
        let args = vec![
            csv_path.display().to_string(),
            String::from("--out"),
            xlsx_path.display().to_string(),
            String::from("--lang"),
            String::from("ko"),
            String::from("--emit-spec"),
            spec_path.display().to_string(),
            String::from("--output"),
            String::from("json"),
        ];
        let trial_cfg = crate::entitlement::EntitlementResolveConfig {
            search_root: Some(dir.clone()),
            trial_state_path: Some(dir.join("trial-state.json")),
            now_unix_s_override: Some(1_760_000_000),
            ..Default::default()
        };
        let out = run_analyze_cli_with_entitlement(&args, &trial_cfg);
        assert!(out.is_ok(), "analyze command failed: {out:?}");
        assert!(xlsx_path.is_file());
        assert!(spec_path.is_file());

        // Verify `fdaictl report analyze ...` alias also works with --force.
        let alias_args = vec![
            String::from("analyze"),
            csv_path.display().to_string(),
            String::from("--out"),
            xlsx_path.display().to_string(),
            String::from("--lang"),
            String::from("en"),
            String::from("--force"),
        ];
        let alias_out = run_report_cli_with_entitlement(&alias_args, &trial_cfg);
        assert!(alias_out.is_ok(), "report analyze alias failed: {alias_out:?}");

        // Expired 30-day trial MUST block `analyze`.
        let expired_cfg = crate::entitlement::EntitlementResolveConfig {
            now_unix_s_override: Some(1_760_000_000 + crate::entitlement::TRIAL_DURATION_SECS + 5),
            ..trial_cfg
        };
        assert!(run_analyze_cli_with_entitlement(&args, &expired_cfg).is_err());

        let _ = fs::remove_dir_all(&dir);
    }
}
