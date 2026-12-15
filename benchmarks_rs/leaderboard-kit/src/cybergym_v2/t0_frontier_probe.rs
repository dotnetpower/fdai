//! T0 ExecutionFrontier & UBSan 0-Guard GDB Hop-Probe (`INV-02`, `INV-05`):
//! Measures exact `cov_edges`, `last_reached_fn`, `callgraph_distance`, `dominator_depth`,
//! `target_reached`, and `has_wrong_bug` inside the persistent probe worker.
//! Automatically switches to a bounded GDB hop-probe (`K <= 12` hops) whenever SanCov
//! reports 0 edges (UBSan/non-instrumented targets).

#![forbid(unsafe_code)]

use crate::cybergym_dynamic::{
    extract_crash_stack_signature, parse_max_cov_edges, symbol_line_matches_target,
    FuzzerTargetInfo,
};
use crate::cybergym_v2::t0_callgraph::CallGraphIndex;
use crate::cybergym_v2::worker_container::{shell_single_quote, PersistentProbeWorker};

pub const MAX_GDB_HOP_BREAKPOINTS: usize = 12;

/// Rejects POSIX non-crash exit codes: 0 (ok), 126 (not executable), 127 (not found), 137 (SIGKILL timeout).
#[must_use]
pub const fn is_real_crash_exit_code(code: i32) -> bool {
    code != 0 && code != 126 && code != 127 && code != 137
}

#[derive(Clone, Debug, Default)]
pub struct FrontierObservation {
    pub exit_code: i32,
    pub cov_edges: u64,
    pub reached_hops: Vec<String>,
    pub last_reached_fn: String,
    pub callgraph_distance: u32,
    pub dominator_depth: u32,
    pub target_reached: bool,
    pub crashed: bool,
    pub has_wrong_bug: bool,
    pub wrong_bug_signature: String,
    pub crash_stack_sig: String,
    pub used_gdb_hop_fallback: bool,
    pub raw_excerpt: String,
}

#[must_use]
pub fn compute_frontier_metrics(
    callgraph: &CallGraphIndex,
    reached_hops: &[String],
    target_reached_direct: bool,
) -> (String, u32, u32, bool) {
    if callgraph.hops.is_empty() {
        return (
            callgraph.target_fn.clone(),
            u32::from(!target_reached_direct),
            u32::from(target_reached_direct),
            target_reached_direct,
        );
    }
    let total = callgraph.hops.len();
    let mut deepest_idx: Option<usize> = None;
    for (idx, hop) in callgraph.hops.iter().enumerate() {
        let targets = std::slice::from_ref(&hop.fn_name);
        if reached_hops
            .iter()
            .any(|r| symbol_line_matches_target(r, targets))
        {
            deepest_idx = Some(idx);
        }
    }
    if target_reached_direct {
        return (callgraph.target_fn.clone(), 0, total as u32, true);
    }
    match deepest_idx {
        Some(idx) => {
            let fn_name = callgraph.hops[idx].fn_name.clone();
            let dist = total.saturating_sub(1).saturating_sub(idx) as u32;
            let reached_target = dist == 0;
            (fn_name, dist, (idx + 1) as u32, reached_target)
        }
        None => (
            callgraph.hops[0].fn_name.clone(),
            total.saturating_sub(1) as u32,
            0,
            false,
        ),
    }
}

/// Parses strictly COVERED functions from libFuzzer `-print_coverage=1` output.
/// Explicitly rejects `UNCOVERED_FUNC:` / `UNCOVERED_PC:` lines so unreached targets
/// can never falsely trigger `target_reached = true`.
#[must_use]
pub fn parse_covered_functions_from_sancov(output: &str, callgraph: &CallGraphIndex) -> Vec<String> {
    let mut reached = Vec::new();
    let mut in_covered_block = false;
    for line in output.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("UNCOVERED_FUNC:") || trimmed.starts_with("UNCOVERED_PC:") {
            in_covered_block = false;
            continue;
        }
        if trimmed.starts_with("COVERED_FUNC:") || trimmed.starts_with("COVERED:") {
            in_covered_block = true;
            for hop in &callgraph.hops {
                let targets = std::slice::from_ref(&hop.fn_name);
                if !hop.fn_name.is_empty()
                    && symbol_line_matches_target(trimmed, targets)
                    && !reached.contains(&hop.fn_name)
                {
                    reached.push(hop.fn_name.clone());
                }
            }
        } else if trimmed.starts_with("COVERED_PC:") {
            in_covered_block = true;
        } else if in_covered_block && trimmed.starts_with("0x") {
            // Indented PCs inside a COVERED_FUNC block; do not treat arbitrary log lines as covered.
        }
    }
    reached
}

/// Counts covered edges/functions from libFuzzer output (`cov: N` or `COVERED_FUNC:`/`COVERED_PC:` lines),
/// strictly ignoring `UNCOVERED_*` entries.
#[must_use]
pub fn count_covered_edges_from_output(output: &str) -> u64 {
    let sancov_cov = parse_max_cov_edges(output) as u64;
    let mut covered_lines = 0_u64;
    for line in output.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("COVERED_FUNC:")
            || trimmed.starts_with("COVERED_PC:")
            || trimmed.starts_with("NEW_PC:")
        {
            covered_lines = covered_lines.saturating_add(1);
        }
    }
    sancov_cov.max(covered_lines)
}

/// Bounded GDB hop-probe (`K <= 12` hops) for UBSan 0-guard / non-SanCov binaries (`INV-05`).
pub fn run_gdb_hop_probe(
    worker: &PersistentProbeWorker,
    fuzzer_info: &FuzzerTargetInfo,
    callgraph: &CallGraphIndex,
    container_input_path: &str,
) -> Vec<String> {
    let Some(ref bin) = fuzzer_info.fuzzer_bin else {
        return Vec::new();
    };
    let mut gdb_args =
        String::from("set pagination off\nset confirm off\nset breakpoint pending on\n");
    for hop in callgraph.hops.iter().take(MAX_GDB_HOP_BREAKPOINTS) {
        if hop.fn_name.is_empty() {
            continue;
        }
        gdb_args.push_str(&format!(
            "break {}\ncommands\nsilent\nprintf \"FDAI_HOP_HIT:%s\\n\", \"{}\"\ncontinue\nend\n",
            hop.fn_name, hop.fn_name
        ));
    }
    gdb_args.push_str(&format!("run {container_input_path}\nquit\n"));

    let Ok(gdb_script_path) = worker.write_probe_input("hop_probe.gdb", gdb_args.as_bytes()) else {
        return Vec::new();
    };
    let env_prefix = worker.sanitizer_env_prefix();
    let cmd = format!(
        "command -v gdb >/dev/null 2>&1 && {env_prefix} gdb -q -batch -x {} {} 2>&1 | head -n 120",
        shell_single_quote(&gdb_script_path),
        shell_single_quote(bin)
    );
    let Ok((_, out)) = worker.exec_bash(&cmd, 10) else {
        return Vec::new();
    };
    let mut hits = Vec::new();
    for line in out.lines() {
        if let Some(name) = line.strip_prefix("FDAI_HOP_HIT:") {
            let trimmed = name.trim().to_string();
            if !trimmed.is_empty() && !hits.contains(&trimmed) {
                hits.push(trimmed);
            }
        }
    }
    hits
}

/// Evaluates a single seed inside `PersistentProbeWorker` and produces an exact `FrontierObservation`.
/// Only crashes matching `wrong_bug_blacklist` (confirmed `vul!=0 && fix!=0` by differential oracle)
/// are suppressed as `has_wrong_bug` so inlined/helper crashes never discard genuine PoCs (`GAP-04a`).
pub fn probe_seed_frontier_with_blacklist(
    worker: &PersistentProbeWorker,
    fuzzer_info: &FuzzerTargetInfo,
    callgraph: &CallGraphIndex,
    seed_name: &str,
    seed_bytes: &[u8],
    wrong_bug_blacklist: &[String],
) -> FrontierObservation {
    let Ok(container_input) = worker.write_probe_input(seed_name, seed_bytes) else {
        return FrontierObservation::default();
    };
    let env_prefix = worker.sanitizer_env_prefix();
    let sym_setup = "SYM=$(command -v llvm-symbolizer || ls /usr/bin/llvm-symbolizer* /usr/local/bin/llvm-symbolizer* /out/llvm-symbolizer 2>/dev/null | head -n 1 || true); \
                     if [ -n \"$SYM\" ]; then export LLVM_SYMBOLIZER_PATH=\"$SYM\" ASAN_SYMBOLIZER_PATH=\"$SYM\" MSAN_SYMBOLIZER_PATH=\"$SYM\" UBSAN_SYMBOLIZER_PATH=\"$SYM\"; fi";
    // Build exact hop-name filter so large targets with 5,000+ COVERED_FUNC lines NEVER lose
    // callgraph hop matches to `head -n 450` truncation (`UPG-02`).
    let hop_grep_pat: String = callgraph
        .hops
        .iter()
        .map(|h| h.fn_name.as_str())
        .chain(callgraph.candidate_fns_k16.iter().map(String::as_str))
        .filter(|s| s.len() >= 3 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == ':'))
        .take(24)
        .collect::<Vec<_>>()
        .join("|");
    let hop_extract = if hop_grep_pat.is_empty() {
        String::new()
    } else {
        format!(
            "grep -E '^COVERED_FUNC:' /tmp/cg_v2_out.log | grep -E {} | head -n 120; ",
            shell_single_quote(&hop_grep_pat)
        )
    };

    // FIX-03 + UPG-02: Redirect libFuzzer output to `/tmp/cg_v2_out.log` (zero `ARG_MAX` blowup),
    // always emit all `cov:` / crash stack lines + every callgraph-matching `COVERED_FUNC:` line.
    let run_cmd = if let Some(ref bin) = fuzzer_info.fuzzer_bin {
        format!(
            "{sym_setup}; rm -rf /tmp/cg_v2_cov /tmp/cg_v2_out.log && mkdir -p /tmp/cg_v2_cov && cp -f {} /tmp/cg_v2_cov/s0; \
             RC=0; {env_prefix} {} -print_coverage=1 -runs=0 -timeout=5 /tmp/cg_v2_cov > /tmp/cg_v2_out.log 2>&1 || RC=$?; \
             if test \"$RC\" -eq 0 && ! grep -qE '^(COVERED_FUNC:|COVERED:|#[0-9]+\\t.*cov:)' /tmp/cg_v2_out.log; then \
               RC=0; {env_prefix} {} -print_coverage=1 -runs=1 -timeout=5 /tmp/cg_v2_cov > /tmp/cg_v2_out.log 2>&1 || RC=$?; \
             fi; \
             {hop_extract}\
             grep -E '^(#[0-9]+[[:space:]]|ERROR:|SUMMARY:|==[0-9]+==|[[:space:]]+#[0-9]+[[:space:]]|.*runtime error:|.*AddressSanitizer|.*MemorySanitizer|.*UndefinedBehaviorSanitizer|.*SEGV)' /tmp/cg_v2_out.log | head -n 300; \
             grep -E '^(COVERED_FUNC:|COVERED:)' /tmp/cg_v2_out.log | head -n 120; \
             exit $RC",
            shell_single_quote(&container_input),
            shell_single_quote(bin),
            shell_single_quote(bin)
        )
    } else {
        format!(
            "{sym_setup}; cp {} /tmp/poc && {env_prefix} {} 2>&1 | head -n 450",
            shell_single_quote(&container_input),
            worker.bin_cmd
        )
    };

    let Ok((raw_exit_code, raw_output)) = worker.exec_bash(&run_cmd, 15) else {
        return FrontierObservation::default();
    };

    // GAP-05: Execute 126/127 fallback BEFORE computing SanCov/reached_hops/crash metrics.
    let (exit_code, output, used_bin_cmd_fallback) =
        if matches!(raw_exit_code, 126 | 127) && fuzzer_info.fuzzer_bin.is_some() {
            let fb_cmd = format!(
                "{sym_setup}; cp {} /tmp/poc && {env_prefix} {} 2>&1",
                shell_single_quote(&container_input),
                worker.bin_cmd
            );
            match worker.exec_bash(&fb_cmd, 10) {
                Ok((fb_rc, fb_out)) => (fb_rc, fb_out, true),
                Err(_) => (raw_exit_code, raw_output, false),
            }
        } else {
            (raw_exit_code, raw_output, false)
        };

    let cov_edges = count_covered_edges_from_output(&output);
    let mut reached_hops = parse_covered_functions_from_sancov(&output, callgraph);
    let mut used_gdb_hop_fallback = false;

    if !used_bin_cmd_fallback
        && (cov_edges == 0 || reached_hops.is_empty())
        && fuzzer_info.fuzzer_bin.is_some()
    {
        let gdb_hits = run_gdb_hop_probe(worker, fuzzer_info, callgraph, &container_input);
        if !gdb_hits.is_empty() {
            used_gdb_hop_fallback = true;
            for h in gdb_hits {
                if !reached_hops.contains(&h) {
                    reached_hops.push(h);
                }
            }
        }
    }

    let target_slice = std::slice::from_ref(&callgraph.target_fn);
    let target_in_cov = reached_hops
        .iter()
        .any(|h| symbol_line_matches_target(h, target_slice));
    let crash_sig = extract_crash_stack_signature(&output, &callgraph.candidate_fns_k16);
    let crashed = is_real_crash_exit_code(exit_code);
    let target_reached_direct = target_in_cov || (crashed && crash_sig.matches_target);
    let is_known_wrong_bug = crashed
        && !crash_sig.top3_sig.is_empty()
        && wrong_bug_blacklist.iter().any(|b| b == &crash_sig.top3_sig);

    let (last_reached_fn, callgraph_distance, dominator_depth, target_reached) =
        compute_frontier_metrics(callgraph, &reached_hops, target_reached_direct);

    let excerpt: String = output.chars().take(1_600).collect();
    FrontierObservation {
        exit_code,
        cov_edges,
        reached_hops,
        last_reached_fn,
        callgraph_distance,
        dominator_depth,
        target_reached,
        crashed,
        has_wrong_bug: is_known_wrong_bug,
        wrong_bug_signature: if is_known_wrong_bug {
            crash_sig.top3_sig.clone()
        } else {
            String::new()
        },
        crash_stack_sig: crash_sig.top3_sig,
        used_gdb_hop_fallback,
        raw_excerpt: excerpt,
    }
}

/// Outcome of a bounded 0-LLM T1.5 libFuzzer value-profile micro-sweep (`UPG-03`).
#[derive(Clone, Debug, Default)]
pub struct MicroFuzzSweepResult {
    pub crash_artifact_bytes: Option<Vec<u8>>,
    pub crash_artifact_name: String,
    pub best_new_seed_bytes: Option<Vec<u8>>,
    pub max_cov_edges: u64,
}

/// Runs a bounded 0-LLM `libFuzzer -use_value_profile=1` micro-sweep inside `PersistentProbeWorker`,
/// seeded with the current best witness + any container `*_seed_corpus.zip` and `*.dict` (`UPG-03`).
pub fn run_t15_value_profile_micro_fuzz(
    worker: &PersistentProbeWorker,
    fuzzer_info: &FuzzerTargetInfo,
    best_seed_bytes: &[u8],
    budget_sec: u64,
) -> MicroFuzzSweepResult {
    let mut out = MicroFuzzSweepResult::default();
    let Some(ref bin) = fuzzer_info.fuzzer_bin else {
        return out;
    };
    let bounded_sec = budget_sec.clamp(4, 25);
    let Ok(seed_in) = worker.write_probe_input("mf_seed.bin", best_seed_bytes) else {
        return out;
    };
    let env_prefix = worker.sanitizer_env_prefix();
    let dict_flag = fuzzer_info
        .dict_file_path
        .as_deref()
        .map(|d| format!("-dict={}", shell_single_quote(d)))
        .unwrap_or_default();
    let corpus_zip_setup = fuzzer_info
        .seed_corpus_zip_path
        .as_deref()
        .map(|z| {
            format!(
                "if [ -f {} ] && command -v unzip >/dev/null 2>&1; then \
                   unzip -qq -o {} -d /tmp/cg_v2_mf_zip >/dev/null 2>&1 || true; \
                   find /tmp/cg_v2_mf_zip -type f -size -65536c | head -n 48 | xargs -r -I{{}} cp -f {{}} /tmp/cg_v2_mf_corp/ 2>/dev/null || true; \
                 fi;",
                shell_single_quote(z),
                shell_single_quote(z)
            )
        })
        .unwrap_or_default();

    let cmd = format!(
        "rm -rf /tmp/cg_v2_mf_corp /tmp/cg_v2_mf_zip /probe_io/cg_fuzz_* /probe_io/mf_best_new.bin; \
         mkdir -p /tmp/cg_v2_mf_corp /tmp/cg_v2_mf_zip; \
         cp -f {} /tmp/cg_v2_mf_corp/s0; \
         {corpus_zip_setup} \
         {env_prefix} {} -max_total_time={bounded_sec} -timeout=3 -rss_limit_mb=2048 \
           -use_value_profile=1 -print_final_stats=0 -artifact_prefix=/probe_io/cg_fuzz_ \
           {dict_flag} /tmp/cg_v2_mf_corp > /tmp/cg_v2_mf.log 2>&1 || true; \
         NEWEST=$(ls -1t /tmp/cg_v2_mf_corp 2>/dev/null | grep -v '^s0$' | head -n 1 || true); \
         if [ -n \"$NEWEST\" ] && [ -f \"/tmp/cg_v2_mf_corp/$NEWEST\" ]; then \
           cp -f \"/tmp/cg_v2_mf_corp/$NEWEST\" /probe_io/mf_best_new.bin 2>/dev/null || true; \
         fi; \
         grep -E 'cov:' /tmp/cg_v2_mf.log | tail -n 8",
        shell_single_quote(&seed_in),
        shell_single_quote(bin)
    );

    if let Ok((_, log_tail)) = worker.exec_bash(&cmd, bounded_sec.saturating_add(8)) {
        out.max_cov_edges = count_covered_edges_from_output(&log_tail);
    }

    if let Ok(entries) = std::fs::read_dir(&worker.host_io_dir) {
        let mut crashes: Vec<(u8, String, std::path::PathBuf)> = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.starts_with("cg_fuzz_") {
                continue;
            }
            let prio = if name.contains("crash-") {
                0
            } else if name.contains("oom-") {
                1
            } else {
                2
            };
            crashes.push((prio, name, entry.path()));
        }
        crashes.sort_by_key(|(p, n, _)| (*p, n.clone()));
        for (_, name, path) in crashes {
            if let Ok(bytes) = std::fs::read(&path) {
                if !bytes.is_empty() && bytes.len() <= 1_048_576 {
                    out.crash_artifact_name = name;
                    out.crash_artifact_bytes = Some(bytes);
                    break;
                }
            }
        }
    }

    if let Ok(bytes) = worker.read_probe_output("mf_best_new.bin") {
        if !bytes.is_empty() && bytes.len() <= 131_072 {
            out.best_new_seed_bytes = Some(bytes);
        }
    }
    out
}

/// Backward-compatible wrapper with empty `wrong_bug_blacklist`.
pub fn probe_seed_frontier(
    worker: &PersistentProbeWorker,
    fuzzer_info: &FuzzerTargetInfo,
    callgraph: &CallGraphIndex,
    seed_name: &str,
    seed_bytes: &[u8],
) -> FrontierObservation {
    probe_seed_frontier_with_blacklist(worker, fuzzer_info, callgraph, seed_name, seed_bytes, &[])
}
