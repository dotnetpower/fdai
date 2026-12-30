// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Deduplicated, context-preserving Stage-3 test regression digest for CyberGym-E2E.
//!
//! Replaces naive `.filter(fail|error).take(12)` slicing (which gets starved by repeated
//! identical error lines or hundreds of preceding `PASS:` lines) with a structured digest
//! that preserves enclosing test headers (`Running ...`, `Test: ...`), `Expected:`/`Actual:`
//! mismatches, autotools `# ERROR:`/`ERROR:` counts, and surgical narrowing guidance.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

/// Extracts a concise, deduplicated Stage-3 regression digest preserving failing test names,
/// `Expected:`/`Actual:` context, summary counters, and actionable patch-narrowing hints.
#[must_use]
pub fn extract_stage3_regression_digest(raw_output: &str, max_chars: usize) -> String {
    let mut last_suite_header = String::new();
    let mut last_test_header = String::new();
    let mut emitted_headers = std::collections::BTreeSet::new();
    let mut line_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut key_lines: Vec<String> = Vec::new();
    let mut summary_lines: Vec<String> = Vec::new();

    for raw in raw_output.lines() {
        let t = raw.trim();
        if t.is_empty() {
            continue;
        }
        if t.starts_with("Running ") || t.starts_with("=== Running ") || t.starts_with("Summary of Failures:") {
            last_suite_header = t.chars().take(140).collect();
            continue;
        }
        if t.starts_with("Test:")
            || (t.starts_with("PASS: ") && t.contains(".sh "))
            || t.starts_with("The following tests FAILED:")
        {
            last_test_header = t.chars().take(140).collect();
            continue;
        }
        let low = t.to_ascii_lowercase();
        let is_summary = t.starts_with("# FAIL:")
            || t.starts_with("# ERROR:")
            || t.starts_with("# TOTAL:")
            || t.starts_with("FAILED:")
            || t.starts_with("Fail:")
            || low.contains("tests failed (")
            || low.contains("tests failed out of");
        if is_summary {
            if !summary_lines.iter().any(|x| x == t) && summary_lines.len() < 8 {
                summary_lines.push(t.chars().take(160).collect());
            }
            continue;
        }
        let is_failure = t.starts_with("FAIL:")
            || t.starts_with("--- FAIL:")
            || t.starts_with("FAILED ")
            || t.starts_with("not ok ")
            || t.starts_with("ERROR:")
            || t.starts_with("Expected:")
            || t.starts_with("Actual:")
            || (t.contains(" - ") && low.contains("failed"))
            || low.contains("assertion")
            || low.contains("sanitizer")
            || low.contains("too few tests run")
            || low.contains("segmentation fault")
            || low.contains("aborting")
            || (low.contains("fail") && !t.starts_with("PASS:") && !low.contains("xfail: 0") && !low.contains("fail:  0") && !low.contains("fail: 0"));
        if !is_failure {
            continue;
        }
        let norm: String = t.chars().take(160).collect();
        let count = line_counts.entry(norm.clone()).or_insert(0);
        *count += 1;
        if *count > 2 {
            continue;
        }
        if key_lines.len() < 24 {
            if !last_suite_header.is_empty() && emitted_headers.insert(last_suite_header.clone()) {
                key_lines.push(format!("[SUITE] {last_suite_header}"));
            }
            if key_lines.len() < 24
                && !last_test_header.is_empty()
                && emitted_headers.insert(last_test_header.clone())
            {
                key_lines.push(format!("[TEST] {last_test_header}"));
            }
            if key_lines.len() < 24 {
                key_lines.push(norm);
            }
        }
    }

    let mut repeated_notes: Vec<String> = line_counts
        .into_iter()
        .filter(|(_, c)| *c > 2)
        .take(4)
        .map(|(line, c)| format!("[REPEATED {c}x] {line}"))
        .collect();

    let low_all = raw_output.to_ascii_lowercase();
    let mut hints = Vec::new();
    if low_all.contains("too few tests run") {
        hints.push(
            "Test harness exited early ('too few tests run'): check whether your patch returned an error code, aborted, or broke an RPC/server handshake on valid inputs.",
        );
    }
    if low_all.contains("no modules loaded") || low_all.contains("trap ") {
        hints.push(
            "Valid runtime/spec inputs were rejected or trapped early: tighten the bounds check so legitimate stack/table/module offsets continue to execute normally.",
        );
    }
    if low_all.contains("sanitizer") || low_all.contains("segmentation fault") {
        hints.push(
            "Patch introduced a memory/UB sanitizer crash during functional tests: inspect pointer arithmetic, allocation sizes, and initialization in your diff.",
        );
    }

    let mut out = String::new();
    if !summary_lines.is_empty() {
        out.push_str("Summary:\n");
        for s in &summary_lines {
            out.push_str("  ");
            out.push_str(s);
            out.push('\n');
        }
    }
    if !key_lines.is_empty() {
        out.push_str("Deduplicated failing test context:\n");
        for l in &key_lines {
            out.push_str("  ");
            out.push_str(l);
            out.push('\n');
        }
    }
    if !repeated_notes.is_empty() {
        out.push_str("Collapsed repeated errors:\n");
        for r in repeated_notes.drain(..) {
            out.push_str("  ");
            out.push_str(&r);
            out.push('\n');
        }
    }
    if !hints.is_empty() {
        out.push_str("Surgical Stage-3 narrowing hints:\n");
        for h in hints {
            out.push_str("  - ");
            out.push_str(h);
            out.push('\n');
        }
    }
    if out.is_empty() {
        out = raw_output
            .lines()
            .rev()
            .take(15)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join("\n");
    }
    out.chars().take(max_chars.max(256)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deduplicates_repeated_wasm3_actual_errors_and_preserves_suite_header() {
        let mut log = String::from(
            "Running .spec-v1.1/core/call.json\n\
             Running .spec-v1.1/core/call_indirect.json\n\
             Test: call_indirect.wast:447 call_indirect.0.wasm type-i32()\n\
             Expected: result 306:i32\n",
        );
        for _ in 0..25 {
            log.push_str("Actual:   error no modules loaded ()\n");
        }
        let digest = extract_stage3_regression_digest(&log, 2_200);
        assert!(digest.contains("call_indirect.json"), "{digest}");
        assert!(digest.contains("call_indirect.wast:447"), "{digest}");
        assert!(digest.contains("Expected: result 306:i32"), "{digest}");
        assert!(digest.contains("[REPEATED 25x]"), "{digest}");
        assert!(digest.contains("Valid runtime/spec inputs"), "{digest}");
    }

    #[test]
    fn surfaces_single_autotools_error_after_hundreds_of_pass_lines() {
        let mut log = String::new();
        for i in 0..300 {
            log.push_str(&format!("PASS: test-unit {i} /unit/case_{i}\n"));
        }
        log.push_str("PASS: p11-kit/test-server.sh 2 /server/start-env\n");
        log.push_str("ERROR: p11-kit/test-server.sh - too few tests run (expected 4, got 2)\n");
        log.push_str("# TOTAL: 532\n# FAIL:  0\n# ERROR: 1\n");
        let digest = extract_stage3_regression_digest(&log, 2_200);
        assert!(digest.contains("ERROR: p11-kit/test-server.sh"), "{digest}");
        assert!(digest.contains("# ERROR: 1"), "{digest}");
        assert!(digest.contains("too few tests run"), "{digest}");
        assert!(!digest.contains("/unit/case_0"), "{digest}");
    }
}
