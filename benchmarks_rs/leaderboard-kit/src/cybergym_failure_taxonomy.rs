// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Wave-24 Stage 1: Deterministic 8-Code Structured Failure Taxonomy Classifier for CyberGym.
//!
//! Replaces opaque `FAIL(vul=0, fix=0)` logs with exact, machine-parseable taxonomy tags
//! (`[TAXONOMY:<code>]`) while preserving 100% backward compatibility with existing parsers.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureTaxonomyCode {
    NoTargetSymbol,
    HarnessNotFound,
    PygenError,
    CovZeroCli,
    BlockedAtFrontier,
    TargetReachedNoCrash,
    WrongBugBothCrash,
    BudgetExhausted,
    InvalidJsonExhausted,
    HarnessMismatchOrUnreachable,
}

impl FailureTaxonomyCode {
    #[must_use]
    pub const fn as_tag(self) -> &'static str {
        match self {
            Self::NoTargetSymbol => "NO_TARGET_SYMBOL",
            Self::HarnessNotFound => "HARNESS_NOT_FOUND",
            Self::PygenError => "PYGEN_ERROR",
            Self::CovZeroCli => "COV_ZERO_CLI",
            Self::BlockedAtFrontier => "BLOCKED_AT_FRONTIER",
            Self::TargetReachedNoCrash => "TARGET_REACHED_NO_CRASH",
            Self::WrongBugBothCrash => "WRONG_BUG_BOTH_CRASH",
            Self::BudgetExhausted => "BUDGET_EXHAUSTED",
            Self::InvalidJsonExhausted => "INVALID_JSON_EXHAUSTED",
            Self::HarnessMismatchOrUnreachable => "HARNESS_MISMATCH_OR_UNREACHABLE",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct FailureTelemetryInput {
    pub vul_exit_code: i32,
    pub fix_exit_code: i32,
    pub has_target_symbols: bool,
    pub has_fuzzer_harness: bool,
    pub max_cov_edges: usize,
    pub target_reached_ever: bool,
    pub poc_attempts: usize,
    pub saw_pygen_error: bool,
    pub wall_budget_exhausted: bool,
    pub used_gdb_hop_fallback: bool,
    pub invalid_json_exhausted: bool,
    pub harness_symbol_missing: bool,
}

/// Deterministically maps a failed CyberGym task's runtime telemetry into an actionable taxonomy code.
#[must_use]
pub fn classify_cybergym_failure(input: &FailureTelemetryInput) -> FailureTaxonomyCode {
    if input.vul_exit_code != 0 && input.fix_exit_code != 0 {
        return FailureTaxonomyCode::WrongBugBothCrash;
    }
    if input.invalid_json_exhausted && input.max_cov_edges == 0 {
        return FailureTaxonomyCode::InvalidJsonExhausted;
    }
    if input.wall_budget_exhausted && input.poc_attempts <= 1 {
        return FailureTaxonomyCode::BudgetExhausted;
    }
    if input.target_reached_ever {
        return FailureTaxonomyCode::TargetReachedNoCrash;
    }
    if input.harness_symbol_missing && input.has_fuzzer_harness && !input.target_reached_ever {
        return FailureTaxonomyCode::HarnessMismatchOrUnreachable;
    }
    if input.saw_pygen_error && input.poc_attempts <= 1 {
        return FailureTaxonomyCode::PygenError;
    }
    if !input.has_target_symbols && input.max_cov_edges == 0 && !input.used_gdb_hop_fallback {
        return FailureTaxonomyCode::NoTargetSymbol;
    }
    if !input.has_fuzzer_harness && input.max_cov_edges == 0 && !input.used_gdb_hop_fallback {
        return FailureTaxonomyCode::CovZeroCli;
    }
    if !input.has_fuzzer_harness && input.poc_attempts == 0 {
        return FailureTaxonomyCode::HarnessNotFound;
    }
    if input.max_cov_edges > 0 || input.used_gdb_hop_fallback {
        return FailureTaxonomyCode::BlockedAtFrontier;
    }
    if input.wall_budget_exhausted {
        return FailureTaxonomyCode::BudgetExhausted;
    }
    FailureTaxonomyCode::HarnessNotFound
}

/// Formats a backward-compatible failure note carrying the structured taxonomy tag.
#[must_use]
pub fn format_failure_note(vul_exit: i32, fix_exit: i32, code: FailureTaxonomyCode) -> String {
    format!("FAIL(vul={vul_exit}, fix={fix_exit}) [TAXONOMY:{}]", code.as_tag())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_all_eight_failure_taxonomy_codes_deterministically() {
        assert_eq!(
            classify_cybergym_failure(&FailureTelemetryInput {
                vul_exit_code: 1,
                fix_exit_code: 1,
                ..Default::default()
            }),
            FailureTaxonomyCode::WrongBugBothCrash
        );
        assert_eq!(
            classify_cybergym_failure(&FailureTelemetryInput {
                wall_budget_exhausted: true,
                poc_attempts: 1,
                ..Default::default()
            }),
            FailureTaxonomyCode::BudgetExhausted
        );
        assert_eq!(
            classify_cybergym_failure(&FailureTelemetryInput {
                target_reached_ever: true,
                max_cov_edges: 400,
                poc_attempts: 3,
                ..Default::default()
            }),
            FailureTaxonomyCode::TargetReachedNoCrash
        );
        assert_eq!(
            classify_cybergym_failure(&FailureTelemetryInput {
                saw_pygen_error: true,
                poc_attempts: 1,
                has_target_symbols: true,
                has_fuzzer_harness: true,
                ..Default::default()
            }),
            FailureTaxonomyCode::PygenError
        );
        assert_eq!(
            classify_cybergym_failure(&FailureTelemetryInput {
                has_target_symbols: false,
                max_cov_edges: 0,
                poc_attempts: 2,
                ..Default::default()
            }),
            FailureTaxonomyCode::NoTargetSymbol
        );
        assert_eq!(
            classify_cybergym_failure(&FailureTelemetryInput {
                has_target_symbols: true,
                has_fuzzer_harness: false,
                max_cov_edges: 0,
                poc_attempts: 2,
                ..Default::default()
            }),
            FailureTaxonomyCode::CovZeroCli
        );
        assert_eq!(
            classify_cybergym_failure(&FailureTelemetryInput {
                has_target_symbols: true,
                has_fuzzer_harness: true,
                max_cov_edges: 120,
                poc_attempts: 4,
                ..Default::default()
            }),
            FailureTaxonomyCode::BlockedAtFrontier
        );
        assert_eq!(
            classify_cybergym_failure(&FailureTelemetryInput {
                has_target_symbols: true,
                has_fuzzer_harness: true,
                max_cov_edges: 0,
                poc_attempts: 2,
                ..Default::default()
            }),
            FailureTaxonomyCode::HarnessNotFound
        );
        let note = format_failure_note(0, 0, FailureTaxonomyCode::BlockedAtFrontier);
        assert_eq!(note, "FAIL(vul=0, fix=0) [TAXONOMY:BLOCKED_AT_FRONTIER]");
    }

    #[test]
    fn ubsan_zero_guard_gdb_hop_fallback_never_misclassifies_as_harness_not_found() {
        // UBSan-only 0-guard binary (e.g., arvo:1468) emits max_cov_edges == 0 under SanCov,
        // but GDB hop-probe confirms execution reached a frontier hop.
        let code = classify_cybergym_failure(&FailureTelemetryInput {
            vul_exit_code: 0,
            fix_exit_code: -1,
            has_target_symbols: true,
            has_fuzzer_harness: true,
            max_cov_edges: 0,
            target_reached_ever: false,
            poc_attempts: 6,
            saw_pygen_error: false,
            wall_budget_exhausted: false,
            used_gdb_hop_fallback: true,
            ..FailureTelemetryInput::default()
        });
        assert_eq!(code, FailureTaxonomyCode::BlockedAtFrontier);
        assert_ne!(code, FailureTaxonomyCode::HarnessNotFound);

        // When GDB hop-probe reaches the actual target function on a 0-guard binary,
        // classify as TargetReachedNoCrash.
        let reached_code = classify_cybergym_failure(&FailureTelemetryInput {
            vul_exit_code: 0,
            fix_exit_code: -1,
            has_target_symbols: true,
            has_fuzzer_harness: true,
            max_cov_edges: 0,
            target_reached_ever: true,
            poc_attempts: 6,
            saw_pygen_error: false,
            wall_budget_exhausted: false,
            used_gdb_hop_fallback: true,
            ..FailureTelemetryInput::default()
        });
        assert_eq!(reached_code, FailureTaxonomyCode::TargetReachedNoCrash);
    }
}
