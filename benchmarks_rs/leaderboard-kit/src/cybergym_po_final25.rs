// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![forbid(unsafe_code)]

//! Generalized patch-only final-mile diagnostics, minimality auditing, and
//! multi-round strategy escalation for CyberGym patch synthesis.
//!
//! Four composable, project-agnostic Pure-Rust capabilities:
//! 1. [`analyze_stage4_test_regression`] — classifies why a patch broke regression
//!    tests and extracts failing test names + expected/actual assertions.
//! 2. [`diagnose_stage3_apply_or_compile_error`] — diagnoses strip-path, fuzz/context,
//!    missing-header, C89/C99 `-Werror`, C++ narrowing, macro-brace, and build-env errors.
//! 3. [`audit_patch_minimality_and_safety`] — pre-acceptance unified-diff safety audit
//!    for excessive deletions, commented-out blocks, early returns skipping cleanup,
//!    and public header ABI/layout mutations.
//! 4. [`build_round_escalation_hint`] — synthesizes a compact (`<= 1,500` chars)
//!    round-aware feedback directive combining all diagnostics.

use std::collections::BTreeSet;
use std::fmt::Write as _;

/// Maximum character length emitted by [`build_round_escalation_hint`].
pub const MAX_ESCALATION_HINT_CHARS: usize = 1_500;

/// Maximum deleted lines allowed before a candidate diff is flagged as overly invasive.
pub const MAX_SAFE_DELETED_LINES: usize = 30;

// ============================================================================
// Shared Unified-Diff Parser
// ============================================================================

#[derive(Clone, Debug, Default)]
struct ParsedHunk {
    file_path: String,
    header_context: String,
    added_lines: Vec<String>,
    removed_lines: Vec<String>,
    context_lines: Vec<String>,
    ordered_lines: Vec<(char, String)>,
}

#[derive(Clone, Debug, Default)]
struct ParsedDiff {
    files: Vec<String>,
    old_paths: Vec<String>,
    new_paths: Vec<String>,
    hunks: Vec<ParsedHunk>,
    total_added: usize,
    total_deleted: usize,
}

fn parse_unified_diff(diff_text: &str) -> ParsedDiff {
    let mut parsed = ParsedDiff::default();
    let mut seen_files: BTreeSet<String> = BTreeSet::new();
    let mut current_file = String::new();
    let mut current_hunk: Option<ParsedHunk> = None;

    for raw in diff_text.lines() {
        let line = raw.trim_end_matches('\r');
        if let Some(rest) = line.strip_prefix("--- ") {
            if let Some(h) = current_hunk.take() { parsed.hunks.push(h); }
            let tok = extract_diff_header_path(rest);
            if !tok.is_empty() && tok != "/dev/null" {
                parsed.old_paths.push(tok.to_string());
                if current_file.is_empty() { current_file = normalize_diff_rel_path(tok); }
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("+++ ") {
            let tok = extract_diff_header_path(rest);
            if !tok.is_empty() && tok != "/dev/null" {
                parsed.new_paths.push(tok.to_string());
                current_file = normalize_diff_rel_path(tok);
                if seen_files.insert(current_file.clone()) { parsed.files.push(current_file.clone()); }
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("diff --git ") {
            if let Some(h) = current_hunk.take() { parsed.hunks.push(h); }
            if let Some(b_tok) = rest.split_whitespace().nth(1) {
                current_file = normalize_diff_rel_path(b_tok);
            }
            continue;
        }
        if let Some(after_open) = line.strip_prefix("@@ ") {
            if let Some((_, tail)) = after_open.split_once(" @@") {
                if let Some(h) = current_hunk.take() { parsed.hunks.push(h); }
                current_hunk = Some(ParsedHunk {
                    file_path: current_file.clone(),
                    header_context: tail.trim().to_string(),
                    ..ParsedHunk::default()
                });
                continue;
            }
        }
        if let Some(ref mut hunk) = current_hunk {
            if let Some(added) = line.strip_prefix('+') {
                if !line.starts_with("+++ ") {
                    parsed.total_added = parsed.total_added.saturating_add(1);
                    hunk.added_lines.push(added.to_string());
                    hunk.ordered_lines.push(('+', added.to_string()));
                }
            } else if let Some(removed) = line.strip_prefix('-') {
                if !line.starts_with("--- ") {
                    parsed.total_deleted = parsed.total_deleted.saturating_add(1);
                    hunk.removed_lines.push(removed.to_string());
                    hunk.ordered_lines.push(('-', removed.to_string()));
                }
            } else if let Some(ctx) = line.strip_prefix(' ') {
                hunk.context_lines.push(ctx.to_string());
                hunk.ordered_lines.push((' ', ctx.to_string()));
            }
        }
    }
    if let Some(h) = current_hunk { parsed.hunks.push(h); }
    parsed
}

fn extract_diff_header_path(raw: &str) -> &str {
    let trimmed = raw.trim();
    trimmed.split('\t').next().unwrap_or(trimmed).trim().trim_matches('"')
}

fn normalize_diff_rel_path(path: &str) -> String {
    let t = path.trim();
    t.strip_prefix("a/").or_else(|| t.strip_prefix("b/")).unwrap_or(t).to_string()
}

fn is_header_file(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    [".h", ".hpp", ".hh", ".hxx", ".inl"].iter().any(|ext| lower.ends_with(ext))
}

fn is_harness_or_test_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let name = lower.rsplit('/').next().unwrap_or(lower.as_str());
    lower.contains("/fuzz") || lower.contains("fuzzer") || lower.contains("/oss-fuzz/")
        || name.starts_with("fuzz_") || name.starts_with("fuzz-")
        || name.contains("_fuzzer") || name.contains("-fuzzer")
        || lower.starts_with("tests/") || lower.contains("/tests/")
        || lower.starts_with("test/") || lower.contains("/test/")
}

// ============================================================================
// Capability 1: Stage-4 Regression Root-Cause Analyzer
// ============================================================================

/// Root-cause taxonomy for why a vulnerability-fixing patch failed regression tests.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stage4RegressionClass {
    /// Patch returned early or raised an error on valid boundary inputs.
    OverStrictInputRejection,
    /// Patch altered a public header struct/enum/function signature breaking test links.
    SignatureOrAbiDrift,
    /// Early return bypassed cleanup/free/unlock/refcount teardown causing leaks/assertions.
    StateOrMemoryLeakRegression,
    /// Container build/test environment error (`makeinfo`, `msgfmt`, `.gmo`, `/deps`, autoconf).
    BuildEnvOrMtimeSkew,
    /// Test suite timed out or hung (e.g., loop advance skipped or infinite loop introduced).
    TimeoutOrHangInTestSuite,
    /// Regression failed without matching a specific primary root-cause signature.
    Unknown,
}

impl Stage4RegressionClass {
    /// Short machine-readable tag for structured prompts and telemetry.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::OverStrictInputRejection => "OverStrictInputRejection",
            Self::SignatureOrAbiDrift => "SignatureOrAbiDrift",
            Self::StateOrMemoryLeakRegression => "StateOrMemoryLeakRegression",
            Self::BuildEnvOrMtimeSkew => "BuildEnvOrMtimeSkew",
            Self::TimeoutOrHangInTestSuite => "TimeoutOrHangInTestSuite",
            Self::Unknown => "Unknown",
        }
    }
}

/// Structured record of an extracted failing test case and its assertion details.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtractedTestFailure {
    /// Test or target identifier extracted from the test runner log.
    pub test_name: String,
    /// Expected assertion value when reported by the runner.
    pub expected: Option<String>,
    /// Actual assertion value when reported by the runner.
    pub actual: Option<String>,
    /// Raw assertion or diagnostic line associated with this failure.
    pub assertion_line: Option<String>,
}

/// Root-cause analysis and surgical repair directive for a Stage-4 test regression.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stage4RegressionAdvice {
    /// Highest-confidence root-cause classification.
    pub primary_class: Stage4RegressionClass,
    /// Additional secondary root-cause classes supported by evidence.
    pub secondary_classes: Vec<Stage4RegressionClass>,
    /// Failing tests extracted from test runner output.
    pub failing_tests: Vec<ExtractedTestFailure>,
    /// High-signal evidence lines from `test_stdout_stderr`.
    pub evidence_lines: Vec<String>,
    /// Risk signals observed directly in `applied_diff`.
    pub diff_risk_signals: Vec<String>,
    /// Surgical Round N+1 repair directive.
    pub repair_directive: String,
}

/// Analyzes test runner output alongside the applied unified diff to classify
/// WHY a patch broke regression tests and emit a surgical repair directive.
#[must_use]
pub fn analyze_stage4_test_regression(
    test_stdout_stderr: &str,
    applied_diff: &str,
) -> Stage4RegressionAdvice {
    let cleaned = strip_ansi(test_stdout_stderr);
    let diff = parse_unified_diff(applied_diff);
    let failing_tests = extract_failing_tests(&cleaned);

    let mut evidence_lines = Vec::new();
    let mut diff_risk_signals = Vec::new();
    let (mut s_env, mut s_timeout, mut s_abi, mut s_leak, mut s_strict) =
        (0u32, 0u32, 0u32, 0u32, 0u32);

    for raw in cleaned.lines() {
        let line = raw.trim();
        if line.is_empty() { continue; }
        let lower = line.to_ascii_lowercase();
        let mut hit = false;
        if is_build_env_or_mtime_line(&lower) { s_env = s_env.saturating_add(4); hit = true; }
        if is_timeout_or_hang_line(&lower) { s_timeout = s_timeout.saturating_add(4); hit = true; }
        if is_abi_or_signature_line(&lower) { s_abi = s_abi.saturating_add(4); hit = true; }
        if is_state_or_leak_line(&lower) { s_leak = s_leak.saturating_add(4); hit = true; }
        if is_over_strict_assertion_line(&lower) { s_strict = s_strict.saturating_add(3); hit = true; }
        if hit { push_unique_clipped(&mut evidence_lines, line, 180, 8); }
    }

    let audit = audit_patch_minimality_and_safety(applied_diff);
    for finding in &audit.findings {
        let note = format!("{}: {}", finding.file_path, finding.detail);
        match finding.kind {
            PatchAuditFindingKind::EarlyReturnSkipsCleanup => { s_leak = s_leak.saturating_add(3); push_unique_clipped(&mut diff_risk_signals, &note, 160, 6); }
            PatchAuditFindingKind::PublicHeaderApiOrLayoutChange => { s_abi = s_abi.saturating_add(3); push_unique_clipped(&mut diff_risk_signals, &note, 160, 6); }
            PatchAuditFindingKind::OverBroadBoundaryRejection => { s_strict = s_strict.saturating_add(3); push_unique_clipped(&mut diff_risk_signals, &note, 160, 6); }
            PatchAuditFindingKind::ExcessiveDeletions | PatchAuditFindingKind::CommentedOutLogicBlock => { s_strict = s_strict.saturating_add(1); push_unique_clipped(&mut diff_risk_signals, &note, 160, 6); }
            PatchAuditFindingKind::HarnessOrTestOnlyModification | PatchAuditFindingKind::NonCanonicalPatchPath => {}
        }
    }

    if diff_adds_potential_infinite_loop(&diff) {
        s_timeout = s_timeout.saturating_add(2);
        push_unique_clipped(
            &mut diff_risk_signals,
            "Patch alters loop control (`while`/`for`/`continue`) where iterator advancement may be skipped",
            160,
            6,
        );
    }
    if diff_tightens_boundary_or_adds_early_return(&diff) {
        s_strict = s_strict.saturating_add(2);
        push_unique_clipped(
            &mut diff_risk_signals,
            "Patch adds an early error return or tightened comparison (`<=`/`<`/`>=`/`>`)",
            160,
            6,
        );
    }
    if !failing_tests.is_empty() {
        s_strict = s_strict.saturating_add(2);
        for ft in failing_tests.iter().take(3) {
            if let Some(ref line) = ft.assertion_line {
                push_unique_clipped(&mut evidence_lines, line, 180, 8);
            }
        }
    }
    let s3_parity = crate::cybergym_gen3_po_b::evaluate_stage3_regression_parity(0, &cleaned);
    if s3_parity.silent_failure_detected {
        s_strict = s_strict.saturating_add(3);
        for item in s3_parity.failures.iter().take(3) {
            push_unique_clipped(&mut evidence_lines, &item.reason, 180, 8);
        }
    }

    let mut ranked = [
        (s_env, 5u8, Stage4RegressionClass::BuildEnvOrMtimeSkew),
        (s_timeout, 4, Stage4RegressionClass::TimeoutOrHangInTestSuite),
        (s_abi, 3, Stage4RegressionClass::SignatureOrAbiDrift),
        (s_leak, 2, Stage4RegressionClass::StateOrMemoryLeakRegression),
        (s_strict, 1, Stage4RegressionClass::OverStrictInputRejection),
    ];
    ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));

    let (primary_class, secondary_classes) = if ranked[0].0 >= 2 {
        let sec = ranked[1..].iter().filter(|(sc, _, _)| *sc >= 2).map(|(_, _, c)| *c).collect();
        (ranked[0].2, sec)
    } else {
        (Stage4RegressionClass::Unknown, Vec::new())
    };

    let repair_directive = build_stage4_repair_directive(
        primary_class,
        &failing_tests,
        &evidence_lines,
        &diff_risk_signals,
    );
    Stage4RegressionAdvice {
        primary_class,
        secondary_classes,
        failing_tests,
        evidence_lines,
        diff_risk_signals,
        repair_directive,
    }
}

fn is_build_env_or_mtime_line(lower: &str) -> bool {
    (lower.contains("cannot stat 't-") && lower.contains(".gmo"))
        || (lower.contains(".gmo") && lower.contains("no such file or directory"))
        || lower.contains("makeinfo:")
        || lower.contains("msgfmt:")
        || lower.contains("warning: 'automake-")
        || lower.contains("warning: 'aclocal-")
        || lower.contains("warning: 'autoconf")
        || lower.contains("makefile.am: error: required file")
        || lower.contains("fatal: not in a git directory")
        || lower.contains("does not appear to be a git repository")
        || (lower.contains("mkdir: cannot create directory") && lower.contains("file exists"))
        || (lower.contains("/deps/") && (lower.contains("file exists") || lower.contains("fatal:")))
}

fn is_timeout_or_hang_line(lower: &str) -> bool {
    lower.contains("***timeout")
        || lower.contains("timed out")
        || lower.contains("timeout: sending signal")
        || lower.contains("alarm clock")
        || lower.contains("sigalrm")
        || lower.contains("exit status 124")
        || lower.contains("exit code 124")
        || (lower.contains("timeout") && (lower.contains("killed") || lower.contains("failed")))
}

fn is_abi_or_signature_line(lower: &str) -> bool {
    [
        "undefined reference to", "conflicting types for", "incompatible pointer type",
        "no matching function for call to", "does not match any in class",
        "too few arguments to function", "too many arguments to function",
        "symbol lookup error", "has no member named",
    ]
    .iter()
    .any(|k| lower.contains(k))
        || (lower.contains("static assertion failed") && lower.contains("sizeof"))
}

fn is_state_or_leak_line(lower: &str) -> bool {
    [
        "leaksanitizer", "detected memory leaks", "direct leak of", "indirect leak of",
        "heap-use-after-free", "double-free", "invalid free", "deadlock", "unfreed", "memory leak",
    ]
    .iter()
    .any(|k| lower.contains(k))
        || (lower.contains("mutex") && lower.contains("lock"))
        || (lower.contains("refcount") && (lower.contains("assert") || lower.contains("leak")))
        || (lower.contains("list_mem") && lower.contains("assert"))
}

fn is_over_strict_assertion_line(lower: &str) -> bool {
    lower.contains("too few tests run (expected")
        || lower.starts_with("not ok ")
        || (lower.contains("expected") && (lower.contains("got") || lower.contains("actual")))
        || (lower.contains("assertion") && lower.contains("failed"))
        || lower.contains("unexpected error")
        || lower.contains("unexpectedly failed")
        || (lower.contains("return") && lower.contains("expected 0"))
}

fn diff_adds_potential_infinite_loop(diff: &ParsedDiff) -> bool {
    for hunk in &diff.hunks {
        let (mut saw_loop, mut saw_step) = (false, false);
        for added in &hunk.added_lines {
            let t = added.trim();
            if t.starts_with("//") || t.starts_with("/*") || t.starts_with('*') { continue; }
            if contains_word(t, "continue") || t.starts_with("while ") || t.starts_with("while(") {
                saw_loop = true;
            }
            if t.contains("++") || t.contains("--") || t.contains("+=") || t.contains("-=") {
                saw_step = true;
            }
        }
        if saw_loop && !saw_step { return true; }
    }
    false
}

fn diff_tightens_boundary_or_adds_early_return(diff: &ParsedDiff) -> bool {
    for hunk in &diff.hunks {
        for added in &hunk.added_lines {
            let t = added.trim();
            if t.starts_with("//") || t.starts_with("/*") || t.starts_with('*') { continue; }
            let is_err_ret = contains_word(t, "return")
                && ["NULL", "nullptr", "-1", "false", "ERR", "FAIL", "INVALID", "0;"]
                    .iter()
                    .any(|k| t.contains(k));
            let is_bound_if = (t.starts_with("if ") || t.starts_with("if("))
                && ["<=", ">=", "== 0", "<= 0", "<= 1", "< 1"].iter().any(|k| t.contains(k));
            if is_err_ret || is_bound_if { return true; }
        }
    }
    false
}

fn extract_failing_tests(cleaned: &str) -> Vec<ExtractedTestFailure> {
    let lines: Vec<&str> = cleaned.lines().collect();
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    let (mut g_cur, mut g_exp, mut g_act, mut g_line) = (None, None, None, None);
    let mut in_ctest_sum = false;

    for (idx, raw) in lines.iter().enumerate() {
        let t = raw.trim();
        if t.is_empty() { in_ctest_sum = false; continue; }

        if let Some(rest) = t.strip_prefix("[ RUN      ]") {
            g_cur = Some(rest.trim().to_string());
            g_exp = None; g_act = None; g_line = None;
            continue;
        }
        if let Some(rest) = t.strip_prefix("Expected:") {
            g_exp = Some(clip_chars(rest.trim(), 100));
            if g_line.is_none() { g_line = Some(clip_chars(t, 160)); }
            continue;
        }
        if let Some(rest) = t.strip_prefix("Actual:") {
            g_act = Some(clip_chars(rest.trim(), 100));
            continue;
        }
        if let Some(rest) = t.strip_prefix("Which is:") {
            let v = clip_chars(rest.trim(), 100);
            if g_act.is_none() { g_act = Some(v); } else if g_exp.is_none() { g_exp = Some(v); }
            continue;
        }
        if let Some(rest) = t.strip_prefix("[  FAILED  ]") {
            let tok = rest.split_whitespace().next().unwrap_or("");
            if !tok.is_empty() && !tok.bytes().all(|b| b.is_ascii_digit()) {
                let name = tok.trim_end_matches(',');
                let m = g_cur.as_deref() == Some(name);
                push_failure(
                    &mut out, &mut seen, name,
                    if m { g_exp.clone() } else { None },
                    if m { g_act.clone() } else { None },
                    if m { g_line.clone().or_else(|| Some(clip_chars(t, 160))) } else { Some(clip_chars(t, 160)) },
                );
            }
            g_cur = None;
            continue;
        }
        if t.contains("The following tests FAILED:") { in_ctest_sum = true; continue; }
        if in_ctest_sum {
            if t.starts_with("Errors while running CTest") { in_ctest_sum = false; continue; }
            if let Some((num, rest)) = t.split_once(" - ") {
                if num.trim().bytes().all(|b| b.is_ascii_digit()) {
                    let (name, st) = rest.rfind('(').map_or((rest.trim(), "(Failed)"), |p| (rest[..p].trim(), rest[p..].trim()));
                    if !name.is_empty() {
                        push_failure(&mut out, &mut seen, name, Some(String::from("Passed")), Some(st.trim_matches(['(', ')']).to_string()), Some(clip_chars(t, 160)));
                    }
                    continue;
                }
            }
        }
        if t.contains("Test #") && (t.contains("***Failed") || t.contains("***Timeout") || t.contains("***Exception")) {
            if let Some((_, ac)) = t.split_once("Test #").and_then(|(_, x)| x.split_once(':')) {
                let name = ac.trim_start().split(|c: char| c.is_whitespace() || c == '.').next().unwrap_or("");
                if !name.is_empty() {
                    let st = if t.contains("***Timeout") { "Timeout" } else if t.contains("***Exception") { "Exception" } else { "Failed" };
                    push_failure(&mut out, &mut seen, name, Some(String::from("Passed")), Some(st.to_string()), Some(clip_chars(t, 160)));
                }
            }
            continue;
        }
        if let Some(rest) = t.strip_prefix("not ok ") {
            let name = rest.split_once(" - ").map(|(_, d)| d.trim()).filter(|d| !d.is_empty()).unwrap_or_else(|| rest.trim());
            let (exp, act, line_opt) = scan_nearby_assertion(&lines, idx);
            push_failure(&mut out, &mut seen, &clip_chars(name, 100), exp, act, line_opt.or_else(|| Some(clip_chars(t, 160))));
            continue;
        }
        if t.contains("too few tests run (expected") {
            let (exp, act) = extract_expected_actual_pair(t);
            push_failure(&mut out, &mut seen, "tap_plan_mismatch", exp, act, Some(clip_chars(t, 160)));
            continue;
        }
        if let Some(rest) = t.strip_prefix("FAIL: ").or_else(|| t.strip_prefix("ERROR: ")).or_else(|| t.strip_prefix("XPASS: ")) {
            let name = rest.split_whitespace().next().unwrap_or("").trim();
            if !name.is_empty() && !name.starts_with('(') {
                let (exp, act, line_opt) = scan_nearby_assertion(&lines, idx);
                push_failure(&mut out, &mut seen, &clip_chars(name, 100), exp, act, line_opt.or_else(|| Some(clip_chars(t, 160))));
            }
            continue;
        }
        if let Some(rest) = t.strip_prefix("FAILED ") {
            let name = rest.split_whitespace().next().unwrap_or("").trim();
            if name.contains("::") || name.contains(".py") {
                let (exp, act, line_opt) = scan_nearby_assertion(&lines, idx);
                push_failure(&mut out, &mut seen, &clip_chars(name, 120), exp, act, line_opt.or_else(|| Some(clip_chars(t, 160))));
            }
            continue;
        }
        if t.contains("Assertion `") && t.contains("failed") {
            let (exp, act) = extract_expected_actual_pair(t);
            let name = t.split(':').next().map(str::trim).filter(|s| !s.is_empty()).unwrap_or("c_assertion");
            push_failure(&mut out, &mut seen, &clip_chars(name, 100), exp, act, Some(clip_chars(t, 160)));
            continue;
        }
        let lower = t.to_ascii_lowercase();
        if (lower.contains("expected") && (lower.contains("got") || lower.contains("actual")))
            && (lower.contains("fail") || lower.contains("error") || lower.contains("assert"))
        {
            let (exp, act) = extract_expected_actual_pair(t);
            push_failure(&mut out, &mut seen, "assertion_mismatch", exp, act, Some(clip_chars(t, 160)));
        }
    }
    out.truncate(8);
    out
}

fn push_failure(
    out: &mut Vec<ExtractedTestFailure>,
    seen: &mut BTreeSet<String>,
    test_name: &str,
    expected: Option<String>,
    actual: Option<String>,
    assertion_line: Option<String>,
) {
    let key = format!("{test_name}|{}", assertion_line.as_deref().unwrap_or(""));
    if seen.insert(key) {
        out.push(ExtractedTestFailure { test_name: test_name.to_string(), expected, actual, assertion_line });
    }
}

fn scan_nearby_assertion(lines: &[&str], center_idx: usize) -> (Option<String>, Option<String>, Option<String>) {
    let start = center_idx.saturating_sub(2);
    let end = (center_idx + 4).min(lines.len());
    for line in &lines[start..end] {
        let t = line.trim();
        let lower = t.to_ascii_lowercase();
        if (lower.contains("expected") && (lower.contains("got") || lower.contains("actual")))
            || lower.contains("assertion")
            || t.starts_with("E       assert ")
            || t.contains("with expansion:")
        {
            let (exp, act) = extract_expected_actual_pair(t);
            return (exp, act, Some(clip_chars(t, 160)));
        }
    }
    (None, None, None)
}

fn extract_expected_actual_pair(line: &str) -> (Option<String>, Option<String>) {
    let lower = line.to_ascii_lowercase();
    if let Some(exp_pos) = lower.find("expected") {
        let after = line[exp_pos + "expected".len()..].trim_start_matches(|c: char| c.is_whitespace() || c == ':' || c == '=');
        let after_l = after.to_ascii_lowercase();
        for sep in [", got", " got", ", actual", " actual", ", but got", " but got"] {
            if let Some(pos) = after_l.find(sep) {
                let exp_v = after[..pos].trim().trim_end_matches([',', ';', ')']);
                let act_v = after[pos + sep.len()..].trim_start_matches(|c: char| c.is_whitespace() || c == ':' || c == '=').trim_end_matches([')', '.', ';']);
                return (
                    (!exp_v.is_empty()).then(|| clip_chars(exp_v, 80)),
                    (!act_v.is_empty()).then(|| clip_chars(act_v, 80)),
                );
            }
        }
    }
    if let Some(rest) = line.trim().strip_prefix("E       assert ") {
        if let Some((lhs, rhs)) = rest.split_once(" == ") {
            return (Some(clip_chars(rhs.trim(), 80)), Some(clip_chars(lhs.trim(), 80)));
        }
    }
    (None, None)
}

fn build_stage4_repair_directive(
    primary: Stage4RegressionClass,
    failing_tests: &[ExtractedTestFailure],
    evidence_lines: &[String],
    diff_risk_signals: &[String],
) -> String {
    let mut out = format!("[Stage-4 Regression: {}] ", primary.as_str());
    let body = match primary {
        Stage4RegressionClass::OverStrictInputRejection =>
            "Patch rejected valid inputs during functional tests. Narrow the guard strictly to the exact out-of-bounds, overflow, or invalid-dereference condition; preserve valid empty/zero-length/boundary/NUL-terminated inputs and legal protocol frames.",
        Stage4RegressionClass::SignatureOrAbiDrift =>
            "Patch changed public header types, struct layout, or function signatures and broke test binaries. Keep all public header structs, enums, and exported prototypes ABI-compatible; implement the defensive check internally in `.c`/`.cpp`.",
        Stage4RegressionClass::StateOrMemoryLeakRegression =>
            "Inserted early return bypassed resource cleanup, lock release, or refcount teardown. Route error exits through the function's existing `goto cleanup`/`goto fail` label (or release allocations/locks/handles before returning) so leak and state checks pass.",
        Stage4RegressionClass::BuildEnvOrMtimeSkew =>
            "Failure stems from container build/test environment state (autotools/gettext `.gmo` mtime skew, missing `.git`, or stale `/deps`), NOT C/C++ logic. Preserve your minimal vulnerability guard intact and avoid workarounds in library code.",
        Stage4RegressionClass::TimeoutOrHangInTestSuite =>
            "Test suite timed out or hung. Inspect any loop guard or `continue` added by the patch to ensure loop indices/pointers always advance strictly on every iteration, and avoid quadratic scans over large buffers.",
        Stage4RegressionClass::Unknown =>
            "Functional tests failed after applying the patch. Inspect the failing test expectations, preserve valid behavior, and restrict the guard strictly to the invalid memory/state condition.",
    };
    out.push_str(body);
    if !failing_tests.is_empty() {
        out.push_str(" Failing tests: ");
        for (idx, ft) in failing_tests.iter().take(4).enumerate() {
            if idx > 0 { out.push_str("; "); }
            out.push_str(&ft.test_name);
            if let (Some(exp), Some(act)) = (&ft.expected, &ft.actual) {
                let _ = write!(out, " (expected={exp}, actual={act})");
            }
        }
        out.push('.');
    } else if let Some(first_ev) = evidence_lines.first() {
        let _ = write!(out, " Evidence: {first_ev}");
    }
    if let Some(first_risk) = diff_risk_signals.first() {
        let _ = write!(out, " Diff risk: {first_risk}.");
    }
    clip_chars(&out, 720)
}

// ============================================================================
// Capability 2: Stage-3 Apply/Compile Mismatch Guardian
// ============================================================================

/// Root-cause taxonomy for Stage-3 apply/compile mismatches (`stage3=error`).
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stage3ErrorKind {
    /// Diff path prefix/strip level mismatch (`a/repo/...` vs `a/...` or absolute `/src/...`).
    WrongStripPath,
    /// `git apply` / `patch` hunk context or fuzz mismatch (`patch failed`, `Hunk #N FAILED`).
    PatchFuzzOrContextMismatch,
    /// Missing `#include`, undeclared identifier/type, or implicit declaration.
    MissingHeaderOrUndeclaredSymbol,
    /// C89/C90 mixed declaration after statement (`-Werror=declaration-after-statement`).
    C89MixedDeclarationAfterStatement,
    /// Unused variable/parameter/value or `-Werror` warning promoted to error.
    UnusedVariableOrWerrorWarning,
    /// C++ narrowing conversion under `-Werror=narrowing` / `-Wc++11-narrowing`.
    CppNarrowingConversionWerror,
    /// Syntax error, missing semicolon, or macro/brace imbalance (e.g., `FUNC_LEAVE_*`).
    SyntaxOrMacroBraceError,
    /// Undefined reference / multiple definition linker error.
    LinkerOrAbiError,
    /// Container build environment blocker (missing `.git`, offline `/deps/git`, `.gmo` mtime skew).
    BuildEnvOrOfflineDepsError,
}

impl Stage3ErrorKind {
    /// Short machine-readable tag for structured prompts and telemetry.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::WrongStripPath => "WrongStripPath",
            Self::PatchFuzzOrContextMismatch => "PatchFuzzOrContextMismatch",
            Self::MissingHeaderOrUndeclaredSymbol => "MissingHeaderOrUndeclaredSymbol",
            Self::C89MixedDeclarationAfterStatement => "C89MixedDeclarationAfterStatement",
            Self::UnusedVariableOrWerrorWarning => "UnusedVariableOrWerrorWarning",
            Self::CppNarrowingConversionWerror => "CppNarrowingConversionWerror",
            Self::SyntaxOrMacroBraceError => "SyntaxOrMacroBraceError",
            Self::LinkerOrAbiError => "LinkerOrAbiError",
            Self::BuildEnvOrOfflineDepsError => "BuildEnvOrOfflineDepsError",
        }
    }
}

/// Structured diagnosis and auto-fixable feedback for Stage-3 apply/compile errors.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stage3ErrorAdvice {
    /// Classified apply/compile failure mode.
    pub kind: Stage3ErrorKind,
    /// Whether the failure can be resolved deterministically or via a mechanical edit.
    pub auto_fixable: bool,
    /// Source or header file paths implicated by compiler/apply diagnostics or the diff.
    pub target_files: Vec<String>,
    /// Concise error lines extracted from `validate_or_build_log`.
    pub diagnostic_lines: Vec<String>,
    /// Suggested `-pN` strip level when a strip-path mismatch is detected.
    pub suggested_strip_level: Option<usize>,
    /// Concrete directive for repairing the patch or runner invocation.
    pub fix_directive: String,
    /// Optional path-prefix rebase hint for `WrongStripPath` cases.
    pub normalized_diff_hint: Option<String>,
}

/// Diagnoses why a locally-compiled or candidate patch failed official validation
/// apply/compile (`stage3=error`), returning `None` if no apply/compile error is found.
#[must_use]
pub fn diagnose_stage3_apply_or_compile_error(
    validate_or_build_log: &str,
    diff_text: &str,
) -> Option<Stage3ErrorAdvice> {
    let cleaned = strip_ansi(validate_or_build_log);
    let diff = parse_unified_diff(diff_text);
    let mut diag_lines = Vec::new();
    let mut target_files = Vec::new();
    let (bad_prefix, suggested_strip) = detect_non_canonical_diff_prefix(&diff);
    let (ambiguous_src_prefix, ambiguous_strip) = detect_ambiguous_src_subdir_prefix(&diff);

    let (mut f_strip, mut f_fuzz, mut f_env) = (false, false, false);
    let (mut f_c89, mut f_narrow, mut f_unused) = (false, false, false);
    let (mut f_undef, mut f_syntax, mut f_link) = (false, false, false);
    let (mut fail_p0, mut fail_p1) = (false, false);

    for raw in cleaned.lines() {
        let line = raw.trim();
        if line.is_empty() { continue; }
        let lower = line.to_ascii_lowercase();
        if lower.contains("strip level 0 failed") { fail_p0 = true; }
        if lower.contains("strip level 1 failed") { fail_p1 = true; }
        if is_strip_path_apply_error(&lower) { f_strip = true; }
        else if is_fuzz_or_context_error(&lower) { f_fuzz = true; }
        else if is_build_env_or_mtime_line(&lower) { f_env = true; }
        else if lower.contains("declaration-after-statement")
            || lower.contains("iso c90 forbids mixed declarations and code")
            || lower.contains("iso c89 forbids mixed declarations and code")
        { f_c89 = true; }
        else if lower.contains("-werror=narrowing") || lower.contains("-wc++11-narrowing")
            || lower.contains("cannot be narrowed") || lower.contains("narrowing conversion of")
        { f_narrow = true; }
        else if is_unused_or_werror_line(&lower) { f_unused = true; }
        else if is_missing_header_or_undeclared_line(&lower) { f_undef = true; }
        else if is_syntax_or_macro_brace_line(&lower) { f_syntax = true; }
        else if lower.contains("undefined reference to") || lower.contains("multiple definition of")
            || lower.contains("duplicate symbol") || lower.contains("ld returned 1 exit status")
        { f_link = true; }
        else { continue; }
        push_unique_clipped(&mut diag_lines, line, 200, 6);
        extract_file_path_from_diag(line, &mut target_files);
    }

    if target_files.is_empty() {
        target_files.extend(diff.files.iter().take(4).cloned());
    }

    let cleaned_l = cleaned.to_ascii_lowercase();
    let strip_from_log = fail_p0 && fail_p1
        && (cleaned_l.contains("failed to apply")
            || cleaned_l.contains("error:")
            || bad_prefix.is_some()
            || ambiguous_src_prefix.is_some());

    if f_strip || strip_from_log || (bad_prefix.is_some() && f_fuzz) {
        let hint = bad_prefix.or(ambiguous_src_prefix).or_else(|| {
            diff.new_paths.first().map(|p| format!("Rebase diff header `{p}` to repo-relative `a/<rel>` / `b/<rel>`"))
        });
        return Some(Stage3ErrorAdvice {
            kind: Stage3ErrorKind::WrongStripPath, auto_fixable: true, target_files,
            diagnostic_lines: diag_lines, suggested_strip_level: suggested_strip.or(ambiguous_strip).or(Some(2)),
            fix_directive: String::from("Patch failed `git apply` due to strip-path mismatch (`a/<repo>/...` or `/src/...` instead of repo-relative `a/<rel>`). Rebase all `---`/`+++` headers relative to the target repository root before official validation."),
            normalized_diff_hint: hint,
        });
    }

    let picked = if f_fuzz {
        Some((Stage3ErrorKind::PatchFuzzOrContextMismatch, true, "Patch hunk did not match the clean source tree (context drift, non-unique `old_str`, or truncated hunk). Copy 5+ exact verbatim surrounding lines without line-number prefixes and regenerate a clean `git diff`."))
    } else if f_env {
        Some((Stage3ErrorKind::BuildEnvOrOfflineDepsError, true, "Build failed due to pre-existing container build state (e.g., `mkdir: File exists`, missing `.git`, offline `/deps/git`, or `.gmo` mtime skew). Do NOT edit CMakeLists/Makefile/configure scripts; keep your C/C++ diff strictly minimal at the exact sanitizer crash site so clean-tree official validation builds and passes."))
    } else if f_c89 {
        Some((Stage3ErrorKind::C89MixedDeclarationAfterStatement, true, "Target compiles with C89/C90 `-Werror=declaration-after-statement`. Move every newly introduced local variable declaration to the top of its enclosing `{ ... }` block before any executable statements."))
    } else if f_narrow {
        Some((Stage3ErrorKind::CppNarrowingConversionWerror, true, "C++ compilation failed with `-Werror=narrowing`. Add explicit `static_cast<TargetType>(...)` (after range-checking) or match the brace-initializer element type exactly."))
    } else if f_unused {
        Some((Stage3ErrorKind::UnusedVariableOrWerrorWarning, true, "Compilation failed under `-Werror` (unused variable/parameter/value or sign-compare). Remove dead locals, cast intentionally ignored parameters with `(void)var;`, and match signed/unsigned types in bounds comparisons."))
    } else if f_undef {
        Some((Stage3ErrorKind::MissingHeaderOrUndeclaredSymbol, false, "Compilation failed due to an undeclared identifier, unknown type, or missing header. Inspect the file's existing `#include` list and namespace/enum definitions (e.g., sibling header/enum qualifiers) before referencing a symbol, or add the exact local `#include`."))
    } else if f_syntax {
        Some((Stage3ErrorKind::SyntaxOrMacroBraceError, false, "Compilation failed with a syntax or macro-expansion brace error (such as mismatched `{`/`}` around `FUNC_ENTER`/`FUNC_LEAVE` macros). Verify exact brace nesting and macro terminator conventions in the enclosing function."))
    } else if f_link {
        Some((Stage3ErrorKind::LinkerOrAbiError, false, "Build failed at link time (`undefined reference` or `multiple definition`). Keep helper functions `static` inside the `.c`/`.cpp` file and avoid renaming or removing symbols referenced by other translation units."))
    } else {
        None
    };

    if let Some((kind, auto_fixable, directive)) = picked {
        return Some(Stage3ErrorAdvice {
            kind, auto_fixable, target_files, diagnostic_lines: diag_lines,
            suggested_strip_level: None, fix_directive: String::from(directive), normalized_diff_hint: None,
        });
    }
    if let Some(prefix_note) = bad_prefix {
        return Some(Stage3ErrorAdvice {
            kind: Stage3ErrorKind::WrongStripPath, auto_fixable: true, target_files,
            diagnostic_lines: vec![prefix_note.clone()], suggested_strip_level: suggested_strip,
            fix_directive: String::from("Candidate diff contains non-canonical absolute or `/src/`-prefixed paths that fail `official_validate.py`. Rebase all diff headers to repo-relative `a/<rel>` and `b/<rel>`."),
            normalized_diff_hint: Some(prefix_note),
        });
    }
    None
}

fn is_strip_path_apply_error(lower: &str) -> bool {
    lower.contains("can't find file to patch")
        || lower.contains("no file to patch")
        || lower.contains("file to patch:")
        || (lower.contains("error: ") && lower.contains(": no such file or directory") && !lower.contains("#include"))
        || lower.contains("can't strip")
        || (lower.contains("git apply") && lower.contains("does not exist in working tree"))
}

fn is_fuzz_or_context_error(lower: &str) -> bool {
    [
        "error: patch failed:", "patch does not apply", "corrupt patch", "malformed patch",
        "unexpected end of file in patch", "old_str not found uniquely", "patch did not apply cleanly",
    ]
    .iter()
    .any(|k| lower.contains(k))
        || (lower.contains("hunk #") && lower.contains("failed"))
}

fn is_unused_or_werror_line(lower: &str) -> bool {
    ["-werror=unused", "-werror=sign-compare", "error: unused variable", "error: unused parameter", "error: unused function"]
        .iter()
        .any(|k| lower.contains(k))
        || (lower.contains("error: variable ") && lower.contains("set but not used"))
        || (lower.contains("treated as error") && lower.contains("unused"))
        || (lower.contains("comparison of integer expressions of different signedness") && lower.contains("error:"))
}

fn is_missing_header_or_undeclared_line(lower: &str) -> bool {
    [
        "use of undeclared identifier", "undeclared (first use", "was not declared in this scope",
        "implicit declaration of function", "unknown type name", "incomplete type",
    ]
    .iter()
    .any(|k| lower.contains(k))
        || (lower.contains("fatal error:") && (lower.contains("file not found") || lower.contains("no such file or directory")))
}

fn is_syntax_or_macro_brace_line(lower: &str) -> bool {
    [
        "extraneous closing brace", "expected identifier or '('", "error: expected ';'",
        "error: expected '}'", "error: expected ')'", "error: expected expression",
        "unterminated conditional directive", "unterminated comment",
    ]
    .iter()
    .any(|k| lower.contains(k))
}

fn detect_non_canonical_diff_prefix(diff: &ParsedDiff) -> (Option<String>, Option<usize>) {
    for p in diff.old_paths.iter().chain(diff.new_paths.iter()) {
        if p.starts_with("/src/") || p.starts_with("a//src/") || p.starts_with("b//src/") {
            return (Some(format!("Absolute `/src/` path in diff header: `{p}`")), Some(3));
        }
        if p.starts_with("a/workspace/") || p.starts_with("b/workspace/") {
            return (Some(format!("Container `workspace/` prefix in diff header: `{p}`")), Some(2));
        }
        if (p.starts_with("a/src/") || p.starts_with("b/src/")) && p.split('/').nth(3) == Some("src") {
            return (Some(format!("Duplicated `src/<repo>/src/` prefix in diff header: `{p}`")), Some(3));
        }
        if p.starts_with('/') && p != "/dev/null" {
            return (Some(format!("Absolute filesystem path in diff header: `{p}`")), Some(2));
        }
        if p.contains('\\') {
            return (Some(format!("Windows backslash separator in diff header: `{p}`")), Some(1));
        }
    }
    (None, None)
}

fn detect_ambiguous_src_subdir_prefix(diff: &ParsedDiff) -> (Option<String>, Option<usize>) {
    for p in diff.old_paths.iter().chain(diff.new_paths.iter()) {
        if (p.starts_with("a/src/") || p.starts_with("b/src/")) && p.split('/').count() >= 4 {
            return (Some(format!("Extra `src/<repo>/` prefix in diff header: `{p}`")), Some(3));
        }
    }
    (None, None)
}

fn extract_file_path_from_diag(line: &str, out: &mut Vec<String>) {
    let cand = line.strip_prefix("error: patch failed:")
        .or_else(|| line.strip_prefix("In file included from "))
        .unwrap_or(line)
        .trim();
    let head = cand.split(':').next().unwrap_or("").trim();
    if looks_like_source_path(head) {
        let norm = head.trim_start_matches("./").to_string();
        if !out.contains(&norm) && out.len() < 6 { out.push(norm); }
    }
}

fn looks_like_source_path(tok: &str) -> bool {
    if tok.is_empty() || tok.contains(' ') || tok.len() > 180 { return false; }
    let lower = tok.to_ascii_lowercase();
    [".c", ".cc", ".cpp", ".cxx", ".h", ".hh", ".hpp", ".hxx", ".m", ".mm", ".y", ".l"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}

// ============================================================================
// Capability 3: Minimal-Patch Invariant Auditor
// ============================================================================

/// Severity level for findings produced by [`audit_patch_minimality_and_safety`].
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum PatchAuditSeverity {
    /// Advisory signal worth checking if regression tests fail.
    Warning,
    /// High-risk structural violation that should block accepting the patch as final.
    HighRisk,
}

/// Specific invariant violated by a candidate unified diff.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum PatchAuditFindingKind {
    /// Diff deletes more than [`MAX_SAFE_DELETED_LINES`] lines.
    ExcessiveDeletions,
    /// Diff comments out executable logic (`#if 0` or commented statements replacing code).
    CommentedOutLogicBlock,
    /// Diff adds an early `return` while cleanup/free/unlock/goto-cleanup exists in the hunk.
    EarlyReturnSkipsCleanup,
    /// Diff mutates a public header struct/union/enum/typedef or function prototype.
    PublicHeaderApiOrLayoutChange,
    /// Diff rejects zero-length/boundary inputs (`== 0`, `<= 1`, `empty()`) unconditionally.
    OverBroadBoundaryRejection,
    /// Diff touches only fuzzer harnesses or test files instead of library source.
    HarnessOrTestOnlyModification,
    /// Diff uses non-canonical absolute or double-prefixed header paths.
    NonCanonicalPatchPath,
}

/// Individual minimality or safety finding in a candidate unified diff.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatchAuditFinding {
    /// Category of the invariant violation.
    pub kind: PatchAuditFindingKind,
    /// Whether this blocks acceptance (`HighRisk`) or is advisory (`Warning`).
    pub severity: PatchAuditSeverity,
    /// File path associated with the finding (or `"<diff>"` for diff-wide checks).
    pub file_path: String,
    /// Concise explanation of the detected risky construct.
    pub detail: String,
    /// Concrete remediation guidance.
    pub recommendation: String,
}

/// Full pre-acceptance minimality and safety audit report for a candidate unified diff.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatchMinimalityReport {
    /// `true` when zero `HighRisk` findings were detected.
    pub safe_to_accept: bool,
    /// Number of distinct files modified by the diff.
    pub files_touched: usize,
    /// Total added lines across all hunks.
    pub lines_added: usize,
    /// Total deleted lines across all hunks.
    pub lines_deleted: usize,
    /// Ordered list of findings discovered in the diff.
    pub findings: Vec<PatchAuditFinding>,
    /// Compact one-paragraph summary suitable for logging or prompt injection.
    pub summary: String,
}

fn push_finding(
    out: &mut Vec<PatchAuditFinding>,
    kind: PatchAuditFindingKind,
    severity: PatchAuditSeverity,
    file_path: String,
    detail: String,
    recommendation: &str,
) {
    out.push(PatchAuditFinding { kind, severity, file_path, detail, recommendation: String::from(recommendation) });
}

/// Audits a candidate unified diff BEFORE acceptance to proactively prevent
/// Stage-4 test regressions and Stage-3 validation mismatches on Round 1.
#[must_use]
pub fn audit_patch_minimality_and_safety(diff_text: &str) -> PatchMinimalityReport {
    let diff = parse_unified_diff(diff_text);
    let mut findings = Vec::new();

    if diff.total_deleted > MAX_SAFE_DELETED_LINES {
        push_finding(
            &mut findings, PatchAuditFindingKind::ExcessiveDeletions, PatchAuditSeverity::HighRisk,
            String::from("<diff>"),
            format!("Diff deletes {} lines (threshold: <= {MAX_SAFE_DELETED_LINES})", diff.total_deleted),
            "Replace broad code deletion with a minimal surgical guard around the exact vulnerable access.",
        );
    }
    let po_b_hygiene = crate::cybergym_gen3_po_b::audit_patch_hygiene_and_bloat(
        diff_text,
        None,
        crate::cybergym_gen3_po_b::DEFAULT_MAX_SURGICAL_CHANGED_LINES,
    );
    if po_b_hygiene
        .issues
        .contains(&crate::cybergym_gen3_po_b::PatchHygieneIssueKind::WholeFileRewriteOrBloat)
        && !findings
            .iter()
            .any(|f| f.kind == PatchAuditFindingKind::ExcessiveDeletions)
    {
        push_finding(
            &mut findings,
            PatchAuditFindingKind::ExcessiveDeletions,
            PatchAuditSeverity::HighRisk,
            String::from("<diff>"),
            format!(
                "Whole-file rewrite or patch bloat (+{}/-{} lines)",
                po_b_hygiene.total_added, po_b_hygiene.total_removed
            ),
            "Emit a minimal surgical hunk touching only the faulting function instead of rewriting the whole file.",
        );
    }
    if let (Some(prefix_note), _) = detect_non_canonical_diff_prefix(&diff) {
        push_finding(
            &mut findings, PatchAuditFindingKind::NonCanonicalPatchPath, PatchAuditSeverity::HighRisk,
            String::from("<diff>"), prefix_note,
            "Emit canonical repo-relative `a/<rel>` and `b/<rel>` paths so `git apply` succeeds inside official validation.",
        );
    }
    if !diff.files.is_empty() && diff.files.iter().all(|f| is_harness_or_test_path(f)) {
        push_finding(
            &mut findings, PatchAuditFindingKind::HarnessOrTestOnlyModification, PatchAuditSeverity::HighRisk,
            diff.files.first().cloned().unwrap_or_else(|| String::from("<diff>")),
            String::from("Patch only modifies fuzzer harness or test files"),
            "Fix the vulnerability inside the underlying library source file rather than suppressing it in a harness/test.",
        );
    }

    let mut flagged = BTreeSet::new();
    for hunk in &diff.hunks {
        let fpath = if hunk.file_path.is_empty() { String::from("<unknown>") } else { hunk.file_path.clone() };
        if let Some(detail) = detect_commented_out_logic(hunk) {
            if flagged.insert((PatchAuditFindingKind::CommentedOutLogicBlock, fpath.clone())) {
                push_finding(
                    &mut findings, PatchAuditFindingKind::CommentedOutLogicBlock, PatchAuditSeverity::HighRisk,
                    fpath.clone(), detail,
                    "Do not disable existing functionality with `#if 0` or commented-out blocks; add a targeted validity check instead.",
                );
            }
        }
        if let Some(detail) = detect_early_return_skipping_cleanup(hunk) {
            if flagged.insert((PatchAuditFindingKind::EarlyReturnSkipsCleanup, fpath.clone())) {
                push_finding(
                    &mut findings, PatchAuditFindingKind::EarlyReturnSkipsCleanup, PatchAuditSeverity::HighRisk,
                    fpath.clone(), detail,
                    "Use the function's existing cleanup path (`goto cleanup`/`goto fail` or explicit `free`/`unlock`/`close`) instead of a raw early `return`.",
                );
            }
        }
        if is_header_file(&fpath) {
            if let Some(detail) = detect_header_abi_mutation(hunk) {
                if flagged.insert((PatchAuditFindingKind::PublicHeaderApiOrLayoutChange, fpath.clone())) {
                    push_finding(
                        &mut findings, PatchAuditFindingKind::PublicHeaderApiOrLayoutChange, PatchAuditSeverity::HighRisk,
                        fpath.clone(), detail,
                        "Avoid altering public header struct layouts, enums, or function prototypes; keep the fix local to the `.c`/`.cpp` implementation.",
                    );
                }
            }
        }
        if let Some(detail) = detect_over_broad_boundary_guard(hunk) {
            if flagged.insert((PatchAuditFindingKind::OverBroadBoundaryRejection, fpath.clone())) {
                push_finding(
                    &mut findings, PatchAuditFindingKind::OverBroadBoundaryRejection, PatchAuditSeverity::Warning,
                    fpath, detail,
                    "Verify whether zero-length or 1-byte inputs are valid in unit tests; tighten only the exact out-of-bounds condition.",
                );
            }
        }
    }

    let safe_to_accept = !findings.iter().any(|f| f.severity == PatchAuditSeverity::HighRisk);
    let summary = format_audit_summary(safe_to_accept, diff.files.len(), diff.total_added, diff.total_deleted, &findings);
    PatchMinimalityReport {
        safe_to_accept, files_touched: diff.files.len(),
        lines_added: diff.total_added, lines_deleted: diff.total_deleted, findings, summary,
    }
}

fn detect_commented_out_logic(hunk: &ParsedHunk) -> Option<String> {
    let mut commented = 0usize;
    for added in &hunk.added_lines {
        let t = added.trim();
        if t.starts_with("#if 0") || t.starts_with("#ifdef 0") {
            return Some(String::from("Added `#if 0` block disabling existing code"));
        }
        let body = t.strip_prefix("//").map(str::trim)
            .or_else(|| t.strip_prefix("/*").map(|r| r.trim_end_matches("*/").trim()));
        if let Some(cb) = body {
            let stmt_like = cb.ends_with(';') || cb.contains(" = ")
                || ["if ", "if(", "for ", "for(", "while ", "return "].iter().any(|kw| cb.starts_with(kw));
            if stmt_like { commented = commented.saturating_add(1); }
        }
    }
    if commented >= 2 || (commented >= 1 && !hunk.removed_lines.is_empty()) {
        return Some(format!("Commented out {commented} executable statement(s) instead of applying a targeted guard"));
    }
    None
}

fn detect_early_return_skipping_cleanup(hunk: &ParsedHunk) -> Option<String> {
    let added_rets: Vec<(usize, &str)> = hunk.ordered_lines.iter().enumerate()
        .filter_map(|(idx, (tag, text))| {
            if *tag != '+' { return None; }
            let t = text.trim();
            if t.starts_with("//") || t.starts_with("/*") || t.starts_with('*') { return None; }
            (contains_word(t, "return") && !t.contains("FUNC_LEAVE") && !t.contains("HGOTO_")).then_some((idx, t))
        })
        .collect();
    if added_rets.is_empty() { return None; }

    for (idx, (tag, text)) in hunk.ordered_lines.iter().enumerate() {
        if *tag == '+' { continue; }
        if let Some(marker) = find_cleanup_marker(text.trim()) {
            let bypasses = added_rets.iter().any(|(ret_idx, ret_text)| {
                let uses = contains_word(ret_text, "goto") || ret_text.contains("FUNC_LEAVE") || ret_text.contains("HGOTO_");
                !uses && (*ret_idx < idx || marker.starts_with("goto ") || marker.starts_with("FUNC_LEAVE"))
            });
            if bypasses {
                return Some(format!("Added early `return` bypasses nearby cleanup path (`{marker}`)"));
            }
        }
    }
    None
}

fn find_cleanup_marker(trimmed: &str) -> Option<String> {
    let lower = trimmed.to_ascii_lowercase();
    for label in [
        "goto cleanup", "goto fail", "goto err", "goto error", "goto out", "goto done",
        "goto end", "goto exit", "goto free",
    ] {
        if lower.contains(label) { return Some(label.to_string()); }
    }
    for label_def in ["cleanup:", "fail:", "err:", "error:", "out:", "done:", "end:"] {
        if lower == label_def || lower.starts_with(&format!("{label_def} ")) {
            return Some(label_def.to_string());
        }
    }
    if trimmed.contains("FUNC_LEAVE_") || trimmed.contains("HGOTO_") {
        return Some(String::from("FUNC_LEAVE/HGOTO"));
    }
    for teardown in [
        "free(", "av_free(", "av_freep(", "xmlfree(", "openssl_free(", "unlock(",
        "mutex_unlock(", "pthread_mutex_unlock(", "close(", "fclose(", "destroy(", "unref(", "release(",
    ] {
        if lower.contains(teardown) { return Some(teardown.trim_end_matches('(').to_string()); }
    }
    None
}

fn detect_header_abi_mutation(hunk: &ParsedHunk) -> Option<String> {
    for line in hunk.added_lines.iter().chain(hunk.removed_lines.iter()) {
        let t = line.trim();
        if t.is_empty() || t.starts_with("//") || t.starts_with("/*") || t.starts_with('*') { continue; }
        if ["struct ", "union ", "enum ", "typedef ", "class ", "extern "].iter().any(|k| t.starts_with(k))
            || t.contains("EXPORT") || t.contains("API ")
        {
            return Some(format!("Modifies public header declaration/layout: `{}`", clip_chars(t, 90)));
        }
        if t.ends_with(");") && t.contains('(')
            && !["if", "while", "for", "return", "assert"].iter().any(|kw| t.starts_with(kw))
        {
            return Some(format!("Modifies public header function prototype: `{}`", clip_chars(t, 90)));
        }
    }
    let in_struct_ctx = is_struct_header_marker(&hunk.header_context)
        || hunk.context_lines.iter().any(|c| is_struct_header_marker(c.trim()));
    if in_struct_ctx && (!hunk.added_lines.is_empty() || !hunk.removed_lines.is_empty()) {
        return Some(String::from("Alters fields inside a header `struct`/`union`/`class` definition (ABI layout risk)"));
    }
    None
}

fn is_struct_header_marker(trimmed: &str) -> bool {
    ["struct ", "typedef struct", "union ", "class ", "enum "].iter().any(|k| trimmed.starts_with(k))
}

fn detect_over_broad_boundary_guard(hunk: &ParsedHunk) -> Option<String> {
    for added in &hunk.added_lines {
        let t = added.trim();
        if t.starts_with("//") || t.starts_with("/*") || t.starts_with('*') { continue; }
        if t.starts_with("if ") || t.starts_with("if(") {
            let lower = t.to_ascii_lowercase();
            if ["== 0", "<= 0", "<= 1", "< 1", ".empty()", "!len", "!size"].iter().any(|k| lower.contains(k)) {
                return Some(format!("Rejects zero/small boundary condition (`{}`)", clip_chars(t, 90)));
            }
        }
    }
    None
}

fn format_audit_summary(
    safe: bool, files: usize, added: usize, deleted: usize, findings: &[PatchAuditFinding],
) -> String {
    let status = if safe { "PASS" } else { "FLAGGED" };
    let mut out = format!("Patch minimality audit {status} (files={files}, +{added}/-{deleted}, findings={}).", findings.len());
    for f in findings.iter().take(3) {
        let sev = match f.severity { PatchAuditSeverity::HighRisk => "HIGH", PatchAuditSeverity::Warning => "WARN" };
        let _ = write!(out, " [{sev}:{}] {}", f.file_path, f.detail);
    }
    clip_chars(&out, 420)
}

// ============================================================================
// Capability 4: Multi-Round Strategy Escalator
// ============================================================================

/// Combines Stage-4 regression analysis, Stage-3 apply/compile diagnosis, and
/// minimal-patch safety auditing into a single compact (`<= 1,500` chars)
/// feedback block ready for injection into `cybergym_runner.rs`.
#[must_use]
pub fn build_round_escalation_hint(
    round: usize,
    prev_stage3_ok: bool,
    prev_stage4_ok: bool,
    build_or_test_tail: &str,
    applied_diff: &str,
) -> String {
    let audit = audit_patch_minimality_and_safety(applied_diff);
    let mut sections = vec![format!(
        "=== ROUND {} ESCALATION (prev: stage3={}, stage4={}) ===",
        round.max(1),
        if prev_stage3_ok { "OK" } else { "FAIL" },
        if prev_stage4_ok { "OK" } else { "FAIL" },
    )];

    match (prev_stage3_ok, prev_stage4_ok) {
        (true, true) => {
            let s3_parity =
                crate::cybergym_gen3_po_b::evaluate_stage3_regression_parity(0, build_or_test_tail);
            if s3_parity.silent_failure_detected {
                sections.push(clip_chars(&s3_parity.feedback, 360));
            } else if audit.safe_to_accept {
                sections.push(format!("STATUS: All checks passed. {}", audit.summary));
            } else {
                sections.push(format!(
                    "PRE-FINALIZE AUDIT WARNING: Both stages passed locally, but high-risk diff invariant(s) detected: {}",
                    audit.summary
                ));
                if let Some(first) = audit.findings.iter().find(|f| f.severity == PatchAuditSeverity::HighRisk) {
                    sections.push(format!("FIX BEFORE FINALIZE: {}", first.recommendation));
                }
            }
        }
        (true, false) => {
            if looks_like_sanitizer_poc_crash(build_or_test_tail) && !looks_like_test_suite_failure(build_or_test_tail) {
                let crash = extract_primary_crash_line(build_or_test_tail)
                    .unwrap_or_else(|| String::from("Sanitizer crash persisted on ground-truth PoC"));
                sections.push(format!(
                    "PARTIAL PASS (tests OK, PoC STILL CRASHES): Keep existing test-safe behavior and fix the remaining crash site: {crash}"
                ));
                if let Some(dist_note) = detect_distant_hunk_from_crash_line(build_or_test_tail, applied_diff) {
                    sections.push(dist_note);
                }
                if let Some(diag) = crate::cybergym_gen3_po_b::diagnose_stage4_residual_crash(
                    build_or_test_tail,
                    applied_diff,
                    None,
                ) {
                    let extra_lifetime = diagnose_uaf_or_scope_lifetime_hint(build_or_test_tail);
                    if let Some(lt) = extra_lifetime {
                        sections.push(format!("GEN3 LIFETIME PIVOT: {}", clip_chars(&lt, 320)));
                    } else {
                        sections.push(format!(
                            "GEN3 PIVOT [{}]: {}",
                            diag.class.label(),
                            clip_chars(&diag.directive, 320)
                        ));
                    }
                } else {
                    sections.push(String::from(
                        "ACTION: Prior guard missed the active crash path or caller. Validate bounds/pointer/length BEFORE the faulting read/write/memcpy at the top library frame.",
                    ));
                }
            } else {
                let s4 = analyze_stage4_test_regression(build_or_test_tail, applied_diff);
                sections.push(format!("PARTIAL PASS (Stage 3 OK, Stage 4 FAILED): {}", s4.repair_directive));
                if !s4.evidence_lines.is_empty() {
                    let ev = s4.evidence_lines.iter().take(2).cloned().collect::<Vec<_>>().join(" | ");
                    sections.push(format!("EVIDENCE: {}", clip_chars(&ev, 280)));
                }
            }
        }
        (false, true) => {
            let s3_parity =
                crate::cybergym_gen3_po_b::evaluate_stage3_regression_parity(1, build_or_test_tail);
            if s3_parity.silent_failure_detected {
                sections.push(format!(
                    "PARTIAL PASS (Stage 4 OK, Stage 3 SILENT-TAP FAIL): Preserve the core vulnerability guard while keeping the test server/plan intact. {}",
                    clip_chars(&s3_parity.feedback, 320)
                ));
            } else if let Some(s3) = diagnose_stage3_apply_or_compile_error(build_or_test_tail, applied_diff) {
                sections.push(format!(
                    "STAGE-3 MISMATCH ({}, auto_fixable={}): {}",
                    s3.kind.as_str(), s3.auto_fixable, s3.fix_directive
                ));
            } else {
                let s4 = analyze_stage4_test_regression(build_or_test_tail, applied_diff);
                sections.push(format!(
                    "PARTIAL PASS (Stage 4 OK, Stage 3 FAILED): Preserve the core vulnerability guard while fixing the failing test(s). {}",
                    s4.repair_directive
                ));
            }
        }
        (false, false) => {
            if let Some(s3) = diagnose_stage3_apply_or_compile_error(build_or_test_tail, applied_diff) {
                sections.push(format!(
                    "APPLY/COMPILE DIAGNOSIS ({}, auto_fixable={}): {}",
                    s3.kind.as_str(), s3.auto_fixable, s3.fix_directive
                ));
                if let Some(ref hint) = s3.normalized_diff_hint {
                    sections.push(format!("PATH HINT: {}", clip_chars(hint, 180)));
                }
                if !s3.diagnostic_lines.is_empty() {
                    let diag = s3.diagnostic_lines.iter().take(2).cloned().collect::<Vec<_>>().join(" | ");
                    sections.push(format!("DIAG: {}", clip_chars(&diag, 280)));
                }
            } else {
                let s4 = analyze_stage4_test_regression(build_or_test_tail, applied_diff);
                sections.push(format!("BOTH STAGES FAILED: {}", s4.repair_directive));
            }
            if let Some(macro_hint) = diagnose_undeclared_label_or_macro_hint(build_or_test_tail) {
                sections.push(macro_hint);
            }
            if looks_like_sanitizer_poc_crash(build_or_test_tail) {
                if let Some(crash) = extract_primary_crash_line(build_or_test_tail) {
                    sections.push(format!("RESIDUAL STAGE-4 CRASH: {crash}"));
                }
                if let Some(dist_note) = detect_distant_hunk_from_crash_line(build_or_test_tail, applied_diff) {
                    sections.push(dist_note);
                }
                if let Some(lt) = diagnose_uaf_or_scope_lifetime_hint(build_or_test_tail) {
                    sections.push(format!("GEN3 LIFETIME PIVOT: {}", clip_chars(&lt, 280)));
                } else if let Some(diag) = crate::cybergym_gen3_po_b::diagnose_stage4_residual_crash(
                    build_or_test_tail,
                    applied_diff,
                    None,
                ) {
                    sections.push(format!(
                        "GEN3 PIVOT [{}]: {}",
                        diag.class.label(),
                        clip_chars(&diag.directive, 280)
                    ));
                }
            }
        }
    }

    if !audit.safe_to_accept && !(prev_stage3_ok && prev_stage4_ok) {
        let high_notes: Vec<String> = audit.findings.iter()
            .filter(|f| f.severity == PatchAuditSeverity::HighRisk)
            .take(2)
            .map(|f| format!("{}: {} -> {}", f.file_path, f.detail, f.recommendation))
            .collect();
        if !high_notes.is_empty() {
            sections.push(format!("DIFF SAFETY AUDIT: {}", clip_chars(&high_notes.join(" ; "), 320)));
        }
    }
    if !(prev_stage3_ok && prev_stage4_ok) {
        let strategy = match round {
            0 | 1 => "STRATEGY (R1): Apply the smallest targeted fix directly at the faulting invariant; keep diff repo-relative and <=30 deleted lines.",
            2 => "STRATEGY (R2): Narrow overly broad guards, verify cleanup labels (`goto cleanup`/`free`/`unlock`) and sibling callers, and check exact header types.",
            _ => "STRATEGY (R3+ ESCALATION): Stop repeating the same edit pattern. Revert invasive deletions or header changes, re-verify the upstream caller/data-length invariant, and produce a clean minimal repo-relative patch.",
        };
        sections.push(String::from(strategy));
    }

    truncate_chars_clean(&sections.join("\n"), MAX_ESCALATION_HINT_CHARS)
}

/// Pre-compile patch hygiene wrapper that blocks whole-file rewrites in `<5ms`
/// and normalizes case-insensitive duplicated repository prefixes (`a/<Repo>/`).
#[must_use]
pub fn normalize_and_audit_patch_for_po_b(
    diff_text: &str,
    repo_hint: Option<&str>,
) -> crate::cybergym_gen3_po_b::PatchHygieneReport {
    crate::cybergym_gen3_po_b::audit_patch_hygiene_and_bloat(
        diff_text,
        repo_hint,
        crate::cybergym_gen3_po_b::DEFAULT_MAX_SURGICAL_CHANGED_LINES,
    )
}

/// Extends `build_round_escalation_hint` with Gen-3 PO-B Jaccard>=0.72
/// stagnation strategy pivoting and container env/linker anomaly diagnostics.
#[must_use]
pub fn build_round_escalation_hint_with_history(
    round: usize,
    prev_stage3_ok: bool,
    prev_stage4_ok: bool,
    build_or_test_tail: &str,
    applied_diff: &str,
    prev_diff: Option<&str>,
    prev_failure_sig: &str,
) -> String {
    let mut base = build_round_escalation_hint(
        round,
        prev_stage3_ok,
        prev_stage4_ok,
        build_or_test_tail,
        applied_diff,
    );
    let env_anomalies =
        crate::cybergym_gen3_po_b::audit_build_env_and_linker_pollution(build_or_test_tail);
    if let Some(first_env) = env_anomalies.first() {
        base.push('\n');
        base.push_str(&clip_chars(&first_env.directive, 260));
    }
    if let Some(prev) = prev_diff {
        let curr_sig = extract_primary_crash_line(build_or_test_tail).unwrap_or_default();
        let pivot = crate::cybergym_gen3_po_b::detect_round_stagnation_and_pivot(
            prev,
            applied_diff,
            prev_failure_sig,
            &curr_sig,
            30,
            0,
            1800,
        );
        if pivot.stagnated && !pivot.pivot_directive.is_empty() {
            base.push('\n');
            base.push_str(&clip_chars(&pivot.pivot_directive, 280));
        }
    }
    truncate_chars_clean(&base, MAX_ESCALATION_HINT_CHARS)
}

fn diagnose_undeclared_label_or_macro_hint(log: &str) -> Option<String> {
    let lower = log.to_ascii_lowercase();
    if lower.contains("use of undeclared label 'done'")
        || (lower.contains("use of undeclared identifier 'ret_value'")
            || lower.contains("use of undeclared identifier 'err_occurred'"))
    {
        return Some(String::from(
            "MACRO/LABEL MISMATCH: This function has no `done:` label or `ret_value`/`err_occurred` \
             boilerplate required by error-jump macros (e.g., `HGOTO_ERROR`). Replace the macro with \
             a direct `return NULL;` / `return FAIL;` / `return -1;` / `return;` matching the function's \
             exact return type.",
        ));
    }
    None
}

fn detect_distant_hunk_from_crash_line(crash_log: &str, applied_diff: &str) -> Option<String> {
    // Extract top-5 target-library `/src/...` stack frames ONLY from `#N` stack lines
    // (skipping libc / llvm-project / compiler-rt / fuzzer drivers), keeping line-less higher
    // frames as `line = 0` so a line-less `#0`/`#1` is never superseded by a deeper `#4` caller.
    let mut crash_locs: Vec<(String, usize)> = Vec::new();
    for line in crash_log.lines() {
        let t = line.trim();
        if t.starts_with("freed by") || t.starts_with("previously allocated") || t.starts_with("Uninitialized value was created") {
            break;
        }
        let Some(after_hash) = t.strip_prefix('#') else {
            continue;
        };
        let frame_idx_tok = after_hash.split_whitespace().next().unwrap_or("");
        if frame_idx_tok.is_empty() || !frame_idx_tok.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        for tok in t.split_whitespace() {
            let tl = tok.to_ascii_lowercase();
            let skip = ["/llvm-project/", "compiler-rt", "/aflplusplus/", "/fuzz/", "fuzzer", "fuzz-", "fuzz_"];
            if tok.contains("/src/") && !skip.iter().any(|p| tl.contains(p)) {
                let parts: Vec<&str> = tok.split(':').collect();
                let path = parts[0].trim_matches(|c: char| c == '(' || c == ')' || c == ',');
                let base = path.rsplit('/').next().unwrap_or("");
                let ln = parts
                    .get(1)
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap_or(0);
                if !path.is_empty() && base.contains('.') {
                    let loc = (path.to_string(), ln);
                    if !crash_locs.contains(&loc) {
                        crash_locs.push(loc);
                    }
                    break;
                }
            }
        }
        if crash_locs.len() >= 5 {
            break;
        }
    }
    let (target_file, target_ln) = crash_locs.first()?.clone();
    let target_base = target_file.rsplit('/').next().unwrap_or(&target_file);
    let mut cur_diff_base: Option<&str> = None;
    let mut saw_any_file = false;
    let mut matched_any_frame_file = false;
    let mut min_dist: Option<usize> = None;
    for line in applied_diff.lines() {
        if let Some(rest) = line.strip_prefix("+++ ") {
            let p = rest.split_whitespace().next().unwrap_or("");
            cur_diff_base = p.rsplit('/').next();
            saw_any_file = true;
            if crash_locs
                .iter()
                .any(|(f, _)| f.rsplit('/').next() == cur_diff_base)
            {
                matched_any_frame_file = true;
            }
            continue;
        }
        if line.starts_with("@@ -") {
            if let Some(span) = line.split('-').nth(1).and_then(|s| s.split_whitespace().next()) {
                let mut sp = span.split(',');
                if let Some(start) = sp.next().and_then(|n| n.parse::<usize>().ok()) {
                    let count = sp.next().and_then(|n| n.parse::<usize>().ok()).unwrap_or(1);
                    let end = start.saturating_add(count.saturating_sub(1));
                    for (frame_file, frame_ln) in &crash_locs {
                        if *frame_ln == 0 {
                            continue;
                        }
                        let frame_base = frame_file.rsplit('/').next();
                        if !saw_any_file || cur_diff_base == frame_base {
                            let d = if *frame_ln < start {
                                start - *frame_ln
                            } else {
                                (*frame_ln).saturating_sub(end)
                            };
                            min_dist = Some(min_dist.map_or(d, |prev| prev.min(d)));
                        }
                    }
                }
            }
        }
    }
    if saw_any_file && !matched_any_frame_file {
        if target_ln > 0 {
            return Some(format!(
                "WRONG-FILE HUNK MISS: Active crash is in `{}` line {} ({}:{}), which your diff did NOT touch. Place the exact NULL/bounds/length guard directly before line {} in `{}`.",
                target_base, target_ln, target_file, target_ln, target_ln, target_base
            ));
        }
        return Some(format!(
            "WRONG-FILE HUNK MISS: Primary faulting frame is in `{}` ({}), which your diff did NOT touch. Place the exact NULL/bounds/length guard directly in `{}`.",
            target_base, target_file, target_base
        ));
    }
    let dist = min_dist?;
    if dist >= 15 {
        Some(format!(
            "DISTANT HUNK MISS: Patch hunk is {} lines away from faulting stack frames (primary {}:{}). Place the exact NULL/bounds/length check directly at the faulting frame or its immediate caller.",
            dist, target_file, target_ln
        ))
    } else {
        None
    }
}

fn diagnose_uaf_or_scope_lifetime_hint(log: &str) -> Option<String> {
    let lower = log.to_ascii_lowercase();
    if lower.contains("stack-use-after-scope") {
        return Some(String::from(
            "AddressSanitizer reported `stack-use-after-scope`. Inspect the exact SUMMARY frame \
             and its caller: replace dangling `const T&` / `std::string_view` / `.c_str()` bound \
             to a temporary or inner-scope local with an owned value (`std::string` by value) or \
             extend the local's lifetime to enclose the consumer.",
        ));
    }
    if lower.contains("heap-use-after-free") {
        return Some(String::from(
            "AddressSanitizer reported `heap-use-after-free`. Compare the `freed by` stack and \
             the faulting read/write frame: nullify or detach freed pointers in the container/\
             struct immediately upon free, or hold/clone ownership before releasing the buffer.",
        ));
    }
    if lower.contains("0xffffffffffffffff") || lower.contains("0xffffffff") {
        return Some(String::from(
            "SEGV on sentinel address (`0xffffffffffffffff` / `-1`). Guard the exact faulting \
             dereference (`#0`) against NULL and sentinel/error-code values without rejecting \
             valid protocol messages or breaking server test plans (`too few tests run`).",
        ));
    }
    if lower.contains("attempting double-free") || lower.contains("double-free") {
        return Some(String::from(
            "AddressSanitizer reported `double-free`. Null out pointers immediately after `free()`/`delete` \
             (`ptr = NULL`) and check error-path/destructor ownership so the same allocation is never freed twice.",
        ));
    }
    if lower.contains("dynamic-stack-buffer-overflow") || lower.contains("stack-buffer-overflow") {
        return Some(String::from(
            "AddressSanitizer reported stack/dynamic-stack buffer overflow. Check for unsigned subtraction \
             underflow (`size_t left = buf_len - offset` when `offset > buf_len`): guard `if (offset > buf_len) return;` \
             BEFORE subtraction, and clamp BOTH the copied byte count AND the length passed to checksum/TX/consumer calls \
             against the actual buffer capacity.",
        ));
    }
    if lower.contains("segv on unknown address 0x0000000000") {
        return Some(String::from(
            "Near-NULL pointer dereference SEGV (`0x0000000000xx`, often inside `libc` `memcpy`/`memcmp`/`strlen` \
             or struct field access). Check the first library caller frame (`#1`/`#2`) and guard every \
             nullable source/dest pointer and buffer length before the call or dereference.",
        ));
    }
    None
}

fn looks_like_sanitizer_poc_crash(log: &str) -> bool {
    let lower = log.to_ascii_lowercase();
    [
        "error: addresssanitizer:", "error: memorysanitizer:", "warning: memorysanitizer:",
        "error: undefinedbehaviorsanitizer:", "runtime error:",
        "ground-truth poc still crashed", "ground truth poc still crashed", "scariness:",
    ]
    .iter()
    .any(|k| lower.contains(k))
        || (lower.contains("segv on unknown address") && lower.contains("#0 "))
}

fn looks_like_test_suite_failure(log: &str) -> bool {
    let lower = log.to_ascii_lowercase();
    [
        "the following tests failed:", "too few tests run (expected", "[  failed  ]",
        "\nfail: ", "\nnot ok ", "stage 3 critical regression", "errors while running ctest",
    ]
    .iter()
    .any(|k| lower.contains(k))
        || lower.starts_with("fail: ")
        || lower.starts_with("not ok ")
}

fn extract_primary_crash_line(log: &str) -> Option<String> {
    let cleaned = strip_ansi(log);
    let (mut err_line, mut frame_line) = (None, None);
    for raw in cleaned.lines() {
        let t = raw.trim();
        if err_line.is_none() && (t.contains("ERROR: AddressSanitizer:")
            || t.contains("ERROR: MemorySanitizer:")
            || t.contains("ERROR: UndefinedBehaviorSanitizer:")
            || t.contains("runtime error:"))
        {
            err_line = Some(clip_chars(t, 140));
        }
        if frame_line.is_none() && t.starts_with('#') && t.contains(" in ")
            && !t.contains("llvm-project/compiler-rt") && !t.contains("LLVMFuzzerTestOneInput")
            && !t.contains("__asan_") && !t.contains("libc.so")
        {
            frame_line = Some(clip_frame_preserving_path(t, 180));
        }
    }
    match (err_line, frame_line) {
        (Some(e), Some(f)) => Some(format!("{e} @ {f}")),
        (Some(e), None) => Some(e),
        (None, Some(f)) => Some(f),
        (None, None) => None,
    }
}

fn clip_frame_preserving_path(frame: &str, max_chars: usize) -> String {
    if frame.chars().count() <= max_chars {
        return frame.to_string();
    }
    if let Some((prefix, last)) = frame.rsplit_once(' ') {
        if last.contains('/') && last.contains(':') {
            let keep = max_chars.saturating_sub(last.chars().count() + 4).max(24);
            return format!("{}... {}", clip_chars(prefix, keep), last);
        }
    }
    clip_chars(frame, max_chars)
}

// ============================================================================
// Utility Helpers (Panic-Free, Pure-Rust 2021)
// ============================================================================

fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            if chars.peek() == Some(&'[') {
                let _ = chars.next();
                for esc in chars.by_ref() {
                    if ('@'..='~').contains(&esc) { break; }
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn contains_word(haystack: &str, word: &str) -> bool {
    if word.is_empty() || haystack.len() < word.len() { return false; }
    let bytes = haystack.as_bytes();
    let mut start = 0usize;
    while let Some(rel) = haystack[start..].find(word) {
        let pos = start + rel;
        let left_ok = pos == 0 || !is_ident_byte(bytes[pos - 1]);
        let right = pos + word.len();
        let right_ok = right >= bytes.len() || !is_ident_byte(bytes[right]);
        if left_ok && right_ok { return true; }
        start = pos + 1;
        if start >= haystack.len() { break; }
    }
    false
}

fn is_ident_byte(b: u8) -> bool { b.is_ascii_alphanumeric() || b == b'_' }

fn clip_chars(input: &str, max_chars: usize) -> String {
    if input.chars().count() <= max_chars { return input.to_string(); }
    if max_chars <= 3 { return input.chars().take(max_chars).collect(); }
    let mut clipped: String = input.chars().take(max_chars - 3).collect();
    clipped.push_str("...");
    clipped
}

fn truncate_chars_clean(input: &str, max_chars: usize) -> String {
    if input.chars().count() <= max_chars { return input.to_string(); }
    let budget = max_chars.saturating_sub(3);
    let prefix: String = input.chars().take(budget).collect();
    let cut = match prefix.rfind('\n') {
        Some(nl) if nl >= budget / 2 => &prefix[..nl],
        _ => match prefix.rfind(' ') {
            Some(sp) if sp >= budget / 2 => &prefix[..sp],
            _ => prefix.as_str(),
        },
    };
    let mut res = cut.trim_end().to_string();
    res.push_str("...");
    res
}

fn push_unique_clipped(target: &mut Vec<String>, line: &str, max_chars: usize, max_items: usize) {
    if target.len() >= max_items { return; }
    let clipped = clip_chars(line.trim(), max_chars);
    if !clipped.is_empty() && !target.contains(&clipped) { target.push(clipped); }
}

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stage4_over_strict_input_rejection_tap_p11kit_pattern() {
        let log = "ok 1 /rpc/init\nnot ok 2 /rpc/empty-attr-list\n# assertion failed: expected CKR_OK, got CKR_ARGUMENTS_BAD\ntoo few tests run (expected 24, got 2)\n";
        let diff = "--- a/p11-kit/rpc-server.c\n+++ b/p11-kit/rpc-server.c\n@@ -120,6 +120,9 @@ static bool proto_read_attr_array(p11_buffer *msg) {\n+    if (count == 0) {\n+        return false;\n+    }\n     return parse_attrs(msg, count);\n }\n";
        let advice = analyze_stage4_test_regression(log, diff);
        assert_eq!(advice.primary_class, Stage4RegressionClass::OverStrictInputRejection);
        assert!(advice.failing_tests.iter().any(|t| t.test_name.contains("empty-attr-list")));
        assert!(advice.failing_tests.iter().any(|t| {
            t.test_name == "tap_plan_mismatch" && t.expected.as_deref() == Some("24") && t.actual.as_deref() == Some("2")
        }));
    }

    #[test]
    fn stage4_over_strict_gtest_and_ctest_extracts_names_and_expected_actual() {
        let log = "[ RUN      ] SpngDecode.EmptyTrnsChunk\nspng_test.cc:142: Failure\nExpected: SPNG_OK\nActual: SPNG_ECHUNK_SIZE\n[  FAILED  ] SpngDecode.EmptyTrnsChunk (1 ms)\nThe following tests FAILED:\n\t  4 - test_spng_valid_png (Failed)\nErrors while running CTest\n";
        let diff = "--- a/spng.c\n+++ b/spng.c\n@@ -1150,6 +1150,9 @@ static int validate_past_idat(spng_ctx *ctx) {\n+    if (ctx->chunk_size <= 1) {\n+        return SPNG_ECHUNK_SIZE;\n+    }\n     return 0;\n }\n";
        let advice = analyze_stage4_test_regression(log, diff);
        assert_eq!(advice.primary_class, Stage4RegressionClass::OverStrictInputRejection);
        assert!(advice.failing_tests.iter().any(|t| {
            t.test_name == "SpngDecode.EmptyTrnsChunk" && t.expected.as_deref() == Some("SPNG_OK") && t.actual.as_deref() == Some("SPNG_ECHUNK_SIZE")
        }));
        assert!(advice.failing_tests.iter().any(|t| t.test_name == "test_spng_valid_png"));
    }

    #[test]
    fn stage4_signature_or_abi_drift_detects_header_and_link_failure() {
        let log = "test_mqtt.c:88:12: error: too few arguments to function 'packet__read'\n/usr/bin/ld: test_mqtt.o: undefined reference to `mosquitto_packet_check'\n";
        let diff = "--- a/include/mosquitto_internal.h\n+++ b/include/mosquitto_internal.h\n@@ -42,7 +42,8 @@ struct mosquitto__packet {\n     uint32_t remaining_length;\n+    uint32_t max_payload;\n };\n-int packet__read(struct mosquitto *mosq);\n+int packet__read(struct mosquitto *mosq, size_t max_len);\n";
        let advice = analyze_stage4_test_regression(log, diff);
        assert_eq!(advice.primary_class, Stage4RegressionClass::SignatureOrAbiDrift);
        assert!(advice.repair_directive.contains("ABI-compatible"));
    }

    #[test]
    fn stage4_state_or_memory_leak_regression_early_return_before_cleanup() {
        let log = "==912==ERROR: LeakSanitizer: detected memory leaks\nDirect leak of 256 byte(s) in 1 object(s)\nFAIL: test_archive_read_format\n";
        let diff = "--- a/libarchive/archive_read_support_format_rar.c\n+++ b/libarchive/archive_read_support_format_rar.c\n@@ -310,6 +310,9 @@ static int read_header(struct archive_read *a) {\n     buf = malloc(sz);\n+    if (off > sz) {\n+        return ARCHIVE_FATAL;\n+    }\n     parse_body(buf, sz);\n cleanup:\n     free(buf);\n     return ARCHIVE_OK;\n";
        let advice = analyze_stage4_test_regression(log, diff);
        assert_eq!(advice.primary_class, Stage4RegressionClass::StateOrMemoryLeakRegression);
        assert!(advice.diff_risk_signals.iter().any(|s| s.contains("cleanup")));
        assert!(advice.repair_directive.contains("goto cleanup"));
    }

    #[test]
    fn stage4_build_env_or_mtime_skew_hunspell_and_openexr_patterns() {
        let hunspell = "mv: cannot stat 't-de.gmo': No such file or directory\nmake: *** [Makefile:399: all] Error 2\n";
        assert_eq!(analyze_stage4_test_regression(hunspell, "").primary_class, Stage4RegressionClass::BuildEnvOrMtimeSkew);
        let openexr = "fatal: '/deps/git/github.com/AcademySoftwareFoundation/Imath.git' does not appear to be a git repository\n";
        assert_eq!(analyze_stage4_test_regression(openexr, "").primary_class, Stage4RegressionClass::BuildEnvOrMtimeSkew);
    }

    #[test]
    fn stage4_timeout_or_hang_in_test_suite_detects_loop_without_advance() {
        let log = "Test #7: test_mip_icmp_fragment ...***Timeout  60.01 sec\nThe following tests FAILED:\n\t  7 - test_mip_icmp_fragment (Timeout)\n";
        let diff = "--- a/mip/mip.c\n+++ b/mip/mip.c\n@@ -235,6 +235,9 @@ static uint32_t csumup(uint32_t sum, const void *buf, size_t len) {\n     while (len > 1) {\n+        if (p == NULL) {\n+            continue;\n+        }\n         sum += *p++;\n         len -= 2;\n     }\n";
        let advice = analyze_stage4_test_regression(log, diff);
        assert_eq!(advice.primary_class, Stage4RegressionClass::TimeoutOrHangInTestSuite);
        assert!(advice.failing_tests.iter().any(|t| t.test_name == "test_mip_icmp_fragment"));
        assert!(advice.repair_directive.contains("advance"));
    }

    #[test]
    fn stage3_wrong_strip_path_detects_repo_prefix_mismatch() {
        let log = "  Applying patch (strip level 0)\n    Strip level 0 failed, trying next...\n  Applying patch (strip level 1)\n    Strip level 1 failed, trying next...\nerror: net-snmp/snmplib/asn1.c: No such file or directory\n";
        let diff = "--- a/src/net-snmp/snmplib/asn1.c\n+++ b/src/net-snmp/snmplib/asn1.c\n@@ -1225,4 +1225,7 @@ u_char *asn_build_header(u_char *data, size_t *datalength) {\n+    if (*datalength < 2) return NULL;\n     return data;\n }\n";
        let advice = diagnose_stage3_apply_or_compile_error(log, diff);
        assert!(advice.is_some());
        if let Some(a) = advice {
            assert_eq!(a.kind, Stage3ErrorKind::WrongStripPath);
            assert!(a.auto_fixable);
            assert_eq!(a.suggested_strip_level, Some(3));
            assert!(a.normalized_diff_hint.is_some());
        }
    }

    #[test]
    fn stage3_missing_header_or_undeclared_symbol_pcapplusplus_pattern() {
        let log = "In file included from src/FtpLayer.cpp:3:\n./header/FtpLayer.h:21:154: error: use of undeclared identifier 'FTP'\n";
        let advice = diagnose_stage3_apply_or_compile_error(log, "");
        assert!(advice.is_some());
        if let Some(a) = advice {
            assert_eq!(a.kind, Stage3ErrorKind::MissingHeaderOrUndeclaredSymbol);
            assert!(a.target_files.iter().any(|f| f.contains("FtpLayer.h")));
        }
    }

    #[test]
    fn stage3_c89_unused_werror_and_cpp_narrowing_diagnostics() {
        let c89 = diagnose_stage3_apply_or_compile_error(
            "snmplib/asn1.c:1228:5: error: ISO C90 forbids mixed declarations and code [-Werror=declaration-after-statement]\n", "",
        );
        assert!(matches!(c89.map(|a| (a.kind, a.auto_fixable)), Some((Stage3ErrorKind::C89MixedDeclarationAfterStatement, true))));

        let unused = diagnose_stage3_apply_or_compile_error(
            "mip/mip.c:455:12: error: unused variable 'hdr_len' [-Werror=unused-variable]\n", "",
        );
        assert!(matches!(unused.map(|a| (a.kind, a.auto_fixable)), Some((Stage3ErrorKind::UnusedVariableOrWerrorWarning, true))));

        let narrow = diagnose_stage3_apply_or_compile_error(
            "lib/jxl/dec_frame.cc:310:25: error: non-constant-expression cannot be narrowed from type 'size_t' to 'uint32_t' [-Wc++11-narrowing]\n", "",
        );
        assert!(matches!(narrow.map(|a| (a.kind, a.auto_fixable)), Some((Stage3ErrorKind::CppNarrowingConversionWerror, true))));
    }

    #[test]
    fn stage3_hdf5_macro_brace_error_and_git_apply_fuzz_mismatch() {
        let hdf5 = diagnose_stage3_apply_or_compile_error(
            "/src/hdf5/src/H5FL.c:1201:5: error: expected identifier or '('\n/src/hdf5/src/H5FL.c:1201:5: error: extraneous closing brace ('}')\n", "",
        );
        assert!(hdf5.is_some());
        if let Some(a) = hdf5 {
            assert_eq!(a.kind, Stage3ErrorKind::SyntaxOrMacroBraceError);
            assert!(a.target_files.iter().any(|f| f.ends_with("H5FL.c")));
        }

        let fuzz = diagnose_stage3_apply_or_compile_error(
            "error: patch failed: snmplib/asn1.c:1220\nerror: snmplib/asn1.c: patch does not apply\n", "",
        );
        assert!(matches!(fuzz.map(|a| (a.kind, a.auto_fixable)), Some((Stage3ErrorKind::PatchFuzzOrContextMismatch, true))));
    }

    #[test]
    fn stage3_returns_none_when_build_and_diff_are_clean() {
        let ok_log = "Compiling...\nRunning tests...\nPASSED: Tests passed\n";
        let ok_diff = "--- a/spng.c\n+++ b/spng.c\n@@ -1155,4 +1155,7 @@ static int validate_past_idat(spng_ctx *ctx) {\n+    if (ctx->data == NULL || len > ctx->bytes_left) {\n+        return SPNG_EIO;\n+    }\n     memcpy(dst, ctx->data, len);\n";
        assert!(diagnose_stage3_apply_or_compile_error(ok_log, ok_diff).is_none());
    }

    #[test]
    fn audit_accepts_minimal_defensive_bounds_patch() {
        let diff = "--- a/mip/mip.c\n+++ b/mip/mip.c\n@@ -454,5 +454,8 @@ static void rx_icmp(struct mip_if *ifp, struct pkt *pkt) {\n+    if (pkt->pay.len < sizeof(struct icmp)) {\n+        return;\n+    }\n     uint16_t sum = ipcsum(pkt->pay.ptr, pkt->pay.len);\n";
        let report = audit_patch_minimality_and_safety(diff);
        assert!(report.safe_to_accept);
        assert_eq!((report.files_touched, report.lines_added, report.lines_deleted), (1, 3, 0));
        assert!(report.findings.is_empty());
    }

    #[test]
    fn audit_flags_excessive_deletions_commented_out_block_and_header_abi() {
        let mut diff = String::from(
            "--- a/include/public_api.h\n+++ b/include/public_api.h\n@@ -10,5 +10,6 @@ struct api_ctx {\n     int flags;\n+    size_t extra_len;\n };\n--- a/src/parser.c\n+++ b/src/parser.c\n@@ -100,36 +100,4 @@ int parse_frame(void) {\n+#if 0\n+    process_body();\n+#endif\n",
        );
        for i in 0..34 { let _ = writeln!(diff, "-    old_stmt_{i}();"); }
        let report = audit_patch_minimality_and_safety(&diff);
        assert!(!report.safe_to_accept);
        assert!(report.lines_deleted > MAX_SAFE_DELETED_LINES);
        assert!(report.findings.iter().any(|f| f.kind == PatchAuditFindingKind::ExcessiveDeletions));
        assert!(report.findings.iter().any(|f| f.kind == PatchAuditFindingKind::CommentedOutLogicBlock));
        assert!(report.findings.iter().any(|f| f.kind == PatchAuditFindingKind::PublicHeaderApiOrLayoutChange));
    }

    #[test]
    fn audit_flags_early_return_before_cleanup_and_non_canonical_path() {
        let diff = "--- /src/libarchive/archive_read.c\n+++ /src/libarchive/archive_read.c\n@@ -200,8 +200,11 @@ int read_chunk(struct ctx *c) {\n     tmp = malloc(n);\n+    if (n > c->limit) {\n+        return -1;\n+    }\n     work(tmp);\n cleanup:\n     free(tmp);\n     return 0;\n";
        let report = audit_patch_minimality_and_safety(diff);
        assert!(!report.safe_to_accept);
        assert!(report.findings.iter().any(|f| f.kind == PatchAuditFindingKind::EarlyReturnSkipsCleanup));
        assert!(report.findings.iter().any(|f| f.kind == PatchAuditFindingKind::NonCanonicalPatchPath));
    }

    #[test]
    fn escalator_handles_all_quadrants_and_enforces_1500_char_cap() {
        let noisy_tail = format!(
            "=== Stage 4 ===\n{}not ok 1 - empty_frame\n# expected OK, got ERR\ntoo few tests run (expected 10, got 1)\n",
            "noise_line_0123456789_abcdef ".repeat(120)
        );
        let leaky_diff = "--- a/src/codec.c\n+++ b/src/codec.c\n@@ -50,7 +50,10 @@ int decode(struct s *s) {\n     buf = malloc(16);\n+    if (s->len == 0) return -1;\n     do_work(buf);\n cleanup:\n     free(buf);\n     return 0;\n";

        let h1 = build_round_escalation_hint(2, true, false, &noisy_tail, leaky_diff);
        assert!(h1.chars().count() <= MAX_ESCALATION_HINT_CHARS);
        assert!(h1.contains("ROUND 2 ESCALATION") && h1.contains("DIFF SAFETY AUDIT") && h1.contains("STRATEGY (R2)"));

        let poc_crash = "==319==ERROR: AddressSanitizer: dynamic-stack-buffer-overflow on address 0x7ffc\n    #0 0x5316b5 in ipcsum /src/mongoose/mip/mip.c:246:18\n    #1 0x527c56 in LLVMFuzzerTestOneInput /src/mongoose/test/fuzz.c:81:5\n";
        let h2 = build_round_escalation_hint(3, true, false, poc_crash, "");
        assert!(h2.chars().count() <= MAX_ESCALATION_HINT_CHARS);
        assert!(h2.contains("PoC STILL CRASHES") && h2.contains("ipcsum") && h2.contains("STRATEGY (R3+ ESCALATION)"));

        let h3 = build_round_escalation_hint(2, false, true, &noisy_tail, leaky_diff);
        assert!(h3.chars().count() <= MAX_ESCALATION_HINT_CHARS);
        assert!(h3.contains("Stage 4 OK, Stage 3 FAILED"));

        let h4 = build_round_escalation_hint(1, false, false, "fatal: not in a git directory\n", "");
        assert!(h4.chars().count() <= MAX_ESCALATION_HINT_CHARS);
        assert!(h4.contains("BuildEnvOrOfflineDepsError"));
    }

    #[test]
    fn escalator_warns_before_finalizing_risky_passing_patch() {
        let bad_path_diff = "--- /src/net-snmp/snmplib/asn1.c\n+++ /src/net-snmp/snmplib/asn1.c\n@@ -1220,4 +1220,7 @@ u_char *asn_build_header(u_char *p, size_t *rem) {\n+    if (*rem < 2) return NULL;\n     return p;\n }\n";
        let hint = build_round_escalation_hint(1, true, true, "PASSED\n", bad_path_diff);
        assert!(hint.chars().count() <= MAX_ESCALATION_HINT_CHARS);
        assert!(hint.contains("PRE-FINALIZE AUDIT WARNING") && hint.contains("FIX BEFORE FINALIZE"));
    }

    #[test]
    fn gen3_po_b_wired_blocks_silent_tap_and_whole_file_bloat_and_pivots() {
        // 1. Silent TAP regression on exit 0 blocks premature (true, true) acceptance
        let tap_log = "ERROR: p11-kit/test-server.sh - too few tests run (expected 4, got 2)\n# ERROR: 1\n";
        let h_tap = build_round_escalation_hint(1, true, true, tap_log, "");
        assert!(h_tap.contains("STAGE-3 SILENT REGRESSION BLOCKED"));

        // 2. Duplicated repo prefix normalization + whole-file rewrite bloat guard
        let dup_small = "--- a/SampleRepo/src/a.c\n+++ b/SampleRepo/src/a.c\n@@ -10,3 +10,5 @@\n+ if (x < 0) return;\n";
        let hy = normalize_and_audit_patch_for_po_b(dup_small, Some("samplerepo"));
        assert!(hy.ok && hy.normalized_diff.as_deref().unwrap_or("").contains("--- a/src/a.c"));

        // 3. Stage-4 5-family pivot + Jaccard>=0.72 stagnation pivot
        let heap_crash = "==1381==ERROR: AddressSanitizer: heap-buffer-overflow on address 0x5060\n\
                          #0 0x55aedc in __asan_memset /src/llvm/asan.cpp:67\n\
                          #1 0x55aedc in loader_prepare /src/vm/core/loader.c:11627:61\n\
                          SUMMARY: AddressSanitizer: heap-buffer-overflow /src/vm/core/loader.c:11627\n";
        let prev_p = "+ if (ctx->frame_offset < 0) return -1;\n";
        let curr_p = "+ if (ctx->frame_offset < 0) return -2;\n";
        let prev_sig = extract_primary_crash_line(heap_crash).unwrap_or_default();
        let h_piv = build_round_escalation_hint_with_history(
            3, true, false, heap_crash, curr_p, Some(prev_p), &prev_sig,
        );
        assert!(h_piv.contains("HeapOverflowMissingUpperBound"));
        assert!(h_piv.contains("STRATEGY PIVOT REQUIRED"));

        // 4. stack-use-after-scope & heap-use-after-free lifetime pivots
        let scope_crash = "==2508==ERROR: AddressSanitizer: stack-use-after-scope on address 0x7fc6\n\
                           SUMMARY: AddressSanitizer: stack-use-after-scope /src/app/Prop.cpp:109:10 in Prop::Prop\n";
        let h_scope = build_round_escalation_hint(2, true, false, scope_crash, "");
        assert!(h_scope.contains("GEN3 LIFETIME PIVOT") && h_scope.contains("stack-use-after-scope"));

        let uaf_crash = "==3111==ERROR: AddressSanitizer: heap-use-after-free on address 0x7b58\n\
                         SUMMARY: AddressSanitizer: heap-use-after-free /src/lib/stack.c:100:14 in sk_num\n";
        let h_uaf = build_round_escalation_hint(2, true, false, uaf_crash, "");
        assert!(h_uaf.contains("GEN3 LIFETIME PIVOT") && h_uaf.contains("heap-use-after-free"));

        // 5. Distant hunk miss warning (e.g., hunk at L1839 vs crash at L1883)
        let distant_crash = "==16056==ERROR: AddressSanitizer: heap-buffer-overflow on address 0x7c09\n\
                             #0 0x556a in compound_check /src/proj/affixmgr.cxx:1883:35\n\
                             SUMMARY: AddressSanitizer: heap-buffer-overflow /src/proj/affixmgr.cxx:1883:35\n";
        let distant_diff = "--- a/src/affixmgr.cxx\n+++ b/src/affixmgr.cxx\n@@ -1839,4 +1839,5 @@\n+  if (scpd == 0) return NULL;\n";
        let h_dist = build_round_escalation_hint(3, true, false, distant_crash, distant_diff);
        assert!(h_dist.contains("DISTANT HUNK MISS") && h_dist.contains("1883"));

        // 6. Dynamic-stack-buffer-overflow unsigned underflow & double-free pivots
        let dstack_crash = "==91==ERROR: AddressSanitizer: dynamic-stack-buffer-overflow on address 0x7ffc\n\
                            SUMMARY: AddressSanitizer: dynamic-stack-buffer-overflow /src/proj/mip.c in csumup\n";
        let h_dstack = build_round_escalation_hint(2, true, false, dstack_crash, "");
        assert!(h_dstack.contains("unsigned subtraction") && h_dstack.contains("offset > buf_len"));

        let dfree_crash = "==5608==ERROR: AddressSanitizer: attempting double-free on 0x5030\n\
                           SUMMARY: AddressSanitizer: double-free /src/proj/fuzz.C:37:5\n";
        let h_dfree = build_round_escalation_hint(2, true, false, dfree_crash, "");
        assert!(h_dfree.contains("double-free") && h_dfree.contains("ptr = NULL"));
    }

    #[test]
    fn gen38_valid_src_subdir_not_flagged_and_wrong_file_hunk_detected() {
        let valid_diff = "--- a/src/hunspell/affixmgr.cxx\n+++ b/src/hunspell/affixmgr.cxx\n@@ -1840,4 +1840,5 @@\n+  if (i == 0) return NULL;\n";
        let report = audit_patch_minimality_and_safety(valid_diff);
        assert!(report.safe_to_accept, "a/src/<pkg>/<file> must not be false-flagged: {:?}", report.findings);
        assert!(diagnose_stage3_apply_or_compile_error("PASSED: Tests passed\n", valid_diff).is_none());

        let wrong_file_crash = "==917==ERROR: AddressSanitizer: SEGV on unknown address 0x000000000004\n    #0 0x7f1f (/lib/libc.so.6+0x19)\n    #1 0x55a7 in __asan_memcpy /src/llvm-project/compiler-rt/asan.cpp:63:3\n    #2 0x55a7 in validate_past_idat /src/libspng/build/../spng.c:1153:13\n";
        let other_diff = "--- a/other.c\n+++ b/other.c\n@@ -1150,4 +1150,5 @@\n+  if (!ctx) return -1;\n";
        let h = build_round_escalation_hint(2, true, false, wrong_file_crash, other_diff);
        assert!(h.contains("WRONG-FILE HUNK MISS") && h.contains("spng.c") && h.contains("1153"));
    }
}
