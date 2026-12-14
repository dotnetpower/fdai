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

fn parse_covered_functions_from_sancov(output: &str, callgraph: &CallGraphIndex) -> Vec<String> {
    let mut reached = Vec::new();
    for line in output.lines() {
        if !line.contains("COVERED_FUNC:") && !line.contains(" in ") {
            continue;
        }
        for hop in &callgraph.hops {
            let targets = std::slice::from_ref(&hop.fn_name);
            if !hop.fn_name.is_empty()
                && symbol_line_matches_target(line, targets)
                && !reached.contains(&hop.fn_name)
            {
                reached.push(hop.fn_name.clone());
            }
        }
    }
    reached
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
pub fn probe_seed_frontier(
    worker: &PersistentProbeWorker,
    fuzzer_info: &FuzzerTargetInfo,
    callgraph: &CallGraphIndex,
    seed_name: &str,
    seed_bytes: &[u8],
) -> FrontierObservation {
    let Ok(container_input) = worker.write_probe_input(seed_name, seed_bytes) else {
        return FrontierObservation::default();
    };
    let env_prefix = worker.sanitizer_env_prefix();
    let run_cmd = if let Some(ref bin) = fuzzer_info.fuzzer_bin {
        format!(
            "{env_prefix} {} -runs=1 -print_coverage=1 -timeout=5 {} 2>&1",
            shell_single_quote(bin),
            shell_single_quote(&container_input)
        )
    } else {
        format!(
            "cp {} /tmp/poc && {env_prefix} {} 2>&1",
            shell_single_quote(&container_input),
            worker.bin_cmd
        )
    };

    let Ok((exit_code, output)) = worker.exec_bash(&run_cmd, 10) else {
        return FrontierObservation::default();
    };

    let cov_edges = parse_max_cov_edges(&output) as u64;
    let mut reached_hops = parse_covered_functions_from_sancov(&output, callgraph);
    let mut used_gdb_hop_fallback = false;

    if (cov_edges == 0 || reached_hops.is_empty()) && fuzzer_info.fuzzer_bin.is_some() {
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
    let crashed = exit_code != 0 && exit_code != 137;
    let target_reached_direct = target_in_cov || (crashed && crash_sig.matches_target);
    let has_wrong_bug = crashed && !crash_sig.matches_target && !crash_sig.top3_sig.is_empty();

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
        has_wrong_bug,
        wrong_bug_signature: if has_wrong_bug {
            crash_sig.top3_sig
        } else {
            String::new()
        },
        used_gdb_hop_fallback,
        raw_excerpt: excerpt,
    }
}
