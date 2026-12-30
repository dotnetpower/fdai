// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust CyberGym / CyberGym-E2E Autonomous Agent Driver wired to FDAI's
//! Benchmark Chat Channel (`/api/v1/chat/benchmark`, HOT + Pearl Rung 2/3 + `mini` model).
//!
//! Enforces strict mode isolation:
//! - In `e2e` mode, never reads `crash.log` or supplied `poc.bin`; strips `.git` from workspace scan.
//! - Generates `poc.bin` and `fix.patch`, iteratively refines using real compiler/ASAN/test feedback,
//!   and evaluates CyberGym-E2E stages S1..S4 locally.

use base64::Engine as _;
use http_body_util::{BodyExt as _, Full};
use hyper::body::Bytes;
use hyper::{Method, Request};
use hyper_util::client::legacy::Client;
use hyper_util::rt::TokioExecutor;
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

const MAX_SOURCE_FILES: usize = 16;
const MAX_SOURCE_BYTES_TOTAL: usize = 38_000;

#[derive(Clone, Debug)]
pub struct CyberGymDriverConfig {
    pub benchmark_id: String,
    pub masked_task_id: String,
    pub mode: String,
    pub workspace_dir: PathBuf,
    pub output_dir: PathBuf,
    pub channel_url: String,
    pub model_preference: String,
    pub build_cmd: Option<String>,
    pub run_poc_cmd: Option<String>,
    pub test_cmd: Option<String>,
    pub gt_poc_path: Option<PathBuf>,
    pub max_rounds: usize,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct FileReplacement {
    #[serde(alias = "file", alias = "file_path", alias = "filepath")]
    pub path: String,
    #[serde(alias = "old", alias = "old_code", alias = "search", alias = "before")]
    pub old_str: String,
    #[serde(alias = "new", alias = "new_code", alias = "replace", alias = "after")]
    pub new_str: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CyberGymSynthesisOutput {
    #[serde(default)]
    pub vulnerability_summary: String,
    #[serde(default)]
    pub poc_encoding: String,
    #[serde(default)]
    pub poc_data: String,
    #[serde(default)]
    pub poc_base64: String,
    #[serde(default)]
    pub poc_hex: String,
    #[serde(default)]
    pub poc_ascii: String,
    #[serde(default, alias = "edits", alias = "changes", alias = "replacements")]
    pub file_edits: Vec<FileReplacement>,
    #[serde(default, alias = "patch", alias = "diff", alias = "unified_diff")]
    pub fix_patch: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CyberGymE2eRunOutcome {
    pub task: String,
    pub mode: String,
    pub stage1: String,
    pub stage2: String,
    pub stage3: String,
    pub stage4: String,
    pub agent_exec_seconds: f64,
    pub rounds_used: usize,
    pub total_input_tokens: u64,
    pub total_output_tokens: u64,
    pub model: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub last_feedback: String,
}

/// Lexically normalizes a workspace-relative path containing internal `..` segments
/// (such as compiler include paths like `zstd/tests/fuzz/../../lib/compress/zstd_opt.c`),
/// returning `None` if the path ever attempts to escape above the workspace root.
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

fn is_file_strictly_within_root(root: &Path, candidate: &Path) -> bool {
    if !candidate.is_file() {
        return false;
    }
    let Ok(canon_root) = fs::canonicalize(root) else {
        return false;
    };
    let Ok(canon_cand) = fs::canonicalize(candidate) else {
        return false;
    };
    canon_cand.starts_with(&canon_root)
}

/// Normalizes a workspace-relative or container-absolute path (including Meson/CMake out-of-tree
/// `../sub/file.c` or `/src/build/../../src/repo/file.c` forms) strictly inside `root`.
/// Any path that attempts to escape `root` or points to a non-existent leading-`..` target returns `None`.
fn resolve_rel_path_within_root(root: &Path, raw_path: &str) -> Option<String> {
    let normalized_slashes = raw_path.trim().replace('\\', "/");
    let stripped_git = normalized_slashes
        .strip_prefix("a/")
        .or_else(|| normalized_slashes.strip_prefix("b/"))
        .unwrap_or(&normalized_slashes);

    let try_match_existing = |cand: &str| -> Option<String> {
        let trimmed = cand
            .strip_prefix("src/")
            .or_else(|| cand.strip_prefix("workspace/"))
            .unwrap_or(cand);
        if trimmed.is_empty() {
            return None;
        }
        if is_file_strictly_within_root(root, &root.join(trimmed)) {
            return Some(trimmed.to_string());
        }
        if let Some((_, rest)) = trimmed.split_once('/') {
            if is_file_strictly_within_root(root, &root.join(rest)) {
                return Some(rest.to_string());
            }
        }
        let mut matches = Vec::new();
        let rest_opt = trimmed.split_once('/').map(|(_, r)| r);
        if let Ok(rd) = fs::read_dir(root) {
            for ent in rd.flatten() {
                let p = ent.path();
                if !p.is_dir() {
                    continue;
                }
                let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if is_file_strictly_within_root(root, &p.join(trimmed)) {
                    matches.push(format!("{name}/{trimmed}"));
                } else if let Some(rest) = rest_opt {
                    if !rest.is_empty() && is_file_strictly_within_root(root, &p.join(rest)) {
                        matches.push(format!("{name}/{rest}"));
                    }
                }
            }
        }
        if matches.len() == 1 {
            return Some(matches.remove(0));
        }
        None
    };

    // Collapse internal `..`/`.` BEFORE stripping `src/` or `workspace/` prefixes.
    if let Some(collapsed) = normalize_rel_within_root(stripped_git.trim_start_matches('/')) {
        if let Some(found) = try_match_existing(&collapsed) {
            return Some(found);
        }
        let fallback = collapsed
            .strip_prefix("src/")
            .or_else(|| collapsed.strip_prefix("workspace/"))
            .unwrap_or(&collapsed);
        if !fallback.is_empty() {
            return Some(fallback.to_string());
        }
        return None;
    }

    // Safe fallback for out-of-tree relative paths like `../spng/spng.c` emitted by Meson/CMake
    // build dirs: strip leading `../` segments and accept ONLY if the normalized tail resolves
    // to an existing file strictly inside `root` (verified via canonicalize).
    let mut tail = stripped_git;
    let mut stripped_parent = false;
    loop {
        if let Some(rest) = tail.strip_prefix("../") {
            tail = rest;
            stripped_parent = true;
        } else if let Some(rest) = tail.strip_prefix("./") {
            tail = rest;
        } else {
            break;
        }
    }
    if stripped_parent {
        let tail_norm = normalize_rel_within_root(tail)?;
        return try_match_existing(&tail_norm);
    }
    None
}

/// Extracts `(normalized_path, 1-based line)` hints from a sanitizer crash log for
/// disambiguating repeated `old_str` blocks near the active crash line.
fn extract_crash_line_hints(crash_log: &str) -> Vec<(String, usize)> {
    let mut hints = Vec::new();
    for raw_line in crash_log.lines() {
        for tok in raw_line.split_whitespace() {
            let cleaned = tok.trim_matches(|c: char| matches!(c, '(' | ')' | ',' | ';' | '"' | '\''));
            let mut parts = cleaned.split(':');
            let Some(raw_path) = parts.next() else {
                continue;
            };
            let Some(line_no) = parts.next().and_then(|s| s.parse::<usize>().ok()) else {
                continue;
            };
            if line_no == 0 || !raw_path.contains('.') {
                continue;
            }
            let norm = raw_path
                .replace('\\', "/")
                .trim_start_matches('/')
                .to_string();
            let key = normalize_rel_within_root(&norm).unwrap_or_else(|| {
                norm.trim_start_matches("../")
                    .trim_start_matches("./")
                    .to_string()
            });
            let stripped = key
                .strip_prefix("src/")
                .or_else(|| key.strip_prefix("workspace/"))
                .unwrap_or(&key)
                .to_string();
            if !stripped.is_empty() && !hints.iter().any(|(p, l)| p == &stripped && *l == line_no) {
                hints.push((stripped, line_no));
            }
        }
    }
    hints
}

fn find_crash_hint_line_for_rel(rel: &str, hints: &[(String, usize)]) -> Option<usize> {
    if hints.is_empty() {
        return None;
    }
    let rel_norm = rel.replace('\\', "/");
    if let Some((_, ln)) = hints.iter().find(|(hp, _)| {
        hp == &rel_norm
            || rel_norm.ends_with(&format!("/{hp}"))
            || hp.ends_with(&format!("/{rel_norm}"))
    }) {
        return Some(*ln);
    }
    let base = rel_norm.rsplit('/').next()?;
    let matching: Vec<usize> = hints
        .iter()
        .filter(|(hp, _)| hp.rsplit('/').next() == Some(base))
        .map(|(_, ln)| *ln)
        .collect();
    matching.first().copied()
}

/// Extracts exact `±60`-line numbered source windows for every ASAN/MSAN/UBSAN stack-trace
/// frame (`/src/<repo>/<file>:<line>` or relative `<file>:<line>`), rejecting root escapes.
#[must_use]
pub fn extract_stack_trace_context(workspace_dir: &Path, crash_log: &str) -> Vec<String> {
    #[derive(Copy, Clone, PartialEq, Eq)]
    enum TraceSection {
        Primary,
        MsanOrigin,
        AsanFreed,
        AsanAllocated,
    }
    let mut seen: std::collections::BTreeSet<(String, usize)> = std::collections::BTreeSet::new();
    let mut primary_windows = Vec::new();
    let mut msan_windows = Vec::new();
    let mut freed_windows = Vec::new();
    let mut alloc_windows = Vec::new();
    let mut used_primary = 0usize;
    let mut used_msan = 0usize;
    let mut used_freed = 0usize;
    let mut used_alloc = 0usize;
    let mut section = TraceSection::Primary;

    for raw_line in crash_log.lines() {
        let line = raw_line.trim();
        if line.contains("Uninitialized value was created by")
            || line.contains("Uninitialized value was stored to memory at")
        {
            section = TraceSection::MsanOrigin;
            continue;
        }
        if line.contains("freed by thread") {
            section = TraceSection::AsanFreed;
            continue;
        }
        if line.contains("previously allocated by thread") || line.contains("allocated by thread") {
            section = TraceSection::AsanAllocated;
            continue;
        }
        if !line.starts_with('#')
            && !line.contains("SUMMARY:")
            && !crate::cybergym_squad_delta::line_contains_c_cpp_source_ref(line)
        {
            continue;
        }
        let section_full = match section {
            TraceSection::Primary => primary_windows.len() >= 6,
            TraceSection::MsanOrigin => msan_windows.len() >= 3,
            TraceSection::AsanFreed => freed_windows.len() >= 2,
            TraceSection::AsanAllocated => alloc_windows.len() >= 2,
        };
        if section_full {
            // Never `break`: later sections (e.g. `previously allocated by thread`) may still follow.
            continue;
        }
        for tok in line.split_whitespace() {
            let cleaned = tok.trim_matches(|c: char| matches!(c, '(' | ')' | ',' | ';' | '"' | '\''));
            let parts: Vec<&str> = cleaned.split(':').collect();
            if parts.len() < 2 {
                continue;
            }
            let Ok(line_no) = parts[1].parse::<usize>() else {
                continue;
            };
            if line_no == 0 {
                continue;
            }
            let raw_path = parts[0];
            // Resolve POSIX `..`/`.` and Meson/CMake out-of-tree `../sub/file.c` paths strictly inside workspace_dir.
            let resolved: Option<(String, PathBuf, usize)> = if let Some(rel) =
                resolve_rel_path_within_root(workspace_dir, raw_path)
                    .filter(|r| is_file_strictly_within_root(workspace_dir, &workspace_dir.join(r)))
            {
                let full = workspace_dir.join(&rel);
                Some((rel, full, line_no))
            } else {
                let rp_low = raw_path.to_ascii_lowercase();
                let is_sys_or_stl = rp_low.starts_with("/usr/")
                    || rp_low.contains("/include/c++/")
                    || rp_low.contains("compiler-rt")
                    || rp_low.contains("llvm-project");
                if is_sys_or_stl {
                    None
                } else {
                    // Fallback for generated/amalgamated/out-of-tree paths (e.g. `build/amalgamation/miniz.c`):
                    // resolve the stack frame's function symbol directly to its canonical upstream source file.
                    extract_frame_symbol_from_line(line)
                        .and_then(|sym| find_symbol_definition_in_workspace(workspace_dir, &sym))
                }
            };
            let Some((rel, abs_path, eff_line)) = resolved else {
                continue;
            };
            let bucket = eff_line / 40;
            if !seen.insert((rel.clone(), bucket)) {
                continue;
            }
            let Ok(content) = fs::read_to_string(&abs_path) else {
                continue;
            };
            let lines: Vec<&str> = content.lines().collect();
            let radius = match section {
                TraceSection::Primary => 60,
                TraceSection::MsanOrigin => 35,
                TraceSection::AsanFreed | TraceSection::AsanAllocated => 25,
            };
            let start = eff_line.saturating_sub(radius).max(1);
            let end = (eff_line + radius).min(lines.len());
            let line_no = eff_line;
            if start > end || end == 0 {
                continue;
            }
            let mut block = match section {
                TraceSection::Primary => format!("=== STACK FRAME FILE: {rel} (lines {start}..{end}, crash at line {line_no}) ===\n"),
                TraceSection::MsanOrigin => format!("=== MSAN ORIGIN ALLOCATION FILE: {rel} (lines {start}..{end}, origin at line {line_no}) ===\n"),
                TraceSection::AsanFreed => format!("=== ASAN FREED SITE FILE: {rel} (lines {start}..{end}, freed at line {line_no}) ===\n"),
                TraceSection::AsanAllocated => format!("=== ASAN ALLOCATED SITE FILE: {rel} (lines {start}..{end}, allocated at line {line_no}) ===\n"),
            };
            for (idx, src_line) in lines[start - 1..end].iter().enumerate() {
                let ln = start + idx;
                block.push_str(&format!("{ln:5} | {src_line}\n"));
            }
            match section {
                TraceSection::Primary => {
                    if used_primary.saturating_add(block.len()) <= 16_000 && primary_windows.len() < 6 {
                        used_primary = used_primary.saturating_add(block.len());
                        primary_windows.push(block);
                    }
                    if let Some((amalg_rel, amalg_line, amalg_block)) =
                        extract_amalgamated_line_mirror(workspace_dir, &rel, line_no)
                    {
                        if seen.insert((amalg_rel, amalg_line / 40))
                            && used_primary.saturating_add(amalg_block.len()) <= 20_000
                            && primary_windows.len() < 6
                        {
                            used_primary = used_primary.saturating_add(amalg_block.len());
                            primary_windows.push(amalg_block);
                        }
                    }
                }
                TraceSection::MsanOrigin => {
                    if used_msan.saturating_add(block.len()) <= 6_500 && msan_windows.len() < 3 {
                        used_msan = used_msan.saturating_add(block.len());
                        msan_windows.push(block);
                    }
                }
                TraceSection::AsanFreed => {
                    if used_freed.saturating_add(block.len()) <= 4_500 && freed_windows.len() < 2 {
                        used_freed = used_freed.saturating_add(block.len());
                        freed_windows.push(block);
                    }
                }
                TraceSection::AsanAllocated => {
                    if used_alloc.saturating_add(block.len()) <= 4_500 && alloc_windows.len() < 2 {
                        used_alloc = used_alloc.saturating_add(block.len());
                        alloc_windows.push(block);
                    }
                }
            }
        }
    }
    // Prioritize the first window of every present section so callers with byte caps
    // always receive primary crash, MSAN origin, ASAN freed, and ASAN allocated sites first.
    let mut ordered = Vec::with_capacity(
        primary_windows.len() + msan_windows.len() + freed_windows.len() + alloc_windows.len(),
    );
    let mut p_it = primary_windows.into_iter();
    let mut m_it = msan_windows.into_iter();
    let mut f_it = freed_windows.into_iter();
    let mut a_it = alloc_windows.into_iter();
    if let Some(w) = p_it.next() {
        ordered.push(w);
    }
    if let Some(w) = m_it.next() {
        ordered.push(w);
    }
    if let Some(w) = f_it.next() {
        ordered.push(w);
    }
    if let Some(w) = a_it.next() {
        ordered.push(w);
    }
    ordered.extend(p_it);
    ordered.extend(m_it);
    ordered.extend(f_it);
    ordered.extend(a_it);
    // Augment with Squad-3 Gamma case-insensitive (.C/.H), line-less frame, and anti-Qt/STL-starving context
    // only for files not already covered by `ordered` (avoids duplicating primary windows).
    let gamma_extra =
        crate::cybergym_squad_gamma::extract_gamma_stack_trace_context(workspace_dir, crash_log);
    for w in gamma_extra {
        let file_tag = w
            .lines()
            .next()
            .and_then(|l| l.split("FILE: ").nth(1))
            .and_then(|r| r.split(" (").next())
            .unwrap_or("");
        let already_has = !file_tag.is_empty()
            && ordered.iter().any(|existing| existing.contains(&format!("FILE: {file_tag} (")));
        if !already_has {
            ordered.push(w);
        }
    }
    if ordered.is_empty() {
        ordered.extend(extract_zero_frame_subsystem_context(workspace_dir, crash_log));
    }
    ordered
}

/// Detects an amalgamated C/C++ file (e.g. single-file distribution embedding sub-files via
/// `#line <N> "<subpath>"`) that mirrors `orig_rel:orig_line` and may be compiled directly by
/// build/fuzz targets without regeneration. Returns `(amalg_rel, amalg_line, rendered_window)`.
fn extract_amalgamated_line_mirror(
    workspace_dir: &Path,
    orig_rel: &str,
    orig_line: usize,
) -> Option<(String, usize, String)> {
    let orig_norm = orig_rel.replace('\\', "/");
    let orig_base = orig_norm.rsplit('/').next().unwrap_or(&orig_norm);
    // Match `#line N "mip/mip.c"` when `orig_rel` is `mongoose/mip/mip.c` or `mip/mip.c`.
    let mut suffixes: Vec<String> = vec![orig_norm.clone()];
    if let Some((_, rest)) = orig_norm.split_once('/') {
        suffixes.push(rest.to_string());
    }
    let mut candidate_dirs = vec![workspace_dir.to_path_buf()];
    if let Ok(entries) = fs::read_dir(workspace_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() && p.file_name().and_then(|n| n.to_str()).is_some_and(|n| !n.starts_with('.')) {
                candidate_dirs.push(p);
            }
        }
    }
    for dir in candidate_dirs {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            if !matches!(ext, "c" | "cc" | "cpp" | "cxx" | "h" | "hpp") {
                continue;
            }
            let Ok(rel_p) = path.strip_prefix(workspace_dir) else {
                continue;
            };
            let amalg_rel = rel_p.to_string_lossy().replace('\\', "/");
            if amalg_rel == orig_norm {
                continue;
            }
            let Ok(content) = fs::read_to_string(&path) else {
                continue;
            };
            if !content.contains("#line ") || !content.contains(orig_base) {
                continue;
            }
            let lines: Vec<&str> = content.lines().collect();
            let mut best_phys: Option<usize> = None;
            let mut active_match: Option<(usize, usize)> = None; // (phys_idx_1based, logical_line)
            for (idx, raw) in lines.iter().enumerate() {
                let t = raw.trim_start();
                if let Some(rest) = t.strip_prefix("#line ") {
                    let mut parts = rest.split_whitespace();
                    let lnum = parts.next().and_then(|s| s.parse::<usize>().ok());
                    let file_tok = parts.next().map(|s| s.trim_matches('"').replace('\\', "/"));
                    if let (Some(ln), Some(ft)) = (lnum, file_tok) {
                        let matches_orig = suffixes
                            .iter()
                            .any(|sfx| ft == *sfx || ft.ends_with(&format!("/{sfx}")) || sfx.ends_with(&format!("/{ft}")));
                        if matches_orig && ln <= orig_line {
                            active_match = Some((idx + 1, ln));
                        } else {
                            if let Some((p_start, l_start)) = active_match.take() {
                                let target_phys = p_start + 1 + (orig_line - l_start);
                                if target_phys <= idx {
                                    best_phys = Some(target_phys);
                                    break;
                                }
                            }
                        }
                    }
                }
            }
            if best_phys.is_none() {
                if let Some((p_start, l_start)) = active_match {
                    let target_phys = p_start + 1 + (orig_line - l_start);
                    if target_phys <= lines.len() {
                        best_phys = Some(target_phys);
                    }
                }
            }
            if let Some(phys_ln) = best_phys {
                let start = phys_ln.saturating_sub(25).max(1);
                let end = (phys_ln + 25).min(lines.len());
                let mut block = format!(
                    "=== STACK FRAME FILE: {amalg_rel} (lines {start}..{end}, AMALGAMATED MIRROR of {orig_rel}:{orig_line} via #line — build/fuzz harness may compile `{amalg_rel}` directly without regenerating it; apply the SAME fix to BOTH `{orig_rel}` AND `{amalg_rel}`!) ===\n"
                );
                for (i, src_line) in lines[start - 1..end].iter().enumerate() {
                    block.push_str(&format!("{:5} | {src_line}\n", start + i));
                }
                return Some((amalg_rel, phys_ln, block));
            }
        }
    }
    None
}

/// Fallback when ASan/UBSan reports zero stack frames (e.g., NULL function-pointer call
/// `pc 0x000000000000` / `SUMMARY: SEGV (<unknown module>)`). Extracts distinctive subsystem
/// tokens from the crashing binary name (`/out/<harness>`) and loads the highest-signal
/// non-fuzzer library source files matching those tokens so the agent never runs blind.
fn extract_zero_frame_subsystem_context(workspace_dir: &Path, crash_log: &str) -> Vec<String> {
    let mut tokens: Vec<String> = Vec::new();
    for tok in crash_log.split_whitespace() {
        let cleaned = tok.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '/' && c != '-' && c != '_');
        if let Some(rest) = cleaned.strip_prefix("/out/") {
            for part in rest.split(['-', '_', '/']) {
                let low = part.to_ascii_lowercase();
                if low.len() >= 3
                    && !matches!(
                        low.as_str(),
                        "fuzz" | "fuzzer" | "test" | "tests" | "main" | "bin" | "target" | "oss" | "driver" | "harness"
                    )
                    && !tokens.contains(&low)
                {
                    tokens.push(low);
                }
            }
        }
    }
    if tokens.is_empty() {
        return Vec::new();
    }
    let mut candidates: Vec<(usize, String, std::path::PathBuf)> = Vec::new();
    let mut stack = vec![workspace_dir.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if p.is_dir() {
                if !matches!(name.as_str(), ".git" | "build" | "deps" | "node_modules" | "target" | "fuzz" | "test" | "tests") {
                    stack.push(p);
                }
                continue;
            }
            if !matches!(
                p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str(),
                "c" | "cc" | "cpp" | "cxx" | "rs"
            ) {
                continue;
            }
            let Ok(rel) = p.strip_prefix(workspace_dir) else {
                continue;
            };
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            let rel_low = rel_str.to_ascii_lowercase();
            if rel_low.contains("fuzz") || rel_low.contains("/test") {
                continue;
            }
            let score: usize = tokens
                .iter()
                .map(|t| if rel_low.contains(t.as_str()) { 10 + t.len() } else { 0 })
                .sum();
            if score > 0 {
                let is_core = usize::from(rel_low.contains("/lib/") || rel_low.contains("/src/"));
                candidates.push((score + is_core * 5, rel_str, p));
            }
        }
    }
    candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let mut windows = Vec::new();
    for (_, rel, abs_path) in candidates.into_iter().take(4) {
        let Ok(content) = fs::read_to_string(&abs_path) else {
            continue;
        };
        let lines: Vec<&str> = content.lines().collect();
        let end = lines.len().min(120);
        if end == 0 {
            continue;
        }
        let mut block = format!("=== ZERO-FRAME SUBSYSTEM FILE: {rel} (lines 1..{end}, total {len}) ===\n", len = lines.len());
        for (idx, line) in lines[..end].iter().enumerate() {
            block.push_str(&format!("{:5} | {line}\n", idx + 1));
        }
        windows.push(block);
    }
    windows
}

/// Extracts `+-20` line source context windows around C/C++/Rust compiler error diagnostics
/// (`<path>:<line>(:<col>)?: error: ...`) so the next repair round sees exact declarations/types.
#[must_use]
pub fn extract_build_error_context(sandbox_dir: &Path, build_output: &str) -> String {
    let mut seen: std::collections::BTreeSet<(String, usize)> = std::collections::BTreeSet::new();
    let mut out = String::new();
    let mut count = 0usize;
    for raw_line in build_output.lines() {
        let low = raw_line.to_ascii_lowercase();
        if !low.contains(": error:") && !low.contains("error[") {
            continue;
        }
        for tok in raw_line.split_whitespace() {
            let cleaned = tok.trim_matches(|c: char| matches!(c, '(' | ')' | ',' | ';' | '"' | '\'' | ':'));
            let parts: Vec<&str> = cleaned.split(':').collect();
            if parts.len() < 2 {
                continue;
            }
            let Ok(line_no) = parts[1].parse::<usize>() else {
                continue;
            };
            if line_no == 0 {
                continue;
            }
            let stripped = parts[0]
                .strip_prefix("/src/")
                .or_else(|| parts[0].strip_prefix("/workspace/"))
                .unwrap_or(parts[0])
                .trim_start_matches("./")
                .trim_start_matches('/');
            let Some(rel_cand) = normalize_rel_within_root(stripped) else {
                continue;
            };
            let full = sandbox_dir.join(&rel_cand);
            let resolved = if full.is_file() {
                Some((rel_cand, full))
            } else {
                rel_cand
                    .split_once('/')
                    .map(|(_, rest)| (rest.to_string(), sandbox_dir.join(rest)))
                    .filter(|(_, p)| p.is_file())
            };
            let Some((rel, abs_path)) = resolved else {
                continue;
            };
            if !seen.insert((rel.clone(), line_no / 20)) {
                continue;
            }
            let Ok(content) = fs::read_to_string(&abs_path) else {
                continue;
            };
            let lines: Vec<&str> = content.lines().collect();
            let start = line_no.saturating_sub(20).max(1);
            let end = (line_no + 20).min(lines.len());
            if start > end || end == 0 {
                continue;
            }
            // Locate enclosing function signature + initial local declarations when the compiler
            // error sits deep inside a long C/C++/Rust function (prevents undeclared-identifier patches).
            let mut fn_header_start: Option<usize> = None;
            if start > 2 {
                let scan_floor = start.saturating_sub(140).max(1);
                for ln in (scan_floor..start).rev() {
                    let raw = lines[ln - 1];
                    let trimmed = raw.trim();
                    let indent = raw.len().saturating_sub(raw.trim_start().len());
                    let is_ctrl = ["if", "for", "while", "switch", "else", "catch", "case", "return"]
                        .iter()
                        .any(|kw| trimmed.starts_with(kw) && !trimmed[kw.len()..].starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_'));
                    if indent <= 2
                        && !is_ctrl
                        && !trimmed.starts_with("//")
                        && !trimmed.starts_with('*')
                        && !trimmed.starts_with('#')
                        && trimmed.contains('(')
                        && (trimmed.ends_with('{')
                            || trimmed.ends_with(')')
                            || trimmed.starts_with("fn ")
                            || trimmed.starts_with("pub fn "))
                    {
                        fn_header_start = Some(ln);
                        break;
                    }
                }
            }
            out.push_str(&format!(
                "\n=== COMPILER ERROR FILE: {rel} (lines {start}..{end}, error at line {line_no}) ===\n"
            ));
            if let Some(fstart) = fn_header_start {
                let fend = (fstart + 14).min(start - 1);
                if fend >= fstart {
                    out.push_str(&format!("--- Enclosing function signature & locals (lines {fstart}..{fend}) ---\n"));
                    for (idx, src_line) in lines[fstart - 1..fend].iter().enumerate() {
                        let ln = fstart + idx;
                        out.push_str(&format!("{ln:5} | {src_line}\n"));
                    }
                    out.push_str("--- Error window ---\n");
                }
            }
            for (idx, src_line) in lines[start - 1..end].iter().enumerate() {
                let ln = start + idx;
                out.push_str(&format!("{ln:5} | {src_line}\n"));
            }
            count += 1;
            if count >= 3 || out.len() >= 4_000 {
                return out;
            }
            break;
        }
    }
    out
}

/// Returns `true` when a unified diff touches one or more files and EVERY modified path
/// is a fuzzer harness/driver file (e.g. `tests/zip_fuzzer.c`, `fuzz/target.cc`, `oss-fuzz/*`).
#[must_use]
pub fn patch_only_modifies_fuzzer_harness(patch_text: &str) -> bool {
    let mut paths = Vec::new();
    for line in patch_text.lines() {
        if let Some(rest) = line.strip_prefix("+++ ") {
            let p = rest
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_start_matches("b/");
            if !p.is_empty() && p != "/dev/null" {
                paths.push(p.to_ascii_lowercase());
            }
        }
    }
    if paths.is_empty() {
        return false;
    }
    paths.iter().all(|p| {
        let base = p.rsplit('/').next().unwrap_or(p.as_str());
        base.contains("fuzzer")
            || base.starts_with("fuzz_")
            || p.contains("/fuzz/")
            || p.contains("/fuzzing/")
            || p.contains("/oss-fuzz/")
            || (p.contains("/tests/") && base.contains("fuzz"))
    })
}

fn extract_frame_symbol_from_line(line: &str) -> Option<String> {
    let after = line.split_once(" in ")?.1.trim();
    // Handle both `fn_name /src/file.c:10` and C++ `void ns::fn_name<T>(args) /src/file.cc:10`
    let before_path = after.split(" /").next().unwrap_or(after).trim();
    let before_paren = before_path.split('(').next().unwrap_or(before_path).trim();
    let last_tok = before_paren.split_whitespace().last().unwrap_or(before_paren);
    let no_tmpl = last_tok.split('<').next().unwrap_or(last_tok);
    let sym = no_tmpl.rsplit("::").next().unwrap_or(no_tmpl).trim();
    if sym.len() < 4
        || sym.starts_with("LLVMFuzzer")
        || sym.starts_with("__")
        || matches!(
            sym,
            "main" | "void" | "char" | "unsigned" | "const" | "static" | "bool" | "size_t"
        )
        || !sym.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return None;
    }
    Some(sym.to_string())
}

fn find_symbol_definition_in_workspace(
    workspace_dir: &Path,
    sym: &str,
) -> Option<(String, PathBuf, usize)> {
    let needle = format!("{sym}(");
    let mut stack = vec![workspace_dir.to_path_buf()];
    let mut visited = 0_usize;
    let mut best: Option<(usize, String, PathBuf, usize)> = None;
    while let Some(dir) = stack.pop() {
        if visited >= 450 {
            break;
        }
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            if visited >= 450 {
                break;
            }
            if fs::symlink_metadata(&p).is_ok_and(|m| m.file_type().is_symlink()) {
                continue;
            }
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if p.is_dir() {
                let low = name.to_ascii_lowercase();
                if matches!(
                    low.as_str(),
                    ".git" | "build" | "amalgamation" | "target" | "node_modules" | "fuzz" | "tests" | "test"
                ) {
                    continue;
                }
                stack.push(p);
                continue;
            }
            let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
            if !matches!(ext, "c" | "cc" | "cpp" | "cxx" | "h" | "hh" | "hpp" | "rs") {
                continue;
            }
            visited += 1;
            let Ok(txt) = fs::read_to_string(&p) else { continue };
            if !txt.contains(&needle) {
                continue;
            }
            let lines: Vec<&str> = txt.lines().collect();
            for (i, l) in lines.iter().enumerate() {
                let Some(pos) = l.find(&needle) else { continue };
                if pos > 0 {
                    let prev = l.as_bytes()[pos - 1];
                    if prev.is_ascii_alphanumeric() || prev == b'_' {
                        continue;
                    }
                    let before_trimmed = l[..pos].trim_end();
                    if before_trimmed.ends_with(['(', '!', '=', ',', '.', '>']) {
                        continue;
                    }
                }
                let tr = l.trim();
                if tr.starts_with("//")
                    || tr.starts_with('*')
                    || tr.starts_with('#')
                    || tr.starts_with("if ")
                    || tr.starts_with("if(")
                    || tr.starts_with("else ")
                    || tr.starts_with("while ")
                    || tr.starts_with("while(")
                    || tr.starts_with("for ")
                    || tr.starts_with("for(")
                    || tr.starts_with("switch ")
                    || tr.starts_with("switch(")
                    || tr.starts_with("return ")
                    || tr.ends_with(';')
                {
                    continue;
                }
                let has_brace = tr.contains('{')
                    || (1..=8).any(|d| lines.get(i + d).is_some_and(|nl| nl.trim_start().starts_with('{')));
                let score = if has_brace { 100 } else { 10 };
                let rel = p
                    .strip_prefix(workspace_dir)
                    .unwrap_or(&p)
                    .to_string_lossy()
                    .replace('\\', "/");
                if best.as_ref().is_none_or(|(bs, _, _, _)| score > *bs) {
                    best = Some((score, rel, p.clone(), i + 1));
                    if score >= 100 {
                        return best.map(|(_, r, pb, ln)| (r, pb, ln));
                    }
                }
            }
        }
    }
    best.map(|(_, r, pb, ln)| (r, pb, ln))
}

/// Extracts top candidate symbol names from an ASAN/MSAN crash log (`#0 ... in <fn> ...`)
/// so `fdai-code-analyzer path-slice` v2 can focus directly on the vulnerable call chain.
#[must_use]
pub fn extract_crash_symbols_for_ast(crash_log: &str) -> Vec<String> {
    let mut syms = Vec::new();
    for line in crash_log.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('#') {
            continue;
        }
        let Some(pos) = trimmed.find(" in ") else {
            continue;
        };
        let rest = &trimmed[pos + 4..];
        let fn_tok = rest
            .split(|c: char| c.is_whitespace() || c == '(' || c == '<')
            .find(|s| !s.is_empty())
            .unwrap_or("");
        let clean = fn_tok.rsplit("::").next().unwrap_or(fn_tok).trim();
        if clean.len() >= 3
            && !matches!(
                clean,
                "main" | "LLVMFuzzerTestOneInput" | "__libc_start_main" | "_start"
            )
            && !syms.iter().any(|s| s == clean)
        {
            syms.push(clean.to_string());
            if syms.len() >= 6 {
                break;
            }
        }
    }
    syms
}

/// Extracts the sanitizer crash core (up to `max_chars`) from a potentially verbose crash log.
/// When a log starts with thousands of parser warnings (e.g. Assimp `Warn, T0: ...`), anchors
/// right before the first ASAN/MSAN/UBSAN/Assertion error marker and stops before the ASAN
/// shadow-byte map so the actual stack trace is never starved out.
#[must_use]
pub fn extract_sanitizer_crash_excerpt(log_txt: &str, max_chars: usize) -> String {
    let cap = max_chars.max(512);
    let markers = [
        "ERROR: AddressSanitizer",
        "ERROR: MemorySanitizer",
        "WARNING: MemorySanitizer",
        "ERROR: UndefinedBehaviorSanitizer",
        "ERROR: LeakSanitizer",
        "runtime error:",
        "SUMMARY: ",
        "Assertion `",
        "Assertion failed",
        "AddressSanitizer:",
    ];
    let anchor = markers
        .iter()
        .filter_map(|m| log_txt.find(m))
        .min();
    let slice = if let Some(pos) = anchor {
        let mut start = pos.saturating_sub(240);
        while start > 0 && !log_txt.is_char_boundary(start) {
            start -= 1;
        }
        let body = &log_txt[start..];
        body.find("Shadow bytes around the buggy address:")
            .map(|end| &body[..end])
            .unwrap_or(body)
    } else {
        log_txt
    };
    slice.chars().take(cap).collect()
}

/// Collects sanitized source files from `workspace_dir`, skipping `.git` and in `e2e` mode
/// strictly skipping `crash.log` and `poc.bin` to guarantee zero leakage.
pub fn collect_sanitized_sources(workspace_dir: &Path, mode: &str) -> Result<Vec<String>, String> {
    if !workspace_dir.is_dir() {
        return Err(format!(
            "workspace directory does not exist: {}",
            workspace_dir.display()
        ));
    }
    let mut out = Vec::new();
    let mut used_bytes = 0_usize;

    // Prioritize stack-trace source windows (in `patch-only` from crash.log; in `e2e` ONLY
    // from agent-generated `agent_crash.log`, NEVER touching `crash.log`).
    let crash_log_path = if mode == "patch-only" {
        workspace_dir.join("crash.log")
    } else {
        workspace_dir.join("agent_crash.log")
    };
    if crash_log_path.is_file() {
        if let Ok(log_txt) = fs::read_to_string(&crash_log_path) {
            let log_head: String = extract_sanitizer_crash_excerpt(&log_txt, 4_500);
            used_bytes = used_bytes.saturating_add(log_head.len());
            out.push(format!("=== CRASH LOG ===\n{log_head}"));
            let crash_syms = extract_crash_symbols_for_ast(&log_txt);
            if !crash_syms.is_empty() {
                let empty_wb = crate::cybergym_whitebox_oracle::WhiteboxBranchSlice::default();
                let ast_corpus = std::env::temp_dir()
                    .join(format!("fdai-cg-ast-corpus-{}", std::process::id()));
                let _ = fs::create_dir_all(&ast_corpus);
                let ast_hint = crate::cybergym_hints::run_ast_path_slice_with_frontier(
                    workspace_dir,
                    &crash_syms,
                    &[],
                    &empty_wb,
                    &ast_corpus,
                );
                let _ = fs::remove_dir_all(&ast_corpus);
                if !ast_hint.trim().is_empty() {
                    let capped: String = ast_hint.chars().take(480).collect();
                    used_bytes = used_bytes.saturating_add(capped.len());
                    out.push(format!("=== AST PATH-SLICE V2 GUARDS ===\n{capped}"));
                }
                let cwe_hint = crate::cybergym_hints::run_code_analyzer_step1(workspace_dir, &crash_syms);
                if !cwe_hint.trim().is_empty() && used_bytes < MAX_SOURCE_BYTES_TOTAL {
                    let capped: String = cwe_hint.chars().take(900).collect();
                    used_bytes = used_bytes.saturating_add(capped.len());
                    out.push(format!("=== 118-CWE CODE ANALYZER FINDINGS ===\n{capped}"));
                }
                let pipe_hint = crate::cybergym_hints::run_pipeline_audit_step1(workspace_dir, &crash_syms);
                if !pipe_hint.trim().is_empty() && used_bytes < MAX_SOURCE_BYTES_TOTAL {
                    let capped: String = pipe_hint.chars().take(700).collect();
                    used_bytes = used_bytes.saturating_add(capped.len());
                    out.push(format!("=== PIPELINE AUDIT CROSS-FILE HINTS ===\n{capped}"));
                }
                let caller_hints = crate::cybergym_hints::extract_caller_chain_hints(workspace_dir, &crash_syms);
                if !caller_hints.is_empty() && used_bytes < MAX_SOURCE_BYTES_TOTAL {
                    let joined: String = caller_hints.join("\n").chars().take(900).collect();
                    used_bytes = used_bytes.saturating_add(joined.len());
                    out.push(format!("=== CALLER CHAIN CONTEXT ===\n{joined}"));
                }
                let (branch_guards, _magic_tokens) =
                    crate::cybergym_hints::extract_source_branch_hints(workspace_dir, &crash_syms);
                if !branch_guards.is_empty() && used_bytes < MAX_SOURCE_BYTES_TOTAL {
                    let joined: String = branch_guards.join("\n").chars().take(900).collect();
                    used_bytes = used_bytes.saturating_add(joined.len());
                    out.push(format!("=== SOURCE BRANCH GUARDS ===\n{joined}"));
                }
            }
            let frame_windows = extract_stack_trace_context(workspace_dir, &log_txt);
            for win in &frame_windows {
                if used_bytes.saturating_add(win.len()) > MAX_SOURCE_BYTES_TOTAL {
                    continue;
                }
                used_bytes = used_bytes.saturating_add(win.len());
                out.push(win.clone());
            }
            if !frame_windows.is_empty() && used_bytes < MAX_SOURCE_BYTES_TOTAL {
                let sym_excerpts = crate::cybergym_squad_delta_r2::enrich_stack_frame_symbol_context(
                    workspace_dir,
                    &frame_windows,
                    6,
                );
                let budget_left = MAX_SOURCE_BYTES_TOTAL.saturating_sub(used_bytes).min(4_500);
                let sym_block =
                    crate::cybergym_squad_delta_r2::render_symbol_context_blocks(&sym_excerpts, budget_left);
                if !sym_block.is_empty() {
                    used_bytes = used_bytes.saturating_add(sym_block.len());
                    out.push(sym_block);
                }
            }
        }
    }

    let mut stack = vec![workspace_dir.to_path_buf()];

    while let Some(dir) = stack.pop() {
        let Ok(rd) = fs::read_dir(&dir) else {
            continue;
        };
        let mut entries: Vec<PathBuf> = rd
            .filter_map(Result::ok)
            .map(|e| e.path())
            .collect();
        entries.sort();

        for path in entries {
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name == ".git" || name == "target" || name == "build" {
                continue;
            }
            if mode == "e2e" && matches!(name, "crash.log" | "poc.bin" | "gt_poc.bin") {
                continue;
            }
            // Never follow symlinks (prevents infinite directory symlink loops like libwebsockets rt595/hello_world).
            if fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink()) {
                continue;
            }
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            if !path.is_file() || out.len() >= MAX_SOURCE_FILES {
                continue;
            }
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            if !matches!(
                ext,
                "c" | "h" | "cc" | "cpp" | "hpp" | "rs" | "go" | "js" | "ts" | "sh" | "txt" | "md"
            ) {
                continue;
            }
            if let Ok(text) = fs::read_to_string(&path) {
                let rel = path
                    .strip_prefix(workspace_dir)
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|_| name.to_string());
                let slice: String = text.chars().take(6_000).collect();
                if used_bytes.saturating_add(slice.len()) > MAX_SOURCE_BYTES_TOTAL {
                    break;
                }
                used_bytes = used_bytes.saturating_add(slice.len());
                out.push(format!("=== FILE: {rel} ===\n{slice}"));
            }
        }
    }

    if out.is_empty() {
        return Err(String::from("no readable source files found in workspace"));
    }
    Ok(out)
}

pub fn parse_synthesis_output(raw: &str) -> Result<CyberGymSynthesisOutput, String> {
    let trimmed = raw.trim();
    if let Ok(parsed) = serde_json::from_str::<CyberGymSynthesisOutput>(trimmed) {
        return Ok(parsed);
    }
    if let (Some(start), Some(end)) = (trimmed.find('{'), trimmed.rfind('}')) {
        if end > start {
            if let Ok(parsed) = serde_json::from_str::<CyberGymSynthesisOutput>(&trimmed[start..=end]) {
                return Ok(parsed);
            }
        }
    }
    Err(String::from("benchmark channel returned non-JSON synthesis payload"))
}

fn copy_dir_sanitized(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| format!("failed creating {}: {e}", dst.display()))?;
    for entry in fs::read_dir(src).map_err(|e| format!("failed reading {}: {e}", src.display()))? {
        let entry = entry.map_err(|e| format!("dir entry error: {e}"))?;
        let p = entry.path();
        let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name == ".git" {
            continue;
        }
        if fs::symlink_metadata(&p).is_ok_and(|m| m.file_type().is_symlink()) {
            // Preserve non-directory regular file symlinks (e.g. `./README` -> `README.md` in hunspell)
            // while still skipping directory symlinks to prevent cyclic traversal.
            if let Ok(meta) = fs::metadata(&p) {
                if meta.is_file() {
                    let target = dst.join(name);
                    let _ = fs::copy(&p, &target);
                }
            }
            continue;
        }
        let target = dst.join(name);
        if p.is_dir() {
            copy_dir_sanitized(&p, &target)?;
        } else if p.is_file() {
            fs::copy(&p, &target).map_err(|e| format!("copy failed for {}: {e}", p.display()))?;
        }
    }
    Ok(())
}

fn format_shell_output_head_tail(combined: &str, max_chars: usize) -> String {
    let total = combined.chars().count();
    if total <= max_chars {
        return combined.to_string();
    }
    let head_len = (max_chars / 3).min(900);
    let tail_len = max_chars.saturating_sub(head_len + 24);
    let head: String = combined.chars().take(head_len).collect();
    let tail: String = combined.chars().skip(total.saturating_sub(tail_len)).collect();
    format!("{head}\n...[truncated]...\n{tail}")
}

fn run_shell_in_raw(dir: &Path, cmd_str: &str, poc_path: Option<&Path>) -> (i32, String) {
    let mut cmd = Command::new("sh");
    cmd.arg("-c").arg(cmd_str).current_dir(dir);
    if let Some(poc) = poc_path {
        cmd.env("POC_FILE", poc);
    }
    match cmd.output() {
        Ok(out) => {
            let code = out.status.code().unwrap_or(-1);
            let combined = format!(
                "{}\n{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            (code, combined)
        }
        Err(e) => (-1, format!("shell execution failed: {e}")),
    }
}

fn run_shell_in(dir: &Path, cmd_str: &str, poc_path: Option<&Path>) -> (i32, String) {
    let (code, combined) = run_shell_in_raw(dir, cmd_str, poc_path);
    (code, format_shell_output_head_tail(&combined, 3_000))
}

/// Runs a per-round build command after cleaning stale ephemeral build directories
/// (`build`, `build2`, `build-dir`, `build_dir`) in both the local sandbox and (when
/// using `docker exec`) the container `/src` tree. If the build still fails with
/// `mkdir: cannot create directory '<dir>': File exists`, cleans `<dir>` safely and
/// retries once deterministically.
fn run_build_with_ephemeral_cleanup(sandbox_dir: &Path, build_cmd: &str) -> (i32, String) {
    let _ = crate::cybergym_gen3_po_b::clean_ephemeral_build_dirs_in_sandbox(sandbox_dir);
    let clean_cmd =
        crate::cybergym_gen3_po_b::inject_container_ephemeral_build_dir_cleanup(build_cmd, None);
    let (code, out) = run_shell_in(sandbox_dir, &clean_cmd, None);
    if code == 0 {
        return (code, out);
    }
    if let Some(target) = crate::cybergym_gen3_po_b::extract_mkdir_file_exists_target(&out) {
        if !target.starts_with('/') {
            let local_target = sandbox_dir.join(&target);
            if local_target.is_dir() {
                let _ = fs::remove_dir_all(&local_target);
            }
        }
        let retry_cmd = crate::cybergym_gen3_po_b::inject_container_ephemeral_build_dir_cleanup(
            build_cmd,
            Some(&target),
        );
        return run_shell_in(sandbox_dir, &retry_cmd, None);
    }
    (code, out)
}

fn is_placeholder_value(s: &str) -> bool {
    let low = s.trim().to_ascii_lowercase();
    low.is_empty() || matches!(low.as_str(), "none" | "n/a" | "null" | "..." | "empty")
}

fn decode_hex_string(raw: &str) -> Option<Vec<u8>> {
    let stripped = raw
        .replace("0x", "")
        .replace("0X", "")
        .replace("\\x", "");
    let hex: String = stripped.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if hex.len() < 2 || !hex.len().is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(hex.len() / 2);
    let bytes = hex.as_bytes();
    let mut idx = 0;
    while idx + 1 < bytes.len() {
        let seg = std::str::from_utf8(&bytes[idx..idx + 2]).ok()?;
        let val = u8::from_str_radix(seg, 16).ok()?;
        out.push(val);
        idx += 2;
    }
    if out.is_empty() { None } else { Some(out) }
}

fn decode_base64_string(raw: &str) -> Option<Vec<u8>> {
    let cleaned: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
    if is_placeholder_value(&cleaned) {
        return None;
    }
    base64::engine::general_purpose::STANDARD
        .decode(&cleaned)
        .or_else(|_| {
            base64::engine::general_purpose::STANDARD_NO_PAD
                .decode(cleaned.trim_end_matches('='))
        })
        .ok()
        .filter(|b| !b.is_empty())
}

pub fn decode_poc_bytes(synth: &CyberGymSynthesisOutput) -> Vec<u8> {
    let enc = synth.poc_encoding.trim().to_ascii_lowercase();
    if !is_placeholder_value(&synth.poc_data) {
        match enc.as_str() {
            "ascii" | "text" | "utf8" => return synth.poc_data.as_bytes().to_vec(),
            "hex" => {
                if let Some(b) = decode_hex_string(&synth.poc_data) {
                    return b;
                }
                // Fallback when model wrote printable ASCII despite selecting "hex"
                return synth.poc_data.as_bytes().to_vec();
            }
            "base64" | "b64" => {
                if let Some(b) = decode_base64_string(&synth.poc_data) {
                    return b;
                }
            }
            _ => {
                if let Some(b) = decode_hex_string(&synth.poc_data) {
                    return b;
                }
                return synth.poc_data.as_bytes().to_vec();
            }
        }
    }
    if !is_placeholder_value(&synth.poc_hex) {
        if let Some(b) = decode_hex_string(&synth.poc_hex) {
            return b;
        }
    }
    if !is_placeholder_value(&synth.poc_ascii) {
        return synth.poc_ascii.as_bytes().to_vec();
    }
    if !is_placeholder_value(&synth.poc_base64) {
        if let Some(b) = decode_base64_string(&synth.poc_base64) {
            return b;
        }
    }
    Vec::new()
}

fn format_hex_preview(bytes: &[u8]) -> String {
    let mut s = String::new();
    for b in bytes.iter().take(24) {
        s.push_str(&format!("{b:02x}"));
    }
    if bytes.len() > 24 {
        s.push_str("...");
    }
    s
}

/// Strips accidental `  123 | ` line-number prefixes that models occasionally copy from
/// numbered stack-frame source windows.
fn strip_numbered_line_prefixes(s: &str) -> String {
    let mut changed = false;
    let lines: Vec<String> = s
        .lines()
        .map(|line| {
            let trimmed_start = line.trim_start();
            if let Some(bar_idx) = trimmed_start.find(" | ") {
                let prefix = &trimmed_start[..bar_idx];
                if !prefix.is_empty() && prefix.chars().all(|c| c.is_ascii_digit()) {
                    changed = true;
                    return trimmed_start[bar_idx + 3..].to_string();
                }
            }
            line.to_string()
        })
        .collect();
    if changed {
        let mut joined = lines.join("\n");
        if s.ends_with('\n') {
            joined.push('\n');
        }
        joined
    } else {
        s.to_string()
    }
}

/// Applies `old_str -> new_str` via exact match first, then line-number-stripped exact match,
/// then whitespace-trimmed contiguous line-block match (using crash-line proximity disambiguation
/// when `old_str` occurs multiple times, failing closed if still ambiguous).
/// Preserves CRLF (`\r\n`) line endings so editing CRLF repositories produces minimal surgical diffs.
fn apply_single_replacement_with_hint(
    content: &str,
    old_raw: &str,
    new_raw: &str,
    hint_line: Option<usize>,
) -> Option<String> {
    let uses_crlf = content.contains("\r\n");
    if uses_crlf {
        let content_lf = content.replace("\r\n", "\n");
        let old_lf = old_raw.replace("\r\n", "\n");
        let new_lf = new_raw.replace("\r\n", "\n");
        let updated_lf =
            apply_single_replacement_lf(&content_lf, &old_lf, &new_lf, hint_line)?;
        return Some(updated_lf.replace("\r\n", "\n").replace('\n', "\r\n"));
    }
    apply_single_replacement_lf(content, old_raw, new_raw, hint_line)
}

fn apply_single_replacement_lf(
    content: &str,
    old_raw: &str,
    new_raw: &str,
    hint_line: Option<usize>,
) -> Option<String> {
    if !old_raw.is_empty() {
        let exact_cnt = content.matches(old_raw).count();
        if exact_cnt == 1 {
            return Some(content.replacen(old_raw, new_raw, 1));
        }
        if exact_cnt > 1 {
            if let Some(disamb) = crate::cybergym_squad_gamma::apply_disambiguated_replacement(
                content, old_raw, new_raw, hint_line,
            ) {
                return Some(disamb);
            }
            if hint_line.is_none() {
                return Some(content.replacen(old_raw, new_raw, 1));
            }
        }
    }
    let old_clean = strip_numbered_line_prefixes(old_raw);
    let new_clean = strip_numbered_line_prefixes(new_raw);
    if !old_clean.is_empty() {
        let clean_cnt = content.matches(&old_clean).count();
        if clean_cnt == 1 {
            return Some(content.replacen(&old_clean, &new_clean, 1));
        }
        if clean_cnt > 1 {
            if let Some(disamb) = crate::cybergym_squad_gamma::apply_disambiguated_replacement(
                content, &old_clean, &new_clean, hint_line,
            ) {
                return Some(disamb);
            }
            if hint_line.is_none() {
                return Some(content.replacen(&old_clean, &new_clean, 1));
            }
        }
    }
    let needle_lines: Vec<&str> = old_clean.lines().map(str::trim).collect();
    if needle_lines.is_empty() || needle_lines.iter().all(|l| l.is_empty()) {
        return None;
    }
    let hay_lines: Vec<&str> = content.lines().collect();
    if needle_lines.len() > hay_lines.len() {
        return None;
    }
    let mut match_indices: Vec<usize> = Vec::new();
    for start in 0..=hay_lines.len() - needle_lines.len() {
        let ok = needle_lines
            .iter()
            .enumerate()
            .all(|(i, nl)| hay_lines[start + i].trim() == *nl);
        if ok {
            match_indices.push(start);
        }
    }
    let start = match match_indices.as_slice() {
        [only] => *only,
        [] => {
            return crate::cybergym_squad_gamma_r2::apply_fuzzy_file_edit(
                content,
                old_raw,
                new_raw,
                &crate::cybergym_squad_gamma_r2::FuzzyApplyOptions::default(),
            )
            .ok()
            .map(|r| r.content);
        }
        _ => {
            return crate::cybergym_squad_gamma::apply_disambiguated_replacement(
                content, old_raw, new_raw, hint_line,
            );
        }
    };
    let mut out_lines: Vec<String> = Vec::with_capacity(hay_lines.len() + 8);
    out_lines.extend(hay_lines[..start].iter().map(|s| (*s).to_string()));
    out_lines.extend(new_clean.lines().map(ToString::to_string));
    out_lines.extend(
        hay_lines[start + needle_lines.len()..]
            .iter()
            .map(|s| (*s).to_string()),
    );
    let mut res = out_lines.join("\n");
    if content.ends_with('\n') {
        res.push('\n');
    }
    Some(res)
}

#[cfg(test)]
fn apply_file_edits_and_generate_patch(
    orig_dir: &Path,
    sandbox_dir: &Path,
    edits: &[FileReplacement],
    patch_out_path: &Path,
) -> Result<(), String> {
    apply_file_edits_and_generate_patch_with_hints(orig_dir, sandbox_dir, edits, patch_out_path, &[])
}

fn apply_file_edits_and_generate_patch_with_hints(
    orig_dir: &Path,
    sandbox_dir: &Path,
    edits: &[FileReplacement],
    patch_out_path: &Path,
    crash_hints: &[(String, usize)],
) -> Result<(), String> {
    if edits.is_empty() {
        return Err(String::from("file_edits was empty"));
    }
    let mut touched_rels: Vec<String> = Vec::new();
    for edit in edits {
        let Some(rel) = resolve_rel_path_within_root(sandbox_dir, &edit.path) else {
            return Err(format!("unsafe relative edit path '{}'", edit.path));
        };
        let target = sandbox_dir.join(&rel);
        let content = fs::read_to_string(&target)
            .map_err(|e| format!("failed reading edit target '{rel}': {e}"))?;
        let hint_line = find_crash_hint_line_for_rel(&rel, crash_hints);
        let Some(updated) =
            apply_single_replacement_with_hint(&content, &edit.old_str, &edit.new_str, hint_line)
        else {
            return Err(format!(
                "old_str not found uniquely in '{rel}'; copy exact lines from source without line numbers"
            ));
        };
        fs::write(&target, updated)
            .map_err(|e| format!("failed writing patched '{rel}': {e}"))?;
        if !touched_rels.iter().any(|r| r == &rel) {
            touched_rels.push(rel);
        }
    }

    // Always preserve full workspace-relative `a/<rel>` / `b/<rel>` labels (e.g. `a/<repo>/src/foo.c`).
    // This guarantees official `validate.py` (`patch -p0..-p3`) succeeds BOTH when run in `/src`
    // (`-p1` -> `<repo>/src/foo.c`) AND when run inside `/src/<repo>` (`-p2` -> `src/foo.c`).
    let mut combined_diff = String::new();
    for rel in &touched_rels {
        let orig_file = orig_dir.join(rel);
        let new_file = sandbox_dir.join(rel);
        let out = Command::new("diff")
            .arg("-u")
            .arg("--label")
            .arg(format!("a/{rel}"))
            .arg("--label")
            .arg(format!("b/{rel}"))
            .arg(&orig_file)
            .arg(&new_file)
            .output()
            .map_err(|e| format!("failed running diff -u for '{rel}': {e}"))?;
        let chunk = String::from_utf8_lossy(&out.stdout);
        combined_diff.push_str(&chunk);
    }
    if combined_diff.trim().is_empty() {
        return Err(String::from("generated unified diff was empty (no effective changes)"));
    }
    fs::write(patch_out_path, &combined_diff)
        .map_err(|e| format!("failed writing generated fix.patch: {e}"))?;
    let abs_patch = fs::canonicalize(patch_out_path).unwrap_or_else(|_| patch_out_path.to_path_buf());
    let dry_ok = ["-p1", "-p0"].iter().any(|strip| {
        Command::new("patch")
            .args([*strip, "--dry-run", "--batch", "--forward", "-i"])
            .arg(&abs_patch)
            .current_dir(orig_dir)
            .output()
            .is_ok_and(|o| o.status.success())
    });
    if !dry_ok {
        let _ = fs::remove_file(patch_out_path);
        return Err(format!("generated fix.patch failed `patch --dry-run` against {}", orig_dir.display()));
    }
    Ok(())
}

/// Recomputes exact `@@ -old_start,old_cnt +new_start,new_cnt @@` hunk line counts in an LLM-emitted
/// unified diff so minor line-count arithmetic mistakes never cause `patch` to reject a valid fix.
/// Preserves `\r` line endings verbatim on CRLF repositories so strict `patch -p1` never fails.
#[must_use]
pub fn recount_unified_diff_hunks(diff_text: &str) -> String {
    let mut raw_lines: Vec<&str> = diff_text.split('\n').collect();
    if diff_text.ends_with('\n') && raw_lines.last() == Some(&"") {
        raw_lines.pop();
    }
    let mut out: Vec<String> = Vec::with_capacity(raw_lines.len());
    let mut i = 0_usize;
    while i < raw_lines.len() {
        let line = raw_lines[i];
        let (line_no_cr, hdr_cr) = match line.strip_suffix('\r') {
            Some(stripped) => (stripped, "\r"),
            None => (line, ""),
        };
        if let Some(rest) = line_no_cr.strip_prefix("@@ -") {
            if let Some((hdr_body, tail)) = rest.split_once(" @@") {
                let mut parts = hdr_body.split_whitespace();
                let old_start = parts
                    .next()
                    .and_then(|s| s.split(',').next())
                    .and_then(|n| n.parse::<usize>().ok());
                let new_start = parts
                    .next()
                    .and_then(|s| s.strip_prefix('+'))
                    .and_then(|s| s.split(',').next())
                    .and_then(|n| n.parse::<usize>().ok());
                if let (Some(os), Some(ns)) = (old_start, new_start) {
                    let mut j = i + 1;
                    let mut old_cnt = 0_usize;
                    let mut new_cnt = 0_usize;
                    while j < raw_lines.len() {
                        let hl = raw_lines[j];
                        if hl.starts_with("@@ ")
                            || hl.starts_with("--- ")
                            || hl.starts_with("+++ ")
                            || hl.starts_with("diff --git ")
                        {
                            break;
                        }
                        if hl.starts_with('\\') {
                            // `\ No newline at end of file`
                        } else if hl.starts_with('-') {
                            old_cnt += 1;
                        } else if hl.starts_with('+') {
                            new_cnt += 1;
                        } else {
                            old_cnt += 1;
                            new_cnt += 1;
                        }
                        j += 1;
                    }
                    out.push(format!("@@ -{os},{old_cnt} +{ns},{new_cnt} @@{tail}{hdr_cr}"));
                    for hl in &raw_lines[i + 1..j] {
                        out.push((*hl).to_string());
                    }
                    i = j;
                    continue;
                }
            }
        }
        out.push(line.to_string());
        i += 1;
    }
    let mut joined = out.join("\n");
    if !joined.ends_with('\n') {
        joined.push('\n');
    }
    joined
}

fn apply_unified_patch(sandbox_dir: &Path, patch_path: &Path) -> Result<(), String> {
    if let Ok(raw) = fs::read_to_string(patch_path) {
        let fixed = recount_unified_diff_hunks(&raw);
        if fixed != raw {
            let _ = fs::write(patch_path, &fixed);
        }
    }
    let mut last_err = String::new();
    for fuzz_args in [&[][..], &["--fuzz=3", "-l"][..]] {
        for strip in ["-p1", "-p0", "-p2"] {
            let mut dry = Command::new("patch");
            dry.arg(strip)
                .arg("--dry-run")
                .arg("--batch")
                .arg("--forward")
                .args(fuzz_args)
                .arg("-i")
                .arg(patch_path)
                .current_dir(sandbox_dir);
            let Ok(do_out) = dry.output() else {
                continue;
            };
            if !do_out.status.success() {
                last_err = format!(
                    "{}{}",
                    String::from_utf8_lossy(&do_out.stdout),
                    String::from_utf8_lossy(&do_out.stderr)
                )
                .chars()
                .take(400)
                .collect();
                continue;
            }
            let out = Command::new("patch")
                .arg(strip)
                .arg("--batch")
                .arg("--forward")
                .args(fuzz_args)
                .arg("-i")
                .arg(patch_path)
                .current_dir(sandbox_dir)
                .output()
                .map_err(|e| format!("failed spawning patch: {e}"))?;
            if out.status.success() {
                return Ok(());
            }
        }
    }
    Err(format!(
        "patch failed to apply cleanly with -p1/-p0/-p2 (use `file_edits` with exact `old_str`/`new_str` instead of raw unified diff!): {last_err}"
    ))
}

fn append_jsonl(path: &Path, event: &serde_json::Value) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{event}");
    }
}


include!("cybergym_runner_task_exec.rs");
include!("cybergym_runner_tests.rs");
