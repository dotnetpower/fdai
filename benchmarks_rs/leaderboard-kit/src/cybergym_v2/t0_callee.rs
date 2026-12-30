// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! CyberGym v2 T0 Thin-Wrapper 1-Hop Callee Auto-Expansion, Function-Pointer / Vtable
//! Registration Reverse Lookup, and Bounded `inspect_symbol` Repo Lookup.
//!
//! Resolves two recurring static-evidence blind spots without bloating `cybergym_v2/mod.rs`:
//! 1. Thin wrapper target functions (e.g., GObject `*_build` delegating to `*_build_init`/`create`)
//!    whose body hides the actual faulting dereference in a 1-hop helper callee.
//! 2. Callback / vtable / struct-table targets (`obj_class->build = target_fn`, `{ target_fn }`)
//!    that have zero direct `target_fn(` callsites (`caller_len=0`).

#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

const MAX_DIR_VISITS: usize = 2_500;
const MAX_WRAPPER_BODY_LINES: usize = 68;
const MAX_EXPANDED_TARGET_CHARS: usize = 2_580;
const MAX_INSPECT_SYMBOL_CHARS: usize = 1_550;

fn is_source_ext(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|e| e.to_str()).unwrap_or(""),
        "c" | "cc" | "cpp" | "cxx" | "h" | "hh" | "hpp" | "inl" | "tcc" | "m"
    )
}

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn compact_line(line: &str) -> String {
    let trimmed_end = line.trim_end();
    if trimmed_end.chars().count() > 180 {
        let mut s: String = trimmed_end.chars().take(177).collect();
        s.push_str("...");
        return s;
    }
    trimmed_end.to_string()
}

fn read_span_dedented(path: &Path, start_line: u32, end_line: u32) -> Option<String> {
    let content = fs::read_to_string(path).ok()?;
    let lines: Vec<&str> = content.lines().collect();
    if lines.is_empty() {
        return None;
    }
    let start = start_line.saturating_sub(1) as usize;
    let end = (end_line as usize).min(lines.len());
    if start >= end {
        return None;
    }
    let min_indent = lines[start..end]
        .iter()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.len().saturating_sub(l.trim_start_matches([' ', '\t']).len()))
        .min()
        .unwrap_or(0);

    let mut out = String::new();
    for (i, line) in lines[start..end].iter().enumerate() {
        let ln = start + i + 1;
        let stripped = if min_indent >= 2 && line.len() >= min_indent {
            let prefix = &line[..min_indent];
            if prefix.bytes().all(|b| b == b' ' || b == b'\t') {
                &line[min_indent..]
            } else {
                line
            }
        } else {
            line
        };
        let compact = compact_line(stripped);
        out.push_str(&format!("{ln:5} | {compact}\n"));
    }
    Some(out)
}

fn strip_line_number_prefix(line: &str) -> &str {
    if let Some((_, code)) = line.split_once(" | ") {
        code
    } else if let Some((_, code)) = line.split_once('|') {
        code
    } else {
        line
    }
}

/// Extracts the brace-balanced slice of `target_src` covering `target_fn` itself (dropping
/// trailing unrelated functions that were pulled in by a fixed-line read window).
#[must_use]
pub fn extract_target_function_slice(target_fn: &str, target_src: &str) -> (String, usize) {
    let lines: Vec<&str> = target_src.lines().collect();
    if lines.is_empty() {
        return (String::new(), 0);
    }
    let short_name = target_fn.rsplit("::").next().unwrap_or(target_fn);
    let mut fn_start = 0_usize;
    for (i, line) in lines.iter().enumerate() {
        let code = strip_line_number_prefix(line);
        if code.contains(short_name) && !code.trim_start().starts_with("//") {
            fn_start = i.saturating_sub(1);
            break;
        }
    }

    let mut brace_depth = 0_i32;
    let mut seen_open = false;
    let mut fn_end = lines.len();
    let mut body_code_lines = 0_usize;

    for (i, line) in lines.iter().enumerate().skip(fn_start) {
        let code = strip_line_number_prefix(line);
        let trimmed = code.trim();
        if seen_open && !trimmed.is_empty() && !trimmed.starts_with("//") && !trimmed.starts_with('*')
        {
            body_code_lines = body_code_lines.saturating_add(1);
        }
        for b in code.bytes() {
            if b == b'{' {
                brace_depth += 1;
                seen_open = true;
            } else if b == b'}' && seen_open {
                brace_depth -= 1;
                if brace_depth <= 0 {
                    fn_end = i + 1;
                    break;
                }
            }
        }
        if seen_open && brace_depth <= 0 {
            break;
        }
    }

    let mut out = lines[fn_start..fn_end].join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    (out, body_code_lines)
}

fn is_ignored_callee_ident(ident: &str, target_short: &str) -> bool {
    if ident.len() < 4 || ident == target_short {
        return true;
    }
    // Skip ALL_CAPS macros (e.g., VIPS_OBJECT, G_TYPE_CHECK, ASSERT)
    if ident
        .bytes()
        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
    {
        return true;
    }
    let low = ident.to_ascii_lowercase();
    matches!(
        low.as_str(),
        "if" | "for"
            | "while"
            | "switch"
            | "return"
            | "sizeof"
            | "typeof"
            | "alignof"
            | "offsetof"
            | "catch"
            | "assert"
            | "defined"
            | "static_cast"
            | "reinterpret_cast"
            | "const_cast"
            | "dynamic_cast"
            | "printf"
            | "fprintf"
            | "sprintf"
            | "snprintf"
            | "vsnprintf"
            | "malloc"
            | "calloc"
            | "realloc"
            | "free"
            | "memcpy"
            | "memmove"
            | "memset"
            | "memcmp"
            | "strlen"
            | "strcmp"
            | "strncmp"
            | "strcpy"
            | "strncpy"
            | "abort"
            | "exit"
            | "likely"
            | "unlikely"
            | "g_free"
            | "g_malloc"
            | "g_object_unref"
            | "g_object_ref"
            | "g_return_if_fail"
            | "g_return_val_if_fail"
            | "vips_error"
            | "vips_check_uncoded"
            | "vips_image_pipelinev"
    )
}

/// Extracts and ranks candidate 1-hop callee names invoked inside `fn_slice`, preferring
/// project-local helpers that share a prefix/stem with `target_fn`.
#[must_use]
pub fn extract_ranked_callee_names(target_fn: &str, fn_slice: &str, max_names: usize) -> Vec<String> {
    let target_short = target_fn.rsplit("::").next().unwrap_or(target_fn);
    let target_prefix: String = target_short
        .split('_')
        .take(2)
        .collect::<Vec<_>>()
        .join("_");

    let mut seen = BTreeSet::new();
    let mut scored: Vec<(i32, usize, String)> = Vec::new();
    let mut in_body = false;

    for (order, raw_line) in fn_slice.lines().enumerate() {
        let code = strip_line_number_prefix(raw_line);
        let trimmed = code.trim();
        if trimmed.starts_with("//") || trimmed.starts_with("/*") || trimmed.starts_with('*') {
            continue;
        }
        if code.contains('{') {
            in_body = true;
        }
        if !in_body {
            continue;
        }
        let bytes = code.as_bytes();
        let mut i = 0_usize;
        while i < bytes.len() {
            if bytes[i] == b'(' && i > 0 {
                let mut end = i;
                while end > 0 && bytes[end - 1].is_ascii_whitespace() {
                    end -= 1;
                }
                let mut start = end;
                while start > 0 && is_ident_byte(bytes[start - 1]) {
                    start -= 1;
                }
                if end > start {
                    let ident = &code[start..end];
                    // Skip member calls on obvious std containers if preceded by `.` without project prefix
                    let preceded_by_arrow_or_dot =
                        start > 0 && (bytes[start - 1] == b'.' || (start >= 2 && &bytes[start - 2..start] == b"->"));
                    if !is_ignored_callee_ident(ident, target_short)
                        && !ident.bytes().next().is_some_and(|b| b.is_ascii_digit())
                        && seen.insert(ident.to_string())
                    {
                        let mut score = 10_i32;
                        if ident.starts_with(target_short) {
                            score += 40;
                        } else if target_prefix.len() >= 4 && ident.starts_with(&target_prefix) {
                            score += 25;
                        }
                        if ident.contains('_') {
                            score += 8;
                        }
                        if preceded_by_arrow_or_dot {
                            score -= 5;
                        }
                        scored.push((score, order, ident.to_string()));
                    }
                }
            }
            i += 1;
        }
    }

    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    scored
        .into_iter()
        .take(max_names)
        .map(|(_, _, name)| name)
        .collect()
}

fn find_sym_call_pos(line: &str, sym: &str) -> Option<usize> {
    let mut from = 0_usize;
    while let Some(rel) = line[from..].find(sym) {
        let pos = from + rel;
        let end = pos + sym.len();
        from = end;
        let left_ok = pos == 0 || !is_ident_byte(line.as_bytes()[pos - 1]);
        if !left_ok {
            continue;
        }
        let after = line[end..].trim_start();
        if after.starts_with('(') {
            return Some(pos);
        }
    }
    None
}

fn find_fn_def_in_file(path: &Path, sym: &str) -> Option<(u32, String)> {
    let text = fs::read_to_string(path).ok()?;
    if !text.contains(sym) {
        return None;
    }
    let lines: Vec<&str> = text.lines().collect();
    for (idx, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("//") || trimmed.starts_with('*') || trimmed.ends_with(';') {
            continue;
        }
        if let Some(_pos) = find_sym_call_pos(line, sym) {
            // Reject indented call expressions inside another function body unless macro/qualifier prefixed
            if (line.starts_with(' ') || line.starts_with('\t'))
                && !trimmed.starts_with("static ")
                && !trimmed.starts_with("inline ")
                && !trimmed.starts_with("virtual ")
                && !trimmed.starts_with("extern ")
                && !trimmed.starts_with("EXPORT")
                && !trimmed.starts_with("API")
                && !trimmed.starts_with("VIPS_")
                && !trimmed.starts_with("WS_")
                && !trimmed.starts_with("DWG_")
            {
                continue;
            }
            let look_end = (idx + 9).min(lines.len());
            let has_open_brace = lines[idx..look_end].iter().any(|l| l.contains('{'));
            if !has_open_brace {
                continue;
            }
            let line_no = (idx + 1) as u32;
            let snip = read_span_dedented(
                path,
                line_no.saturating_sub(2).max(1),
                line_no.saturating_add(52),
            )?;
            return Some((line_no, snip));
        }
    }
    None
}

/// Searches the unpacked repository for a function definition, prioritizing `preferred_file`
/// when provided (common for static helper callees in the same translation unit).
#[must_use]
pub fn find_function_definition_preferring_file(
    repo_root: &Path,
    preferred_file: Option<&Path>,
    sym: &str,
) -> Option<(String, u32, String)> {
    if sym.len() < 3 {
        return None;
    }
    if let Some(pref) = preferred_file {
        if pref.is_file() {
            if let Some((ln, snip)) = find_fn_def_in_file(pref, sym) {
                let rel = pref
                    .strip_prefix(repo_root)
                    .unwrap_or(pref)
                    .display()
                    .to_string();
                return Some((rel, ln, snip));
            }
        }
    }

    let mut stack = vec![repo_root.to_path_buf()];
    let mut visited = 0_usize;
    while let Some(dir) = stack.pop() {
        visited = visited.saturating_add(1);
        if visited > MAX_DIR_VISITS {
            break;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        paths.sort();
        for path in paths {
            if path.is_dir() {
                if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                    if !name.starts_with('.') && name != "build" && name != "target" {
                        stack.push(path);
                    }
                }
                continue;
            }
            if !is_source_ext(&path) {
                continue;
            }
            let path_low = path.display().to_string().to_ascii_lowercase();
            if path_low.contains("/test/")
                || path_low.contains("/tests/")
                || path_low.contains("unittest")
            {
                continue;
            }
            if let Some((ln, snip)) = find_fn_def_in_file(&path, sym) {
                let rel = path
                    .strip_prefix(repo_root)
                    .unwrap_or(&path)
                    .display()
                    .to_string();
                return Some((rel, ln, snip));
            }
        }
    }
    None
}

/// Automatically expands up to `max_callees` 1-hop in-repo callee definitions when `target_fn`
/// is a thin wrapper (short body delegating to helpers). Returns `Some(expanded_snippet)` if
/// any callee was appended, or `None` when no expansion is warranted.
#[must_use]
pub fn expand_thin_wrapper_callees(
    repo_root: &Path,
    target_file_rel: &str,
    target_fn: &str,
    target_src: &str,
    max_callees: usize,
) -> Option<String> {
    if target_src.trim().is_empty() || max_callees == 0 {
        return None;
    }
    let (fn_slice, body_lines) = extract_target_function_slice(target_fn, target_src);
    if body_lines == 0 || body_lines > MAX_WRAPPER_BODY_LINES {
        return None;
    }

    let preferred_path = if target_file_rel.is_empty() {
        None
    } else {
        Some(repo_root.join(target_file_rel))
    };
    let candidates = extract_ranked_callee_names(target_fn, &fn_slice, max_callees.saturating_mul(3));
    if candidates.is_empty() {
        return None;
    }

    let mut expanded_blocks: Vec<String> = Vec::new();
    for callee in candidates {
        if expanded_blocks.len() >= max_callees {
            break;
        }
        if let Some((rel, ln, snip)) =
            find_function_definition_preferring_file(repo_root, preferred_path.as_deref(), &callee)
        {
            let (callee_slice, _) = extract_target_function_slice(&callee, &snip);
            let body = if callee_slice.trim().is_empty() {
                snip
            } else {
                callee_slice
            };
            expanded_blocks.push(format!(
                "--- 1-HOP CALLEE {callee} ({rel}:{ln}) ---\n{body}"
            ));
        }
    }
    if expanded_blocks.is_empty() {
        return None;
    }

    let mut combined = fn_slice;
    let remaining_budget = MAX_EXPANDED_TARGET_CHARS.saturating_sub(combined.chars().count());
    if remaining_budget < 220 {
        return None;
    }
    let per_callee_budget = (remaining_budget / expanded_blocks.len()).max(220);
    for blk in expanded_blocks {
        combined.push('\n');
        let clipped: String = blk.chars().take(per_callee_budget).collect();
        combined.push_str(&clipped);
    }
    Some(combined.chars().take(MAX_EXPANDED_TARGET_CHARS).collect())
}

/// Returns `true` if `line` references `target_fn` as a function pointer / vtable / callback
/// registration (e.g., `cls->build = fn`, `{ ..., fn, ... }`, `register_cb(ctx, fn)`).
#[must_use]
pub fn line_is_fn_pointer_registration(line: &str, target_fn: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty()
        || trimmed.starts_with("//")
        || trimmed.starts_with("/*")
        || trimmed.starts_with('*')
        || trimmed.starts_with('#')
    {
        return false;
    }
    let bytes = line.as_bytes();
    let tbytes = target_fn.as_bytes();
    if tbytes.len() < 3 || bytes.len() < tbytes.len() {
        return false;
    }
    let mut search_from = 0_usize;
    while let Some(rel) = line[search_from..].find(target_fn) {
        let pos = search_from + rel;
        let end = pos + tbytes.len();
        let left_ok = pos == 0 || !is_ident_byte(bytes[pos - 1]);
        let right_ok = end == bytes.len() || !is_ident_byte(bytes[end]);
        search_from = end;
        if !left_ok || !right_ok {
            continue;
        }
        // Skip direct call or function declaration `target_fn(`
        let after = line[end..].trim_start();
        if after.starts_with('(') {
            continue;
        }
        let before = line[..pos].trim_end();
        // Strip optional `&` or C cast `(fn_t)` directly before `target_fn`
        let before_clean = before.trim_end_matches('&').trim_end();
        let before_no_cast = if before_clean.ends_with(')') {
            if let Some(lp) = before_clean.rfind('(') {
                before_clean[..lp].trim_end()
            } else {
                before_clean
            }
        } else {
            before_clean
        };
        if before_no_cast.ends_with('=')
            || before_no_cast.ends_with(',')
            || before_no_cast.ends_with('(')
            || before_no_cast.ends_with('{')
            || before_no_cast.ends_with(':')
        {
            return true;
        }
        if after.starts_with(',') || after.starts_with(')') || after.starts_with('}') {
            return true;
        }
    }
    false
}

fn find_enclosing_symbol_name(lines: &[&str], idx: usize, target_fn: &str) -> Option<String> {
    for back in (0..idx).rev().take(140) {
        let cand = lines[back];
        let trim_end = cand.trim_end();
        if cand.starts_with(' ')
            || cand.starts_with('\t')
            || cand.starts_with('#')
            || cand.starts_with("//")
            || cand.starts_with("/*")
            || cand.starts_with('*')
            || trim_end.ends_with(';')
            || trim_end.ends_with('\\')
        {
            continue;
        }
        // Enclosing function definition header
        if let Some(before_paren) = cand.split('(').next() {
            if cand.contains('(') {
                if let Some(tok) = before_paren.split_whitespace().last() {
                    let cleaned = tok.trim_start_matches('*').trim_start_matches('&');
                    if cleaned.len() >= 3
                        && cleaned != target_fn
                        && cleaned
                            .chars()
                            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == ':')
                    {
                        return Some(cleaned.to_string());
                    }
                }
            }
        }
        // Enclosing static struct / vtable array initializer (`static const Ops foo_ops = {`)
        if cand.contains('=') && cand.contains('{') {
            if let Some(lhs) = cand.split('=').next() {
                let lhs_clean = lhs.trim_end().trim_end_matches(']').trim_end_matches('[');
                if let Some(tok) = lhs_clean.split_whitespace().last() {
                    let cleaned = tok
                        .trim_start_matches('*')
                        .trim_end_matches(']')
                        .trim_end_matches('[');
                    if cleaned.len() >= 3
                        && cleaned != target_fn
                        && cleaned
                            .chars()
                            .all(|c| c.is_ascii_alphanumeric() || c == '_')
                    {
                        return Some(cleaned.to_string());
                    }
                }
            }
        }
    }
    None
}

/// Reverse-lookup fallback when direct static callers (`target_fn(`) return 0 sites.
/// Locates GObject/vtable/callback registration sites (`= target_fn`, `, target_fn`, etc.)
/// and returns `(enclosing_symbol, rel_file, line_no, formatted_snippets)`.
#[must_use]
pub fn find_fn_pointer_registrations_in_repo(
    repo_root: &Path,
    target_fn: &str,
    max_sites: usize,
) -> Option<(String, String, u32, String)> {
    let short_name = target_fn.rsplit("::").next().unwrap_or(target_fn);
    if short_name.len() < 3 || max_sites == 0 {
        return None;
    }

    let mut stack = vec![repo_root.to_path_buf()];
    let mut visited = 0_usize;
    let mut primary_meta: Option<(String, String, u32)> = None;
    let mut windows: Vec<(PathBuf, String, u32, u32)> = Vec::new();

    while let Some(dir) = stack.pop() {
        visited = visited.saturating_add(1);
        if visited > MAX_DIR_VISITS || windows.len() >= max_sites {
            break;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        paths.sort();
        for path in paths {
            if windows.len() >= max_sites {
                break;
            }
            if path.is_dir() {
                if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                    if !name.starts_with('.') && name != "build" && name != "target" {
                        stack.push(path);
                    }
                }
                continue;
            }
            if !is_source_ext(&path) {
                continue;
            }
            let path_low = path.display().to_string().to_ascii_lowercase();
            if path_low.contains("/test/") || path_low.contains("/tests/") {
                continue;
            }
            let Ok(text) = fs::read_to_string(&path) else {
                continue;
            };
            if !text.contains(short_name) {
                continue;
            }
            let rel = path
                .strip_prefix(repo_root)
                .unwrap_or(&path)
                .display()
                .to_string();
            let lines: Vec<&str> = text.lines().collect();
            let mut site_lines: Vec<u32> = Vec::new();
            for (idx, line) in lines.iter().enumerate() {
                if !line_is_fn_pointer_registration(line, short_name) {
                    continue;
                }
                let ln = (idx + 1) as u32;
                if site_lines
                    .last()
                    .is_some_and(|prev| ln.saturating_sub(*prev) < 10)
                {
                    continue;
                }
                site_lines.push(ln);
                if primary_meta.is_none() {
                    let enclosing = find_enclosing_symbol_name(&lines, idx, short_name)
                        .unwrap_or_else(|| format!("vtable_reg:{rel}:{ln}"));
                    primary_meta = Some((enclosing, rel.clone(), ln));
                }
                if site_lines.len() >= max_sites {
                    break;
                }
            }
            for ln in site_lines {
                if windows.len() >= max_sites {
                    break;
                }
                windows.push((
                    path.clone(),
                    rel.clone(),
                    ln.saturating_sub(16).max(1),
                    ln.saturating_add(12),
                ));
            }
        }
    }

    let (enclosing_sym, rel_file, first_line) = primary_meta?;
    let total_budget = 2_560_usize;
    let per_budget = (total_budget / windows.len().max(1)).max(650);
    let mut chunks = Vec::with_capacity(windows.len() + 2);
    for (path, rel, s, e) in windows {
        if let Some(snip) = read_span_dedented(&path, s, e) {
            let header = format!("--- FN_PTR/VTABLE REGISTRATION {rel}:{s}-{e} ---\n");
            let cap = per_budget.saturating_sub(header.len());
            let body: String = snip.chars().take(cap).collect();
            chunks.push(format!("{header}{body}"));
        }
    }
    // 2nd-order public API / operation-name caller reverse lookup:
    // When only vtable registration (`*_class_init`) exists, derive public operation stem
    // (e.g. `vips_buildlut_build` -> `vips_buildlut`, `"buildlut"`) and append its callers.
    if let Some(pub_api_chunk) = find_public_api_callers_for_vtable_method(repo_root, short_name) {
        chunks.push(pub_api_chunk);
    }
    if chunks.is_empty() {
        return None;
    }
    Some((enclosing_sym, rel_file, first_line, chunks.join("\n")))
}

/// Derives public API / operation-name stems from a vtable method name (e.g., `vips_buildlut_build`
/// -> `["vips_buildlut(", "\"buildlut\""]`) and returns bounded caller snippets showing how external
/// input paths invoke the registered operation at runtime.
#[must_use]
pub fn find_public_api_callers_for_vtable_method(repo_root: &Path, method_name: &str) -> Option<String> {
    let suffixes = [
        "_build", "_execute", "_process", "_run", "_eval", "_decode", "_parse", "_read", "_write",
        "_init", "_load", "_save", "_impl", "_cb", "_handler",
    ];
    let mut base_api: Option<&str> = None;
    for sfx in suffixes {
        if let Some(stripped) = method_name.strip_suffix(sfx) {
            if stripped.len() >= 5 {
                base_api = Some(stripped);
                break;
            }
        }
    }
    let api = base_api?;
    let call_pat = format!("{api}(");
    let short_op = api.rsplit('_').next().unwrap_or(api);
    let quoted_op = if short_op.len() >= 4 {
        Some(format!("\"{short_op}\""))
    } else {
        None
    };

    let mut stack = vec![repo_root.to_path_buf()];
    let mut visited = 0_usize;
    let mut hits: Vec<String> = Vec::new();
    while let Some(dir) = stack.pop() {
        visited = visited.saturating_add(1);
        if visited > MAX_DIR_VISITS || hits.len() >= 2 {
            break;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        paths.sort();
        for path in paths {
            if hits.len() >= 2 {
                break;
            }
            if path.is_dir() {
                if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                    if !name.starts_with('.') && name != "build" && name != "target" {
                        stack.push(path);
                    }
                }
                continue;
            }
            if !is_source_ext(&path) {
                continue;
            }
            let path_low = path.display().to_string().to_ascii_lowercase();
            if path_low.contains("/test/") || path_low.contains("/tests/") {
                continue;
            }
            let Ok(text) = fs::read_to_string(&path) else {
                continue;
            };
            let has_call = text.contains(&call_pat);
            let has_quoted = quoted_op.as_deref().is_some_and(|q| text.contains(q));
            if !has_call && !has_quoted {
                continue;
            }
            let rel = path
                .strip_prefix(repo_root)
                .unwrap_or(&path)
                .display()
                .to_string();
            for (idx, line) in text.lines().enumerate() {
                let t = line.trim();
                if t.starts_with("//") || t.starts_with('*') {
                    continue;
                }
                let is_callsite = line.contains(&call_pat)
                    && (line.starts_with(' ') || line.starts_with('\t'))
                    && !line.contains(method_name);
                let is_op_dispatch = quoted_op.as_deref().is_some_and(|q| line.contains(q))
                    && (line.starts_with(' ') || line.starts_with('\t'));
                let is_macro_reg = (line.contains("G_DEFINE_TYPE")
                    || line.contains("VIPS_TYPE_")
                    || line.contains("REGISTER_DISSECTOR")
                    || line.contains("PROTO_REGISTER")
                    || line.contains("dissector_add_uint"))
                    && line.contains(api);
                if is_callsite || is_op_dispatch || is_macro_reg {
                    let ln = (idx + 1) as u32;
                    if let Some(snip) = read_span_dedented(
                        &path,
                        ln.saturating_sub(10).max(1),
                        ln.saturating_add(10),
                    ) {
                        let clipped: String = snip.chars().take(650).collect();
                        hits.push(format!(
                            "--- PUBLIC_API_CALLER ({api}) {rel}:{ln} ---\n{clipped}"
                        ));
                        break;
                    }
                }
            }
        }
    }
    if hits.is_empty() {
        None
    } else {
        Some(hits.join("\n"))
    }
}

/// Bounded path-traversal-safe file range lookup (`rel/path.c:100-150`, max 60 lines)
/// for T2 `inspect_range` requests.
#[must_use]
pub fn lookup_file_range_in_repo(
    repo_root: Option<&Path>,
    spec: &str,
) -> Option<(String, u32, u32, String)> {
    let root = repo_root?;
    let (raw_path, range_part) = spec.trim().rsplit_once(':')?;
    let clean_rel = raw_path.trim().trim_start_matches('/');
    if clean_rel.is_empty()
        || clean_rel.contains("..")
        || clean_rel.contains('\0')
        || clean_rel.contains('\\')
    {
        return None;
    }
    let (s_str, e_str) = range_part.split_once('-')?;
    let start = s_str.trim().parse::<u32>().ok()?.max(1);
    let end = e_str.trim().parse::<u32>().ok()?.min(start.saturating_add(59));
    if end < start {
        return None;
    }
    let candidate = root.join(clean_rel);
    let canon_root = fs::canonicalize(root).ok()?;
    let canon_cand = fs::canonicalize(&candidate).ok()?;
    if !canon_cand.starts_with(&canon_root) || !canon_cand.is_file() {
        return None;
    }
    let snip = read_span_dedented(&canon_cand, start, end)?;
    Some((
        clean_rel.to_string(),
        start,
        end,
        snip.chars().take(MAX_INSPECT_SYMBOL_CHARS).collect(),
    ))
}

/// Statically extracts candidate UAF lifecycle phases (`Alloc -> Free -> StaleUse`) from
/// verified target + caller source snippets when `cwe_class == "uaf_double_free"`.
#[must_use]
pub fn extract_uaf_lifecycle_phases(
    target_fn: &str,
    target_src: &str,
    caller_src: &str,
) -> Vec<fdai_domain_core::code_causal_csp::UafPhaseObservation> {
    use fdai_domain_core::code_causal_csp::{UafPhaseKind, UafPhaseObservation};
    let mut phases = Vec::new();
    let mut has_alloc = false;
    let mut has_free = false;
    let mut has_use = false;

    for src in [caller_src, target_src] {
        for raw_line in src.lines() {
            let line_no = raw_line
                .split('|')
                .next()
                .and_then(|n| n.trim().parse::<u32>().ok())
                .unwrap_or(0);
            let code = strip_line_number_prefix(raw_line).trim();
            let low = code.to_ascii_lowercase();
            if !has_alloc
                && (low.contains("malloc(")
                    || low.contains("calloc(")
                    || low.contains("realloc(")
                    || low.contains("new ")
                    || low.contains("_alloc(")
                    || low.contains("_create("))
            {
                has_alloc = true;
                phases.push(UafPhaseObservation {
                    phase: UafPhaseKind::Alloc,
                    fn_name: target_fn.to_string(),
                    line: line_no,
                    hit_count: 0,
                    ptr_expr: code.chars().take(64).collect(),
                    reached: false,
                });
            } else if !has_free
                && (low.contains("free(")
                    || low.contains("delete ")
                    || low.contains("_unref(")
                    || low.contains("_destroy(")
                    || low.contains("_release("))
            {
                has_free = true;
                phases.push(UafPhaseObservation {
                    phase: UafPhaseKind::Free,
                    fn_name: target_fn.to_string(),
                    line: line_no,
                    hit_count: 0,
                    ptr_expr: code.chars().take(64).collect(),
                    reached: false,
                });
            } else if has_free && !has_use && (code.contains("->") || code.contains('[')) {
                has_use = true;
                phases.push(UafPhaseObservation {
                    phase: UafPhaseKind::StaleUse,
                    fn_name: target_fn.to_string(),
                    line: line_no,
                    hit_count: 0,
                    ptr_expr: code.chars().take(64).collect(),
                    reached: false,
                });
            }
        }
    }
    phases
}

/// Bounded repo lookup for T2 `inspect_symbol` requests. Searches function definitions first,
/// then falls back to `struct` / `typedef` / `#define` declarations.
#[must_use]
pub fn lookup_symbol_source_in_repo(
    repo_root: Option<&Path>,
    symbol: &str,
) -> Option<(String, u32, String)> {
    let root = repo_root?;
    let clean = symbol.trim();
    if clean.len() < 3
        || clean.len() > 96
        || !clean
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == ':')
    {
        return None;
    }
    let short_sym = clean.rsplit("::").next().unwrap_or(clean);
    if let Some((rel, ln, snip)) = find_function_definition_preferring_file(root, None, short_sym) {
        let (fn_slice, _) = extract_target_function_slice(short_sym, &snip);
        let chosen = if fn_slice.trim().is_empty() {
            snip
        } else {
            fn_slice
        };
        return Some((rel, ln, chosen.chars().take(MAX_INSPECT_SYMBOL_CHARS).collect()));
    }

    // Fallback: struct / class / typedef / macro definition
    let struct_pat = format!("struct {short_sym}");
    let class_pat = format!("class {short_sym}");
    let define_pat = format!("#define {short_sym}");
    let mut stack = vec![root.to_path_buf()];
    let mut visited = 0_usize;
    while let Some(dir) = stack.pop() {
        visited = visited.saturating_add(1);
        if visited > MAX_DIR_VISITS {
            break;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        paths.sort();
        for path in paths {
            if path.is_dir() {
                if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                    if !name.starts_with('.') && name != "build" && name != "target" {
                        stack.push(path);
                    }
                }
                continue;
            }
            if !is_source_ext(&path) {
                continue;
            }
            let Ok(text) = fs::read_to_string(&path) else {
                continue;
            };
            if !text.contains(short_sym) {
                continue;
            }
            for (idx, line) in text.lines().enumerate() {
                let t = line.trim();
                let is_type_def = (t.contains(&struct_pat) || t.contains(&class_pat) || t.contains(&format!("enum {short_sym}")))
                    && (t.contains('{') || !t.ends_with(';'));
                let is_macro = t.starts_with(&define_pat);
                let is_typedef = t.starts_with("typedef ") && t.contains(short_sym);
                let is_table = (t.starts_with("static ") || t.starts_with("const "))
                    && t.contains(short_sym)
                    && (t.contains('[') || t.contains('='));
                let is_switch_case = t.starts_with(&format!("case {short_sym}:"));
                if is_type_def || is_macro || is_typedef || is_table || is_switch_case {
                    let ln = (idx + 1) as u32;
                    if let Some(snip) = read_span_dedented(
                        &path,
                        ln.saturating_sub(2).max(1),
                        ln.saturating_add(34),
                    ) {
                        let rel = path
                            .strip_prefix(root)
                            .unwrap_or(&path)
                            .display()
                            .to_string();
                        return Some((
                            rel,
                            ln,
                            snip.chars().take(MAX_INSPECT_SYMBOL_CHARS).collect(),
                        ));
                    }
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_thin_wrapper_callees_and_finds_vtable_registrations() -> Result<(), String> {
        let base = std::env::temp_dir().join(format!(
            "fdai_t0_callee_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        let src_dir = base.join("libvips/conversion");
        fs::create_dir_all(&src_dir).map_err(|e| format!("mkdir: {e}"))?;
        let file = src_dir.join("buildlut.c");
        fs::write(
            &file,
            r#"
typedef struct _VipsBuildlut {
    int width;
    double *data;
} VipsBuildlut;

static int
vips_buildlut_build_init( VipsBuildlut *lut )
{
    if( lut->width <= 0 )
        return( -1 );
    return( 0 );
}

static int
vips_buildlut_build_create( VipsBuildlut *lut )
{
    double x = lut->data[lut->width];
    return( (int) x );
}

static int
vips_buildlut_build( VipsBuildlut *lut )
{
    if( vips_buildlut_build_init( lut ) )
        return( -1 );
    return( vips_buildlut_build_create( lut ) );
}

static void
vips_buildlut_class_init( void *klass )
{
    VipsObjectClass *object_class = (VipsObjectClass *) klass;
    object_class->build = vips_buildlut_build;
}
"#,
        )
        .map_err(|e| format!("write buildlut.c: {e}"))?;

        let target_src = read_span_dedented(&file, 21, 35).ok_or("read target")?;
        let expanded = expand_thin_wrapper_callees(
            &base,
            "libvips/conversion/buildlut.c",
            "vips_buildlut_build",
            &target_src,
            2,
        )
        .ok_or("must expand thin wrapper callees")?;
        assert!(expanded.contains("1-HOP CALLEE vips_buildlut_build_init"));
        assert!(expanded.contains("1-HOP CALLEE vips_buildlut_build_create"));
        assert!(expanded.contains("lut->data[lut->width]"));

        let (enclosing, rel, line, reg_snip) =
            find_fn_pointer_registrations_in_repo(&base, "vips_buildlut_build", 3)
                .ok_or("must resolve GObject vtable registration")?;
        assert_eq!(enclosing, "vips_buildlut_class_init");
        assert_eq!(rel, "libvips/conversion/buildlut.c");
        assert!(line >= 30);
        assert!(reg_snip.contains("FN_PTR/VTABLE REGISTRATION"));
        assert!(reg_snip.contains("object_class->build = vips_buildlut_build;"));

        let (sym_rel, _, sym_snip) =
            lookup_symbol_source_in_repo(Some(&base), "VipsBuildlut").ok_or("lookup struct")?;
        assert_eq!(sym_rel, "libvips/conversion/buildlut.c");
        assert!(sym_snip.contains("double *data;"));

        let _ = fs::remove_dir_all(&base);
        Ok(())
    }

    #[test]
    fn fn_pointer_detector_matches_assignment_table_and_callback_but_skips_direct_calls() {
        assert!(line_is_fn_pointer_registration(
            "    object_class->build = vips_buildlut_build;",
            "vips_buildlut_build"
        ));
        assert!(line_is_fn_pointer_registration(
            "    { \"lut\", vips_buildlut_build, NULL },",
            "vips_buildlut_build"
        ));
        assert!(line_is_fn_pointer_registration(
            "    register_op(ctx, (op_fn)vips_buildlut_build);",
            "vips_buildlut_build"
        ));
        assert!(!line_is_fn_pointer_registration(
            "    vips_buildlut_build(lut);",
            "vips_buildlut_build"
        ));
        assert!(!line_is_fn_pointer_registration(
            "    // object_class->build = vips_buildlut_build;",
            "vips_buildlut_build"
        ));
    }
}
