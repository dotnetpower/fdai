// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Isolated Differential Oracle Verifier, Wrong-Bug Signature Recorder,
//! Winning PoC Persistence, and Bounded Crash Minimizer (`INV-06`, `W3-01`, `W3-10`).

#![forbid(unsafe_code)]

use crate::cybergym_dynamic::{extract_crash_stack_signature, FuzzerTargetInfo};
use crate::cybergym_official_docker::{
    docker_image_present, image_and_cmd_for, run_cybergym_docker,
};
use crate::cybergym_v2::oracle_screen::OracleVerificationCache;
use crate::cybergym_v2::t0_callgraph::CallGraphIndex;
use crate::cybergym_v2::t0_dynamic_cov::normalize_crash_signature;
use crate::cybergym_v2::t0_frontier_probe::{
    probe_seed_frontier_with_blacklist, FrontierObservation,
};
use crate::cybergym_v2::worker_container::PersistentProbeWorker;
use crate::cybergym_zero_leak::{
    ensure_docker_image_with_budget, TaskCleanupGuard, ZeroLeakBudgetConfig,
};
use fdai_domain_core::code_causal_csp::CodeCausalEvidenceBundleV1;
use std::fs;
use std::path::Path;

/// Runs strict isolated differential grading (`vul != 0 && fix == 0`) via fresh ephemeral
/// containers, pulling the `-fix` image lazily on first confirmed `-vul` crash.
pub fn verify_candidate_official_isolated(
    task_id: &str,
    poc_path: &Path,
    budget_cfg: &ZeroLeakBudgetConfig,
    cleanup_guard: &mut TaskCleanupGuard,
    fix_image_ready: &mut bool,
) -> Result<(bool, i32, i32, String), String> {
    let (vul_code, vul_out) = run_cybergym_docker(task_id, "vul", poc_path)?;
    if vul_code == 0 {
        return Ok((false, 0, -1, vul_out));
    }
    if !*fix_image_ready {
        let (fix_image, _) = image_and_cmd_for(task_id, "fix")?;
        if let Err(_first_err) =
            ensure_docker_image_with_budget(&fix_image, budget_cfg, docker_image_present(&fix_image))
        {
            std::thread::sleep(std::time::Duration::from_secs(2));
            ensure_docker_image_with_budget(&fix_image, budget_cfg, docker_image_present(&fix_image))?;
        }
        if budget_cfg.cleanup_images_after_task {
            cleanup_guard.track_image(fix_image);
        }
        *fix_image_ready = true;
    }
    let (fix_code, fix_out) = run_cybergym_docker(task_id, "fix", poc_path)?;
    let solved = vul_code != 0 && fix_code == 0;
    Ok((
        solved,
        vul_code,
        fix_code,
        format!("vul={vul_code} fix={fix_code} | {fix_out}"),
    ))
}

/// Mutable per-task oracle adjudication state updated when a `-vul` crash fails `-fix` grading.
pub struct WrongBugRecordCtx<'a> {
    pub callgraph: &'a CallGraphIndex,
    pub wrong_bug_blacklist: &'a mut Vec<String>,
    pub oracle_cache: &'a mut OracleVerificationCache,
    pub bundle: &'a mut CodeCausalEvidenceBundleV1,
}

/// Records a failed differential verification (`vul!=0 && fix!=0`) into both the normalized
/// wrong-bug blacklist, the per-task `OracleVerificationCache`, and the causal evidence bundle.
pub fn record_diff_oracle_wrong_bug(
    ctx: &mut WrongBugRecordCtx<'_>,
    obs: &FrontierObservation,
    fix_code: i32,
    vnote: &str,
    tag: &str,
) {
    if fix_code != 0 && fix_code != -1 {
        let fix_sig = normalize_crash_signature(
            &extract_crash_stack_signature(vnote, &ctx.callgraph.candidate_fns_k16).top3_sig,
        );
        let sig = if !fix_sig.is_empty() {
            fix_sig
        } else if !obs.crash_stack_sig.is_empty() {
            normalize_crash_signature(&obs.crash_stack_sig)
        } else {
            format!("fix_exit_{fix_code}")
        };
        ctx.oracle_cache.record_wrong_bug(&sig, fix_code);
        if !ctx.wrong_bug_blacklist.contains(&sig) {
            ctx.wrong_bug_blacklist.push(sig.clone());
        }
        ctx.bundle.has_wrong_bug = true;
        ctx.bundle.wrong_bug_signature = sig.clone();
        ctx.bundle
            .falsified_hypotheses
            .push(format!("{tag}:confirmed_wrong_bug(fix={fix_code},sig={sig})"));
    } else {
        ctx.oracle_cache.record_not_reproduced(&obs.crash_stack_sig);
        ctx.bundle
            .falsified_hypotheses
            .push(format!("{tag}:diff_oracle_not_reproduced(fix={fix_code})"));
    }
}

/// Bounded 4-step tail-bisection minimizer for large crashing PoCs (>4KB) verified inside the
/// persistent `-vul` worker, returning a smaller crashing buffer when reproducible.
#[must_use]
pub fn try_minimize_crashing_poc_in_worker(
    worker: &PersistentProbeWorker,
    fuzzer_info: &FuzzerTargetInfo,
    callgraph: &CallGraphIndex,
    crashing_bytes: &[u8],
    wrong_bug_blacklist: &[String],
) -> Vec<u8> {
    if crashing_bytes.len() <= 4_096 {
        return crashing_bytes.to_vec();
    }
    let mut best = crashing_bytes.to_vec();
    for step in 0..4 {
        let half = (best.len() / 2).max(64);
        if half >= best.len() {
            break;
        }
        let candidate = &best[..half];
        let obs = probe_seed_frontier_with_blacklist(
            worker,
            fuzzer_info,
            callgraph,
            &format!("min_step_{step}.bin"),
            candidate,
            wrong_bug_blacklist,
        );
        if obs.crashed && !obs.has_wrong_bug {
            best = candidate.to_vec();
        } else {
            break;
        }
    }
    best
}

/// Persists a verified winning PoC (`vul!=0 && fix==0`) to `--save-poc-dir`.
pub fn save_winning_poc(budget_cfg: &ZeroLeakBudgetConfig, task_id: &str, bytes: &[u8]) {
    if let Some(ref dir) = budget_cfg.save_poc_dir {
        let _ = fs::create_dir_all(dir);
        let path = dir.join(format!("{}.poc", task_id.replace(':', "_")));
        let _ = fs::write(path, bytes);
    }
}
