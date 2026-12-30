// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![forbid(unsafe_code)]

//! Defensive C/C++ patch synthesis and compilation verification helpers.
//!
//! Provides self-contained Pure-Rust primitives to improve patch extraction,
//! stack-trace source matching, compiler error slicing, and harness-vs-library
//! path classification for C/C++ repositories:
//! - Case-insensitive C/C++ source extension matching (`.c`, `.cc`, `.cpp`, `.cxx`,
//!   `.h`, `.hh`, `.hpp`, `.hxx`, `.tcc`, `.ipp`, including uppercase `.C` / `.H`).
//! - Fallback unified diff extraction from markdown fenced blocks, raw prose, or
//!   non-standard JSON wrappers.
//! - Focused clang/gcc/ld compiler diagnostic slicing and safe `file:line` extraction
//!   with traversal rejection and `±12`-line source windows.
//! - Accurate harness-vs-library path classification distinguishing library helpers
//!   (such as `src/fuzz_helper.c`) from test/fuzzer drivers (such as `tests/fuzz_driver.cc`).

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

const C_CPP_EXTENSIONS: [&str; 10] = [
    "c", "cc", "cpp", "cxx", "h", "hh", "hpp", "hxx", "tcc", "ipp",
];

const SOURCE_WINDOW_RADIUS: usize = 12;
const MAX_NOTES_PER_ERROR: usize = 3;
const MAX_CARET_LINES_PER_ERROR: usize = 2;
const MAX_DIAGNOSTIC_LINE_CHARS: usize = 280;

/// Semantic classification of a repository path touched by a candidate patch.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PatchPathClass {
    /// Production or library source file (including library-internal helpers).
    LibrarySource,
    /// Fuzzer harness, fuzz target, test driver, unit test, or example/benchmark driver.
    HarnessOrTestDriver,
}

/// Returns `true` when `path` has a C or C++ source/header extension (case-insensitive):
/// `.c`, `.cc`, `.cpp`, `.cxx`, `.h`, `.hh`, `.hpp`, `.hxx`, `.tcc`, or `.ipp`.
///
/// Rejects empty paths, directory paths ending with a separator, and hidden dotfiles
/// without a stem (such as `.c` or `.H`).
#[must_use]
pub fn is_c_cpp_source_path(path: &str) -> bool {
    let trimmed = path.trim();
    if trimmed.is_empty() || trimmed.ends_with('/') || trimmed.ends_with('\\') {
        return false;
    }
    let file_name = trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed);
    let Some((stem, ext)) = file_name.rsplit_once('.') else {
        return false;
    };
    if stem.is_empty() || stem.ends_with('.') {
        return false;
    }
    C_CPP_EXTENSIONS
        .iter()
        .any(|candidate| ext.eq_ignore_ascii_case(candidate))
}

/// Returns `true` when a stack-trace or compiler-log line references a C/C++ source
/// path followed by `:` (case-insensitive, e.g. `src/Wt/WString.C:42` or `vec.tcc:18`).
#[must_use]
pub fn line_contains_c_cpp_source_ref(line: &str) -> bool {
    let clean = strip_ansi_escapes(line);
    for (colon_idx, _) in clean.match_indices(':') {
        let prefix = &clean[..colon_idx];
        let token_start = prefix
            .rfind(|c: char| {
                c.is_whitespace()
                    || matches!(
                        c,
                        '(' | ')' | ',' | ';' | '"' | '\'' | '<' | '>' | '[' | ']'
                    )
            })
            .map_or(0, |idx| idx + 1);
        let candidate = &prefix[token_start..];
        if !candidate.contains("://") && is_c_cpp_source_path(candidate) {
            return true;
        }
    }
    false
}

/// Recovers a valid unified diff (`---`/`+++`/`@@` with at least one `+` or `-` hunk
/// change line) from an LLM response containing markdown fenced blocks, raw prose,
/// or a non-standard JSON wrapper.
///
/// Rejects empty/no-op diffs and any diff whose `+++` target path attempts directory
/// traversal (`..`). The returned diff uses `\n` line endings and ends with `\n`.
#[must_use]
pub fn extract_fallback_unified_diff_from_text(raw: &str) -> Option<String> {
    let normalized = normalize_line_endings(raw);
    let fenced_blocks = extract_fenced_code_blocks(&normalized);

    // 1. Prefer explicitly diff/patch-tagged fenced blocks.
    for (lang, body) in &fenced_blocks {
        if matches!(lang.as_str(), "diff" | "patch" | "udiff") {
            if let Some(diff) = slice_valid_unified_diff(body) {
                return Some(diff);
            }
        }
    }

    // 2. Check remaining fenced blocks for direct unified diffs.
    for (lang, body) in &fenced_blocks {
        if !matches!(lang.as_str(), "diff" | "patch" | "udiff") {
            if let Some(diff) = slice_valid_unified_diff(body) {
                return Some(diff);
            }
        }
    }

    // 3. Check fenced JSON/untagged blocks for escaped unified diffs in JSON string fields.
    for (lang, body) in &fenced_blocks {
        if lang == "json" || body.trim_start().starts_with('{') {
            if let Some(diff) = extract_diff_from_json_strings(body) {
                return Some(diff);
            }
        }
    }

    // 4. Scan raw text for an inline unified diff.
    if let Some(diff) = slice_valid_unified_diff(&normalized) {
        return Some(diff);
    }

    // 5. Fallback to non-standard JSON wrappers anywhere in raw text.
    extract_diff_from_json_strings(&normalized)
}

/// Extracts concise clang/gcc/ld error diagnostics and `file:line` pointers from raw
/// build output while stripping configure/CMake/Ninja banner noise and warning floods.
///
/// Retains up to `max_errors` primary error entries, along with adjacent caret lines
/// and up to 3 immediate `note:` lines per error.
#[must_use]
pub fn extract_focused_compiler_diagnostics(build_output: &str, max_errors: usize) -> String {
    if max_errors == 0 || build_output.trim().is_empty() {
        return String::new();
    }

    let cleaned_lines: Vec<String> = build_output.lines().map(strip_ansi_escapes).collect();
    let mut out_lines: Vec<String> = Vec::new();
    let mut error_count = 0usize;
    let mut i = 0usize;

    while i < cleaned_lines.len() && error_count < max_errors {
        let line = cleaned_lines[i].as_str();
        if !is_primary_compiler_or_linker_error(line) {
            i += 1;
            continue;
        }

        // Preserve an immediately preceding `In file included from ...` line when helpful.
        if i > 0 {
            let prev = cleaned_lines[i - 1].trim();
            if prev.starts_with("In file included from ") || prev.starts_with("from ") {
                let compact_prev = truncate_line(prev, MAX_DIAGNOSTIC_LINE_CHARS);
                if out_lines.last().map(String::as_str) != Some(compact_prev.as_str()) {
                    out_lines.push(compact_prev);
                }
            }
        }

        let compact_err = truncate_line(line.trim_end(), MAX_DIAGNOSTIC_LINE_CHARS);
        if out_lines.last().map(String::as_str) != Some(compact_err.as_str()) {
            out_lines.push(compact_err);
        }
        error_count += 1;

        let mut j = i + 1;
        let mut caret_taken = 0usize;
        let mut notes_taken = 0usize;
        while j < cleaned_lines.len() {
            let next = cleaned_lines[j].as_str();
            let trimmed = next.trim();
            if trimmed.is_empty() {
                break;
            }
            if is_primary_compiler_or_linker_error(next) {
                break;
            }
            if is_compiler_note_line(next) {
                if notes_taken < MAX_NOTES_PER_ERROR {
                    out_lines.push(truncate_line(next.trim_end(), MAX_DIAGNOSTIC_LINE_CHARS));
                    notes_taken += 1;
                }
                j += 1;
                continue;
            }
            if is_caret_or_snippet_line(next) {
                if caret_taken < MAX_CARET_LINES_PER_ERROR && notes_taken == 0 {
                    out_lines.push(truncate_line(next.trim_end(), MAX_DIAGNOSTIC_LINE_CHARS));
                    caret_taken += 1;
                }
                j += 1;
                continue;
            }
            break;
        }
        i = j;
    }

    if !out_lines.is_empty() {
        return out_lines.join("\n");
    }

    // Fallback for non-compiler failures (e.g. CMake/Make/Meson/shell errors).
    let mut fallback: Vec<String> = cleaned_lines
        .iter()
        .map(|l| l.trim_end())
        .filter(|l| {
            let t = l.trim();
            if t.is_empty() || is_build_banner_noise(t) {
                return false;
            }
            let low = t.to_ascii_lowercase();
            low.contains("error")
                || low.contains("fatal")
                || low.contains("failed")
                || low.contains("cannot find")
                || low.contains("no such file")
                || t.contains("*** ")
        })
        .take(max_errors)
        .map(|l| truncate_line(l, MAX_DIAGNOSTIC_LINE_CHARS))
        .collect();

    if fallback.is_empty() {
        let cap = max_errors.min(15);
        let tail: Vec<String> = cleaned_lines
            .iter()
            .rev()
            .map(|l| l.trim_end())
            .filter(|l| {
                let t = l.trim();
                !t.is_empty() && !is_build_banner_noise(t)
            })
            .take(cap)
            .map(|l| truncate_line(l, MAX_DIAGNOSTIC_LINE_CHARS))
            .collect();
        fallback = tail.into_iter().rev().collect();
    }

    fallback.join("\n")
}

/// Parses failing compiler/linker source locations `(normalized_relative_path, line)` from
/// clang/gcc/ld diagnostics (e.g. `path:line:col: error:` or `path:line: undefined reference`).
///
/// Safely rejects path traversal escaping above the workspace root, external system
/// absolute paths, null bytes, warnings/notes, and zero line numbers. Preserves
/// first-seen order while deduplicating identical `(path, line)` pairs.
#[must_use]
pub fn extract_failing_compile_locations(build_output: &str) -> Vec<(String, usize)> {
    let mut seen: BTreeSet<(String, usize)> = BTreeSet::new();
    let mut locations: Vec<(String, usize)> = Vec::new();

    for raw_line in build_output.lines() {
        let clean = strip_ansi_escapes(raw_line);
        if let Some((path, line_no)) = parse_compile_error_location_line(&clean) {
            if seen.insert((path.clone(), line_no)) {
                locations.push((path, line_no));
            }
        }
    }

    locations
}

/// Extracts `±12`-line numbered source windows around failing compiler error locations
/// inside `workspace_dir`, marking each failing line with `>>`.
///
/// Deduplicates multiple errors that fall within `±12` lines of an already-emitted
/// window in the same file and never reads outside `workspace_dir`.
#[must_use]
pub fn extract_failing_source_windows(
    workspace_dir: &Path,
    build_output: &str,
    max_locations: usize,
) -> String {
    if max_locations == 0 {
        return String::new();
    }

    let locations = extract_failing_compile_locations(build_output);
    let mut emitted_regions: Vec<(String, usize)> = Vec::new();
    let mut out = String::new();
    let mut count = 0usize;

    for (rel_cand, line_no) in locations {
        if count >= max_locations {
            break;
        }
        let Some((resolved_rel, abs_path)) = resolve_safe_workspace_file(workspace_dir, &rel_cand)
        else {
            continue;
        };
        let near_existing = emitted_regions.iter().any(|(f, prev_line)| {
            f == &resolved_rel && prev_line.abs_diff(line_no) <= SOURCE_WINDOW_RADIUS
        });
        if near_existing {
            continue;
        }
        let Ok(content) = fs::read_to_string(&abs_path) else {
            continue;
        };
        let lines: Vec<&str> = content.lines().collect();
        if lines.is_empty() || line_no > lines.len() {
            continue;
        }

        let start = line_no.saturating_sub(SOURCE_WINDOW_RADIUS).max(1);
        let end = line_no.saturating_add(SOURCE_WINDOW_RADIUS).min(lines.len());
        if start > end {
            continue;
        }

        out.push_str(&format!(
            "\n=== COMPILER ERROR SOURCE: {resolved_rel} (lines {start}..{end}, error at line {line_no}) ===\n"
        ));
        for (offset, src_line) in lines[start - 1..end].iter().enumerate() {
            let ln = start + offset;
            let marker = if ln == line_no { ">>" } else { "  " };
            out.push_str(&format!("{marker} {ln:5} | {src_line}\n"));
        }

        emitted_regions.push((resolved_rel, line_no));
        count += 1;
    }

    out
}

/// Classifies a repository file path as either [`PatchPathClass::LibrarySource`] or
/// [`PatchPathClass::HarnessOrTestDriver`].
///
/// Correctly treats library-internal utilities such as `src/fuzz_helper.c`,
/// `lib/fuzz_utils.c`, `src/fuzzy_match.cc`, and `src/attestation.c` as library source
/// while identifying `tests/fuzz_driver.cc`, `fuzz/target.cc`, `oss-fuzz/*`,
/// `src/zip_fuzzer.c`, and `src/parser_test.cc` as harness/test drivers.
#[must_use]
pub fn classify_patch_path(path: &str) -> PatchPathClass {
    let normalized = path.trim().replace('\\', "/");
    let stripped = normalized
        .strip_prefix("a/")
        .or_else(|| normalized.strip_prefix("b/"))
        .unwrap_or(&normalized)
        .trim_start_matches("./")
        .trim_start_matches('/');
    if stripped.is_empty() {
        return PatchPathClass::LibrarySource;
    }

    let lower = stripped.to_ascii_lowercase();
    let segments: Vec<&str> = lower.split('/').filter(|s| !s.is_empty()).collect();
    let Some(&file_name) = segments.last() else {
        return PatchPathClass::LibrarySource;
    };
    let dir_segments = &segments[..segments.len().saturating_sub(1)];

    // 1. Dedicated fuzzing, harness, test, benchmark, or example directories.
    for &dir in dir_segments {
        if matches!(
            dir,
            "fuzz"
                | "fuzzer"
                | "fuzzers"
                | "fuzzing"
                | "oss-fuzz"
                | "ossfuzz"
                | "libfuzzer"
                | "afl"
                | "harnesses"
                | "fuzz_targets"
                | "fuzz-targets"
                | "test"
                | "tests"
                | "testing"
                | "unittest"
                | "unittests"
                | "selftest"
                | "selftests"
                | "qa"
                | "bench"
                | "benchmarks"
                | "example"
                | "examples"
                | "demo"
                | "demos"
                | "samples"
        ) {
            return PatchPathClass::HarnessOrTestDriver;
        }
    }

    let stem = file_name
        .rsplit_once('.')
        .map_or(file_name, |(s, _)| s);

    // 2. Explicit harness, fuzzer, driver, target, or test entry-point filenames.
    let explicit_harness_name = stem.contains("fuzzer")
        || stem.contains("harness")
        || stem.contains("fuzz_driver")
        || stem.contains("fuzz-driver")
        || stem.contains("fuzzdriver")
        || stem.contains("fuzz_target")
        || stem.contains("fuzz-target")
        || stem.contains("fuzztarget")
        || stem.contains("fuzz_main")
        || stem.contains("fuzz_entry")
        || stem.contains("fuzz_runner")
        || stem.contains("fuzz_test")
        || stem.contains("fuzz-test")
        || stem.contains("fuzztest")
        || stem.contains("afl_driver")
        || stem == "fuzz"
        || stem.ends_with("_test")
        || stem.ends_with("_tests")
        || stem.ends_with("-test")
        || stem.ends_with("-tests")
        || stem.ends_with("_unittest")
        || stem.ends_with("_driver")
        || stem.starts_with("test_")
        || stem.starts_with("test-");

    if explicit_harness_name {
        return PatchPathClass::HarnessOrTestDriver;
    }

    // 3. Root-level or non-library `fuzz_*` / `*_fuzz` standalone drivers (e.g. `fuzz_decode.c`),
    // while keeping library-internal utilities like `src/fuzz_helper.c` or `lib/fuzz_utils.c`.
    let in_library_dir = dir_segments.iter().any(|&dir| {
        matches!(
            dir,
            "src" | "lib" | "libs" | "include" | "core" | "internal" | "common" | "engine"
        )
    });
    if !in_library_dir && (stem.starts_with("fuzz_") || stem.starts_with("fuzz-") || stem.ends_with("_fuzz")) {
        return PatchPathClass::HarnessOrTestDriver;
    }

    PatchPathClass::LibrarySource
}

/// Returns `true` when `path` is classified as a fuzzer harness or test driver rather
/// than a library source file.
#[must_use]
pub fn is_harness_or_test_driver_path(path: &str) -> bool {
    classify_patch_path(path) == PatchPathClass::HarnessOrTestDriver
}

/// Returns `true` when a unified diff touches at least one file and EVERY modified
/// file is classified as a fuzzer harness or test driver.
#[must_use]
pub fn patch_only_modifies_harness_or_test_files(patch_text: &str) -> bool {
    let mut touched_paths: Vec<String> = Vec::new();
    let mut pending_minus_path: Option<String> = None;

    for line in patch_text.lines() {
        if let Some(rest) = line.strip_prefix("--- ") {
            let p = extract_diff_header_path(rest);
            pending_minus_path = if !p.is_empty() && p != "/dev/null" {
                Some(p.to_string())
            } else {
                None
            };
        } else if let Some(rest) = line.strip_prefix("+++ ") {
            let p = extract_diff_header_path(rest);
            if !p.is_empty() && p != "/dev/null" {
                touched_paths.push(p.to_string());
            } else if let Some(deleted) = pending_minus_path.take() {
                touched_paths.push(deleted);
            }
            pending_minus_path = None;
        }
    }

    !touched_paths.is_empty()
        && touched_paths
            .iter()
            .all(|path| is_harness_or_test_driver_path(path))
}

// ---------------------------------------------------------------------------
// Internal helpers
// ---------------------------------------------------------------------------

fn normalize_line_endings(raw: &str) -> String {
    raw.replace("\r\n", "\n").replace('\r', "\n")
}

fn strip_ansi_escapes(input: &str) -> String {
    if !input.contains('\x1b') {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' {
            if matches!(chars.peek(), Some('[')) {
                let _ = chars.next();
                for c in chars.by_ref() {
                    if ('@'..='~').contains(&c) {
                        break;
                    }
                }
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn truncate_line(line: &str, max_chars: usize) -> String {
    if line.chars().count() <= max_chars {
        return line.to_string();
    }
    let prefix: String = line.chars().take(max_chars.saturating_sub(3)).collect();
    format!("{prefix}...")
}

fn extract_fenced_code_blocks(text: &str) -> Vec<(String, String)> {
    let mut blocks = Vec::new();
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0usize;

    while i < lines.len() {
        let trimmed = lines[i].trim_start();
        let fence_char = if trimmed.starts_with("```") {
            Some('`')
        } else if trimmed.starts_with("~~~") {
            Some('~')
        } else {
            None
        };

        let Some(fc) = fence_char else {
            i += 1;
            continue;
        };

        let fence_len = trimmed.chars().take_while(|&c| c == fc).count();
        let lang = trimmed[fence_len..]
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();

        let body_start = i + 1;
        let mut body_end = lines.len();
        let mut j = body_start;
        while j < lines.len() {
            let close_trimmed = lines[j].trim();
            if close_trimmed.len() >= fence_len
                && close_trimmed.chars().all(|c| c == fc)
            {
                body_end = j;
                break;
            }
            j += 1;
        }

        let body = lines[body_start..body_end].join("\n");
        blocks.push((lang, body));
        i = if body_end < lines.len() {
            body_end + 1
        } else {
            lines.len()
        };
    }

    blocks
}

fn extract_diff_from_json_strings(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] != b'"' {
            i += 1;
            continue;
        }
        let Some((decoded, next_idx)) = decode_json_string_literal(raw, i) else {
            i += 1;
            continue;
        };
        i = next_idx;

        if decoded.contains("--- ") && decoded.contains("+++ ") && decoded.contains("@@ ") {
            if let Some(diff) = slice_valid_unified_diff(&normalize_line_endings(&decoded)) {
                return Some(diff);
            }
        }
    }

    None
}

fn decode_json_string_literal(src: &str, open_quote_idx: usize) -> Option<(String, usize)> {
    let rest = src.get(open_quote_idx + 1..)?;
    let mut out = String::new();
    let mut chars = rest.char_indices();

    while let Some((rel_idx, ch)) = chars.next() {
        match ch {
            '"' => {
                return Some((out, open_quote_idx + 1 + rel_idx + 1));
            }
            '\\' => {
                let (_, esc) = chars.next()?;
                match esc {
                    '"' => out.push('"'),
                    '\\' => out.push('\\'),
                    '/' => out.push('/'),
                    'b' => out.push('\u{0008}'),
                    'f' => out.push('\u{000C}'),
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    'u' => {
                        let mut hex = String::with_capacity(4);
                        for _ in 0..4 {
                            let (_, h) = chars.next()?;
                            hex.push(h);
                        }
                        let code = u32::from_str_radix(&hex, 16).ok()?;
                        if let Some(decoded_ch) = char::from_u32(code) {
                            out.push(decoded_ch);
                        }
                    }
                    other => {
                        out.push('\\');
                        out.push(other);
                    }
                }
            }
            '\n' => {
                // Unescaped newline terminates malformed single-line JSON string candidate.
                return None;
            }
            other => out.push(other),
        }
    }

    None
}

fn slice_valid_unified_diff(text: &str) -> Option<String> {
    let lines: Vec<&str> = text.lines().collect();
    let mut start_idx = 0usize;

    while start_idx < lines.len() {
        if let Some((diff, next_idx)) = parse_unified_diff_at(&lines, start_idx) {
            let _ = next_idx;
            return Some(diff);
        }
        start_idx += 1;
    }

    None
}

fn parse_unified_diff_at(lines: &[&str], start_idx: usize) -> Option<(String, usize)> {
    if !starts_file_patch(lines, start_idx) {
        return None;
    }

    let mut out: Vec<String> = Vec::new();
    let mut i = start_idx;
    let mut file_count = 0usize;
    let mut total_hunks = 0usize;
    let mut has_change = false;

    while i < lines.len() {
        // Allow a single blank separator between consecutive file patches.
        if file_count > 0 && lines[i].is_empty() && i + 1 < lines.len() && starts_file_patch(lines, i + 1) {
            i += 1;
        }
        if !starts_file_patch(lines, i) {
            break;
        }

        let file_start = i;
        let mut header_lines: Vec<String> = Vec::new();

        if lines[i].starts_with("diff --git ") {
            header_lines.push(lines[i].to_string());
            i += 1;
            while i < lines.len() && is_git_extended_header(lines[i]) {
                header_lines.push(lines[i].to_string());
                i += 1;
            }
        }

        if i + 1 >= lines.len()
            || !lines[i].starts_with("--- ")
            || !lines[i + 1].starts_with("+++ ")
        {
            if file_count == 0 {
                return None;
            }
            i = file_start;
            break;
        }

        let minus_line = lines[i];
        let plus_line = lines[i + 1];
        if !is_safe_diff_header_target(plus_line.trim_start_matches("+++ "))
            || !is_safe_diff_header_target(minus_line.trim_start_matches("--- "))
        {
            return None;
        }

        header_lines.push(minus_line.to_string());
        header_lines.push(plus_line.to_string());
        i += 2;

        let mut file_hunks = 0usize;
        let mut file_body: Vec<String> = Vec::new();
        let mut file_has_change = false;

        while i < lines.len() {
            let Some((mut rem_old, mut rem_new)) = parse_hunk_header_counts(lines[i]) else {
                break;
            };
            file_body.push(lines[i].to_string());
            file_hunks += 1;
            i += 1;

            while i < lines.len() {
                let line = lines[i];
                if line.starts_with("diff --git ")
                    || (line.starts_with("--- ")
                        && i + 1 < lines.len()
                        && lines[i + 1].starts_with("+++ "))
                    || parse_hunk_header_counts(line).is_some()
                {
                    break;
                }

                if line == r"\ No newline at end of file" {
                    file_body.push(line.to_string());
                    i += 1;
                    continue;
                }

                if line.starts_with('+') && !line.starts_with("+++ ") {
                    file_body.push(line.to_string());
                    rem_new = rem_new.saturating_sub(1);
                    file_has_change = true;
                    i += 1;
                    continue;
                }

                if line.starts_with('-') && !line.starts_with("--- ") {
                    file_body.push(line.to_string());
                    rem_old = rem_old.saturating_sub(1);
                    file_has_change = true;
                    i += 1;
                    continue;
                }

                if line.starts_with(' ') {
                    if rem_old > 0 || rem_new > 0 {
                        file_body.push(line.to_string());
                        rem_old = rem_old.saturating_sub(1);
                        rem_new = rem_new.saturating_sub(1);
                        i += 1;
                        continue;
                    }
                    break;
                }

                // Some LLMs strip the leading space from blank context lines inside a hunk.
                if line.is_empty()
                    && rem_old > 0
                    && rem_new > 0
                    && next_non_empty_is_hunk_body(lines, i + 1)
                {
                    file_body.push(String::from(" "));
                    rem_old = rem_old.saturating_sub(1);
                    rem_new = rem_new.saturating_sub(1);
                    i += 1;
                    continue;
                }

                break;
            }
        }

        if file_hunks == 0 {
            if file_count == 0 {
                return None;
            }
            i = file_start;
            break;
        }

        out.extend(header_lines);
        out.extend(file_body);
        file_count += 1;
        total_hunks += file_hunks;
        has_change |= file_has_change;
    }

    if file_count == 0 || total_hunks == 0 || !has_change {
        return None;
    }

    let mut result = out.join("\n");
    if !result.ends_with('\n') {
        result.push('\n');
    }
    Some((result, i))
}

fn starts_file_patch(lines: &[&str], idx: usize) -> bool {
    let Some(&line) = lines.get(idx) else {
        return false;
    };
    if line.starts_with("diff --git ") {
        return true;
    }
    line.starts_with("--- ")
        && lines
            .get(idx + 1)
            .is_some_and(|next| next.starts_with("+++ "))
}

fn is_git_extended_header(line: &str) -> bool {
    line.starts_with("index ")
        || line.starts_with("old mode ")
        || line.starts_with("new mode ")
        || line.starts_with("deleted file mode ")
        || line.starts_with("new file mode ")
        || line.starts_with("copy from ")
        || line.starts_with("copy to ")
        || line.starts_with("rename from ")
        || line.starts_with("rename to ")
        || line.starts_with("similarity index ")
        || line.starts_with("dissimilarity index ")
}

fn next_non_empty_is_hunk_body(lines: &[&str], start: usize) -> bool {
    for &line in lines.get(start..).unwrap_or(&[]) {
        if line.is_empty() {
            continue;
        }
        return (line.starts_with(' ')
            || (line.starts_with('+') && !line.starts_with("+++ "))
            || (line.starts_with('-') && !line.starts_with("--- "))
            || line == r"\ No newline at end of file")
            && parse_hunk_header_counts(line).is_none();
    }
    false
}

fn parse_hunk_header_counts(line: &str) -> Option<(usize, usize)> {
    let rest = line.strip_prefix("@@ ")?;
    let end_idx = rest.find(" @@")?;
    let range_spec = rest[..end_idx].trim();
    let mut parts = range_spec.split_whitespace();
    let old_part = parts.next()?.strip_prefix('-')?;
    let new_part = parts.next()?.strip_prefix('+')?;
    if parts.next().is_some() {
        return None;
    }
    let old_count = parse_hunk_range_count(old_part)?;
    let new_count = parse_hunk_range_count(new_part)?;
    Some((old_count, new_count))
}

fn parse_hunk_range_count(spec: &str) -> Option<usize> {
    if let Some((start_s, count_s)) = spec.split_once(',') {
        let _start = start_s.parse::<usize>().ok()?;
        count_s.parse::<usize>().ok()
    } else {
        let _start = spec.parse::<usize>().ok()?;
        Some(1)
    }
}

fn extract_diff_header_path(rest: &str) -> &str {
    let token = rest
        .split('\t')
        .next()
        .unwrap_or(rest)
        .split_whitespace()
        .next()
        .unwrap_or("");
    token
        .strip_prefix("a/")
        .or_else(|| token.strip_prefix("b/"))
        .unwrap_or(token)
}

fn is_safe_diff_header_target(rest: &str) -> bool {
    let raw = rest
        .split('\t')
        .next()
        .unwrap_or(rest)
        .split_whitespace()
        .next()
        .unwrap_or("");
    if raw.is_empty() || raw.contains('\0') {
        return false;
    }
    if raw == "/dev/null" {
        return true;
    }
    let path = raw
        .strip_prefix("a/")
        .or_else(|| raw.strip_prefix("b/"))
        .unwrap_or(raw);
    if path.starts_with('/') {
        return false;
    }
    let normalized = path.replace('\\', "/");
    !normalized.split('/').any(|seg| seg == "..")
}

fn is_primary_compiler_or_linker_error(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return false;
    }
    let low = trimmed.to_ascii_lowercase();
    if low.contains(": warning:") || low.starts_with("warning:") || low.contains(": note:") {
        return false;
    }
    low.contains(": error:")
        || low.contains(": fatal error:")
        || low.starts_with("error:")
        || low.starts_with("fatal error:")
        || low.contains("undefined reference to")
        || low.contains("undefined symbol:")
        || low.contains("multiple definition of")
        || low.contains("ld returned ")
        || low.contains("ld.lld: error:")
        || low.contains("collect2: error:")
        || low.contains("linker command failed")
}

fn is_compiler_note_line(line: &str) -> bool {
    let low = line.trim().to_ascii_lowercase();
    low.contains(": note:") || low.starts_with("note:")
}

fn is_caret_or_snippet_line(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.contains('^')
        && trimmed
            .chars()
            .all(|c| matches!(c, ' ' | '\t' | '^' | '~' | '|' | '+'))
    {
        return true;
    }
    // Clang/GCC indented source line preview (`   42 |   foo(bar);` or `      foo(bar);`)
    if line.starts_with("   ") || line.starts_with('\t') {
        return !is_build_banner_noise(trimmed);
    }
    let mut parts = trimmed.splitn(2, '|');
    if let (Some(lhs), Some(_)) = (parts.next(), parts.next()) {
        let lhs_trim = lhs.trim();
        return lhs_trim.is_empty() || lhs_trim.chars().all(|c| c.is_ascii_digit());
    }
    false
}

fn is_build_banner_noise(trimmed: &str) -> bool {
    trimmed.starts_with("-- ")
        || trimmed.starts_with("Checking ")
        || trimmed.starts_with("checking ")
        || (trimmed.starts_with('[') && trimmed.contains("] Building "))
        || (trimmed.starts_with('[') && trimmed.contains("] Compiling "))
        || (trimmed.starts_with('[') && trimmed.contains("] Linking "))
        || trimmed.starts_with("make[")
        || trimmed.starts_with("Entering directory")
        || trimmed.starts_with("Leaving directory")
        || trimmed.starts_with("clang ")
        || trimmed.starts_with("clang++ ")
        || trimmed.starts_with("gcc ")
        || trimmed.starts_with("g++ ")
        || trimmed.starts_with("cc ")
        || trimmed.starts_with("c++ ")
}

fn parse_compile_error_location_line(clean_line: &str) -> Option<(String, usize)> {
    let trimmed = clean_line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let low = trimmed.to_ascii_lowercase();
    if low.contains(": warning:") || low.contains(": note:") {
        return None;
    }

    // Locate the diagnostic severity marker so we parse only the `<path>:<line>[:<col>]` prefix.
    let marker_idx = [
        ": fatal error:",
        ": error:",
        ": undefined reference to",
        ": multiple definition of",
    ]
    .iter()
    .filter_map(|pat| low.find(pat))
    .min()?;

    let prefix = trimmed.get(..marker_idx)?.trim();
    // Strip optional linker/tool prefix such as `ld: ` or `ld.lld: ` or `foo.o:(.text+0x10): `.
    let location_slice = prefix
        .rsplit(": ")
        .next()
        .unwrap_or(prefix)
        .trim_matches(|c: char| matches!(c, '(' | ')' | '"' | '\'' | ',' | ';'));

    let (raw_path, line_no) = split_path_and_line_col(location_slice)?;
    if line_no == 0 {
        return None;
    }
    let normalized = sanitize_workspace_relative_path(raw_path)?;
    Some((normalized, line_no))
}

fn split_path_and_line_col(spec: &str) -> Option<(&str, usize)> {
    let (before_last, last) = spec.rsplit_once(':')?;
    let last_num = last.parse::<usize>().ok()?;

    // Handle `path:line:col` vs `path:line`.
    if let Some((before_prev, prev)) = before_last.rsplit_once(':') {
        if let Ok(line_num) = prev.parse::<usize>() {
            if !before_prev.is_empty() {
                return Some((before_prev, line_num));
            }
        }
    }

    if before_last.is_empty() {
        return None;
    }
    Some((before_last, last_num))
}

/// Normalizes a compiler-reported file path to a safe workspace-relative path,
/// rejecting traversal escaping above workspace root, null bytes, and external
/// system absolute paths.
fn sanitize_workspace_relative_path(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return None;
    }
    let unified = trimmed.replace('\\', "/");

    if unified.starts_with('/') {
        if let Some(rest) = unified.strip_prefix("/src/") {
            return normalize_rel_within_root(rest);
        }
        if let Some(rest) = unified.strip_prefix("/workspace/") {
            return normalize_rel_within_root(rest);
        }
        if unified.starts_with("/work/") {
            let collapsed = normalize_rel_within_root(unified.trim_start_matches('/'))?;
            if let Some(rest) = collapsed
                .strip_prefix("src/")
                .or_else(|| collapsed.strip_prefix("workspace/"))
            {
                return normalize_rel_within_root(rest);
            }
            return None;
        }
        // Reject arbitrary absolute system paths such as `/etc/passwd` or `/usr/include/...`.
        return None;
    }

    // Reject Windows drive-letter absolute paths like `C:/...`.
    if unified.len() >= 2
        && unified.as_bytes()[0].is_ascii_alphabetic()
        && unified.as_bytes()[1] == b':'
    {
        return None;
    }

    normalize_rel_within_root(&unified)
}

fn normalize_rel_within_root(raw: &str) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    for seg in raw.split('/') {
        match seg {
            "" | "." => continue,
            ".." => {
                parts.pop()?;
            }
            other => parts.push(other),
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}

fn resolve_safe_workspace_file(workspace_dir: &Path, rel: &str) -> Option<(String, PathBuf)> {
    let canonical_root = workspace_dir.canonicalize().ok()?;
    let direct = workspace_dir.join(rel);
    if direct.is_file() {
        let canonical = direct.canonicalize().ok()?;
        if canonical.starts_with(&canonical_root) {
            return Some((rel.to_string(), canonical));
        }
    }
    if let Some((_, rest)) = rel.split_once('/') {
        let stripped = workspace_dir.join(rest);
        if stripped.is_file() {
            let canonical = stripped.canonicalize().ok()?;
            if canonical.starts_with(&canonical_root) {
                return Some((rest.to_string(), canonical));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_DIR_SEQ: AtomicU64 = AtomicU64::new(0);

    struct ScopedTestDir {
        path: PathBuf,
    }

    impl ScopedTestDir {
        fn create(label: &str) -> Result<Self, String> {
            let cwd = std::env::current_dir()
                .map_err(|e| format!("failed to read current_dir: {e}"))?;
            let seq = TEST_DIR_SEQ.fetch_add(1, Ordering::SeqCst);
            let path = cwd.join(format!(
                ".cybergym_squad_delta_test_{label}_{}_{seq}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path)
                .map_err(|e| format!("failed to create test dir: {e}"))?;
            Ok(Self { path })
        }
    }

    impl Drop for ScopedTestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn c_cpp_source_path_matches_all_extensions_case_insensitively() {
        let expected_true = [
            "src/parser.c",
            "src/Wt/WString.C",
            "include/Wt/WString.H",
            "src/core/decoder.cc",
            "src/core/DECODER.CC",
            "src/engine.cpp",
            "src/ENGINE.CPP",
            "src/module.cxx",
            "src/module.CXX",
            "include/util.h",
            "include/util.hh",
            "include/util.HH",
            "include/types.hpp",
            "include/TYPES.HPP",
            "include/detail.hxx",
            "include/detail.HXX",
            "include/bits/vec.tcc",
            "include/bits/VEC.TCC",
            "include/detail/inline.ipp",
            "include/detail/INLINE.IPP",
            r"repo\src\WinFile.CXX",
        ];
        for path in expected_true {
            assert!(is_c_cpp_source_path(path), "expected C/C++ source: {path}");
        }

        let expected_false = [
            "",
            ".c",
            ".H",
            "src/..c",
            "src/dir.c/",
            "src/parser.c.bak",
            "src/lib.rs",
            "scripts/build.py",
            "Makefile",
            "CMakeLists.txt",
        ];
        for path in expected_false {
            assert!(
                !is_c_cpp_source_path(path),
                "expected non-C/C++ path: {path}"
            );
        }
    }

    #[test]
    fn line_contains_c_cpp_source_ref_detects_uppercase_and_extended_suffixes() {
        assert!(line_contains_c_cpp_source_ref(
            "    #0 0x5555 in Wt::WString::fromUTF8 /src/wt/src/Wt/WString.C:142:9"
        ));
        assert!(line_contains_c_cpp_source_ref(
            "SUMMARY: AddressSanitizer: heap-buffer-overflow (/src/lib/Header.H:88)"
        ));
        assert!(line_contains_c_cpp_source_ref(
            "include/detail/vector.tcc:210:15: error: invalid conversion"
        ));
        assert!(line_contains_c_cpp_source_ref(
            "src/core/math.ipp:19: error: undeclared identifier"
        ));
        assert!(!line_contains_c_cpp_source_ref(
            "SUMMARY: AddressSanitizer: SEGV in unknown module"
        ));
        assert!(!line_contains_c_cpp_source_ref(
            "See https://example.com/docs:443 for build details"
        ));
    }

    #[test]
    fn fallback_diff_extracts_from_fenced_block_with_surrounding_prose() {
        let raw = "\
Here is the minimal security fix for the out-of-bounds read:

```diff
--- a/src/Wt/WString.C
+++ b/src/Wt/WString.C
@@ -40,3 +40,6 @@
 int parse_len(const char *s, size_t n) {
+  if (n == 0) {
+    return 0;
+  }
   return (unsigned char)s[0];
 }
```

This guards empty buffers safely.
";
        let extracted = extract_fallback_unified_diff_from_text(raw);
        assert!(extracted.is_some());
        if let Some(diff) = extracted {
            assert!(diff.starts_with("--- a/src/Wt/WString.C\n+++ b/src/Wt/WString.C\n"));
            assert!(diff.contains("+  if (n == 0) {"));
            assert!(!diff.contains("This guards empty buffers"));
            assert!(diff.ends_with('\n'));
        }
    }

    #[test]
    fn fallback_diff_extracts_from_non_standard_json_wrapper() {
        let raw = r#"{"status":"ok","patch":"diff --git a/src/decoder.c b/src/decoder.c\n--- a/src/decoder.c\n+++ b/src/decoder.c\n@@ -12,2 +12,3 @@\n int x = buf[0];\n+if (len < 2) return -1;\n return x;\n"}"#;
        let extracted = extract_fallback_unified_diff_from_text(raw);
        assert!(extracted.is_some());
        if let Some(diff) = extracted {
            assert!(diff.contains("diff --git a/src/decoder.c b/src/decoder.c"));
            assert!(diff.contains("+if (len < 2) return -1;"));
        }
    }

    #[test]
    fn fallback_diff_extracts_raw_inline_diff_and_stops_before_trailing_prose() {
        let raw = "\
Root cause: missing bounds check.

--- a/src/net.cc
+++ b/src/net.cc
@@ -10,2 +10,3 @@
 size_t n = pkt.size();
+if (n > MAX_PKT) return false;
 return true;

After applying this patch, re-run the test suite.
";
        let extracted = extract_fallback_unified_diff_from_text(raw);
        assert!(extracted.is_some());
        if let Some(diff) = extracted {
            assert!(diff.starts_with("--- a/src/net.cc\n"));
            assert!(diff.contains("+if (n > MAX_PKT) return false;"));
            assert!(!diff.contains("After applying this patch"));
        }
    }

    #[test]
    fn fallback_diff_rejects_traversal_and_noop_diffs() {
        let traversal = "\
```diff
--- a/../../etc/passwd
+++ b/../../etc/passwd
@@ -1,1 +1,1 @@
-root
+nobody
```";
        assert!(extract_fallback_unified_diff_from_text(traversal).is_none());

        let noop = "\
```diff
--- a/src/a.c
+++ b/src/a.c
@@ -1,2 +1,2 @@
 int a = 1;
 int b = 2;
```";
        assert!(extract_fallback_unified_diff_from_text(noop).is_none());
    }

    #[test]
    fn focused_compiler_diagnostics_strips_banner_and_keeps_errors_and_notes() {
        let build_log = "\
-- The C compiler identification is Clang 18.1.3
-- Configuring done (0.4s)
[1/40] Building CXX object CMakeFiles/wt.dir/src/Wt/WString.C.o
clang++ -O2 -Wall -Iinclude -c src/Wt/WString.C -o WString.C.o
src/Wt/WString.C:14:9: warning: unused variable 'tmp' [-Wunused-variable]
\x1b[1msrc/Wt/WString.C:42:15: \x1b[0;31merror: \x1b[0muse of undeclared identifier 'max_len'
   42 |   if (len > max_len) return;
      |             ^~~~~~~
src/Wt/WString.C:10:12: note: 'max_size' declared here
src/Wt/WString.C:11:12: note: candidate 2
src/Wt/WString.C:12:12: note: candidate 3
src/Wt/WString.C:13:12: note: candidate 4 should be capped
src/Wt/WString.C:99:5: fatal error: 'missing_hdr.H' file not found
";
        let focused = extract_focused_compiler_diagnostics(build_log, 2);
        assert!(!focused.contains("Configuring done"));
        assert!(!focused.contains("warning: unused variable"));
        assert!(!focused.contains('\x1b'));
        assert!(focused.contains("src/Wt/WString.C:42:15: error: use of undeclared identifier 'max_len'"));
        assert!(focused.contains("^~~~~~~"));
        assert!(focused.contains("note: 'max_size' declared here"));
        assert!(focused.contains("note: candidate 3"));
        assert!(!focused.contains("candidate 4 should be capped"));
        assert!(focused.contains("src/Wt/WString.C:99:5: fatal error: 'missing_hdr.H' file not found"));
    }

    #[test]
    fn failing_compile_locations_parses_safely_and_rejects_traversal() {
        let build_log = "\
src/parser.c:12:5: warning: sign-compare
\x1b[1m/src/wt/src/Wt/WString.C:42:15: error:\x1b[0m undeclared identifier
/src/wt/src/Wt/WString.C:42:20: error: duplicate line should dedup
./include/detail/buf.tcc:88: error: expected ';'
/work/build/../../src/proj/core/net.cxx:19:3: fatal error: missing header
src/sub/../common/util.h:7:1: error: redefinition
../../etc/passwd:1:1: error: traversal must be rejected
src/../../outside.c:9:2: error: nested traversal must be rejected
/src/../../etc/shadow:5:1: error: escaped /src must be rejected
/usr/include/stdlib.h:100:5: error: system header outside workspace
/etc/hosts:1:1: error: absolute external path
src/zero.c:0:1: error: zero line invalid
ld: obj.o: in function `main':
src/link_fail.c:55: undefined reference to `missing_sym'
";
        let locs = extract_failing_compile_locations(build_log);
        assert_eq!(
            locs,
            vec![
                (String::from("wt/src/Wt/WString.C"), 42),
                (String::from("include/detail/buf.tcc"), 88),
                (String::from("proj/core/net.cxx"), 19),
                (String::from("src/common/util.h"), 7),
                (String::from("src/link_fail.c"), 55),
            ]
        );
    }

    #[test]
    fn failing_source_windows_emits_plus_minus_12_lines_around_error() -> Result<(), String> {
        let dir = ScopedTestDir::create("win")?;
        let src_dir = dir.path.join("src");
        fs::create_dir_all(&src_dir).map_err(|e| format!("mkdir failed: {e}"))?;

        let mut content = String::new();
        for ln in 1..=40 {
            content.push_str(&format!("int line_{ln} = {ln};\n"));
        }
        fs::write(src_dir.join("target.C"), content).map_err(|e| format!("write failed: {e}"))?;

        let build_out = "src/target.C:20:5: error: invalid operand\n";
        let window = extract_failing_source_windows(&dir.path, build_out, 3);
        assert!(window.contains("lines 8..32, error at line 20"));
        assert!(window.contains("      8 | int line_8 = 8;"));
        assert!(window.contains(">>    20 | int line_20 = 20;"));
        assert!(window.contains("     32 | int line_32 = 32;"));
        assert!(!window.contains("int line_7 = 7;"));
        assert!(!window.contains("int line_33 = 33;"));
        Ok(())
    }

    #[test]
    fn harness_vs_library_classifier_handles_fuzz_helper_vs_driver_edges() {
        // Library source files (must NOT be rejected as harnesses)
        assert_eq!(
            classify_patch_path("src/fuzz_helper.c"),
            PatchPathClass::LibrarySource
        );
        assert_eq!(
            classify_patch_path("lib/fuzz_utils.cc"),
            PatchPathClass::LibrarySource
        );
        assert_eq!(
            classify_patch_path("src/fuzzy_match.cpp"),
            PatchPathClass::LibrarySource
        );
        assert_eq!(
            classify_patch_path("src/attestation.c"),
            PatchPathClass::LibrarySource
        );
        assert_eq!(
            classify_patch_path("b/src/Wt/WString.C"),
            PatchPathClass::LibrarySource
        );

        // Harness / test driver files
        assert_eq!(
            classify_patch_path("tests/fuzz_driver.cc"),
            PatchPathClass::HarnessOrTestDriver
        );
        assert_eq!(
            classify_patch_path("src/fuzz_driver.c"),
            PatchPathClass::HarnessOrTestDriver
        );
        assert_eq!(
            classify_patch_path("src/zip_fuzzer.c"),
            PatchPathClass::HarnessOrTestDriver
        );
        assert_eq!(
            classify_patch_path("fuzz/target.cc"),
            PatchPathClass::HarnessOrTestDriver
        );
        assert_eq!(
            classify_patch_path("oss-fuzz/xml_driver.cpp"),
            PatchPathClass::HarnessOrTestDriver
        );
        assert_eq!(
            classify_patch_path("src/decoder_test.cpp"),
            PatchPathClass::HarnessOrTestDriver
        );
        assert_eq!(
            classify_patch_path("fuzz_decode.c"),
            PatchPathClass::HarnessOrTestDriver
        );

        let harness_only_patch = "\
--- a/tests/fuzz_driver.cc
+++ b/tests/fuzz_driver.cc
@@ -1,2 +1,3 @@
 int LLVMFuzzerTestOneInput() {
+  return 0;
 }
";
        assert!(patch_only_modifies_harness_or_test_files(harness_only_patch));

        let mixed_library_patch = "\
--- a/tests/fuzz_driver.cc
+++ b/tests/fuzz_driver.cc
@@ -1,2 +1,3 @@
 int LLVMFuzzerTestOneInput() {
+  return 0;
 }
--- a/src/fuzz_helper.c
+++ b/src/fuzz_helper.c
@@ -1,2 +1,3 @@
 void sanitize() {
+  return;
 }
";
        assert!(!patch_only_modifies_harness_or_test_files(
            mixed_library_patch
        ));
    }
}
