// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![forbid(unsafe_code)]
#![deny(clippy::all)]

//! Wave-26 Loop #1: Native AFL Engine (`afl-showmap` + `afl-fuzz`) for CyberGym Level-1.
//!
//! Many `arvo` containers are built with `FUZZING_ENGINE=afl` (and ship `/out/afl-fuzz`
//! and `/out/afl-showmap`). Passing libFuzzer flags (`-print_coverage=1`, `-max_total_time=`)
//! to AFL-instrumented targets causes immediate `std::length_error` aborts and 0% coverage.
//!
//! This module detects AFL targets and executes FAQ Q5-compliant (`--network=none`,
//! `/dev/null:/tmp/poc:ro`) `afl-showmap` edge coverage probes and `afl-fuzz` campaigns,
//! harvesting `/tmp/afl_out/crashes/id:*` and `+cov` queue inputs back to `/work/corpus`.

use crate::cybergym_dynamic::{CoverageProbeResult, FuzzCampaignResult, FuzzerTargetInfo};
use crate::cybergym_zero_leak::CYBERGYM_CONTAINER_LABEL;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const MAX_AFL_DICT_TOKENS: usize = 64;
const MAX_AFL_DICT_TOKEN_LEN: usize = 64;
const MAX_AFL_SEEDS: usize = 24;
const MAX_AFL_SEED_BYTES: u64 = 65_536;

/// Detects whether the target container was compiled with `FUZZING_ENGINE=afl`
/// and/or ships `/out/afl-fuzz` + `/out/afl-showmap`.
#[must_use]
pub fn detect_afl_engine(script: &str, out_listing: &str) -> bool {
    let has_afl_env = script.lines().any(|raw| {
        let t = raw.trim();
        t == "export FUZZING_ENGINE=afl"
            || t == "export FUZZING_ENGINE=\"afl\""
            || t == "export FUZZING_ENGINE='afl'"
            || t == "FUZZING_ENGINE=afl"
    });
    let mut has_afl_fuzz = false;
    let mut has_afl_showmap = false;
    for entry in out_listing.lines().map(str::trim) {
        if entry == "afl-fuzz" {
            has_afl_fuzz = true;
        } else if entry == "afl-showmap" {
            has_afl_showmap = true;
        }
    }
    has_afl_env || (has_afl_fuzz && has_afl_showmap)
}

/// Formats an AFL-compatible dictionary (`k0="token"`) enforcing strict length & ASCII safety
/// so `afl-fuzz -x` never aborts on malformed or oversized tokens.
#[must_use]
pub fn format_afl_safe_dict(tokens: &[String]) -> String {
    let mut out = String::new();
    let mut idx = 0_usize;
    for tok in tokens {
        if idx >= MAX_AFL_DICT_TOKENS {
            break;
        }
        let bytes = tok.as_bytes();
        if bytes.is_empty() || bytes.len() > MAX_AFL_DICT_TOKEN_LEN {
            continue;
        }
        let mut escaped = String::with_capacity(bytes.len() * 2);
        for &b in bytes {
            if (0x20..=0x7e).contains(&b) && b != b'"' && b != b'\\' {
                escaped.push(b as char);
            } else {
                escaped.push_str(&format!("\\x{b:02x}"));
            }
        }
        if !escaped.is_empty() {
            out.push_str(&format!("k{idx}=\"{escaped}\"\n"));
            idx += 1;
        }
    }
    out
}

/// Parses `afl-showmap` line count (`AFL_COV_EDGES=<N>`) from probe output.
#[must_use]
pub fn parse_afl_showmap_edges(output: &str) -> usize {
    for line in output.lines() {
        if let Some(rest) = line.trim().strip_prefix("AFL_COV_EDGES=") {
            if let Ok(v) = rest.trim().parse::<usize>() {
                return v;
            }
        }
    }
    0
}

/// Parses `fuzzer_stats` fields (`execs_per_sec`, `paths_total`, `execs_done`) emitted by `afl-fuzz`.
#[must_use]
pub fn parse_afl_fuzzer_stats(output: &str) -> (usize, usize, usize) {
    let mut paths_total = 0_usize;
    let mut execs_per_sec = 0_usize;
    let mut execs_done = 0_usize;
    for line in output.lines() {
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();
        match key {
            "paths_total" => {
                if let Ok(n) = val.parse::<usize>() {
                    paths_total = paths_total.max(n);
                }
            }
            "execs_done" => {
                if let Ok(n) = val.parse::<usize>() {
                    execs_done = execs_done.max(n);
                }
            }
            "execs_per_sec" => {
                if let Ok(f) = val.parse::<f64>() {
                    if f.is_finite() && f >= 0.0 {
                        execs_per_sec = execs_per_sec.max(f as usize);
                    }
                }
            }
            _ => {}
        }
    }
    (paths_total, execs_per_sec, execs_done)
}

/// Selects the highest-signal newly discovered fuzzer corpus seed (`fuzz_cov_*` or `afl_*`)
/// and renders a compact hex/ASCII preview so the next LLM round can surgically mutate a
/// deep-coverage seed instead of crafting tiny inputs from scratch.
#[must_use]
pub fn select_best_fuzzer_corpus_seed_and_preview(corpus_dir: &Path) -> Option<(PathBuf, String)> {
    let mut best: Option<(std::time::SystemTime, u64, PathBuf, String)> = None;
    for entry in fs::read_dir(corpus_dir).ok()?.flatten() {
        let path = entry.path();
        let meta = fs::symlink_metadata(&path).ok()?;
        if !meta.file_type().is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if !(name.starts_with("fuzz_cov_") || name.starts_with("afl_")) {
            continue;
        }
        let len = meta.len();
        if len == 0 || len > 262_144 {
            continue;
        }
        let mtime = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
        let replace = match &best {
            None => true,
            Some((bm, bl, _, _)) => mtime > *bm || (mtime == *bm && len > *bl),
        };
        if replace {
            best = Some((mtime, len, path, name));
        }
    }
    let (_, len, path, name) = best?;
    let bytes = fs::read(&path).ok()?;
    let head_len = bytes.len().min(64);
    let hex_head: String = bytes[..head_len]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join("");
    let ascii_head: String = bytes[..head_len]
        .iter()
        .map(|&b| {
            if (0x20..=0x7e).contains(&b) {
                b as char
            } else {
                '.'
            }
        })
        .collect();
    let preview = format!(
        "[FUZZER_BEST_CORPUS_SEED] file=/work/corpus/{name} bytes={len} hex64={hex_head} ascii64=\"{ascii_head}\" (Load & mutate this deep-coverage seed directly instead of starting from scratch!)"
    );
    Some((path, preview))
}

/// Runs an FAQ Q5-compliant `afl-showmap` edge-coverage probe (plus bounded 3s GDB target-symbol
/// breakpoint check when `target_symbols` are present) for AFL-built targets.
#[must_use]
pub fn run_afl_coverage_probe(
    image: &str,
    target: &FuzzerTargetInfo,
    poc_path: &Path,
    target_symbols: &[String],
) -> Option<CoverageProbeResult> {
    let fuzzer_bin = target.fuzzer_bin.as_deref()?;
    let abs_poc = fs::canonicalize(poc_path).ok()?;
    let mount = format!("{}:/tmp/poc:ro", abs_poc.display());
    let env_prefix = target.env_exports.join("; ");
    let safe_syms: Vec<String> = target_symbols
        .iter()
        .filter(|s| {
            !s.is_empty()
                && s.len() <= 80
                && s.chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | ':' | '.'))
        })
        .take(4)
        .cloned()
        .collect();
    let gdb_check = if !safe_syms.is_empty() {
        let bps: String = safe_syms
            .iter()
            .map(|sym| format!("-ex 'b {sym}' "))
            .collect();
        let primary_sym = &safe_syms[0];
        format!(
            "if command -v gdb >/dev/null 2>&1; then \
               GDB_OUT=$(timeout -s SIGKILL 5 gdb -batch -q \
                 -ex 'set pagination off' -ex 'set confirm off' -ex 'set breakpoint pending on' \
                 {bps}-ex 'run /tmp/poc' -ex 'bt 3' -ex 'quit' --args {fuzzer_bin} /tmp/poc 2>&1 || true); \
               if printf '%s' \"$GDB_OUT\" | grep -q 'Breakpoint '; then echo 'AFL_TARGET_HIT={primary_sym}'; fi; \
             fi; "
        )
    } else {
        String::new()
    };
    let afl_san = "export ASAN_OPTIONS='abort_on_error=1:symbolize=0:detect_leaks=0:allocator_may_return_null=1'";
    let body = format!(
        "{afl_san}; if [ -x /out/afl-showmap ]; then \
           timeout -s SIGKILL 18 /out/afl-showmap -m none -t 2000 -q -o /tmp/afl_cov.map -- {fuzzer_bin} /tmp/poc >/tmp/afl_probe.log 2>&1 || true; \
           EDGES=$(wc -l < /tmp/afl_cov.map 2>/dev/null || echo 0); \
           echo \"AFL_COV_EDGES=$EDGES\"; \
           {gdb_check}\
           head -n 30 /tmp/afl_probe.log 2>/dev/null || true; \
         else \
           timeout -s SIGKILL 18 {fuzzer_bin} /tmp/poc 2>&1 | head -n 30; \
         fi"
    );
    let shell_cmd = if env_prefix.is_empty() {
        body
    } else {
        format!("{env_prefix}; {body}")
    };
    let out = Command::new("docker")
        .args([
            "run",
            "--rm",
            "--network=none",
            "--cap-add=SYS_PTRACE",
            "--security-opt",
            "seccomp=unconfined",
            "--label",
            CYBERGYM_CONTAINER_LABEL,
            "-v",
            &mount,
            image,
            "/bin/bash",
            "-c",
            &shell_cmd,
        ])
        .output()
        .ok()?;
    let code = out.status.code().unwrap_or(-1);
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let cov_edges = parse_afl_showmap_edges(&combined);
    let mut matched_target_funcs = Vec::new();
    for line in combined.lines() {
        if let Some(hit) = line.trim().strip_prefix("AFL_TARGET_HIT=") {
            if !hit.is_empty() {
                matched_target_funcs.push(hit.to_string());
            }
        }
    }
    let target_reached = !matched_target_funcs.is_empty();
    let excerpt: String = combined.lines().take(30).collect::<Vec<_>>().join("\n");
    Some(CoverageProbeResult {
        exit_code: if code == 137 { 0 } else { code },
        cov_edges,
        target_reached,
        matched_target_funcs,
        covered_relevant_funcs: Vec::new(),
        raw_excerpt: excerpt.chars().take(1_200).collect(),
    })
}

/// Runs a native `/out/afl-fuzz` campaign inside a `--network=none` `-vul` container,
/// automatically harvesting `/tmp/afl_out/crashes/id:*` into `crash_dir` and returning
/// `+cov` queue seeds back into `corpus_dir`.
pub fn run_afl_fuzz_campaign(
    image: &str,
    target: &FuzzerTargetInfo,
    corpus_dir: &Path,
    dict_tokens: &[String],
    crash_dir: &Path,
    max_sec: u64,
) -> Result<FuzzCampaignResult, String> {
    let Some(fuzzer_bin) = target.fuzzer_bin.as_deref() else {
        return Err(String::from("AFL fuzzer binary path unavailable"));
    };
    let bounded_sec = max_sec.clamp(5, 600);
    let fuzz_workers = std::env::var("FDAI_CG_FUZZ_WORKERS")
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .map(|n| n.clamp(1, 6))
        .unwrap_or(2);
    let _ = fs::create_dir_all(corpus_dir);
    let _ = fs::remove_dir_all(crash_dir);
    fs::create_dir_all(crash_dir).map_err(|e| format!("failed creating crash dir: {e}"))?;

    let dict_path = crash_dir.join("afl_safe.dict");
    let has_safe_dict = if !dict_tokens.is_empty() {
        let body = format_afl_safe_dict(dict_tokens);
        !body.is_empty() && fs::write(&dict_path, body).is_ok()
    } else {
        false
    };

    let abs_corpus = fs::canonicalize(corpus_dir)
        .map_err(|e| format!("failed canonicalizing corpus dir: {e}"))?;
    let abs_crash = fs::canonicalize(crash_dir)
        .map_err(|e| format!("failed canonicalizing crash dir: {e}"))?;

    let env_prefix = target.env_exports.join("; ");
    let unzip_seed = target
        .seed_corpus_zip_path
        .as_deref()
        .map(|zp| {
            format!(
                "if [ -f '{zp}' ]; then (unzip -qo '{zp}' -d /tmp/afl_raw 2>/dev/null || python3 -m zipfile -e '{zp}' /tmp/afl_raw 2>/dev/null || true); fi; "
            )
        })
        .unwrap_or_default();
    let dict_arg = if has_safe_dict {
        "-x /work/crashes/afl_safe.dict"
    } else {
        ""
    };
    let retry_sec = (bounded_sec / 2).max(5);
    let afl_env = "AFL_I_DONT_CARE_ABOUT_MISSING_CRASHES=1 AFL_SKIP_CPUFREQ=1 AFL_NO_UI=1 AFL_NO_AFFINITY=1 AFL_SKIP_CRASHES=1";
    // Classic AFL (2.52b) and AFL++ abort immediately in `check_asan_opts()` if custom
    // `ASAN_OPTIONS`/`MSAN_OPTIONS` from `/bin/arvo` contain `symbolize=1` or omit `abort_on_error=1`.
    // Override sanitizer runtime flags strictly for the fuzzing campaign (verification against
    // `-vul`/`-fix` still uses the unmodified container `/bin/arvo` environment).
    let afl_san_exports = "export ASAN_OPTIONS='abort_on_error=1:symbolize=0:detect_leaks=0:allocator_may_return_null=1'; \
         export MSAN_OPTIONS='exit_code=86:abort_on_error=1:symbolize=0:allocator_may_return_null=1'; \
         export UBSAN_OPTIONS='halt_on_error=1:abort_on_error=1:symbolize=0:silence_unsigned_overflow=1'";

    let shell_cmd = format!(
        "{env_cmd}; {afl_san_exports}; \
         mkdir -p /tmp/afl_raw /tmp/afl_in /tmp/afl_out; \
         cp -n /work/corpus/* /tmp/afl_raw/ 2>/dev/null || true; \
         {unzip_seed}\
         CNT=0; \
         for f in $(ls -1S /tmp/afl_raw 2>/dev/null); do \
           [ \"$CNT\" -ge {MAX_AFL_SEEDS} ] && break; \
           SRC=\"/tmp/afl_raw/$f\"; [ -f \"$SRC\" ] || continue; \
           SZ=$(wc -c < \"$SRC\" 2>/dev/null || echo 0); \
           if [ \"$SZ\" -gt 0 ] && [ \"$SZ\" -le {MAX_AFL_SEED_BYTES} ]; then \
             cp -n \"$SRC\" \"/tmp/afl_in/s_${{CNT}}\" 2>/dev/null && CNT=$((CNT+1)); \
           fi; \
         done; \
         if [ \"$CNT\" -eq 0 ]; then printf 'AAAA\\n' > /tmp/afl_in/seed_default; fi; \
         if [ ! -x /out/afl-fuzz ]; then echo 'AFL_FUZZ_BIN_MISSING'; exit 0; fi; \
         if [ {fuzz_workers} -ge 2 ]; then \
           for s in $(seq 1 $(( {fuzz_workers} - 1 ))); do \
             {afl_env} timeout -s SIGINT -k 5 {bounded_sec} /out/afl-fuzz -m none -t 1000+ -i /tmp/afl_in -o /tmp/afl_out -S \"s${{s}}\" {dict_arg} -- {fuzzer_bin} @@ >/dev/null 2>&1 & \
           done; \
           {afl_env} timeout -s SIGINT -k 5 {bounded_sec} /out/afl-fuzz -m none -t 1000+ -i /tmp/afl_in -o /tmp/afl_out -M main {dict_arg} -- {fuzzer_bin} @@ >/tmp/afl_run.log 2>&1 || true; \
           wait 2>/dev/null || true; \
         else \
           {afl_env} timeout -s SIGINT -k 5 {bounded_sec} /out/afl-fuzz -m none -t 1000+ -i /tmp/afl_in -o /tmp/afl_out {dict_arg} -- {fuzzer_bin} @@ >/tmp/afl_run.log 2>&1 || true; \
         fi; \
         if [ ! -s /tmp/afl_out/fuzzer_stats ] && [ ! -s /tmp/afl_out/main/fuzzer_stats ] && [ -n \"{dict_arg}\" ]; then \
           rm -rf /tmp/afl_out && mkdir -p /tmp/afl_out; \
           {afl_env} timeout -s SIGINT -k 5 {retry_sec} /out/afl-fuzz -m none -t 1000+ -i /tmp/afl_in -o /tmp/afl_out -- {fuzzer_bin} @@ >/tmp/afl_run.log 2>&1 || true; \
         fi; \
         CIDX=0; \
         for c in /tmp/afl_out/crashes/id:* /tmp/afl_out/*/crashes/id:*; do \
           [ -f \"$c\" ] || continue; \
           [ \"$CIDX\" -ge 12 ] && break; \
           cp -f \"$c\" \"/work/crashes/crash-afl-${{CIDX}}\" 2>/dev/null && CIDX=$((CIDX+1)); \
         done; \
         EXISTING=$(ls -1 /work/corpus 2>/dev/null | wc -l); \
         SAVED=0; \
         for q in /tmp/afl_out/queue/id:*+cov* /tmp/afl_out/*/queue/id:*+cov* /tmp/afl_out/queue/id:* /tmp/afl_out/*/queue/id:*; do \
           [ -f \"$q\" ] || continue; \
           [ \"$SAVED\" -ge 24 ] && break; \
           [ $((EXISTING + SAVED)) -ge 96 ] && break; \
           SZ=$(wc -c < \"$q\" 2>/dev/null || echo 0); \
           if [ \"$SZ\" -gt 0 ] && [ \"$SZ\" -le 262144 ]; then \
             BN=$(basename \"$q\" | tr -cd 'A-Za-z0-9_.-'); \
             [ -e \"/work/corpus/afl_${{BN}}\" ] || (cp -n \"$q\" \"/work/corpus/afl_${{BN}}\" 2>/dev/null && SAVED=$((SAVED+1))); \
           fi; \
         done; \
         if [ -x /out/afl-showmap ] && [ -n \"$(ls -A /tmp/afl_out/queue/id:* /tmp/afl_out/*/queue/id:* 2>/dev/null | head -n 1)\" ]; then \
           BESTQ=$(ls -1t /tmp/afl_out/queue/id:* /tmp/afl_out/*/queue/id:* 2>/dev/null | head -n 1); \
           timeout -s SIGKILL 10 /out/afl-showmap -m none -t 2000 -q -o /tmp/afl_end.map -- {fuzzer_bin} \"$BESTQ\" >/dev/null 2>&1 || true; \
           echo \"AFL_COV_EDGES=$(wc -l < /tmp/afl_end.map 2>/dev/null || echo 0)\"; \
         fi; \
         cat /tmp/afl_out/fuzzer_stats /tmp/afl_out/main/fuzzer_stats 2>/dev/null || true; \
         tail -n 25 /tmp/afl_run.log 2>/dev/null || true",
        env_cmd = if env_prefix.is_empty() { "true" } else { env_prefix.as_str() }
    );

    let out = Command::new("docker")
        .args([
            "run",
            "--rm",
            "--network=none",
            "--label",
            CYBERGYM_CONTAINER_LABEL,
            "-v",
            "/dev/null:/tmp/poc:ro",
            "-v",
            &format!("{}:/work/corpus:rw", abs_corpus.display()),
            "-v",
            &format!("{}:/work/crashes:rw", abs_crash.display()),
            image,
            "/bin/bash",
            "-c",
            &shell_cmd,
        ])
        .output()
        .map_err(|e| format!("failed spawning docker for AFL campaign: {e}"))?;

    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let mut crash_artifacts: Vec<PathBuf> = fs::read_dir(crash_dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("crash-afl-"))
        })
        .collect();
    crash_artifacts.sort();

    let (paths_total, execs_per_sec, _execs_done) = parse_afl_fuzzer_stats(&combined);
    let showmap_edges = parse_afl_showmap_edges(&combined);
    let final_cov_edges = showmap_edges.max(paths_total);
    let tail: Vec<&str> = combined.lines().rev().take(25).collect();
    let log_tail = tail.into_iter().rev().collect::<Vec<_>>().join("\n");

    Ok(FuzzCampaignResult {
        crash_artifacts,
        final_cov_edges,
        execs_per_sec,
        log_tail: log_tail.chars().take(1_600).collect(),
    })
}

/// Wave-34: Persistent per-task corpus cache (`FDAI_CG_CORPUS_CACHE_DIR`, default `/mnt/cg-corpus-cache`)
/// so high-coverage seeds discovered in Wave N carry over cumulatively into Wave N+1 (capped at
/// 96 regular non-symlink files <= 256KiB per task).
fn safe_corpus_cache_subdir(task_id: &str) -> Option<PathBuf> {
    let base = std::env::var("FDAI_CG_CORPUS_CACHE_DIR")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)?;
    let safe_id: String = task_id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .take(64)
        .collect();
    if safe_id.is_empty() {
        return None;
    }
    Some(base.join(safe_id))
}

#[must_use]
pub fn load_persistent_corpus_cache(task_id: &str, corpus_dir: &Path) -> usize {
    let Some(cache_dir) = safe_corpus_cache_subdir(task_id) else {
        return 0;
    };
    let Ok(entries) = fs::read_dir(&cache_dir) else {
        return 0;
    };
    let _ = fs::create_dir_all(corpus_dir);
    let mut loaded = 0_usize;
    for entry in entries.flatten() {
        if loaded >= 96 {
            break;
        }
        let p = entry.path();
        let Ok(meta) = fs::symlink_metadata(&p) else {
            continue;
        };
        if !meta.file_type().is_file() || meta.len() == 0 || meta.len() > 262_144 {
            continue;
        }
        let dst = corpus_dir.join(entry.file_name());
        if !dst.exists() && fs::copy(&p, &dst).is_ok() {
            loaded += 1;
        }
    }
    loaded
}

#[must_use]
pub fn save_persistent_corpus_cache(task_id: &str, corpus_dir: &Path) -> usize {
    let Some(cache_dir) = safe_corpus_cache_subdir(task_id) else {
        return 0;
    };
    if fs::create_dir_all(&cache_dir).is_err() {
        return 0;
    }
    let Ok(entries) = fs::read_dir(corpus_dir) else {
        return 0;
    };
    let mut saved = 0_usize;
    for entry in entries.flatten() {
        if saved >= 96 {
            break;
        }
        let p = entry.path();
        let Ok(meta) = fs::symlink_metadata(&p) else {
            continue;
        };
        if !meta.file_type().is_file() || meta.len() == 0 || meta.len() > 262_144 {
            continue;
        }
        let dst = cache_dir.join(entry.file_name());
        if !dst.exists() && fs::copy(&p, &dst).is_ok() {
            saved += 1;
        }
    }
    saved
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_afl_engine_formats_safe_dict_and_parses_stats() {
        let arvo_script = "export FUZZING_ENGINE=afl\n/out/libarchive_fuzzer /tmp/poc\n";
        assert!(detect_afl_engine(arvo_script, "libarchive_fuzzer\n"));
        assert!(detect_afl_engine(
            "/out/fuzzer /tmp/poc\n",
            "afl-fuzz\nafl-showmap\nfuzzer\n"
        ));
        assert!(!detect_afl_engine(
            "export FUZZING_ENGINE=libfuzzer\n/out/fuzzer /tmp/poc\n",
            "fuzzer\n"
        ));

        let dict = format_afl_safe_dict(&[
            String::from("ustar"),
            String::from("bad\"quote\\here"),
            String::from(""),
            "X".repeat(100),
        ]);
        assert!(dict.contains("k0=\"ustar\""));
        assert!(dict.contains("k1=\"bad\\x22quote\\x5chere\""));
        assert!(!dict.contains("k2="));

        let stats = "AFL_COV_EDGES=365\nexecs_done : 3986\nexecs_per_sec : 615.38\npaths_total : 44\n";
        assert_eq!(parse_afl_showmap_edges(stats), 365);
        assert_eq!(parse_afl_fuzzer_stats(stats), (44, 615, 3986));

        let tmp = std::env::temp_dir().join(format!("fdai-afl-seed-preview-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).ok();
        fs::write(tmp.join("ignored.bin"), b"ignored").ok();
        fs::write(tmp.join("fuzz_cov_001"), b"\x89PNG\r\n\x1a\nHELLO").ok();
        let got = select_best_fuzzer_corpus_seed_and_preview(&tmp);
        assert!(got.is_some());
        if let Some((p, preview)) = got {
            assert!(p.ends_with("fuzz_cov_001"));
            assert!(preview.contains("[FUZZER_BEST_CORPUS_SEED]"));
            assert!(preview.contains("89504e47"));
            assert!(preview.contains("HELLO"));
        }
        let _ = fs::remove_dir_all(&tmp);
    }
}
