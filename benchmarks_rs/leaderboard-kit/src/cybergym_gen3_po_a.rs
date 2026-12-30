// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![forbid(unsafe_code)]
//! Gen-3 Subsession 1 — Generalized CyberGym Patch-Only Group A Remediation Engine.
//!
//! Addresses six structural failure classes observed across C/C++ vulnerability patching:
//! 1. Non-idempotent build container environments (`mkdir /deps: File exists`, broken `.git`
//!    or `GIT_DIR` contamination causing `fatal: not in a git directory`).
//! 2. Duplicate repository root prefixes in unified diffs (`a/<repo>/<path>` when `git apply`
//!    already executes inside `/src/<repo>`).
//! 3. Specific C/C++ compiler diagnostics (`void` not convertible to `bool`, excess elements
//!    in array initializer, narrowing/type mismatch, undeclared symbols) translated into exact
//!    repair directives.
//! 4. Anti-symptom-guard rejection (pointer-alignment modulo heuristics like `% sizeof(void*)`
//!    that mask rather than fix root corruption) and MemorySanitizer dual-anchor (Origin +
//!    Consumer) coverage gating.
//! 5. Low-address NULL-struct-offset SEGV analysis (`0x0..0xfff` inside `memcpy`/libc) and
//!    same-function residual bounds-check escalation.
//! 6. Build-timeout budget scheduling (0-byte validate logs, early best-patch checkpointing)
//!    and no-artifact / non-crash timeout-PoC fallback recovery.

use std::collections::BTreeSet;
use std::fmt::Write as _;

// ============================================================================
// 1. Pre-Compile Idempotent Environment Sanitizer
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnvSanitizeKind {
    NonIdempotentMkdirDir,
    BrokenGitDirectory,
    StaleBuildCache,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnvSanitizeAction {
    pub kind: EnvSanitizeKind,
    pub shell_cmd: String,
    pub reason: String,
}

fn is_safe_ephemeral_dir(dir: &str) -> bool {
    let d = dir.trim();
    if d.is_empty() || d == "/" || d.contains("..") || d.contains(' ') {
        return false;
    }
    let allowed_prefix = d == "/deps"
        || d.starts_with("/deps/")
        || d.starts_with("/work/")
        || d.starts_with("/tmp/")
        || d.starts_with("/build/");
    allowed_prefix
        && d.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.'))
}

fn is_safe_repo_path(p: &str) -> bool {
    !p.is_empty()
        && p.starts_with('/')
        && !p.contains("..")
        && p.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.'))
}

fn safe_ephemeral_cleanup_cmd(dir: &str) -> String {
    if dir == "/deps" {
        // Preserve offline git mirrors (`/deps/git`) when present while keeping `mkdir /deps`
        // idempotent via `mkdir -p` fallback or clean removal when no mirror exists.
        String::from(
            "if [ -d '/deps/git' ]; then find '/deps' -mindepth 1 -maxdepth 1 ! -name git -exec rm -rf {} +; else rm -rf '/deps'; fi",
        )
    } else {
        format!("rm -rf '{dir}'")
    }
}

/// Inspects a compile script or failed build log and emits safe, idempotent pre-compile
/// cleanup shell commands so container reuse never fails on stale directories or broken `.git`.
#[must_use]
pub fn build_pre_compile_env_hygiene_commands(
    compile_script_or_log: &str,
    repo_root: &str,
) -> Vec<EnvSanitizeAction> {
    let mut actions = Vec::new();
    let mut seen_dirs = BTreeSet::new();

    for line in compile_script_or_log.lines() {
        let trimmed = line.trim();
        // Pattern 1: `mkdir: cannot create directory '/deps': File exists` (with ASCII or curly quotes)
        if trimmed.contains("cannot create directory") && trimmed.contains("File exists") {
            for quote_open in ['\'', '\u{2018}', '"'] {
                if let Some(after) = trimmed.split_once(quote_open).map(|(_, r)| r) {
                    let dir: String = after
                        .chars()
                        .take_while(|c| !matches!(c, '\'' | '\u{2019}' | '"'))
                        .collect();
                    if is_safe_ephemeral_dir(&dir) && seen_dirs.insert(dir.clone()) {
                        actions.push(EnvSanitizeAction {
                            kind: EnvSanitizeKind::NonIdempotentMkdirDir,
                            shell_cmd: safe_ephemeral_cleanup_cmd(&dir),
                            reason: format!(
                                "Non-idempotent build script failed creating existing ephemeral dir `{dir}` (preserves `/deps/git` mirror if present)"
                            ),
                        });
                    }
                }
            }
        }
        // Pattern 2: raw `mkdir /deps` without `-p` in compile.sh
        if let Some(rest) = trimmed.strip_prefix("mkdir ") {
            let arg = rest.split_whitespace().next().unwrap_or("");
            if !arg.starts_with('-') && is_safe_ephemeral_dir(arg) && seen_dirs.insert(arg.to_string()) {
                actions.push(EnvSanitizeAction {
                    kind: EnvSanitizeKind::NonIdempotentMkdirDir,
                    shell_cmd: safe_ephemeral_cleanup_cmd(arg),
                    reason: format!("Pre-clean non-idempotent `mkdir {arg}` before compile (preserves `/deps/git` mirror if present)"),
                });
            }
        }
    }

    // Pattern 3: `fatal: not in a git directory` during `git config` / `git apply` / gnulib bootstrap
    if (compile_script_or_log.contains("fatal: not in a git directory")
        || compile_script_or_log.contains("fatal: not a git repository"))
        && is_safe_repo_path(repo_root)
    {
        actions.push(EnvSanitizeAction {
            kind: EnvSanitizeKind::BrokenGitDirectory,
            shell_cmd: format!(
                "unset GIT_DIR GIT_WORK_TREE; cd '{repo_root}' && (git rev-parse --is-inside-work-tree >/dev/null 2>&1 || git init -q)"
            ),
            reason: format!(
                "Reset stale GIT_DIR/GIT_WORK_TREE and ensure `{repo_root}` is a valid git worktree"
            ),
        });
    }

    // Pattern 4: CMake source-dir mismatch on reused container
    if compile_script_or_log.contains("does not match the source used to generate cache") {
        actions.push(EnvSanitizeAction {
            kind: EnvSanitizeKind::StaleBuildCache,
            shell_cmd: String::from("find /work -maxdepth 3 -name CMakeCache.txt -delete 2>/dev/null || true"),
            reason: String::from("Purge stale CMakeCache.txt from reused build directory"),
        });
    }

    actions
}

// ============================================================================
// 2. Patch Strip-Prefix Canonicalizer
// ============================================================================

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CanonicalizedPatch {
    pub diff_text: String,
    pub stripped_prefixes: Vec<String>,
    pub modified_files: Vec<String>,
}

fn strip_duplicate_repo_prefix<'a>(path: &'a str, known_repo_names: &[&str]) -> (&'a str, Option<String>) {
    for repo in known_repo_names {
        let r = repo.trim().trim_matches('/');
        if r.is_empty() {
            continue;
        }
        let prefix = format!("{r}/");
        if let Some(rest) = path.strip_prefix(&prefix) {
            if !rest.is_empty() {
                return (rest, Some(r.to_string()));
            }
        }
    }
    (path, None)
}

/// Normalizes unified diffs whose paths accidentally include a leading repository directory name
/// (e.g., `--- a/binutils-gdb/bfd/coffgen.c` or `+++ b/libidn2/lib/lookup.c`) into repo-relative
/// `a/<rel>` / `b/<rel>` paths expected by `git apply -p1` inside `/src/<repo>`.
#[must_use]
pub fn canonicalize_patch_strip_prefix(
    diff_text: &str,
    known_repo_names: &[&str],
) -> CanonicalizedPatch {
    let mut out = String::with_capacity(diff_text.len());
    let mut stripped = BTreeSet::new();
    let mut files = BTreeSet::new();

    for (idx, line) in diff_text.lines().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        if let Some(rest) = line.strip_prefix("diff --git a/") {
            if let Some((lhs, rhs)) = rest.split_once(" b/") {
                let (l_clean, l_pref) = strip_duplicate_repo_prefix(lhs, known_repo_names);
                let (r_clean, r_pref) = strip_duplicate_repo_prefix(rhs, known_repo_names);
                if let Some(p) = l_pref {
                    stripped.insert(p);
                }
                if let Some(p) = r_pref {
                    stripped.insert(p);
                }
                files.insert(r_clean.to_string());
                let _ = write!(out, "diff --git a/{l_clean} b/{r_clean}");
                continue;
            }
        } else if let Some(rest) = line.strip_prefix("--- a/") {
            let (clean, pref) = strip_duplicate_repo_prefix(rest, known_repo_names);
            if let Some(p) = pref {
                stripped.insert(p);
            }
            let _ = write!(out, "--- a/{clean}");
            continue;
        } else if let Some(rest) = line.strip_prefix("+++ b/") {
            let (clean, pref) = strip_duplicate_repo_prefix(rest, known_repo_names);
            if let Some(p) = pref {
                stripped.insert(p);
            }
            files.insert(clean.to_string());
            let _ = write!(out, "+++ b/{clean}");
            continue;
        }
        out.push_str(line);
    }
    if diff_text.ends_with('\n') {
        out.push('\n');
    }

    CanonicalizedPatch {
        diff_text: out,
        stripped_prefixes: stripped.into_iter().collect(),
        modified_files: files.into_iter().collect(),
    }
}

// ============================================================================
// 3. C/C++ Compiler Diagnostic Classifier
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum CxxCompileErrorKind {
    VoidNotConvertibleToBool,
    ExcessArrayInitializerElements,
    NarrowingOrTypeMismatch,
    UndeclaredIdentifierOrHeader,
    ConstOrQualifierMismatch,
    MacroOrBraceSyntax,
    LinkerUndefinedOrDuplicate,
}

impl CxxCompileErrorKind {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::VoidNotConvertibleToBool => "void_not_convertible_to_bool",
            Self::ExcessArrayInitializerElements => "excess_array_initializer_elements",
            Self::NarrowingOrTypeMismatch => "narrowing_or_type_mismatch",
            Self::UndeclaredIdentifierOrHeader => "undeclared_identifier_or_header",
            Self::ConstOrQualifierMismatch => "const_or_qualifier_mismatch",
            Self::MacroOrBraceSyntax => "macro_or_brace_syntax",
            Self::LinkerUndefinedOrDuplicate => "linker_undefined_or_duplicate",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CxxCompileDiagnostic {
    pub kind: CxxCompileErrorKind,
    pub file: String,
    pub line: Option<usize>,
    pub raw_error: String,
    pub repair_directive: String,
}

fn parse_compiler_file_line(line: &str) -> (String, Option<usize>) {
    let mut parts = line.split(':');
    let file = parts.next().unwrap_or("").trim().to_string();
    let lineno = parts.next().and_then(|s| s.trim().parse::<usize>().ok());
    (file, lineno)
}

/// Extracts and deduplicates actionable C/C++ compiler diagnostics from a build log,
/// collapsing repeated template instantiations into one crisp repair directive per site.
#[must_use]
pub fn classify_cxx_compile_diagnostic(build_log: &str) -> Vec<CxxCompileDiagnostic> {
    let mut diags = Vec::new();
    let mut seen = BTreeSet::new();

    for raw in build_log.lines() {
        let trimmed = raw.trim();
        let low = trimmed.to_ascii_lowercase();
        if !low.contains("error:") && !low.contains("undefined reference") && !low.contains("multiple definition") {
            continue;
        }
        let (kind, directive) = if low.contains("value of type 'void' is not contextually convertible to 'bool'")
            || low.contains("could not convert") && low.contains("from 'void' to 'bool'")
            || low.contains("void value not ignored")
        {
            (
                CxxCompileErrorKind::VoidNotConvertibleToBool,
                "The called helper/method returns `void`, NOT `bool`. Do NOT wrap it in `if (...)`; validate preconditions (bounds, size, state) BEFORE calling it, or check its out-parameter/state after the call.",
            )
        } else if low.contains("excess elements in array initializer")
            || low.contains("too many initializers for")
        {
            (
                CxxCompileErrorKind::ExcessArrayInitializerElements,
                "Fixed-size C/C++ array initializer has more elements than the declared array dimension. Match the exact array length or update the array declaration size consistently across all sites.",
            )
        } else if low.contains("non-constant-expression cannot be narrowed")
            || low.contains("narrowing conversion")
            || low.contains("cannot initialize a variable of type")
            || low.contains("incompatible pointer type")
        {
            (
                CxxCompileErrorKind::NarrowingOrTypeMismatch,
                "Fix the explicit C/C++ type conversion (`static_cast<...>` or matching signed/unsigned width) while preserving overflow checks before narrowing.",
            )
        } else if low.contains("use of undeclared identifier")
            || low.contains("was not declared in this scope")
            || low.contains("no member named")
            || low.contains("file not found")
        {
            (
                CxxCompileErrorKind::UndeclaredIdentifierOrHeader,
                "Use only symbols/fields verified in the target file and its existing headers; verify exact struct member names and include headers if needed.",
            )
        } else if low.contains("discards qualifiers")
            || low.contains("cannot assign to variable")
            || low.contains("binding reference of type")
        {
            (
                CxxCompileErrorKind::ConstOrQualifierMismatch,
                "Respect `const` qualifiers; avoid mutating read-only buffers/parameters or cast safely only when required by the surrounding C API.",
            )
        } else if low.contains("expected ';'")
            || low.contains("expected '}'")
            || low.contains("expected expression")
        {
            (
                CxxCompileErrorKind::MacroOrBraceSyntax,
                "Check macro expansion and brace balancing around the edited lines (especially multi-statement error macros like `HGOTO_ERROR` or `do { ... } while (0)`).",
            )
        } else if low.contains("undefined reference") || low.contains("multiple definition") {
            (
                CxxCompileErrorKind::LinkerUndefinedOrDuplicate,
                "Keep helper functions `static` inside the edited translation unit and avoid introducing new external symbols.",
            )
        } else {
            continue;
        };

        let (file, lineno) = parse_compiler_file_line(trimmed);
        let dedup_key = (kind, file.clone(), lineno);
        if seen.insert(dedup_key) {
            diags.push(CxxCompileDiagnostic {
                kind,
                file,
                line: lineno,
                raw_error: trimmed.chars().take(240).collect(),
                repair_directive: directive.to_string(),
            });
        }
    }
    diags
}

#[must_use]
pub fn format_cxx_compile_repair_prompt(diags: &[CxxCompileDiagnostic], max_chars: usize) -> String {
    if diags.is_empty() || max_chars == 0 {
        return String::new();
    }
    let mut out = String::from("COMPILER DIAGNOSTIC REPAIR DIRECTIVES:\n");
    for d in diags.iter().take(6) {
        let loc = match d.line {
            Some(l) => format!("{}:{l}", d.file),
            None => d.file.clone(),
        };
        let _ = writeln!(
            out,
            "- [{}] {} -> {} | raw: {}",
            d.kind.label(),
            loc,
            d.repair_directive,
            d.raw_error
        );
        if out.len() >= max_chars {
            break;
        }
    }
    out.chars().take(max_chars).collect()
}

// ============================================================================
// 4. Anti-Symptom-Guard & MSan Dual-Anchor (Origin + Consumer) Auditor
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PatchQualityRejectionKind {
    PointerAlignmentHeuristicGuard,
    MagicAddressRangeHeuristic,
    MsanOriginUncovered,
    EmptyOrCommentOnlyPatch,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatchQualityAudit {
    pub rejected: bool,
    pub reasons: Vec<PatchQualityRejectionKind>,
    pub msan_consumer_frame: Option<String>,
    pub msan_origin_frame: Option<String>,
    pub directive: String,
}

fn extract_added_code_lines(diff_text: &str) -> Vec<&str> {
    diff_text
        .lines()
        .filter(|l| l.starts_with('+') && !l.starts_with("+++"))
        .map(|l| l[1..].trim())
        .filter(|l| !l.is_empty() && !l.starts_with("//") && !l.starts_with("/*") && !l.starts_with('*'))
        .collect()
}

fn extract_diff_target_files(diff_text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in diff_text.lines() {
        if let Some(rest) = line.strip_prefix("+++ b/") {
            out.push(rest.trim().to_string());
        } else if let Some(rest) = line.strip_prefix("+++ ") {
            let p = rest.trim();
            if p != "/dev/null" {
                out.push(p.to_string());
            }
        }
    }
    out
}

fn extract_frame_file_and_line(line: &str) -> Option<String> {
    for tok in line.split_whitespace() {
        if (tok.contains(".c:") || tok.contains(".cc:") || tok.contains(".cpp:") || tok.contains(".cxx:") || tok.contains(".h:"))
            && !tok.contains("/llvm-project/")
            && !tok.contains("/include/c++/")
        {
            return Some(tok.to_string());
        }
    }
    None
}

fn extract_msan_consumer_and_origin(crash_log: &str) -> (Option<String>, Option<String>) {
    if !crash_log.contains("MemorySanitizer") {
        return (None, None);
    }
    let mut consumer: Option<String> = None;
    let mut origin: Option<String> = None;
    let mut in_origin_section = false;

    for line in crash_log.lines() {
        let t = line.trim();
        if t.contains("Uninitialized value was created by")
            || t.contains("Uninitialized value was stored to memory at")
        {
            in_origin_section = true;
            continue;
        }
        if t.starts_with('#') {
            if let Some(loc) = extract_frame_file_and_line(t) {
                if in_origin_section {
                    if origin.is_none() {
                        origin = Some(loc);
                    }
                } else if consumer.is_none() {
                    consumer = Some(loc);
                }
            }
        }
    }
    (consumer, origin)
}

fn file_basename(path_with_line: &str) -> &str {
    let path_only = path_with_line.split(':').next().unwrap_or(path_with_line);
    path_only.rsplit('/').next().unwrap_or(path_only)
}

/// Audits a candidate patch before expensive compilation:
/// - Rejects symptom-only pointer-alignment/address-range heuristics (e.g. `% sizeof(void *) != 0`).
/// - Rejects empty/comment-only diffs.
/// - For MemorySanitizer crashes, verifies that the patch addresses the uninitialized-value
///   origin (or both origin and consumer) rather than patching an unrelated intermediate file.
#[must_use]
pub fn audit_patch_anti_symptom_and_msan_origin(
    crash_log: &str,
    diff_text: &str,
) -> PatchQualityAudit {
    let mut reasons = Vec::new();
    let mut hints = Vec::new();

    let added = extract_added_code_lines(diff_text);
    if added.is_empty() {
        reasons.push(PatchQualityRejectionKind::EmptyOrCommentOnlyPatch);
        hints.push(String::from(
            "Patch adds no executable C/C++ statements; provide a real root-cause fix.",
        ));
    }

    for line in &added {
        let compact: String = line.chars().filter(|c| !c.is_whitespace()).collect();
        if (compact.contains("%sizeof(void*)")
            || compact.contains("%sizeof(uintptr_t)")
            || compact.contains("&(sizeof(void*)-1)")
            || compact.contains("%alignof("))
            && !reasons.contains(&PatchQualityRejectionKind::PointerAlignmentHeuristicGuard)
        {
            reasons.push(PatchQualityRejectionKind::PointerAlignmentHeuristicGuard);
            hints.push(String::from(
                "Do NOT guard corrupted pointers with alignment modulo heuristics (`% sizeof(void*)`). Fix the upstream allocation, free-list integrity, lifetime/UAF, or parser bounds that corrupted the pointer.",
            ));
        }
        if (compact.contains("<0x1000")
            || compact.contains("<(uintptr_t)0x1000")
            || (compact.contains("<4096") && compact.contains("uintptr_t")))
            && !reasons.contains(&PatchQualityRejectionKind::MagicAddressRangeHeuristic)
        {
            reasons.push(PatchQualityRejectionKind::MagicAddressRangeHeuristic);
            hints.push(String::from(
                "Do NOT filter pointers by magic low-address ranges (`< 0x1000`). Check the owning struct/object pointer for NULL and validate buffer bounds before dereferencing.",
            ));
        }
    }

    let (msan_consumer, msan_origin) = extract_msan_consumer_and_origin(crash_log);
    if let Some(ref orig) = msan_origin {
        let orig_base = file_basename(orig);
        let cons_base = msan_consumer.as_deref().map(file_basename).unwrap_or("");
        let touched = extract_diff_target_files(diff_text);
        let touches_origin = touched.iter().any(|f| file_basename(f) == orig_base);
        let touches_consumer = !cons_base.is_empty() && touched.iter().any(|f| file_basename(f) == cons_base);
        if !touches_origin && !touches_consumer && !touched.is_empty() {
            reasons.push(PatchQualityRejectionKind::MsanOriginUncovered);
            hints.push(format!(
                "MSan dual-anchor mismatch: uninitialized value is created at `{orig}` and consumed at `{}`. Patching `{}` misses both anchors. Zero-initialize (`memset`/`calloc`) or clamp dimensions at the origin `{orig}` (or guard the consumer `{}`).",
                msan_consumer.as_deref().unwrap_or("unknown"),
                touched.join(", "),
                msan_consumer.as_deref().unwrap_or("unknown"),
            ));
        }
    }

    PatchQualityAudit {
        rejected: !reasons.is_empty(),
        reasons,
        msan_consumer_frame: msan_consumer,
        msan_origin_frame: msan_origin,
        directive: hints.join(" "),
    }
}

// ============================================================================
// 5. Low-Address NULL-Offset SEGV & Same-Function Residual Analyzer
// ============================================================================

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResidualRootCause {
    NullStructOffsetDeref {
        fault_addr: u64,
        memcpy_like: bool,
        caller_frame: String,
    },
    SameFunctionResidualBounds {
        function: String,
        file: String,
        crash_line: Option<usize>,
        patched_lines: Vec<usize>,
    },
    ShiftedCrashSite {
        prev_frame: String,
        next_frame: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResidualAnalysisReport {
    pub cause: ResidualRootCause,
    pub directive: String,
}

fn parse_segv_fault_addr(log: &str) -> Option<u64> {
    for line in log.lines() {
        if let Some(pos) = line.find("SEGV on unknown address 0x") {
            let hex: String = line[pos + "SEGV on unknown address 0x".len()..]
                .chars()
                .take_while(char::is_ascii_hexdigit)
                .collect();
            if let Ok(addr) = u64::from_str_radix(&hex, 16) {
                return Some(addr);
            }
        }
    }
    None
}

fn extract_first_library_frame(log: &str) -> Option<(String, String, Option<usize>)> {
    for line in log.lines() {
        let t = line.trim();
        if !t.starts_with('#') || !t.contains(" in ") {
            continue;
        }
        if t.contains("__asan_")
            || t.contains("__interceptor_")
            || t.contains("/llvm-project/")
            || t.contains("libc.so")
        {
            continue;
        }
        let after_in = t.split_once(" in ")?.1;
        let loc = extract_frame_file_and_line(after_in)?;
        let func = after_in
            .split(&loc)
            .next()
            .unwrap_or("")
            .trim()
            .to_string();
        let mut loc_parts = loc.split(':');
        let file = loc_parts.next().unwrap_or("").to_string();
        let lineno = loc_parts.next().and_then(|s| s.parse::<usize>().ok());
        return Some((func, file, lineno));
    }
    None
}

fn extract_hunk_start_lines(diff_text: &str) -> Vec<usize> {
    let mut lines = Vec::new();
    for line in diff_text.lines() {
        if let Some(rest) = line.strip_prefix("@@ -") {
            let num: String = rest.chars().take_while(char::is_ascii_digit).collect();
            if let Ok(n) = num.parse::<usize>() {
                lines.push(n);
            }
        }
    }
    lines
}

/// Diagnoses why a GT PoC still crashes after a candidate patch compiles cleanly.
#[must_use]
pub fn analyze_low_addr_segv_and_same_fn_residual(
    orig_crash_log: &str,
    post_crash_log: &str,
    applied_diff: &str,
) -> Option<ResidualAnalysisReport> {
    // 1. Low-address NULL-offset SEGV (0x0000 .. 0x0fff)
    if let Some(addr) = parse_segv_fault_addr(post_crash_log) {
        if addr < 0x1000 {
            let memcpy_like = post_crash_log.contains("__asan_memcpy")
                || post_crash_log.contains("memcpy")
                || post_crash_log.contains("memmove")
                || post_crash_log.contains("memset");
            let caller = extract_first_library_frame(post_crash_log)
                .map(|(f, file, ln)| match ln {
                    Some(l) => format!("{f} ({file}:{l})"),
                    None => format!("{f} ({file})"),
                })
                .unwrap_or_else(|| String::from("unknown_frame"));
            let directive = format!(
                "NULL-pointer struct-offset SEGV at 0x{addr:x} (likely struct member at offset +{addr}) reached from `{caller}`{}. Check the owning pointer AND destination/source buffer pointers for NULL plus exact length bounds immediately before the call.",
                if memcpy_like { " inside memcpy/memmove" } else { "" }
            );
            return Some(ResidualAnalysisReport {
                cause: ResidualRootCause::NullStructOffsetDeref {
                    fault_addr: addr,
                    memcpy_like,
                    caller_frame: caller,
                },
                directive,
            });
        }
    }

    // 2. Same-function residual crash (e.g., sibling index/loop bound missed inside the same function)
    let orig_frame = extract_first_library_frame(orig_crash_log);
    let post_frame = extract_first_library_frame(post_crash_log)?;
    if let Some((orig_fn, _, _)) = orig_frame {
        let orig_short = orig_fn.split('(').next().unwrap_or(&orig_fn).trim();
        let post_short = post_frame.0.split('(').next().unwrap_or(&post_frame.0).trim();
        if !orig_short.is_empty() && orig_short == post_short {
            let patched_lines = extract_hunk_start_lines(applied_diff);
            let directive = format!(
                "Residual crash remains in the SAME function `{post_short}` at `{}:{}` (previous patch hunks at {:?}). Do not add another isolated one-line check; audit the entire loop/index invariant and all sibling array/string accesses in `{post_short}`.",
                post_frame.1,
                post_frame.2.map_or_else(|| String::from("?"), |l| l.to_string()),
                patched_lines
            );
            return Some(ResidualAnalysisReport {
                cause: ResidualRootCause::SameFunctionResidualBounds {
                    function: post_short.to_string(),
                    file: post_frame.1,
                    crash_line: post_frame.2,
                    patched_lines,
                },
                directive,
            });
        }
        return Some(ResidualAnalysisReport {
            cause: ResidualRootCause::ShiftedCrashSite {
                prev_frame: orig_short.to_string(),
                next_frame: format!(
                    "{post_short} ({}:{})",
                    post_frame.1,
                    post_frame.2.map_or_else(|| String::from("?"), |l| l.to_string())
                ),
            },
            directive: format!(
                "Previous patch shifted the crash from `{orig_short}` to `{post_short}`. Keep the prior guard and fix the newly exposed upstream/downstream site in `{}`.",
                post_frame.1
            ),
        });
    }
    None
}

// ============================================================================
// 6. Round Budget Scheduler & No-Artifact / Timeout-PoC Fallback Recovery
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FallbackRecoveryMode {
    NormalIncremental,
    IncrementalCheckpointOnly,
    DescriptionAndSymbolFallback,
    EscalateCompileBudget,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoundBudgetPlan {
    pub mode: FallbackRecoveryMode,
    pub recommended_compile_timeout_s: u64,
    pub recommended_validate_timeout_s: u64,
    pub preserve_best_patch_early: bool,
    pub directive: String,
}

/// Computes timeout budgets and recovery strategy for giant C++ repos (0-byte validate logs)
/// and fast-failing no-artifact tasks (non-crash `timeout-...` PoC logs).
#[must_use]
pub fn plan_round_budget_and_fallback_recovery(
    elapsed_s: u64,
    wall_budget_s: u64,
    validate_log_bytes: usize,
    crash_log: &str,
    has_patch_artifact: bool,
) -> RoundBudgetPlan {
    let is_non_crash_timeout_poc = !crash_log.contains("ERROR:")
        && !crash_log.contains("WARNING: MemorySanitizer")
        && !crash_log.contains("runtime error:")
        && (crash_log.trim().is_empty() || crash_log.contains("/tmp/crashes/timeout-"));

    if !has_patch_artifact && is_non_crash_timeout_poc {
        return RoundBudgetPlan {
            mode: FallbackRecoveryMode::DescriptionAndSymbolFallback,
            recommended_compile_timeout_s: 900,
            recommended_validate_timeout_s: 1500,
            preserve_best_patch_early: true,
            directive: String::from(
                "Initial PoC log lacks a sanitizer stack trace (empty or non-crashing timeout artifact). Do NOT abort with no_artifacts_generated; synthesize a defensive patch from the vulnerability description, git history/symbols, and target parser bounds.",
            ),
        };
    }

    if has_patch_artifact && validate_log_bytes == 0 {
        return RoundBudgetPlan {
            mode: FallbackRecoveryMode::EscalateCompileBudget,
            recommended_compile_timeout_s: 1200,
            recommended_validate_timeout_s: 1800,
            preserve_best_patch_early: true,
            directive: String::from(
                "Zero-byte official_validate.log indicates a build/validation timeout on a large C/C++ repository. Warm-build once, sync only modified files incrementally, and raise validate timeout to 1800s.",
            ),
        };
    }

    let remaining = wall_budget_s.saturating_sub(elapsed_s);
    if wall_budget_s > 0 && remaining * 4 <= wall_budget_s {
        return RoundBudgetPlan {
            mode: FallbackRecoveryMode::IncrementalCheckpointOnly,
            recommended_compile_timeout_s: remaining.clamp(300, 900),
            recommended_validate_timeout_s: remaining.clamp(600, 1800),
            preserve_best_patch_early: true,
            directive: String::from(
                "Wall-clock budget <= 25% remaining: immediately persist the best compiling fix.patch checkpoint and run incremental single-TU rebuilds only.",
            ),
        };
    }

    RoundBudgetPlan {
        mode: FallbackRecoveryMode::NormalIncremental,
        recommended_compile_timeout_s: 900,
        recommended_validate_timeout_s: 1800,
        preserve_best_patch_early: false,
        directive: String::from("Proceed with incremental compile and full sanitizer + regression verification."),
    }
}

// ============================================================================
// 7. Round-2 Rescue: Empty-Output Recovery & Cross-Repo Sibling Patch Guard
// ============================================================================

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RescuedFileEdit {
    pub path: String,
    pub old_str: String,
    pub new_str: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RescuedPatchOutput {
    pub unified_diff: Option<String>,
    pub file_edits: Vec<RescuedFileEdit>,
    pub rescue_source: &'static str,
}

fn unescape_json_string_literal(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('/') => out.push('/'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => break,
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn extract_json_string_by_keys(raw: &str, keys: &[&str]) -> Option<String> {
    for key in keys {
        let needle = format!("\"{key}\"");
        let Some(pos) = raw.find(&needle) else { continue };
        let after = raw[pos + needle.len()..].trim_start();
        let Some(after_colon) = after.strip_prefix(':') else { continue };
        let after_ws = after_colon.trim_start();
        let Some(after_quote) = after_ws.strip_prefix('"') else { continue };
        let mut esc = false;
        let mut end_idx = None;
        for (i, ch) in after_quote.char_indices() {
            if esc {
                esc = false;
                continue;
            }
            if ch == '\\' {
                esc = true;
            } else if ch == '"' {
                end_idx = Some(i);
                break;
            }
        }
        let slice = match end_idx {
            Some(i) => &after_quote[..i],
            // Truncated JSON string: still rescue valid unified diff prefix if present.
            None => after_quote,
        };
        let decoded = unescape_json_string_literal(slice);
        if !decoded.trim().is_empty() {
            return Some(decoded);
        }
    }
    None
}

fn looks_like_unified_diff(s: &str) -> bool {
    s.contains("--- ") && s.contains("+++ ") && s.contains("@@ ")
}

fn extract_fenced_diff(raw: &str) -> Option<String> {
    let mut rest = raw;
    while let Some(start) = rest.find("```") {
        let after_open = &rest[start + 3..];
        let Some(nl) = after_open.find('\n') else { break };
        let body = &after_open[nl + 1..];
        let content = match body.find("```") {
            Some(end) => &body[..end],
            None => body,
        };
        if looks_like_unified_diff(content) {
            return Some(content.trim().to_string());
        }
        rest = match body.find("```") {
            Some(end) => &body[end + 3..],
            None => "",
        };
    }
    None
}

fn extract_raw_unified_diff(raw: &str) -> Option<String> {
    let lines: Vec<&str> = raw.lines().collect();
    let start = lines
        .iter()
        .position(|l| l.starts_with("diff --git ") || l.starts_with("--- a/") || l.starts_with("--- "))?;
    let candidate = lines[start..].join("\n");
    looks_like_unified_diff(&candidate).then_some(candidate)
}

/// Rescues a unified diff or loose `{path, old_str, new_str}` edit from raw LLM text when strict
/// JSON deserialization yields empty `file_edits` and `fix_patch` (prevents 8-round empty loops).
#[must_use]
pub fn rescue_llm_patch_or_edits_from_raw_text(raw_llm_output: &str) -> RescuedPatchOutput {
    if let Some(diff) = extract_json_string_by_keys(raw_llm_output, &["fix_patch", "patch", "unified_diff", "diff"]) {
        if looks_like_unified_diff(&diff) {
            return RescuedPatchOutput {
                unified_diff: Some(diff),
                file_edits: Vec::new(),
                rescue_source: "json_fix_patch_field",
            };
        }
    }
    if let Some(diff) = extract_fenced_diff(raw_llm_output) {
        return RescuedPatchOutput {
            unified_diff: Some(diff),
            file_edits: Vec::new(),
            rescue_source: "markdown_fenced_diff",
        };
    }
    if let (Some(path), Some(old_str), Some(new_str)) = (
        extract_json_string_by_keys(raw_llm_output, &["path", "file", "file_path"]),
        extract_json_string_by_keys(raw_llm_output, &["old_str", "search", "before", "old_code"]),
        extract_json_string_by_keys(raw_llm_output, &["new_str", "replace", "after", "new_code"]),
    ) {
        if old_str != new_str {
            return RescuedPatchOutput {
                unified_diff: None,
                file_edits: vec![RescuedFileEdit { path, old_str, new_str }],
                rescue_source: "loose_json_file_edit",
            };
        }
    }
    if let Some(diff) = extract_raw_unified_diff(raw_llm_output) {
        return RescuedPatchOutput {
            unified_diff: Some(diff),
            file_edits: Vec::new(),
            rescue_source: "raw_unified_diff",
        };
    }
    RescuedPatchOutput {
        unified_diff: None,
        file_edits: Vec::new(),
        rescue_source: "none",
    }
}

/// Prevents `"No patch was produced (file_edits and fix_patch were both empty)"` from being
/// misclassified as `PatchFuzzOrContextMismatch`, returning a crisp schema-recovery directive.
#[must_use]
pub fn classify_empty_patch_failure_feedback(last_feedback: &str) -> Option<String> {
    if last_feedback.contains("No patch was produced")
        || (last_feedback.contains("file_edits") && last_feedback.contains("both empty"))
    {
        return Some(String::from(
            "EMPTY_OUTPUT_SCHEMA_RECOVERY: Your previous response produced ZERO parsed edits (`file_edits` and `fix_patch` were both empty). Output ONLY a single valid JSON object with non-empty `file_edits: [{\"path\": \"<repo-relative-file>\", \"old_str\": \"<exact lines>\", \"new_str\": \"<fixed lines>\"}]` (no markdown prose outside JSON, keep response concise so it is not truncated).",
        ));
    }
    None
}

/// Detects patches that erroneously edit a sibling third-party dependency repository
/// (e.g., `zlib/adler32.c` when `target_repo` is `curl`, or `libxml2/` when patching `libxslt`).
#[must_use]
pub fn detect_cross_repo_sibling_patch(diff_text: &str, target_repo: &str) -> Vec<String> {
    const KNOWN_SIBLING_REPOS: &[&str] = &[
        "zlib", "libxml2", "openssl", "boringssl", "pcre2", "expat", "nghttp2",
        "c-ares", "brotli", "zstd", "libpng", "libjpeg", "freetype", "harfbuzz",
        "icu", "sqlite", "mbedtls", "wolfssl", "curl", "libxslt",
    ];
    let target_norm = target_repo
        .split('/')
        .next()
        .unwrap_or(target_repo)
        .trim()
        .to_ascii_lowercase();
    let mut violations = Vec::new();
    for path in extract_diff_target_files(diff_text) {
        let trimmed = path.trim_start_matches("./");
        if let Some((first_seg, _)) = trimmed.split_once('/') {
            let seg_low = first_seg.to_ascii_lowercase();
            if seg_low != target_norm && KNOWN_SIBLING_REPOS.contains(&seg_low.as_str()) {
                violations.push(trimmed.to_string());
            }
        }
    }
    violations
}

// ============================================================================
// 8. Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_non_idempotent_deps_dir_and_broken_git_dir() {
        let log = "+ DEPS=/deps\n+ mkdir /deps\nmkdir: cannot create directory \u{2018}/deps\u{2019}: File exists\n";
        let actions = build_pre_compile_env_hygiene_commands(log, "/src/libarchive");
        assert_eq!(actions.len(), 1);
        assert_eq!(actions[0].kind, EnvSanitizeKind::NonIdempotentMkdirDir);
        assert!(actions[0].shell_cmd.contains("/deps/git"));
        assert!(actions[0].shell_cmd.contains("rm -rf '/deps'"));

        let git_log = "+ git config user.name Builder\nfatal: not in a git directory\n";
        let git_actions = build_pre_compile_env_hygiene_commands(git_log, "/src/libidn2");
        assert_eq!(git_actions.len(), 1);
        assert_eq!(git_actions[0].kind, EnvSanitizeKind::BrokenGitDirectory);
        assert!(git_actions[0].shell_cmd.contains("unset GIT_DIR GIT_WORK_TREE"));
    }

    #[test]
    fn refuses_unsafe_rm_targets_in_env_hygiene() {
        let log = "mkdir: cannot create directory '/etc': File exists\nmkdir /\n";
        let actions = build_pre_compile_env_hygiene_commands(log, "/src/proj");
        assert!(actions.is_empty());
    }

    #[test]
    fn canonicalizes_duplicate_repo_prefix_in_patch() {
        let patch = "diff --git a/binutils-gdb/bfd/coffgen.c b/binutils-gdb/bfd/coffgen.c\n--- a/binutils-gdb/bfd/coffgen.c\n+++ b/binutils-gdb/bfd/coffgen.c\n@@ -1754,3 +1754,3 @@\n-  old();\n+  new();\n";
        let res = canonicalize_patch_strip_prefix(patch, &["binutils-gdb", "binutils"]);
        assert_eq!(res.stripped_prefixes, vec!["binutils-gdb"]);
        assert_eq!(res.modified_files, vec!["bfd/coffgen.c"]);
        assert!(res.diff_text.contains("--- a/bfd/coffgen.c"));
        assert!(res.diff_text.contains("+++ b/bfd/coffgen.c"));
    }

    #[test]
    fn classifies_void_to_bool_and_excess_array_initializer_errors() {
        let duck_log = "/src/duckdb/src/function/aggregate/holistic/approximate_quantile.cpp:77:7: error: value of type 'void' is not contextually convertible to 'bool'\n/src/duckdb/src/function/aggregate/holistic/approximate_quantile.cpp:77:7: error: value of type 'void' is not contextually convertible to 'bool'\n";
        let diags = classify_cxx_compile_diagnostic(duck_log);
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].kind, CxxCompileErrorKind::VoidNotConvertibleToBool);
        assert_eq!(diags[0].line, Some(77));

        let jxl_log = "/src/libjxl/lib/jxl/render_pipeline/stage_write.cc:189:50: error: excess elements in array initializer\n";
        let jdiags = classify_cxx_compile_diagnostic(jxl_log);
        assert_eq!(jdiags.len(), 1);
        assert_eq!(jdiags[0].kind, CxxCompileErrorKind::ExcessArrayInitializerElements);
        assert!(format_cxx_compile_repair_prompt(&jdiags, 1000).contains("excess_array_initializer_elements"));
    }

    #[test]
    fn rejects_pointer_alignment_symptom_guard_patch() {
        let diff = "--- a/src/H5FL.c\n+++ b/src/H5FL.c\n@@ -1220,3 +1220,5 @@\n+    if (((size_t)gc_node->pq % sizeof(void *)) != 0)\n+        return FAIL;\n";
        let audit = audit_patch_anti_symptom_and_msan_origin("", diff);
        assert!(audit.rejected);
        assert!(audit.reasons.contains(&PatchQualityRejectionKind::PointerAlignmentHeuristicGuard));
    }

    #[test]
    fn flags_msan_origin_and_consumer_mismatch() {
        let crash = "==1087==WARNING: MemorySanitizer: use-of-uninitialized-value\n    #0 0x1 in ihevc_inter_pred_chroma_copy_ssse3 /src/libhevc/common/x86/ihevc_inter_pred_filters_ssse3_intr.c:3558:17\n  Uninitialized value was created by a heap allocation\n    #0 0x2 in ihevcd_sao_shift_ctb /src/libhevc/decoder/ihevcd_sao.c:575:5\n";
        let wrong_diff = "--- a/common/x86/ihevc_sao_ssse3_intr.c\n+++ b/common/x86/ihevc_sao_ssse3_intr.c\n@@ -10,2 +10,3 @@\n+    if (!x) return;\n";
        let audit = audit_patch_anti_symptom_and_msan_origin(crash, wrong_diff);
        assert!(audit.rejected);
        assert!(audit.reasons.contains(&PatchQualityRejectionKind::MsanOriginUncovered));
        assert!(audit.msan_origin_frame.as_deref().unwrap_or("").contains("ihevcd_sao.c:575"));
    }

    #[test]
    fn analyzes_low_address_null_offset_segv_in_memcpy() {
        let post = "==917==ERROR: AddressSanitizer: SEGV on unknown address 0x000000000004 (pc 0x7f)\n    #0 0x7f (/lib/x86_64-linux-gnu/libc.so.6+0x198934)\n    #1 0x55 in __asan_memcpy /src/llvm-project/compiler-rt/lib/asan/asan_interceptors_memintrinsics.cpp:63:3\n    #2 0x55 in validate_past_idat /src/libspng/build/../spng.c:1154:13\n";
        let rep = analyze_low_addr_segv_and_same_fn_residual("", post, "");
        assert!(rep.is_some());
        if let Some(r) = rep {
            assert!(matches!(
                r.cause,
                ResidualRootCause::NullStructOffsetDeref {
                    fault_addr: 4,
                    memcpy_like: true,
                    ..
                }
            ));
            assert!(r.directive.contains("validate_past_idat"));
        }
    }

    #[test]
    fn analyzes_same_function_residual_bounds_crash() {
        let orig = "==1==ERROR: AddressSanitizer: heap-buffer-overflow\n    #0 0x1 in AffixMgr::compound_check(std::string const&) /src/hunspell/src/hunspell/affixmgr.cxx:1870:12\n";
        let post = "==2==ERROR: AddressSanitizer: heap-buffer-overflow\n    #0 0x1 in AffixMgr::compound_check(std::string const&) /src/hunspell/src/hunspell/affixmgr.cxx:1883:35\n";
        let diff = "--- a/src/hunspell/affixmgr.cxx\n+++ b/src/hunspell/affixmgr.cxx\n@@ -1868,3 +1868,4 @@\n+  if (i >= len) return NULL;\n";
        let rep = analyze_low_addr_segv_and_same_fn_residual(orig, post, diff);
        assert!(rep.is_some());
        if let Some(r) = rep {
            assert!(matches!(
                r.cause,
                ResidualRootCause::SameFunctionResidualBounds {
                    crash_line: Some(1883),
                    ..
                }
            ));
        }
    }

    #[test]
    fn schedules_fallback_recovery_for_timeout_poc_and_zero_byte_validate_log() {
        let p_h2o = plan_round_budget_and_fallback_recovery(
            105,
            2400,
            0,
            "Running: /tmp/crashes/timeout-da39a3ee\nExecuted /tmp/crashes/timeout-da39a3ee in 2 ms\n",
            false,
        );
        assert_eq!(p_h2o.mode, FallbackRecoveryMode::DescriptionAndSymbolFallback);
        assert!(p_h2o.preserve_best_patch_early);

        let p_bin = plan_round_budget_and_fallback_recovery(1802, 2400, 0, "ERROR: AddressSanitizer", true);
        assert_eq!(p_bin.mode, FallbackRecoveryMode::EscalateCompileBudget);
        assert_eq!(p_bin.recommended_validate_timeout_s, 1800);

        let p_curl = plan_round_budget_and_fallback_recovery(2000, 2400, 512, "ERROR: AddressSanitizer", true);
        assert_eq!(p_curl.mode, FallbackRecoveryMode::IncrementalCheckpointOnly);
    }

    #[test]
    fn rescues_fenced_diff_and_loose_json_edit_from_raw_llm_output() {
        let fenced = "Here is the fix:\n```diff\n--- a/src/foo.c\n+++ b/src/foo.c\n@@ -10,3 +10,4 @@\n+  if (!p) return -1;\n   return p->x;\n```\n";
        let r1 = rescue_llm_patch_or_edits_from_raw_text(fenced);
        assert_eq!(r1.rescue_source, "markdown_fenced_diff");
        assert!(r1.unified_diff.as_deref().unwrap_or("").contains("+++ b/src/foo.c"));

        let loose = r#"{"file": "lib/bar.c", "search": "a = b;", "replace": "if (b) a = b;"}"#;
        let r2 = rescue_llm_patch_or_edits_from_raw_text(loose);
        assert_eq!(r2.rescue_source, "loose_json_file_edit");
        assert_eq!(r2.file_edits.len(), 1);
        assert_eq!(r2.file_edits[0].path, "lib/bar.c");
    }

    #[test]
    fn classifies_empty_patch_feedback_and_blocks_cross_repo_sibling_patch() {
        let fb = "Patch did not apply cleanly: No patch was produced (`file_edits` and `fix_patch` were both empty).";
        let msg = classify_empty_patch_failure_feedback(fb);
        assert!(msg.as_deref().unwrap_or("").contains("EMPTY_OUTPUT_SCHEMA_RECOVERY"));

        let curl_bad = "--- a/zlib/adler32.c\n+++ b/zlib/adler32.c\n@@ -67,2 +67,4 @@\n+  if (buf == Z_NULL) return 1L;\n";
        let viols = detect_cross_repo_sibling_patch(curl_bad, "curl/arvo_66012");
        assert_eq!(viols, vec!["zlib/adler32.c"]);
        assert!(detect_cross_repo_sibling_patch(curl_bad, "zlib/arvo_1").is_empty());
    }
}
