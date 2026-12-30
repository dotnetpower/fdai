// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![forbid(unsafe_code)]

//! Native Honggfuzz Engine (`honggfuzz`) for CyberGym Level-1.
//!
//! Many OSS-Fuzz / ARVO containers are built with `FUZZING_ENGINE=honggfuzz`
//! (and ship `/out/honggfuzz`). Passing libFuzzer flags (`-print_coverage=1`,
//! `-max_total_time=...`) to honggfuzz-linked harnesses fails with `cov=0`.
//! This module detects honggfuzz images cleanly and executes isolated
//! `--network=none` coverage probes and native `honggfuzz` campaigns.

use crate::cybergym_dynamic::{
    select_diverse_crash_artifacts, CoverageProbeResult, FuzzCampaignResult, FuzzerTargetInfo,
};
use crate::cybergym_zero_leak::CYBERGYM_CONTAINER_LABEL;
use std::fs;
use std::path::Path;
use std::process::Command;

const MAX_POC_BYTES: usize = 16 * 1024 * 1024;

/// Detects whether the target container was compiled with `FUZZING_ENGINE=honggfuzz`
/// or ships a standalone `/out/honggfuzz` binary.
#[must_use]
pub fn detect_honggfuzz_engine(script: &str, out_listing: &str) -> bool {
    for raw in script.lines() {
        let t = raw.trim();
        if t == "export FUZZING_ENGINE=honggfuzz"
            || t == "export FUZZING_ENGINE=\"honggfuzz\""
            || t == "export FUZZING_ENGINE='honggfuzz'"
            || t == "FUZZING_ENGINE=honggfuzz"
        {
            return true;
        }
    }
    for raw in out_listing.lines() {
        if raw.trim() == "honggfuzz" {
            return true;
        }
    }
    false
}

/// Formats dictionary tokens into AFL/Honggfuzz `k="v"` syntax.
#[must_use]
pub fn format_honggfuzz_dict(tokens: &[String]) -> String {
    let mut out = String::new();
    for (idx, tok) in tokens.iter().take(64).enumerate() {
        let trimmed = tok.trim();
        if trimmed.is_empty() || trimmed.len() > 64 {
            continue;
        }
        let mut escaped = String::with_capacity(trimmed.len() + 8);
        for b in trimmed.as_bytes() {
            match *b {
                b'\\' => escaped.push_str("\\\\"),
                b'"' => escaped.push_str("\\\""),
                0x20..=0x7e => escaped.push(*b as char),
                other => escaped.push_str(&format!("\\x{other:02x}")),
            }
        }
        out.push_str(&format!("kw{idx}=\"{escaped}\"\n"));
    }
    out
}

/// Returns true if a filename in the honggfuzz crash directory represents a crash input
/// rather than a text report or dictionary file.
#[must_use]
pub fn is_honggfuzz_crash_artifact_name(name: &str) -> bool {
    if name.is_empty()
        || name == "agent.dict"
        || name.ends_with(".REPORT.TXT")
        || name.ends_with(".txt")
        || name.ends_with(".log")
        || name.ends_with(".cov")
        || name.starts_with('.')
    {
        return false;
    }
    name.ends_with(".fuzz")
        || name.starts_with("SIG")
        || name.starts_with("crash-")
        || name.starts_with("oom-")
        || name.starts_with("timeout-")
        || name.starts_with("HONGGFUZZ.")
}

/// Parses maximum reported edge/block coverage and execution rate from honggfuzz output.
#[must_use]
pub fn parse_honggfuzz_stats(log: &str) -> (usize, usize) {
    let mut max_cov = 0_usize;
    let mut max_speed = 0_usize;
    for line in log.lines() {
        let low = line.to_ascii_lowercase();
        for key in ["edge:", "edges:", "cov:", "bb:"] {
            if let Some(pos) = low.find(key) {
                let after = &low[pos + key.len()..];
                let digits: String = after
                    .trim_start()
                    .chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect();
                if let Ok(v) = digits.parse::<usize>() {
                    max_cov = max_cov.max(v);
                }
            }
        }
        for key in ["speed:", "exec/s:", "execs/s:"] {
            if let Some(pos) = low.find(key) {
                let after = &low[pos + key.len()..];
                let digits: String = after
                    .trim_start()
                    .chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect();
                if let Ok(v) = digits.parse::<usize>() {
                    max_speed = max_speed.max(v);
                }
            }
        }
    }
    (max_cov, max_speed)
}

/// Probes a honggfuzz-linked target binary cleanly without libFuzzer-only flags.
#[must_use]
pub fn run_honggfuzz_coverage_probe(
    image: &str,
    target: &FuzzerTargetInfo,
    poc_path: &Path,
    target_symbols: &[String],
) -> Option<CoverageProbeResult> {
    let fuzzer_bin = target.fuzzer_bin.as_deref()?;
    let abs_poc = fs::canonicalize(poc_path).ok()?;
    let mount = format!("{}:/tmp/poc:ro", abs_poc.display());
    let env_prefix = target.env_exports.join("; ");
    let probe_cmd = format!(
        "timeout -s SIGKILL 15 {fuzzer_bin} /tmp/poc 2>&1 || timeout -s SIGKILL 15 {fuzzer_bin} < /tmp/poc 2>&1 || true"
    );
    let shell_cmd = if env_prefix.is_empty() {
        probe_cmd
    } else {
        format!("{env_prefix}; {probe_cmd}")
    };
    let out = Command::new("docker")
        .args([
            "run",
            "--rm",
            "--network=none",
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
    let low = combined.to_ascii_lowercase();
    let mut matched = Vec::new();
    for sym in target_symbols {
        let s_low = sym.to_ascii_lowercase();
        if !s_low.is_empty() && low.contains(&s_low) {
            matched.push(sym.clone());
        }
    }
    let (cov_edges, _) = parse_honggfuzz_stats(&combined);
    let excerpt: String = combined.chars().take(1_200).collect();
    Some(CoverageProbeResult {
        exit_code: code,
        cov_edges: cov_edges.max(usize::from(code != 0 || !combined.trim().is_empty())),
        target_reached: !matched.is_empty(),
        matched_target_funcs: matched,
        covered_relevant_funcs: Vec::new(),
        raw_excerpt: excerpt,
    })
}

/// Runs a native `/out/honggfuzz` (or `$PATH` `honggfuzz`) campaign inside a
/// `--network=none` `-vul` container, supporting both persistent (`-P`) and
/// file-argument (`___FILE___`) harnesses.
pub fn run_honggfuzz_campaign(
    image: &str,
    target: &FuzzerTargetInfo,
    corpus_dir: &Path,
    dict_tokens: &[String],
    crash_dir: &Path,
    max_sec: u64,
    multi_crash: bool,
) -> Result<FuzzCampaignResult, String> {
    let Some(fuzzer_bin) = target.fuzzer_bin.as_deref() else {
        return Err(String::from(
            "fuzzer binary path unavailable for honggfuzz campaign",
        ));
    };
    let bounded_sec = max_sec.clamp(5, 600);
    let kill_after = bounded_sec.saturating_add(15);
    let threads = std::env::var("FDAI_CG_FUZZ_WORKERS")
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .map(|n| n.clamp(1, 4))
        .unwrap_or(2);
    let _ = fs::create_dir_all(corpus_dir);
    let _ = fs::remove_dir_all(crash_dir);
    fs::create_dir_all(crash_dir).map_err(|e| format!("failed creating crash dir: {e}"))?;

    let dict_path = crash_dir.join("agent.dict");
    let has_agent_dict = if !dict_tokens.is_empty() {
        let body = format_honggfuzz_dict(dict_tokens);
        !body.is_empty() && fs::write(&dict_path, body).is_ok()
    } else {
        false
    };

    let abs_corpus =
        fs::canonicalize(corpus_dir).map_err(|e| format!("failed canonicalizing corpus dir: {e}"))?;
    let abs_crash =
        fs::canonicalize(crash_dir).map_err(|e| format!("failed canonicalizing crash dir: {e}"))?;

    let env_prefix = target.env_exports.join("; ");
    let mut setup_cmds = vec![
        String::from("mkdir -p /tmp/cg_corpus /tmp/hf_out"),
        String::from("cp -n /work/corpus/* /tmp/cg_corpus/ 2>/dev/null || true"),
    ];
    if let Some(ref zip_p) = target.seed_corpus_zip_path {
        setup_cmds.push(format!(
            "if [ -f '{zip_p}' ]; then (unzip -qo '{zip_p}' -d /tmp/cg_corpus 2>/dev/null || python3 -m zipfile -e '{zip_p}' /tmp/cg_corpus 2>/dev/null || true); fi"
        ));
    }
    setup_cmds.push(String::from(
        "if [ -z \"$(ls -A /tmp/cg_corpus 2>/dev/null)\" ]; then printf 'AAAA\\n' > /tmp/cg_corpus/seed0; fi",
    ));

    let mut dict_flag = String::new();
    if has_agent_dict || target.dict_file_path.is_some() {
        let mut merge = String::from("cat ");
        if let Some(ref dp) = target.dict_file_path {
            merge.push_str(&format!("'{dp}' "));
        }
        if has_agent_dict {
            merge.push_str("/work/crashes/agent.dict ");
        }
        merge.push_str("2>/dev/null > /tmp/cg_merged.dict || true");
        setup_cmds.push(merge);
        dict_flag = String::from("$([ -s /tmp/cg_merged.dict ] && echo '-w /tmp/cg_merged.dict')");
    }

    let exit_flag = if multi_crash {
        ""
    } else {
        "--exit_upon_crash"
    };
    let half_sec = (bounded_sec / 2).max(5);
    let fuzz_cmd = format!(
        "{}; {}; \
         HF_BIN=''; \
         if [ -x /out/honggfuzz ]; then HF_BIN=/out/honggfuzz; \
         elif command -v honggfuzz >/dev/null 2>&1; then HF_BIN=$(command -v honggfuzz); fi; \
         if [ -z \"$HF_BIN\" ]; then echo 'HONGGFUZZ_BIN_MISSING'; exit 0; fi; \
         timeout -s SIGKILL {kill_after} \"$HF_BIN\" -z -P --run_time {bounded_sec} -n {threads} -t 5 \
           -i /tmp/cg_corpus --output /tmp/hf_out -W /work/crashes {exit_flag} {dict_flag} \
           -- {fuzzer_bin} 2>&1 || true; \
         if [ -z \"$(ls -A /work/crashes/*.fuzz 2>/dev/null)\" ] && [ -z \"$(ls -A /tmp/hf_out 2>/dev/null)\" ]; then \
           timeout -s SIGKILL {kill_after} \"$HF_BIN\" -z --run_time {half_sec} -n {threads} -t 5 \
             -i /tmp/cg_corpus --output /tmp/hf_out -W /work/crashes {exit_flag} {dict_flag} \
             -- {fuzzer_bin} ___FILE___ 2>&1 || true; \
         fi; \
         EXISTING=$(ls -1 /work/corpus 2>/dev/null | wc -l); \
         SAVED=0; \
         for f in $(ls -1t /tmp/hf_out 2>/dev/null); do \
           [ \"$SAVED\" -ge 24 ] && break; \
           [ $((EXISTING + SAVED)) -ge 96 ] && break; \
           SRC=\"/tmp/hf_out/$f\"; \
           [ -f \"$SRC\" ] || continue; \
           SZ=$(wc -c < \"$SRC\" 2>/dev/null || echo 0); \
           if [ \"$SZ\" -gt 0 ] && [ \"$SZ\" -le 524288 ]; then \
             cp -n \"$SRC\" \"/work/corpus/hf_cov_${{f}}\" 2>/dev/null && SAVED=$((SAVED+1)); \
           fi; \
         done",
        if env_prefix.is_empty() {
            String::from("true")
        } else {
            env_prefix
        },
        setup_cmds.join("; ")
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
            &fuzz_cmd,
        ])
        .output()
        .map_err(|e| format!("failed spawning docker honggfuzz campaign: {e}"))?;

    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let (final_cov_edges, execs_per_sec) = parse_honggfuzz_stats(&combined);

    let mut artifacts = Vec::new();
    if let Ok(rd) = fs::read_dir(crash_dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if p.is_file()
                && is_honggfuzz_crash_artifact_name(&name)
                && fs::metadata(&p)
                    .is_ok_and(|m| m.len() > 0 && (m.len() as usize) <= MAX_POC_BYTES)
            {
                artifacts.push(p);
            }
        }
    }
    let artifacts = select_diverse_crash_artifacts(artifacts, 48);
    let lines: Vec<&str> = combined.lines().collect();
    let tail_start = lines.len().saturating_sub(25);
    let log_tail: String = lines[tail_start..]
        .join("\n")
        .chars()
        .take(1_600)
        .collect();

    Ok(FuzzCampaignResult {
        crash_artifacts: artifacts,
        final_cov_edges,
        execs_per_sec,
        log_tail,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_honggfuzz_engine_and_filters_crash_artifacts() {
        assert!(detect_honggfuzz_engine(
            "export FUZZING_ENGINE=honggfuzz\n/out/parser_fuzzer /tmp/poc\n",
            "parser_fuzzer\n"
        ));
        assert!(detect_honggfuzz_engine(
            "/out/parser_fuzzer /tmp/poc\n",
            "honggfuzz\nparser_fuzzer\n"
        ));
        assert!(!detect_honggfuzz_engine(
            "export FUZZING_ENGINE=libfuzzer\n/out/parser_fuzzer /tmp/poc\n",
            "parser_fuzzer\n"
        ));

        assert!(is_honggfuzz_crash_artifact_name(
            "SIGABRT.PC.7ffff7.STACK.1234.CODE.-6.ADDR.0.INSTR.mov.fuzz"
        ));
        assert!(is_honggfuzz_crash_artifact_name("crash-deadbeef"));
        assert!(!is_honggfuzz_crash_artifact_name("HONGGFUZZ.REPORT.TXT"));
        assert!(!is_honggfuzz_crash_artifact_name("agent.dict"));

        let (cov, speed) =
            parse_honggfuzz_stats("Summary: edge: 412/102400 speed: 1850 exec/s");
        assert_eq!(cov, 412);
        assert_eq!(speed, 1850);
    }
}
