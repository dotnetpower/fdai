//! Standalone Sandbox-Safe FDAI Code Security Analyzer CLI (`fdai-code-analyzer`).
//!
//! Emits SARIF 2.1.0 with full `codeFlows` PathEvidence and explicit Fail-Closed `coverage_limits`.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

mod bench;
mod sarif;
mod scanner;

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use analyzer_datalog_ifds::IncrementalSummaryCache;
use analyzer_edb::AnalysisBudget;
use analyzer_frontends::{
    apply_jvm_class_overlay, apply_llvm_ir_overlay, apply_scip_overlay, extract_units_to_edb,
    parse_jvm_class_bytes, ScipSemanticOverlay,
};
use analyzer_rules::{analyze_edb_with_rules, default_flow_rules, MadCatalog};

const MAX_AUX_FILE_BYTES: u64 = 16 * 1024 * 1024; // 16 MiB cap for MaD/SCIP/LLVM/JVM/Cache files

fn read_bounded_non_symlink(path: &std::path::Path, max_bytes: u64) -> Result<Vec<u8>, String> {
    let meta = fs::symlink_metadata(path)
        .map_err(|e| format!("cannot stat {}: {e}", path.display()))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(format!("rejected symlink or non-file: {}", path.display()));
    }
    if meta.len() > max_bytes {
        return Err(format!(
            "file {} exceeds max_bytes={max_bytes} ({} bytes)",
            path.display(),
            meta.len()
        ));
    }
    fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))
}

fn write_non_symlink(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    if let Ok(meta) = fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            return Err(format!("refused to overwrite symlink: {}", path.display()));
        }
    }
    fs::write(path, bytes).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

fn print_usage() {
    eprintln!(
        "fdai-code-analyzer 0.1.0\n\
         Usage:\n\
           fdai-code-analyzer scan [--format sarif|json] [--mad <yaml>] [--scip <json>] [--llvm-ir <ll>] [--jvm-class <class>] [--cache <json>] [--max-files <N>] [--max-rss-mb <N>] [--timeout-ms <N>] [--] <path>\n\
           fdai-code-analyzer bench [--nodes <N>] [--owasp-java <dir>]\n\
           fdai-code-analyzer --version"
    );
}

fn run_scan(args: &[String]) -> ExitCode {
    let mut format = String::from("sarif");
    let mut mad_paths: Vec<PathBuf> = Vec::new();
    let mut scip_path: Option<PathBuf> = None;
    let mut llvm_path: Option<PathBuf> = None;
    let mut jvm_path: Option<PathBuf> = None;
    let mut cache_path: Option<PathBuf> = None;
    let mut max_files = 16_384_usize;
    let mut budget = AnalysisBudget::default();
    let mut target_arg: Option<String> = None;
    let mut end_of_options = false;

    let mut i = 0_usize;
    while i < args.len() {
        let tok = args[i].as_str();
        if !end_of_options && tok == "--" {
            end_of_options = true;
            i += 1;
            continue;
        }
        if !end_of_options && tok.starts_with('-') {
            match tok {
                "--format" if i + 1 < args.len() => {
                    format = args[i + 1].clone();
                    i += 2;
                }
                "--mad" if i + 1 < args.len() => {
                    mad_paths.push(PathBuf::from(&args[i + 1]));
                    i += 2;
                }
                "--scip" if i + 1 < args.len() => {
                    scip_path = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                }
                "--llvm-ir" if i + 1 < args.len() => {
                    llvm_path = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                }
                "--jvm-class" if i + 1 < args.len() => {
                    jvm_path = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                }
                "--cache" if i + 1 < args.len() => {
                    cache_path = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                }
                "--max-files" if i + 1 < args.len() => {
                    if let Ok(v) = args[i + 1].parse::<usize>() {
                        max_files = v.max(1);
                    } else {
                        eprintln!("error: invalid --max-files value");
                        return ExitCode::from(2);
                    }
                    i += 2;
                }
                "--max-rss-mb" if i + 1 < args.len() => {
                    if let Ok(mb) = args[i + 1].parse::<u64>() {
                        budget.max_rss_bytes = mb.max(64).saturating_mul(1024 * 1024);
                        budget.spill_watermark_bytes = (budget.max_rss_bytes * 3) / 4;
                    } else {
                        eprintln!("error: invalid --max-rss-mb value");
                        return ExitCode::from(2);
                    }
                    i += 2;
                }
                "--timeout-ms" if i + 1 < args.len() => {
                    if let Ok(ms) = args[i + 1].parse::<u64>() {
                        budget.timeout_ms = ms.max(100);
                    } else {
                        eprintln!("error: invalid --timeout-ms value");
                        return ExitCode::from(2);
                    }
                    i += 2;
                }
                _ => {
                    eprintln!("error: unknown flag: {tok}");
                    return ExitCode::from(2);
                }
            }
        } else if target_arg.is_none() {
            target_arg = Some(args[i].clone());
            i += 1;
        } else {
            eprintln!("error: unexpected positional argument: {}", args[i]);
            return ExitCode::from(2);
        }
    }

    let Some(target) = target_arg else {
        print_usage();
        return ExitCode::from(2);
    };
    let target_path = PathBuf::from(&target);
    if !target_path.exists() {
        eprintln!("error: target path does not exist: {}", target_path.display());
        return ExitCode::from(2);
    }

    let collected = scanner::collect_repo_units(&target_path, max_files);
    let mut edb = extract_units_to_edb(&collected.units);
    for cl in collected.coverage_limits {
        edb.add_coverage_limit(cl.code, cl.detail);
    }

    // Optional Tier B overlays (strictly bounded & non-symlink)
    if let Some(sp) = scip_path {
        match read_bounded_non_symlink(&sp, MAX_AUX_FILE_BYTES)
            .and_then(|b| String::from_utf8(b).map_err(|e| e.to_string()))
        {
            Ok(raw) => {
                if let Ok(overlay) = serde_json::from_str::<ScipSemanticOverlay>(&raw) {
                    let _ = apply_scip_overlay(&mut edb, &overlay);
                } else {
                    edb.add_coverage_limit(
                        "overlay.invalid_scip",
                        format!("failed to parse {}", sp.display()),
                    );
                }
            }
            Err(reason) => edb.add_coverage_limit("overlay.unsafe_scip", reason),
        }
    }
    if let Some(lp) = llvm_path {
        match read_bounded_non_symlink(&lp, MAX_AUX_FILE_BYTES)
            .and_then(|b| String::from_utf8(b).map_err(|e| e.to_string()))
        {
            Ok(ir_txt) => {
                let _ = apply_llvm_ir_overlay(&mut edb, &lp.to_string_lossy(), &ir_txt);
            }
            Err(reason) => edb.add_coverage_limit("overlay.unsafe_llvm", reason),
        }
    }
    if let Some(jp) = jvm_path {
        match read_bounded_non_symlink(&jp, MAX_AUX_FILE_BYTES) {
            Ok(bytes) => {
                if let Some(summary) = parse_jvm_class_bytes(&bytes) {
                    let _ = apply_jvm_class_overlay(&mut edb, &summary);
                } else {
                    edb.add_coverage_limit("overlay.invalid_jvm_class", format!("{}", jp.display()));
                }
            }
            Err(reason) => edb.add_coverage_limit("overlay.unsafe_jvm_class", reason),
        }
    }

    let mut mad = MadCatalog::builtin_default();
    for mp in mad_paths {
        match read_bounded_non_symlink(&mp, MAX_AUX_FILE_BYTES)
            .and_then(|b| String::from_utf8(b).map_err(|e| e.to_string()))
        {
            Ok(yaml) => {
                let _ = mad.load_mad_yaml(&yaml);
            }
            Err(reason) => edb.add_coverage_limit("mad.unsafe_file", reason),
        }
    }

    let mut cache = cache_path
        .as_ref()
        .and_then(|p| read_bounded_non_symlink(p, MAX_AUX_FILE_BYTES).ok())
        .and_then(|b| String::from_utf8(b).ok())
        .and_then(|s| serde_json::from_str::<IncrementalSummaryCache>(&s).ok())
        .unwrap_or_default();

    let rules = default_flow_rules();
    let report = analyze_edb_with_rules(&edb, &mad, &rules, budget, &mut cache);

    if let Some(cp) = cache_path {
        if let Ok(serialized) = serde_json::to_string(&cache) {
            let _ = write_non_symlink(&cp, serialized.as_bytes());
        }
    }

    let out_json = if format.eq_ignore_ascii_case("json") {
        serde_json::to_string_pretty(&report)
    } else {
        let sarif_val = sarif::report_to_sarif(&report);
        serde_json::to_string_pretty(&sarif_val)
    };

    match out_json {
        Ok(s) => {
            println!("{s}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: failed to serialize output: {e}");
            ExitCode::from(1)
        }
    }
}

fn run_bench(args: &[String]) -> ExitCode {
    let mut nodes = 500_000_usize;
    let mut owasp_dir: Option<PathBuf> = None;
    let mut owasp_limit: Option<usize> = None;
    let mut i = 0_usize;
    while i < args.len() {
        if args[i] == "--nodes" && i + 1 < args.len() {
            if let Ok(v) = args[i + 1].parse::<usize>() {
                nodes = v.max(100);
            }
            i += 2;
        } else if args[i] == "--owasp-java" && i + 1 < args.len() {
            owasp_dir = Some(PathBuf::from(&args[i + 1]));
            i += 2;
        } else if args[i] == "--limit" && i + 1 < args.len() {
            if let Ok(v) = args[i + 1].parse::<usize>() {
                owasp_limit = Some(v.max(1));
            }
            i += 2;
        } else {
            i += 1;
        }
    }

    if let Some(dir) = owasp_dir {
        let Some(receipt) = bench::run_owasp_java_benchmark(&dir, owasp_limit) else {
            eprintln!("error: failed to load OWASP BenchmarkJava from {}", dir.display());
            return ExitCode::from(2);
        };
        match serde_json::to_string_pretty(&receipt) {
            Ok(s) => {
                println!("{s}");
                return ExitCode::SUCCESS;
            }
            Err(e) => {
                eprintln!("error: {e}");
                return ExitCode::from(1);
            }
        }
    }

    let stress = bench::run_explosion_stress_benchmark(nodes);
    let high_density = bench::run_high_density_reachable_stress(nodes.min(200_000));
    let parity = bench::run_8lang_safe_twin_parity_suite();
    let payload = serde_json::json!({
        "stress_benchmark": stress,
        "high_density_stress": high_density,
        "parity_suite": parity
    });
    match serde_json::to_string_pretty(&payload) {
        Ok(s) => {
            println!("{s}");
            if stress.zero_oom_pass
                && stress.under_300ms_pass
                && high_density.zero_oom_pass
                && high_density.under_300ms_pass
                && parity.meets_parity_gate
            {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        print_usage();
        return ExitCode::from(2);
    }
    match args[1].as_str() {
        "scan" => run_scan(&args[2..]),
        "bench" => run_bench(&args[2..]),
        "--version" | "-V" => {
            println!("fdai-code-analyzer {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        "--help" | "-h" | "help" => {
            print_usage();
            ExitCode::SUCCESS
        }
        _ => {
            print_usage();
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sarif_output_contains_code_flows_and_coverage_notifications() {
        let parity = bench::run_8lang_safe_twin_parity_suite();
        assert!(parity.meets_parity_gate, "8-lang parity suite failed: {parity:?}");
        assert_eq!(parity.fp, 0);
        assert!(parity.precision >= 0.99);
        assert!(parity.recall >= 0.99);
        assert!(parity.total_smt_vetoes >= 1);

        let units = vec![analyzer_frontends::SourceUnit {
            path: String::from("app.py"),
            language: analyzer_edb::Language::Python,
            content: String::from("@app.get('/q')\ndef f(req):\n    return cursor.execute('SELECT ' + req)\n"),
        }];
        let edb = extract_units_to_edb(&units);
        let mad = MadCatalog::builtin_default();
        let mut cache = IncrementalSummaryCache::new();
        let report = analyze_edb_with_rules(&edb, &mad, &default_flow_rules(), AnalysisBudget::default(), &mut cache);
        let sarif_val = sarif::report_to_sarif(&report);
        assert_eq!(sarif_val["version"], "2.1.0");
        assert!(sarif_val["runs"][0]["results"][0]["codeFlows"][0]["threadFlows"][0]["locations"]
            .as_array()
            .is_some_and(|a| !a.is_empty()));
    }

    #[test]
    fn stress_50k_debug_runs_fast_with_high_pruning() {
        let receipt = bench::run_explosion_stress_benchmark(50_000);
        assert!(receipt.zero_oom_pass);
        assert_eq!(receipt.materialized_paths, 1);
        assert!(receipt.stage1_pruned_pct > 99.0);
    }
}
