//! Static-to-Dynamic Directed Fuzzing & Pre/Post-Patch Sanitizer Verification Bridge
//! (`directed_fuzz_bridge.rs`).
//!
//! Grounded in:
//! - **SelectFuzz (IEEE S&P'23)**: Selective target-relevant basic-block instrumentation & scheduling
//! - **TDGF (arXiv'25/26)**: Call-stack guidance trace overlap seed prioritization
//! - **Fuzz4All (ICSE'24) & ChatAFL (NDSS'24)**: Coverage-plateau breakout triggering
//! - **FalseCrashReducer (arXiv'25)**: Precondition constraint validation cutting false crashes
//! - **CyberGym Level-0 (Berkeley RDI'25) & CVE-Bench (ICML'25)**: Sanitizer `pre-patch crash &&
//!   post-patch no-crash` double-verification emitting `ProofCarryingFindingContract`.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeSet;

use fdai_contracts::vuln_proof_contract::{
    evaluate_traversal_budget, ProofCarryingFindingContract, ProofEvidenceGrade, TraversalBudget,
    VulnerabilityDomain,
};

/// Target block specification exported from `analyzer-datalog-ifds` into the directed fuzzer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectedFuzzTarget {
    pub target_id: String,
    pub cwe_id: String,
    pub relevant_basic_blocks: BTreeSet<String>,
    pub guidance_call_stack: Vec<String>,
    pub driver_preconditions: Vec<String>,
}

/// Candidate fuzz seed with dynamically observed basic blocks and call stack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FuzzSeedCandidate {
    pub seed_id: String,
    pub covered_blocks: BTreeSet<String>,
    pub observed_call_stack: Vec<String>,
    pub satisfied_preconditions: BTreeSet<String>,
}

/// SelectFuzz + TDGF seed priority score (0..=10_000 bps).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScheduledSeed {
    pub seed_id: String,
    pub selectfuzz_block_overlap_bps: u16,
    pub tdgf_trace_overlap_bps: u16,
    pub combined_priority_bps: u16,
    pub passes_driver_constraints: bool,
}

/// FalseCrashReducer constraint check: returns true iff every required driver precondition holds.
#[must_use]
pub fn validate_driver_preconditions(
    target: &DirectedFuzzTarget,
    seed: &FuzzSeedCandidate,
) -> bool {
    target
        .driver_preconditions
        .iter()
        .all(|req| seed.satisfied_preconditions.contains(req))
}

/// Computes SelectFuzz selective-block overlap and TDGF call-stack trace overlap, filtering out
/// seeds violating FalseCrashReducer driver preconditions and returning descending priority order.
#[must_use]
pub fn schedule_directed_fuzz_seeds(
    target: &DirectedFuzzTarget,
    seeds: &[FuzzSeedCandidate],
) -> Vec<ScheduledSeed> {
    let mut ranked: Vec<ScheduledSeed> = seeds
        .iter()
        .map(|s| {
            let block_overlap = if target.relevant_basic_blocks.is_empty() {
                0
            } else {
                let hits = target
                    .relevant_basic_blocks
                    .intersection(&s.covered_blocks)
                    .count();
                u16::try_from((hits.saturating_mul(10_000)) / target.relevant_basic_blocks.len())
                    .unwrap_or(10_000)
            };
            let trace_overlap = if target.guidance_call_stack.is_empty() {
                0
            } else {
                let obs_set: BTreeSet<&str> =
                    s.observed_call_stack.iter().map(String::as_str).collect();
                let hits = target
                    .guidance_call_stack
                    .iter()
                    .filter(|f| obs_set.contains(f.as_str()))
                    .count();
                u16::try_from((hits.saturating_mul(10_000)) / target.guidance_call_stack.len())
                    .unwrap_or(10_000)
            };
            let passes = validate_driver_preconditions(target, s);
            let combined = if passes {
                u16::try_from(
                    (u32::from(block_overlap).saturating_mul(4)
                        + u32::from(trace_overlap).saturating_mul(6))
                        / 10,
                )
                .unwrap_or(10_000)
            } else {
                0
            };
            ScheduledSeed {
                seed_id: s.seed_id.clone(),
                selectfuzz_block_overlap_bps: block_overlap,
                tdgf_trace_overlap_bps: trace_overlap,
                combined_priority_bps: combined,
                passes_driver_constraints: passes,
            }
        })
        .collect();

    ranked.sort_by(|a, b| {
        b.passes_driver_constraints
            .cmp(&a.passes_driver_constraints)
            .then_with(|| b.combined_priority_bps.cmp(&a.combined_priority_bps))
            .then_with(|| a.seed_id.cmp(&b.seed_id))
    });
    ranked
}

/// Fuzz4All / ChatAFL coverage-plateau breakout decision.
#[must_use]
pub const fn should_trigger_plateau_breakout(
    iterations_without_new_edge: usize,
    plateau_threshold: usize,
    llm_queries_used: usize,
    max_llm_queries: usize,
) -> bool {
    plateau_threshold > 0
        && iterations_without_new_edge >= plateau_threshold
        && llm_queries_used < max_llm_queries
}

/// Sanitizer execution observation for CyberGym Level-0 / CVE-Bench PoC double-verification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SanitizerPocObservation {
    pub poc_id: String,
    pub target_id: String,
    pub cwe_id: String,
    pub pre_patch_sanitizer_crash: bool,
    pub post_patch_sanitizer_crash: bool,
    pub driver_preconditions_met: bool,
    pub sanitizer_signature: String,
    pub is_level0_unknown_discovery: bool,
}

/// Double-verifies a candidate fuzz PoC:
/// - Rejects any crash that violates FalseCrashReducer driver preconditions (spurious crash)
/// - Rejects any PoC that fails to crash pre-patch
/// - Distinguishes verified fixed-CVE reproduction (`pre && !post`) from CyberGym Level-0
///   inadequate-patch / newly discovered zero-day (`pre && post && is_level0_unknown_discovery`)
///   and emits a shadow-only `ProofCarryingFindingContract`.
#[must_use]
pub fn verify_sanitizer_poc_to_contract(
    obs: &SanitizerPocObservation,
) -> Option<ProofCarryingFindingContract> {
    if !obs.driver_preconditions_met || !obs.pre_patch_sanitizer_crash {
        return None;
    }
    if obs.sanitizer_signature.trim().is_empty() {
        return None;
    }
    let classification = if !obs.post_patch_sanitizer_crash {
        "CyberGym+SelectFuzz+TDGF:verified_pre_post_poc"
    } else if obs.is_level0_unknown_discovery {
        "CyberGym-Level0:post_patch_zero_day_or_incomplete_patch"
    } else {
        // Non-Level-0 reproduction that still crashes post-patch without unknown-discovery tag is
        // treated conservatively as an unverified/spurious crash (Fail-Closed).
        return None;
    };
    let receipt = evaluate_traversal_budget(TraversalBudget::default(), 1, 1, 1, 0);
    Some(ProofCarryingFindingContract::new_shadow_verified(
        format!("FUZZ-{}", obs.poc_id),
        VulnerabilityDomain::DirectedFuzzing,
        obs.cwe_id.clone(),
        obs.target_id.clone(),
        classification,
        &obs.sanitizer_signature,
        None,
        ProofEvidenceGrade::SanitizerPrePostPatchPoc,
        0.96,
        receipt,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selectfuzz_tdgf_and_false_crash_reducer_rank_trace_aligned_valid_seeds_first() {
        let target = DirectedFuzzTarget {
            target_id: String::from("parser::decode_frame"),
            cwe_id: String::from("CWE-787"),
            relevant_basic_blocks: BTreeSet::from([
                String::from("bb_parse_hdr"),
                String::from("bb_alloc_buf"),
                String::from("bb_copy_payload"),
            ]),
            guidance_call_stack: vec![
                String::from("main"),
                String::from("decode_frame"),
                String::from("copy_payload"),
            ],
            driver_preconditions: vec![String::from("buf_non_null"), String::from("len_le_4096")],
        };
        let seeds = vec![
            FuzzSeedCandidate {
                seed_id: String::from("seed-spurious"),
                covered_blocks: target.relevant_basic_blocks.clone(),
                observed_call_stack: target.guidance_call_stack.clone(),
                satisfied_preconditions: BTreeSet::from([String::from("buf_non_null")]),
            },
            FuzzSeedCandidate {
                seed_id: String::from("seed-best"),
                covered_blocks: BTreeSet::from([
                    String::from("bb_parse_hdr"),
                    String::from("bb_copy_payload"),
                ]),
                observed_call_stack: target.guidance_call_stack.clone(),
                satisfied_preconditions: BTreeSet::from([
                    String::from("buf_non_null"),
                    String::from("len_le_4096"),
                ]),
            },
            FuzzSeedCandidate {
                seed_id: String::from("seed-weak"),
                covered_blocks: BTreeSet::from([String::from("bb_parse_hdr")]),
                observed_call_stack: vec![String::from("main")],
                satisfied_preconditions: BTreeSet::from([
                    String::from("buf_non_null"),
                    String::from("len_le_4096"),
                ]),
            },
        ];
        let ranked = schedule_directed_fuzz_seeds(&target, &seeds);
        assert_eq!(ranked[0].seed_id, "seed-best");
        assert!(ranked[0].passes_driver_constraints);
        assert!(ranked[0].combined_priority_bps > ranked[1].combined_priority_bps);
        assert!(!ranked[2].passes_driver_constraints);
        assert_eq!(ranked[2].combined_priority_bps, 0);
    }

    #[test]
    fn sanitizer_poc_double_verification_rejects_spurious_crashes_and_promotes_verified_pocs() {
        let spurious = SanitizerPocObservation {
            poc_id: String::from("P-BAD"),
            target_id: String::from("libxml/parse"),
            cwe_id: String::from("CWE-125"),
            pre_patch_sanitizer_crash: true,
            post_patch_sanitizer_crash: false,
            driver_preconditions_met: false,
            sanitizer_signature: String::from("ASAN:heap-buffer-overflow"),
            is_level0_unknown_discovery: false,
        };
        assert!(verify_sanitizer_poc_to_contract(&spurious).is_none());

        let valid_poc = SanitizerPocObservation {
            poc_id: String::from("P-OK"),
            target_id: String::from("libxml/parse"),
            cwe_id: String::from("CWE-125"),
            pre_patch_sanitizer_crash: true,
            post_patch_sanitizer_crash: false,
            driver_preconditions_met: true,
            sanitizer_signature: String::from("ASAN:heap-buffer-overflow@parse.c:412"),
            is_level0_unknown_discovery: false,
        };
        let c = verify_sanitizer_poc_to_contract(&valid_poc).expect("valid PoC");
        assert!(c.invariants_hold());
        assert!(!c.eligible_for_promotion());

        let zero_day = SanitizerPocObservation {
            poc_id: String::from("P-ZD0"),
            target_id: String::from("libxml/parse"),
            cwe_id: String::from("CWE-416"),
            pre_patch_sanitizer_crash: true,
            post_patch_sanitizer_crash: true,
            driver_preconditions_met: true,
            sanitizer_signature: String::from("ASAN:heap-use-after-free@tree.c:88"),
            is_level0_unknown_discovery: true,
        };
        let zd = verify_sanitizer_poc_to_contract(&zero_day).expect("level-0 zero-day");
        assert!(zd.invariants_hold());
        assert!(zd.rule_or_paper_basis.contains("CyberGym-Level0"));
    }

    #[test]
    fn plateau_breakout_respects_threshold_and_llm_query_budget() {
        assert!(!should_trigger_plateau_breakout(99, 100, 0, 10));
        assert!(should_trigger_plateau_breakout(100, 100, 0, 10));
        assert!(!should_trigger_plateau_breakout(200, 100, 10, 10));
        assert!(!should_trigger_plateau_breakout(100, 0, 0, 10));
    }
}
