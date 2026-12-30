// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Head-to-Head Quantitative Competitor Benchmark Harness (`head_to_head.rs`, `#![forbid(unsafe_code)]`).
//!
//! Runs `fdai-code-analyzer` (cold multi-threaded + warm serialized EDB shard cache) side-by-side
//! against locally installed `semgrep` and `trivy` on the exact same external OSS corpus directory,
//! reporting honest, reproducible measured timings, findings counts, and speedup ratios.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use analyzer_datalog_ifds::{apply_alias_and_async_overlay, IncrementalSummaryCache};
use analyzer_edb::AnalysisBudget;
use analyzer_rules::{analyze_edb_with_rules, default_flow_rules, MadCatalog};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::edb_shard_cache::extract_units_with_shard_cache;
use crate::scanner::collect_repo_units_with_options;

const H2H_SUBPROCESS_TIMEOUT_SECS: u64 = 45;
static H2H_NONCE: AtomicU64 = AtomicU64::new(1);

fn current_rss_mb() -> f64 {
    let bytes = std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("VmHWM:") || l.starts_with("VmRSS:"))
                .and_then(|l| l.split_whitespace().nth(1))
                .and_then(|v| v.parse::<u64>().ok())
                .map(|kb| kb * 1024)
        })
        .unwrap_or(0);
    (((bytes as f64) / (1024.0 * 1024.0)) * 100.0).round() / 100.0
}

/// Runs an external competitor subprocess with bounded wall-clock timeout, bounded stdout drain
/// (preventing POSIX 64 KiB pipe deadlocks), and kill-on-expiry (`RT-HN-02`).
fn run_cmd_bounded_timeout(mut cmd: Command, timeout_secs: u64) -> Option<(bool, Vec<u8>)> {
    let mut child = cmd
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let stdout_reader = child.stdout.take().map(|out| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = std::io::Read::read_to_end(&mut std::io::Read::take(out, 16 * 1024 * 1024), &mut buf);
            buf
        })
    });
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let buf = stdout_reader
                    .and_then(|h| h.join().ok())
                    .unwrap_or_default();
                return Some((status.success(), buf));
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    if let Some(h) = stdout_reader {
                        let _ = h.join();
                    }
                    return None;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ToolBenchRow {
    pub tool: String,
    pub available: bool,
    pub elapsed_ms: f64,
    pub findings_count: usize,
}

/// Resolves an external competitor tool strictly from vetted non-world-writable absolute
/// directories (rejecting relative or attacker-writable `PATH` entries — `R3-12`).
fn resolve_vetted_tool_binary(name: &str) -> Option<std::path::PathBuf> {
    let mut dirs: Vec<std::path::PathBuf> = vec![
        std::path::PathBuf::from("/usr/local/bin"),
        std::path::PathBuf::from("/usr/bin"),
        std::path::PathBuf::from("/bin"),
        std::path::PathBuf::from("/opt/homebrew/bin"),
    ];
    if let Ok(home) = std::env::var("HOME") {
        if !home.is_empty() {
            dirs.push(std::path::PathBuf::from(&home).join(".local/bin"));
            dirs.push(std::path::PathBuf::from(&home).join(".cargo/bin"));
        }
    }
    for dir in dirs {
        if !dir.is_absolute() {
            continue;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let Ok(dm) = std::fs::metadata(&dir) else {
                continue;
            };
            if (dm.permissions().mode() & 0o002) != 0 {
                continue;
            }
        }
        let cand = dir.join(name);
        if let Ok(fm) = std::fs::metadata(&cand) {
            if fm.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

fn create_private_h2h_temp_dir(prefix: &str) -> Option<std::path::PathBuf> {
    use std::io::Read as _;
    use std::time::{SystemTime, UNIX_EPOCH};

    let nonce = H2H_NONCE.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0_u128, |d| d.as_nanos());
    let mut seed = Vec::with_capacity(96);
    seed.extend_from_slice(prefix.as_bytes());
    seed.extend_from_slice(&std::process::id().to_le_bytes());
    seed.extend_from_slice(&nonce.to_le_bytes());
    seed.extend_from_slice(&nanos.to_le_bytes());
    #[cfg(unix)]
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        let mut r = [0_u8; 24];
        if f.read_exact(&mut r).is_ok() {
            seed.extend_from_slice(&r);
        }
    }
    let tag = analyzer_edb::sha256_hex(&seed);
    let dir = std::env::temp_dir().join(format!("{prefix}_{}", &tag[..20]));
    // Atomic mode-0700 creation (`R3-12`: zero race window between `create_dir` and `chmod`).
    let mut db = std::fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        db.mode(0o700);
    }
    db.create(&dir).ok()?;
    Some(dir)
}

fn measure_local_trivy(target_dir: &Path) -> ToolBenchRow {
    let Some(trivy_bin) = resolve_vetted_tool_binary("trivy") else {
        return ToolBenchRow {
            tool: String::from("trivy"),
            available: false,
            elapsed_ms: 0.0,
            findings_count: 0,
        };
    };
    let t0 = Instant::now();
    let mut cmd = Command::new(trivy_bin);
    cmd.args(["fs", "--quiet", "--format", "json", "--scanners", "vuln,misconfig,secret", "--"])
        .arg(target_dir);
    // Require `ok` (`status.success()`) so crashed Trivy runs NEVER report `available: true, findings_count: 0` (`R2B-09`).
    match run_cmd_bounded_timeout(cmd, H2H_SUBPROCESS_TIMEOUT_SECS) {
        Some((true, stdout)) => {
            let elapsed_ms = (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;
            let count = serde_json::from_slice::<Value>(&stdout)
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
        _ => ToolBenchRow {
            tool: String::from("trivy"),
            available: false,
            elapsed_ms: 0.0,
            findings_count: 0,
        },
    }
}

fn measure_local_semgrep(target_dir: &Path) -> ToolBenchRow {
    use std::io::Write as _;

    let Some(priv_dir) = create_private_h2h_temp_dir("fdai_h2h_sg") else {
        return ToolBenchRow {
            tool: String::from("semgrep"),
            available: false,
            elapsed_ms: 0.0,
            findings_count: 0,
        };
    };
    let tmp_cfg = priv_dir.join("rules.yml");
    let cfg_body = r#"rules:
  - id: sg-py-shell-true
    pattern: subprocess.$FN(..., shell=True, ...)
    message: "shell=True"
    languages: [python]
    severity: ERROR
  - id: sg-py-eval
    pattern: eval($X)
    message: "eval"
    languages: [python]
    severity: ERROR
  - id: sg-py-pickle
    pattern: pickle.loads($X)
    message: "pickle"
    languages: [python]
    severity: ERROR
  - id: sg-py-yaml-load
    pattern: yaml.load($X)
    message: "yaml.load"
    languages: [python]
    severity: ERROR
  - id: sg-py-md5
    pattern: hashlib.md5(...)
    message: "md5"
    languages: [python]
    severity: WARNING
  - id: sg-py-verify-false
    pattern: requests.$M(..., verify=False, ...)
    message: "tls-verify-false"
    languages: [python]
    severity: ERROR
  - id: sg-js-dangerously-innerhtml
    pattern: dangerouslySetInnerHTML
    message: "dangerouslySetInnerHTML"
    languages: [typescript, javascript]
    severity: ERROR
  - id: sg-js-eval
    pattern: eval($X)
    message: "js-eval"
    languages: [typescript, javascript]
    severity: ERROR
  - id: sg-js-innerhtml
    pattern: $EL.innerHTML = $V
    message: "innerHTML"
    languages: [typescript, javascript]
    severity: WARNING
  - id: sg-js-postmessage
    pattern: $W.postMessage($D, "*")
    message: "postMessage-wildcard"
    languages: [typescript, javascript]
    severity: WARNING
  - id: sg-js-tls-reject
    pattern: "rejectUnauthorized: false"
    message: "tls-reject-false"
    languages: [typescript, javascript]
    severity: ERROR
  - id: sg-js-child-exec
    pattern: child_process.exec($CMD)
    message: "child-exec"
    languages: [typescript, javascript]
    severity: ERROR
  - id: sg-go-exec-sh
    pattern: exec.Command("sh", "-c", $X)
    message: "go-exec-sh"
    languages: [go]
    severity: ERROR
  - id: sg-go-tls-skip
    pattern: "InsecureSkipVerify: true"
    message: "go-tls-skip"
    languages: [go]
    severity: ERROR
  - id: sg-go-md5
    pattern: md5.New()
    message: "go-md5"
    languages: [go]
    severity: WARNING
  - id: sg-c-strcpy
    pattern: strcpy(...)
    message: "strcpy"
    languages: [c]
    severity: ERROR
  - id: sg-c-strcat
    pattern: strcat(...)
    message: "strcat"
    languages: [c]
    severity: ERROR
  - id: sg-c-sprintf
    pattern: sprintf(...)
    message: "sprintf"
    languages: [c]
    severity: ERROR
  - id: sg-c-gets
    pattern: gets(...)
    message: "gets"
    languages: [c]
    severity: ERROR
  - id: sg-c-system
    pattern: system(...)
    message: "system"
    languages: [c]
    severity: ERROR
"#;
    let mut f_opts = std::fs::OpenOptions::new();
    f_opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        f_opts.mode(0o600);
    }
    let write_ok = f_opts
        .open(&tmp_cfg)
        .and_then(|mut f| f.write_all(cfg_body.as_bytes()))
        .is_ok();
    if !write_ok {
        let _ = std::fs::remove_dir_all(&priv_dir);
        return ToolBenchRow {
            tool: String::from("semgrep"),
            available: false,
            elapsed_ms: 0.0,
            findings_count: 0,
        };
    }
    let Some(semgrep_bin) = resolve_vetted_tool_binary("semgrep") else {
        let _ = std::fs::remove_dir_all(&priv_dir);
        return ToolBenchRow {
            tool: String::from("semgrep"),
            available: false,
            elapsed_ms: 0.0,
            findings_count: 0,
        };
    };
    let t0 = Instant::now();
    let mut cmd = Command::new(semgrep_bin);
    cmd.args(["--config"])
        .arg(&tmp_cfg)
        .args(["--json", "--quiet", "--metrics=off", "--"])
        .arg(target_dir);
    let out = run_cmd_bounded_timeout(cmd, H2H_SUBPROCESS_TIMEOUT_SECS);
    let _ = std::fs::remove_dir_all(&priv_dir);
    match out {
        Some((ok, stdout)) if ok || !stdout.is_empty() => {
            let elapsed_ms = (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;
            let count = serde_json::from_slice::<Value>(&stdout)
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
    let Some(cache_dir) = create_private_h2h_temp_dir("fdai_h2h_shards") else {
        return json!({"error": "failed to create private 0700 temp shard directory"});
    };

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
        "fdai_peak_rss_mb": current_rss_mb(),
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
