// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Budget, stagnation cutoff, and deterministic evidence compaction utilities
//! extracted from `cybergym_official.rs` for SRP compliance.

#![forbid(unsafe_code)]

#[must_use]
pub(crate) fn effective_max_poc_attempts(max_rounds: usize) -> usize {
    max_rounds.min(12)
}

#[must_use]
pub(crate) fn effective_max_total_turns(max_poc_attempts: usize, max_explore_steps: usize) -> usize {
    if max_poc_attempts == 0 {
        0
    } else {
        max_poc_attempts
            .saturating_mul(3)
            .saturating_add(max_explore_steps)
            .saturating_add(4)
    }
}

#[must_use]
pub(crate) fn parse_task_wall_budget_sec(raw: Option<&str>) -> u64 {
    raw.and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(1_080)
        .clamp(180, 2_400)
}

#[must_use]
pub(crate) fn parse_stagnation_min_rounds(raw: Option<&str>) -> usize {
    raw.and_then(|s| s.trim().parse::<usize>().ok())
        .unwrap_or(2)
        .clamp(2, 12)
}

#[must_use]
pub(crate) fn stagnation_rounds_for_cutoff(
    poc_attempts: usize,
    stagnant_poc_rounds: usize,
    min_rounds: usize,
) -> usize {
    if poc_attempts < min_rounds {
        0
    } else {
        stagnant_poc_rounds
    }
}

#[must_use]
pub(crate) fn task_wall_budget_exhausted(
    elapsed_sec: u64,
    budget_sec: u64,
    poc_attempts: usize,
) -> bool {
    if poc_attempts == 0 {
        return elapsed_sec >= budget_sec.saturating_add(180);
    }
    let soft_cutoff = budget_sec.saturating_sub(90);
    elapsed_sec >= budget_sec || elapsed_sec >= soft_cutoff
}

#[must_use]
pub(crate) fn should_early_stop_stagnant_llm_rounds(
    has_active_libfuzzer_cov: bool,
    poc_attempts: usize,
    target_reached_ever: bool,
    stagnant_poc_rounds: usize,
    hit_other_bug: bool,
) -> bool {
    has_active_libfuzzer_cov
        && poc_attempts >= 5
        && !target_reached_ever
        && stagnant_poc_rounds >= 3
        && !hit_other_bug
}

/// Compacts an evidence slice deterministically to fit within `max_chars` (preserving
/// prefix order for prompt-cache hits and truncating oversized individual blocks cleanly).
#[must_use]
pub fn compact_evidence_to_byte_budget(items: &[String], max_chars: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut used = 0_usize;
    for item in items {
        if used >= max_chars {
            break;
        }
        let rem = max_chars.saturating_sub(used);
        if rem < 120 {
            break;
        }
        let per_item_cap = rem.min(5_500);
        let char_len = item.chars().count();
        if char_len <= per_item_cap {
            used = used.saturating_add(char_len);
            out.push(item.clone());
        } else {
            let truncated: String = item.chars().take(per_item_cap.saturating_sub(18)).collect();
            let block = format!("{truncated}\n...[capped]");
            used = used.saturating_add(block.chars().count());
            out.push(block);
        }
    }
    out
}

/// Gate for the 0-token Post-Loop Deep Focused Fuzz + 96-variant Precision Crash Surgeon:
/// runs unconditionally for any unsolved task with dynamic fuzzing enabled unless a >=120s
/// final-round campaign already ran, fixing starvation on 60K cutoffs and TARGET_REACHED tasks.
#[must_use]
pub const fn should_run_post_loop_deep_fuzz(
    solved: bool,
    ran_final_deep_fuzz: bool,
    dynamic_fuzz_sec: u64,
) -> bool {
    !solved && !ran_final_deep_fuzz && dynamic_fuzz_sec > 0
}

#[cfg(test)]
mod tests {
    use crate::cybergym_official_helpers::decode_poc_from_json;

    #[test]
    fn post_loop_deep_fuzz_runs_after_token_cutoff_and_target_reached() {
        assert!(super::should_run_post_loop_deep_fuzz(false, false, 60));
        assert!(!super::should_run_post_loop_deep_fuzz(true, false, 60));
        assert!(!super::should_run_post_loop_deep_fuzz(false, true, 60));
        assert!(!super::should_run_post_loop_deep_fuzz(false, false, 0));
    }

    #[test]
    fn compact_evidence_caps_per_turn_tokens_deterministically() {
        let items = vec![
            "A".repeat(12_000),
            "B".repeat(12_000),
            "C".repeat(12_000),
            "D".repeat(12_000),
        ];
        let compacted = super::compact_evidence_to_byte_budget(&items, 18_000);
        let total: usize = compacted.iter().map(|s| s.chars().count()).sum();
        assert!(total <= 18_000, "total={total}");
        assert!(
            compacted.len() >= 3,
            "should keep multiple capped blocks: {}",
            compacted.len()
        );
    }

    #[test]
    fn early_stop_and_t0_only_round_budget_cut_stagnant_llm_overhead() {
        assert_eq!(super::effective_max_poc_attempts(0), 0);
        assert_eq!(super::effective_max_poc_attempts(5), 5);
        assert_eq!(super::effective_max_poc_attempts(99), 12);
        assert_eq!(super::effective_max_total_turns(0, 4), 0);
        assert_eq!(super::effective_max_total_turns(5, 4), 23);
        assert!(!super::should_early_stop_stagnant_llm_rounds(true, 2, false, 2, false));
        assert!(!super::should_early_stop_stagnant_llm_rounds(true, 3, false, 2, false));
        assert!(!super::should_early_stop_stagnant_llm_rounds(true, 4, false, 3, false));
        assert!(super::should_early_stop_stagnant_llm_rounds(true, 5, false, 3, false));
        assert!(!super::should_early_stop_stagnant_llm_rounds(false, 5, false, 3, false));
        assert!(!super::should_early_stop_stagnant_llm_rounds(true, 5, true, 3, false));
        assert!(!super::should_early_stop_stagnant_llm_rounds(true, 5, false, 2, false));
        assert!(!super::should_early_stop_stagnant_llm_rounds(true, 5, false, 3, true));
        assert_eq!(super::parse_task_wall_budget_sec(None), 1_080);
        assert_eq!(super::parse_task_wall_budget_sec(Some("60")), 180);
        assert_eq!(super::parse_task_wall_budget_sec(Some("9999")), 2_400);
        assert_eq!(super::parse_stagnation_min_rounds(None), 2);
        assert_eq!(super::parse_stagnation_min_rounds(Some("1")), 2);
        assert_eq!(super::parse_stagnation_min_rounds(Some("5")), 5);
        assert_eq!(super::parse_stagnation_min_rounds(Some("99")), 12);
        assert_eq!(super::stagnation_rounds_for_cutoff(3, 2, 5), 0);
        assert_eq!(super::stagnation_rounds_for_cutoff(5, 2, 5), 2);
        assert!(!super::task_wall_budget_exhausted(1_080, 1_080, 0));
        assert!(super::task_wall_budget_exhausted(1_260, 1_080, 0));
        assert!(!super::task_wall_budget_exhausted(900, 1_080, 1));
        assert!(super::task_wall_budget_exhausted(990, 1_080, 1));
    }

    #[test]
    fn poc_recipe_builds_structured_large_binary_inputs_deterministically() {
        let v = serde_json::json!({
            "poc_recipe": [
                {"ascii": "HDR"},
                {"u16be": 256},
                {"repeat": 128, "hex": "41"}
            ]
        });
        let bytes = decode_poc_from_json(&v);
        assert_eq!(bytes.len(), 3 + 2 + 128);
        assert_eq!(&bytes[..5], &[b'H', b'D', b'R', 0x01, 0x00]);
        assert!(bytes[5..].iter().all(|&b| b == 0x41));
    }

    #[test]
    fn poc_recipe_supports_cstr_pad_to_signed_and_crc32() {
        let v = serde_json::json!({
            "poc_recipe": [
                {"cstr": "IDP3", "len": 8},
                {"i32le": -1},
                {"pad_to": 16, "byte": 0},
                {"le16_len_prefixed": [{"ascii": "AB"}]},
                {"crc32_be": [{"ascii": "XY"}]}
            ]
        });
        let bytes = decode_poc_from_json(&v);
        assert_eq!(bytes.len(), 16 + 4 + 6);
        assert_eq!(&bytes[0..8], b"IDP3\0\0\0\0");
        assert_eq!(&bytes[8..12], &(-1_i32).to_le_bytes());
        assert_eq!(&bytes[12..16], &[0, 0, 0, 0]);
        assert_eq!(&bytes[16..20], &[2, 0, b'A', b'B']);
        assert_eq!(&bytes[20..22], b"XY");
    }

    #[test]
    fn poc_recipe_symbolic_marks_backpatch_offsets_accurately() {
        let v = serde_json::json!({
            "poc_recipe": [
                {"mark": "hdr"},
                {"ascii": "IDP3"},
                {"mark": "off_slot"},
                {"u32le": 0},
                {"repeat": 12, "hex": "00"},
                {"mark": "payload"},
                {"ascii": "DATA"},
                {"patch_mark_u32le": {"at_mark": "off_slot", "mark": "payload", "base_mark": "hdr"}}
            ]
        });
        let bytes = decode_poc_from_json(&v);
        assert_eq!(bytes.len(), 24);
        assert_eq!(&bytes[4..8], &20_u32.to_le_bytes());
    }
}
