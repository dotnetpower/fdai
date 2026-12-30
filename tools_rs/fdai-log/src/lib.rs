// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust bounded-memory streaming security log analyzer CLI (`fdai-log`).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

pub mod engine;
pub mod index_cache;
pub mod interactive;
pub mod reader;
pub mod report;
pub mod time_util;

use std::fs;
use std::path::PathBuf;

use engine::{load_watchlists_from_files, run_analyze, run_inspect, AnalyzeOptions, InspectOptions};
use fdai_contracts::xlsx_workbook::WorkbookLocale;
use interactive::run_interactive_session;
use reader::CustomColumnMap;
use report::{
    parse_report_locale, render_csv_timeline, render_html_report, render_markdown_report,
    write_xlsx_report, write_zero_pii_summary_json,
};
use time_util::resolve_date_time_window;

pub const CLI_USAGE: &str = r#"FDAI Streaming Security Log Analyzer (fdai-log)

Zero-upload, bounded-memory Pure-Rust analyzer for multi-hundred-GB Entra ID Sign-in,
Microsoft 365 / Purview Unified Audit, Azure ARM Activity, and custom logs.

USAGE:
  fdai-log inspect <paths...> [--hourly] [--json] [--no-cache] [--quiet]
  fdai-log interactive <paths...> [--no-cache]
  fdai-log analyze <paths...> [OPTIONS]

ANALYZE OPTIONS:
  --date <YYYY-MM-DD | START..END | all>  Filter by UTC date or inclusive date range
  --time-range <HH:MM-HH:MM>              Optional UTC time range within selected date(s)
  --from <ISO-8601>                       Explicit UTC start timestamp
  --to <ISO-8601>                         Explicit UTC end timestamp
  --buffer-hours <N>                      Pre-warm boundary context window in hours (default: 12)
  --report-html <path>                    Write self-contained interactive HTML report
  --report-md <path>                      Write Markdown forensic report
  --report-csv <path>                     Write RFC-4180 forensic timeline CSV
  --report-xlsx <path>                    Write Executive Excel (.xlsx) workbook with live KPIs & charts
  --lang <ko|en>                          Report locale for --report-xlsx (default: ko)
  --summary-json <path>                   Write Zero-PII JSON (fdai.log_cli_summary.v1) for Console /chat
  --ioc-file <path>                       Prior incident IOC file (IPs, accounts, app IDs; newline/CSV)
  --blocked-ip-file <path>                Named Location blocked-IP list to detect policy bypasses
  --corp-nat-ip <ip[,ip2]>                Corporate NAT egress IP(s) for off-NAT admin & IOC FP control
  --local-ioc-detail                      Reveal raw UPN/IP in OFFLINE HTML/MD/CSV/XLSX reports (never in summary JSON)
  --max-actors <N>                        Bounded actor table ceiling (default: 65536)
  --max-ips <N>                           Bounded IP table ceiling (default: 65536)
  --ts-col <name>                         Custom log timestamp column name
  --actor-col <name>                      Custom log actor column name
  --ip-col <name>                         Custom log IP column name
  --severity-col <name>                   Custom log severity column name
  --no-cache                              Bypass .fdai-idx.json sidecar cache
  --quiet                                 Suppress stderr progress lines

SUPPORTED INPUTS:
  Single files, multiple paths, recursive directories, stdin (-),
  .csv, .tsv, .jsonl, .json, .gz, .tar, .tar.gz / .tgz, .zip
"#;

pub fn run_cli(args: &[String]) -> Result<(), String> {
    if args.is_empty() || args.iter().any(|a| a == "-h" || a == "--help") {
        print!("{CLI_USAGE}");
        return Ok(());
    }
    if args.iter().any(|a| a == "-V" || a == "--version") {
        println!("fdai-log {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }

    let sub = args[0].as_str();
    match sub {
        "inspect" => run_inspect_cmd(&args[1..]),
        "analyze" => run_analyze_cmd(&args[1..]),
        "interactive" => run_interactive_cmd(&args[1..]),
        other if !other.starts_with('-') => run_interactive_cmd(args),
        other => Err(format!("unknown subcommand `{other}` (use --help)")),
    }
}

fn run_inspect_cmd(args: &[String]) -> Result<(), String> {
    let mut inputs: Vec<PathBuf> = Vec::new();
    let mut hourly = false;
    let mut as_json = false;
    let mut no_cache = false;
    let mut quiet = false;

    for a in args {
        match a.as_str() {
            "--hourly" => hourly = true,
            "--json" => as_json = true,
            "--no-cache" => no_cache = true,
            "--quiet" => quiet = true,
            s if s.starts_with('-') && s != "-" => {
                return Err(format!("unknown inspect flag: {s}"));
            }
            s => inputs.push(PathBuf::from(s)),
        }
    }
    if inputs.is_empty() {
        return Err(String::from("inspect requires at least one file or directory path"));
    }
    let idx = run_inspect(&InspectOptions {
        inputs,
        hourly,
        no_cache,
        quiet,
    })?;
    if as_json {
        let j = serde_json::to_string_pretty(&idx)
            .map_err(|e| format!("failed to format inspect JSON: {e}"))?;
        println!("{j}");
    } else {
        print!("{}", idx.render_terminal_table(hourly));
    }
    Ok(())
}

fn run_interactive_cmd(args: &[String]) -> Result<(), String> {
    let mut inputs: Vec<PathBuf> = Vec::new();
    let mut no_cache = false;
    for a in args {
        match a.as_str() {
            "--no-cache" => no_cache = true,
            s if s.starts_with('-') && s != "-" => {
                return Err(format!("unknown interactive flag: {s}"));
            }
            s => inputs.push(PathBuf::from(s)),
        }
    }
    if inputs.is_empty() {
        return Err(String::from("interactive requires at least one file or directory path"));
    }
    run_interactive_session(inputs, no_cache)
}

fn run_analyze_cmd(args: &[String]) -> Result<(), String> {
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

    let mut i = 0_usize;
    while i < args.len() {
        let cur = args[i].as_str();
        let next_val = |idx: &mut usize, flag: &str| -> Result<String, String> {
            *idx += 1;
            args.get(*idx)
                .cloned()
                .ok_or_else(|| format!("missing value for {flag}"))
        };
        match cur {
            "--date" => date_spec = Some(next_val(&mut i, "--date")?),
            "--time-range" => time_range = Some(next_val(&mut i, "--time-range")?),
            "--from" => from_iso = Some(next_val(&mut i, "--from")?),
            "--to" => to_iso = Some(next_val(&mut i, "--to")?),
            "--buffer-hours" => {
                let v = next_val(&mut i, "--buffer-hours")?;
                buffer_hours = v.parse::<u32>().map_err(|_| format!("invalid --buffer-hours: {v}"))?;
            }
            "--max-actors" => {
                let v = next_val(&mut i, "--max-actors")?;
                max_actors = v.parse::<usize>().map_err(|_| format!("invalid --max-actors: {v}"))?;
            }
            "--max-ips" => {
                let v = next_val(&mut i, "--max-ips")?;
                max_ips = v.parse::<usize>().map_err(|_| format!("invalid --max-ips: {v}"))?;
            }
            "--report-html" => report_html = Some(PathBuf::from(next_val(&mut i, "--report-html")?)),
            "--report-md" => report_md = Some(PathBuf::from(next_val(&mut i, "--report-md")?)),
            "--report-csv" => report_csv = Some(PathBuf::from(next_val(&mut i, "--report-csv")?)),
            "--report-xlsx" => report_xlsx = Some(PathBuf::from(next_val(&mut i, "--report-xlsx")?)),
            "--lang" => report_locale = parse_report_locale(&next_val(&mut i, "--lang")?)?,
            "--summary-json" => summary_json = Some(PathBuf::from(next_val(&mut i, "--summary-json")?)),
            "--ioc-file" => ioc_file = Some(PathBuf::from(next_val(&mut i, "--ioc-file")?)),
            "--blocked-ip-file" => {
                blocked_ip_file = Some(PathBuf::from(next_val(&mut i, "--blocked-ip-file")?))
            }
            "--corp-nat-ip" => corp_nat_ips.push(next_val(&mut i, "--corp-nat-ip")?),
            "--ts-col" => custom_cols.ts_col = Some(next_val(&mut i, "--ts-col")?),
            "--actor-col" => custom_cols.actor_col = Some(next_val(&mut i, "--actor-col")?),
            "--ip-col" => custom_cols.ip_col = Some(next_val(&mut i, "--ip-col")?),
            "--severity-col" => custom_cols.severity_col = Some(next_val(&mut i, "--severity-col")?),
            "--local-ioc-detail" => local_ioc_detail = true,
            "--no-cache" => no_cache = true,
            "--quiet" => quiet = true,
            s if s.starts_with('-') && s != "-" => {
                return Err(format!("unknown analyze flag: {s}"));
            }
            s => inputs.push(PathBuf::from(s)),
        }
        i += 1;
    }

    if inputs.is_empty() {
        return Err(String::from("analyze requires at least one file or directory path"));
    }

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

    let mut written_paths: Vec<String> = Vec::new();
    if let Some(ref p) = report_md {
        let md = render_markdown_report(&bundle);
        fs::write(p, &md).map_err(|e| format!("failed to write `{}`: {e}", p.display()))?;
        written_paths.push(p.display().to_string());
    }
    if let Some(ref p) = report_html {
        let html = render_html_report(&bundle);
        fs::write(p, html).map_err(|e| format!("failed to write `{}`: {e}", p.display()))?;
        written_paths.push(p.display().to_string());
    }
    if let Some(ref p) = report_csv {
        let csv = render_csv_timeline(&bundle);
        fs::write(p, csv).map_err(|e| format!("failed to write `{}`: {e}", p.display()))?;
        written_paths.push(p.display().to_string());
    }
    if let Some(ref p) = report_xlsx {
        let _ = write_xlsx_report(p, &bundle, report_locale)?;
        written_paths.push(p.display().to_string());
    }
    if let Some(ref p) = summary_json {
        write_zero_pii_summary_json(p, &bundle.summary)?;
        written_paths.push(p.display().to_string());
    }
    if written_paths.is_empty() {
        let md = render_markdown_report(&bundle);
        print!("{md}");
    } else if !quiet {
        let s = &bundle.summary;
        println!(
            "[fdai-log] complete: rows={} in_window={} elapsed_ms={} planes=[{}] signals={} categories={}",
            s.total_rows_seen,
            s.in_window_rows,
            s.elapsed_ms,
            s.planes_detected.join(","),
            s.signals_emitted,
            s.category_counts.len()
        );
        for out in &written_paths {
            println!("[fdai-log] wrote: {out}");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::GzEncoder;
    use flate2::Compression;
    use std::io::Write;

    fn temp_test_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "fdai_log_test_{}_{}",
            tag,
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn gzip_multi_plane_inspect_and_analyze_produces_zero_pii_summary_and_html() {
        let dir = temp_test_dir("multi_plane_gz");
        let entra_gz = dir.join("entra-signins.jsonl.gz");
        let m365_csv = dir.join("m365-ual.csv");
        let arm_jsonl = dir.join("arm-activity.jsonl");

        // 1. Gzipped Entra Sign-in log spanning 2 days with pre-warm Impossible Travel + High-Risk Compromise
        {
            let f = fs::File::create(&entra_gz).ok();
            assert!(f.is_some());
            if let Some(file) = f {
                let mut enc = GzEncoder::new(file, Compression::default());
                let lines = concat!(
                    "{\"createdDateTime\":\"2026-12-02T22:00:00Z\",\"userPrincipalName\":\"alice@contoso.invalid\",\"ipAddress\":\"203.0.113.10\",\"status\":{\"errorCode\":0},\"location\":{\"countryOrRegion\":\"KR\",\"geoCoordinates\":{\"latitude\":37.5665,\"longitude\":126.9780}}}\n",
                    "{\"createdDateTime\":\"2026-12-03T01:00:00Z\",\"userPrincipalName\":\"alice@contoso.invalid\",\"ipAddress\":\"198.51.100.77\",\"status\":{\"errorCode\":0},\"riskState\":\"atRisk\",\"riskLevelDuringSignIn\":\"high\",\"riskEventTypes_v2\":[\"maliciousIPAddress\"],\"location\":{\"countryOrRegion\":\"US\",\"geoCoordinates\":{\"latitude\":40.7128,\"longitude\":-74.0060}}}\n",
                    "{\"createdDateTime\":\"2026-12-03T02:00:00Z\",\"userPrincipalName\":\"benign@contoso.invalid\",\"ipAddress\":\"10.0.0.1\",\"status\":{\"errorCode\":50155}}\n"
                );
                let _ = enc.write_all(lines.as_bytes());
                let _ = enc.finish();
            }
        }
        // 2. M365 Unified Audit Log CSV
        let ual = concat!(
            "CreationDate,UserIds,Operations,Workload,ClientIP,AuditData\n",
            "2026-12-03T01:15:00Z,alice@contoso.invalid,\"Update application - Certificates and secrets management\",AzureActiveDirectory,198.51.100.77,\"{\"\"Workload\"\":\"\"AzureActiveDirectory\"\",\"\"Operation\"\":\"\"Update application - Certificates and secrets management\"\",\"\"UserId\"\":\"\"alice@contoso.invalid\"\",\"\"ClientIP\"\":\"\"198.51.100.77\"\"}\"\n"
        );
        assert!(fs::write(&m365_csv, ual).is_ok());

        // 3. ARM Activity JSONL
        let arm = "{\"eventTimestamp\":\"2026-12-03T01:30:00Z\",\"subscriptionId\":\"sub-001\",\"caller\":\"alice@contoso.invalid\",\"callerIpAddress\":\"198.51.100.77\",\"operationName\":\"Microsoft.CognitiveServices/accounts/listKeys/action\",\"resourceId\":\"/subscriptions/sub-001/resourceGroups/rg/providers/Microsoft.CognitiveServices/accounts/aoai1\",\"status\":\"Succeeded\"}\n";
        assert!(fs::write(&arm_jsonl, arm).is_ok());

        // Inspect builds daily histogram & .fdai-idx.json
        let idx = run_inspect(&InspectOptions {
            inputs: vec![dir.clone()],
            hourly: true,
            no_cache: false,
            quiet: true,
        });
        assert!(idx.is_ok());
        if let Ok(index) = idx {
            assert_eq!(index.total_rows, 5);
            assert!(index.daily_buckets.contains_key("2026-12-02"));
            assert!(index.daily_buckets.contains_key("2026-12-03"));
            assert!(dir.join(".fdai-idx.json").is_file());
        }

        // Analyze ONLY 2026-12-03 with 12h boundary buffer -> catches cross-midnight Impossible Travel + AP-16 Kill-Chain!
        let html_out = dir.join("report.html");
        let md_out = dir.join("report.md");
        let csv_out = dir.join("report.csv");
        let summary_out = dir.join("summary.json");
        let cli_res = run_cli(&[
            String::from("analyze"),
            dir.to_string_lossy().to_string(),
            String::from("--date"),
            String::from("2026-12-03"),
            String::from("--time-range"),
            String::from("00:00-06:00"),
            String::from("--buffer-hours"),
            String::from("12"),
            String::from("--report-html"),
            html_out.to_string_lossy().to_string(),
            String::from("--report-md"),
            md_out.to_string_lossy().to_string(),
            String::from("--report-csv"),
            csv_out.to_string_lossy().to_string(),
            String::from("--summary-json"),
            summary_out.to_string_lossy().to_string(),
            String::from("--quiet"),
        ]);
        assert!(cli_res.is_ok(), "cli_res={cli_res:?}");

        let sum_raw = fs::read_to_string(&summary_out).unwrap_or_default();
        assert!(sum_raw.contains("fdai.log_cli_summary.v1"));
        assert!(sum_raw.contains("\"ap16_killchain_detected\": true"));
        assert!(sum_raw.contains("\"impossible_travel_users\": 1"));
        // Strict Zero-PII invariant: raw UPN and raw attacker IP MUST NOT appear anywhere in summary JSON!
        assert!(!sum_raw.contains("alice@contoso.invalid"));
        assert!(!sum_raw.contains("198.51.100.77"));
        assert!(!sum_raw.contains("203.0.113.10"));

        let html_raw = fs::read_to_string(&html_out).unwrap_or_default();
        assert!(html_raw.contains("FDAI Streaming Security Log Analysis Report"));
        assert!(html_raw.contains("DETECTED"));
        // Without --local-ioc-detail, offline report also defaults to pseudonymized safe output!
        assert!(!html_raw.contains("alice@contoso.invalid"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn tar_gz_local_ioc_detail_isolation_and_custom_column_mapping() {
        let dir = temp_test_dir("targz_custom_ioc");
        let tar_gz_path = dir.join("bundle.tar.gz");
        let custom_csv = dir.join("firewall.csv");

        // Build a minimal valid USTAR tar.gz archive in pure Rust containing an Entra JSONL file
        let payload = "{\"createdDateTime\":\"2026-12-04T09:15:00Z\",\"userPrincipalName\":\"ceo@contoso.invalid\",\"ipAddress\":\"198.51.100.99\",\"status\":{\"errorCode\":0},\"riskState\":\"atRisk\",\"riskLevelDuringSignIn\":\"high\",\"riskEventTypes_v2\":[\"maliciousIPAddress\"]}\n";
        {
            let f = fs::File::create(&tar_gz_path).ok();
            assert!(f.is_some());
            if let Some(file) = f {
                let mut enc = GzEncoder::new(file, Compression::default());
                let mut hdr = [0u8; 512];
                let name = b"entra-day4.jsonl";
                hdr[..name.len()].copy_from_slice(name);
                hdr[100..108].copy_from_slice(b"0000644\0");
                let size_oct = format!("{:011o}\0", payload.len());
                hdr[124..136].copy_from_slice(size_oct.as_bytes());
                hdr[148..156].copy_from_slice(b"        ");
                hdr[156] = b'0';
                hdr[257..263].copy_from_slice(b"ustar\0");
                let csum: u32 = hdr.iter().map(|&b| u32::from(b)).sum();
                let csum_oct = format!("{:06o}\0 ", csum);
                hdr[148..156].copy_from_slice(csum_oct.as_bytes());
                let _ = enc.write_all(&hdr);
                let _ = enc.write_all(payload.as_bytes());
                let pad = (512 - (payload.len() % 512)) % 512;
                if pad > 0 {
                    let zeros = vec![0u8; pad];
                    let _ = enc.write_all(&zeros);
                }
                let eof = [0u8; 1024];
                let _ = enc.write_all(&eof);
                let _ = enc.finish();
            }
        }

        // Custom third-party CSV with non-standard headers + error/threat line
        let fw = concat!(
            "evt_time,src_user,src_ip,sev,msg\n",
            "2026-12-04T09:20:00Z,ops_bot,203.0.113.88,ERROR,\"blocked sql injection attempt ' OR '1'='1 union select password\"\n"
        );
        assert!(fs::write(&custom_csv, fw).is_ok());

        let md_out = dir.join("local-forensic.md");
        let sum_out = dir.join("zero-pii.json");
        let res = run_cli(&[
            String::from("analyze"),
            tar_gz_path.to_string_lossy().to_string(),
            custom_csv.to_string_lossy().to_string(),
            String::from("--date"),
            String::from("2026-12-04"),
            String::from("--ts-col"),
            String::from("evt_time"),
            String::from("--actor-col"),
            String::from("src_user"),
            String::from("--ip-col"),
            String::from("src_ip"),
            String::from("--local-ioc-detail"),
            String::from("--report-md"),
            md_out.to_string_lossy().to_string(),
            String::from("--summary-json"),
            sum_out.to_string_lossy().to_string(),
            String::from("--quiet"),
        ]);
        assert!(res.is_ok(), "tar.gz + custom analyze failed: {res:?}");

        // Offline MD with --local-ioc-detail MUST reveal exact UPN/IP for local IR analyst
        let md = fs::read_to_string(&md_out).unwrap_or_default();
        assert!(md.contains("ceo@contoso.invalid"), "local forensic MD missing raw UPN");
        assert!(md.contains("198.51.100.99"), "local forensic MD missing raw IP");

        // Zero-PII summary JSON MUST STILL NEVER contain raw UPN or raw IP even when --local-ioc-detail is passed!
        let sum = fs::read_to_string(&sum_out).unwrap_or_default();
        assert!(sum.contains("fdai.log_cli_summary.v1"));
        assert!(!sum.contains("ceo@contoso.invalid"), "Zero-PII summary leaked UPN");
        assert!(!sum.contains("198.51.100.99"), "Zero-PII summary leaked IP");
        assert!(!sum.contains("203.0.113.88"), "Zero-PII summary leaked custom IP");
        assert!(sum.contains("\"error_rows\": 1"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn hardening_regression_tar_dotslash_streaming_json_arm_csv_utf8_and_zero_pii_guard() -> Result<(), String> {
        let dir = temp_test_dir("hardening_g1_g11");

        // G1: GNU base-256 >8GiB TAR size parser & path sanitizer (`./` allowed, `..` rejected)
        let mut big_hdr = [0u8; 12];
        big_hdr[0] = 0x80;
        let big_val: u64 = 12 * 1024 * 1024 * 1024; // 12 GiB
        big_hdr[4..12].copy_from_slice(&big_val.to_be_bytes());
        assert_eq!(crate::reader::parse_tar_size(&big_hdr), big_val);
        assert_eq!(
            crate::reader::sanitize_archive_member_path("./logs/entra.jsonl").as_deref(),
            Some("logs/entra.jsonl")
        );
        assert!(crate::reader::sanitize_archive_member_path("../etc/passwd").is_none());
        assert!(crate::reader::sanitize_archive_member_path("/etc/shadow").is_none());

        // G11: Purview US locale timestamp parsing (`M/D/YYYY H:MM:SS AM/PM`)
        let us_ms = crate::time_util::parse_flexible_timestamp_ms("4/1/2026 2:30:00 PM");
        assert!(us_ms.is_some());
        assert_eq!(
            crate::time_util::unix_ms_to_iso_utc(us_ms.unwrap_or(0)),
            "2026-04-01T14:30:00Z"
        );

        // G1 (`./` TAR member) + G3 (invalid UTF-8 bytes)
        let mut tar_payload = Vec::new();
        tar_payload.extend_from_slice(
            br#"{"createdDateTime":"2026-04-01T12:00:00Z","userPrincipalName":"alice@contoso.invalid","ipAddress":"198.51.100.77","status":{"errorCode":0},"riskState":"atRisk","riskEventTypes_v2":["maliciousIPAddress"],"userAgent":"BadBytes-"#,
        );
        tar_payload.extend_from_slice(&[0xff, 0xfe]);
        tar_payload.extend_from_slice(b"\"}\n");
        let mut tar_bytes = Vec::new();
        let mut hdr = [0u8; 512];
        let member_name = b"./nested/entra.jsonl";
        hdr[..member_name.len()].copy_from_slice(member_name);
        hdr[100..108].copy_from_slice(b"0000644\0");
        let sz_oct = format!("{:011o}\0", tar_payload.len());
        hdr[124..136].copy_from_slice(sz_oct.as_bytes());
        hdr[156] = b'0';
        tar_bytes.extend_from_slice(&hdr);
        tar_bytes.extend_from_slice(&tar_payload);
        let pad = (512 - (tar_payload.len() % 512)) % 512;
        tar_bytes.extend(std::iter::repeat_n(0u8, pad));
        tar_bytes.extend(std::iter::repeat_n(0u8, 1024));
        let tar_gz_path = dir.join("dotslash.tar.gz");
        {
            let f = fs::File::create(&tar_gz_path).map_err(|e| e.to_string())?;
            let mut enc = GzEncoder::new(f, Compression::default());
            enc.write_all(&tar_bytes).map_err(|e| e.to_string())?;
            enc.finish().map_err(|e| e.to_string())?;
        }

        // G4: Pretty-printed multi-line Azure diagnostic `{"records":[...]}` + JSON array `[...]`
        let env_json = dir.join("envelope.json");
        fs::write(
            &env_json,
            r#"{
  "records": [
    {
      "time": "2026-04-01T12:05:00Z",
      "operationName": "Microsoft.CognitiveServices/accounts/listKeys/action",
      "resourceId": "/subscriptions/sub-111/resourceGroups/rg/providers/Microsoft.CognitiveServices/accounts/ai1",
      "caller": "alice@contoso.invalid",
      "callerIpAddress": "198.51.100.77",
      "resultType": "Success"
    }
  ]
}
"#,
        )
        .map_err(|e| e.to_string())?;

        // G5: ARM Activity CSV + custom severity_col CSV
        let arm_csv = dir.join("arm.csv");
        fs::write(
            &arm_csv,
            "EventTimestamp,OperationName,ResourceId,Caller,CallerIpAddress,Status\n\
             2026-04-01T12:06:00Z,Microsoft.CognitiveServices/accounts/write,/subscriptions/sub-111/resourceGroups/rg/providers/Microsoft.CognitiveServices/accounts/ai2,alice@contoso.invalid,198.51.100.77,Succeeded\n",
        )
        .map_err(|e| e.to_string())?;

        let custom_csv = dir.join("sev.csv");
        fs::write(
            &custom_csv,
            "ts,usr,src,lvl,msg\n\
             4/1/2026 2:30:00 PM,svc-app,203.0.113.5,HIGH,normal text only\n",
        )
        .map_err(|e| e.to_string())?;

        let sum_out = dir.join("summary.json");
        let md_out = dir.join("report.md");
        let res = run_cli(&[
            String::from("analyze"),
            tar_gz_path.to_string_lossy().to_string(),
            env_json.to_string_lossy().to_string(),
            arm_csv.to_string_lossy().to_string(),
            custom_csv.to_string_lossy().to_string(),
            String::from("--ts-col"),
            String::from("ts"),
            String::from("--actor-col"),
            String::from("usr"),
            String::from("--ip-col"),
            String::from("src"),
            String::from("--severity-col"),
            String::from("lvl"),
            String::from("--report-md"),
            md_out.to_string_lossy().to_string(),
            String::from("--summary-json"),
            sum_out.to_string_lossy().to_string(),
            String::from("--no-cache"),
            String::from("--quiet"),
        ]);
        assert!(res.is_ok(), "analyze failed: {res:?}");

        let sum_text = fs::read_to_string(&sum_out).unwrap_or_default();
        assert!(sum_text.contains("\"ai_accounts_created\": 1"));
        assert!(sum_text.contains("\"ai_listkeys_calls\": 1"));
        assert!(sum_text.contains("\"high_risk_compromises\": 1"));
        assert!(sum_text.contains("\"error_rows\": 1"));
        assert!(!sum_text.contains("alice@contoso.invalid"));
        assert!(!sum_text.contains("198.51.100.77"));

        // G8: Zero-PII report strips local directory path prefix when --local-ioc-detail is false
        let md_text = fs::read_to_string(&md_out).unwrap_or_default();
        assert!(!md_text.contains(&dir.to_string_lossy().to_string()));

        // G8: Outbound write_zero_pii_summary_json blocks raw email/IP leaks
        let mut bad_sum = crate::report::ZeroPiiCliLogSummary::default();
        bad_sum.remediation_checklist.push(String::from("Block attacker 198.51.100.77"));
        let bad_path = dir.join("bad.json");
        assert!(crate::report::write_zero_pii_summary_json(&bad_path, &bad_sum).is_err());

        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }

    fn extract_zip_xml_corpus(zip_bytes: &[u8]) -> Result<(Vec<String>, String), String> {
        use flate2::read::DeflateDecoder;
        use std::io::Read;

        if !zip_bytes.starts_with(b"PK\x03\x04") {
            return Err(String::from("missing ZIP local file header signature"));
        }
        let mut names = Vec::new();
        let mut xml_corpus = String::new();
        let mut pos = 0usize;
        while pos + 30 <= zip_bytes.len() && &zip_bytes[pos..pos + 4] == b"PK\x03\x04" {
            let flags = u16::from_le_bytes([zip_bytes[pos + 6], zip_bytes[pos + 7]]);
            let method = u16::from_le_bytes([zip_bytes[pos + 8], zip_bytes[pos + 9]]);
            let comp_size = u32::from_le_bytes([
                zip_bytes[pos + 18],
                zip_bytes[pos + 19],
                zip_bytes[pos + 20],
                zip_bytes[pos + 21],
            ]) as usize;
            let name_len = u16::from_le_bytes([zip_bytes[pos + 26], zip_bytes[pos + 27]]) as usize;
            let extra_len = u16::from_le_bytes([zip_bytes[pos + 28], zip_bytes[pos + 29]]) as usize;
            let name_start = pos + 30;
            let data_start = name_start + name_len + extra_len;
            if data_start > zip_bytes.len() {
                break;
            }
            let name = String::from_utf8_lossy(&zip_bytes[name_start..name_start + name_len]).to_string();
            let actual_comp = if (flags & 0x0008) != 0 && comp_size == 0 {
                // Find next PK\x07\x08 or PK\x03\x04 / PK\x01\x02 marker
                let rest = &zip_bytes[data_start..];
                let mut found = rest.len();
                for idx in 0..rest.len().saturating_sub(4) {
                    if &rest[idx..idx + 4] == b"PK\x07\x08"
                        || &rest[idx..idx + 4] == b"PK\x03\x04"
                        || &rest[idx..idx + 4] == b"PK\x01\x02"
                    {
                        found = idx;
                        break;
                    }
                }
                found
            } else {
                comp_size
            };
            let data_end = data_start.saturating_add(actual_comp).min(zip_bytes.len());
            let raw_slice = &zip_bytes[data_start..data_end];
            if name.ends_with(".xml") {
                let decoded = if method == 0 {
                    String::from_utf8_lossy(raw_slice).to_string()
                } else if method == 8 {
                    let mut dec = DeflateDecoder::new(raw_slice);
                    let mut s = String::new();
                    let _ = dec.read_to_string(&mut s);
                    s
                } else {
                    String::new()
                };
                xml_corpus.push_str(&decoded);
                xml_corpus.push('\n');
            }
            names.push(name);
            let mut next = data_end;
            if (flags & 0x0008) != 0 && next + 16 <= zip_bytes.len() && &zip_bytes[next..next + 4] == b"PK\x07\x08" {
                next += 16;
            }
            pos = next;
        }
        Ok((names, xml_corpus))
    }

    #[test]
    fn report_xlsx_enforces_zero_pii_by_default_and_marks_local_ioc_offline_detail() -> Result<(), String> {
        let dir = temp_test_dir("report_xlsx_modes");
        let entra = dir.join("entra.jsonl");
        let arm = dir.join("arm.jsonl");

        fs::write(
            &entra,
            concat!(
                "{\"createdDateTime\":\"2026-04-01T12:00:00Z\",\"userPrincipalName\":\"ceo@contoso.invalid\",\"ipAddress\":\"198.51.100.77\",\"status\":{\"errorCode\":0},\"riskState\":\"atRisk\",\"riskEventTypes_v2\":[\"maliciousIPAddress\"],\"location\":{\"countryOrRegion\":\"KR\",\"geoCoordinates\":{\"latitude\":37.56,\"longitude\":126.97}}}\n",
                "{\"createdDateTime\":\"2026-04-01T12:15:00Z\",\"userPrincipalName\":\"ceo@contoso.invalid\",\"ipAddress\":\"203.0.113.55\",\"status\":{\"errorCode\":0},\"location\":{\"countryOrRegion\":\"US\",\"geoCoordinates\":{\"latitude\":40.71,\"longitude\":-74.00}}}\n"
            ),
        )
        .map_err(|e| e.to_string())?;
        fs::write(
            &arm,
            "{\"time\":\"2026-04-01T12:20:00Z\",\"operationName\":\"Microsoft.CognitiveServices/accounts/write\",\"resourceId\":\"/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.CognitiveServices/accounts/ai1\",\"caller\":\"ceo@contoso.invalid\",\"callerIpAddress\":\"198.51.100.77\",\"resultType\":\"Success\"}\n",
        )
        .map_err(|e| e.to_string())?;

        // 1. Default Zero-PII Executive Excel (ko & en)
        for lang in ["ko", "en"] {
            let xlsx_zero_pii = dir.join(format!("executive-{lang}.xlsx"));
            run_cli(&[
                String::from("analyze"),
                entra.to_string_lossy().to_string(),
                arm.to_string_lossy().to_string(),
                String::from("--date"),
                String::from("2026-04-01"),
                String::from("--lang"),
                String::from(lang),
                String::from("--report-xlsx"),
                xlsx_zero_pii.to_string_lossy().to_string(),
                String::from("--no-cache"),
                String::from("--quiet"),
            ])?;
            let bytes = fs::read(&xlsx_zero_pii).map_err(|e| e.to_string())?;
            assert!(bytes.len() > 4_096, "expected non-trivial xlsx workbook for {lang}");
            let (names, xml) = extract_zip_xml_corpus(&bytes)?;
            assert!(names.iter().any(|n| n == "xl/worksheets/sheet1.xml"));
            assert!(names.iter().any(|n| n.starts_with("xl/charts/chart")));
            assert!(
                !xml.contains("ceo@contoso.invalid"),
                "Zero-PII xlsx ({lang}) must never leak raw email/UPN"
            );
            assert!(
                !xml.contains("198.51.100.77") && !xml.contains("203.0.113.55"),
                "Zero-PII xlsx ({lang}) must never leak raw IP addresses"
            );
            assert!(
                !xml.contains(&dir.to_string_lossy().to_string()),
                "Zero-PII xlsx ({lang}) must strip local directory prefixes"
            );
        }

        // 2. Offline --local-ioc-detail Executive Excel
        let xlsx_local = dir.join("executive-local-ioc.xlsx");
        run_cli(&[
            String::from("analyze"),
            entra.to_string_lossy().to_string(),
            arm.to_string_lossy().to_string(),
            String::from("--date"),
            String::from("2026-04-01"),
            String::from("--local-ioc-detail"),
            String::from("--lang"),
            String::from("en"),
            String::from("--report-xlsx"),
            xlsx_local.to_string_lossy().to_string(),
            String::from("--no-cache"),
            String::from("--quiet"),
        ])?;
        let local_bytes = fs::read(&xlsx_local).map_err(|e| e.to_string())?;
        let (local_names, local_xml) = extract_zip_xml_corpus(&local_bytes)?;
        assert!(local_names.iter().any(|n| n == "xl/worksheets/sheet1.xml"));
        assert!(
            local_xml.contains("ceo@contoso.invalid") && local_xml.contains("198.51.100.77"),
            "local-ioc-detail xlsx should include raw forensic IOCs for offline investigation"
        );
        assert!(
            local_xml.contains("OFFLINE") || local_xml.contains("Offline") || local_xml.contains("LOCAL IOC"),
            "local-ioc-detail xlsx must explicitly mark offline-only restriction"
        );

        // 3. Cross-sheet HMAC parity (H3) & rich daily anomaly hints (H4):
        // Sheet 5 top_pseudonymized_actors HMAC must match Sheet 7 timeline actor identically.
        let bundle = run_analyze(&AnalyzeOptions {
            inputs: vec![entra, arm],
            from_ms: None,
            to_ms: None,
            buffer_hours: 12,
            max_actors: 4_096,
            max_ips: 4_096,
            local_ioc_detail: false,
            no_cache: true,
            quiet: true,
            custom_cols: CustomColumnMap::default(),
            ..AnalyzeOptions::default()
        })?;
        let tl_rows = crate::report::build_log_forensic_timeline_rows(&bundle);
        let top_actor = bundle
            .summary
            .top_pseudonymized_actors
            .first()
            .ok_or("expected top pseudonymized actor")?;
        assert!(
            tl_rows.iter().any(|r| r.actor == top_actor.actor_hmac),
            "top_pseudonymized_actors HMAC `{}` must match forensic timeline actors {:?}",
            top_actor.actor_hmac,
            tl_rows.iter().map(|r| r.actor.as_str()).collect::<Vec<_>>()
        );
        let daily_anomalies: u64 = bundle
            .summary
            .daily_summary
            .values()
            .map(|b| b.anomaly_candidate_rows)
            .sum();
        assert!(
            daily_anomalies > 0,
            "daily_summary must record anomaly candidates for suspicious Entra events"
        );

        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }

    fn build_stored_zip_for_test(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out: Vec<u8> = Vec::new();
        let mut cd: Vec<u8> = Vec::new();
        for &(name, data) in entries {
            let local_off = u32::try_from(out.len()).unwrap_or(0);
            let name_bytes = name.as_bytes();
            let name_len = u16::try_from(name_bytes.len()).unwrap_or(0);
            let data_len = u32::try_from(data.len()).unwrap_or(0);
            out.extend_from_slice(&0x0403_4b50_u32.to_le_bytes());
            out.extend_from_slice(&20_u16.to_le_bytes());
            out.extend_from_slice(&0_u16.to_le_bytes());
            out.extend_from_slice(&0_u16.to_le_bytes());
            out.extend_from_slice(&0_u16.to_le_bytes());
            out.extend_from_slice(&0_u16.to_le_bytes());
            out.extend_from_slice(&0_u32.to_le_bytes());
            out.extend_from_slice(&data_len.to_le_bytes());
            out.extend_from_slice(&data_len.to_le_bytes());
            out.extend_from_slice(&name_len.to_le_bytes());
            out.extend_from_slice(&0_u16.to_le_bytes());
            out.extend_from_slice(name_bytes);
            out.extend_from_slice(data);
            cd.extend_from_slice(&0x0201_4b50_u32.to_le_bytes());
            cd.extend_from_slice(&20_u16.to_le_bytes());
            cd.extend_from_slice(&20_u16.to_le_bytes());
            cd.extend_from_slice(&0_u16.to_le_bytes());
            cd.extend_from_slice(&0_u16.to_le_bytes());
            cd.extend_from_slice(&0_u16.to_le_bytes());
            cd.extend_from_slice(&0_u16.to_le_bytes());
            cd.extend_from_slice(&0_u32.to_le_bytes());
            cd.extend_from_slice(&data_len.to_le_bytes());
            cd.extend_from_slice(&data_len.to_le_bytes());
            cd.extend_from_slice(&name_len.to_le_bytes());
            cd.extend_from_slice(&0_u16.to_le_bytes());
            cd.extend_from_slice(&0_u16.to_le_bytes());
            cd.extend_from_slice(&0_u16.to_le_bytes());
            cd.extend_from_slice(&0_u16.to_le_bytes());
            cd.extend_from_slice(&0_u32.to_le_bytes());
            cd.extend_from_slice(&local_off.to_le_bytes());
            cd.extend_from_slice(name_bytes);
        }
        let cd_off = u32::try_from(out.len()).unwrap_or(0);
        let cd_size = u32::try_from(cd.len()).unwrap_or(0);
        let count = u16::try_from(entries.len()).unwrap_or(0);
        out.extend_from_slice(&cd);
        out.extend_from_slice(&0x0605_4b50_u32.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_off.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out
    }

    #[test]
    fn nested_zip_handles_defender_hunting_graph_audits_and_skips_part_and_metadata(
    ) -> Result<(), String> {
        use flate2::write::GzEncoder;
        use flate2::Compression;
        use std::io::Write;

        let dir = std::env::temp_dir().join(format!(
            "fdai_log_nested_hunting_audit_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;

        let gz_bytes = |text: &str| -> Result<Vec<u8>, String> {
            let mut enc = GzEncoder::new(Vec::new(), Compression::default());
            enc.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
            enc.finish().map_err(|e| e.to_string())
        };

        let hunting_gz = gz_bytes(
            "{\"Timestamp\":\"2026-12-07T05:00:00Z\",\"AccountUpn\":\"hunt@example.invalid\",\"IPAddress\":\"198.51.100.20\",\"ErrorCode\":53003,\"ConditionalAccessStatus\":1,\"IsManaged\":0,\"Country\":\"KR\",\"Application\":\"Graph\",\"ApplicationId\":\"app-1\",\"LogonType\":\"[\\\"nonInteractiveUser\\\"]\"}\n\
             {\"Timestamp\":\"2026-12-07T05:01:00Z\",\"AccountUpn\":\"hunt@example.invalid\",\"IPAddress\":\"198.51.100.20\",\"ErrorCode\":0,\"ConditionalAccessStatus\":0,\"IsManaged\":1,\"Country\":\"KR\",\"Application\":\"Graph\",\"ApplicationId\":\"app-1\",\"LogonType\":\"[\\\"nonInteractiveUser\\\"]\"}\n",
        )?;
        let audit_gz = gz_bytes(
            "{\"activityDateTime\":\"2026-12-07T05:02:00Z\",\"activityDisplayName\":\"Update application - Certificates and secrets management\",\"loggedByService\":\"Core Directory\",\"result\":\"success\",\"initiatedBy\":{\"user\":{\"userPrincipalName\":\"admin@example.invalid\",\"ipAddress\":\"203.0.113.10\"},\"app\":null},\"targetResources\":[{\"id\":\"app-1\",\"displayName\":\"PayrollApp\",\"modifiedProperties\":[{\"displayName\":\"KeyDescription\",\"oldValue\":\"[]\",\"newValue\":\"temp_key\"}]}]}\n",
        )?;

        let zip_path = dir.join("entra_bundle.zip");
        let zip_bytes = build_stored_zip_for_test(&[
            ("export/noninteractive_hunting/20261207_0500Z.jsonl.gz", hunting_gz.as_slice()),
            ("export/audits/20261207_05Z.jsonl.gz", audit_gz.as_slice()),
            ("export/README.txt", b"delivery notes"),
            ("export/manifest.csv", b"stream,file,records,bytes,sha256\naudits,a.jsonl.gz,1,10,abc\n"),
            ("export/noninteractive/20261207_05Z.jsonl.gz.part", &[0x1f, 0x8b, 0x08, 0x00, 0xff]),
        ]);
        fs::write(&zip_path, &zip_bytes).map_err(|e| e.to_string())?;

        let summary_json = dir.join("out-summary.json");
        run_cli(&[
            String::from("analyze"),
            zip_path.to_string_lossy().to_string(),
            String::from("--summary-json"),
            summary_json.to_string_lossy().to_string(),
            String::from("--no-cache"),
            String::from("--quiet"),
        ])?;

        let raw = fs::read_to_string(&summary_json).map_err(|e| e.to_string())?;
        let parsed: serde_json::Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
        assert_eq!(parsed["entra_metrics"]["records_evaluated"].as_u64(), Some(2));
        assert_eq!(parsed["m365_metrics"]["records_evaluated"].as_u64(), Some(1));
        assert!(parsed["custom_summary"].is_null());

        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn cli_analyzes_log_analytics_csv_exports_with_ioc_and_blocklist_watchlists() -> Result<(), String> {
        let dir = std::env::temp_dir().join(format!(
            "fdai_log_la_csv_hardening_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;

        // 1. Log Analytics SigninLogs CSV (cross-tenant ROPC + deviceCodeFlow + blocked IP + dup row)
        let signin_csv = dir.join("SigninLogs.csv");
        fs::write(
            &signin_csv,
            "TimeGenerated,Id,UserPrincipalName,IPAddress,ResultType,ConditionalAccessStatus,AuthenticationProtocol,AuthenticationRequirement,AppDisplayName,ResourceDisplayName,ResourceTenantId,HomeTenantId,UserAgent,DeviceDetail\n\
             2026-12-19T08:00:00Z,id-1,alice@contoso.invalid,198.51.100.70,0,notApplied,ropc,singleFactorAuthentication,Microsoft Azure CLI,Azure Resource Manager,partner-tenant-2,home-tenant-1,Python-urllib/3.12,\"{\"\"deviceId\"\":\"\"dev-1\"\",\"\"isManaged\"\":false}\"\n\
             2026-12-19T08:00:00Z,id-1,alice@contoso.invalid,198.51.100.70,0,notApplied,ropc,singleFactorAuthentication,Microsoft Azure CLI,Azure Resource Manager,partner-tenant-2,home-tenant-1,Python-urllib/3.12,\"{\"\"deviceId\"\":\"\"dev-1\"\",\"\"isManaged\"\":false}\"\n\
             2026-12-19T08:05:00Z,id-2,bob@contoso.invalid,203.0.113.200,0,notApplied,deviceCodeFlow,singleFactorAuthentication,Microsoft Azure CLI,Microsoft Graph,home-tenant-1,home-tenant-1,Mozilla/5.0,\n",
        )
        .map_err(|e| e.to_string())?;

        // 2. Log Analytics AADServicePrincipalSignInLogs CSV (3-day baseline IP + novel external IP same KeyId)
        let sp_csv = dir.join("AADServicePrincipalSignInLogs.csv");
        fs::write(
            &sp_csv,
            "TimeGenerated,Id,ServicePrincipalId,ServicePrincipalName,AppId,IPAddress,ResultType,ServicePrincipalCredentialKeyId,ResourceDisplayName,UserAgent\n\
             2026-12-15T01:00:00Z,sp-1,sp-uuid-1,InvoiceSyncApp,sp-uuid-1,192.0.2.50,0,kid-aaa-1111,Azure Resource Manager,AzureSDK/1.0\n\
             2026-12-16T01:00:00Z,sp-2,sp-uuid-1,InvoiceSyncApp,sp-uuid-1,192.0.2.50,0,kid-aaa-1111,Azure Resource Manager,AzureSDK/1.0\n\
             2026-12-17T01:00:00Z,sp-3,sp-uuid-1,InvoiceSyncApp,sp-uuid-1,192.0.2.50,0,kid-aaa-1111,Azure Resource Manager,AzureSDK/1.0\n\
             2026-12-19T09:00:00Z,sp-4,sp-uuid-1,InvoiceSyncApp,sp-uuid-1,198.51.100.91,0,kid-aaa-1111,Azure Key Vault,Python-urllib/3.12\n",
        )
        .map_err(|e| e.to_string())?;

        // 3. Log Analytics AuditLogs CSV (must route to M365Audit, NOT ArmActivity!)
        let audit_csv = dir.join("AuditLogs.csv");
        fs::write(
            &audit_csv,
            "TimeGenerated,Id,OperationName,LoggedByService,Result,_ResourceId,InitiatedBy,TargetResources\n\
             2026-12-19T08:30:00Z,au-1,Update a partner cross-tenant access setting,Core Directory,success,/tenants/home,\"{\"\"user\"\":{\"\"userPrincipalName\"\":\"\"admin@contoso.invalid\"\",\"\"ipAddress\"\":\"\"198.51.100.99\"\"}}\",\"[{\"\"displayName\"\":\"\"CrossTenantAccessPolicy\"\",\"\"id\"\":\"\"partner-tenant-2\"\"}]\"\n\
             2026-12-19T08:35:00Z,au-2,DismissUser,Identity Protection,success,/tenants/home,\"{\"\"app\"\":{\"\"displayName\"\":\"\"AutoDismissApp\"\"}}\",\"[{\"\"userPrincipalName\"\":\"\"alice@contoso.invalid\"\",\"\"id\"\":\"\"u-1\"\"}]\"\n",
        )
        .map_err(|e| e.to_string())?;

        let ioc_file = dir.join("prior_iocs.txt");
        fs::write(&ioc_file, "198.51.100.70\n").map_err(|e| e.to_string())?;
        let blocked_file = dir.join("blocked_ips.txt");
        fs::write(&blocked_file, "203.0.113.200\n").map_err(|e| e.to_string())?;
        let summary_json = dir.join("summary.json");
        let xlsx_path = dir.join("report.xlsx");

        run_cli(&[
            String::from("analyze"),
            signin_csv.to_string_lossy().to_string(),
            sp_csv.to_string_lossy().to_string(),
            audit_csv.to_string_lossy().to_string(),
            String::from("--ioc-file"),
            ioc_file.to_string_lossy().to_string(),
            String::from("--blocked-ip-file"),
            blocked_file.to_string_lossy().to_string(),
            String::from("--corp-nat-ip"),
            String::from("192.0.2.10"),
            String::from("--summary-json"),
            summary_json.to_string_lossy().to_string(),
            String::from("--report-xlsx"),
            xlsx_path.to_string_lossy().to_string(),
            String::from("--no-cache"),
            String::from("--quiet"),
        ])?;

        let raw = fs::read_to_string(&summary_json).map_err(|e| e.to_string())?;
        let parsed: serde_json::Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
        assert_eq!(parsed["entra_metrics"]["duplicate_rows_skipped"].as_u64(), Some(1));
        assert_eq!(parsed["entra_metrics"]["cross_tenant_ropc_bypasses"].as_u64(), Some(1));
        assert_eq!(parsed["entra_metrics"]["device_code_flow_events"].as_u64(), Some(1));
        assert_eq!(parsed["entra_metrics"]["sp_key_reuse_compromises"].as_u64(), Some(1));
        assert_eq!(parsed["entra_metrics"]["prior_ioc_hits"].as_u64(), Some(1));
        assert_eq!(parsed["entra_metrics"]["blocked_location_bypasses"].as_u64(), Some(1));
        assert_eq!(parsed["m365_metrics"]["records_evaluated"].as_u64(), Some(2));
        assert_eq!(parsed["m365_metrics"]["cross_tenant_policy_changes"].as_u64(), Some(1));
        assert_eq!(parsed["m365_metrics"]["off_nat_admin_events"].as_u64(), Some(1));
        assert!(parsed["category_counts"]["xplane_compromised_actor_dismissed"].as_u64().unwrap_or(0) >= 1);
        assert!(xlsx_path.exists());

        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }
}
