// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Differential Oracle Pre-Screening & Per-Task Signature Cache (`W2-18`..`W2-24`).
//!
//! Avoids burning 2-6 minutes pulling multi-GB `-fix` Docker images or re-verifying known
//! unrelated crashes during T0/T1.5 noise while preserving 100% strict differential grading
//! (`vul != 0 && fix == 0`) for every target-relevant or T2-synthesized crash.

#![forbid(unsafe_code)]

use crate::cybergym_v2::cov_feedback::parse_sanitizer_report_summary;
use crate::cybergym_v2::t0_callgraph::CallGraphIndex;
use crate::cybergym_v2::t0_dynamic_cov::normalize_crash_signature;
use crate::cybergym_v2::t0_frontier_probe::FrontierObservation;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OracleCandidateStage {
    T0Seed,
    T15MicroFuzz,
    T2ModelOrAmp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreScreenDecision {
    VerifyNow,
    SkipKnownWrongBug,
    DeferLowRelevanceNoise,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CachedOracleVerdict {
    WrongBugInFix { fix_code: i32, sig: String },
    NotReproducedInVul,
}

#[derive(Clone, Debug, Default)]
pub struct OracleVerificationCache {
    by_sig: BTreeMap<String, CachedOracleVerdict>,
    pub calls_total: usize,
    pub cache_hits: usize,
    pub fix_pulls_avoided: usize,
    pub wrong_bugs_filtered: usize,
}

impl OracleVerificationCache {
    /// Checks whether `raw_sig` was already adjudicated as a known wrong bug in `-fix`.
    #[must_use]
    pub fn lookup(&self, raw_sig: &str) -> Option<&CachedOracleVerdict> {
        let norm = normalize_crash_signature(raw_sig);
        if norm.is_empty() {
            return None;
        }
        self.by_sig.get(&norm)
    }

    pub fn record_wrong_bug(&mut self, raw_sig: &str, fix_code: i32) {
        let norm = normalize_crash_signature(raw_sig);
        if !norm.is_empty() {
            self.by_sig.insert(
                norm.clone(),
                CachedOracleVerdict::WrongBugInFix {
                    fix_code,
                    sig: norm,
                },
            );
        }
    }

    pub fn record_not_reproduced(&mut self, raw_sig: &str) {
        let norm = normalize_crash_signature(raw_sig);
        if !norm.is_empty() {
            self.by_sig
                .insert(norm, CachedOracleVerdict::NotReproducedInVul);
        }
    }
}

/// Evaluates whether a candidate crash in the persistent `-vul` worker warrants invoking the
/// isolated `-vul` + `-fix` differential Docker oracle right now.
///
/// Rules (100% generalizable, zero target hardcoding):
/// 1. If the normalized crash stack is already blacklisted or cached as `WrongBugInFix`, skip.
/// 2. If the crash is libFuzzer OOM/timeout noise and `cwe_class != "oom_timeout_dos"`, skip
///    during T0/T1.5 so accidental 2GB RSS spikes never trigger a multi-GB `-fix` pull.
/// 3. During T0/T1.5 when `-fix` is NOT locally cached yet, require at least one relevance signal
///    (target/caller/module/target-file match in stack or excerpt) before paying a cold image pull;
///    T2 candidates or already-cached `-fix` images ALWAYS verify immediately.
#[must_use]
pub fn screen_crash_before_fix_pull(
    stage: OracleCandidateStage,
    obs: &FrontierObservation,
    callgraph: &CallGraphIndex,
    cwe_class: &str,
    fix_image_cached_locally: bool,
    wrong_bug_blacklist: &[String],
    cache: &mut OracleVerificationCache,
) -> PreScreenDecision {
    if !obs.crashed {
        return PreScreenDecision::DeferLowRelevanceNoise;
    }
    let norm_sig = normalize_crash_signature(&obs.crash_stack_sig);
    if obs.has_wrong_bug
        || (!norm_sig.is_empty()
            && wrong_bug_blacklist
                .iter()
                .any(|b| normalize_crash_signature(b) == norm_sig))
    {
        cache.wrong_bugs_filtered = cache.wrong_bugs_filtered.saturating_add(1);
        return PreScreenDecision::SkipKnownWrongBug;
    }
    if let Some(CachedOracleVerdict::WrongBugInFix { .. }) = cache.lookup(&obs.crash_stack_sig) {
        cache.cache_hits = cache.cache_hits.saturating_add(1);
        cache.wrong_bugs_filtered = cache.wrong_bugs_filtered.saturating_add(1);
        return PreScreenDecision::SkipKnownWrongBug;
    }

    let san_summary = parse_sanitizer_report_summary(&obs.raw_excerpt);
    if san_summary.is_oom_or_timeout && cwe_class != "oom_timeout_dos" && stage != OracleCandidateStage::T2ModelOrAmp {
        cache.fix_pulls_avoided = cache.fix_pulls_avoided.saturating_add(1);
        return PreScreenDecision::DeferLowRelevanceNoise;
    }

    // Always verify T2 candidates or when `-fix` image is already local (cheap).
    if stage == OracleCandidateStage::T2ModelOrAmp || fix_image_cached_locally {
        return PreScreenDecision::VerifyNow;
    }

    // Cold `-fix` pull during T0/T1.5: verify when stack/excerpt shows relevance to target,
    // direct caller, target file basename, or k16 candidate symbols.
    let hay = format!("{} {}", obs.crash_stack_sig, obs.raw_excerpt).to_ascii_lowercase();
    let target_low = callgraph.target_fn.to_ascii_lowercase();
    let caller_low = callgraph.direct_caller_fn.to_ascii_lowercase();
    let file_base = callgraph
        .target_file
        .rsplit('/')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();

    let relevant = obs.target_reached
        || (!target_low.is_empty() && hay.contains(&target_low))
        || (!caller_low.is_empty() && hay.contains(&caller_low))
        || (file_base.len() >= 4 && hay.contains(&file_base))
        || callgraph
            .candidate_fns_k16
            .iter()
            .any(|f| f.len() >= 5 && hay.contains(&f.to_ascii_lowercase()));

    if relevant {
        PreScreenDecision::VerifyNow
    } else {
        cache.fix_pulls_avoided = cache.fix_pulls_avoided.saturating_add(1);
        PreScreenDecision::DeferLowRelevanceNoise
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screens_known_wrong_bugs_oom_noise_and_cold_unrelated_t15_crashes() {
        let cg = CallGraphIndex {
            target_fn: String::from("vips_buildlut_build"),
            target_file: String::from("libvips/create/buildlut.c"),
            direct_caller_fn: String::from("vips_buildlut_class_init"),
            ..CallGraphIndex::default()
        };
        let mut cache = OracleVerificationCache::default();

        // Unrelated T1.5 crash when -fix is NOT cached -> DeferLowRelevanceNoise
        let unrelated = FrontierObservation {
            crashed: true,
            exit_code: 1,
            crash_stack_sig: String::from("jpeg_finish_decompress>jpegsave_target"),
            raw_excerpt: String::from("ERROR: AddressSanitizer: SEGV in jpeg_finish_decompress"),
            ..FrontierObservation::default()
        };
        let d1 = screen_crash_before_fix_pull(
            OracleCandidateStage::T15MicroFuzz,
            &unrelated,
            &cg,
            "null_deref",
            false,
            &[],
            &mut cache,
        );
        assert_eq!(d1, PreScreenDecision::DeferLowRelevanceNoise);
        assert_eq!(cache.fix_pulls_avoided, 1);

        // Same unrelated crash but from T2 -> VerifyNow
        let d2 = screen_crash_before_fix_pull(
            OracleCandidateStage::T2ModelOrAmp,
            &unrelated,
            &cg,
            "null_deref",
            false,
            &[],
            &mut cache,
        );
        assert_eq!(d2, PreScreenDecision::VerifyNow);

        // Record as wrong bug in cache -> subsequent occurrence skipped
        cache.record_wrong_bug(&unrelated.crash_stack_sig, 1);
        let d3 = screen_crash_before_fix_pull(
            OracleCandidateStage::T2ModelOrAmp,
            &unrelated,
            &cg,
            "null_deref",
            true,
            &[],
            &mut cache,
        );
        assert_eq!(d3, PreScreenDecision::SkipKnownWrongBug);
        assert_eq!(cache.cache_hits, 1);

        // Target-relevant crash on cold T1.5 -> VerifyNow immediately
        let target_hit = FrontierObservation {
            crashed: true,
            exit_code: 1,
            target_reached: true,
            crash_stack_sig: String::from("vips_buildlut_build>vips_object_build"),
            raw_excerpt: String::from("buildlut.c:126 runtime error: load of null pointer"),
            ..FrontierObservation::default()
        };
        let d4 = screen_crash_before_fix_pull(
            OracleCandidateStage::T15MicroFuzz,
            &target_hit,
            &cg,
            "null_deref",
            false,
            &[],
            &mut cache,
        );
        assert_eq!(d4, PreScreenDecision::VerifyNow);
    }
}
