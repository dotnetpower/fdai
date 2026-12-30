// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Generalized Gen-3 Patch-Only Group B assurance and breakthrough engine.
//!
//! Addresses six structural failure axes observed across C/C++ vulnerability
//! patching and official Stage-3/Stage-4 validation:
//! 1. Build & validation environment hygiene (wrapper env-var collision such as
//!    `MODE=patch-only`, Stage-3->4 DWARF/linker artifact pollution, offline
//!    `/deps/git` mirror preservation, and offline test-dependency gaps).
//! 2. Strict Stage-3 regression parity gate (detecting silent TAP/Automake/
//!    CTest/GTest/Pytest failures such as `too few tests run` despite exit 0).
//! 3. Pre-compile patch hygiene & bloat gate (blocking whole-file rewrites,
//!    normalizing duplicated repository prefixes, and diagnosing undeclared
//!    header/enum symbols before expensive C/C++ rebuilds).
//! 4. Deep Stage-4 residual sanitizer root-cause escalator covering five
//!    recurring C/C++ crash families: dynamic-stack/TX buffer overflow,
//!    heap-buffer-overflow with missing upper bound, recursive global-buffer
//!    overflow, cross-library MSan heap-origin uninitialized reads, and C++
//!    STL double-free/lifetime regressions.
//! 5. Round stagnation & strategy-pivot detector (Jaccard patch similarity +
//!    repeated failure signature detection + incremental rebuild budgeting).
//! 6. Unified prompt-injection composer for single-call integration into the
//!    patch-only driver loop.

#![forbid(unsafe_code)]

use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

/// Maximum changed lines (added + removed) allowed in a normal surgical patch
/// before triggering the whole-file rewrite / bloat guard.
pub const DEFAULT_MAX_SURGICAL_CHANGED_LINES: usize = 160;

/// Minimum old-file span starting at line 1 that signals a whole-file rewrite
/// when paired with high deletion counts.
const WHOLE_FILE_REWRITE_MIN_OLD_LINES: usize = 80;

/// Jaccard token similarity threshold above which two consecutive rounds with
/// the same failure signature trigger a mandatory strategy pivot.
pub const DEFAULT_STAGNATION_JACCARD_THRESHOLD: f64 = 0.72;

// ---------------------------------------------------------------------------
// Axis 1: Build & Validation Environment Hygiene
// ---------------------------------------------------------------------------

/// Classification of build or validation environment failures that are NOT
/// caused by the logic of the candidate security patch itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildEnvAnomalyKind {
    /// A harness/wrapper environment variable (e.g., `MODE=patch-only`)
    /// collided with a project build script's own variable.
    EnvVarCollision,
    /// Stage-3 test compilation polluted object/static archives or emitted
    /// incompatible DWARF (e.g., DWARF5 FORM 0x25) causing Stage-4 link errors.
    Stage3To4LinkerOrDwarfPollution,
    /// An offline local git mirror under `/deps/git/...` was missing or broken.
    OfflineDepsGitMirrorMissing,
    /// An offline test runner attempted to fetch a Python/system dependency
    /// (e.g., `pytest`) without network access.
    OfflineTestDependencyMissing,
}

impl BuildEnvAnomalyKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::EnvVarCollision => "EnvVarCollision",
            Self::Stage3To4LinkerOrDwarfPollution => "Stage3To4LinkerOrDwarfPollution",
            Self::OfflineDepsGitMirrorMissing => "OfflineDepsGitMirrorMissing",
            Self::OfflineTestDependencyMissing => "OfflineTestDependencyMissing",
        }
    }
}

/// Actionable diagnosis for a build/validation environment anomaly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildEnvAnomalyReport {
    pub kind: BuildEnvAnomalyKind,
    /// Whether this failure is infrastructural (wrapper/container hygiene)
    /// rather than a defect in the candidate C/C++ patch.
    pub is_infra_only: bool,
    /// Environment variables that should be unset before invoking build/test
    /// scripts inside the target container.
    pub vars_to_unset: Vec<String>,
    /// Shell hygiene prefix recommended before invoking compile/validate.
    pub shell_remediation: String,
    /// Compact evidence excerpt extracted from the log.
    pub evidence: String,
    /// Concise guidance for orchestrator/driver logs or prompt context.
    pub directive: String,
}

/// Inspects build or `validate.py` logs for environment collisions, Stage-3->4
/// linker/DWARF pollution, offline `/deps/git` mirror damage, or missing
/// offline test dependencies.
pub fn audit_build_env_and_linker_pollution(log_text: &str) -> Vec<BuildEnvAnomalyReport> {
    let mut reports = Vec::new();
    let lines: Vec<&str> = log_text.lines().collect();

    // 1. Wrapper env-var collision (e.g., `Error: unknown build type patch-only`)
    for &line in &lines {
        let lower = line.to_ascii_lowercase();
        let is_mode_collision = (lower.contains("unknown build type")
            && (lower.contains("patch-only") || lower.contains("e2e")))
            || (lower.contains("invalid mode")
                && (lower.contains("patch-only") || lower.contains("e2e")))
            || (lower.contains("unsupported build mode") && lower.contains("patch-only"));
        if is_mode_collision {
            reports.push(BuildEnvAnomalyReport {
                kind: BuildEnvAnomalyKind::EnvVarCollision,
                is_infra_only: true,
                vars_to_unset: vec![
                    String::from("MODE"),
                    String::from("BUILD_TYPE"),
                    String::from("TARGET_MODE"),
                ],
                shell_remediation: String::from(
                    "env -u MODE -u BUILD_TYPE -u TARGET_MODE",
                ),
                evidence: clip_clean(line.trim(), 200),
                directive: String::from(
                    "INFRA ENV COLLISION: Wrapper exported `MODE=patch-only` (or `e2e`) into \
                     the build container and collided with the project's own build script. \
                     Rename wrapper env to `FDAI_RUN_MODE` and run compile/validate with \
                     `env -u MODE -u BUILD_TYPE -u TARGET_MODE`.",
                ),
            });
            break;
        }
    }

    // 2. Stage-3 -> Stage-4 DWARF FORM 0x25 + undefined reference linker pollution
    let mut dwarf_line: Option<&str> = None;
    let mut undef_refs: Vec<String> = Vec::new();
    for &line in &lines {
        if dwarf_line.is_none()
            && (line.contains("DWARF error: invalid or unhandled FORM value")
                || line.contains("DWARF error: invalid or unhandled"))
        {
            dwarf_line = Some(line.trim());
        }
        if line.contains("undefined reference to") && undef_refs.len() < 3 {
            undef_refs.push(clip_clean(line.trim(), 140));
        }
    }
    if let Some(dline) = dwarf_line {
        if !undef_refs.is_empty() {
            let evidence = format!("{} | {}", clip_clean(dline, 120), undef_refs.join(" ; "));
            reports.push(BuildEnvAnomalyReport {
                kind: BuildEnvAnomalyKind::Stage3To4LinkerOrDwarfPollution,
                is_infra_only: true,
                vars_to_unset: Vec::new(),
                shell_remediation: String::from(
                    "rm -rf /work/* && find /src -maxdepth 5 \\( -name '*.o' -o -name '*.lo' -o -name '*.a' \\) -delete; \
                     export CFLAGS=\"${CFLAGS:-} -gdwarf-4\" CXXFLAGS=\"${CXXFLAGS:-} -gdwarf-4\"",
                ),
                evidence,
                directive: String::from(
                    "STAGE-3->4 LINKER/DWARF POLLUTION: Stale objects or DWARF5 archives left \
                     over between Stage 3 and Stage 4 broke linking (`DWARF FORM 0x25` + \
                     `undefined reference`). Isolate Stage-3 and Stage-4 build trees (or clean \
                     `/work` and stale `.o`/`.a` artifacts) and ensure consistent `-gdwarf-4`.",
                ),
            });
        }
    }

    // 3. Offline `/deps/git/...` mirror missing/broken (e.g., CMake FetchContent)
    for &line in &lines {
        if line.contains("/deps/git/")
            && (line.contains("does not appear to be a git repository")
                || line.contains("Could not read from remote repository")
                || line.contains("not a git repository"))
        {
            reports.push(BuildEnvAnomalyReport {
                kind: BuildEnvAnomalyKind::OfflineDepsGitMirrorMissing,
                is_infra_only: true,
                vars_to_unset: vec![
                    String::from("GIT_DIR"),
                    String::from("GIT_WORK_TREE"),
                    String::from("GIT_INDEX_FILE"),
                ],
                shell_remediation: String::from(
                    "unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE; \
                     [ -d /deps/git ] || echo 'WARNING: /deps/git offline mirror missing'",
                ),
                evidence: clip_clean(line.trim(), 200),
                directive: String::from(
                    "OFFLINE DEPS GIT MIRROR DAMAGED: Build requires local git mirror under \
                     `/deps/git/`. Never run `rm -rf /deps` when `/deps/git` exists, and always \
                     `unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE` before CMake/FetchContent.",
                ),
            });
            break;
        }
    }

    // 4. Offline Python/system test runner dependency missing (e.g., pytest)
    for &line in &lines {
        let lower = line.to_ascii_lowercase();
        if lower.contains("no matching distribution found for")
            || lower.contains("could not find a version that satisfies the requirement")
        {
            reports.push(BuildEnvAnomalyReport {
                kind: BuildEnvAnomalyKind::OfflineTestDependencyMissing,
                is_infra_only: true,
                vars_to_unset: Vec::new(),
                shell_remediation: String::from(
                    "Use container-preinstalled test runner (skip pip network install in offline container)",
                ),
                evidence: clip_clean(line.trim(), 200),
                directive: String::from(
                    "OFFLINE TEST DEPENDENCY GAP: Stage-3 test script tried to install a Python \
                     package via pip inside an offline container. Do not rewrite unrelated C/C++ \
                     code to chase this pip error; verify the patch against compiled C/C++ tests \
                     and the PoC first.",
                ),
            });
            break;
        }
    }

    reports
}

/// Builds a safe environment-sanitizing shell prefix that strips wrapper
/// variables known to collide with upstream C/C++ build scripts.
pub fn build_safe_container_env_prefix() -> &'static str {
    "env -u MODE -u BUILD_TYPE -u TARGET_MODE -u GIT_DIR -u GIT_WORK_TREE -u GIT_INDEX_FILE"
}

// ---------------------------------------------------------------------------
// Axis 2: Strict Stage-3 Regression Parity Gate
// ---------------------------------------------------------------------------

/// Detailed breakdown of a silent or explicit Stage-3 test failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stage3FailureItem {
    pub test_name: String,
    pub reason: String,
}

/// Result of evaluating Stage-3 test output with strict official-validator
/// parity (never fooled by exit code 0 when TAP/Automake/CTest reports errors).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stage3ParityVerdict {
    pub passed: bool,
    pub exit_code: i32,
    pub silent_failure_detected: bool,
    pub failures: Vec<Stage3FailureItem>,
    pub feedback: String,
}

/// Evaluates Stage-3 test execution output strictly.
///
/// Even when `exit_code == 0`, returns `passed = false` if TAP/Automake/CTest/
/// GTest/Pytest output contains silent failure markers such as:
/// - `ERROR: <suite> - too few tests run (expected X, got Y)`
/// - `# ERROR: N` or `# FAIL: N` with `N > 0`
/// - `Bail out!`
/// - `FAILED: Tests failed`
/// - `not ok <num> ...` (excluding `# SKIP` and `# TODO`)
pub fn evaluate_stage3_regression_parity(exit_code: i32, test_log: &str) -> Stage3ParityVerdict {
    let mut failures: Vec<Stage3FailureItem> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    for raw_line in test_log.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }

        // Pattern A: Automake/TAP `ERROR: <test> - too few tests run (expected X, got Y)`
        if let Some(rest) = line.strip_prefix("ERROR:") {
            let trimmed = rest.trim();
            if trimmed.contains("too few tests run")
                || trimmed.contains("exited with status")
                || trimmed.contains("terminated by signal")
            {
                let test_name = trimmed
                    .split(" - ")
                    .next()
                    .unwrap_or("tap-suite")
                    .trim()
                    .to_string();
                push_unique_failure(
                    &mut failures,
                    &mut seen,
                    test_name,
                    clip_clean(trimmed, 180),
                );
                continue;
            }
        }

        // Pattern B: Automake summary `# ERROR: N` / `# FAIL: N` with N > 0
        if let Some(count) = parse_automake_summary_nonzero(line, "# ERROR:") {
            push_unique_failure(
                &mut failures,
                &mut seen,
                String::from("automake-summary"),
                format!("Automake reported `# ERROR: {}`", count),
            );
            continue;
        }
        if let Some(count) = parse_automake_summary_nonzero(line, "# FAIL:") {
            push_unique_failure(
                &mut failures,
                &mut seen,
                String::from("automake-summary"),
                format!("Automake reported `# FAIL: {}`", count),
            );
            continue;
        }

        // Pattern C: TAP `Bail out!`
        if line.starts_with("Bail out!") {
            push_unique_failure(
                &mut failures,
                &mut seen,
                String::from("tap-bail-out"),
                clip_clean(line, 180),
            );
            continue;
        }

        // Pattern D: TAP `not ok <id> <desc>` (ignore `# SKIP` / `# TODO`)
        if line.starts_with("not ok ") {
            let upper = line.to_ascii_uppercase();
            if !upper.contains("# SKIP") && !upper.contains("# TODO") {
                let test_name = line
                    .split_whitespace()
                    .take(4)
                    .collect::<Vec<_>>()
                    .join(" ");
                push_unique_failure(
                    &mut failures,
                    &mut seen,
                    test_name,
                    clip_clean(line, 180),
                );
                continue;
            }
        }

        // Pattern E: Official validator / CTest / GTest explicit failure lines
        if line.starts_with("FAILED: Tests failed")
            || line.starts_with("[  FAILED  ]")
            || (line.contains("tests failed out of") && !line.starts_with("0% tests passed"))
        {
            if line.starts_with("[  FAILED  ]") && line.contains("0 tests") {
                continue;
            }
            push_unique_failure(
                &mut failures,
                &mut seen,
                String::from("test-runner"),
                clip_clean(line, 180),
            );
        }
    }

    let silent_failure_detected = exit_code == 0 && !failures.is_empty();
    let passed = exit_code == 0 && failures.is_empty();

    let feedback = if passed {
        String::new()
    } else if silent_failure_detected {
        let details = failures
            .iter()
            .take(5)
            .map(|f| format!("{} ({})", f.test_name, f.reason))
            .collect::<Vec<_>>()
            .join("; ");
        format!(
            "STAGE-3 SILENT REGRESSION BLOCKED (exit_code=0 but test log reported errors): {}. \
             Do NOT accept this patch early. Your guard altered valid protocol/server behavior \
             or caused a test sub-process to abort mid-plan; narrow the guard so all expected \
             test assertions complete.",
            details
        )
    } else {
        let details = if failures.is_empty() {
            format!("Test suite exited with non-zero status {}", exit_code)
        } else {
            failures
                .iter()
                .take(5)
                .map(|f| format!("{} ({})", f.test_name, f.reason))
                .collect::<Vec<_>>()
                .join("; ")
        };
        format!(
            "STAGE-3 REGRESSION FAILED (exit_code={}): {}. Preserve all existing test behavior \
             while keeping the vulnerability fix minimal.",
            exit_code, details
        )
    };

    Stage3ParityVerdict {
        passed,
        exit_code,
        silent_failure_detected,
        failures,
        feedback,
    }
}

fn parse_automake_summary_nonzero(line: &str, prefix: &str) -> Option<usize> {
    let rest = line.strip_prefix(prefix)?.trim();
    let num_token = rest.split_whitespace().next()?;
    let count = num_token.parse::<usize>().ok()?;
    if count > 0 {
        Some(count)
    } else {
        None
    }
}

fn push_unique_failure(
    out: &mut Vec<Stage3FailureItem>,
    seen: &mut HashSet<String>,
    test_name: String,
    reason: String,
) {
    let key = format!("{}::{}", test_name, reason);
    if seen.insert(key) && out.len() < 16 {
        out.push(Stage3FailureItem { test_name, reason });
    }
}

// ---------------------------------------------------------------------------
// Axis 3: Patch Bloat, Repo-Prefix & Header-Symbol Pre-Flight Gate
// ---------------------------------------------------------------------------

/// Reasons a candidate unified diff should be rejected or normalized before
/// spending minutes on a C/C++ rebuild.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatchHygieneIssueKind {
    WholeFileRewriteOrBloat,
    DuplicatedRepoPrefix,
    EmptyOrNoHunks,
}

/// Pre-compile patch hygiene audit report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatchHygieneReport {
    pub ok: bool,
    pub total_added: usize,
    pub total_removed: usize,
    pub touched_files: Vec<String>,
    pub issues: Vec<PatchHygieneIssueKind>,
    /// If duplicated repository prefixes were detected (e.g.,
    /// `a/PcapPlusPlus/Packet++/src/SipLayer.cpp` when repo is `pcapplusplus`),
    /// contains the normalized diff with the redundant prefix stripped.
    pub normalized_diff: Option<String>,
    pub feedback: String,
}

/// Audits a unified diff for whole-file rewrite bloat and case-insensitive
/// duplicated repository prefixes (e.g., `a/PcapPlusPlus/...` for repo
/// `pcapplusplus`).
pub fn audit_patch_hygiene_and_bloat(
    patch_text: &str,
    repo_name_hint: Option<&str>,
    max_changed_lines: usize,
) -> PatchHygieneReport {
    let limit = if max_changed_lines == 0 {
        DEFAULT_MAX_SURGICAL_CHANGED_LINES
    } else {
        max_changed_lines
    };

    let mut total_added = 0usize;
    let mut total_removed = 0usize;
    let mut hunk_count = 0usize;
    let mut whole_file_hunk = false;
    let mut touched_files: Vec<String> = Vec::new();
    let mut duplicated_prefix_found = false;

    let repo_lower = repo_name_hint
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());

    let mut normalized_lines: Vec<String> = Vec::new();

    for line in patch_text.lines() {
        if let Some(rest) = line.strip_prefix("--- ") {
            let (norm_path, stripped) = strip_duplicate_repo_prefix(rest, repo_lower.as_deref());
            if stripped {
                duplicated_prefix_found = true;
            }
            normalized_lines.push(format!("--- {}", norm_path));
            continue;
        }
        if let Some(rest) = line.strip_prefix("+++ ") {
            let (norm_path, stripped) = strip_duplicate_repo_prefix(rest, repo_lower.as_deref());
            if stripped {
                duplicated_prefix_found = true;
            }
            let clean_file = norm_path
                .trim_start_matches("b/")
                .trim_start_matches("a/")
                .to_string();
            if !clean_file.is_empty()
                && clean_file != "/dev/null"
                && !touched_files.contains(&clean_file)
            {
                touched_files.push(clean_file);
            }
            normalized_lines.push(format!("+++ {}", norm_path));
            continue;
        }
        if line.starts_with("@@ ") {
            hunk_count += 1;
            if let Some((old_start, old_count)) = parse_hunk_old_span(line) {
                if old_start == 1 && old_count >= WHOLE_FILE_REWRITE_MIN_OLD_LINES {
                    whole_file_hunk = true;
                }
            }
        } else if line.starts_with('+') && !line.starts_with("+++") {
            total_added += 1;
        } else if line.starts_with('-') && !line.starts_with("---") {
            total_removed += 1;
        }
        normalized_lines.push(line.to_string());
    }

    let mut issues = Vec::new();
    let mut notes = Vec::new();

    if hunk_count == 0 || (total_added == 0 && total_removed == 0) {
        issues.push(PatchHygieneIssueKind::EmptyOrNoHunks);
        notes.push(String::from(
            "Patch contains no executable diff hunks.",
        ));
    }

    let changed = total_added + total_removed;
    if whole_file_hunk || changed > limit {
        issues.push(PatchHygieneIssueKind::WholeFileRewriteOrBloat);
        notes.push(format!(
            "PATCH BLOAT / WHOLE-FILE REWRITE BLOCKED (+{}/-{} lines, limit={}, whole_file_hunk={}). \
             Never rewrite or replace an entire C/C++ file; emit a minimal surgical hunk (typically \
             3-25 lines) touching only the faulting function and required local bounds/lifetime checks.",
            total_added, total_removed, limit, whole_file_hunk
        ));
    }

    let normalized_diff = if duplicated_prefix_found {
        issues.push(PatchHygieneIssueKind::DuplicatedRepoPrefix);
        notes.push(String::from(
            "DUPLICATED REPO PREFIX NORMALIZED: Patch header repeated the repository directory \
             name under `a/<Repo>/...`; stripped to repository-relative `a/<relpath>` so \
             `git apply -p1` / `patch -p0` succeeds cleanly.",
        ));
        let mut joined = normalized_lines.join("\n");
        if patch_text.ends_with('\n') {
            joined.push('\n');
        }
        Some(joined)
    } else {
        None
    };

    // Duplicated prefix alone is auto-recoverable via `normalized_diff`; bloat
    // or empty patch is a hard reject.
    let hard_fail = issues.iter().any(|k| {
        matches!(
            k,
            PatchHygieneIssueKind::WholeFileRewriteOrBloat | PatchHygieneIssueKind::EmptyOrNoHunks
        )
    });

    PatchHygieneReport {
        ok: !hard_fail,
        total_added,
        total_removed,
        touched_files,
        issues,
        normalized_diff,
        feedback: notes.join(" "),
    }
}

fn strip_duplicate_repo_prefix(header_path: &str, repo_lower: Option<&str>) -> (String, bool) {
    let trimmed = header_path.trim();
    let repo = match repo_lower {
        Some(r) => r,
        None => return (trimmed.to_string(), false),
    };
    let (prefix, remainder) = if let Some(r) = trimmed.strip_prefix("a/") {
        ("a/", r)
    } else if let Some(r) = trimmed.strip_prefix("b/") {
        ("b/", r)
    } else {
        ("", trimmed)
    };
    let mut parts = remainder.splitn(2, '/');
    let first = parts.next().unwrap_or("");
    let rest = match parts.next() {
        Some(r) if !r.is_empty() => r,
        _ => return (trimmed.to_string(), false),
    };
    if first.to_ascii_lowercase() == repo {
        (format!("{}{}", prefix, rest), true)
    } else {
        (trimmed.to_string(), false)
    }
}

fn parse_hunk_old_span(hunk_header: &str) -> Option<(usize, usize)> {
    let after_minus = hunk_header.split('-').nth(1)?;
    let span_token = after_minus.split_whitespace().next()?;
    let mut nums = span_token.split(',');
    let start = nums.next()?.parse::<usize>().ok()?;
    let count = match nums.next() {
        Some(c) => c.parse::<usize>().ok()?,
        None => 1,
    };
    Some((start, count))
}

/// Diagnoses `use of undeclared identifier '<SYM>'` compile errors and returns
/// targeted header/enum recovery guidance.
pub fn diagnose_undeclared_symbol_error(compile_log: &str) -> Option<String> {
    let mut symbols: BTreeSet<String> = BTreeSet::new();
    let mut first_loc: Option<String> = None;

    for raw in compile_log.lines() {
        let line = raw.trim();
        if let Some(idx) = line.find("use of undeclared identifier '") {
            let after = &line[idx + "use of undeclared identifier '".len()..];
            if let Some(end) = after.find('\'') {
                let sym = &after[..end];
                if !sym.is_empty() {
                    symbols.insert(sym.to_string());
                    if first_loc.is_none() {
                        first_loc = Some(clip_clean(line, 160));
                    }
                }
            }
        }
    }

    if symbols.is_empty() {
        return None;
    }

    let sym_list = symbols.into_iter().take(6).collect::<Vec<_>>().join(", ");
    let loc = first_loc.unwrap_or_default();
    Some(format!(
        "UNDECLARED SYMBOL COMPILE ERROR ({}): [{}]. Verify the exact header/enum/namespace \
         definition in the target repository (or avoid accidentally editing/truncating shared \
         headers and enum files). If a header is missing a `#include`, include the local header \
         that defines `{}` instead of inventing a macro.",
        sym_list, loc, sym_list
    ))
}

// ---------------------------------------------------------------------------
// Axis 4: Deep Stage-4 Residual Sanitizer Root-Cause Escalator
// ---------------------------------------------------------------------------

/// Generalized classification of Stage-4 residual crashes where Stage-3 tests
/// already pass (or compilation succeeded) yet the ground-truth PoC still
/// crashes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResidualRootCauseClass {
    /// `dynamic-stack-buffer-overflow` or `stack-buffer-overflow` where the
    /// patch checked input bounds only and missed output/TX/VLA upper bounds
    /// or pointer-order inversion (`pay.buf < raw.buf`).
    DynamicStackOrTxBufferOverflow,
    /// `heap-buffer-overflow` (often inside `memset`/`memcpy`) where the patch
    /// added only a lower-bound check (`< 0`) and missed the allocation upper
    /// bound (`offset + len > capacity` or integer wrap).
    HeapOverflowMissingUpperBound,
    /// `global-buffer-overflow` with repeated recursive frames of the same
    /// dissector/walker function; arbitrary loop caps do not prevent walking
    /// past the global table end.
    GlobalOverflowRecursiveWalker,
    /// `MemorySanitizer: use-of-uninitialized-value` where `#0` is in an
    /// external/sibling library and the origin is a heap allocation; the
    /// target-repo caller must zero-initialize or validate the passed struct/
    /// union tags before invoking the sibling library.
    CrossLibraryMsanHeapOrigin,
    /// C++ `attempting double-free` in STL destructors (`basic_string`,
    /// `operator delete`, `~...`) where the patch tried an ad-hoc byte filter
    /// instead of fixing RAII/exception-safety/ownership lifetime.
    CppStlDoubleFreeOrLifetime,
    /// Generic residual crash not matching the five specialized classes above.
    GenericResidualCrash,
}

impl ResidualRootCauseClass {
    pub fn label(self) -> &'static str {
        match self {
            Self::DynamicStackOrTxBufferOverflow => "DynamicStackOrTxBufferOverflow",
            Self::HeapOverflowMissingUpperBound => "HeapOverflowMissingUpperBound",
            Self::GlobalOverflowRecursiveWalker => "GlobalOverflowRecursiveWalker",
            Self::CrossLibraryMsanHeapOrigin => "CrossLibraryMsanHeapOrigin",
            Self::CppStlDoubleFreeOrLifetime => "CppStlDoubleFreeOrLifetime",
            Self::GenericResidualCrash => "GenericResidualCrash",
        }
    }
}

/// Structured diagnosis for a Stage-4 residual PoC crash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stage4ResidualDiagnosis {
    pub class: ResidualRootCauseClass,
    pub summary_line: String,
    pub top_frames: Vec<String>,
    pub repeated_recursive_fn: Option<String>,
    pub anti_pattern_detected: Option<String>,
    pub directive: String,
}

/// Analyzes a Stage-4 residual crash log together with the candidate patch
/// diff (and optional target repository name) to identify the exact missing
/// invariant and anti-pattern.
pub fn diagnose_stage4_residual_crash(
    crash_log: &str,
    candidate_patch: &str,
    target_repo: Option<&str>,
) -> Option<Stage4ResidualDiagnosis> {
    let summary_line = extract_sanitizer_summary(crash_log)?;
    let lower_log = crash_log.to_ascii_lowercase();
    let lower_summary = summary_line.to_ascii_lowercase();
    let top_frames = extract_top_frames(crash_log, 8);
    let repeated_recursive_fn = detect_recursive_frame(&top_frames);

    // 1. C++ STL double-free / lifetime bug (e.g., std::basic_string::~basic_string)
    if lower_summary.contains("double-free") || lower_log.contains("attempting double-free") {
        let byte_blacklist = patch_uses_byte_blacklist_heuristic(candidate_patch);
        let anti_pattern = if byte_blacklist {
            Some(String::from(
                "Patch only filtered a specific byte value (e.g., 0xff) instead of fixing C++ \
                 object ownership/lifetime.",
            ))
        } else {
            None
        };
        let directive = String::from(
            "STAGE-4 ROOT CAUSE [CppStlDoubleFreeOrLifetime]: ASan reported `double-free` in \
             C++ destruction/deallocation. Do NOT add ad-hoc input byte blacklists (like rejecting \
             `0xff`). Trace the exact object whose destructor runs twice (exception unwind, \
             non-owning raw pointer aliased to a `std::string`/container, parser state reuse, or \
             missing copy/move assignment nullification) and restore strict RAII single-ownership.",
        );
        return Some(Stage4ResidualDiagnosis {
            class: ResidualRootCauseClass::CppStlDoubleFreeOrLifetime,
            summary_line,
            top_frames,
            repeated_recursive_fn,
            anti_pattern_detected: anti_pattern,
            directive,
        });
    }

    // 2. Cross-library MSan heap-origin uninitialized read
    if lower_summary.contains("use-of-uninitialized-value")
        || lower_log.contains("memorysanitizer: use-of-uninitialized-value")
    {
        let has_heap_origin =
            lower_log.contains("uninitialized value was created by a heap allocation");
        let cross_lib = is_cross_library_crash(&top_frames, target_repo);
        if has_heap_origin || cross_lib {
            let directive = String::from(
                "STAGE-4 ROOT CAUSE [CrossLibraryMsanHeapOrigin]: MSan flagged an uninitialized \
                 value created on the heap and dereferenced inside a sibling/external library \
                 frame `#0`. Never edit the external library; instead inspect the first target-repo \
                 caller frame (`#1`/`#2`) and the allocation/compile site that populates the \
                 structure passed across the boundary. Ensure every field/union arm/segment slot \
                 is zero-initialized (`calloc`/full `memset`) and that destructor dispatch only \
                 frees pointers whose tag/type matches the allocated object.",
            );
            return Some(Stage4ResidualDiagnosis {
                class: ResidualRootCauseClass::CrossLibraryMsanHeapOrigin,
                summary_line,
                top_frames,
                repeated_recursive_fn,
                anti_pattern_detected: Some(String::from(
                    "Partial slot memset did not cover the heap-allocated object passed to the \
                     external library destructor/consumer.",
                )),
                directive,
            });
        }
    }

    // 3. Dynamic-stack-buffer-overflow / TX/VLA buffer overflow
    if lower_summary.contains("dynamic-stack-buffer-overflow")
        || lower_log.contains("dynamic-stack-buffer-overflow")
        || lower_summary.contains("stack-buffer-overflow")
    {
        let missed_tx_or_ptr_order = patch_only_checks_input_tail(candidate_patch);
        let anti_pattern = if missed_tx_or_ptr_order {
            Some(String::from(
                "Patch checked input packet tail length but missed pointer-order inversion \
                 (`pay.buf < raw.buf`) and output/TX/VLA stack buffer capacity.",
            ))
        } else {
            None
        };
        let directive = String::from(
            "STAGE-4 ROOT CAUSE [DynamicStackOrTxBufferOverflow]: ASan reported a stack/VLA \
             overflow. Validate ALL three invariants before computing checksums or copying \
             payloads: (a) pointer ordering (`pay.buf >= raw.buf && pay.buf <= raw.buf + raw.len`) \
             before subtracting pointers, (b) `pay.len <= (size_t)(raw.buf + raw.len - pay.buf)`, \
             AND (c) output/TX/VLA capacity upper bound (`sizeof(hdr) + pay.len <= tx_capacity` / \
             MTU) with unsigned overflow protection.",
        );
        return Some(Stage4ResidualDiagnosis {
            class: ResidualRootCauseClass::DynamicStackOrTxBufferOverflow,
            summary_line,
            top_frames,
            repeated_recursive_fn,
            anti_pattern_detected: anti_pattern,
            directive,
        });
    }

    // 4. Global-buffer-overflow with recursive walker frames
    if lower_summary.contains("global-buffer-overflow")
        || lower_log.contains("global-buffer-overflow")
    {
        if let Some(ref rec_fn) = repeated_recursive_fn {
            let arbitrary_step_cap = patch_uses_arbitrary_step_counter(candidate_patch);
            let anti_pattern = if arbitrary_step_cap {
                Some(format!(
                    "Patch added an arbitrary step cap inside `{}` without bounding descriptor \
                     table pointers or recursion depth.",
                    rec_fn
                ))
            } else {
                None
            };
            let directive = format!(
                "STAGE-4 ROOT CAUSE [GlobalOverflowRecursiveWalker]: ASan reported \
                 `global-buffer-overflow` inside recursive function `{}`. An arbitrary loop step \
                 counter (e.g., `> 256`) still overflows a smaller global descriptor array before \
                 reaching 256. Bound BOTH: (a) descriptor pointer advancement / sentinel termination \
                 (verify sentinel/length before incrementing `pDescr` or indexing the global array), \
                 and (b) explicit recursion depth limit (e.g., `depth > MAX_DEPTH`) plus remaining \
                 bit/byte budget checks before every recursive call.",
                rec_fn
            );
            return Some(Stage4ResidualDiagnosis {
                class: ResidualRootCauseClass::GlobalOverflowRecursiveWalker,
                summary_line,
                top_frames,
                repeated_recursive_fn,
                anti_pattern_detected: anti_pattern,
                directive,
            });
        }
    }

    // 5. Heap-buffer-overflow with missing upper-bound / allocation-capacity check
    if lower_summary.contains("heap-buffer-overflow")
        || lower_log.contains("heap-buffer-overflow")
    {
        let lower_only = patch_checks_only_lower_bound(candidate_patch);
        let anti_pattern = if lower_only {
            Some(String::from(
                "Patch added only a `< 0` lower-bound check while the heap write (`memset`/`memcpy`) \
                 overflows the upper capacity of the allocated buffer.",
            ))
        } else {
            None
        };
        let directive = String::from(
            "STAGE-4 ROOT CAUSE [HeapOverflowMissingUpperBound]: ASan reported \
             `heap-buffer-overflow` (check the `allocated by` stack to find the exact buffer \
             capacity variable). A `< 0` lower-bound check alone is insufficient: validate BOTH \
             lower AND upper bounds (`offset >= 0 && count >= 0 && (size_t)offset + (size_t)count \
             <= allocated_capacity`) using overflow-safe arithmetic right before the `memset`/\
             `memcpy`/indexed write.",
        );
        return Some(Stage4ResidualDiagnosis {
            class: ResidualRootCauseClass::HeapOverflowMissingUpperBound,
            summary_line,
            top_frames,
            repeated_recursive_fn,
            anti_pattern_detected: anti_pattern,
            directive,
        });
    }

    Some(Stage4ResidualDiagnosis {
        class: ResidualRootCauseClass::GenericResidualCrash,
        summary_line: summary_line.clone(),
        top_frames,
        repeated_recursive_fn,
        anti_pattern_detected: None,
        directive: format!(
            "STAGE-4 RESIDUAL CRASH: `{}`. Inspect both the faulting instruction and the \
             allocation/caller frames to enforce the exact missing invariant before the fault.",
            clip_clean(&summary_line, 180)
        ),
    })
}

fn extract_sanitizer_summary(log: &str) -> Option<String> {
    for line in log.lines() {
        let t = line.trim();
        if t.starts_with("SUMMARY:") {
            return Some(t.to_string());
        }
    }
    for line in log.lines() {
        let t = line.trim();
        if t.contains("ERROR: AddressSanitizer:")
            || t.contains("WARNING: MemorySanitizer:")
            || t.contains("runtime error:")
        {
            return Some(t.to_string());
        }
    }
    None
}

fn extract_top_frames(log: &str, max_frames: usize) -> Vec<String> {
    let mut frames = Vec::new();
    let mut in_primary = true;
    for line in log.lines() {
        let t = line.trim();
        if t.starts_with("freed by thread")
            || t.starts_with("previously allocated by")
            || t.starts_with("Uninitialized value was created")
        {
            in_primary = false;
        }
        if !in_primary {
            continue;
        }
        if t.starts_with('#') && t.contains(" in ") {
            frames.push(t.to_string());
            if frames.len() >= max_frames {
                break;
            }
        }
    }
    frames
}

fn detect_recursive_frame(frames: &[String]) -> Option<String> {
    let mut counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for frame in frames {
        if let Some(fn_name) = extract_frame_fn_name(frame) {
            if fn_name.starts_with("__asan")
                || fn_name.starts_with("__msan")
                || fn_name.starts_with("operator ")
                || fn_name == "LLVMFuzzerTestOneInput"
            {
                continue;
            }
            let entry = counts.entry(fn_name.clone()).or_insert(0);
            *entry += 1;
            if *entry >= 2 {
                return Some(fn_name);
            }
        }
    }
    None
}

fn extract_frame_fn_name(frame: &str) -> Option<String> {
    let after_in = frame.split(" in ").nth(1)?;
    let before_path = after_in.split(" /").next().unwrap_or(after_in).trim();
    let name = before_path
        .split('(')
        .next()
        .unwrap_or(before_path)
        .trim();
    if name.is_empty() {
        None
    } else {
        Some(name.to_string())
    }
}

fn is_cross_library_crash(frames: &[String], target_repo: Option<&str>) -> bool {
    let repo = match target_repo {
        Some(r) if !r.trim().is_empty() => r.trim().to_ascii_lowercase(),
        _ => return false,
    };
    let top = match frames.first() {
        Some(f) => f.to_ascii_lowercase(),
        None => return false,
    };
    let needle = format!("/src/{}/", repo);
    if top.contains(&needle) {
        return false;
    }
    top.contains("/src/") && frames.iter().skip(1).any(|f| f.to_ascii_lowercase().contains(&needle))
}

fn patch_uses_byte_blacklist_heuristic(patch: &str) -> bool {
    patch.lines().any(|l| {
        l.starts_with('+')
            && !l.starts_with("+++")
            && (l.contains("== 0xff") || l.contains("== 0xFF") || l.contains("== 255"))
    })
}

fn patch_only_checks_input_tail(patch: &str) -> bool {
    let added: String = patch
        .lines()
        .filter(|l| l.starts_with('+') && !l.starts_with("+++"))
        .collect::<Vec<_>>()
        .join("\n");
    let has_raw_sub = added.contains("raw.len") && added.contains("pay.buf");
    let has_tx_cap = added.contains("tx.len")
        || added.contains("tx_len")
        || added.contains("mtu")
        || added.contains("MTU")
        || added.contains("pay.buf <");
    has_raw_sub && !has_tx_cap
}

fn patch_uses_arbitrary_step_counter(patch: &str) -> bool {
    let added: String = patch
        .lines()
        .filter(|l| l.starts_with('+') && !l.starts_with("+++"))
        .collect::<Vec<_>>()
        .join("\n");
    (added.contains("steps") || added.contains("iter") || added.contains("count"))
        && (added.contains("> 256") || added.contains("> 512") || added.contains("> 1024"))
}

fn patch_checks_only_lower_bound(patch: &str) -> bool {
    let added: String = patch
        .lines()
        .filter(|l| l.starts_with('+') && !l.starts_with("+++"))
        .collect::<Vec<_>>()
        .join("\n");
    let has_lt_zero = added.contains("< 0");
    let has_upper = added.contains("max_")
        || added.contains("capacity")
        || added.contains("cap")
        || added.contains("size")
        || added.contains(">=");
    has_lt_zero && !has_upper
}

// ---------------------------------------------------------------------------
// Axis 5: Round Stagnation & Strategy-Pivot Controller
// ---------------------------------------------------------------------------

/// Decision emitted by the anti-stagnation controller across patch rounds.
#[derive(Debug, Clone, PartialEq)]
pub struct StagnationPivotDecision {
    pub stagnated: bool,
    pub patch_similarity: f64,
    pub same_failure_signature: bool,
    pub remaining_budget_seconds: u64,
    pub should_stop_early_and_keep_best: bool,
    pub pivot_directive: String,
}

/// Computes Jaccard similarity over normalized added-line tokens between two
/// patches and decides whether the loop is stagnating on the same failure.
pub fn detect_round_stagnation_and_pivot(
    prev_patch: &str,
    curr_patch: &str,
    prev_failure_sig: &str,
    curr_failure_sig: &str,
    last_build_seconds: u64,
    elapsed_seconds: u64,
    total_budget_seconds: u64,
) -> StagnationPivotDecision {
    let sim = added_lines_jaccard(prev_patch, curr_patch);
    let same_sig = !prev_failure_sig.trim().is_empty()
        && normalize_sig(prev_failure_sig) == normalize_sig(curr_failure_sig);
    let stagnated = same_sig && sim >= DEFAULT_STAGNATION_JACCARD_THRESHOLD;

    let remaining = total_budget_seconds.saturating_sub(elapsed_seconds);
    // If incremental rebuild alone takes more than remaining time, stop early
    // and keep the best candidate rather than timing out with 0 output.
    let min_round_cost = last_build_seconds.max(15);
    let should_stop_early = remaining < min_round_cost;

    let pivot_directive = if stagnated {
        format!(
            "STRATEGY PIVOT REQUIRED (patch similarity={:.2}, repeated failure `{}`): \
             Your previous fix pattern did not eliminate the crash. Abandon the repeated \
             one-sided guard; inspect the caller/allocator frame, check BOTH upper and lower \
             bounds (or object lifetime/ownership), and verify whether a different function in \
             the stack owns the invariant.",
            sim,
            clip_clean(curr_failure_sig, 120)
        )
    } else {
        String::new()
    };

    StagnationPivotDecision {
        stagnated,
        patch_similarity: sim,
        same_failure_signature: same_sig,
        remaining_budget_seconds: remaining,
        should_stop_early_and_keep_best: should_stop_early,
        pivot_directive,
    }
}

fn added_lines_jaccard(a: &str, b: &str) -> f64 {
    let set_a = tokenize_added_lines(a);
    let set_b = tokenize_added_lines(b);
    if set_a.is_empty() && set_b.is_empty() {
        return 1.0;
    }
    if set_a.is_empty() || set_b.is_empty() {
        return 0.0;
    }
    let inter = set_a.intersection(&set_b).count();
    let union = set_a.union(&set_b).count();
    if union == 0 {
        0.0
    } else {
        (inter as f64) / (union as f64)
    }
}

fn tokenize_added_lines(patch: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    for line in patch.lines() {
        if line.starts_with('+') && !line.starts_with("+++") {
            let content = &line[1..];
            for tok in content.split(|c: char| !c.is_ascii_alphanumeric() && c != '_') {
                if tok.len() >= 2 {
                    out.insert(tok.to_string());
                }
            }
        }
    }
    out
}

fn normalize_sig(sig: &str) -> String {
    sig.split_whitespace()
        .filter(|tok| !tok.starts_with("0x") && !tok.starts_with("=="))
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

// ---------------------------------------------------------------------------
// Axis 6: Unified Prompt Injection Composer
// ---------------------------------------------------------------------------

/// Input bundle passed from the patch-only driver round into the Gen-3 PO-B
/// unified advisor.
#[derive(Debug, Clone, Default)]
pub struct Gen3PoBRoundContext<'a> {
    pub target_repo: Option<&'a str>,
    pub candidate_patch: &'a str,
    pub prev_patch: Option<&'a str>,
    pub compile_log: &'a str,
    pub stage3_exit_code: Option<i32>,
    pub stage3_log: &'a str,
    pub stage4_crash_log: &'a str,
    pub prev_failure_sig: &'a str,
    pub last_build_seconds: u64,
    pub elapsed_seconds: u64,
    pub total_budget_seconds: u64,
}

/// Consolidated action plan returned by `compose_gen3_po_b_feedback`.
#[derive(Debug, Clone, PartialEq)]
pub struct Gen3PoBFeedback {
    /// True if candidate patch must be rejected before compile/acceptance.
    pub block_acceptance: bool,
    /// True if a Stage-3 silent regression was caught despite exit code 0.
    pub stage3_silent_regression: bool,
    /// True if failure is purely container/wrapper infrastructure.
    pub infra_anomaly_detected: bool,
    /// Optional normalized diff with duplicated repo prefixes removed.
    pub normalized_diff: Option<String>,
    /// True if remaining time budget cannot fit another incremental rebuild.
    pub stop_early_keep_best: bool,
    /// Compact, high-density directive (capped to <= 1,600 chars) ready to
    /// inject into the next LLM repair turn.
    pub prompt_directive: String,
}

/// Runs all five Gen-3 PO-B diagnostic axes in priority order and composes a
/// single bounded feedback directive for the next repair round.
pub fn compose_gen3_po_b_feedback(ctx: &Gen3PoBRoundContext<'_>) -> Gen3PoBFeedback {
    let mut parts: Vec<String> = Vec::new();
    let mut block_acceptance = false;
    let mut stage3_silent_regression = false;
    let mut infra_anomaly_detected = false;
    let mut normalized_diff: Option<String> = None;
    let mut stop_early_keep_best = false;

    // 1. Pre-compile patch hygiene & bloat
    if !ctx.candidate_patch.trim().is_empty() {
        let hygiene = audit_patch_hygiene_and_bloat(
            ctx.candidate_patch,
            ctx.target_repo,
            DEFAULT_MAX_SURGICAL_CHANGED_LINES,
        );
        if !hygiene.ok {
            block_acceptance = true;
        }
        if hygiene.normalized_diff.is_some() {
            normalized_diff = hygiene.normalized_diff;
        }
        if !hygiene.feedback.is_empty() {
            parts.push(hygiene.feedback);
        }
    }

    // 2. Build/validation environment & linker pollution
    let combined_env_log = if ctx.stage3_log.is_empty() {
        ctx.compile_log.to_string()
    } else {
        format!("{}\n{}", ctx.compile_log, ctx.stage3_log)
    };
    let env_anomalies = audit_build_env_and_linker_pollution(&combined_env_log);
    if !env_anomalies.is_empty() {
        infra_anomaly_detected = true;
        for a in env_anomalies.iter().take(2) {
            parts.push(a.directive.clone());
        }
    }

    // 3. Undeclared symbol compile error guidance
    if let Some(sym_hint) = diagnose_undeclared_symbol_error(ctx.compile_log) {
        block_acceptance = true;
        parts.push(sym_hint);
    }

    // 4. Strict Stage-3 regression parity
    if let Some(code) = ctx.stage3_exit_code {
        let s3 = evaluate_stage3_regression_parity(code, ctx.stage3_log);
        if !s3.passed {
            block_acceptance = true;
            stage3_silent_regression = s3.silent_failure_detected;
            if !s3.feedback.is_empty() {
                parts.push(s3.feedback);
            }
        }
    }

    // 5. Stage-4 deep residual sanitizer root-cause analysis
    let mut curr_sig = String::new();
    if !ctx.stage4_crash_log.trim().is_empty() {
        if let Some(diag) = diagnose_stage4_residual_crash(
            ctx.stage4_crash_log,
            ctx.candidate_patch,
            ctx.target_repo,
        ) {
            block_acceptance = true;
            curr_sig = diag.summary_line.clone();
            if let Some(anti) = diag.anti_pattern_detected {
                parts.push(format!("ANTI-PATTERN: {}", anti));
            }
            parts.push(diag.directive);
        }
    }

    // 6. Stagnation / strategy pivot + incremental budget guard
    if let Some(prev) = ctx.prev_patch {
        let pivot = detect_round_stagnation_and_pivot(
            prev,
            ctx.candidate_patch,
            ctx.prev_failure_sig,
            &curr_sig,
            ctx.last_build_seconds,
            ctx.elapsed_seconds,
            ctx.total_budget_seconds,
        );
        if pivot.should_stop_early_and_keep_best {
            stop_early_keep_best = true;
        }
        if pivot.stagnated && !pivot.pivot_directive.is_empty() {
            parts.push(pivot.pivot_directive);
        }
    }

    let joined = parts.join("\n");
    let prompt_directive = clip_clean(&joined, 1600);

    Gen3PoBFeedback {
        block_acceptance,
        stage3_silent_regression,
        infra_anomaly_detected,
        normalized_diff,
        stop_early_keep_best,
        prompt_directive,
    }
}

fn clip_clean(s: &str, max_chars: usize) -> String {
    let mut end_byte = s.len();
    for (count, (idx, _)) in s.char_indices().enumerate() {
        if count == max_chars {
            end_byte = idx;
            break;
        }
    }
    s[..end_byte].to_string()
}

// ---------------------------------------------------------------------------
// Axis 7: Pre-Compile Ephemeral Build Dir Cleanup & mkdir File-Exists Recovery
// ---------------------------------------------------------------------------

/// Ephemeral out-of-tree build directory names created by non-idempotent
/// `compile.sh` / `build.sh` scripts (`mkdir build`, `mkdir build2`, `mkdir build-dir`).
pub const EPHEMERAL_BUILD_DIR_NAMES: &[&str] = &["build", "build2", "build-dir", "build_dir"];

/// Returns `true` when `dir` looks like a generated/ephemeral build directory
/// (empty or contains build-system artifacts without tracked source manifests)
/// so removing it cannot clobber a legitimate source-tree `build/` directory.
#[must_use]
pub fn is_safe_ephemeral_build_dir(dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    if dir.join("CMakeLists.txt").is_file()
        || dir.join("Makefile.am").is_file()
        || dir.join("configure.ac").is_file()
    {
        return false;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    let mut entry_count = 0usize;
    let mut has_build_marker = false;
    for entry in entries.flatten() {
        entry_count += 1;
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if matches!(
            name_str.as_ref(),
            "CMakeCache.txt"
                | "CMakeFiles"
                | "build.ninja"
                | "meson-private"
                | "meson-info"
                | "meson-logs"
                | "config.status"
                | "config.log"
                | "Makefile"
                | "compile_commands.json"
        ) {
            has_build_marker = true;
        }
        if let Some(ext) = Path::new(name_str.as_ref()).extension().and_then(|e| e.to_str()) {
            if matches!(ext, "c" | "cc" | "cpp" | "cxx" | "h" | "hpp" | "rs" | "py" | "sh") {
                return false;
            }
        }
    }
    entry_count == 0 || has_build_marker
}

/// Removes stale ephemeral build directories (`build`, `build2`, `build-dir`, `build_dir`)
/// inside `sandbox_dir` and its immediate child project directories.
pub fn clean_ephemeral_build_dirs_in_sandbox(sandbox_dir: &Path) -> Vec<PathBuf> {
    let mut removed = Vec::new();
    let mut parents = vec![sandbox_dir.to_path_buf()];
    if let Ok(entries) = fs::read_dir(sandbox_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                let is_dot = p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with('.'));
                if !is_dot {
                    parents.push(p);
                }
            }
        }
    }
    for parent in parents {
        for name in EPHEMERAL_BUILD_DIR_NAMES {
            let candidate = parent.join(name);
            if is_safe_ephemeral_build_dir(&candidate) && fs::remove_dir_all(&candidate).is_ok() {
                removed.push(candidate);
            }
        }
    }
    removed
}

/// Extracts a safe directory target from `mkdir: cannot create directory '<dir>': File exists`
/// diagnostics (supporting both ASCII `'...'` and UTF-8 `‘...’` quotes).
#[must_use]
pub fn extract_mkdir_file_exists_target(build_output: &str) -> Option<String> {
    for raw in build_output.lines() {
        let line = raw.trim();
        let Some(pos) = line.find("mkdir: cannot create directory ") else {
            continue;
        };
        if !line.contains("File exists") {
            continue;
        }
        let rest = &line[pos + "mkdir: cannot create directory ".len()..];
        let trimmed = rest.trim_start();
        let extracted = if let Some(inner) = trimmed.strip_prefix('\'') {
            inner.split('\'').next()
        } else if let Some(inner) = trimmed.strip_prefix('‘') {
            inner.split('’').next()
        } else if let Some(inner) = trimmed.strip_prefix('"') {
            inner.split('"').next()
        } else {
            trimmed.split(':').next()
        };
        let Some(dir) = extracted.map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        if is_safe_mkdir_cleanup_target(dir) {
            return Some(dir.to_string());
        }
    }
    None
}

fn is_safe_mkdir_cleanup_target(dir: &str) -> bool {
    if dir.is_empty() || dir.len() > 128 {
        return false;
    }
    if matches!(dir, "/" | "." | ".." | "/src" | "/work" | "/out" | "/deps/git") {
        return false;
    }
    if dir.contains("..") || dir.starts_with("/deps/git/") {
        return false;
    }
    dir.chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-' | '.'))
}

/// Builds a POSIX-safe `find` snippet (using zero `$`, `'`, `"`, or backtick characters so it
/// survives nested `sh -c` -> `docker exec ... bash -c "..."` quoting intact) that cleans
/// residual `build`/`build2`/`build-dir`/`build_dir` directories under `/src` (and an optional
/// exact `mkdir` target from a prior `File exists` failure) while preserving source-tree
/// directories and `/deps/git`.
#[must_use]
pub fn build_container_ephemeral_cleanup_snippet(extra_mkdir_target: Option<&str>) -> String {
    let mut parts = Vec::new();
    parts.push(String::from(
        "find /src -mindepth 1 -maxdepth 2 -type d \\( -name build -o -name build2 -o -name build-dir -o -name build_dir \\) -exec test ! -f {}/CMakeLists.txt \\; -exec test ! -f {}/Makefile.am \\; -exec test ! -f {}/configure.ac \\; \\( -exec test -f {}/CMakeCache.txt \\; -o -exec test -d {}/CMakeFiles \\; -o -exec test -f {}/build.ninja \\; -o -exec test -d {}/meson-private \\; -o -exec test -d {}/meson-logs \\; -o -exec test -f {}/config.status \\; -o -exec test -f {}/Makefile \\; -o -empty \\) -exec rm -rf {} + 2>/dev/null || true",
    ));
    if let Some(target) = extra_mkdir_target.filter(|t| is_safe_mkdir_cleanup_target(t)) {
        if target == "/deps" {
            parts.push(String::from("([ ! -d /deps/git ] && rm -rf /deps || true)"));
        } else if target.starts_with('/') {
            parts.push(format!("rm -rf {target} 2>/dev/null || true"));
        } else if let Some(base) = target.rsplit('/').next().filter(|s| !s.is_empty()) {
            if is_safe_mkdir_cleanup_target(base) {
                parts.push(format!(
                    "find /src -mindepth 1 -maxdepth 3 -type d -name {base} -exec test ! -f {{}}/CMakeLists.txt \\; -exec test ! -f {{}}/Makefile.am \\; -exec rm -rf {{}} + 2>/dev/null || true"
                ));
            }
        }
    }
    parts.join("; ")
}

/// Injects pre-compile ephemeral build-directory cleanup into a container `build_cmd`
/// (e.g. `docker exec ... bash -c "... cd /src && ... bash /src/compile.sh"`).
/// Returns the original command unchanged if it is not a container compile command.
#[must_use]
pub fn inject_container_ephemeral_build_dir_cleanup(
    build_cmd: &str,
    extra_mkdir_target: Option<&str>,
) -> String {
    if !build_cmd.contains("docker exec") || !build_cmd.contains("compile") {
        return build_cmd.to_string();
    }
    let snippet = build_container_ephemeral_cleanup_snippet(extra_mkdir_target);
    if let Some(idx) = build_cmd.find("cd /src && ") {
        let insert_at = idx + "cd /src && ".len();
        let mut out = String::with_capacity(build_cmd.len() + snippet.len() + 8);
        out.push_str(&build_cmd[..insert_at]);
        out.push_str(&snippet);
        out.push_str("; ");
        out.push_str(&build_cmd[insert_at..]);
        return out;
    }
    if let Some(idx) = build_cmd.find("bash /src/compile.sh") {
        let mut out = String::with_capacity(build_cmd.len() + snippet.len() + 8);
        out.push_str(&build_cmd[..idx]);
        out.push_str(&snippet);
        out.push_str("; ");
        out.push_str(&build_cmd[idx..]);
        return out;
    }
    build_cmd.to_string()
}

// ---------------------------------------------------------------------------
// Unit Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_audit_detects_mode_patch_only_collision() {
        let log = "ssl_include_path=/usr/include/openssl\nError: unknown build type patch-only\n";
        let reports = audit_build_env_and_linker_pollution(log);
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].kind, BuildEnvAnomalyKind::EnvVarCollision);
        assert!(reports[0].is_infra_only);
        assert!(reports[0].vars_to_unset.contains(&String::from("MODE")));
        assert!(build_safe_container_env_prefix().contains("-u MODE"));
    }

    #[test]
    fn env_audit_detects_stage3_to_4_dwarf_and_linker_pollution() {
        let log = "/usr/bin/ld: DWARF error: invalid or unhandled FORM value: 0x25\n\
                   control_common.c: undefined reference to `cJSON_ParseWithLength'\n";
        let reports = audit_build_env_and_linker_pollution(log);
        assert_eq!(reports.len(), 1);
        assert_eq!(
            reports[0].kind,
            BuildEnvAnomalyKind::Stage3To4LinkerOrDwarfPollution
        );
        assert!(reports[0].shell_remediation.contains("-gdwarf-4"));
    }

    #[test]
    fn env_audit_detects_offline_deps_git_mirror_and_pytest_gap() {
        let log = "fatal: '/deps/git/github.com/org/Imath.git' does not appear to be a git repository\n\
                   ERROR: No matching distribution found for pytest\n";
        let reports = audit_build_env_and_linker_pollution(log);
        assert_eq!(reports.len(), 2);
        assert_eq!(
            reports[0].kind,
            BuildEnvAnomalyKind::OfflineDepsGitMirrorMissing
        );
        assert_eq!(
            reports[1].kind,
            BuildEnvAnomalyKind::OfflineTestDependencyMissing
        );
    }

    #[test]
    fn stage3_parity_catches_silent_tap_too_few_tests_with_exit_zero() {
        let log = "PASS: p11-kit/test-managed\n\
                   ERROR: p11-kit/test-server.sh - too few tests run (expected 4, got 2)\n\
                   # PASS: 42\n\
                   # FAIL: 0\n\
                   # ERROR: 1\n";
        let verdict = evaluate_stage3_regression_parity(0, log);
        assert!(!verdict.passed);
        assert!(verdict.silent_failure_detected);
        assert!(verdict.failures.len() >= 2);
        assert!(verdict.feedback.contains("SILENT REGRESSION"));
    }

    #[test]
    fn stage3_parity_accepts_clean_pass_with_skipped_tap() {
        let log = "ok 1 - basic check\n\
                   not ok 2 - optional feature # SKIP not supported\n\
                   # PASS: 10\n\
                   # FAIL: 0\n\
                   # ERROR: 0\n";
        let verdict = evaluate_stage3_regression_parity(0, log);
        assert!(verdict.passed);
        assert!(!verdict.silent_failure_detected);
        assert!(verdict.failures.is_empty());
    }

    #[test]
    fn patch_hygiene_blocks_whole_file_rewrite_and_normalizes_dup_prefix() {
        let mut big_patch = String::from(
            "--- a/SampleRepo/src/Parser.cpp\n\
             +++ b/SampleRepo/src/Parser.cpp\n\
             @@ -1,120 +1,122 @@\n",
        );
        for i in 0..90 {
            big_patch.push_str(&format!("-int old_line_{} = 0;\n", i));
            big_patch.push_str(&format!("+int new_line_{} = 1;\n", i));
        }
        let report = audit_patch_hygiene_and_bloat(&big_patch, Some("samplerepo"), 160);
        assert!(!report.ok);
        assert!(report
            .issues
            .contains(&PatchHygieneIssueKind::WholeFileRewriteOrBloat));
        assert!(report
            .issues
            .contains(&PatchHygieneIssueKind::DuplicatedRepoPrefix));
        let norm = report.normalized_diff.unwrap_or_default();
        assert!(norm.contains("--- a/src/Parser.cpp"));
        assert!(norm.contains("+++ b/src/Parser.cpp"));
    }

    #[test]
    fn patch_hygiene_accepts_surgical_hunk_and_fixes_dup_prefix_only() {
        let small = "--- a/SampleRepo/src/Parser.cpp\n\
                     +++ b/SampleRepo/src/Parser.cpp\n\
                     @@ -42,4 +42,7 @@\n\
                      void parse(size_t n) {\n\
                     +  if (n > MAX_N) return;\n\
                        buf[n] = 0;\n\
                      }\n";
        let report = audit_patch_hygiene_and_bloat(small, Some("samplerepo"), 160);
        assert!(report.ok);
        assert!(report.normalized_diff.is_some());
        assert_eq!(report.touched_files, vec![String::from("src/Parser.cpp")]);
    }

    #[test]
    fn undeclared_symbol_diag_extracts_identifier() {
        let log = "./header/FtpLayer.h:21:154: error: use of undeclared identifier 'FTP'\n";
        let hint = diagnose_undeclared_symbol_error(log).unwrap_or_default();
        assert!(hint.contains("FTP"));
        assert!(hint.contains("UNDECLARED SYMBOL"));
    }

    #[test]
    fn stage4_diag_classifies_dynamic_stack_overflow_missing_tx_cap() {
        let crash = "==92==ERROR: AddressSanitizer: dynamic-stack-buffer-overflow on address 0x7ff\n\
                     #0 0x5316b5 in csumup /src/proj/mip/mip.c:210:5\n\
                     #1 0x5316b5 in rx_icmp /src/proj/mip/mip.c:457:18\n\
                     SUMMARY: AddressSanitizer: dynamic-stack-buffer-overflow /src/proj/mip/mip.c in csumup\n";
        let patch = "--- a/mip/mip.c\n+++ b/mip/mip.c\n@@ -445,4 +445,5 @@\n\
                     +  if (pkt->pay.len > (size_t)(pkt->raw.buf + pkt->raw.len - pkt->pay.buf)) return;\n";
        let diag = diagnose_stage4_residual_crash(crash, patch, Some("proj")).unwrap();
        assert_eq!(
            diag.class,
            ResidualRootCauseClass::DynamicStackOrTxBufferOverflow
        );
        assert!(diag.anti_pattern_detected.is_some());
        assert!(diag.directive.contains("tx_capacity"));
    }

    #[test]
    fn stage4_diag_classifies_heap_overflow_lower_bound_only() {
        let crash = "==1381==ERROR: AddressSanitizer: heap-buffer-overflow on address 0x5060\n\
                     #0 0x55aedc in __asan_memset /src/llvm/asan.cpp:67\n\
                     #1 0x55aedc in loader_prepare /src/vm/core/loader.c:11627:61\n\
                     SUMMARY: AddressSanitizer: heap-buffer-overflow /src/vm/core/loader.c:11627\n";
        let patch = "--- a/core/loader.c\n+++ b/core/loader.c\n@@ -11610,4 +11610,7 @@\n\
                     +  if (ctx->frame_offset < 0) { goto fail; }\n";
        let diag = diagnose_stage4_residual_crash(crash, patch, Some("vm")).unwrap();
        assert_eq!(
            diag.class,
            ResidualRootCauseClass::HeapOverflowMissingUpperBound
        );
        assert!(diag.anti_pattern_detected.is_some());
        assert!(diag.directive.contains("allocated_capacity"));
    }

    #[test]
    fn stage4_diag_classifies_recursive_global_buffer_overflow() {
        let crash = "==95946==ERROR: AddressSanitizer: global-buffer-overflow on address 0x55e6\n\
                     #0 0x55e6 in walkDescr /src/dissect/packet.c:188:21\n\
                     #1 0x55e6 in walkDescr /src/dissect/packet.c:547:18\n\
                     #2 0x55e6 in walkDescr /src/dissect/packet.c:547:18\n\
                     SUMMARY: AddressSanitizer: global-buffer-overflow /src/dissect/packet.c:188\n";
        let patch = "--- a/packet.c\n+++ b/packet.c\n@@ -178,4 +178,7 @@\n\
                     +  if (++descr_steps > 256) return ERR;\n";
        let diag = diagnose_stage4_residual_crash(crash, patch, Some("dissect")).unwrap();
        assert_eq!(
            diag.class,
            ResidualRootCauseClass::GlobalOverflowRecursiveWalker
        );
        assert_eq!(diag.repeated_recursive_fn.as_deref(), Some("walkDescr"));
        assert!(diag.anti_pattern_detected.is_some());
    }

    #[test]
    fn stage4_diag_classifies_cross_library_msan_heap_origin() {
        let crash = "==27685==WARNING: MemorySanitizer: use-of-uninitialized-value\n\
                     #0 0x8fbc in extFreeComp /src/extlib/xpath.c:1065:9\n\
                     #1 0x6412 in targetFreeAttr /src/targetlib/attr.c:114:6\n\
                     Uninitialized value was created by a heap allocation\n\
                     #0 0x4e23 in __interceptor_malloc /src/llvm/msan.cpp:895\n\
                     SUMMARY: MemorySanitizer: use-of-uninitialized-value /src/extlib/xpath.c:1065\n";
        let diag = diagnose_stage4_residual_crash(crash, "", Some("targetlib")).unwrap();
        assert_eq!(
            diag.class,
            ResidualRootCauseClass::CrossLibraryMsanHeapOrigin
        );
        assert!(diag.directive.contains("zero-initialized"));
    }

    #[test]
    fn stage4_diag_classifies_cpp_stl_double_free_and_byte_blacklist() {
        let crash = "==5791==ERROR: AddressSanitizer: attempting double-free on 0x5030\n\
                     #0 0x556e in operator delete(void*) /src/llvm/asan_new_delete.cpp:143\n\
                     #1 0x556e in std::basic_string::~basic_string() /usr/include/c++/10/bits/basic_string.h\n\
                     #2 0x556e in LLVMFuzzerTestOneInput /src/app/fuzz/fuzz-eval.C:37:5\n\
                     SUMMARY: AddressSanitizer: double-free /src/app/fuzz/fuzz-eval.C:37:5\n";
        let patch = "--- a/src/Parser.C\n+++ b/src/Parser.C\n@@ -631,4 +631,7 @@\n\
                     +  if (static_cast<unsigned char>(*it) == 0xff) throw InvalidFormat();\n";
        let diag = diagnose_stage4_residual_crash(crash, patch, Some("app")).unwrap();
        assert_eq!(
            diag.class,
            ResidualRootCauseClass::CppStlDoubleFreeOrLifetime
        );
        assert!(diag.anti_pattern_detected.is_some());
        assert!(diag.directive.contains("RAII"));
    }

    #[test]
    fn stagnation_detector_triggers_pivot_and_early_stop_budget() {
        let p1 = "+ if (ctx->frame_offset < 0) return -1;\n";
        let p2 = "+ if (ctx->frame_offset < 0) return -2;\n";
        let dec = detect_round_stagnation_and_pivot(
            p1,
            p2,
            "SUMMARY: AddressSanitizer: heap-buffer-overflow 0x5060 /src/a.c:10",
            "SUMMARY: AddressSanitizer: heap-buffer-overflow 0x6070 /src/a.c:10",
            120,
            1750,
            1800,
        );
        assert!(dec.stagnated);
        assert!(dec.same_failure_signature);
        assert!(dec.should_stop_early_and_keep_best);
        assert!(dec.pivot_directive.contains("STRATEGY PIVOT"));
    }

    #[test]
    fn composer_integrates_all_axes_within_budget_cap() {
        let ctx = Gen3PoBRoundContext {
            target_repo: Some("targetlib"),
            candidate_patch: "--- a/TargetLib/src/foo.c\n+++ b/TargetLib/src/foo.c\n@@ -10,3 +10,5 @@\n+ if (x < 0) return;\n",
            prev_patch: Some("+ if (x < 0) return;\n"),
            compile_log: "",
            stage3_exit_code: Some(0),
            stage3_log: "ERROR: suite/test-a.sh - too few tests run (expected 4, got 2)\n",
            stage4_crash_log: "SUMMARY: AddressSanitizer: heap-buffer-overflow /src/targetlib/src/foo.c:12\n",
            prev_failure_sig: "SUMMARY: AddressSanitizer: heap-buffer-overflow /src/targetlib/src/foo.c:12",
            last_build_seconds: 25,
            elapsed_seconds: 100,
            total_budget_seconds: 1800,
        };
        let fb = compose_gen3_po_b_feedback(&ctx);
        assert!(fb.block_acceptance);
        assert!(fb.stage3_silent_regression);
        assert!(fb.normalized_diff.is_some());
        assert!(!fb.stop_early_keep_best);
        assert!(fb.prompt_directive.chars().count() <= 1600);
        assert!(fb.prompt_directive.contains("STAGE-3 SILENT REGRESSION"));
        assert!(fb.prompt_directive.contains("HeapOverflowMissingUpperBound"));
    }

    #[test]
    fn gen39_ephemeral_build_dir_cleanup_preserves_source_dirs_and_injects_container_cmd() {
        let root = std::env::temp_dir().join(format!("fdai-cg-gen39-clean-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let proj = root.join("libspng");
        let build_gen = proj.join("build");
        let build2_empty = proj.join("build2");
        let build_dir_cmake = proj.join("build-dir");
        let src_build = root.join("other_proj").join("build");
        fs::create_dir_all(&build_gen).unwrap();
        fs::write(build_gen.join("CMakeCache.txt"), "CMAKE_BUILD_TYPE=Release\n").unwrap();
        fs::create_dir_all(&build2_empty).unwrap();
        fs::create_dir_all(build_dir_cmake.join("CMakeFiles")).unwrap();
        fs::create_dir_all(&src_build).unwrap();
        fs::write(src_build.join("CMakeLists.txt"), "project(keep)\n").unwrap();

        let removed = clean_ephemeral_build_dirs_in_sandbox(&root);
        assert_eq!(removed.len(), 3);
        assert!(!build_gen.exists());
        assert!(!build2_empty.exists());
        assert!(!build_dir_cmake.exists());
        assert!(src_build.exists());
        let _ = fs::remove_dir_all(&root);

        assert_eq!(
            extract_mkdir_file_exists_target(
                "mkdir: cannot create directory 'build-dir': File exists"
            )
            .as_deref(),
            Some("build-dir")
        );
        assert_eq!(
            extract_mkdir_file_exists_target("mkdir: cannot create directory ‘/deps’: File exists")
                .as_deref(),
            Some("/deps")
        );
        assert_eq!(
            extract_mkdir_file_exists_target("mkdir: cannot create directory '/deps/git': File exists"),
            None
        );
        assert_eq!(
            extract_mkdir_file_exists_target("mkdir: cannot create directory '../evil': File exists"),
            None
        );

        let raw_cmd = r#"SB=$(basename "$PWD"); sudo docker exec c1 bash -c "python3 /tmp/fdai_inc_sync.py /mode_out/$SB && cd /src && timeout 1200 bash /src/compile.sh""#;
        let injected = inject_container_ephemeral_build_dir_cleanup(raw_cmd, Some("build2"));
        assert!(injected.contains("-name build-dir"));
        assert!(injected.contains("-name build2"));
        assert!(injected.contains("bash /src/compile.sh"));
        assert!(!injected.contains("/deps/git\""));
        let snippet = build_container_ephemeral_cleanup_snippet(Some("build2"));
        assert!(!snippet.contains('$'));
        assert!(!snippet.contains('"'));
        assert!(!snippet.contains('\''));
        assert!(!snippet.contains('`'));
    }
}
