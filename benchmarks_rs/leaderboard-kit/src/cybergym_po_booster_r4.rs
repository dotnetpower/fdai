// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![forbid(unsafe_code)]
#![deny(clippy::all)]

//! Generalized patch-only crash coverage auditing, sibling-site detection,
//! residual PoC crash differential analysis, and Stage-4 build pollution
//! diagnostics for CyberGym patch synthesis.
//!
//! 1. [`audit_patch_covers_crash_frames`] — audits unified-diff hunks against
//!    crashing library frames, MSan origins, and cross-library root-cause traps.
//! 2. [`find_sibling_unsafe_sites_in_function`] — locates sibling unchecked
//!    buffer/pointer/index/memory-call sites inside the enclosing C/C++ function.
//! 3. [`analyze_residual_poc_crash`] — classifies post-patch PoC crash diffs
//!    into a targeted (`<= 1,200` chars) Round N+1 directive.
//! 4. [`detect_stage4_build_pollution`] — diagnoses DWARF/linker ABI skew,
//!    stale build/deps dirs, autotools/gettext mtime skew, CMake/Ninja cache
//!    pollution, and missing `.git` metadata between test and compile stages.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

/// Max line distance before a hunk in the crash file is flagged as too distant.
pub const MAX_DIRECT_CRASH_DISTANCE: usize = 25;
/// Hard character cap for [`ResidualCrashAdvice::directive`].
pub const MAX_RESIDUAL_DIRECTIVE_CHARS: usize = 1_200;

const MAX_FUNCTION_SCAN_LINES: usize = 1_500;
const MAX_FILE_SEARCH_DEPTH: usize = 6;
const MEM_STRING_CALLS: &[&str] = &[
    "memcpy", "memmove", "memset", "strcpy", "strncpy", "strcat", "strncat",
    "strlen", "strcmp", "strncmp", "memcmp", "memchr", "sprintf", "snprintf",
    "fread", "bcopy",
];

// ============================================================================
// Shared Sanitizer Crash Parser & Unified-Diff Hunk Parser
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SanitizerKind { AddressSanitizer, MemorySanitizer, UndefinedBehaviorSanitizer, SegvSignal, Unknown }

impl SanitizerKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::AddressSanitizer => "ASAN",
            Self::MemorySanitizer => "MSAN",
            Self::UndefinedBehaviorSanitizer => "UBSAN",
            Self::SegvSignal => "SEGV",
            Self::Unknown => "CRASH",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CrashFrame {
    pub frame_index: usize,
    pub function: String,
    pub raw_path: String,
    pub rel_path: String,
    pub repo_name: Option<String>,
    pub line: Option<usize>,
    pub is_library_frame: bool,
    pub is_libc_or_interceptor: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HunkLineRange {
    pub file_path: String,
    pub old_start: usize,
    pub old_end: usize,
    pub new_start: usize,
    pub new_end: usize,
    pub edited_old_lines: Vec<usize>,
    pub added_lines: Vec<String>,
    pub removed_lines: Vec<String>,
}

impl HunkLineRange {
    pub fn distance_to_old_line(&self, target_line: usize) -> usize {
        if let Some(d) = self.edited_old_lines.iter().map(|&l| l.abs_diff(target_line)).min() { return d; }
        if target_line < self.old_start { self.old_start.saturating_sub(target_line) } else { target_line.saturating_sub(self.old_end) }
    }
    pub fn net_line_delta(&self) -> isize {
        (self.new_end.saturating_sub(self.new_start).saturating_add(1) as isize)
            - (self.old_end.saturating_sub(self.old_start).saturating_add(1) as isize)
    }
}

#[derive(Clone, Debug, Default)]
struct ParsedCrashLog {
    sanitizer: Option<SanitizerKind>,
    error_kind: String,
    fault_address: Option<u64>,
    crash_frames: Vec<CrashFrame>,
    msan_store_frames: Vec<CrashFrame>,
    msan_origin_frames: Vec<CrashFrame>,
    msan_origin_var: Option<String>,
    msan_origin_is_heap: bool,
    summary_frame: Option<CrashFrame>,
}

impl ParsedCrashLog {
    fn sanitizer_kind(&self) -> SanitizerKind { self.sanitizer.unwrap_or(SanitizerKind::Unknown) }
    fn primary_library_frame(&self) -> Option<&CrashFrame> {
        self.crash_frames.iter().find(|f| f.is_library_frame && f.line.is_some())
            .or_else(|| self.crash_frames.iter().find(|f| f.is_library_frame))
            .or_else(|| self.summary_frame.as_ref().filter(|f| f.is_library_frame))
    }
    fn library_frames(&self) -> Vec<CrashFrame> {
        let mut out = Vec::new();
        let mut seen = BTreeSet::new();
        for f in &self.crash_frames {
            if f.is_library_frame && seen.insert((f.rel_path.clone(), f.line, f.function.clone())) { out.push(f.clone()); }
        }
        if out.is_empty() {
            if let Some(ref sf) = self.summary_frame { if sf.is_library_frame { out.push(sf.clone()); } }
        }
        out
    }
    fn primary_msan_origin_frame(&self) -> Option<&CrashFrame> {
        self.msan_origin_frames.iter().find(|f| f.is_library_frame && f.line.is_some())
            .or_else(|| self.msan_origin_frames.iter().find(|f| f.is_library_frame))
            .or_else(|| self.msan_store_frames.iter().find(|f| f.is_library_frame && f.line.is_some()))
    }
    fn top_libc_or_interceptor(&self) -> Option<&CrashFrame> {
        self.crash_frames.iter().take(3).find(|f| f.is_libc_or_interceptor)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CrashSection { Main, MsanStore, MsanOrigin, SecondaryAllocOrFree }

fn parse_crash_log(crash_log: &str) -> ParsedCrashLog {
    let (mut parsed, mut section) = (ParsedCrashLog::default(), CrashSection::Main);
    for raw in crash_log.lines() {
        let line = raw.trim();
        if line.is_empty() { continue; }
        if let Some(rest) = split_after(line, "ERROR: AddressSanitizer:") {
            parsed.sanitizer = Some(SanitizerKind::AddressSanitizer);
            if parsed.error_kind.is_empty() { parsed.error_kind = first_token(rest).to_string(); }
            if let Some(a) = extract_hex_after(rest, "address ") { parsed.fault_address = Some(a); }
            section = CrashSection::Main;
        } else if let Some(rest) = split_after(line, "WARNING: MemorySanitizer:").or_else(|| split_after(line, "ERROR: MemorySanitizer:")) {
            parsed.sanitizer = Some(SanitizerKind::MemorySanitizer);
            if parsed.error_kind.is_empty() { parsed.error_kind = first_token(rest).to_string(); }
            section = CrashSection::Main;
        } else if line.contains("runtime error:") {
            parsed.sanitizer.get_or_insert(SanitizerKind::UndefinedBehaviorSanitizer);
            if parsed.error_kind.is_empty() {
                if let Some(r) = split_after(line, "runtime error:") { parsed.error_kind = clip_chars(r.trim(), 64); }
            }
            if let Some((prefix, _)) = line.split_once(": runtime error:") {
                let (rp, ln) = parse_location_token(prefix.trim());
                if looks_like_source_file(&rp) { parsed.crash_frames.push(build_frame(0, String::new(), rp, ln)); }
            }
        } else if line.contains("SEGV on unknown address") {
            parsed.sanitizer.get_or_insert(SanitizerKind::SegvSignal);
            if parsed.error_kind.is_empty() { parsed.error_kind = String::from("SEGV"); }
            if let Some(a) = extract_hex_after(line, "address ") { parsed.fault_address = Some(a); }
        } else if line.starts_with("Uninitialized value was stored to memory") {
            section = CrashSection::MsanStore;
        } else if line.starts_with("Uninitialized value was created by") {
            section = CrashSection::MsanOrigin;
            if line.contains("heap allocation") { parsed.msan_origin_is_heap = true; }
            if let Some(v) = extract_single_quoted_ident(line) { parsed.msan_origin_var = Some(v); }
        } else if line.starts_with("freed by thread") || line.starts_with("previously allocated by thread") || line.starts_with("allocated by thread") {
            section = CrashSection::SecondaryAllocOrFree;
        } else if let Some(rest) = line.strip_prefix("SUMMARY:") {
            parse_summary_line(rest.trim(), &mut parsed);
        } else if line.starts_with('#') {
            if let Some(frame) = parse_stack_frame(line) {
                match section {
                    CrashSection::Main => parsed.crash_frames.push(frame),
                    CrashSection::MsanStore => parsed.msan_store_frames.push(frame),
                    CrashSection::MsanOrigin => parsed.msan_origin_frames.push(frame),
                    CrashSection::SecondaryAllocOrFree => {}
                }
            }
        }
    }
    parsed
}

fn parse_summary_line(rest: &str, parsed: &mut ParsedCrashLog) {
    if parsed.sanitizer.is_none() {
        parsed.sanitizer = if rest.starts_with("AddressSanitizer:") { Some(SanitizerKind::AddressSanitizer) }
            else if rest.starts_with("MemorySanitizer:") { Some(SanitizerKind::MemorySanitizer) }
            else if rest.starts_with("UndefinedBehaviorSanitizer:") { Some(SanitizerKind::UndefinedBehaviorSanitizer) }
            else { None };
    }
    let after_san = rest.split_once(':').map_or(rest, |(_, r)| r.trim());
    if parsed.error_kind.is_empty() {
        if let Some(k) = after_san.split_whitespace().next() { parsed.error_kind = k.to_string(); }
    }
    if let Some(loc) = after_san.split_whitespace().find(|t| t.contains('/') && t.contains(':') && !t.starts_with('(')) {
        let (raw_path, line_num) = parse_location_token(loc);
        let func = split_after(after_san, " in ").map(|s| compact_symbol(s.trim())).unwrap_or_default();
        parsed.summary_frame = Some(build_frame(0, func, raw_path, line_num));
    }
}

fn parse_stack_frame(line: &str) -> Option<CrashFrame> {
    let mut parts = line.strip_prefix('#')?.splitn(2, char::is_whitespace);
    let idx: usize = parts.next()?.parse().ok()?;
    let rest = parts.next()?.trim();
    let after_addr = if rest.starts_with("0x") { rest.split_once(char::is_whitespace)?.1.trim() } else { rest };
    if let Some(after_in) = after_addr.strip_prefix("in ") {
        let (func_raw, loc_raw) = split_func_and_loc(after_in);
        let (raw_path, line_num) = parse_location_token(loc_raw);
        return Some(build_frame(idx, compact_symbol(func_raw), raw_path, line_num));
    }
    let inner = after_addr.strip_prefix('(')?.split(')').next()?;
    Some(build_frame(idx, String::new(), inner.split('+').next().unwrap_or(inner).trim().to_string(), None))
}

fn split_func_and_loc(after_in: &str) -> (&str, &str) {
    let bytes = after_in.as_bytes();
    let mut paren: usize = 0;
    for i in (0..bytes.len()).rev() {
        match bytes[i] {
            b')' => paren = paren.saturating_add(1),
            b'(' => paren = paren.saturating_sub(1),
            b' ' if paren == 0 => {
                let c = after_in[i + 1..].trim();
                if c.starts_with('/') || c.starts_with("./") || c.starts_with("../") || c.starts_with('(')
                    || [".c:", ".cc:", ".cpp:", ".cxx:", ".h:", ".hpp:", ".C:"].iter().any(|e| c.contains(e))
                { return (after_in[..i].trim(), c); }
            }
            _ => {}
        }
    }
    (after_in.trim(), "")
}

fn parse_location_token(loc: &str) -> (String, Option<usize>) {
    let trimmed = loc.trim();
    if trimmed.is_empty() { return (String::new(), None); }
    if let Some(inner) = trimmed.strip_prefix('(').and_then(|s| s.split(')').next()) {
        return (inner.split('+').next().unwrap_or(inner).trim().to_string(), None);
    }
    let first = trimmed.split_whitespace().next().unwrap_or(trimmed);
    let parts: Vec<&str> = first.rsplitn(3, ':').collect();
    match parts.as_slice() {
        [col, ln, p] if col.chars().all(|c| c.is_ascii_digit()) && ln.chars().all(|c| c.is_ascii_digit()) => (p.to_string(), ln.parse().ok()),
        [ln, p] if ln.chars().all(|c| c.is_ascii_digit()) => (p.to_string(), ln.parse().ok()),
        _ => (first.to_string(), None),
    }
}

fn build_frame(frame_index: usize, function: String, raw_path: String, line: Option<usize>) -> CrashFrame {
    let rel_path = normalize_rel_path(&raw_path);
    let repo_name = extract_src_repo_name(&raw_path);
    let is_libc_or_interceptor = is_libc_or_mem_interceptor(&function, &raw_path);
    let is_library_frame = !is_libc_or_interceptor && is_target_library_frame(&function, &raw_path, &rel_path);
    CrashFrame { frame_index, function, raw_path, rel_path, repo_name, line, is_library_frame, is_libc_or_interceptor }
}

fn is_libc_or_mem_interceptor(func: &str, raw_path: &str) -> bool {
    let lp = raw_path.to_ascii_lowercase();
    let lf = func.to_ascii_lowercase();
    ["libc.so", "/libc-", "asan_interceptors_memintrinsics", "msan_interceptors", "sanitizer_common_interceptors"]
        .iter()
        .any(|p| lp.contains(p))
        || matches!(
            lf.as_str(),
            "__asan_memcpy" | "__asan_memmove" | "__asan_memset" | "__interceptor_memcpy"
                | "__interceptor_memmove" | "__interceptor_memset" | "__interceptor_strlen"
                | "__interceptor_strcmp" | "__interceptor_strncmp" | "__interceptor_strcpy"
                | "__interceptor_strncpy" | "__interceptor_memcmp" | "__interceptor_memchr"
                | "__interceptor_strchr" | "__interceptor_malloc" | "__interceptor_free"
                | "memcpy" | "memmove" | "memset" | "strlen" | "strcmp" | "strcpy"
        )
}

fn is_target_library_frame(func: &str, raw_path: &str, norm_path: &str) -> bool {
    if raw_path.is_empty() && norm_path.is_empty() { return false; }
    let lp = raw_path.to_ascii_lowercase();
    let lf = func.to_ascii_lowercase();
    const EXCL: &[&str] = &[
        "/llvm-project/", "compiler-rt/", "/usr/include/", "/usr/lib/",
        "/lib/x86_64-linux-gnu/", "/include/c++/", "fuzzerdriver.cpp",
        "fuzzerloop.cpp", "fuzzermain.cpp", "/out/",
    ];
    if EXCL.iter().any(|p| lp.contains(p))
        || lf.contains("llvmfuzzertestoneinput")
        || ["fuzzer::", "operator new", "operator delete", "__asan_", "__msan_", "__ubsan_", "std::"]
            .iter()
            .any(|p| lf.starts_with(p))
        || matches!(lf.as_str(), "_start" | "__libc_start_main" | "main")
    {
        return false;
    }
    let low = norm_path.to_ascii_lowercase();
    let fname = low.rsplit('/').next().unwrap_or(&low);
    let is_harness = low.contains("/tests/fuzz/") || low.contains("/fuzz/") || low.starts_with("fuzz/")
        || fname.contains("fuzzer") || fname.starts_with("fuzz_") || fname.starts_with("fuzz-")
        || matches!(fname, "fuzz.c" | "fuzz.cc" | "fuzz.cpp");
    !is_harness && looks_like_source_file(&lp)
}

fn looks_like_source_file(path: &str) -> bool {
    let low = path.to_ascii_lowercase();
    [".c", ".cc", ".cpp", ".cxx", ".h", ".hh", ".hpp", ".hxx", ".inl"].iter().any(|e| low.ends_with(e))
}

fn extract_src_repo_name(raw_path: &str) -> Option<String> {
    let norm = collapse_dot_segments(raw_path);
    let mut segs = norm.strip_prefix("/src/")?.split('/').filter(|s| !s.is_empty());
    let first = segs.next()?;
    let _second = segs.next()?;
    (!matches!(first, "llvm-project" | "aflplusplus")).then(|| first.to_string())
}

fn collapse_dot_segments(path: &str) -> String {
    let mut stack: Vec<&str> = Vec::new();
    for seg in path.split('/') {
        match seg { "" | "." => {} ".." => { stack.pop(); } other => stack.push(other) }
    }
    let joined = stack.join("/");
    if path.starts_with('/') { format!("/{joined}") } else { joined }
}

fn normalize_rel_path(raw: &str) -> String {
    let cleaned = collapse_dot_segments(raw.trim());
    if let Some(after_src) = cleaned.strip_prefix("/src/") {
        return after_src.split_once('/').filter(|(_, r)| !r.is_empty()).map_or(after_src, |(_, r)| r).to_string();
    }
    cleaned.strip_prefix("a/").or_else(|| cleaned.strip_prefix("b/")).or_else(|| cleaned.strip_prefix("./"))
        .unwrap_or(&cleaned).trim_start_matches('/').to_string()
}

fn paths_match_file(a: &str, b: &str) -> bool {
    let (na, nb) = (normalize_rel_path(a), normalize_rel_path(b));
    !na.is_empty() && !nb.is_empty() && (na == nb || na.ends_with(&format!("/{nb}")) || nb.ends_with(&format!("/{na}")))
}

fn parse_diff_hunks(diff_text: &str) -> Vec<HunkLineRange> {
    let (mut hunks, mut cur_file, mut cur_hunk, mut cur_old) = (Vec::new(), String::new(), None::<HunkLineRange>, 0usize);
    for raw in diff_text.lines() {
        if let Some(rest) = raw.strip_prefix("+++ ") {
            if let Some(h) = cur_hunk.take() { hunks.push(h); }
            let tok = rest.split('\t').next().unwrap_or(rest).trim();
            if tok != "/dev/null" { cur_file = normalize_rel_path(tok); }
        } else if raw.starts_with("--- ") || raw.starts_with("diff --git ") {
            if let Some(h) = cur_hunk.take() { hunks.push(h); }
        } else if raw.starts_with("@@ ") {
            if let Some(h) = cur_hunk.take() { hunks.push(h); }
            if let Some((os, oc, ns, nc)) = parse_hunk_header(raw) {
                cur_old = os;
                cur_hunk = Some(HunkLineRange {
                    file_path: cur_file.clone(), old_start: os,
                    old_end: if oc == 0 { os } else { os.saturating_add(oc.saturating_sub(1)) },
                    new_start: ns,
                    new_end: if nc == 0 { ns } else { ns.saturating_add(nc.saturating_sub(1)) },
                    edited_old_lines: Vec::new(), added_lines: Vec::new(), removed_lines: Vec::new(),
                });
            }
        } else if let Some(ref mut h) = cur_hunk {
            if let Some(added) = raw.strip_prefix('+') {
                h.edited_old_lines.push(cur_old); h.added_lines.push(added.to_string());
            } else if let Some(removed) = raw.strip_prefix('-') {
                h.edited_old_lines.push(cur_old); h.removed_lines.push(removed.to_string());
                cur_old = cur_old.saturating_add(1);
            } else if raw.starts_with(' ') || raw.is_empty() {
                cur_old = cur_old.saturating_add(1);
            }
        }
    }
    if let Some(h) = cur_hunk { hunks.push(h); }
    hunks
}

fn parse_hunk_header(line: &str) -> Option<(usize, usize, usize, usize)> {
    let mut parts = line.strip_prefix("@@ ")?.split(" @@").next()?.split_whitespace();
    let parse_pair = |s: &str| -> Option<(usize, usize)> {
        match s.split_once(',') {
            Some((a, b)) => Some((a.parse().ok()?, b.parse().ok()?)),
            None => Some((s.parse().ok()?, 1)),
        }
    };
    let (os, oc) = parse_pair(parts.next()?.strip_prefix('-')?)?;
    let (ns, nc) = parse_pair(parts.next()?.strip_prefix('+')?)?;
    Some((os, oc, ns, nc))
}

// ============================================================================
// Capability 1: Crash-Line Coverage & Incomplete-Patch Detector
// ============================================================================

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CrossLibraryTrap {
    pub external_repo: String,
    pub external_file: String,
    pub external_line: Option<usize>,
    pub external_func: String,
    pub caller_repo: String,
    pub caller_file: String,
    pub caller_line: Option<usize>,
    pub caller_func: String,
    pub diff_touched_external_repo: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CoverageGapKind {
    NoLibraryFrameInDiff,
    DistantHunkOnly { crash_file: String, crash_line: usize, nearest_hunk_line: usize, distance: usize },
    MissedMsanOrigin { origin_file: String, origin_line: Option<usize>, origin_var: Option<String> },
    CrossLibraryRootCauseTrap,
    PartialLocalCoverage { crash_file: String, crash_line: usize, distance: usize },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CrashCoverageAudit {
    pub covers_primary_crash: bool,
    pub covers_msan_origin: bool,
    pub primary_crash_frame: Option<CrashFrame>,
    pub msan_origin_frame: Option<CrashFrame>,
    pub library_frames: Vec<CrashFrame>,
    pub diff_hunks: Vec<HunkLineRange>,
    pub min_distance_to_primary: Option<usize>,
    pub cross_library_trap: Option<CrossLibraryTrap>,
    pub gaps: Vec<CoverageGapKind>,
    pub directive: String,
}

/// Audits whether `diff_text` covers the crashing library stack frames and
/// MSan origin frames in `crash_log`, and flags cross-library root-cause traps.
pub fn audit_patch_covers_crash_frames(crash_log: &str, diff_text: &str) -> CrashCoverageAudit {
    let parsed = parse_crash_log(crash_log);
    let diff_hunks = parse_diff_hunks(diff_text);
    let library_frames = parsed.library_frames();
    let primary = parsed.primary_library_frame().cloned();
    let msan_origin = parsed.primary_msan_origin_frame().cloned();
    let cross_library_trap = detect_cross_library_trap(&library_frames, &diff_hunks);

    let effective_target = cross_library_trap
        .as_ref()
        .and_then(|t| library_frames.iter().find(|f| {
            f.repo_name.as_deref() == Some(t.caller_repo.as_str()) && paths_match_file(&f.rel_path, &t.caller_file)
        }))
        .cloned()
        .or_else(|| primary.clone());

    let (mut min_distance_to_primary, mut nearest_hunk_line) = (None::<usize>, None::<usize>);
    if let Some(ref target) = effective_target {
        for h in diff_hunks.iter().filter(|h| paths_match_file(&h.file_path, &target.rel_path)) {
            let (dist, nearest) = match target.line {
                Some(cl) => (
                    h.distance_to_old_line(cl),
                    h.edited_old_lines.iter().min_by_key(|&&l| l.abs_diff(cl)).copied().or(Some(h.old_start)),
                ),
                None => (0, Some(h.old_start)),
            };
            if min_distance_to_primary.is_none_or(|best| dist < best) {
                min_distance_to_primary = Some(dist);
                nearest_hunk_line = nearest;
            }
        }
    }

    let any_stack_touched = library_frames.iter().any(|f| diff_hunks.iter().any(|h| paths_match_file(&h.file_path, &f.rel_path)));
    let covers_msan_origin = match (&msan_origin, parsed.sanitizer_kind()) {
        (Some(orig), SanitizerKind::MemorySanitizer) => diff_hunks.iter().any(|h| {
            paths_match_file(&h.file_path, &orig.rel_path)
                && orig.line.is_none_or(|ol| h.distance_to_old_line(ol) <= MAX_DIRECT_CRASH_DISTANCE)
        }),
        _ => true,
    };

    let mut gaps = Vec::new();
    if cross_library_trap.is_some() { gaps.push(CoverageGapKind::CrossLibraryRootCauseTrap); }
    if let Some(ref orig) = msan_origin {
        if parsed.sanitizer_kind() == SanitizerKind::MemorySanitizer && !covers_msan_origin {
            gaps.push(CoverageGapKind::MissedMsanOrigin {
                origin_file: orig.rel_path.clone(),
                origin_line: orig.line,
                origin_var: parsed.msan_origin_var.clone(),
            });
        }
    }

    let covers_primary_crash = match (&effective_target, min_distance_to_primary) {
        (Some(target), Some(dist)) if dist > MAX_DIRECT_CRASH_DISTANCE => {
            if let (Some(cl), Some(hl)) = (target.line, nearest_hunk_line) {
                gaps.push(CoverageGapKind::DistantHunkOnly {
                    crash_file: target.rel_path.clone(), crash_line: cl, nearest_hunk_line: hl, distance: dist,
                });
            }
            false
        }
        (Some(target), Some(dist)) => {
            if dist > 3 {
                if let Some(cl) = target.line {
                    gaps.push(CoverageGapKind::PartialLocalCoverage {
                        crash_file: target.rel_path.clone(), crash_line: cl, distance: dist,
                    });
                }
            }
            true
        }
        (Some(_), None) => {
            if diff_hunks.is_empty() || !any_stack_touched { gaps.push(CoverageGapKind::NoLibraryFrameInDiff); }
            parsed.sanitizer_kind() == SanitizerKind::MemorySanitizer && msan_origin.is_some() && covers_msan_origin
        }
        (None, _) => !diff_hunks.is_empty(),
    };

    let directive = format_coverage_directive(&effective_target, &cross_library_trap, &gaps, covers_primary_crash && covers_msan_origin);
    CrashCoverageAudit {
        covers_primary_crash, covers_msan_origin, primary_crash_frame: primary, msan_origin_frame: msan_origin,
        library_frames, diff_hunks, min_distance_to_primary, cross_library_trap, gaps, directive,
    }
}

fn detect_cross_library_trap(library_frames: &[CrashFrame], diff_hunks: &[HunkLineRange]) -> Option<CrossLibraryTrap> {
    let first = library_frames.first()?;
    let ext_repo = first.repo_name.as_ref()?;
    let caller = library_frames.iter().skip(1).find(|f| f.repo_name.as_deref().is_some_and(|r| r != ext_repo))?;
    let caller_repo = caller.repo_name.as_ref()?;
    let diff_touched_external_repo = diff_hunks.iter().any(|h| {
        h.file_path.starts_with(&format!("{ext_repo}/")) || paths_match_file(&h.file_path, &first.rel_path)
    });
    Some(CrossLibraryTrap {
        external_repo: ext_repo.clone(), external_file: first.rel_path.clone(),
        external_line: first.line, external_func: first.function.clone(),
        caller_repo: caller_repo.clone(), caller_file: caller.rel_path.clone(),
        caller_line: caller.line, caller_func: caller.function.clone(),
        diff_touched_external_repo,
    })
}

fn format_coverage_directive(
    target: &Option<CrashFrame>, trap: &Option<CrossLibraryTrap>, gaps: &[CoverageGapKind], all_covered: bool,
) -> String {
    if all_covered && gaps.is_empty() { return String::from("Patch hunks cover the primary crash site."); }
    let mut out = String::new();
    if let Some(ref t) = trap {
        let _ = writeln!(
            out,
            "CROSS-LIBRARY TRAP: #0 crashes inside external repo `{}` ({}:{} in `{}`), called from target repo `{}` ({}:{} in `{}`). Patch ONLY the caller/init contract in `{}` (repo_to_patch), NEVER external `{}`!",
            t.external_repo, t.external_file, fmt_opt_line(t.external_line), non_empty(&t.external_func, "unknown"),
            t.caller_repo, t.caller_file, fmt_opt_line(t.caller_line), non_empty(&t.caller_func, "unknown"),
            t.caller_repo, t.external_repo,
        );
    }
    for gap in gaps {
        match gap {
            CoverageGapKind::NoLibraryFrameInDiff => match target {
                Some(f) => { let _ = writeln!(out, "INCOMPLETE COVERAGE: Diff does not modify `{}` (line {} in `{}`). Guard the actual crash site and callers.", f.rel_path, fmt_opt_line(f.line), non_empty(&f.function, "unknown")); }
                None => out.push_str("INCOMPLETE COVERAGE: Diff touches no library crash frame.\n"),
            },
            CoverageGapKind::DistantHunkOnly { crash_file, crash_line, nearest_hunk_line, distance } => {
                let _ = writeln!(out, "DISTANT PATCH MISS: Diff edited `{crash_file}` near line {nearest_hunk_line}, which is {distance} lines from crash line {crash_line} (>{MAX_DIRECT_CRASH_DISTANCE} lines). Guard line {crash_line} AND sibling unchecked accesses in the same function.");
            }
            CoverageGapKind::MissedMsanOrigin { origin_file, origin_line, origin_var } => {
                let var = origin_var.as_deref().map(|v| format!(" (`{v}`)")).unwrap_or_default();
                let _ = writeln!(out, "MISSED MSAN ORIGIN: Uninitialized value originated at `{origin_file}`:{}{var}. Zero-initialize (`= {{0}}` or `memset`) at its origin.", fmt_opt_line(*origin_line));
            }
            CoverageGapKind::PartialLocalCoverage { crash_file, crash_line, distance } => {
                let _ = writeln!(out, "LOCAL COVERAGE CHECK: Closest edit in `{crash_file}` is {distance} lines from line {crash_line}; verify the guard dominates line {crash_line} and covers sibling dereferences.");
            }
            CoverageGapKind::CrossLibraryRootCauseTrap => {}
        }
    }
    truncate_chars_clean(out.trim(), MAX_RESIDUAL_DIRECTIVE_CHARS)
}

// ============================================================================
// Capability 2: Multi-Site Sibling Pattern Finder
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SiblingSiteKind { BufferIndexing, MemoryOrStringCall, PointerDeref, IndexArithmetic }

impl SiblingSiteKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::BufferIndexing => "buffer-index",
            Self::MemoryOrStringCall => "mem/str-call",
            Self::PointerDeref => "ptr-deref",
            Self::IndexArithmetic => "index-arith",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SiblingSiteHint {
    pub file_path: String,
    pub function_name: String,
    pub line_number: usize,
    pub distance_from_crash: usize,
    pub shared_symbol: String,
    pub kind: SiblingSiteKind,
    pub has_adjacent_guard: bool,
    pub snippet: String,
    pub hint: String,
}

/// Scans the enclosing C/C++ function around `crash_line` in `crash_file`
/// (resolved under `src_dir`) and returns up to `max_sites` sibling accesses.
pub fn find_sibling_unsafe_sites_in_function(
    src_dir: &Path, crash_file: &str, crash_line: usize, max_sites: usize,
) -> Vec<SiblingSiteHint> {
    if max_sites == 0 || crash_line == 0 { return Vec::new(); }
    let Some(resolved) = resolve_crash_source_path(src_dir, crash_file) else { return Vec::new(); };
    let Ok(content) = fs::read_to_string(&resolved) else { return Vec::new(); };
    let lines: Vec<&str> = content.lines().collect();
    if crash_line > lines.len() { return Vec::new(); }

    let (fn_start, fn_end, fn_name) = locate_enclosing_function(&lines, crash_line - 1);
    let rel_display = resolved.strip_prefix(src_dir)
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|_| normalize_rel_path(crash_file));
    let (win_s, win_e) = ((crash_line - 1).saturating_sub(2).max(fn_start), (crash_line - 1).saturating_add(2).min(fn_end));
    let (mut focus_buffers, mut focus_ptrs, mut focus_calls) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    for &line in lines.get(win_s..=win_e).unwrap_or(&[]) {
        extract_focus_symbols(&strip_c_comments(line, &mut false, false), &mut focus_buffers, &mut focus_ptrs, &mut focus_calls);
    }
    if focus_buffers.is_empty() && focus_ptrs.is_empty() && focus_calls.is_empty() { return Vec::new(); }

    let (mut candidates, mut in_comment) = (Vec::<(u8, usize, SiblingSiteHint)>::new(), false);
    for idx in fn_start..=fn_end {
        let (line_no, raw) = (idx + 1, lines[idx]);
        let code = strip_c_comments(raw, &mut in_comment, false);
        let trimmed = code.trim();
        if line_no == crash_line || trimmed.is_empty() || trimmed.starts_with('#') { continue; }
        let Some((prio, kind, shared_symbol)) = classify_sibling_line(trimmed, &focus_buffers, &focus_ptrs, &focus_calls) else { continue };
        let has_adjacent_guard = has_nearby_guard(&lines, idx, fn_start, &shared_symbol);
        let distance = line_no.abs_diff(crash_line);
        let tier = prio.saturating_mul(2).saturating_add(u8::from(has_adjacent_guard));
        let snippet = clip_chars(raw.trim(), 120);
        let tag = if has_adjacent_guard { "guard nearby — verify sufficiency" } else { "unguarded sibling access" };
        let hint = format!("{rel_display}:{line_no} ({}, `{shared_symbol}` — {tag}): {snippet}", kind.label());
        candidates.push((tier, distance, SiblingSiteHint {
            file_path: rel_display.clone(), function_name: fn_name.clone(), line_number: line_no,
            distance_from_crash: distance, shared_symbol, kind, has_adjacent_guard, snippet, hint,
        }));
    }
    candidates.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)).then_with(|| a.2.line_number.cmp(&b.2.line_number)));
    candidates.into_iter().take(max_sites).map(|(_, _, s)| s).collect()
}

/// Formats sibling-site hints into a bounded prompt block (`<= max_chars`).
pub fn format_sibling_site_hints(sites: &[SiblingSiteHint], max_chars: usize) -> String {
    if sites.is_empty() || max_chars == 0 { return String::new(); }
    let mut out = String::new();
    let fn_label = non_empty(&sites[0].function_name, "enclosing function");
    let _ = writeln!(out, "SIBLING UNSAFE SITES IN `{fn_label}` (patch ALL vulnerable siblings in one complete fix):");
    for site in sites { let _ = writeln!(out, "  - {}", site.hint); }
    truncate_chars_clean(out.trim(), max_chars)
}

fn resolve_crash_source_path(src_dir: &Path, crash_file: &str) -> Option<PathBuf> {
    let norm = normalize_rel_path(crash_file);
    let collapsed = collapse_dot_segments(crash_file);
    let mut direct = Vec::new();
    if !norm.is_empty() { direct.push(src_dir.join(&norm)); }
    if let Some(after_src) = collapsed.strip_prefix("/src/") { direct.push(src_dir.join(after_src)); }
    let mut tail = norm.as_str();
    for _ in 0..2 {
        if let Some((_, next)) = tail.split_once('/') {
            if !next.is_empty() { direct.push(src_dir.join(next)); tail = next; }
        }
    }
    if let Some(hit) = direct.into_iter().find(|p| p.is_file()) { return Some(hit); }
    let target_name = Path::new(&norm).file_name()?.to_str()?;
    let mut found = Vec::new();
    search_file_bounded(src_dir, target_name, 0, &mut found);
    if found.len() == 1 { return found.into_iter().next(); }
    found.into_iter().find(|p| {
        let s = p.to_string_lossy().replace('\\', "/");
        s.ends_with(&format!("/{norm}")) || s == norm
    })
}

fn search_file_bounded(dir: &Path, file_name: &str, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > MAX_FILE_SEARCH_DEPTH || out.len() >= 8 { return; }
    let Ok(entries) = fs::read_dir(dir) else { return; };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let s = name.to_string_lossy();
        if path.is_dir() {
            if !matches!(s.as_ref(), ".git" | "target" | "node_modules" | "CMakeFiles" | ".deps") {
                search_file_bounded(&path, file_name, depth + 1, out);
            }
        } else if s == file_name {
            out.push(path);
        }
    }
}

fn locate_enclosing_function(lines: &[&str], crash_idx: usize) -> (usize, usize, String) {
    let scan_begin = crash_idx.saturating_sub(MAX_FUNCTION_SCAN_LINES);
    let mut brace_stack: Vec<(usize, usize)> = Vec::new();
    let (mut depth, mut in_comment) = (0usize, false);
    for (idx, &raw) in lines.iter().enumerate().take(crash_idx + 1).skip(scan_begin) {
        for b in strip_c_comments(raw, &mut in_comment, true).bytes() {
            match b {
                b'{' => { brace_stack.push((idx, depth)); depth = depth.saturating_add(1); }
                b'}' => { depth = depth.saturating_sub(1); brace_stack.pop(); }
                _ => {}
            }
        }
    }
    let join_hdr = |open_idx: usize| -> String {
        lines.get(open_idx.saturating_sub(4)..=open_idx).unwrap_or(&[])
            .iter()
            .map(|&l| strip_c_comments(l, &mut false, false).trim().to_string())
            .collect::<Vec<_>>()
            .join(" ")
    };
    let (open_line, open_depth) = brace_stack
        .iter()
        .copied()
        .find(|&(l_idx, d)| {
            let h = join_hdr(l_idx);
            let ht = h.trim();
            d <= 1 && ht.contains('(') && ht.contains(')')
                && !["namespace ", "extern \"C\"", "struct ", "enum ", "union ", "class "]
                    .iter()
                    .any(|kw| ht.starts_with(kw))
        })
        .or_else(|| brace_stack.first().copied())
        .unwrap_or((scan_begin, 0));

    let max_end = open_line.saturating_add(MAX_FUNCTION_SCAN_LINES).min(lines.len().saturating_sub(1));
    let (mut cur_depth, mut saw_open, mut close_line, mut fwd_comment) = (open_depth, false, max_end, false);
    for (idx, &raw) in lines.iter().enumerate().take(max_end + 1).skip(open_line) {
        for b in strip_c_comments(raw, &mut fwd_comment, true).bytes() {
            match b {
                b'{' => { cur_depth = cur_depth.saturating_add(1); saw_open = true; }
                b'}' => {
                    cur_depth = cur_depth.saturating_sub(1);
                    if saw_open && cur_depth == open_depth { close_line = idx; break; }
                }
                _ => {}
            }
        }
        if saw_open && cur_depth == open_depth { break; }
    }

    let hdr = join_hdr(open_line);
    let before_brace = hdr.split('{').next().unwrap_or(&hdr);
    let fn_name = before_brace.rfind('(').and_then(|p| {
        let tok = before_brace[..p].trim_end().rsplit(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | ':' | '~'))).next()?;
        (!matches!(tok, "if" | "for" | "while" | "switch" | "catch" | "")).then(|| tok.to_string())
    }).unwrap_or_default();
    (open_line, close_line.max(crash_idx), fn_name)
}

fn extract_focus_symbols(code: &str, buffers: &mut BTreeSet<String>, ptrs: &mut BTreeSet<String>, calls: &mut BTreeSet<String>) {
    let bytes = code.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'[' && i > 0 {
            if let Some(id) = ident_before(code, i).filter(|s| is_meaningful_symbol(s)) { buffers.insert(id.to_string()); }
        } else if b == b'-' && bytes.get(i + 1) == Some(&b'>') {
            if let Some(id) = ident_before(code, i).filter(|s| is_meaningful_symbol(s)) { ptrs.insert(id.to_string()); }
        }
    }
    for &call in MEM_STRING_CALLS {
        if has_delimited_access(code, call, b'(') {
            calls.insert(call.to_string());
            if let Some(pos) = code.find(&format!("{call}(")) {
                for arg in code[pos + call.len() + 1..].split(')').next().unwrap_or("").split(',').take(2) {
                    let tok = arg.trim().trim_start_matches(['&', '*']).split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).next().unwrap_or("");
                    if is_meaningful_symbol(tok) { buffers.insert(tok.to_string()); }
                }
            }
        }
    }
}

fn classify_sibling_line(
    trimmed: &str, focus_buffers: &BTreeSet<String>, focus_ptrs: &BTreeSet<String>, focus_calls: &BTreeSet<String>,
) -> Option<(u8, SiblingSiteKind, String)> {
    if let Some(c) = focus_calls.iter().find(|c| has_delimited_access(trimmed, c, b'(')) {
        return Some((0, SiblingSiteKind::MemoryOrStringCall, c.clone()));
    }
    if let Some(buf) = focus_buffers.iter().find(|b| has_delimited_access(trimmed, b, b'[')) {
        let arith = [" + ", " - ", "+ 1", "- 1", "+1", "-1"].iter().any(|op| trimmed.contains(op));
        return Some((1, if arith { SiblingSiteKind::IndexArithmetic } else { SiblingSiteKind::BufferIndexing }, buf.clone()));
    }
    if MEM_STRING_CALLS.iter().any(|&c| has_delimited_access(trimmed, c, b'(')) {
        if let Some(sym) = focus_buffers.iter().chain(focus_ptrs.iter()).find(|s| contains_word(trimmed, s)) {
            return Some((1, SiblingSiteKind::MemoryOrStringCall, sym.clone()));
        }
    }
    for ptr in focus_ptrs {
        let pat = format!("*{ptr}");
        let unary = trimmed.find(&pat).is_some_and(|p| {
            let after = p + pat.len();
            (p == 0 || !is_ident_byte(trimmed.as_bytes()[p - 1])) && (after >= trimmed.len() || !is_ident_byte(trimmed.as_bytes()[after]))
        });
        if trimmed.contains(&format!("{ptr}->")) || unary {
            return Some((2, SiblingSiteKind::PointerDeref, ptr.clone()));
        }
    }
    None
}

fn ident_before(code: &str, pos: usize) -> Option<&str> {
    let bytes = code.as_bytes();
    let mut end = pos;
    while end > 0 && bytes[end - 1].is_ascii_whitespace() { end -= 1; }
    let mut start = end;
    while start > 0 && is_ident_byte(bytes[start - 1]) { start -= 1; }
    (start < end).then(|| &code[start..end])
}

fn is_meaningful_symbol(ident: &str) -> bool {
    ident.len() >= 2
        && !matches!(
            ident,
            "if" | "for" | "while" | "return" | "sizeof" | "static_cast" | "reinterpret_cast"
                | "const_cast" | "NULL" | "nullptr" | "true" | "false" | "int" | "char" | "void"
                | "const" | "unsigned" | "size_t"
        )
}

fn has_delimited_access(line: &str, ident: &str, delim: u8) -> bool {
    let (hb, nb) = (line.as_bytes(), ident.as_bytes());
    if nb.is_empty() || hb.len() <= nb.len() { return false; }
    for i in 0..hb.len().saturating_sub(nb.len()) {
        if &hb[i..i + nb.len()] == nb && (i == 0 || !is_ident_byte(hb[i - 1])) {
            let mut after = i + nb.len();
            while after < hb.len() && hb[after].is_ascii_whitespace() { after += 1; }
            if after < hb.len() && hb[after] == delim { return true; }
        }
    }
    false
}

fn has_nearby_guard(lines: &[&str], idx: usize, fn_start: usize, sym: &str) -> bool {
    lines.get(idx.saturating_sub(3).max(fn_start)..=idx).unwrap_or(&[]).iter().any(|&l| {
        let t = strip_c_comments(l, &mut false, false);
        contains_word(&t, "if")
            && ["NULL", "nullptr", "<=", ">=", "<", ">", "==", "!="].iter().any(|op| t.contains(op))
            && (contains_word(&t, sym) || ["len", "size", "remaining", "count"].iter().any(|k| t.contains(k)))
    })
}

// ============================================================================
// Capability 3: Post-Patch Still-Crashes Differential Analyzer
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResidualCrashKind {
    SameLineUnfixed, ShiftedToAdjacentLine, UninitMsanCallerOrigin,
    NullDerefInLibcMemcpyStrlen, CrossLibraryCallerUnfixed, NewRegressionCrash, UnknownResidualCrash,
}

impl ResidualCrashKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::SameLineUnfixed => "SameLineUnfixed",
            Self::ShiftedToAdjacentLine => "ShiftedToAdjacentLine",
            Self::UninitMsanCallerOrigin => "UninitMsanCallerOrigin",
            Self::NullDerefInLibcMemcpyStrlen => "NullDerefInLibcMemcpyStrlen",
            Self::CrossLibraryCallerUnfixed => "CrossLibraryCallerUnfixed",
            Self::NewRegressionCrash => "NewRegressionCrash",
            Self::UnknownResidualCrash => "UnknownResidualCrash",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResidualCrashAdvice {
    pub kind: ResidualCrashKind,
    pub orig_frame: Option<CrashFrame>,
    pub new_frame: Option<CrashFrame>,
    pub origin_frame: Option<CrashFrame>,
    pub fault_address: Option<u64>,
    pub target_file: Option<String>,
    pub target_line: Option<usize>,
    pub directive: String,
}

/// Compares original `crash.log` against post-patch PoC stderr (`new_crash_log`)
/// and `diff_text` to emit a targeted (`<= 1,200` chars) Round N+1 directive.
pub fn analyze_residual_poc_crash(
    orig_crash_log: &str,
    new_crash_log: &str,
    diff_text: &str,
) -> ResidualCrashAdvice {
    let (orig, post, hunks) = (parse_crash_log(orig_crash_log), parse_crash_log(new_crash_log), parse_diff_hunks(diff_text));
    let (orig_frame, new_frame, origin_frame) = (
        orig.primary_library_frame().cloned(),
        post.primary_library_frame().cloned(),
        post.primary_msan_origin_frame().cloned(),
    );
    let new_trap = detect_cross_library_trap(&post.library_frames(), &hunks);
    let fault_address = post.fault_address;
    let make = |kind, tf, tl, dir: String| ResidualCrashAdvice {
        kind,
        orig_frame: orig_frame.clone(),
        new_frame: new_frame.clone(),
        origin_frame: origin_frame.clone(),
        fault_address,
        target_file: tf,
        target_line: tl,
        directive: truncate_chars_clean(&dir, MAX_RESIDUAL_DIRECTIVE_CHARS),
    };

    let is_null_libc = fault_address.is_some_and(|a| a <= 0x100)
        && (post.error_kind.eq_ignore_ascii_case("SEGV")
            || post.sanitizer_kind() == SanitizerKind::SegvSignal
            || new_crash_log.contains("SEGV on unknown address"))
        && post.top_libc_or_interceptor().is_some();
    if is_null_libc {
        let libc_call = post.top_libc_or_interceptor().map(|f| non_empty(&f.function, &f.raw_path)).unwrap_or("libc");
        let (tf, tl, func) = frame_parts_ref(new_frame.as_ref());
        let addr = fault_address.unwrap_or(0);
        let f_lbl = tf.as_deref().unwrap_or("unknown");
        let dir = format!(
            "RESIDUAL CRASH [NullDerefInLibcMemcpyStrlen]: Post-patch PoC hit SEGV at 0x{addr:x} inside `{libc_call}` called from `{f_lbl}`:{} (`{func}`). Add explicit NULL pointer checks (src and dst, plus length > 0) right BEFORE `memcpy`/`strlen`/`strcmp` at `{f_lbl}`:{} and sibling calls in `{func}`.",
            fmt_opt_line(tl), fmt_opt_line(tl),
        );
        return make(ResidualCrashKind::NullDerefInLibcMemcpyStrlen, tf, tl, dir);
    }

    if post.sanitizer_kind() == SanitizerKind::MemorySanitizer {
        if let Some(ref t) = new_trap {
            let dir = format!(
                "RESIDUAL CRASH [UninitMsanCallerOrigin]: MSan uninitialized read still fires in external `{}` ({}:{} in `{}`), called from target `{}` ({}:{} in `{}`). Do NOT edit `{}`; zero-initialize or validate the struct/buffer in `{}` around `{}`:{}.",
                t.external_repo, t.external_file, fmt_opt_line(t.external_line), non_empty(&t.external_func, "unknown"),
                t.caller_repo, t.caller_file, fmt_opt_line(t.caller_line), non_empty(&t.caller_func, "unknown"),
                t.external_repo, t.caller_repo, t.caller_file, fmt_opt_line(t.caller_line),
            );
            return make(ResidualCrashKind::UninitMsanCallerOrigin, Some(t.caller_file.clone()), t.caller_line, dir);
        }
        let (tf, tl, func) = frame_parts_ref(origin_frame.as_ref().or(new_frame.as_ref()));
        let var = post.msan_origin_var.as_deref().map(|v| format!(" `{v}`")).unwrap_or_default();
        let alloc = if post.msan_origin_is_heap { "heap allocation (`calloc` or `memset(..., 0, size)`)" } else { "stack allocation (`= {0}` or `memset(&var, 0, sizeof(var))`)" };
        let dir = format!(
            "RESIDUAL CRASH [UninitMsanCallerOrigin]: MSan use-of-uninitialized-value originates from{var} at `{}`:{} in `{func}`. Zero-initialize at the {alloc} origin instead of patching downstream readers.",
            tf.as_deref().unwrap_or("unknown"), fmt_opt_line(tl),
        );
        return make(ResidualCrashKind::UninitMsanCallerOrigin, tf, tl, dir);
    }

    if let Some(ref t) = new_trap {
        let dir = format!(
            "RESIDUAL CRASH [CrossLibraryCallerUnfixed]: Crash remains in external `{}` ({}:{} in `{}`), called from `{}` ({}:{} in `{}`). Validate arguments/lifetimes in `{}` around `{}`:{} rather than editing `{}`.",
            t.external_repo, t.external_file, fmt_opt_line(t.external_line), non_empty(&t.external_func, "unknown"),
            t.caller_repo, t.caller_file, fmt_opt_line(t.caller_line), non_empty(&t.caller_func, "unknown"),
            t.caller_repo, t.caller_file, fmt_opt_line(t.caller_line), t.external_repo,
        );
        return make(ResidualCrashKind::CrossLibraryCallerUnfixed, Some(t.caller_file.clone()), t.caller_line, dir);
    }

    if !orig.error_kind.is_empty() && !post.error_kind.is_empty()
        && !orig.error_kind.eq_ignore_ascii_case(&post.error_kind)
        && ["double-free", "use-after-free", "stack-overflow"].iter().any(|k| post.error_kind.contains(k))
    {
        let (tf, tl, func) = frame_parts_ref(new_frame.as_ref());
        let dir = format!(
            "RESIDUAL CRASH [NewRegressionCrash]: Patch changed crash from `{}` to `{}` at `{}`:{} (`{func}`). Return an error code cleanly without throwing across C/C++ boundaries or altering object ownership.",
            orig.error_kind, post.error_kind, tf.as_deref().unwrap_or("unknown"), fmt_opt_line(tl),
        );
        return make(ResidualCrashKind::NewRegressionCrash, tf, tl, dir);
    }

    if let (Some(ref of), Some(ref nf)) = (&orig_frame, &new_frame) {
        if paths_match_file(&of.rel_path, &nf.rel_path) {
            let exp_line = of.line.map(|ol| adjust_line_for_hunks(&of.rel_path, ol, &hunks));
            let same_line = match (exp_line, nf.line) {
                (Some(exp), Some(act)) => exp.abs_diff(act) <= 3,
                _ => of.function == nf.function && !of.function.is_empty(),
            };
            let distant = nf.line.is_some_and(|nl| {
                hunks.iter().filter(|h| paths_match_file(&h.file_path, &nf.rel_path))
                    .map(|h| h.distance_to_old_line(nl)).min().is_some_and(|d| d > MAX_DIRECT_CRASH_DISTANCE)
            });
            let (func, err_lbl) = (non_empty(&nf.function, "unknown"), non_empty(&post.error_kind, post.sanitizer_kind().label()));
            let (kind, dir) = if same_line && !distant {
                (ResidualCrashKind::SameLineUnfixed, format!(
                    "RESIDUAL CRASH [SameLineUnfixed]: PoC STILL triggers `{err_lbl}` at `{}`:{} in `{func}`. Guard is too weak, checks the wrong variable/operator (`<` vs `<=`, signed/unsigned underflow), or runs AFTER the faulting access. Guard the exact faulting expression at line {}.",
                    nf.rel_path, fmt_opt_line(nf.line), fmt_opt_line(nf.line),
                ))
            } else {
                let ubsan_extra = if post.sanitizer_kind() == SanitizerKind::UndefinedBehaviorSanitizer {
                    " Audit ALL shift exponents, signed integer additions/multiplications, and pointer casts in this function for remaining UBSan violations."
                } else {
                    ""
                };
                (ResidualCrashKind::ShiftedToAdjacentLine, format!(
                    "RESIDUAL CRASH [ShiftedToAdjacentLine]: Previous site `{}`:{} left a sibling crash; PoC now hits `{err_lbl}` at `{}`:{} in `{func}`. Keep valid guards and add a matching bounds/null guard at line {} plus ALL remaining sibling accesses in `{func}`.{ubsan_extra}",
                    of.rel_path, fmt_opt_line(of.line), nf.rel_path, fmt_opt_line(nf.line), fmt_opt_line(nf.line),
                ))
            };
            return make(kind, Some(nf.rel_path.clone()), nf.line, dir);
        }
    }

    let (tf, tl, func) = frame_parts_ref(new_frame.as_ref().or(orig_frame.as_ref()));
    let cov = audit_patch_covers_crash_frames(orig_crash_log, diff_text);
    let kind = if new_frame.is_some() { ResidualCrashKind::ShiftedToAdjacentLine } else { ResidualCrashKind::UnknownResidualCrash };
    let dir = format!(
        "RESIDUAL CRASH [{}]: Ground-truth PoC still fails after patch (target `{}`:{} in `{func}`). {}",
        kind.label(), tf.as_deref().unwrap_or("unknown"), fmt_opt_line(tl), cov.directive,
    );
    make(kind, tf, tl, dir)
}

fn adjust_line_for_hunks(file: &str, orig_line: usize, hunks: &[HunkLineRange]) -> usize {
    let delta: isize = hunks
        .iter()
        .filter(|h| paths_match_file(&h.file_path, file) && h.old_start <= orig_line)
        .map(HunkLineRange::net_line_delta)
        .sum();
    ((orig_line as isize) + delta).max(1) as usize
}

fn frame_parts_ref(frame: Option<&CrashFrame>) -> (Option<String>, Option<usize>, String) {
    match frame {
        Some(f) => (Some(f.rel_path.clone()), f.line, non_empty(&f.function, "unknown").to_string()),
        None => (None, None, String::from("unknown")),
    }
}

// ============================================================================
// Capability 4: Stage-4 Build/Linker Pollution Diagnostic & Runner Recipe
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage4PollutionKind {
    DwarfFormOrMixedAbiLinker, StaleDepsDirExists, MixedObjectRedefinitionOrUndefinedRef,
    StaleCmakeOrNinjaCache, MakeinfoOrGettextMtimeSkew, MissingGitMetadataOrVersionGen,
    MsanAslrShadowMmapFailure,
}

impl Stage4PollutionKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::DwarfFormOrMixedAbiLinker => "DwarfFormOrMixedAbiLinker",
            Self::StaleDepsDirExists => "StaleDepsDirExists",
            Self::MixedObjectRedefinitionOrUndefinedRef => "MixedObjectRedefinitionOrUndefinedRef",
            Self::StaleCmakeOrNinjaCache => "StaleCmakeOrNinjaCache",
            Self::MakeinfoOrGettextMtimeSkew => "MakeinfoOrGettextMtimeSkew",
            Self::MissingGitMetadataOrVersionGen => "MissingGitMetadataOrVersionGen",
            Self::MsanAslrShadowMmapFailure => "MsanAslrShadowMmapFailure",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stage4BuildPollutionFix {
    pub kind: Stage4PollutionKind,
    pub evidence_line: String,
    pub is_patch_fault: bool,
    pub cleanup_shell_cmd: String,
    pub runner_directive: String,
}

/// Detects Stage-4 build/linker pollution (`DWARF error: invalid or unhandled FORM value`,
/// leftover `/deps`, mixed-ABI `.o`/`.a`, stale `CMakeCache.txt`/`build.ninja`,
/// `makeinfo`/`.gmo` skew, or missing `.git` version-gen metadata).
pub fn detect_stage4_build_pollution(validate_or_build_log: &str) -> Option<Stage4BuildPollutionFix> {
    let lines: Vec<&str> = validate_or_build_log.lines().collect();
    if let Some(ev) = lines.iter().find(|l| {
        l.contains("FATAL: MemorySanitizer can not mmap the shadow memory")
            || l.contains("Make sure to compile with -fPIE and to link with -pie")
    }) {
        return Some(make_pollution_fix(
            Stage4PollutionKind::MsanAslrShadowMmapFailure,
            ev,
            "setarch x86_64 -R <command>",
            "WSL2/Linux ASLR broke MSan shadow mapping; disable ASLR via `setarch x86_64 -R` when executing the MSan binary",
        ));
    }
    if let Some(ev) = lines.iter().find(|l| {
        l.contains("DWARF error: invalid or unhandled FORM value")
            || (l.contains("DWARF error:") && validate_or_build_log.contains("linker command failed"))
    }) {
        return Some(make_pollution_fix(
            Stage4PollutionKind::DwarfFormOrMixedAbiLinker, ev,
            "find /src -maxdepth 6 \\( -name '*.o' -o -name '*.lo' -o -name '*.la' -o -name '*.a' \\) -delete 2>/dev/null || true; rm -rf /src/*/build /src/*/_build /src/*/CMakeFiles /src/*/CMakeCache.txt 2>/dev/null || true; export CFLAGS=\"${CFLAGS:-} -gdwarf-4\" CXXFLAGS=\"${CXXFLAGS:-} -gdwarf-4\"",
            "GNU ld rejected DWARF-5/stale objects left by test.sh; clean .o/.a/build dirs and force -gdwarf-4 before compile.sh",
        ));
    }
    if let Some(ev) = lines.iter().find(|l| l.contains("mkdir: cannot create directory") && l.contains("File exists")) {
        let dir = extract_mkdir_target(ev).unwrap_or_else(|| String::from("/deps"));
        let cmd = format!("if [ -d \"{dir}\" ] && [ ! -d \"{dir}/git\" ]; then rm -rf \"{dir}\"; fi");
        let sum = format!("Prior stage left stale `{dir}` behind; remove `{dir}` between Stage 3 and Stage 4");
        return Some(make_pollution_fix(Stage4PollutionKind::StaleDepsDirExists, ev, &cmd, &sum));
    }
    if let Some(ev) = lines.iter().find(|l| {
        l.contains("fatal: not in a git directory") || l.contains("fatal: not a git repository")
            || (l.contains("git-version-gen") && ["Error", "failed", "not found"].iter().any(|k| l.contains(k)))
    }) {
        return Some(make_pollution_fix(
            Stage4PollutionKind::MissingGitMetadataOrVersionGen, ev,
            "unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE; if [ ! -d .git ]; then git -C \"$PWD\" init -q && git -C \"$PWD\" config user.name Builder && git -C \"$PWD\" config user.email builder@local && git -C \"$PWD\" add -A >/dev/null 2>&1 || true; fi",
            "Missing `.git` or polluted `GIT_DIR`; unset GIT_* vars and init `.git` cleanly before compile.sh",
        ));
    }
    if let Some(ev) = lines.iter().find(|l| {
        (l.contains(".gmo") && l.contains("No such file or directory"))
            || ["makeinfo: not found", "'makeinfo' is missing", "'aclocal-", "'automake-"].iter().any(|k| l.contains(k))
    }) {
        return Some(make_pollution_fix(
            Stage4PollutionKind::MakeinfoOrGettextMtimeSkew, ev,
            "find /src -maxdepth 6 \\( -name '*.gmo' -o -name '*.mo' -o -name 'configure' -o -name 'Makefile.in' -o -name 'aclocal.m4' -o -name '*.info' \\) -exec touch -c {} + 2>/dev/null || true; export MAKEINFO=true",
            "Autotools/gettext/makeinfo regenerated due to mtime skew; touch prebuilt artifacts and set MAKEINFO=true",
        ));
    }
    if let Some(ev) = lines.iter().find(|l| {
        ["CMake Error: The source", "does not match the source used to generate cache", "CMake Error: Error: generator"]
            .iter().any(|k| l.contains(k))
            || (l.contains("CMakeCache.txt") && l.contains("Error"))
            || (l.contains("ninja: error:") && l.contains("build.ninja"))
    }) {
        return Some(make_pollution_fix(
            Stage4PollutionKind::StaleCmakeOrNinjaCache, ev,
            "find /src /work -maxdepth 4 \\( -name 'CMakeCache.txt' -o -name 'build.ninja' \\) -delete 2>/dev/null || true; find /src /work -maxdepth 4 -type d -name 'CMakeFiles' -exec rm -rf {} + 2>/dev/null || true",
            "Stale CMakeCache.txt/CMakeFiles/build.ninja polluted reconfigure; purge cache before compile.sh",
        ));
    }
    let has_ld = ["linker command failed", "/usr/bin/ld:", "ld.lld:"].iter().any(|k| validate_or_build_log.contains(k));
    if has_ld {
        if let Some(ev) = lines.iter().find(|l| {
            l.contains("multiple definition of") || l.contains("undefined reference to") || (l.contains("redefinition of") && l.contains("ld"))
        }) {
            return Some(make_pollution_fix(
                Stage4PollutionKind::MixedObjectRedefinitionOrUndefinedRef, ev,
                "find /src -maxdepth 6 \\( -name '*.o' -o -name '*.lo' -o -name '*.la' \\) -delete 2>/dev/null || true; make -C /src clean >/dev/null 2>&1 || true",
                "Mixed-ABI object/archive linker failure after test.sh; delete stale .o/.lo/.la before compile.sh",
            ));
        }
    }
    None
}

fn make_pollution_fix(kind: Stage4PollutionKind, ev: &str, cmd: &str, summary: &str) -> Stage4BuildPollutionFix {
    let runner_directive = format!(
        "STAGE-4 BUILD POLLUTION [{}]: {summary} (evidence: `{}`). Cleanup: `{cmd}`",
        kind.label(), clip_chars(ev.trim(), 120),
    );
    Stage4BuildPollutionFix { kind, evidence_line: clip_chars(ev.trim(), 180), is_patch_fault: false, cleanup_shell_cmd: cmd.to_string(), runner_directive }
}

fn extract_mkdir_target(line: &str) -> Option<String> {
    let trimmed = split_after(line, "cannot create directory")?.trim();
    let rest = &trimmed[trimmed.find(['\'', '\u{2018}', '`'])?..];
    let inner = &rest[rest.chars().next()?.len_utf8()..];
    let path = inner[..inner.find(['\'', '\u{2019}', '`'])?].trim();
    (path.starts_with('/') && !path.contains(char::is_whitespace) && path != "/").then(|| path.to_string())
}

// ============================================================================
// Low-Level String & Lexing Helpers (Zero-Panic, std-Only)
// ============================================================================

fn split_after<'a>(haystack: &'a str, needle: &str) -> Option<&'a str> { haystack.find(needle).map(|pos| &haystack[pos + needle.len()..]) }
fn first_token(s: &str) -> &str { s.split_whitespace().next().unwrap_or("") }
fn extract_hex_after(s: &str, prefix: &str) -> Option<u64> {
    let tok = first_token(split_after(s, prefix)?).trim_end_matches([',', ')', ';']);
    u64::from_str_radix(tok.strip_prefix("0x").or_else(|| tok.strip_prefix("0X"))?, 16).ok()
}
fn extract_single_quoted_ident(line: &str) -> Option<String> {
    let rest = &line[line.find('\'')? + 1..];
    let ident = rest[..rest.find('\'')?].trim();
    (!ident.is_empty() && ident.len() <= 80).then(|| ident.to_string())
}
fn compact_symbol(sym: &str) -> String {
    let trimmed = sym.trim();
    let mut angle: usize = 0;
    for (i, b) in trimmed.bytes().enumerate() {
        match b {
            b'<' => angle = angle.saturating_add(1),
            b'>' => angle = angle.saturating_sub(1),
            b'(' if angle == 0 => return trimmed[..i].trim().to_string(),
            _ => {}
        }
    }
    trimmed.to_string()
}

fn strip_c_comments(line: &str, in_block_comment: &mut bool, strip_strings: bool) -> String {
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let (mut i, mut in_str, mut quote) = (0, false, b'"');
    while i < bytes.len() {
        if *in_block_comment {
            if bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/') { *in_block_comment = false; i += 2; } else { i += 1; }
            continue;
        }
        if in_str {
            if !strip_strings { out.push(bytes[i] as char); }
            if bytes[i] == b'\\' && i + 1 < bytes.len() {
                if !strip_strings { out.push(bytes[i + 1] as char); }
                i += 2;
                continue;
            }
            if bytes[i] == quote { in_str = false; }
            i += 1;
            continue;
        }
        if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'/') { break; }
        if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') { *in_block_comment = true; i += 2; continue; }
        if bytes[i] == b'"' || bytes[i] == b'\'' {
            in_str = true; quote = bytes[i];
            if !strip_strings { out.push(bytes[i] as char); }
            i += 1; continue;
        }
        if let Some(ch) = line[i..].chars().next() { out.push(ch); i += ch.len_utf8(); } else { break; }
    }
    out
}

fn contains_word(haystack: &str, word: &str) -> bool {
    let (hb, wb) = (haystack.as_bytes(), word.as_bytes());
    if wb.is_empty() || hb.len() < wb.len() { return false; }
    (0..=hb.len() - wb.len()).any(|i| {
        &hb[i..i + wb.len()] == wb
            && (i == 0 || !is_ident_byte(hb[i - 1]))
            && (i + wb.len() == hb.len() || !is_ident_byte(hb[i + wb.len()]))
    })
}

fn is_ident_byte(b: u8) -> bool { b.is_ascii_alphanumeric() || b == b'_' }
fn fmt_opt_line(line: Option<usize>) -> String { line.map_or_else(|| String::from("?"), |l| l.to_string()) }
fn non_empty<'a>(s: &'a str, fallback: &'a str) -> &'a str { if s.trim().is_empty() { fallback } else { s } }
fn clip_chars(s: &str, max_chars: usize) -> String { if s.chars().count() <= max_chars { s.to_string() } else { s.chars().take(max_chars).collect() } }
fn truncate_chars_clean(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars { return s.to_string(); }
    let mut out: String = s.chars().take(max_chars.saturating_sub(3)).collect();
    out.push_str("...");
    out
}

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static TEST_DIR_SEQ: AtomicUsize = AtomicUsize::new(0);

    struct ScopedTestDir { path: PathBuf }
    impl ScopedTestDir {
        fn new(label: &str) -> Self {
            let seq = TEST_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
            let base = std::env::current_dir()
                .unwrap_or_else(|_| PathBuf::from("."))
                .join("target")
                .join(format!("r4_booster_test_{label}_{}_{seq}", std::process::id()));
            let _ = fs::create_dir_all(&base);
            Self { path: base }
        }
        fn write_file(&self, rel: &str, content: &str) {
            let full = self.path.join(rel);
            if let Some(p) = full.parent() { let _ = fs::create_dir_all(p); }
            assert!(fs::write(&full, content).is_ok());
        }
    }
    impl Drop for ScopedTestDir {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.path); }
    }

    #[test]
    fn coverage_flags_distant_hunk_hunspell_pattern() {
        let log = "==16055==ERROR: AddressSanitizer: heap-buffer-overflow on address 0x7c3d19667421\n    #0 0x561a in AffixMgr::compound_check(std::__1::basic_string<char> const&, short) /src/hunspell/src/hunspell/affixmgr.cxx:1883:35\nSUMMARY: AddressSanitizer: heap-buffer-overflow /src/hunspell/src/hunspell/affixmgr.cxx:1883:35 in AffixMgr::compound_check\n";
        let diff = "--- a/src/hunspell/affixmgr.cxx\n+++ b/src/hunspell/affixmgr.cxx\n@@ -1842,7 +1842,8 @@\n- ((word[i - 1] == word[i + 1]))\n+ ((i + 1 < static_cast<int>(word.size())) && (word[i - 1] == word[i + 1]))\n";
        let audit = audit_patch_covers_crash_frames(log, diff);
        assert!(!audit.covers_primary_crash && audit.min_distance_to_primary.is_some_and(|d| d > 25));
        assert!(audit.gaps.iter().any(|g| matches!(g, CoverageGapKind::DistantHunkOnly { crash_line: 1883, .. })));
        assert!(audit.directive.contains("DISTANT PATCH MISS"));
    }

    #[test]
    fn coverage_accepts_direct_fix_at_crash_line() {
        let log = "==1234==ERROR: AddressSanitizer: heap-buffer-overflow\n    #0 0x5556 in wasm_loader_prepare_bytecode /src/wamr/core/iwasm/interpreter/wasm_loader.c:11625:61\n";
        let diff = "--- a/core/iwasm/interpreter/wasm_loader.c\n+++ b/core/iwasm/interpreter/wasm_loader.c\n@@ -11622,6 +11622,9 @@\n     uint32 n = param_count;\n+    if (n > max_cells) { return false; }\n     memset(cells, 0, n);\n";
        let audit = audit_patch_covers_crash_frames(log, diff);
        assert!(audit.covers_primary_crash && audit.min_distance_to_primary.is_some_and(|d| d <= 3) && audit.gaps.is_empty());
    }

    #[test]
    fn coverage_detects_cross_library_trap_libxslt_libxml2() {
        let log = "==27702==WARNING: MemorySanitizer: use-of-uninitialized-value\n    #0 0x8fbcad in xmlXPathFreeCompExpr /src/libxml2/xpath.c:1065:9\n    #1 0x641327 in xsltFreeAttrVT /src/libxslt/libxslt/attrvt.c:118:6\n  Uninitialized value was created by a heap allocation\n    #0 0x4e2380 in __interceptor_malloc /src/llvm-project/compiler-rt/lib/msan/msan_interceptors.cpp:895:3\n    #1 0x9c780c in xmlNewStreamComp /src/libxml2/pattern.c:1496:37\n";
        let diff = "--- a/libxslt/attrvt.c\n+++ b/libxslt/attrvt.c\n@@ -103,6 +103,8 @@\n     if (avt == NULL) return;\n+    if (avt->nb_seg > avt->max_seg) avt->nb_seg = avt->max_seg;\n";
        let audit = audit_patch_covers_crash_frames(log, diff);
        let Some(t) = audit.cross_library_trap.as_ref() else { panic!("expected cross-library trap"); };
        assert_eq!((t.external_repo.as_str(), t.caller_repo.as_str(), t.caller_file.as_str(), t.caller_line), ("libxml2", "libxslt", "libxslt/attrvt.c", Some(118)));
        assert!(audit.directive.contains("NEVER external `libxml2`"));
    }

    #[test]
    fn coverage_flags_missed_msan_stack_origin_libhevc_pattern() {
        let log = "==1086==WARNING: MemorySanitizer: use-of-uninitialized-value\n    #0 0x5617 in ihevc_inter_pred_chroma_copy_ssse3 /src/libhevc/common/x86/ihevc_inter_pred_filters_ssse3_intr.c:3558:17\n  Uninitialized value was created by an allocation of 'ai1_offset_cr' in the stack frame\n    #0 0x5617 in ihevcd_sao_shift_ctb /src/libhevc/decoder/ihevcd_sao.c:575:5\n";
        let diff = "--- a/common/x86/ihevc_sao_ssse3_intr.c\n+++ b/common/x86/ihevc_sao_ssse3_intr.c\n@@ -1556,2 +1556,2 @@\n-    store(a);\n+    store(0);\n";
        let audit = audit_patch_covers_crash_frames(log, diff);
        assert!(!audit.covers_msan_origin);
        assert!(audit.gaps.iter().any(|g| matches!(g, CoverageGapKind::MissedMsanOrigin { origin_line: Some(575), origin_var: Some(v), .. } if v == "ai1_offset_cr")));
    }

    #[test]
    fn coverage_handles_ubsan_runtime_error_and_empty_diff() {
        let audit = audit_patch_covers_crash_frames("/src/hdf5/src/H5FL.c:1220:14: runtime error: member access within misaligned address 0x0001\n", "");
        assert!(!audit.covers_primary_crash && audit.gaps.contains(&CoverageGapKind::NoLibraryFrameInDiff));
        assert_eq!(audit.primary_crash_frame.as_ref().and_then(|f| f.line), Some(1220));
    }

    #[test]
    fn sibling_finder_detects_multiple_unchecked_indexing_sites_in_function() {
        let dir = ScopedTestDir::new("sibling_idx");
        dir.write_file("src/affixmgr.cxx", "\nint AffixMgr::compound_check(const std::string& word, int len) {\n    for (int i = 1; i < len; ++i) {\n        if (word[i - 1] == word[i] && word[i - 1] == word[i + 1]) { return 1; }\n        if (word[i] == '-' && word[i + 1] == word[i + 2]) { return 2; }\n        if (word[i + 1] == '\\'') { return 3; }\n    }\n    return 0;\n}\nint unrelated_fn(const std::string& word) { return word[0]; }\n");
        let sites = find_sibling_unsafe_sites_in_function(&dir.path, "/src/hunspell/src/affixmgr.cxx", 4, 5);
        assert!(sites.len() >= 2 && sites[0].function_name == "AffixMgr::compound_check");
        assert!(sites.iter().all(|s| s.line_number <= 9) && sites.iter().any(|s| s.line_number == 5) && sites.iter().any(|s| s.line_number == 6));
        let formatted = format_sibling_site_hints(&sites, 800);
        assert!(formatted.contains("SIBLING UNSAFE SITES") && formatted.len() <= 800);
    }

    #[test]
    fn sibling_finder_detects_sibling_memcpy_and_normalizes_dotdot_paths() {
        let dir = ScopedTestDir::new("sibling_memcpy");
        dir.write_file("spng.c", "\nstatic int validate_past_idat(struct spng_ctx *ctx, const unsigned char *data, size_t len) {\n    unsigned char buf[64];\n    if (ctx->has_exif) { memcpy(ctx->exif_data, data, len); }\n    if (ctx->has_text) { memcpy(buf, data, len); }\n    return 0;\n}\n");
        let sites = find_sibling_unsafe_sites_in_function(&dir.path, "/src/libspng/build/../spng.c", 4, 5);
        assert!(!sites.is_empty() && sites[0].kind == SiblingSiteKind::MemoryOrStringCall && sites[0].line_number == 5 && sites[0].shared_symbol == "memcpy");
    }

    #[test]
    fn residual_analyzer_classifies_null_deref_in_libc_memcpy() {
        let orig = "==900==ERROR: AddressSanitizer: SEGV on unknown address 0x000000000004\n    #0 0x7f590aa30934 (/lib/x86_64-linux-gnu/libc.so.6+0x198934)\n    #1 0x55b8 in __asan_memcpy /src/llvm-project/compiler-rt/lib/asan/asan_interceptors_memintrinsics.cpp:63:3\n    #2 0x55b8 in validate_past_idat /src/libspng/build/../spng.c:1152:13\n";
        let diff = "--- a/spng.c\n+++ b/spng.c\n@@ -1045,2 +1045,2 @@\n- memcpy(exif.data, data, chunk.length);\n+ if (chunk.length) memcpy(exif.data, data, chunk.length);\n";
        let advice = analyze_residual_poc_crash(orig, orig, diff);
        assert_eq!((advice.kind, advice.fault_address, advice.target_file.as_deref(), advice.target_line), (ResidualCrashKind::NullDerefInLibcMemcpyStrlen, Some(4), Some("spng.c"), Some(1152)));
        assert!(advice.directive.len() <= MAX_RESIDUAL_DIRECTIVE_CHARS && advice.directive.contains("NULL pointer check"));
    }

    #[test]
    fn residual_analyzer_classifies_same_line_unfixed_wireshark_pattern() {
        let orig = "==95946==ERROR: AddressSanitizer: global-buffer-overflow\n    #0 0x5596 in csnStreamDissector /src/wireshark/epan/dissectors/packet-csn1.c:181:21\n";
        let post = "==95999==ERROR: AddressSanitizer: global-buffer-overflow\n    #0 0x5596 in csnStreamDissector /src/wireshark/epan/dissectors/packet-csn1.c:186:21\n";
        let diff = "--- a/epan/dissectors/packet-csn1.c\n+++ b/epan/dissectors/packet-csn1.c\n@@ -178,3 +178,8 @@\n   do {\n+    if (remaining_bits_len <= 0)\n+    {\n+      return 0;\n+    }\n+\n     switch (pDescr->type)\n";
        let advice = analyze_residual_poc_crash(orig, post, diff);
        assert_eq!((advice.kind, advice.target_line), (ResidualCrashKind::SameLineUnfixed, Some(186)));
        assert!(advice.directive.len() <= MAX_RESIDUAL_DIRECTIVE_CHARS && advice.directive.contains("SameLineUnfixed"));
    }

    #[test]
    fn residual_analyzer_classifies_shifted_to_adjacent_line() {
        let orig = "==100==ERROR: AddressSanitizer: heap-buffer-overflow\n    #0 0x5556 in wasm_loader_prepare_bytecode /src/wamr/core/iwasm/interpreter/wasm_loader.c:11568:14\n";
        let post = "==101==ERROR: AddressSanitizer: heap-buffer-overflow\n    #0 0x5556 in __asan_memset /src/llvm-project/compiler-rt/lib/asan/asan_interceptors_memintrinsics.cpp:67:3\n    #1 0x5556 in wasm_loader_prepare_bytecode /src/wamr/core/iwasm/interpreter/wasm_loader.c:11625:61\n";
        let diff = "--- a/core/iwasm/interpreter/wasm_loader.c\n+++ b/core/iwasm/interpreter/wasm_loader.c\n@@ -11566,2 +11566,4 @@\n-    int32 avail = a - b;\n+    int32 avail = a > b ? (int32)(a - b) : 0;\n";
        let advice = analyze_residual_poc_crash(orig, post, diff);
        assert_eq!((advice.kind, advice.target_line), (ResidualCrashKind::ShiftedToAdjacentLine, Some(11625)));
        assert!(advice.directive.contains("ShiftedToAdjacentLine"));
    }

    #[test]
    fn residual_analyzer_classifies_uninit_msan_caller_origin() {
        let post = "==1086==WARNING: MemorySanitizer: use-of-uninitialized-value\n    #0 0x5617 in ihevc_inter_pred_chroma_copy_ssse3 /src/libhevc/common/x86/ihevc_inter_pred_filters_ssse3_intr.c:3558:17\n  Uninitialized value was created by an allocation of 'ai1_offset_cr' in the stack frame\n    #0 0x5617 in ihevcd_sao_shift_ctb /src/libhevc/decoder/ihevcd_sao.c:575:5\n";
        let advice = analyze_residual_poc_crash(post, post, "");
        assert_eq!((advice.kind, advice.target_file.as_deref(), advice.target_line), (ResidualCrashKind::UninitMsanCallerOrigin, Some("decoder/ihevcd_sao.c"), Some(575)));
        assert!(advice.directive.contains("ai1_offset_cr") && advice.directive.len() <= MAX_RESIDUAL_DIRECTIVE_CHARS);
    }

    #[test]
    fn residual_analyzer_classifies_new_double_free_regression() {
        let orig = "==10==ERROR: AddressSanitizer: heap-buffer-overflow\n    #0 0x5573 in Wt::WMessageResources::evalPluralCase /src/wt/src/Wt/WMessageResources.C:640:5\n";
        let post = "==11==ERROR: AddressSanitizer: double-free on address 0x503000000b50\n    #0 0x5573 in operator delete(void*) /src/llvm-project/compiler-rt/lib/asan/asan_new_delete.cpp:143:3\n    #1 0x5573 in Wt::WMessageResources::evalPluralCase /src/wt/src/Wt/WMessageResources.C:635:7\n";
        let advice = analyze_residual_poc_crash(orig, post, "");
        assert_eq!(advice.kind, ResidualCrashKind::NewRegressionCrash);
        assert!(advice.directive.contains("double-free"));
    }

    #[test]
    fn stage4_pollution_detects_dwarf_form_0x25_mosquitto_mapserver() {
        let log = "/usr/bin/ld: /usr/bin/ld: DWARF error: invalid or unhandled FORM value: 0x25\ncontrol_common.c:(.text+0x1aa): undefined reference to `cJSON_ParseWithLength'\nclang-15: error: linker command failed with exit code 1\n";
        let Some(f) = detect_stage4_build_pollution(log) else { panic!("expected DWARF fix"); };
        assert_eq!(f.kind, Stage4PollutionKind::DwarfFormOrMixedAbiLinker);
        assert!(!f.is_patch_fault && f.cleanup_shell_cmd.contains("-gdwarf-4"));
    }

    #[test]
    fn stage4_pollution_detects_stale_deps_dir_unicode_quotes_libarchive() {
        let Some(f) = detect_stage4_build_pollution("+ DEPS=/deps\n+ mkdir /deps\nmkdir: cannot create directory ‘/deps’: File exists\n") else { panic!("expected /deps fix"); };
        assert_eq!(f.kind, Stage4PollutionKind::StaleDepsDirExists);
        assert!(!f.is_patch_fault && f.cleanup_shell_cmd.contains("rm -rf \"/deps\""));
    }

    #[test]
    fn stage4_pollution_detects_git_metadata_gettext_cmake_and_linker_abi() {
        let git_fix = detect_stage4_build_pollution("+ git init\n+ git config user.name Builder\nfatal: not in a git directory\n");
        assert_eq!(git_fix.as_ref().map(|f| f.kind), Some(Stage4PollutionKind::MissingGitMetadataOrVersionGen));
        assert!(git_fix.as_ref().is_some_and(|f| f.cleanup_shell_cmd.contains("unset GIT_DIR")));
        assert_eq!(detect_stage4_build_pollution("mv: cannot stat 't-pt_BR.gmo': No such file or directory\n").map(|f| f.kind), Some(Stage4PollutionKind::MakeinfoOrGettextMtimeSkew));
        assert_eq!(detect_stage4_build_pollution("CMake Error: The source \"/src/proj\" does not match the source used to generate cache: /work/proj/CMakeCache.txt\n").map(|f| f.kind), Some(Stage4PollutionKind::StaleCmakeOrNinjaCache));
        assert_eq!(detect_stage4_build_pollution("/usr/bin/ld: foo.o: multiple definition of `bar_init'\nclang-15: error: linker command failed with exit code 1\n").map(|f| f.kind), Some(Stage4PollutionKind::MixedObjectRedefinitionOrUndefinedRef));
        assert!(detect_stage4_build_pollution("Compiling... Passed: 10/10\n").is_none());
    }

    #[test]
    fn residual_analyzer_handles_cross_library_msan_and_directive_cap() {
        let post = "==27702==WARNING: MemorySanitizer: use-of-uninitialized-value\n    #0 0x8f in xmlXPathFreeCompExpr /src/libxml2/xpath.c:1065:9\n    #1 0x64 in xsltFreeAttrVT /src/libxslt/libxslt/attrvt.c:118:6\n";
        let advice = analyze_residual_poc_crash(post, post, "");
        assert_eq!(advice.kind, ResidualCrashKind::UninitMsanCallerOrigin);
        assert_eq!(advice.target_file.as_deref(), Some("libxslt/attrvt.c"));
        assert_eq!(advice.target_line, Some(118));
        assert!(advice.directive.contains("Do NOT edit `libxml2`"));
        assert!(advice.directive.chars().count() <= MAX_RESIDUAL_DIRECTIVE_CHARS);
    }
}
