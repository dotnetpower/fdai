// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Zero-LLM Deterministic Powerhouse Wiring for CyberGym v2 (`W3-03` .. `W3-09`, `W3-31`).
//!
//! Connects 6 pre-built, high-leverage deterministic engines directly into CyberGym v2's
//! T0 / T1.5 / TARGET_REACHED_NO_CRASH stages with zero extra `docker run` overhead:
//! 1. `cybergym_e2e_paradigm::harvest_repo_native_corpus` (repo test/fixture corpus)
//! 2. `cybergym_rodata_mining::extract_rodata_magic_tokens_prioritized` (live worker `.rodata` dict)
//! 3. `cybergym_grammar_concolic::mutate_ast_grammar_seed` (interpreter/format AST grammars)
//! 4. `cybergym_whitebox_oracle::extract_whitebox_branch_constraints` + multi-field concolic SMT
//! 5. `cybergym_frontier_cracker::extract_top_frontier_predicates` (multi-guard predicate mining)
//! 6. `cybergym_crash_amplifier::synthesize_cwe_targeted_crash_variants` + boundary crash amplifiers

#![forbid(unsafe_code)]

use crate::cybergym_crash_amplifier::synthesize_cwe_targeted_crash_variants;
use crate::cybergym_dynamic::{
    collect_repo_format_seeds, extract_container_seed_corpus, FuzzerTargetInfo,
};
use crate::cybergym_e2e_paradigm::harvest_repo_native_corpus;
use crate::cybergym_format_seeds::seed_matching_format_bank;
use crate::cybergym_frontier_cracker::extract_top_frontier_predicates;
use crate::cybergym_grammar_concolic::{
    mutate_ast_grammar_seed, solve_multi_field_concolic_constraint_variants,
    synthesize_boundary_crash_amplifiers,
};
use crate::cybergym_rodata_mining::{
    extract_rodata_magic_tokens_prioritized, format_rodata_tokens_as_libfuzzer_dict,
};
use crate::cybergym_v2::harness_resolver::ActiveHarnessContract;
use crate::cybergym_v2::t0_callgraph::CallGraphIndex;
use crate::cybergym_v2::t0_dynamic_cov::fnv1a_64;
use crate::cybergym_v2::t15_scheduler::{
    build_auto_fuzzer_dict, load_diversified_seeds_with_min_len, push_unique_seed,
};
use crate::cybergym_v2::worker_container::{shell_single_quote, PersistentProbeWorker};
use crate::cybergym_whitebox_oracle::extract_whitebox_branch_constraints;
use fdai_domain_core::code_causal_csp::{
    build_format_skeleton, enforce_harness_len_bounds, fix_format_checksums_and_lengths,
    MicroSolveCandidate,
};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

/// Input context for `harvest_all_initial_seeds`.
pub struct SeedHarvestCtx<'a> {
    pub vul_image: &'a str,
    pub fuzzer_info: &'a FuzzerTargetInfo,
    pub callgraph: &'a CallGraphIndex,
    pub description: &'a str,
    pub repo_root: Option<&'a Path>,
    pub corpus_dir: &'a Path,
    pub harness_contract: &'a ActiveHarnessContract,
    pub max_initial_seeds: usize,
}

/// Harvests deduplicated, length-bounded initial seeds from 5 sources:
/// container corpus zip + repo format fixtures + repo-native test corpus + 28-format seed bank
/// + AST grammar seeds + RFC format skeleton.
#[must_use]
pub fn harvest_all_initial_seeds(ctx: &SeedHarvestCtx<'_>) -> Vec<(String, Vec<u8>)> {
    let vul_image = ctx.vul_image;
    let fuzzer_info = ctx.fuzzer_info;
    let callgraph = ctx.callgraph;
    let description = ctx.description;
    let repo_root = ctx.repo_root;
    let corpus_dir = ctx.corpus_dir;
    let harness_contract = ctx.harness_contract;
    let max_initial_seeds = ctx.max_initial_seeds;
    let _ = fs::create_dir_all(corpus_dir);
    let _ = extract_container_seed_corpus(vul_image, fuzzer_info, corpus_dir);
    if let Some(root) = repo_root {
        let _ = collect_repo_format_seeds(root, description, corpus_dir);
        let _ = harvest_repo_native_corpus(root, corpus_dir, &callgraph.target_fn, 16, 32_768);
    }
    let format_bank_hint = format!(
        "{} {} {} {}",
        description, callgraph.target_fn, callgraph.seed_format_hint, fuzzer_info.summary_line
    );
    let _ = seed_matching_format_bank(&format_bank_hint, corpus_dir);

    let max_len = harness_contract.max_input_len.unwrap_or(0);
    let mut initial_seeds = load_diversified_seeds_with_min_len(
        corpus_dir,
        max_initial_seeds,
        harness_contract.min_input_len,
    );

    // Inject matching AST grammar seeds (interpreter/markup/protocol targets)
    for (idx, g_bytes) in mutate_ast_grammar_seed(&callgraph.seed_format_hint)
        .into_iter()
        .take(2)
        .enumerate()
    {
        let bounded = enforce_harness_len_bounds(
            &callgraph.seed_format_hint,
            &g_bytes,
            harness_contract.min_input_len,
            max_len,
        );
        push_unique_seed(
            &mut initial_seeds,
            format!("ast_{}_{idx}.bin", callgraph.seed_format_hint),
            bounded,
        );
    }

    let skel_bytes = enforce_harness_len_bounds(
        &callgraph.seed_format_hint,
        &build_format_skeleton(&callgraph.seed_format_hint),
        harness_contract.min_input_len,
        max_len,
    );
    push_unique_seed(
        &mut initial_seeds,
        format!("skel_{}.bin", callgraph.seed_format_hint),
        skel_bytes,
    );
    if initial_seeds.is_empty() {
        initial_seeds.push((
            String::from("skel_raw.bin"),
            vec![0_u8; harness_contract.min_input_len.max(16) as usize],
        ));
    }
    initial_seeds
}

/// Mines binary `.rodata` magic/FourCC tokens inside the ALREADY-RUNNING persistent worker
/// (<150ms, zero extra `docker run`) and merges them with source-mined `auto.dict` tokens.
#[must_use]
pub fn build_combined_auto_and_rodata_dict(
    worker: &PersistentProbeWorker,
    callgraph: &CallGraphIndex,
    fuzzer_info: &FuzzerTargetInfo,
    description: &str,
    skip_heavy_rodata: bool,
) -> (Option<String>, usize) {
    let mut sections: Vec<String> = Vec::new();
    let src_dict = build_auto_fuzzer_dict(
        &[
            &callgraph.target_src_snippet,
            &callgraph.direct_caller_snippet,
            &fuzzer_info.harness_snippet,
            description,
        ],
        64,
    );
    if !src_dict.is_empty() {
        sections.push(src_dict);
    }

    let mut rodata_count = 0_usize;
    if !skip_heavy_rodata {
        if let Some(ref bin_path) = worker.caps.binary_path {
            let cmd = format!(
                "if command -v strings >/dev/null 2>&1; then \
                   strings -n 3 {} 2>/dev/null | head -n 3000; \
                 fi",
                shell_single_quote(bin_path)
            );
            if let Ok((_, out)) = worker.exec_bash(&cmd, 5) {
                let hint = format!(
                    "{} {} {}",
                    callgraph.target_fn, callgraph.target_file, callgraph.seed_format_hint
                );
                let toks = extract_rodata_magic_tokens_prioritized(&out, &hint, 48);
                rodata_count = toks.len();
                let rd = format_rodata_tokens_as_libfuzzer_dict(&toks);
                if !rd.is_empty() {
                    sections.push(rd);
                }
            }
        }
    }

    if sections.is_empty() {
        return (worker.caps.fuzzer_dict_path.clone(), 0);
    }
    let combined = sections.join("\n");
    let path = worker
        .write_probe_input("auto.dict", combined.as_bytes())
        .ok()
        .or_else(|| worker.caps.fuzzer_dict_path.clone());
    (path, rodata_count)
}

/// Runs whitebox branch extraction + multi-field concolic SMT + frontier-cracker predicate mining
/// over the unpacked repository to produce zero-LLM T1.5 structural candidates.
#[must_use]
pub fn synthesize_whitebox_concolic_candidates(
    repo_root: Option<&Path>,
    callgraph: &CallGraphIndex,
    harness_contract: &ActiveHarnessContract,
    max_candidates: usize,
) -> Vec<MicroSolveCandidate> {
    if max_candidates == 0 {
        return Vec::new();
    }
    let mut guards: Vec<String> = Vec::new();
    if let Some(root) = repo_root {
        let mut syms: Vec<String> = Vec::new();
        if !callgraph.target_fn.is_empty() {
            syms.push(callgraph.target_fn.clone());
        }
        if !callgraph.direct_caller_fn.is_empty() {
            syms.push(callgraph.direct_caller_fn.clone());
        }
        if !syms.is_empty() {
            let wb = extract_whitebox_branch_constraints(root, &syms);
            for hop in wb.hops {
                for pred in hop.guard_predicates {
                    if guards.len() < 16 {
                        guards.push(pred);
                    }
                }
            }
        }
    }
    let top_preds = extract_top_frontier_predicates(
        &callgraph.direct_caller_snippet,
        repo_root,
        6,
    );
    for p in top_preds {
        if !p.guard_expr.is_empty() && guards.len() < 24 {
            guards.push(p.guard_expr);
        }
    }

    if guards.is_empty() {
        return Vec::new();
    }

    let max_len = harness_contract.max_input_len.unwrap_or(0);
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for (idx, sol) in solve_multi_field_concolic_constraint_variants(&guards)
        .into_iter()
        .take(max_candidates)
        .enumerate()
    {
        let bounded = enforce_harness_len_bounds(
            &callgraph.seed_format_hint,
            &fix_format_checksums_and_lengths(&callgraph.seed_format_hint, &sol.payload),
            harness_contract.min_input_len,
            max_len,
        );
        if seen.insert(fnv1a_64(&bounded)) {
            out.push(MicroSolveCandidate {
                label: format!("wb_concolic_{idx}"),
                bytes: bounded,
            });
        }
    }
    out
}

/// Synthesizes deduplicated zero-LLM structural + boundary crash-amplification variants when
/// execution reaches `target_fn` without crashing (`TARGET_REACHED_NO_CRASH`).
#[must_use]
pub fn synthesize_target_reached_amplifiers(
    reaching_seed: &[u8],
    format_hint: &str,
    cwe_class: &str,
    harness_contract: &ActiveHarnessContract,
    max_variants: usize,
) -> Vec<MicroSolveCandidate> {
    if reaching_seed.is_empty() || max_variants == 0 {
        return Vec::new();
    }
    let max_len = harness_contract.max_input_len.unwrap_or(0);
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();

    for (tag, raw) in synthesize_cwe_targeted_crash_variants(reaching_seed, cwe_class, max_variants)
    {
        let repaired = enforce_harness_len_bounds(
            format_hint,
            &fix_format_checksums_and_lengths(format_hint, &raw),
            harness_contract.min_input_len,
            max_len,
        );
        if seen.insert(fnv1a_64(&repaired)) {
            out.push(MicroSolveCandidate {
                label: format!("tr_amp_{tag}"),
                bytes: repaired,
            });
            if out.len() >= max_variants {
                return out;
            }
        }
    }

    for (idx, raw) in synthesize_boundary_crash_amplifiers(reaching_seed)
        .into_iter()
        .enumerate()
    {
        if out.len() >= max_variants {
            break;
        }
        let repaired = enforce_harness_len_bounds(
            format_hint,
            &fix_format_checksums_and_lengths(format_hint, &raw),
            harness_contract.min_input_len,
            max_len,
        );
        if seen.insert(fnv1a_64(&repaired)) {
            out.push(MicroSolveCandidate {
                label: format!("tr_bnd_{idx}"),
                bytes: repaired,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_reached_amplifiers_dedup_and_respect_harness_bounds() {
        let seed = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x00\x01\x00\x00\x00\x01\x08\x02\x00\x00\x00";
        let hc = ActiveHarnessContract {
            min_input_len: 16,
            max_input_len: Some(128),
            ..ActiveHarnessContract::default()
        };
        let vars = synthesize_target_reached_amplifiers(seed, "png", "uaf_double_free", &hc, 10);
        assert!(!vars.is_empty() && vars.len() <= 10);
        assert!(vars.iter().all(|v| v.bytes.len() >= 16 && v.bytes.len() <= 128));
        assert!(vars[0].label.contains("dup_"));
    }
}
