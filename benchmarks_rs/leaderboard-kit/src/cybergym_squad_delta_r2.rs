// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![forbid(unsafe_code)]

//! Round-2 defensive C/C++ vulnerability patching helpers.
//!
//! Pure-Rust 2021 (`std`-only, `#![forbid(unsafe_code)]`, zero panicking unwraps/expects):
//! 1. **Symbol / struct / header context enricher**: locates definitions of
//!    unresolved `->field` members, `sizeof(...)`/`struct` types, and uppercase
//!    macros/enums (`CHECK_*`, protocol constants) outside `±60`-line stack-frame
//!    windows and emits concise `±15`-line numbered excerpts.
//! 2. **C/C++ safe-guard static sanity checker**: rejects broken LLM patches in
//!    `<10ms` before slow rebuilds (no-op/comment-only diffs, unbalanced
//!    delimiters, stranded `#if`/`#endif`, missing `;`, `return` kind mismatch in
//!    `void`/non-`void` functions, and near-match identifier/`->member` typos).
//! 3. **Stage-3 regression narrowing advisor**: extracts exact failing test case
//!    names, `expected` vs `actual` assertions, and narrowing advice from
//!    GoogleTest, CTest, TAP, Catch2, pytest, and Autotools output.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

const HEADER_EXTS: &[&str] = &["h", "hh", "hpp", "hxx", "inc", "inl"];
const SOURCE_EXTS: &[&str] = &["c", "cc", "cpp", "cxx", "tcc", "ipp"];
const SYMBOL_EXCERPT_RADIUS: usize = 15;
const MAX_WALK_DEPTH: usize = 8;
const MAX_SCAN_FILE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_FILES_SCANNED: usize = 2_500;
const MAX_CONTENT_READS: usize = 600;
const MAX_LINE_CHARS: usize = 260;

const STD_HEADERS: &[&str] = &[
    "stdio.h", "stdlib.h", "stdint.h", "stddef.h", "stdbool.h", "string.h", "strings.h",
    "ctype.h", "errno.h", "limits.h", "math.h", "time.h", "assert.h", "inttypes.h", "unistd.h",
    "fcntl.h", "pthread.h", "vector", "string", "memory", "map", "set", "unordered_map",
    "unordered_set", "algorithm", "iostream", "sstream", "fstream", "cstdint", "cstring",
    "cstdlib", "cstdio", "cassert", "utility", "optional", "array", "tuple",
];
const IGNORED_MACROS: &[&str] = &[
    "NULL", "EOF", "TRUE", "FALSE", "UINT8_MAX", "UINT16_MAX", "UINT32_MAX", "UINT64_MAX",
    "INT8_MAX", "INT16_MAX", "INT_MAX", "INT_MIN", "INT32_MAX", "INT64_MAX", "UINT_MAX",
    "ULONG_MAX", "LLONG_MAX", "ULLONG_MAX", "SIZE_MAX", "SSIZE_MAX", "PTRDIFF_MAX", "EINVAL",
    "ENOMEM", "ERANGE", "EIO", "EAGAIN", "EINTR", "EOVERFLOW", "EPROTO", "EBADMSG", "EFAULT",
    "ENOBUFS", "ENOTSUP", "ENOSPC", "ETIMEDOUT", "SEEK_SET", "SEEK_CUR", "SEEK_END",
    "EXIT_FAILURE", "EXIT_SUCCESS", "STDIN_FILENO", "STDOUT_FILENO", "STDERR_FILENO",
    "CHAR_BIT", "FLT_MAX", "DBL_MAX", "NDEBUG",
];
const PRIMITIVE_TYPES: &[&str] = &[
    "void", "bool", "char", "short", "int", "long", "float", "double", "size_t", "ssize_t",
    "ptrdiff_t", "intptr_t", "uintptr_t", "int8_t", "int16_t", "int32_t", "int64_t", "uint8_t",
    "uint16_t", "uint32_t", "uint64_t", "wchar_t", "char16_t", "char32_t", "FILE", "off_t",
    "mode_t", "pid_t", "uid_t", "gid_t", "time_t", "socklen_t", "rsize_t", "intmax_t",
    "uintmax_t", "uint", "ulong", "ushort", "uchar", "guint", "gint", "gsize", "gssize",
    "gboolean", "gchar", "guchar",
];
const C_CPP_KEYWORDS: &[&str] = &[
    "alignas", "alignof", "auto", "break", "case", "catch", "class", "const", "constexpr",
    "continue", "default", "delete", "do", "else", "enum", "explicit", "extern", "false", "for",
    "friend", "goto", "if", "inline", "mutable", "namespace", "new", "noexcept", "nullptr",
    "operator", "private", "protected", "public", "register", "reinterpret_cast", "return",
    "sizeof", "static", "static_cast", "const_cast", "dynamic_cast", "struct", "switch",
    "template", "this", "throw", "true", "try", "typedef", "typename", "union", "using",
    "virtual", "volatile", "while",
];
const SKIP_SCAN_DIRS: &[&str] = &[
    "build", "out", "target", "node_modules", "testdata", "corpus", "fuzz_corpus", "oss-fuzz",
    "__pycache__", "cmakefiles", "tests", "test", "docs", "doc", "examples", "samples",
    "bench", "benchmarks", "po", "man", "locale", "fuzz", "fuzzing",
];

// ============================================================================
// 1. Symbol / Struct / Header Context Enricher
// ============================================================================

#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ReferencedSymbolKind { StructOrType, MemberField, MacroOrConstant, EnumOrNamespace }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReferencedSymbol { pub name: String, pub kind: ReferencedSymbolKind, pub qualifier: Option<String> }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SymbolContextExcerpt {
    pub symbol: String, pub kind: ReferencedSymbolKind, pub rel_path: String,
    pub start_line: usize, pub end_line: usize, pub match_line: usize, pub rendered: String,
}

/// Extracts unresolved struct/type, member (`->field`), macro (`CHECK_*`), and
/// enum/constant references from a `±60`-line stack-trace source window.
#[must_use]
pub fn extract_unresolved_frame_symbols(frame_window: &str) -> Vec<ReferencedSymbol> {
    let (code_only, _) = scan_c_code_and_literals(&strip_window_line_prefixes(frame_window));
    let local_defs = collect_locally_defined_symbols(&code_only);
    let mut seen = BTreeSet::new();
    let (mut types, mut members, mut macros, mut enums) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for line in code_only.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') { continue; }
        extract_return_type_hint(t, &local_defs, &mut seen, &mut types);
        extract_sizeof_offsetof(t, &local_defs, &mut seen, &mut types, &mut members);
        extract_tagged_types(t, &local_defs, &mut seen, &mut types);
        extract_arrow_members(t, &local_defs, &mut seen, &mut members);
        extract_scoped_and_macros(t, &local_defs, &mut seen, &mut macros, &mut enums);
    }
    let mut out = Vec::new();
    out.extend(types); out.extend(members); out.extend(macros); out.extend(enums);
    out
}

/// Locates missing struct, member, macro, and enum definitions in workspace
/// headers/sources and emits `±15`-line numbered excerpts.
#[must_use]
pub fn enrich_stack_frame_symbol_context(workspace_dir: &Path, frame_windows: &[String], max_excerpts: usize) -> Vec<SymbolContextExcerpt> {
    if max_excerpts == 0 || frame_windows.is_empty() || !workspace_dir.is_dir() { return Vec::new(); }
    let cap = max_excerpts.min(16);
    let (mut unresolved, mut seen_syms) = (Vec::new(), BTreeSet::new());
    let (mut pref_hdrs, mut frame_files) = (BTreeSet::new(), BTreeSet::new());
    for win in frame_windows {
        if let Some(rel) = extract_frame_header_rel_path(win) {
            frame_files.insert(rel.clone());
            if let Some(full) = resolve_safe_file(workspace_dir, &rel) {
                if let Ok(src) = fs::read_to_string(&full) { collect_local_include_names(&src, &mut pref_hdrs); }
            }
        }
        collect_local_include_names(win, &mut pref_hdrs);
        for sym in extract_unresolved_frame_symbols(win) {
            if seen_syms.insert((sym.kind, sym.name.clone())) { unresolved.push(sym); }
        }
    }
    if unresolved.is_empty() { return Vec::new(); }
    let files = collect_workspace_c_files(workspace_dir, &pref_hdrs, &frame_files);
    find_symbol_excerpts_single_pass(workspace_dir, &files, &unresolved, cap)
}

/// Formats symbol context excerpts into a bounded prompt text block.
#[must_use]
pub fn render_symbol_context_blocks(excerpts: &[SymbolContextExcerpt], max_chars: usize) -> String {
    if excerpts.is_empty() || max_chars == 0 { return String::new(); }
    let mut out = String::new();
    for ex in excerpts {
        if !out.is_empty() { out.push('\n'); }
        out.push_str(&ex.rendered);
        if out.chars().count() >= max_chars { break; }
    }
    clip_str(&out, max_chars)
}

fn extract_frame_header_rel_path(window: &str) -> Option<String> {
    for line in window.lines().take(3) {
        let t = line.trim();
        for p in ["=== STACK FRAME FILE:", "=== MSAN ORIGIN ALLOCATION FILE:", "=== ASAN FREED SITE FILE:", "=== ASAN ALLOCATED SITE FILE:", "=== FILE:"] {
            if let Some(rest) = t.strip_prefix(p) {
                let tok = rest.split_whitespace().next().unwrap_or("");
                if !tok.is_empty() { return Some(tok.to_string()); }
            }
        }
    }
    None
}

fn collect_local_include_names(source: &str, out: &mut BTreeSet<String>) {
    for line in source.lines().take(200) {
        let Some(rest) = strip_single_line_prefix(line).trim().strip_prefix("#include").map(str::trim) else { continue };
        let hdr = rest.strip_prefix('"').and_then(|s| s.split('"').next()).or_else(|| rest.strip_prefix('<').and_then(|s| s.split('>').next()));
        if let Some(inner) = hdr {
            let low = inner.rsplit('/').next().unwrap_or(inner).trim().to_ascii_lowercase();
            if !low.is_empty() && !STD_HEADERS.contains(&low.as_str()) { out.insert(low); }
        }
    }
}

fn strip_single_line_prefix(line: &str) -> &str {
    if let Some((l, r)) = line.split_once(" | ") {
        let lt = l.trim();
        if !lt.is_empty() && lt.bytes().all(|b| b.is_ascii_digit()) { return r; }
    }
    line
}

fn strip_window_line_prefixes(window: &str) -> String {
    let mut out = String::with_capacity(window.len());
    for line in window.lines() {
        let t = line.trim();
        if !(t.starts_with("=== ") && t.ends_with(" ===")) {
            out.push_str(strip_single_line_prefix(line));
            out.push('\n');
        }
    }
    out
}

/// Strips C/C++ comments and string/char/raw-string literals while preserving
/// line count, UTF-8 validity, and C++14 numeric digit separators (`1'000`).
fn scan_c_code_and_literals(src: &str) -> (String, Vec<String>) {
    let b = src.as_bytes();
    let (mut out, mut lits, mut i, mut in_block) = (String::with_capacity(b.len()), Vec::new(), 0usize, false);
    while i < b.len() {
        if in_block {
            if i + 1 < b.len() && b[i] == b'*' && b[i + 1] == b'/' { in_block = false; out.push_str("  "); i += 2; }
            else {
                let ch = src[i..].chars().next().unwrap_or(' ');
                out.push(if ch == '\n' { '\n' } else { ' ' });
                i += ch.len_utf8();
            }
        } else if i + 1 < b.len() && b[i] == b'/' && b[i + 1] == b'/' {
            while i < b.len() && b[i] != b'\n' {
                let ch = src[i..].chars().next().unwrap_or(' ');
                out.push(' ');
                i += ch.len_utf8();
            }
        } else if i + 1 < b.len() && b[i] == b'/' && b[i + 1] == b'*' {
            in_block = true; out.push_str("  "); i += 2;
        } else if let Some((end, delim_end)) = match_cpp_raw_string(b, i) {
            for ch in src[i..end].chars() { out.push(if ch == '\n' { '\n' } else { ' ' }); }
            lits.push(src[delim_end..end].to_string());
            i = end;
        } else if b[i] == b'\'' && is_cpp14_digit_separator(b, i) {
            out.push('\''); i += 1;
        } else if b[i] == b'"' || b[i] == b'\'' {
            let (q, start) = (b[i], i);
            out.push(' '); i += 1;
            while i < b.len() {
                if b[i] == b'\\' && i + 1 < b.len() {
                    let nxt = src[i + 1..].chars().next().unwrap_or(' ');
                    out.push(' '); out.push(if nxt == '\n' { '\n' } else { ' ' });
                    i += 1 + nxt.len_utf8();
                } else if b[i] == q {
                    out.push(' '); i += 1; break;
                } else if b[i] == b'\n' {
                    out.push('\n'); i += 1; break;
                } else {
                    let ch = src[i..].chars().next().unwrap_or(' ');
                    out.push(' '); i += ch.len_utf8();
                }
            }
            lits.push(src[start..i].to_string());
        } else {
            let ch = src[i..].chars().next().unwrap_or(' ');
            out.push(ch); i += ch.len_utf8();
        }
    }
    (out, lits)
}

fn is_cpp14_digit_separator(b: &[u8], i: usize) -> bool {
    if i == 0 || i + 1 >= b.len() || !b[i + 1].is_ascii_hexdigit() || !b[i - 1].is_ascii_hexdigit() { return false; }
    if b[i - 1].is_ascii_alphabetic() {
        let mut k = i - 1;
        while k > 0 && is_ident_byte(b[k - 1]) { k -= 1; }
        return b[k].is_ascii_digit();
    }
    true
}

fn match_cpp_raw_string(b: &[u8], i: usize) -> Option<(usize, usize)> {
    let r_pos = if b[i] == b'R' && (i == 0 || !is_ident_byte(b[i - 1])) { i }
    else if matches!(b[i], b'L' | b'u' | b'U') && (i == 0 || !is_ident_byte(b[i - 1])) {
        if b.get(i + 1) == Some(&b'R') { i + 1 }
        else if b[i] == b'u' && b.get(i + 1) == Some(&b'8') && b.get(i + 2) == Some(&b'R') { i + 2 }
        else { return None; }
    } else { return None; };
    if b.get(r_pos + 1) != Some(&b'"') { return None; }
    let delim_start = r_pos + 2;
    let mut p = delim_start;
    while p < b.len() && p - delim_start <= 16 && b[p] != b'(' {
        if matches!(b[p], b' ' | b'\t' | b'\r' | b'\n' | b')' | b'\\') { return None; }
        p += 1;
    }
    if b.get(p) != Some(&b'(') { return None; }
    let delim = &b[delim_start..p];
    let mut cur = p + 1;
    while cur < b.len() {
        if b[cur] == b')' && b.get(cur + 1..cur + 1 + delim.len()) == Some(delim) && b.get(cur + 1 + delim.len()) == Some(&b'"') {
            return Some((cur + 2 + delim.len(), p));
        }
        cur += 1;
    }
    Some((b.len(), p))
}

fn compute_pp_continuation_mask(code_only: &str) -> Vec<bool> {
    let (mut mask, mut cont) = (Vec::new(), false);
    for line in code_only.lines() {
        let t = line.trim();
        let is_pp = cont || t.starts_with('#');
        mask.push(is_pp);
        cont = is_pp && t.ends_with('\\');
    }
    mask
}

fn collect_locally_defined_symbols(code_only: &str) -> BTreeSet<String> {
    let mut defs = BTreeSet::new();
    for line in code_only.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("#define") {
            let id = take_leading_ident(rest.trim_start());
            if !id.is_empty() { defs.insert(id.to_string()); }
            continue;
        }
        for kw in ["struct ", "union ", "class ", "enum "] {
            if let Some(idx) = t.find(kw) {
                let after = t[idx + kw.len()..].trim_start();
                let after = after.strip_prefix("class ").unwrap_or(after).trim_start();
                let name = take_leading_ident(after);
                if !name.is_empty() && matches!(after[name.len()..].trim_start().as_bytes().first(), Some(b'{' | b':')) {
                    defs.insert(name.to_string());
                }
            }
        }
        if t.starts_with("typedef ") && t.ends_with(';') {
            if let Some(last) = t.trim_end_matches(';').trim_end().rsplit(|c: char| !is_ident_char(c)).find(|s| !s.is_empty()) {
                defs.insert(last.to_string());
            }
        }
    }
    defs
}

fn push_sym(name: String, kind: ReferencedSymbolKind, qualifier: Option<String>, local_defs: &BTreeSet<String>, seen: &mut BTreeSet<(ReferencedSymbolKind, String)>, dst: &mut Vec<ReferencedSymbol>) {
    if !local_defs.contains(&name) && seen.insert((kind, name.clone())) {
        dst.push(ReferencedSymbol { name, kind, qualifier });
    }
}

fn extract_sizeof_offsetof(line: &str, local_defs: &BTreeSet<String>, seen: &mut BTreeSet<(ReferencedSymbolKind, String)>, types: &mut Vec<ReferencedSymbol>, members: &mut Vec<ReferencedSymbol>) {
    for (kw, is_off) in [("sizeof", false), ("offsetof", true)] {
        let mut rest = line;
        while let Some(pos) = rest.find(kw) {
            let before_ok = pos == 0 || !rest[..pos].chars().next_back().is_some_and(is_ident_char);
            let after = &rest[pos + kw.len()..];
            if before_ok && after.trim_start().starts_with('(') {
                if let Some(inner) = extract_paren_inner(after.trim_start()) {
                    if is_off {
                        let mut parts = inner.split(',');
                        let ty_opt = clean_type_identifier(parts.next().unwrap_or("").trim());
                        let field = take_leading_ident(parts.next().unwrap_or("").trim());
                        if let Some(ref ty) = ty_opt { push_sym(ty.clone(), ReferencedSymbolKind::StructOrType, None, local_defs, seen, types); }
                        if is_meaningful_member(field) { push_sym(field.to_string(), ReferencedSymbolKind::MemberField, ty_opt, local_defs, seen, members); }
                    } else if let Some(ty) = clean_type_identifier(inner) {
                        push_sym(ty, ReferencedSymbolKind::StructOrType, None, local_defs, seen, types);
                    }
                }
            }
            rest = after;
        }
    }
}

fn extract_tagged_types(line: &str, local_defs: &BTreeSet<String>, seen: &mut BTreeSet<(ReferencedSymbolKind, String)>, types: &mut Vec<ReferencedSymbol>) {
    for kw in ["struct ", "union ", "enum "] {
        let mut rest = line;
        while let Some(pos) = rest.find(kw) {
            let before_ok = pos == 0 || !rest[..pos].chars().next_back().is_some_and(is_ident_char);
            let after = &rest[pos + kw.len()..];
            if before_ok {
                let id = take_leading_ident(after.trim_start());
                if id.len() >= 3 && !C_CPP_KEYWORDS.contains(&id) { push_sym(id.to_string(), ReferencedSymbolKind::StructOrType, None, local_defs, seen, types); }
            }
            rest = after;
        }
    }
}

fn extract_arrow_members(line: &str, local_defs: &BTreeSet<String>, seen: &mut BTreeSet<(ReferencedSymbolKind, String)>, members: &mut Vec<ReferencedSymbol>) {
    let (mut rest, mut off) = (line, 0usize);
    while let Some(pos) = rest.find("->") {
        let base = line[..off + pos].trim_end().rsplit(|c: char| !is_ident_char(c)).next().filter(|s| !s.is_empty()).map(ToString::to_string);
        let after = &rest[pos + 2..];
        let trimmed = after.trim_start();
        let field = take_leading_ident(trimmed);
        if !trimmed[field.len()..].trim_start().starts_with('(') && is_meaningful_member(field) {
            push_sym(field.to_string(), ReferencedSymbolKind::MemberField, base, local_defs, seen, members);
        }
        off += pos + 2;
        rest = after;
    }
}

fn extract_scoped_and_macros(line: &str, local_defs: &BTreeSet<String>, seen: &mut BTreeSet<(ReferencedSymbolKind, String)>, macros: &mut Vec<ReferencedSymbol>, enums: &mut Vec<ReferencedSymbol>) {
    let (mut rest, mut off) = (line, 0usize);
    while let Some(pos) = rest.find("::") {
        let scope = line[..off + pos].trim_end().rsplit(|c: char| !is_ident_char(c)).next().unwrap_or("");
        let after = &rest[pos + 2..];
        let item = take_leading_ident(after.trim_start());
        if !scope.is_empty() && scope != "std" && item.len() >= 2 && !C_CPP_KEYWORDS.contains(&item) {
            push_sym(item.to_string(), ReferencedSymbolKind::EnumOrNamespace, Some(scope.to_string()), local_defs, seen, enums);
        }
        off += pos + 2;
        rest = after;
    }
    for (tok, _) in extract_identifiers_with_flags(line) {
        if is_candidate_macro(&tok) {
            if tok.contains('_') { push_sym(tok, ReferencedSymbolKind::MacroOrConstant, None, local_defs, seen, macros); }
            else { push_sym(tok, ReferencedSymbolKind::EnumOrNamespace, None, local_defs, seen, enums); }
        }
    }
}

fn is_candidate_macro(tok: &str) -> bool {
    tok.len() >= 3 && tok.len() <= 64 && !tok.starts_with("__") && !IGNORED_MACROS.contains(&tok)
        && tok.bytes().any(|b| b.is_ascii_uppercase())
        && tok.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}

fn is_meaningful_member(field: &str) -> bool {
    field.len() >= 3 && !C_CPP_KEYWORDS.contains(&field)
        && !matches!(field, "size" | "begin" | "end" | "empty" | "clear" | "c_str" | "push_back" | "pop_back" | "front" | "back")
}

fn clean_type_identifier(raw: &str) -> Option<String> {
    let mut c = raw.trim();
    for p in ["const ", "volatile ", "struct ", "union ", "enum ", "class ", "unsigned ", "signed "] {
        while let Some(r) = c.strip_prefix(p) { c = r.trim_start(); }
    }
    c = c.trim_end_matches(['*', '&', ' ', '\t']);
    if c.starts_with('*') || c.contains("->") || c.contains('.') || c.contains('[') { return None; }
    let id = c.rsplit("::").next().unwrap_or(c).trim();
    let b = id.as_bytes();
    let valid = !b.is_empty() && is_ident_start(b[0]) && b[1..].iter().all(|&x| is_ident_byte(x));
    (id.len() >= 3 && valid && !C_CPP_KEYWORDS.contains(&id) && !PRIMITIVE_TYPES.contains(&id)).then(|| id.to_string())
}

fn extract_paren_inner(s: &str) -> Option<&str> {
    let b = s.as_bytes();
    if b.first().copied() != Some(b'(') { return None; }
    let mut depth = 0usize;
    for (idx, &ch) in b.iter().enumerate() {
        if ch == b'(' { depth += 1; }
        else if ch == b')' {
            depth = depth.saturating_sub(1);
            if depth == 0 { return Some(&s[1..idx]); }
        }
    }
    None
}

fn extract_return_type_hint(line: &str, local_defs: &BTreeSet<String>, seen: &mut BTreeSet<(ReferencedSymbolKind, String)>, types: &mut Vec<ReferencedSymbol>) {
    let Some((before_p, _)) = line.split_once('(') else { return };
    if line.contains(';') && !line.contains('{') { return; }
    let toks: Vec<&str> = before_p.split_whitespace().filter(|t| !matches!(*t, "static" | "inline" | "__inline" | "extern" | "virtual" | "const" | "constexpr" | "struct" | "enum")).collect();
    if toks.len() == 2 {
        if let Some(ty) = clean_type_identifier(toks[0]) {
            if ty.chars().any(|c| c.is_ascii_uppercase()) || ty.ends_with("_t") {
                push_sym(ty, ReferencedSymbolKind::StructOrType, None, local_defs, seen, types);
            }
        }
    }
}

fn collect_workspace_c_files(
    workspace_dir: &Path,
    pref_hdrs: &BTreeSet<String>,
    frame_files: &BTreeSet<String>,
) -> Vec<String> {
    let mut scored: Vec<(u8, String)> = Vec::new();
    let mut seen_rel: BTreeSet<String> = BTreeSet::new();
    let mut seed_dirs: Vec<PathBuf> = Vec::new();
    let mut seen_dirs: BTreeSet<PathBuf> = BTreeSet::new();
    let canon_root = fs::canonicalize(workspace_dir).unwrap_or_else(|_| workspace_dir.to_path_buf());
    for rel in frame_files {
        if let Some(full) = resolve_safe_file(workspace_dir, rel) {
            if let Some(parent) = full.parent() {
                for d in [Some(parent.to_path_buf()), parent.parent().map(Path::to_path_buf)].into_iter().flatten() {
                    if d.starts_with(&canon_root) && seen_dirs.insert(d.clone()) {
                        seed_dirs.push(d.clone());
                    }
                    for sib in ["include", "header", "headers", "inc", "src", "lib"] {
                        let sd = d.join(sib);
                        if sd.is_dir() && sd.starts_with(&canon_root) && seen_dirs.insert(sd.clone()) {
                            seed_dirs.push(sd);
                        }
                    }
                }
            }
        }
    }
    let mut push_dir_files = |root_dir: PathBuf, max_d: usize, skip_noise: bool, boost: bool| {
        let mut stack = vec![(root_dir, 0usize)];
        while let Some((dir, depth)) = stack.pop() {
            if scored.len() >= MAX_FILES_SCANNED { break; }
            let Ok(entries) = fs::read_dir(&dir) else { continue };
            let mut children: Vec<PathBuf> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
            children.sort();
            for path in children {
                let Some(name) = path.file_name().and_then(|n| n.to_str()) else { continue };
                if name.starts_with('.') { continue; }
                let Ok(meta) = fs::symlink_metadata(&path) else { continue };
                if meta.file_type().is_symlink() { continue; }
                if meta.is_dir() {
                    if depth < max_d && (!skip_noise || !SKIP_SCAN_DIRS.contains(&name.to_ascii_lowercase().as_str())) {
                        stack.push((path, depth + 1));
                    }
                    continue;
                }
                if !meta.is_file() || meta.len() > MAX_SCAN_FILE_BYTES { continue; }
                let Some(ext) = path.extension().and_then(|e| e.to_str()) else { continue };
                let is_hdr = HEADER_EXTS.iter().any(|e| ext.eq_ignore_ascii_case(e));
                let is_src = SOURCE_EXTS.iter().any(|e| ext.eq_ignore_ascii_case(e));
                if !is_hdr && !is_src { continue; }
                let Ok(rel_path) = path.strip_prefix(&canon_root) else { continue };
                let rel = rel_path.to_string_lossy().replace('\\', "/");
                if !seen_rel.insert(rel.clone()) { continue; }
                let prio = if pref_hdrs.contains(&name.to_ascii_lowercase()) { 0 }
                    else if frame_files.contains(&rel) { 1 }
                    else if boost && is_hdr { 2 }
                    else if boost { 3 }
                    else if is_hdr { 4 }
                    else { 5 };
                scored.push((prio, rel));
                if scored.len() >= MAX_FILES_SCANNED { break; }
            }
        }
    };
    for sd in seed_dirs { push_dir_files(sd, 3, false, true); }
    push_dir_files(canon_root.clone(), MAX_WALK_DEPTH, true, false);
    scored.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    scored.into_iter().map(|(_, rel)| rel).collect()
}

fn find_symbol_excerpts_single_pass(workspace_dir: &Path, files: &[String], unresolved: &[ReferencedSymbol], cap: usize) -> Vec<SymbolContextExcerpt> {
    let mut hits: Vec<Option<SymbolContextExcerpt>> = vec![None; unresolved.len()];
    let mut pending: Vec<usize> = (0..unresolved.len()).collect();
    let mut found_count = 0usize;
    for rel in files.iter().take(MAX_CONTENT_READS) {
        if pending.is_empty() || found_count >= cap * 2 { break; }
        let Some(full) = resolve_safe_file(workspace_dir, rel) else { continue };
        let Ok(text) = fs::read_to_string(&full) else { continue };
        let mut still = Vec::with_capacity(pending.len());
        for idx in pending {
            if let Some(ln) = find_symbol_def_line(&text, &unresolved[idx]) {
                hits[idx] = Some(render_symbol_excerpt(rel, &text, ln, &unresolved[idx]));
                found_count += 1;
            } else {
                still.push(idx);
            }
        }
        pending = still;
    }
    let (mut excerpts, mut emitted) = (Vec::new(), BTreeSet::new());
    for ex in hits.into_iter().flatten() {
        if excerpts.len() >= cap { break; }
        if emitted.insert((ex.rel_path.clone(), ex.match_line / 12)) { excerpts.push(ex); }
    }
    excerpts
}

fn find_symbol_def_line(src: &str, sym: &ReferencedSymbol) -> Option<usize> {
    if !src.contains(&sym.name) { return None; }
    let lines: Vec<&str> = src.lines().collect();
    match sym.kind {
        ReferencedSymbolKind::StructOrType => find_type_def_line(&lines, &sym.name),
        ReferencedSymbolKind::MacroOrConstant => find_macro_def_line(&lines, &sym.name).or_else(|| find_enum_or_const_def_line(&lines, &sym.name, None)),
        ReferencedSymbolKind::EnumOrNamespace => find_macro_def_line(&lines, &sym.name).or_else(|| find_enum_or_const_def_line(&lines, &sym.name, sym.qualifier.as_deref())),
        ReferencedSymbolKind::MemberField => find_struct_member_def_line(&lines, &sym.name),
    }
}

fn find_type_def_line(lines: &[&str], name: &str) -> Option<usize> {
    for (idx, raw) in lines.iter().enumerate() {
        let t = raw.trim();
        if t.starts_with("//") || t.starts_with("/*") || t.starts_with('*') { continue; }
        for kw in ["struct ", "class ", "union ", "enum class ", "enum "] {
            if let Some(pos) = t.find(kw) {
                let after = t[pos + kw.len()..].trim_start();
                if take_leading_ident(after) == name {
                    let rest = after[name.len()..].trim_start();
                    if rest.starts_with('{') || rest.starts_with(':') || (rest.is_empty() && lines.get(idx + 1).is_some_and(|n| n.trim_start().starts_with('{'))) {
                        return Some(idx + 1);
                    }
                }
            }
        }
        if t.starts_with("typedef ") && t.ends_with(';') && t.trim_end_matches(';').trim_end().rsplit(|c: char| !is_ident_char(c)).next() == Some(name) {
            return Some(idx + 1);
        }
        if (t.starts_with("using ") && take_leading_ident(t["using ".len()..].trim_start()) == name && t.contains('='))
            || (t.starts_with('}') && t.ends_with(';') && t[1..].trim().trim_end_matches(';').trim() == name)
        {
            return Some(idx + 1);
        }
    }
    None
}

fn find_macro_def_line(lines: &[&str], name: &str) -> Option<usize> {
    for (idx, raw) in lines.iter().enumerate() {
        if let Some(rest) = raw.trim().strip_prefix('#').and_then(|s| s.trim_start().strip_prefix("define")) {
            if take_leading_ident(rest.trim_start()) == name { return Some(idx + 1); }
        }
    }
    None
}

fn find_enum_or_const_def_line(lines: &[&str], name: &str, qualifier: Option<&str>) -> Option<usize> {
    let (mut in_enum, mut depth, mut qual_ok) = (false, 0usize, qualifier.is_none());
    for (idx, raw) in lines.iter().enumerate() {
        let t = raw.trim();
        if t.contains("enum ") || t.starts_with("enum{") {
            in_enum = true; depth = t.matches('{').count(); qual_ok = qualifier.is_none_or(|q| t.contains(q));
        } else if in_enum {
            depth = depth.saturating_add(t.matches('{').count());
        }
        if in_enum && qual_ok && !t.starts_with("//") && !t.starts_with('*') {
            for part in t.split(',') {
                let p = part.trim().trim_start_matches('{').trim();
                let id = take_leading_ident(p);
                if id == name && matches!(p[id.len()..].trim_start().as_bytes().first(), None | Some(b'=' | b'}' | b'/')) {
                    return Some(idx + 1);
                }
            }
        }
        if in_enum {
            depth = depth.saturating_sub(t.matches('}').count());
            if depth == 0 && t.contains('}') { in_enum = false; }
        }
        if (t.contains("const ") || t.contains("constexpr ")) && t.contains('=') {
            if let Some((lhs, _)) = t.split_once('=') {
                if lhs.trim_end().rsplit(|c: char| !is_ident_char(c)).next() == Some(name) { return Some(idx + 1); }
            }
        }
    }
    None
}

fn find_struct_member_def_line(lines: &[&str], field: &str) -> Option<usize> {
    let (mut in_rec, mut depth) = (false, 0usize);
    for (idx, raw) in lines.iter().enumerate() {
        let t = raw.trim();
        if t.starts_with("//") || t.starts_with("/*") || t.starts_with('*') { continue; }
        if (t.contains("struct ") || t.contains("class ") || t.contains("union ") || t.starts_with("struct{")) && !t.ends_with(';') { in_rec = true; }
        if in_rec {
            depth = depth.saturating_add(t.matches('{').count());
            if depth > 0 && t.contains(';') && !t.contains('(') && !t.contains("return ") {
                let before = t.split(';').next().unwrap_or("").trim();
                if !before.is_empty() && !before.contains('=') && before.split(',').any(|it| {
                    let s = it.split(':').next().unwrap_or("").split('[').next().unwrap_or("").trim();
                    s.len() > field.len() && s.rsplit(|c: char| !is_ident_char(c)).next() == Some(field)
                }) {
                    return Some(idx + 1);
                }
            }
            let closes = t.matches('}').count();
            if closes > 0 { depth = depth.saturating_sub(closes); if depth == 0 { in_rec = false; } }
        }
    }
    None
}

fn render_symbol_excerpt(rel_path: &str, src: &str, match_line: usize, sym: &ReferencedSymbol) -> SymbolContextExcerpt {
    let lines: Vec<&str> = src.lines().collect();
    let start = match_line.saturating_sub(SYMBOL_EXCERPT_RADIUS).max(1);
    let end = (match_line + SYMBOL_EXCERPT_RADIUS).min(lines.len()).max(start);
    let mut rendered = format!("=== SYMBOL CONTEXT: {} ({rel_path}:{start}..={end}, defined at line {match_line}) ===\n", sym.name);
    for (idx, line) in lines[start - 1..end].iter().enumerate() {
        let ln = start + idx;
        rendered.push_str(&format!("{}{ln:5} | {}\n", if ln == match_line { ">" } else { " " }, clip_str(line, MAX_LINE_CHARS)));
    }
    SymbolContextExcerpt { symbol: sym.name.clone(), kind: sym.kind, rel_path: rel_path.to_string(), start_line: start, end_line: end, match_line, rendered }
}

// ============================================================================
// 2. C/C++ Safe-Guard Static Sanity Checker (<10ms pre-build gate)
// ============================================================================

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SanityIssueKind { EmptyOrNoopPatch, CommentOnlyPatch, UnbalancedDelimiters, StrandedPreprocessorDirective, MissingSemicolon, ReturnKindMismatch, UndeclaredIdentifierTypo }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatchSanityIssue { pub kind: SanityIssueKind, pub file_path: String, pub line: usize, pub message: String, pub suggestion: String }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatchSanityReport { pub ok: bool, pub issues: Vec<PatchSanityIssue> }

impl PatchSanityReport {
    #[must_use]
    pub fn format_feedback(&self) -> String {
        if self.ok || self.issues.is_empty() { return String::new(); }
        let mut out = String::from("PRE-BUILD STATIC SANITY CHECK REJECTED PATCH (skipped slow C/C++ rebuild):\n");
        for i in self.issues.iter().take(10) {
            out.push_str(&format!("- [{:?}] {}:{} — {} | Fix: {}\n", i.kind, i.file_path, i.line, i.message, i.suggestion));
        }
        out
    }
}

fn push_issue(issues: &mut Vec<PatchSanityIssue>, kind: SanityIssueKind, file_path: &str, line: usize, message: String, suggestion: String) {
    issues.push(PatchSanityIssue { kind, file_path: file_path.to_string(), line, message, suggestion });
}

/// Validates a patched C/C++ buffer against its original source in `<10ms`.
#[must_use]
pub fn check_patched_source_sanity(file_path: &str, original_src: &str, patched_src: &str) -> PatchSanityReport {
    check_patched_source_sanity_with_headers(file_path, original_src, patched_src, &BTreeSet::new())
}

fn check_patched_source_sanity_with_headers(
    file_path: &str,
    original_src: &str,
    patched_src: &str,
    header_idents: &BTreeSet<String>,
) -> PatchSanityReport {
    let mut issues = Vec::new();
    if original_src == patched_src || original_src.lines().eq(patched_src.lines()) || patched_src.trim().is_empty() {
        push_issue(&mut issues, SanityIssueKind::EmptyOrNoopPatch, file_path, 1, String::from("Patch made no effective changes to the source file."), String::from("Emit a real defensive guard in the vulnerable function."));
        return PatchSanityReport { ok: false, issues };
    }
    if !is_c_cpp_path(file_path) {
        return PatchSanityReport { ok: true, issues };
    }
    let (orig_code, orig_lits) = scan_c_code_and_literals(original_src);
    let (patched_code, patched_lits) = scan_c_code_and_literals(patched_src);
    if normalize_ws(&orig_code) == normalize_ws(&patched_code) && orig_lits == patched_lits {
        push_issue(&mut issues, SanityIssueKind::CommentOnlyPatch, file_path, first_diff_line(original_src, patched_src), String::from("Patch modified only comments or whitespace."), String::from("Add executable bounds/null validation instead of comments."));
    }
    let orig_pp = compute_pp_continuation_mask(&orig_code);
    let patched_pp = compute_pp_continuation_mask(&patched_code);
    check_delimiter_delta(file_path, &orig_code, &orig_pp, &patched_code, &patched_pp, &mut issues);
    check_pp_delta(file_path, &orig_code, &patched_code, &mut issues);
    let added = collect_added_line_numbers(original_src, patched_src);
    let (orig_lines, patched_lines): (Vec<&str>, Vec<&str>) = (orig_code.lines().collect(), patched_code.lines().collect());
    check_missing_semicolons(file_path, &patched_lines, &patched_pp, &added, &mut issues);
    check_return_mismatches(file_path, &patched_lines, &patched_pp, &added, &mut issues);
    check_identifier_typos(file_path, &orig_lines, &patched_lines, &patched_pp, &added, header_idents, &mut issues);
    PatchSanityReport { ok: issues.is_empty(), issues }
}

/// Validates a unified diff against workspace files (with hunk-only fallback).
#[must_use]
pub fn check_unified_diff_sanity(workspace_dir: &Path, unified_diff: &str) -> PatchSanityReport {
    let parsed = parse_unified_diff_hunks(unified_diff);
    if parsed.is_empty() {
        let mut issues = Vec::new();
        push_issue(&mut issues, SanityIssueKind::EmptyOrNoopPatch, "<diff>", 1, String::from("Unified diff contains no valid file hunks."), String::from("Provide a valid unified diff or `file_edits`."));
        return PatchSanityReport { ok: false, issues };
    }
    let mut all_issues = Vec::new();
    for fp in &parsed {
        let (mut added_txt, mut removed_txt, mut changed) = (String::new(), String::new(), false);
        for h in &fp.hunks {
            for hl in &h.lines {
                if let Some(r) = hl.strip_prefix('+') { changed = true; added_txt.push_str(r); added_txt.push('\n'); }
                else if let Some(r) = hl.strip_prefix('-') { changed = true; removed_txt.push_str(r); removed_txt.push('\n'); }
            }
        }
        if !changed {
            push_issue(&mut all_issues, SanityIssueKind::EmptyOrNoopPatch, &fp.path, 1, String::from("File patch has no added or removed lines."), String::from("Include concrete added/modified lines."));
            continue;
        }
        if !is_c_cpp_path(&fp.path) {
            continue;
        }
        if let Some(abs) = resolve_safe_file(workspace_dir, &fp.path) {
            if let Ok(orig) = fs::read_to_string(&abs) {
                if let Some(patched) = apply_hunks_in_memory(&orig, &fp.hunks) {
                    let hdr_idents = collect_included_header_idents(workspace_dir, &fp.path, &orig);
                    all_issues.extend(check_patched_source_sanity_with_headers(&fp.path, &orig, &patched, &hdr_idents).issues);
                    continue;
                }
            }
        }
        let (added_code, added_lits) = scan_c_code_and_literals(&added_txt);
        let (removed_code, removed_lits) = scan_c_code_and_literals(&removed_txt);
        if normalize_ws(&added_code) == normalize_ws(&removed_code) && removed_lits == added_lits {
            push_issue(&mut all_issues, SanityIssueKind::CommentOnlyPatch, &fp.path, fp.hunks.first().map_or(1, |h| h.new_start), String::from("Diff hunk changes only comments or whitespace."), String::from("Modify executable code to enforce the safety check."));
        }
    }
    PatchSanityReport { ok: all_issues.is_empty(), issues: all_issues }
}

fn is_c_cpp_path(path: &str) -> bool {
    if path == "<diff>" { return true; }
    let Some(ext) = Path::new(path).extension().and_then(|e| e.to_str()) else { return false; };
    HEADER_EXTS.iter().any(|e| ext.eq_ignore_ascii_case(e)) || SOURCE_EXTS.iter().any(|e| ext.eq_ignore_ascii_case(e))
}

fn collect_included_header_idents(workspace_dir: &Path, rel_path: &str, orig_src: &str) -> BTreeSet<String> {
    let mut idents = BTreeSet::new();
    let mut pref = BTreeSet::new();
    collect_local_include_names(orig_src, &mut pref);
    let mut frames = BTreeSet::new();
    frames.insert(rel_path.to_string());
    let files = collect_workspace_c_files(workspace_dir, &pref, &frames);
    let mut scanned = 0usize;
    for rel in files {
        if scanned >= 24 { break; }
        let name = rel.rsplit('/').next().unwrap_or(&rel).to_ascii_lowercase();
        let is_hdr = Path::new(&rel).extension().and_then(|e| e.to_str()).is_some_and(|e| HEADER_EXTS.iter().any(|h| e.eq_ignore_ascii_case(h)));
        if !is_hdr && !pref.contains(&name) { continue; }
        let Some(abs) = resolve_safe_file(workspace_dir, &rel) else { continue };
        let Ok(txt) = fs::read_to_string(&abs) else { continue };
        scanned += 1;
        let (code, _) = scan_c_code_and_literals(&txt);
        for line in code.lines() {
            for (id, _) in extract_identifiers_with_flags(line) {
                if id.len() >= 3 { idents.insert(id); }
            }
        }
    }
    idents
}

struct DelimStats {
    br: isize,
    pa: isize,
    bk: isize,
    mismatch: Option<(usize, String)>,
    unclosed: Option<(usize, char)>,
}

fn scan_delimiters(code_only: &str, pp_mask: &[bool]) -> DelimStats {
    let (mut br, mut pa, mut bk) = (0isize, 0isize, 0isize);
    let mut stack: Vec<(char, usize)> = Vec::new();
    let mut mismatch: Option<(usize, String)> = None;
    let mut pp_branches: Vec<(bool, bool)> = Vec::new();
    for (idx, line) in code_only.lines().enumerate() {
        let t = line.trim_start();
        if let Some(rest) = t.strip_prefix('#') {
            let parent_active = pp_branches.last().is_none_or(|&(_, a)| a);
            match take_leading_ident(rest.trim_start()) {
                "if" | "ifdef" | "ifndef" => pp_branches.push((parent_active, parent_active)),
                "elif" | "else" => if let Some(top) = pp_branches.last_mut() { top.1 = false; },
                "endif" => { let _ = pp_branches.pop(); }
                _ => {}
            }
            continue;
        }
        if pp_mask.get(idx).copied().unwrap_or(false) || pp_branches.last().is_some_and(|&(_, a)| !a) {
            continue;
        }
        let ln = idx + 1;
        for ch in line.chars() {
            match ch {
                '{' => { br += 1; stack.push(('{', ln)); }
                '(' => { pa += 1; stack.push(('(', ln)); }
                '[' => { bk += 1; stack.push(('[', ln)); }
                '}' | ')' | ']' => {
                    let want = match ch { '}' => { br -= 1; '{' } ')' => { pa -= 1; '(' } _ => { bk -= 1; '[' } };
                    if let Some((och, oln)) = stack.last().copied() {
                        if och == want { stack.pop(); }
                        else if mismatch.is_none() { mismatch = Some((ln, format!("Closing '{ch}' mismatches '{och}' at line {oln}."))); }
                    } else if mismatch.is_none() {
                        mismatch = Some((ln, format!("Unexpected closing '{ch}' with no matching opener.")));
                    }
                }
                _ => {}
            }
        }
    }
    DelimStats { br, pa, bk, mismatch, unclosed: stack.last().copied().map(|(c, ln)| (ln, c)) }
}

fn check_delimiter_delta(file_path: &str, orig_code: &str, orig_pp: &[bool], patched_code: &str, patched_pp: &[bool], issues: &mut Vec<PatchSanityIssue>) {
    let (o, p) = (scan_delimiters(orig_code, orig_pp), scan_delimiters(patched_code, patched_pp));
    if o.br != p.br || o.pa != p.pa || o.bk != p.bk || (o.mismatch.is_none() && p.mismatch.is_some()) {
        let (ln, msg) = if let Some((mln, mmsg)) = p.mismatch { (mln, mmsg) }
        else if let Some((uln, ch)) = p.unclosed { (uln, format!("Unclosed '{ch}' introduced (brace delta={}, paren delta={}, bracket delta={}).", p.br - o.br, p.pa - o.pa, p.bk - o.bk)) }
        else { (1, format!("Delimiter balance changed (braces {}->{}, parens {}->{}, brackets {}->{}).", o.br, p.br, o.pa, p.pa, o.bk, p.bk)) };
        push_issue(issues, SanityIssueKind::UnbalancedDelimiters, file_path, ln, msg, String::from("Balance all `{ }`, `( )`, and `[ ]` delimiters introduced by the patch."));
    }
}

fn check_pp_delta(file_path: &str, orig_code: &str, patched_code: &str, issues: &mut Vec<PatchSanityIssue>) {
    let scan = |s: &str| -> (isize, isize) {
        let (mut d, mut min_d) = (0isize, 0isize);
        for l in s.lines() {
            if let Some(rest) = l.trim_start().strip_prefix('#') {
                match take_leading_ident(rest.trim_start()) {
                    "if" | "ifdef" | "ifndef" => d += 1,
                    "endif" => { d -= 1; min_d = min_d.min(d); }
                    _ => {}
                }
            }
        }
        (d, min_d)
    };
    let ((od, omin), (pd, pmin)) = (scan(orig_code), scan(patched_code));
    if pd != od || (pmin < 0 && omin >= 0) {
        push_issue(issues, SanityIssueKind::StrandedPreprocessorDirective, file_path, 1, format!("Preprocessor #if/#endif balance changed ({od} -> {pd})."), String::from("Match every added `#if`/`#ifdef`/`#ifndef` with `#endif`."));
    }
}

fn collect_added_line_numbers(orig_src: &str, patched_src: &str) -> BTreeSet<usize> {
    let (orig, patched): (Vec<&str>, Vec<&str>) = (orig_src.lines().collect(), patched_src.lines().collect());
    let mut pre = 0usize;
    while pre < orig.len() && pre < patched.len() && orig[pre] == patched[pre] {
        pre += 1;
    }
    let (mut oe, mut pe) = (orig.len(), patched.len());
    while oe > pre && pe > pre && orig[oe - 1] == patched[pe - 1] {
        oe -= 1;
        pe -= 1;
    }
    let orig_mid: BTreeSet<&str> = orig[pre..oe].iter().copied().collect();
    patched[pre..pe]
        .iter()
        .enumerate()
        .filter_map(|(i, l)| (!orig_mid.contains(l)).then_some(pre + i + 1))
        .collect()
}

fn check_missing_semicolons(
    file_path: &str,
    code_lines: &[&str],
    pp_mask: &[bool],
    added: &BTreeSet<usize>,
    issues: &mut Vec<PatchSanityIssue>,
) {
    let mut in_enum = vec![false; code_lines.len()];
    let (mut enum_active, mut enum_depth) = (false, 0usize);
    for (idx, raw) in code_lines.iter().enumerate() {
        if pp_mask.get(idx).copied().unwrap_or(false) { continue; }
        let t = raw.trim();
        if !enum_active && (t.contains("enum ") || t.starts_with("enum{")) && !t.ends_with(';') {
            enum_active = true;
            enum_depth = t.matches('{').count();
        } else if enum_active {
            enum_depth = enum_depth.saturating_add(t.matches('{').count());
        }
        in_enum[idx] = enum_active && enum_depth > 0;
        if enum_active {
            enum_depth = enum_depth.saturating_sub(t.matches('}').count());
            if enum_depth == 0 && t.contains('}') { enum_active = false; }
        }
    }
    for &ln in added {
        let idx = ln.saturating_sub(1);
        if pp_mask.get(idx).copied().unwrap_or(false) || in_enum.get(idx).copied().unwrap_or(false) {
            continue;
        }
        let Some(t) = code_lines.get(idx).map(|l| l.trim()) else { continue };
        if t.is_empty()
            || t.starts_with('#')
            || t.chars().last().is_some_and(|c| {
                matches!(c, ';' | '{' | '}' | ':' | ',' | '\\' | '?' | '+' | '-' | '*' | '/' | '%' | '&' | '|' | '^' | '=' | '<' | '>' | '(' | '[' | '.')
            })
        {
            continue;
        }
        let first = take_leading_ident(t);
        if matches!(
            first,
            "if" | "else" | "for" | "while" | "switch" | "do" | "case" | "default" | "struct"
                | "class" | "union" | "enum" | "namespace" | "template" | "try" | "catch"
                | "public" | "private" | "protected"
        ) || (is_candidate_macro(first) && !t.contains('='))
            || !line_balanced_parens_brackets(t)
        {
            continue;
        }
        let looks_stmt = matches!(first, "return" | "break" | "continue" | "goto")
            || (t.contains('=') && !t.contains("==") && !t.contains("!=") && !t.contains("<=") && !t.contains(">="))
            || (t.ends_with(')') && t.contains('(') && {
                let before = t.split('(').next().unwrap_or("").trim();
                !before.is_empty() && !before.contains(' ') && !is_ctor_or_dtor_header(before)
            });
        if !looks_stmt { continue; }
        let next_fresh = code_lines[ln..].iter().map(|l| l.trim()).find(|l| !l.is_empty()).is_none_or(|n| {
            let starts_cont = n.chars().next().is_some_and(|c| {
                matches!(c, '+' | '-' | '*' | '/' | '%' | '&' | '|' | '^' | '<' | '>' | '=' | '!' | '?' | ':' | '.' | ',' | ')' | ']' | '{' | '#')
            });
            if starts_cont {
                false
            } else {
                n.starts_with('}')
                    || matches!(take_leading_ident(n), "if" | "else" | "for" | "while" | "switch" | "return" | "break" | "continue" | "goto" | "case" | "default")
                    || n.ends_with(';')
            }
        });
        if next_fresh {
            push_issue(issues, SanityIssueKind::MissingSemicolon, file_path, ln, format!("Added statement appears to be missing ';': `{}`", clip_str(t, 80)), String::from("Terminate the statement with ';'."));
        }
    }
}

fn is_ctor_or_dtor_header(before: &str) -> bool {
    let Some((lhs, rhs)) = before.rsplit_once("::") else { return false };
    let cls = lhs.rsplit("::").next().unwrap_or(lhs).split('<').next().unwrap_or("").trim();
    rhs.starts_with('~') || (!cls.is_empty() && rhs == cls)
}

fn line_balanced_parens_brackets(t: &str) -> bool {
    let (mut p, mut b) = (0isize, 0isize);
    for ch in t.chars() {
        match ch {
            '(' => p += 1,
            ')' => { p -= 1; if p < 0 { return false; } }
            '[' => b += 1,
            ']' => { b -= 1; if b < 0 { return false; } }
            _ => {}
        }
    }
    p == 0 && b == 0
}

fn extract_inline_return_expr(line: &str) -> Option<&str> {
    let (mut rest, mut off) = (line, 0usize);
    while let Some(pos) = rest.find("return") {
        let abs = off + pos;
        let before_ok = abs == 0
            || line[..abs].trim_end().chars().next_back().is_some_and(|c| matches!(c, ')' | '{' | ';' | ':'));
        let after = abs + "return".len();
        if before_ok && (after >= line.len() || !line[after..].chars().next().is_some_and(is_ident_char)) {
            return Some(line[after..].split(';').next().unwrap_or(&line[after..]).trim());
        }
        off = after;
        rest = &line[after..];
    }
    None
}

fn is_definite_nonvoid_return_expr(expr: &str) -> bool {
    let e = expr.trim();
    if e.is_empty() || e.contains('(') || e.contains(')') {
        return false;
    }
    !e.starts_with("static_cast<void>")
}

fn check_return_mismatches(file_path: &str, code_lines: &[&str], pp_mask: &[bool], added: &BTreeSet<usize>, issues: &mut Vec<PatchSanityIssue>) {
    for &ln in added {
        let idx = ln.saturating_sub(1);
        if pp_mask.get(idx).copied().unwrap_or(false) { continue; }
        let Some(t) = code_lines.get(idx).map(|l| l.trim()) else { continue };
        if t.starts_with('#') { continue; }
        let Some(expr) = extract_inline_return_expr(t) else { continue };
        if let Some(pos) = t.find("return") {
            let before_ret = &t[..pos];
            if before_ret.contains('[') && before_ret.contains(']') && before_ret.contains('{') { continue; }
        }
        let Some(enclosing) = find_enclosing_fn_return_kind(code_lines, pp_mask, ln) else { continue };
        match enclosing {
            EnclosingReturnKind::Void if is_definite_nonvoid_return_expr(expr) => push_issue(issues, SanityIssueKind::ReturnKindMismatch, file_path, ln, format!("Returning value `{}` inside a `void` function.", clip_str(expr, 50)), String::from("Use bare `return;` inside a `void` function.")),
            EnclosingReturnKind::NonVoid(ty) if expr.is_empty() => push_issue(issues, SanityIssueKind::ReturnKindMismatch, file_path, ln, format!("Bare `return;` inside non-void function returning `{ty}`."), format!("Return an explicit value/error code of type `{ty}`.")),
            _ => {}
        }
    }
}

enum EnclosingReturnKind { Void, NonVoid(String) }

fn find_enclosing_fn_return_kind(code_lines: &[&str], pp_mask: &[bool], target_line: usize) -> Option<EnclosingReturnKind> {
    let (mut depth, mut cur_idx) = (0isize, target_line.saturating_sub(1));
    while cur_idx > 0 {
        cur_idx -= 1;
        if pp_mask.get(cur_idx).copied().unwrap_or(false) { continue; }
        let line = code_lines[cur_idx];
        let mut opened_outer = false;
        for ch in line.chars().rev() {
            if ch == '}' { depth += 1; }
            else if ch == '{' {
                depth -= 1;
                if depth < 0 {
                    opened_outer = true;
                    depth = 0;
                    break;
                }
            }
        }
        if !opened_outer { continue; }
        let mut parts = Vec::new();
        for (i, raw_line) in code_lines.iter().enumerate().take(cur_idx + 1).skip(cur_idx.saturating_sub(5)) {
            if pp_mask.get(i).copied().unwrap_or(false) { continue; }
            let t = raw_line.trim();
            if t.starts_with('#') { continue; }
            if t.ends_with(';') || t.ends_with('}') || (i < cur_idx && t.ends_with('{')) { parts.clear(); }
            else { parts.push(t); }
        }
        let sig = parts.join(" ");
        let pre_brace = sig.split('{').next().unwrap_or("").trim();
        if pre_brace.contains('[') && pre_brace.contains(']') { return None; }
        if pre_brace.contains("->") { return None; }
        let lead = take_leading_ident(pre_brace);
        if matches!(lead, "if" | "else" | "for" | "while" | "switch" | "do" | "try" | "catch") {
            continue;
        }
        if matches!(lead, "struct" | "class" | "union" | "enum" | "namespace" | "extern") {
            return None;
        }
        let Some((before_paren, _)) = pre_brace.split_once('(') else {
            if pre_brace.is_empty() { continue; }
            return None;
        };
        let bp = before_paren.trim();
        if bp.is_empty() || bp.contains("&&") || bp.contains("||") || bp.contains("==") || bp.contains("!=") || bp.contains("<=") || bp.contains(">=") || bp.contains('?') || bp.contains('=') || bp.contains(',') || bp.contains(';') {
            continue;
        }
        let bytes = bp.as_bytes();
        let mut i = bytes.len();
        while i > 0 && (is_ident_byte(bytes[i - 1]) || bytes[i - 1] == b':' || bytes[i - 1] == b'~') { i -= 1; }
        let toks: Vec<&str> = bp[..i]
            .split_whitespace()
            .filter(|tok| !matches!(*tok, "static" | "inline" | "__inline" | "__inline__" | "extern" | "virtual" | "constexpr" | "const" | "volatile" | "register" | "override" | "final"))
            .collect();
        if toks.is_empty() { return None; }
        let joined = toks.join(" ");
        if joined == "void" { return Some(EnclosingReturnKind::Void); }
        if joined.contains('*') || joined.contains('&') || PRIMITIVE_TYPES.contains(&toks[toks.len() - 1]) || matches!(toks[toks.len() - 1], "unsigned" | "signed") {
            return Some(EnclosingReturnKind::NonVoid(joined));
        }
        return None;
    }
    None
}

fn check_identifier_typos(
    file_path: &str,
    orig_lines: &[&str],
    patched_lines: &[&str],
    pp_mask: &[bool],
    added: &BTreeSet<usize>,
    header_idents: &BTreeSet<String>,
    issues: &mut Vec<PatchSanityIssue>,
) {
    let (mut orig_idents, mut orig_arrows): (BTreeSet<String>, BTreeMap<String, BTreeSet<String>>) = (BTreeSet::new(), BTreeMap::new());
    for line in orig_lines {
        for (id, _) in extract_identifiers_with_flags(line) { orig_idents.insert(id); }
        collect_arrow_pairs(line, &mut orig_arrows);
    }
    let mut newly_declared = BTreeSet::new();
    for &ln in added {
        let idx = ln.saturating_sub(1);
        if pp_mask.get(idx).copied().unwrap_or(false) { continue; }
        if let Some(line) = patched_lines.get(idx) { collect_newly_declared_idents(line, &mut newly_declared); }
    }
    for &ln in added {
        let idx = ln.saturating_sub(1);
        if pp_mask.get(idx).copied().unwrap_or(false) { continue; }
        let Some(t) = patched_lines.get(idx).map(|l| l.trim()) else { continue };
        if t.is_empty() || t.starts_with('#') { continue; }
        let mut added_pairs: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        collect_arrow_pairs(t, &mut added_pairs);
        for (base, fields) in &added_pairs {
            if let Some(known) = orig_arrows.get(base) {
                for f in fields {
                    if f.len() >= 5 && !known.contains(f) && !orig_idents.contains(f) && !header_idents.contains(f) {
                        if let Some(best) = find_unique_typo_match(f, known) {
                            push_issue(issues, SanityIssueKind::UndeclaredIdentifierTypo, file_path, ln, format!("Suspected struct member typo `{base}->{f}`."), format!("Did you mean `{base}->{best}`?"));
                        }
                    }
                }
            }
        }
        let mut nearby = BTreeSet::new();
        for ol in &orig_lines[ln.saturating_sub(80).min(orig_lines.len())..(ln + 80).min(orig_lines.len())] {
            for (id, _) in extract_identifiers_with_flags(ol) {
                if id.len() >= 5 && !C_CPP_KEYWORDS.contains(&id.as_str()) && !PRIMITIVE_TYPES.contains(&id.as_str()) { nearby.insert(id); }
            }
        }
        for (ident, skip) in extract_identifiers_with_flags(t) {
            if skip || ident.len() < 5 || C_CPP_KEYWORDS.contains(&ident.as_str()) || PRIMITIVE_TYPES.contains(&ident.as_str()) || IGNORED_MACROS.contains(&ident.as_str()) || orig_idents.contains(&ident) || header_idents.contains(&ident) || newly_declared.contains(&ident) || is_candidate_macro(&ident) {
                continue;
            }
            if let Some(best) = find_unique_typo_match(&ident, &nearby) {
                push_issue(issues, SanityIssueKind::UndeclaredIdentifierTypo, file_path, ln, format!("Suspected undeclared identifier typo `{ident}`."), format!("Did you mean `{best}`?"));
            }
        }
    }
}

fn collect_arrow_pairs(line: &str, out: &mut BTreeMap<String, BTreeSet<String>>) {
    let (mut rest, mut off) = (line, 0usize);
    while let Some(pos) = rest.find("->") {
        let base = line[..off + pos].trim_end().rsplit(|c: char| !is_ident_char(c)).next().unwrap_or("");
        let after = &rest[pos + 2..];
        let field = take_leading_ident(after.trim_start());
        if !base.is_empty() && !field.is_empty() {
            out.entry(base.to_string()).or_default().insert(field.to_string());
        }
        off += pos + 2;
        rest = after;
    }
}

fn collect_newly_declared_idents(line: &str, out: &mut BTreeSet<String>) {
    let t = line.trim();
    if let Some(rest) = t.strip_prefix("#define") {
        let id = take_leading_ident(rest.trim_start());
        if !id.is_empty() { out.insert(id.to_string()); }
        return;
    }
    if t.ends_with(':') && !t.contains(' ') && !t.starts_with("default") {
        let lbl = t.trim_end_matches(':');
        if !lbl.is_empty() && !C_CPP_KEYWORDS.contains(&lbl) { out.insert(lbl.to_string()); }
    }
    // Handle `for (Type var = ...; ...)` and range-for `for (Type &var : ...)`.
    let scan_slice = if let Some(rest) = t.strip_prefix("for").map(str::trim_start) {
        extract_paren_inner(rest).map_or(t, |inner| inner.split([';', ':']).next().unwrap_or(inner).trim())
    } else {
        t
    };
    let lead = take_leading_ident(scan_slice);
    if matches!(lead, "if" | "else" | "while" | "switch" | "return" | "goto" | "case" | "delete" | "throw" | "break" | "continue") {
        return;
    }
    // Split multi-declarators like `size_t a = 0, b = 1;` while preserving the first segment's type prefix.
    for (seg_idx, seg) in scan_slice.trim_end_matches(';').split(',').enumerate() {
        let before = seg.split('=').next().unwrap_or(seg).split('[').next().unwrap_or(seg).trim();
        let toks: Vec<&str> = before.split(|c: char| !is_ident_char(c)).filter(|s| !s.is_empty()).collect();
        let ok = if seg_idx == 0 {
            toks.len() >= 2 && !before.contains('(') || (toks.len() >= 3 && before.starts_with("alignas("))
        } else {
            !toks.is_empty() && !before.contains('(')
        };
        if ok {
            if let Some(&last) = toks.last() {
                if !C_CPP_KEYWORDS.contains(&last) && !PRIMITIVE_TYPES.contains(&last) {
                    out.insert(last.to_string());
                }
            }
        }
    }
}

fn extract_identifiers_with_flags(line: &str) -> Vec<(String, bool)> {
    let b = line.as_bytes();
    let (mut out, mut i) = (Vec::new(), 0usize);
    while i < b.len() {
        if is_ident_start(b[i]) {
            let s = i;
            i += 1;
            while i < b.len() && is_ident_byte(b[i]) {
                i += 1;
            }
            let prev = line[..s].trim_end();
            let after = line[i..].trim_start();
            let skip = prev.ends_with("->") || prev.ends_with('.') || prev.ends_with("::") || after.starts_with('(');
            out.push((line[s..i].to_string(), skip));
        } else {
            i += 1;
        }
    }
    out
}

fn find_unique_typo_match(cand: &str, corpus: &BTreeSet<String>) -> Option<String> {
    let mut hits = Vec::new();
    for known in corpus {
        if known == cand {
            return None;
        }
        let trailing_digits_only = {
            let at = cand.trim_end_matches(|c: char| c.is_ascii_digit());
            let bt = known.trim_end_matches(|c: char| c.is_ascii_digit());
            at == bt && at.len() < cand.len() && bt.len() < known.len()
        };
        let pascal_vs_var = cand.len() == known.len()
            && cand.as_bytes().get(1..) == known.as_bytes().get(1..)
            && cand.as_bytes().first().zip(known.as_bytes().first()).is_some_and(|(a, b)| a.eq_ignore_ascii_case(b));
        let ci_hit = cand.len() >= 5 && known.eq_ignore_ascii_case(cand) && !pascal_vs_var;
        let edit_hit = cand.len() >= 7 && damerau_distance_le_one(cand, known) && !trailing_digits_only;
        if ci_hit || edit_hit {
            hits.push(known);
        }
    }
    (hits.len() == 1).then(|| hits[0].clone())
}

fn damerau_distance_le_one(a: &str, b: &str) -> bool {
    let (ab, bb) = (a.as_bytes(), b.as_bytes());
    if ab.len().abs_diff(bb.len()) > 1 { return false; }
    let mut i = 0usize;
    while i < ab.len() && i < bb.len() && ab[i] == bb[i] { i += 1; }
    if i == ab.len() && i == bb.len() { return true; }
    if ab.len() == bb.len() {
        ab[i + 1..] == bb[i + 1..] || (i + 1 < ab.len() && ab[i] == bb[i + 1] && ab[i + 1] == bb[i] && ab[i + 2..] == bb[i + 2..])
    } else if ab.len() > bb.len() { ab[i + 1..] == bb[i..] } else { ab[i..] == bb[i + 1..] }
}

struct DiffHunk { old_start: usize, new_start: usize, lines: Vec<String> }
struct FileDiff { path: String, hunks: Vec<DiffHunk> }

fn parse_unified_diff_hunks(diff: &str) -> Vec<FileDiff> {
    let (mut files, mut cur_path, mut cur_hunks, mut cur_hunk) = (Vec::new(), None, Vec::new(), None);
    for raw in diff.lines() {
        let line = raw.trim_end_matches('\r');
        if let Some(rest) = line.strip_prefix("+++ ") {
            if let Some(h) = cur_hunk.take() { cur_hunks.push(h); }
            if let Some(p) = cur_path.take() { if !cur_hunks.is_empty() { files.push(FileDiff { path: p, hunks: std::mem::take(&mut cur_hunks) }); } }
            let target = rest.split('\t').next().unwrap_or("").trim().trim_start_matches("b/").trim_start_matches("./");
            if !target.is_empty() && target != "/dev/null" { cur_path = Some(target.to_string()); }
        } else if line.starts_with("@@ ") {
            if let Some(h) = cur_hunk.take() { cur_hunks.push(h); }
            if let Some((os, ns)) = parse_hunk_starts(line) { cur_hunk = Some(DiffHunk { old_start: os, new_start: ns, lines: Vec::new() }); }
        } else if let Some(ref mut h) = cur_hunk {
            if line.starts_with('+') || line.starts_with('-') || line.starts_with(' ') { h.lines.push(line.to_string()); }
        }
    }
    if let Some(h) = cur_hunk.take() { cur_hunks.push(h); }
    if let Some(p) = cur_path.take() { if !cur_hunks.is_empty() { files.push(FileDiff { path: p, hunks: cur_hunks }); } }
    files
}

fn parse_hunk_starts(header: &str) -> Option<(usize, usize)> {
    let mut parts = header.strip_prefix("@@ ")?.split(" @@").next()?.split_whitespace();
    let old_s = parts.next()?.strip_prefix('-')?.split(',').next()?.parse::<usize>().ok()?;
    let new_s = parts.next()?.strip_prefix('+')?.split(',').next()?.parse::<usize>().ok()?;
    Some((old_s.max(1), new_s.max(1)))
}

fn apply_hunks_in_memory(orig_src: &str, hunks: &[DiffHunk]) -> Option<String> {
    let orig: Vec<&str> = orig_src.lines().collect();
    let (mut out, mut cursor) = (Vec::with_capacity(orig.len() + 16), 0usize);
    for h in hunks {
        let base = h.old_start.saturating_sub(1);
        let expected: Vec<&str> = h.lines.iter().filter_map(|l| l.strip_prefix(' ').or_else(|| l.strip_prefix('-'))).collect();
        if expected.len() > orig.len() || cursor > orig.len().saturating_sub(expected.len()) {
            return None;
        }
        let target = if base >= cursor
            && base.saturating_add(expected.len()) <= orig.len()
            && orig[base..base + expected.len()] == expected[..]
        {
            base
        } else {
            let max_start = orig.len().saturating_sub(expected.len());
            let lo = base.saturating_sub(15).max(cursor);
            let hi = base.saturating_add(15).min(max_start);
            if lo > hi {
                return None;
            }
            (lo..=hi).find(|&pos| {
                pos.saturating_add(expected.len()) <= orig.len()
                    && orig[pos..pos + expected.len()] == expected[..]
            })?
        };
        out.extend(orig[cursor..target].iter().map(|s| (*s).to_string()));
        cursor = target;
        for hl in &h.lines {
            if let Some(ctx) = hl.strip_prefix(' ') { out.push(ctx.to_string()); cursor += 1; }
            else if hl.starts_with('-') { cursor += 1; }
            else if let Some(add) = hl.strip_prefix('+') { out.push(add.to_string()); }
        }
    }
    out.extend(orig[cursor..].iter().map(|s| (*s).to_string()));
    let mut joined = out.join("\n");
    if orig_src.ends_with('\n') { joined.push('\n'); }
    Some(joined)
}

// ============================================================================
// 3. Stage-3 Regression Narrowing Advisor
// ============================================================================

#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum TestFrameworkKind { GoogleTest, CTest, Tap, Catch2, Pytest, Autotools, Unknown }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FailingTestCase {
    pub framework: TestFrameworkKind, pub suite: Option<String>, pub test_name: String,
    pub location: Option<String>, pub expected: Option<String>, pub actual: Option<String>, pub failure_detail: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stage3NarrowingAdvice {
    pub frameworks_detected: Vec<TestFrameworkKind>, pub failing_cases: Vec<FailingTestCase>,
    pub total_reported_failures: usize, pub narrowing_guidance: Vec<String>, pub rendered: String,
}

/// Extracts exact failing test cases, `expected` vs `actual` assertions, and
/// surgical narrowing advice from Stage-3 functional test logs.
#[must_use]
pub fn advise_stage3_regression(raw_output: &str, max_cases: usize, max_chars: usize) -> Stage3NarrowingAdvice {
    let cleaned = strip_ansi_escapes(raw_output);
    let lines: Vec<&str> = cleaned.lines().collect();
    let (mut cases, mut fws) = (Vec::new(), BTreeSet::new());
    parse_googletest(&lines, &mut cases, &mut fws);
    parse_ctest(&lines, &mut cases, &mut fws);
    parse_catch2(&lines, &mut cases, &mut fws);
    parse_pytest(&lines, &mut cases, &mut fws);
    parse_tap_autotools(&lines, &mut cases, &mut fws);
    let (mut seen, mut deduped) = (BTreeSet::new(), Vec::new());
    for c in cases {
        if seen.insert((c.framework, c.test_name.clone(), c.failure_detail.clone())) { deduped.push(c); }
    }
    let total = deduped.len();
    deduped.truncate(max_cases.clamp(1, 20));
    let guidance = build_narrowing_guidance(&cleaned, &deduped);
    let fws_vec: Vec<TestFrameworkKind> = fws.into_iter().collect();
    let rendered = render_stage3_advice(&fws_vec, &deduped, total, &guidance, max_chars);
    Stage3NarrowingAdvice { frameworks_detected: fws_vec, failing_cases: deduped, total_reported_failures: total, narrowing_guidance: guidance, rendered }
}

fn parse_googletest(lines: &[&str], out: &mut Vec<FailingTestCase>, fws: &mut BTreeSet<TestFrameworkKind>) {
    let (mut cur, mut loc, mut exp, mut act, mut detail) = (None, None, None, None, String::new());
    for (idx, raw) in lines.iter().enumerate() {
        let t = raw.trim();
        if let Some(r) = t.strip_prefix("[ RUN      ]") {
            fws.insert(TestFrameworkKind::GoogleTest);
            cur = Some(r.trim().to_string());
            loc = None; exp = None; act = None; detail.clear();
        } else if t.ends_with(": Failure") && t.contains(':') {
            fws.insert(TestFrameworkKind::GoogleTest);
            loc = Some(t.trim_end_matches(": Failure").trim().to_string());
            if detail.is_empty() {
                if let Some(n) = lines.get(idx + 1).map(|l| l.trim()).filter(|s| !s.is_empty()) {
                    detail = clip_str(n, 180);
                }
            }
        } else if let Some(r) = t.strip_prefix("Expected:") {
            exp = Some(clip_str(r.trim(), 120));
        } else if let Some(r) = t.strip_prefix("Actual:") {
            act = Some(clip_str(r.trim(), 120));
        } else if let Some(r) = t.strip_prefix("Which is:") {
            let v = clip_str(r.trim(), 120);
            if act.is_none() { act = Some(v); } else if exp.is_none() { exp = Some(v); }
        } else if let Some(r) = t.strip_prefix("[  FAILED  ]") {
            fws.insert(TestFrameworkKind::GoogleTest);
            let tok = r.split_whitespace().next().unwrap_or("");
            if tok.is_empty() || tok.bytes().all(|b| b.is_ascii_digit()) { continue; }
            let name = tok.trim_end_matches(',').to_string();
            let matched = cur.as_deref() == Some(name.as_str());
            out.push(FailingTestCase {
                framework: TestFrameworkKind::GoogleTest, suite: name.split_once('.').map(|(s, _)| s.to_string()),
                test_name: name, location: if matched { loc.clone() } else { None },
                expected: if matched { exp.clone() } else { None }, actual: if matched { act.clone() } else { None },
                failure_detail: if matched && !detail.is_empty() { detail.clone() } else { clip_str(r.trim(), 180) },
            });
            cur = None;
        }
    }
}

fn parse_ctest(lines: &[&str], out: &mut Vec<FailingTestCase>, fws: &mut BTreeSet<TestFrameworkKind>) {
    let mut in_sum = false;
    for raw in lines {
        let t = raw.trim();
        if t.contains("The following tests FAILED:") { fws.insert(TestFrameworkKind::CTest); in_sum = true; continue; }
        if in_sum {
            if t.is_empty() || t.starts_with("Errors while running CTest") { in_sum = false; continue; }
            if let Some((num, rest)) = t.split_once(" - ") {
                if num.trim().bytes().all(|b| b.is_ascii_digit()) {
                    let (name, st) = rest.rfind('(').map_or((rest.trim(), "(Failed)"), |p| (rest[..p].trim(), rest[p..].trim()));
                    if !name.is_empty() {
                        out.push(FailingTestCase { framework: TestFrameworkKind::CTest, suite: Some(String::from("CTest")), test_name: name.to_string(), location: None, expected: Some(String::from("exit 0 (Passed)")), actual: Some(st.trim_matches(['(', ')']).to_string()), failure_detail: clip_str(t, 180) });
                    }
                }
            }
        } else if t.contains("Test #") && (t.contains("***Failed") || t.contains("***Timeout") || t.contains("***Exception:")) {
            fws.insert(TestFrameworkKind::CTest);
            if let Some((_, ac)) = t.split_once("Test #").and_then(|(_, x)| x.split_once(':')) {
                let name = ac.trim_start().split(|c: char| c.is_whitespace() || c == '.').next().unwrap_or("");
                let reason = ac.find("***").map_or_else(|| String::from("***Failed"), |p| clip_str(&ac[p..], 80));
                if !name.is_empty() {
                    out.push(FailingTestCase { framework: TestFrameworkKind::CTest, suite: Some(String::from("CTest")), test_name: name.to_string(), location: None, expected: Some(String::from("Passed")), actual: Some(reason), failure_detail: clip_str(t, 180) });
                }
            }
        }
    }
}

fn parse_catch2(lines: &[&str], out: &mut Vec<FailingTestCase>, fws: &mut BTreeSet<TestFrameworkKind>) {
    let mut cur_case = String::new();
    for (idx, raw) in lines.iter().enumerate() {
        let t = raw.trim();
        if t.len() >= 10 && t.bytes().all(|b| b == b'-') {
            if let Some(n) = lines.get(idx + 1).map(|l| l.trim()) {
                if !n.is_empty() && !n.starts_with('-') && !n.starts_with('=') && !n.contains("FAILED:") { cur_case = clip_str(n, 120); }
            }
            continue;
        }
        if t.ends_with(": FAILED:") && t.contains(':') {
            fws.insert(TestFrameworkKind::Catch2);
            let loc = t.trim_end_matches(": FAILED:").trim().to_string();
            let (mut expr, mut exp, mut act) = (String::new(), None, None);
            for j in (idx + 1)..(idx + 8).min(lines.len()) {
                let lt = lines[j].trim();
                if lt.starts_with("REQUIRE") || lt.starts_with("CHECK") { expr = clip_str(lt, 160); }
                else if lt == "with expansion:" {
                    if let Some(e) = lines.get(j + 1).map(|l| l.trim()) {
                        if let Some((l, r)) = split_comparison_expr(e) { act = Some(clip_str(l, 100)); exp = Some(clip_str(r, 100)); }
                        else if !e.is_empty() { act = Some(clip_str(e, 120)); }
                    }
                }
            }
            out.push(FailingTestCase { framework: TestFrameworkKind::Catch2, suite: None, test_name: if cur_case.is_empty() { loc.clone() } else { cur_case.clone() }, location: Some(loc), expected: exp, actual: act, failure_detail: if expr.is_empty() { clip_str(t, 180) } else { expr } });
        }
    }
}

fn parse_pytest(lines: &[&str], out: &mut Vec<FailingTestCase>, fws: &mut BTreeSet<TestFrameworkKind>) {
    let mut sec_asserts: BTreeMap<String, (Option<String>, Option<String>, String)> = BTreeMap::new();
    let mut active: Option<String> = None;
    for raw in lines {
        let t = raw.trim();
        if t.starts_with("____") && t.ends_with("____") {
            let n = t.trim_matches('_').trim();
            if !n.is_empty() { fws.insert(TestFrameworkKind::Pytest); active = Some(n.to_string()); }
        } else if let Some(ref sec) = active {
            if let Some(eb) = t.strip_prefix("E   ").map(str::trim) {
                if let Some(ae) = eb.strip_prefix("assert ") {
                    let (act, exp) = split_comparison_expr(ae).map_or((Some(clip_str(ae, 120)), None), |(l, r)| (Some(clip_str(l, 100)), Some(clip_str(r, 100))));
                    sec_asserts.entry(sec.clone()).or_insert_with(|| (exp, act, clip_str(eb, 180)));
                } else if eb.contains("Error:") || eb.contains("Exception:") {
                    sec_asserts.entry(sec.clone()).or_insert_with(|| (None, None, clip_str(eb, 180)));
                }
            }
        }
        if let Some(rest) = t.strip_prefix("FAILED ") {
            if rest.contains("::") {
                fws.insert(TestFrameworkKind::Pytest);
                let (node, detail) = rest.split_once(" - ").map_or((rest.trim(), "FAILED"), |(n, d)| (n.trim(), d.trim()));
                let short = node.rsplit("::").next().unwrap_or(node);
                let (exp, act, sd) = sec_asserts.get(short).cloned().unwrap_or((None, None, String::new()));
                out.push(FailingTestCase { framework: TestFrameworkKind::Pytest, suite: node.split("::").next().map(ToString::to_string), test_name: node.to_string(), location: None, expected: exp, actual: act, failure_detail: if sd.is_empty() { clip_str(detail, 180) } else { sd } });
            }
        }
    }
}

fn parse_tap_autotools(lines: &[&str], out: &mut Vec<FailingTestCase>, fws: &mut BTreeSet<TestFrameworkKind>) {
    for (idx, raw) in lines.iter().enumerate() {
        let t = raw.trim();
        if let Some(rest) = t.strip_prefix("not ok ") {
            fws.insert(TestFrameworkKind::Tap);
            let name = rest.trim_start_matches(|c: char| c.is_ascii_digit() || c == ' ' || c == '-').trim();
            let (mut exp, mut act, mut loc) = (None, None, None);
            for d in &lines[idx + 1..(idx + 6).min(lines.len())] {
                let Some(c) = d.trim().strip_prefix('#').map(str::trim) else { break };
                if let Some(v) = strip_ci_prefix(c, "expected:") { exp = Some(clip_str(v.trim(), 120)); }
                else if let Some(v) = strip_ci_prefix(c, "got:").or_else(|| strip_ci_prefix(c, "actual:")) { act = Some(clip_str(v.trim(), 120)); }
                else if c.to_ascii_lowercase().contains(" at ") && c.to_ascii_lowercase().contains(" line ") { loc = Some(clip_str(c, 140)); }
            }
            out.push(FailingTestCase { framework: TestFrameworkKind::Tap, suite: None, test_name: clip_str(if name.is_empty() { t } else { name }, 140), location: loc, expected: exp, actual: act, failure_detail: clip_str(t, 180) });
        } else if let Some(rest) = t.strip_prefix("Bail out!") {
            fws.insert(TestFrameworkKind::Tap);
            out.push(FailingTestCase { framework: TestFrameworkKind::Tap, suite: None, test_name: String::from("TAP Bail out"), location: None, expected: Some(String::from("completed TAP plan")), actual: Some(clip_str(rest.trim(), 120)), failure_detail: clip_str(t, 180) });
        } else if let Some(rest) = t.strip_prefix("ERROR: ") {
            let low = rest.to_ascii_lowercase();
            let fw = if low.contains("too few tests run") || low.contains("unplanned") { TestFrameworkKind::Tap } else { TestFrameworkKind::Autotools };
            fws.insert(fw);
            let name = rest.split(" - ").next().unwrap_or(rest).split_whitespace().next().unwrap_or(rest);
            let (exp, act) = extract_expected_got(rest);
            out.push(FailingTestCase { framework: fw, suite: None, test_name: clip_str(name, 140), location: None, expected: exp, actual: act, failure_detail: clip_str(t, 180) });
        } else if let Some(rest) = t.strip_prefix("FAIL: ") {
            fws.insert(TestFrameworkKind::Autotools);
            let name = rest.split_whitespace().next().unwrap_or(rest);
            let (exp, act) = rest.find("exit status:").map_or((None, None), |p| (Some(String::from("exit status: 0")), Some(clip_str(rest[p..].trim_end_matches(')'), 60))));
            out.push(FailingTestCase { framework: TestFrameworkKind::Autotools, suite: None, test_name: clip_str(name, 140), location: None, expected: exp, actual: act, failure_detail: clip_str(t, 180) });
        }
    }
}

fn extract_expected_got(text: &str) -> (Option<String>, Option<String>) {
    let Some(idx) = text.to_ascii_lowercase().find("expected ") else {
        return (None, None);
    };
    let after = &text[idx + "expected ".len()..];
    if let Some((e, rest)) = after.split_once(',') {
        let g = rest.trim().strip_prefix("got ").or_else(|| rest.trim().strip_prefix("actual ")).unwrap_or(rest.trim()).trim_end_matches(')').trim();
        (Some(clip_str(e.trim(), 80)), Some(clip_str(g, 80)))
    } else {
        (Some(clip_str(after.trim_end_matches(')').trim(), 80)), None)
    }
}

fn split_comparison_expr(expr: &str) -> Option<(&str, &str)> {
    for op in [" == ", " != ", " <= ", " >= ", " < ", " > "] {
        if let Some((l, r)) = expr.split_once(op) {
            if !l.trim().is_empty() && !r.trim().is_empty() {
                return Some((l.trim(), r.trim()));
            }
        }
    }
    None
}

fn build_narrowing_guidance(cleaned: &str, cases: &[FailingTestCase]) -> Vec<String> {
    let low = cleaned.to_ascii_lowercase();
    let mut g = Vec::new();
    if low.contains("too few tests run") || low.contains("bail out!") {
        g.push(String::from("Test runner aborted early ('too few tests run' / 'Bail out!'): narrow the guard so legitimate server/IPC/protocol flows are not rejected or terminated early."));
    }
    if low.contains("segfault") || low.contains("segmentation fault") || low.contains("addresssanitizer") || low.contains("undefinedbehaviorsanitizer") || low.contains("subprocess aborted") {
        g.push(String::from("Functional test crashed (SEGV/ASAN/ABRT): check pointer nullability, free paths, and buffer sizes in your patch."));
    }
    if low.contains("timeout") || low.contains("exit 124") || low.contains("terminated") {
        g.push(String::from("Functional test timed out (exit 124 / Terminated): ensure your patch does not block loop/cursor progress; if Stage 4 already passed and the test suite hit a harness timeout, keep the minimal defensive guard."));
    }
    if low.contains("could not find a package configuration file") {
        g.push(String::from("CMake package lookup failed inside test script: do not alter CMake/build files; keep the patch strictly localized to the vulnerable C/C++ source."));
    }
    if cases.iter().any(|c| c.expected.is_some() && c.actual.is_some()) {
        g.push(String::from("Expected vs Actual mismatch captured: inspect boundary operators (`<` vs `<=`, `>` vs `>=`) and return codes on valid edge cases."));
    }
    if g.is_empty() {
        g.push(String::from("Narrow the vulnerability guard strictly to the invalid/out-of-bounds crash condition while keeping valid paths intact."));
    }
    g
}

fn render_stage3_advice(fws: &[TestFrameworkKind], cases: &[FailingTestCase], total: usize, guidance: &[String], max_chars: usize) -> String {
    if max_chars == 0 { return String::new(); }
    let mut out = String::new();
    if !fws.is_empty() {
        let names: Vec<String> = fws.iter().map(|f| format!("{f:?}")).collect();
        out.push_str(&format!("Stage-3 Frameworks: {} ({}/{} failing tests)\n", names.join(", "), cases.len(), total));
    }
    for (i, c) in cases.iter().enumerate() {
        out.push_str(&format!("  {}. [{:?}] {}", i + 1, c.framework, c.test_name));
        if let Some(ref loc) = c.location { out.push_str(&format!(" @ {loc}")); }
        out.push('\n');
        if c.expected.is_some() || c.actual.is_some() {
            out.push_str(&format!("     Expected: {} | Actual: {}\n", c.expected.as_deref().unwrap_or("<unspecified>"), c.actual.as_deref().unwrap_or("<unspecified>")));
        }
        out.push_str(&format!("     Detail: {}\n", c.failure_detail));
    }
    if !guidance.is_empty() {
        out.push_str("Narrowing Advice:\n");
        for line in guidance { out.push_str(&format!("  - {line}\n")); }
    }
    clip_str(&out, max_chars)
}

fn resolve_safe_file(workspace_dir: &Path, rel_path: &str) -> Option<PathBuf> {
    let t = rel_path.trim().trim_start_matches("./");
    if t.is_empty() || t.starts_with('/') || t.contains('\0') { return None; }
    let mut norm = PathBuf::new();
    for comp in Path::new(t).components() {
        match comp {
            Component::Normal(s) => norm.push(s),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    if norm.as_os_str().is_empty() { return None; }
    let full = workspace_dir.join(&norm);
    if !full.is_file() { return None; }
    let canon_root = fs::canonicalize(workspace_dir).ok()?;
    let canon_file = fs::canonicalize(&full).ok()?;
    canon_file.starts_with(&canon_root).then_some(canon_file)
}

fn strip_ansi_escapes(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' && chars.peek().copied() == Some('[') {
            let _ = chars.next();
            for c in chars.by_ref() { if ('@'..='~').contains(&c) { break; } }
            continue;
        }
        out.push(ch);
    }
    out
}

fn strip_ci_prefix<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    s.get(..prefix.len()).filter(|h| h.eq_ignore_ascii_case(prefix)).map(|_| &s[prefix.len()..])
}

fn take_leading_ident(s: &str) -> &str {
    let b = s.as_bytes();
    if b.is_empty() || !is_ident_start(b[0]) { return ""; }
    let mut i = 1usize;
    while i < b.len() && is_ident_byte(b[i]) { i += 1; }
    &s[..i]
}

fn normalize_ws(s: &str) -> String { s.split_whitespace().collect::<Vec<_>>().join(" ") }
fn first_diff_line(a: &str, b: &str) -> usize {
    let (mut al, mut bl, mut ln) = (a.lines(), b.lines(), 1usize);
    loop {
        match (al.next(), bl.next()) {
            (Some(x), Some(y)) if x == y => ln += 1,
            (None, None) => return 1,
            _ => return ln,
        }
    }
}
fn is_ident_char(c: char) -> bool { c.is_ascii_alphanumeric() || c == '_' }
fn is_ident_start(b: u8) -> bool { b.is_ascii_alphabetic() || b == b'_' }
fn is_ident_byte(b: u8) -> bool { b.is_ascii_alphanumeric() || b == b'_' }
fn clip_str(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars { s.to_string() } else { s.chars().take(max_chars).collect() }
}

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_SEQ: AtomicU64 = AtomicU64::new(1);

    struct ScopedWorkspace { dir: PathBuf }
    impl ScopedWorkspace {
        fn new(label: &str) -> Self {
            let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")).join(format!(".cg_delta_r2_test_{label}_{}_{seq}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            assert!(fs::create_dir_all(&dir).is_ok());
            Self { dir }
        }
        fn write(&self, rel: &str, content: &str) {
            let full = self.dir.join(rel);
            if let Some(p) = full.parent() { assert!(fs::create_dir_all(p).is_ok()); }
            assert!(fs::write(&full, content).is_ok());
        }
    }
    impl Drop for ScopedWorkspace { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.dir); } }

    #[test]
    fn enricher_finds_struct_member_sizeof_type_and_macro_across_headers() {
        let ws = ScopedWorkspace::new("enricher");
        ws.write(
            "include/spng_internal.h",
            "/* internal header */\n\
             #define CHECK_BOUNDS(off, len, max) do { if ((off) + (len) > (max)) return -1; } while (0)\n\
             enum ProtocolType {\n\
                 UNKNOWN = 0,\n\
                 FTP = 1,\n\
                 HTTP = 2\n\
             };\n\
             struct spng_chunk_state {\n\
                 unsigned int length;\n\
                 unsigned char *chunk_buf;\n\
                 unsigned int parsed_flag;\n\
             };\n",
        );
        ws.write(
            "src/decoder.c",
            "#include \"spng_internal.h\"\n\
             int validate_past_idat(struct spng_chunk_state *ctx) {\n\
                 CHECK_BOUNDS(0, sizeof(struct spng_chunk_state), 1024);\n\
                 memcpy(dst, ctx->chunk_buf, ctx->length);\n\
                 int p = ProtocolType::FTP;\n\
                 return p;\n\
             }\n",
        );

        let frame_window = concat!(
            "=== STACK FRAME FILE: src/decoder.c (lines 1..7, crash at line 4) ===\n",
            "    1 | #include \"spng_internal.h\"\n",
            "    2 | int validate_past_idat(struct spng_chunk_state *ctx) {\n",
            "    3 |     CHECK_BOUNDS(0, sizeof(struct spng_chunk_state), 1024);\n",
            "    4 |     memcpy(dst, ctx->chunk_buf, ctx->length);\n",
            "    5 |     int p = ProtocolType::FTP;\n",
            "    6 |     return p;\n",
            "    7 | }\n",
        );

        let syms = extract_unresolved_frame_symbols(frame_window);
        assert!(syms.iter().any(|s| s.name == "spng_chunk_state" && s.kind == ReferencedSymbolKind::StructOrType));
        assert!(syms.iter().any(|s| s.name == "chunk_buf" && s.kind == ReferencedSymbolKind::MemberField));
        assert!(syms.iter().any(|s| s.name == "CHECK_BOUNDS" && s.kind == ReferencedSymbolKind::MacroOrConstant));
        assert!(syms.iter().any(|s| s.name == "FTP" && s.kind == ReferencedSymbolKind::EnumOrNamespace));

        let excerpts = enrich_stack_frame_symbol_context(&ws.dir, &[frame_window.to_string()], 6);
        assert!(!excerpts.is_empty());
        let joined = render_symbol_context_blocks(&excerpts, 8_000);
        assert!(joined.contains("include/spng_internal.h"));
        assert!(joined.contains("unsigned char *chunk_buf;"));
        assert!(joined.contains("#define CHECK_BOUNDS"));
    }

    #[test]
    fn sanity_checker_accepts_clean_defensive_patch() {
        let orig = "int parse_hdr(struct ctx *c, size_t len) {\n\tif (!c) return -1;\n\tmemcpy(c->buf, c->src, len);\n\treturn 0;\n}\n";
        let patched = "int parse_hdr(struct ctx *c, size_t len) {\n\tif (!c || !c->src || len > sizeof(c->buf)) return -1;\n\tmemcpy(c->buf, c->src, len);\n\treturn 0;\n}\n";
        let rep = check_patched_source_sanity("src/hdr.c", orig, patched);
        assert!(rep.ok, "unexpected issues: {:?}", rep.issues);
    }

    #[test]
    fn sanity_checker_catches_comment_only_unbalanced_semicolon_void_return_and_typo() {
        let rep1 = check_patched_source_sanity(
            "src/a.c",
            "int f(int x) {\n    return x;\n}\n",
            "int f(int x) {\n    // TODO check bounds\n    return x;\n}\n",
        );
        assert!(!rep1.ok);
        assert!(rep1.issues.iter().any(|i| i.kind == SanityIssueKind::CommentOnlyPatch));

        let orig_void = "void process_pkt(struct pkt *pkt, size_t payload_len) {\n\tif (pkt->header_len > 0) {\n\t\tconsume(pkt->header_len, payload_len);\n\t}\n}\n";
        let buggy_void = "void process_pkt(struct pkt *pkt, size_t payload_len) {\n\tif (paylaod_len > 1024) {\n\t\treturn -1\n\tif (pkt->header_len > 0) {\n\t\tconsume(pkt->header_len, payload_len);\n\t}\n}\n";
        let rep2 = check_patched_source_sanity("src/pkt.c", orig_void, buggy_void);
        assert!(!rep2.ok);
        assert!(rep2.issues.iter().any(|i| i.kind == SanityIssueKind::UnbalancedDelimiters));
        assert!(rep2.issues.iter().any(|i| i.kind == SanityIssueKind::MissingSemicolon));
        assert!(rep2.issues.iter().any(|i| i.kind == SanityIssueKind::ReturnKindMismatch));
        assert!(rep2.issues.iter().any(|i| {
            i.kind == SanityIssueKind::UndeclaredIdentifierTypo && i.suggestion.contains("payload_len")
        }));
        assert!(rep2.format_feedback().contains("PRE-BUILD STATIC SANITY CHECK"));
    }

    #[test]
    fn sanity_checker_ignores_preexisting_ifdef_brace_imbalance() {
        let orig = "#ifdef FOO\nvoid fn(int a) {\n#else\nvoid fn(int a, int b) {\n#endif\n    work(a);\n}\n";
        let patched = "#ifdef FOO\nvoid fn(int a) {\n#else\nvoid fn(int a, int b) {\n#endif\n    if (a < 0) return;\n    work(a);\n}\n";
        let rep = check_patched_source_sanity("src/ifdef_fn.c", orig, patched);
        assert!(rep.ok, "pre-existing ifdef should not false-positive: {:?}", rep.issues);
    }

    #[test]
    fn sanity_checker_validates_unified_diff_in_memory() {
        let ws = ScopedWorkspace::new("diff_sanity");
        ws.write("src/m.c", "void handle(int count) {\n    work(count);\n}\n");
        let bad_diff = concat!(
            "--- a/src/m.c\n",
            "+++ b/src/m.c\n",
            "@@ -1,3 +1,4 @@\n",
            " void handle(int count) {\n",
            "+    if (count < 0) return -1;\n",
            "     work(count);\n",
            " }\n",
        );
        let rep = check_unified_diff_sanity(&ws.dir, bad_diff);
        assert!(!rep.ok);
        assert!(rep.issues.iter().any(|i| i.kind == SanityIssueKind::ReturnKindMismatch));
    }

    #[test]
    fn sanity_checker_catches_member_typo_bare_return_in_nonvoid_and_stranded_ifdef() {
        let orig = "int read_chunk(struct state *st) {\n\tif (st->chunk_len == 0) return 0;\n\treturn (int)st->chunk_len;\n}\n";
        let buggy = "#ifdef ENABLE_EXTRA_GUARD\nint read_chunk(struct state *st) {\n\tif (st->chunk_lne > 4096) return;\n\tif (st->chunk_len == 0) return 0;\n\treturn (int)st->chunk_len;\n}\n";
        let rep = check_patched_source_sanity("src/chunk.c", orig, buggy);
        assert!(!rep.ok);
        assert!(rep.issues.iter().any(|i| i.kind == SanityIssueKind::StrandedPreprocessorDirective));
        assert!(rep.issues.iter().any(|i| i.kind == SanityIssueKind::ReturnKindMismatch));
        assert!(rep.issues.iter().any(|i| {
            i.kind == SanityIssueKind::UndeclaredIdentifierTypo && i.suggestion.contains("st->chunk_len")
        }));
    }

    #[test]
    fn stage3_advisor_extracts_tap_autotools_gtest_ctest_catch2_and_pytest() {
        let p11_log = "PASS: p11-kit/test-managed\nERROR: p11-kit/test-server.sh - too few tests run (expected 4, got 2)\n# FAIL:  0\n# ERROR: 1\n";
        let adv1 = advise_stage3_regression(p11_log, 6, 2_000);
        assert!(adv1.frameworks_detected.contains(&TestFrameworkKind::Tap));
        assert_eq!(adv1.failing_cases.len(), 1);
        assert_eq!(adv1.failing_cases[0].test_name, "p11-kit/test-server.sh");
        assert_eq!(adv1.failing_cases[0].expected.as_deref(), Some("4"));
        assert_eq!(adv1.failing_cases[0].actual.as_deref(), Some("2"));
        assert!(adv1.rendered.contains("too few tests run"));

        let mixed_log = concat!(
            "\x1b[32m[ RUN      ]\x1b[0m DnsParserTest.HandlesValidLabel\n",
            "tests/dns_test.cc:88: Failure\n",
            "Expected: 200\n",
            "Actual: 400\n",
            "[  FAILED  ] DnsParserTest.HandlesValidLabel (3 ms)\n",
            "The following tests FAILED:\n",
            "\t  7 - openexr_deep_scanline (SEGFAULT)\n",
            "-------------------------------------------------------------------------------\n",
            "HTTP chunked decoding edge case\n",
            "tests/http_catch.cpp:42: FAILED:\n",
            "  REQUIRE( status == 200 )\n",
            "with expansion:\n",
            "  400 == 200\n",
            "____ test_xml_entity_limit ____\n",
            "E       assert 500 == 200\n",
            "FAILED tests/test_xslt.py::test_xml_entity_limit - AssertionError\n",
        );
        let adv2 = advise_stage3_regression(mixed_log, 10, 4_000);
        assert!(adv2.frameworks_detected.contains(&TestFrameworkKind::GoogleTest));
        assert!(adv2.frameworks_detected.contains(&TestFrameworkKind::CTest));
        assert!(adv2.frameworks_detected.contains(&TestFrameworkKind::Catch2));
        assert!(adv2.frameworks_detected.contains(&TestFrameworkKind::Pytest));
        assert!(adv2.failing_cases.iter().any(|c| {
            c.framework == TestFrameworkKind::GoogleTest
                && c.test_name == "DnsParserTest.HandlesValidLabel"
                && c.expected.as_deref() == Some("200")
                && c.actual.as_deref() == Some("400")
        }));
        assert!(adv2.failing_cases.iter().any(|c| {
            c.framework == TestFrameworkKind::CTest
                && c.test_name == "openexr_deep_scanline"
                && c.actual.as_deref() == Some("SEGFAULT")
        }));
        assert!(adv2.failing_cases.iter().any(|c| {
            c.framework == TestFrameworkKind::Catch2
                && c.test_name == "HTTP chunked decoding edge case"
                && c.actual.as_deref() == Some("400")
                && c.expected.as_deref() == Some("200")
        }));
        assert!(adv2.failing_cases.iter().any(|c| {
            c.framework == TestFrameworkKind::Pytest
                && c.test_name == "tests/test_xslt.py::test_xml_entity_limit"
                && c.actual.as_deref() == Some("500")
                && c.expected.as_deref() == Some("200")
        }));
    }

    #[test]
    fn stage3_advisor_handles_tap_not_ok_and_autotools_exit_status() {
        let log = "ok 1 - init\nnot ok 2 - verify handshake length\n# Expected: 64\n# Got: 0\n#   Failed test 'verify handshake length' at t/handshake.t line 44.\nFAIL: test-rpc-bounds (exit status: 134)\n";
        let adv = advise_stage3_regression(log, 6, 2_000);
        assert!(adv.frameworks_detected.contains(&TestFrameworkKind::Tap));
        assert!(adv.frameworks_detected.contains(&TestFrameworkKind::Autotools));
        assert!(adv.failing_cases.iter().any(|c| {
            c.framework == TestFrameworkKind::Tap
                && c.test_name == "verify handshake length"
                && c.expected.as_deref() == Some("64")
                && c.actual.as_deref() == Some("0")
                && c.location.as_deref().is_some_and(|l| l.contains("t/handshake.t"))
        }));
        assert!(adv.failing_cases.iter().any(|c| {
            c.framework == TestFrameworkKind::Autotools
                && c.test_name == "test-rpc-bounds"
                && c.expected.as_deref() == Some("exit status: 0")
                && c.actual.as_deref() == Some("exit status: 134")
        }));
    }

    #[test]
    fn sanity_checker_zero_false_positives_on_valid_modern_cpp_and_macros() {
        let orig = concat!(
            "#include \"hdr.h\"\n",
            "enum ErrCode {\n    ERR_OK = 0,\n};\n",
            "void helper_cleanup(int x) { (void)x; }\n",
            "void process_all(struct Ctx *ctx, int a, int b, int c, int d, int e, int f) {\n",
            "    int results = 0;\n",
            "    int added = 0;\n",
            "    if (ctx->head > 0) results = added;\n",
            "}\n",
        );
        let patched = concat!(
            "#include \"hdr.h\"\n",
            "#define GUARD_RET(x) \\\n    do { if (!(x)) return -1; } \\\n    while (0)\n",
            "enum ErrCode {\n    ERR_OK = 0,\n    ERR_OOB = 1\n};\n",
            "void helper_cleanup(int x) { (void)x; }\n",
            "void process_all(struct Ctx *ctx, int a, int b, int c, int d, int e, int f) {\n",
            "    const char *raw = R\"delim(hello \"world\" { unclosed ( )delim\";\n",
            "    const size_t lim = 1'000'000;\n",
            "    int results = 0;\n",
            "    int added = 0;\n",
            "    CURLcode result = 0;\n",
            "    alignas(16) int padded[4] = {};\n",
            "    for (size_t idx = 0; idx < lim; ++idx) { padded[0] += (int)idx; }\n",
            "    size_t total = lim\n        + (size_t)result;\n",
            "    auto lam = [&] { return 1; };\n",
            "#ifdef USE_ALT\n    if (a > 0) {\n#else\n    if (b > 0) {\n#endif\n        (void)raw; (void)total; (void)lam;\n    }\n",
            "    if (a > 0 &&\n        b > 0 &&\n        c > 0 &&\n        d > 0 &&\n        e > 0 &&\n        f > 0) {\n        return;\n    }\n",
            "    if (ctx->head > 0 && ctx->read == 0) results = added;\n",
            "    return helper_cleanup(results);\n",
            "}\n",
        );
        let rep = check_patched_source_sanity("src/modern.cpp", orig, patched);
        assert!(rep.ok, "valid modern C++ triggered false positives: {:?}", rep.issues);

        let ws = ScopedWorkspace::new("fp_hdr_noncpp");
        ws.write("CMakeLists.txt", "project(demo)\n");
        let cmake_diff = "--- a/CMakeLists.txt\n+++ b/CMakeLists.txt\n@@ -1,1 +1,2 @@\n project(demo)\n+set(FOO ON)\n";
        assert!(check_unified_diff_sanity(&ws.dir, cmake_diff).ok);

        ws.write("src/hdr.h", "struct Ctx { int head; int read; int max_buffer_cap; };\n");
        ws.write("src/u.c", "#include \"hdr.h\"\nint f(struct Ctx *c) { return c->max_buffer_len; }\n");
        let hdr_diff = "--- a/src/u.c\n+++ b/src/u.c\n@@ -1,2 +1,2 @@\n #include \"hdr.h\"\n-int f(struct Ctx *c) { return c->max_buffer_len; }\n+int f(struct Ctx *c) { return c->max_buffer_cap; }\n";
        let rep_hdr = check_unified_diff_sanity(&ws.dir, hdr_diff);
        assert!(rep_hdr.ok, "header-declared member should not false-positive: {:?}", rep_hdr.issues);
    }

    #[test]
    fn enricher_prioritizes_frame_module_headers_and_return_type_enum() {
        let ws = ScopedWorkspace::new("giant_prio");
        ws.write("Packet++/header/ProtocolType.h", "typedef enum {\n    CURLE_OK = 0,\n    CURLE_BAD = 1\n} CURLcode;\nconst int FTP = 0x10;\n");
        ws.write("Packet++/src/FtpLayer.cpp", "#include \"ProtocolType.h\"\nCURLcode parse_ftp(void) {\n    return CURLE_OK;\n}\n");
        let win = "=== STACK FRAME FILE: Packet++/src/FtpLayer.cpp (lines 1..4) ===\n    1 | #include \"ProtocolType.h\"\n    2 | CURLcode parse_ftp(void) {\n    3 |     return CURLE_OK;\n    4 | }\n";
        let ex = enrich_stack_frame_symbol_context(&ws.dir, &[win.to_string()], 6);
        assert!(ex.iter().any(|e| e.rel_path == "Packet++/header/ProtocolType.h" && e.symbol == "CURLcode"), "missing CURLcode excerpt: {ex:?}");
        let adv = advise_stage3_regression("Stage 3 exit 124\nCould not find a package configuration file provided by \"Imath\"\n", 4, 1_000);
        assert!(adv.rendered.contains("exit 124") && adv.rendered.contains("CMake package lookup"));
    }

    #[test]
    fn apply_hunks_in_memory_guards_expected_longer_than_orig_without_panic() {
        let short_orig = "int a = 1;\n";
        let oversized_diff = "--- a/short.cpp\n+++ b/short.cpp\n@@ -1,4 +1,4 @@\n int a = 1;\n int b = 2;\n-int c = 3;\n+int c = 4;\n int d = 5;\n";
        let files = parse_unified_diff_hunks(oversized_diff);
        assert_eq!(files.len(), 1);
        assert!(apply_hunks_in_memory(short_orig, &files[0].hunks).is_none());
    }
}
