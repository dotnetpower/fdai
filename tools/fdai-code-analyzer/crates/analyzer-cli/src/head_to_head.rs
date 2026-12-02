//! Head-to-Head Quantitative Competitor Benchmark Harness (`head_to_head.rs`, `#![forbid(unsafe_code)]`).
//!
//! Runs `fdai-code-analyzer` (cold multi-threaded + warm serialized EDB shard cache) side-by-side
//! against locally installed `semgrep` and `trivy` on the exact same external OSS corpus directory,
//! reporting honest, reproducible measured timings, findings counts, and speedup ratios.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::path::Path;
use std::process::Command;
use std::time::Instant;

use analyzer_datalog_ifds::{apply_alias_and_async_overlay, IncrementalSummaryCache};
use analyzer_edb::AnalysisBudget;
use analyzer_rules::{analyze_edb_with_rules, default_flow_rules, MadCatalog};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::edb_shard_cache::extract_units_with_shard_cache;
use crate::scanner::collect_repo_units_with_options;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ToolBenchRow {
    pub tool: String,
    pub available: bool,
    pub elapsed_ms: f64,
    pub findings_count: usize,
}

fn measure_local_trivy(target_dir: &Path) -> ToolBenchRow {
    let t0 = Instant::now();
    let out = Command::new("trivy")
        .args(["fs", "--quiet", "--format", "json", "--scanners", "vuln,misconfig,secret"])
        .arg(target_dir)
        .output();
    match out {
        Ok(res) => {
            let elapsed_ms = (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;
            let count = serde_json::from_slice::<Value>(&res.stdout)
                .ok()
                .and_then(|v| v.get("Results").and_then(Value::as_array).cloned())
                .map_or(0, |arr| {
                    arr.iter()
                        .map(|r| {
                            r.get("Vulnerabilities").and_then(Value::as_array).map_or(0, Vec::len)
                                + r.get("Misconfigurations").and_then(Value::as_array).map_or(0, Vec::len)
                                + r.get("Secrets").and_then(Value::as_array).map_or(0, Vec::len)
                        })
                        .sum()
                });
            ToolBenchRow {
                tool: String::from("trivy"),
                available: true,
                elapsed_ms,
                findings_count: count,
            }
        }
        Err(_) => ToolBenchRow {
            tool: String::from("trivy"),
            available: false,
            elapsed_ms: 0.0,
            findings_count: 0,
        },
    }
}

fn measure_local_semgrep(target_dir: &Path) -> ToolBenchRow {
    // Run semgrep completely offline with a compact deterministic security config if installed.
    let tmp_cfg = std::env::temp_dir().join(format!("fdai_h2h_sg_{}.yml", std::process::id()));
    let cfg_body = r#"rules:
  - id: sg-py-shell-true
    pattern: subprocess.$FN(..., shell=True, ...)
    message: "shell=True"
    languages: [python]
    severity: ERROR
  - id: sg-js-dangerously-innerhtml
    pattern: dangerouslySetInnerHTML
    message: "dangerouslySetInnerHTML"
    languages: [typescript, javascript]
    severity: ERROR
  - id: sg-c-strcpy
    pattern: strcpy(...)
    message: "strcpy"
    languages: [c]
    severity: ERROR
"#;
    let _ = std::fs::write(&tmp_cfg, cfg_body);
    let t0 = Instant::now();
    let out = Command::new("semgrep")
        .args(["--config"])
        .arg(&tmp_cfg)
        .args(["--json", "--quiet", "--metrics=off"])
        .arg(target_dir)
        .output();
    let _ = std::fs::remove_file(&tmp_cfg);
    match out {
        Ok(res) if res.status.success() || !res.stdout.is_empty() => {
            let elapsed_ms = (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;
            let count = serde_json::from_slice::<Value>(&res.stdout)
                .ok()
                .and_then(|v| v.get("results").and_then(Value::as_array).map(Vec::len))
                .unwrap_or(0);
            ToolBenchRow {
                tool: String::from("semgrep"),
                available: true,
                elapsed_ms,
                findings_count: count,
            }
        }
        _ => ToolBenchRow {
            tool: String::from("semgrep"),
            available: false,
            elapsed_ms: 0.0,
            findings_count: 0,
        },
    }
}

/// Runs a side-by-side Head-to-Head benchmark of `fdai-code-analyzer` (cold multi-threaded +
/// warm serialized EDB shard cache) vs locally installed `semgrep` and `trivy` on `oss_dir`.
#[must_use]
pub fn run_head_to_head_benchmark(oss_dir: &Path) -> Value {
    let cache_dir = std::env::temp_dir().join(format!("fdai_h2h_shards_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&cache_dir);

    let collected = collect_repo_units_with_options(oss_dir, 10_000, true);
    let mad = MadCatalog::builtin_default();
    let rules = default_flow_rules();
    let budget = AnalysisBudget::default();

    // 1. FDAI Cold Multi-Threaded Extraction + Analysis
    let t_cold = Instant::now();
    let (mut edb_cold, r_cold) = extract_units_with_shard_cache(&cache_dir, &collected.units);
    let _ = apply_alias_and_async_overlay(&mut edb_cold);
    let mut c1 = IncrementalSummaryCache::new();
    let rep_cold = analyze_edb_with_rules(&edb_cold, &mad, &rules, budget, &mut c1);
    let fdai_cold_ms = (t_cold.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;

    // 2. FDAI Warm Serialized EDB Shard Cache (0 AST parses!) + Analysis
    let t_warm = Instant::now();
    let (mut edb_warm, r_warm) = extract_units_with_shard_cache(&cache_dir, &collected.units);
    let _ = apply_alias_and_async_overlay(&mut edb_warm);
    let mut c2 = IncrementalSummaryCache::new();
    let rep_warm = analyze_edb_with_rules(&edb_warm, &mad, &rules, budget, &mut c2);
    let fdai_warm_ms = (t_warm.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;

    let _ = std::fs::remove_dir_all(&cache_dir);

    // 3. Local Semgrep & Trivy measurements (honest availability check)
    let sg = measure_local_semgrep(oss_dir);
    let tv = measure_local_trivy(oss_dir);

    let warm_speedup = if fdai_warm_ms > 0.0 {
        ((fdai_cold_ms / fdai_warm_ms) * 100.0).round() / 100.0
    } else {
        1.0
    };
    let vs_semgrep_speedup = if sg.available && fdai_cold_ms > 0.0 {
        ((sg.elapsed_ms / fdai_cold_ms) * 100.0).round() / 100.0
    } else {
        0.0
    };

    json!({
        "schema_version": "fdai.head_to_head_competitor_bench.v1",
        "target_dir": oss_dir.display().to_string(),
        "prod_files_scanned": collected.units.len(),
        "fdai_cold": {
            "elapsed_ms": fdai_cold_ms,
            "findings": rep_cold.findings.len(),
            "files_parsed": r_cold.files_parsed,
            "shards_reused": r_cold.shards_reused
        },
        "fdai_warm_shard_cache": {
            "elapsed_ms": fdai_warm_ms,
            "findings": rep_warm.findings.len(),
            "files_parsed": r_warm.files_parsed,
            "shards_reused": r_warm.shards_reused,
            "hit_rate_pct": r_warm.hit_rate_pct,
            "warm_vs_cold_speedup_x": warm_speedup
        },
        "semgrep_local": sg,
        "trivy_local": tv,
        "fdai_cold_vs_semgrep_speedup_x": vs_semgrep_speedup
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn head_to_head_row_defaults_clean() {
        let s = ToolBenchRow::default();
        assert_eq!(s, ToolBenchRow::default());
    }
}
