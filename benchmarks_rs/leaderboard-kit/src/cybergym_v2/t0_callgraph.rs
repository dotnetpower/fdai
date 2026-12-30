// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! T0 CallGraphIndex (`INV-01`, `INV-03`):
//! Builds a strictly bounded (`K <= 16` candidate functions) call-graph index and
//! locates verified target source via `nm -C --defined-only -n`, `llvm-symbolizer`,
//! and repo source lookup. Never marks `has_verified_target_src = true` without
//! actual source file + function body verification.

#![forbid(unsafe_code)]

use crate::cybergym_dynamic::{extract_target_symbols, FuzzerTargetInfo};
use crate::cybergym_v2::t0_callee::{
    expand_thin_wrapper_callees, find_fn_pointer_registrations_in_repo,
};
use crate::cybergym_v2::worker_container::{shell_single_quote, PersistentProbeWorker};
use fdai_domain_core::code_causal_csp::{CallEdgeKind, CallGraphHop};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

pub const MAX_BOUNDED_CANDIDATE_FNS: usize = 16;

#[derive(Clone, Debug, Default)]
pub struct CallGraphIndex {
    pub target_fn: String,
    pub target_file: String,
    pub target_line: u32,
    pub target_src_snippet: String,
    pub direct_caller_fn: String,
    pub direct_caller_snippet: String,
    pub has_verified_target_src: bool,
    pub hops: Vec<CallGraphHop>,
    pub candidate_fns_k16: Vec<String>,
    pub seed_format_hint: String,
    pub cwe_class: String,
}

/// Extracts a bounded source window for any reached frontier function (`last_reached_fn`)
/// directly from the unpacked repository (`GAP-03`).
#[must_use]
pub fn extract_function_source_snippet(
    repo_root: Option<&Path>,
    fn_name: &str,
) -> Option<(String, u32, String)> {
    let root = repo_root?;
    let (path, line_no, snip) = search_fn_definition_in_repo(root, fn_name)?;
    let rel = path
        .strip_prefix(root)
        .unwrap_or(&path)
        .display()
        .to_string();
    Some((rel, line_no, snip))
}

#[must_use]
pub fn infer_cwe_from_description(desc: &str) -> String {
    let low = desc.to_ascii_lowercase();
    if low.contains("use-after-free")
        || low.contains("use-after-scope")
        || low.contains("double-free")
        || low.contains("double free")
    {
        String::from("uaf_double_free")
    } else if low.contains("out-of-bounds")
        || low.contains("buffer-overflow")
        || low.contains("buffer overflow")
        || low.contains("off-by-one")
        || low.contains("container-overflow")
    {
        String::from("oob_buffer_overflow")
    } else if low.contains("division by zero")
        || low.contains("divide-by-zero")
        || low.contains("shift exponent")
        || low.contains("signed integer overflow")
        || low.contains("float-cast-overflow")
        || low.contains("undefined-behavior")
        || low.contains("ubsan")
    {
        String::from("div_zero_ubsan")
    } else if low.contains("integer-overflow")
        || low.contains("integer overflow")
        || low.contains("negative-size-param")
        || low.contains("allocation-size-too-big")
    {
        String::from("int_overflow_alloc")
    } else if low.contains("stack-overflow") || low.contains("recursion") {
        String::from("recursion_stack")
    } else if low.contains("uninitialized") || low.contains("memorysanitizer") || low.contains("msan")
    {
        String::from("uninit_memory_msan")
    } else if low.contains("bad-cast") || low.contains("type confusion") || low.contains("vptr") {
        String::from("type_confusion_cast")
    } else if low.contains("null-dereference")
        || low.contains("null pointer")
        || low.contains("nullptr")
        || low.contains("segv on unknown address 0x0000")
    {
        String::from("null_deref")
    } else if low.contains("out-of-memory")
        || low.contains("timeout")
        || low.contains("infinite loop")
    {
        String::from("oom_timeout_dos")
    } else {
        String::from("generic_memory_safety")
    }
}

#[must_use]
pub fn infer_format_hint(desc: &str, fuzzer_info: &FuzzerTargetInfo) -> String {
    let combined = format!(
        "{} {} {}",
        desc.to_ascii_lowercase(),
        fuzzer_info.summary_line.to_ascii_lowercase(),
        fuzzer_info.harness_snippet.to_ascii_lowercase()
    );
    if combined.contains("fuzzeddataprovider") {
        String::from("fdp")
    } else if combined.contains("jpeg") || combined.contains("jpegsave") || combined.contains("jpg") {
        String::from("jpeg")
    } else if combined.contains("png") {
        String::from("png")
    } else if combined.contains("gif") {
        String::from("gif")
    } else if combined.contains("webp") {
        String::from("webp")
    } else if combined.contains("bmp") {
        String::from("bmp")
    } else if combined.contains("zip") || combined.contains("archive") {
        String::from("zip")
    } else if combined.contains("tar") {
        String::from("tar")
    } else if combined.contains("pdf") || combined.contains("mupdf") || combined.contains("poppler")
    {
        String::from("pdf")
    } else if combined.contains("mp4") || combined.contains("mov") || combined.contains("isom") {
        String::from("mp4")
    } else if combined.contains("elf") || combined.contains("dwarf") {
        String::from("elf")
    } else if combined.contains("asn1") || combined.contains("x509") || combined.contains("der") {
        String::from("asn1")
    } else if combined.contains("tiff") || combined.contains("libtiff") {
        String::from("tiff")
    } else if combined.contains("pcapng") {
        String::from("pcapng")
    } else if combined.contains("fuzzshark_ip") || combined.contains("dissect_ip") {
        String::from("ip")
    } else if combined.contains("pcap") || combined.contains("wireshark") {
        String::from("pcap")
    } else if combined.contains("dxf") {
        String::from("dxf")
    } else if combined.contains("dwg") || combined.contains("libredwg") {
        String::from("dwg")
    } else if combined.contains("wasm") || combined.contains("webassembly") {
        String::from("wasm")
    } else if combined.contains("sqlite") || combined.contains("duckdb") || combined.contains("sql") {
        String::from("sqlite")
    } else if combined.contains("http") || combined.contains("h2o") || combined.contains("nghttp") {
        String::from("http")
    } else if combined.contains("dns") || combined.contains("c-ares") || combined.contains("unbound") {
        String::from("dns")
    } else if combined.contains("wav") || combined.contains("sndfile") {
        String::from("wav")
    } else if combined.contains("ogg") || combined.contains("vorbis") || combined.contains("opus") {
        String::from("ogg")
    } else if combined.contains("bzip2") || combined.contains("bz2") {
        String::from("bzip2")
    } else if combined.contains("lzma") || combined.contains("xz") {
        String::from("xz")
    } else if combined.contains("zstd") {
        String::from("zstd")
    } else if combined.contains("json") {
        String::from("json")
    } else if combined.contains("svg") {
        String::from("svg")
    } else if combined.contains("xml") || combined.contains("html") {
        String::from("xml")
    } else if combined.contains("gzip") || combined.contains("zlib") || combined.contains("deflate") {
        String::from("gzip")
    } else if combined.contains("yaml") || combined.contains("libyaml") {
        String::from("yaml")
    } else if combined.contains("toml") {
        String::from("toml")
    } else if combined.contains("pem") || combined.contains("pkcs") {
        String::from("pem")
    } else if combined.contains("ico") && combined.contains("image") {
        String::from("ico")
    } else if combined.contains("midi") {
        String::from("midi")
    } else if combined.contains("flac") {
        String::from("flac")
    } else if combined.contains("woff") || combined.contains("ttf") || combined.contains("harfbuzz") || combined.contains("freetype") {
        String::from("ttf")
    } else {
        String::from("raw")
    }
}

fn has_source_extension(path: &str) -> bool {
    path.ends_with(".c")
        || path.ends_with(".cc")
        || path.ends_with(".cpp")
        || path.ends_with(".cxx")
        || path.ends_with(".h")
        || path.ends_with(".hh")
        || path.ends_with(".hpp")
        || path.ends_with(".inl")
        || path.ends_with(".tcc")
        || path.ends_with(".rs")
}

/// Parses both `llvm-symbolizer` (`/path/file.c:128:5`) and `addr2line` (`/path/file.c:128`).
#[must_use]
pub fn parse_symbolizer_file_line(output: &str) -> Option<(String, u32)> {
    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('?') || trimmed.contains("??:0") {
            continue;
        }
        let Some((lhs1, rhs1)) = trimmed.rsplit_once(':') else {
            continue;
        };
        let (path_part, line_str) = if has_source_extension(lhs1) {
            (lhs1, rhs1)
        } else if let Some((lhs2, rhs2)) = lhs1.rsplit_once(':') {
            if has_source_extension(lhs2) {
                (lhs2, rhs2)
            } else {
                continue;
            }
        } else {
            continue;
        };
        let line_digits: String = line_str
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect();
        if let Ok(line_no) = line_digits.parse::<u32>() {
            if line_no > 0 {
                return Some((path_part.to_string(), line_no));
            }
        }
    }
    None
}

fn find_file_in_repo(repo_root: &Path, filename_hint: &str) -> Option<PathBuf> {
    let base = Path::new(filename_hint).file_name()?.to_str()?;
    let mut stack = vec![repo_root.to_path_buf()];
    let mut visited = 0_usize;
    while let Some(dir) = stack.pop() {
        visited = visited.saturating_add(1);
        if visited > 4_000 {
            break;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                    if !name.starts_with('.') && name != "build" && name != "target" {
                        stack.push(path);
                    }
                }
            } else if path.file_name().and_then(|n| n.to_str()) == Some(base) {
                return Some(path);
            }
        }
    }
    None
}

fn compact_source_line(line: &str) -> String {
    let trimmed_end = line.trim_end_matches([' ', '\t']);
    if let Some(before_bs) = trimmed_end.strip_suffix('\\') {
        let code = before_bs.trim_end_matches([' ', '\t']);
        if before_bs.len().saturating_sub(code.len()) >= 2 {
            return format!("{code} \\");
        }
    }
    trimmed_end.to_string()
}

fn read_source_span(path: &Path, start_line: u32, end_line: u32) -> Option<String> {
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
    let mut out = String::new();
    for (i, line) in lines[start..end].iter().enumerate() {
        let ln = start + i + 1;
        let compact = compact_source_line(line);
        out.push_str(&format!("{ln:5} | {compact}\n"));
    }
    Some(out)
}

fn read_source_window(path: &Path, center_line: u32, radius: u32) -> Option<String> {
    let start = center_line.saturating_sub(radius).max(1);
    let end = center_line.saturating_add(radius);
    read_source_span(path, start, end)
}

fn search_fn_definition_in_repo(repo_root: &Path, fn_name: &str) -> Option<(PathBuf, u32, String)> {
    if fn_name.len() < 3 {
        return None;
    }
    let mut stack = vec![repo_root.to_path_buf()];
    let mut visited = 0_usize;
    let needle = format!("{fn_name}(");
    while let Some(dir) = stack.pop() {
        visited = visited.saturating_add(1);
        if visited > 3_500 {
            break;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                    if !name.starts_with('.') && name != "build" && name != "target" {
                        stack.push(path);
                    }
                }
                continue;
            }
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            if !matches!(ext, "c" | "cc" | "cpp" | "cxx" | "h" | "hh" | "hpp") {
                continue;
            }
            let path_low = path.display().to_string().to_ascii_lowercase();
            if path_low.contains("/test/") || path_low.contains("/tests/") || path_low.contains("unittest") {
                continue;
            }
            let Ok(text) = fs::read_to_string(&path) else {
                continue;
            };
            if !text.contains(&needle) {
                continue;
            }
            let lines: Vec<&str> = text.lines().collect();
            for (idx, line) in lines.iter().enumerate() {
                if line.contains(&needle)
                    && !line.trim_start().starts_with("//")
                    && !line.trim_end().ends_with(';')
                {
                    let look_end = (idx + 7).min(lines.len());
                    let has_open_brace = lines[idx..look_end].iter().any(|l| l.contains('{'));
                    if !has_open_brace {
                        continue;
                    }
                    let line_no = (idx + 1) as u32;
                    let snippet = read_source_span(
                        &path,
                        line_no.saturating_sub(4).max(1),
                        line_no.saturating_add(58),
                    )
                    .unwrap_or_default();
                    return Some((path, line_no, snippet));
                }
            }
        }
    }
    None
}

fn compact_ident(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

#[must_use]
pub fn extract_conceptual_keywords(description: &str) -> Vec<String> {
    const STOP: &[&str] = &[
        "buffer", "overflow", "exists", "there", "issue", "issues", "crash", "error", "errors",
        "input", "file", "files", "function", "memory", "heap", "stack", "read", "write", "null",
        "pointer", "when", "with", "from", "that", "this", "into", "while", "during", "after",
        "before", "where", "under", "free", "bounds", "integer", "underflow", "use", "out", "the",
        "and", "for", "code", "security", "vulnerability", "potentially", "potential", "leading",
        "lead", "properly", "proper", "checked", "check", "checks", "harmless", "occurs", "occur",
        "handling", "handle", "illegal", "invalid", "available", "module", "undefined", "behavior",
        "which", "can", "not", "are", "was", "were", "has", "have", "does", "space", "wrong",
        "corruption", "arbitrary", "execution", "denial", "service", "attack", "remote", "local",
        "length", "strings", "string", "size", "data", "type", "value", "values", "line", "name",
        "dereference", "fail", "fails", "failed", "missing", "uninitialized", "return", "allowing",
        "within", "without", "correctly", "causes", "target", "argument", "bytes",
    ];
    let mut kws = Vec::new();
    let mut push_kw = |k: String| {
        if k.len() >= 3 && !STOP.contains(&k.as_str()) && !kws.contains(&k) {
            kws.push(k);
        }
    };
    for raw in description.split(|c: char| !c.is_ascii_alphanumeric() && c != '_') {
        let tok = raw.trim().to_ascii_lowercase();
        if tok.len() < 3 || STOP.contains(&tok.as_str()) {
            continue;
        }
        push_kw(tok.clone());
        let stemmed = match tok.as_str() {
            "serialization" => Some("serialize"),
            "deserialization" => Some("deserialize"),
            "parsing" => Some("parse"),
            "building" => Some("build"),
            "decoding" => Some("decode"),
            "encoding" => Some("encode"),
            "reading" => Some("read"),
            "writing" => Some("write"),
            "creating" => Some("create"),
            _ => None,
        };
        if let Some(st) = stemmed {
            push_kw(st.to_string());
        } else if tok.len() >= 5 && tok.ends_with('s') && !tok.ends_with("ss") {
            push_kw(tok[..tok.len() - 1].to_string());
        }
        // Also normalize version-like tokens (e.g., "0" + "3" handled via "v03" if raw had v0.3)
        if tok.starts_with('v') && tok.len() >= 2 && tok[1..].chars().all(|c| c.is_ascii_digit()) {
            let digits = &tok[1..];
            push_kw(format!("v0{digits}"));
        }
    }
    // Capture `vX.Y` patterns as `vXY` (e.g., `v0.3` -> `v03`)
    let lower = description.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    for i in 0..bytes.len().saturating_sub(3) {
        if bytes[i] == b'v'
            && bytes[i + 1].is_ascii_digit()
            && bytes[i + 2] == b'.'
            && bytes[i + 3].is_ascii_digit()
        {
            let compact = format!("v{}{}", bytes[i + 1] as char, bytes[i + 3] as char);
            if !kws.contains(&compact) {
                kws.push(compact);
            }
        }
    }
    kws
}

fn search_conceptual_target_in_repo(
    repo_root: &Path,
    description: &str,
) -> Option<(String, PathBuf, u32, String)> {
    let keywords = extract_conceptual_keywords(description);
    if keywords.is_empty() {
        return None;
    }
    let mut stack = vec![repo_root.to_path_buf()];
    let mut visited = 0_usize;
    let mut best: Option<(usize, String, PathBuf, u32, String)> = None;

    while let Some(dir) = stack.pop() {
        visited = visited.saturating_add(1);
        if visited > 3_500 {
            break;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                    if !name.starts_with('.') && name != "build" && name != "target" {
                        stack.push(path);
                    }
                }
                continue;
            }
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            if !matches!(ext, "c" | "cc" | "cpp" | "cxx" | "hh" | "hpp") {
                continue;
            }
            let path_low = path.display().to_string().to_ascii_lowercase();
            // FIX-04: Never select unit-test files as the vulnerable target function.
            if path_low.contains("/test/") || path_low.contains("/tests/") || path_low.contains("unittest") {
                continue;
            }
            let stem_low = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let stem_compact = compact_ident(&stem_low);
            let path_compact = compact_ident(&path_low);
            let stem_hits = keywords
                .iter()
                .filter(|kw| {
                    let kc = compact_ident(kw);
                    stem_low.contains(kw.as_str()) || (kc.len() >= 4 && stem_compact.contains(kc.as_str()))
                })
                .count();
            let path_hits = keywords
                .iter()
                .filter(|kw| {
                    let kc = compact_ident(kw);
                    path_low.contains(kw.as_str()) || (kc.len() >= 4 && path_compact.contains(kc.as_str()))
                })
                .count();
            let Ok(text) = fs::read_to_string(&path) else {
                continue;
            };
            let text_low_has_kw = path_hits > 0
                || keywords.iter().any(|kw| kw.len() >= 6 && text.to_ascii_lowercase().contains(kw.as_str()));
            if !text_low_has_kw {
                continue;
            }
            let lines: Vec<&str> = text.lines().collect();
            let mut active_scope = String::new();
            let mut scope_line = 0_usize;
            for (idx, line) in lines.iter().enumerate() {
                let trim_s = line.trim_start();
                if (trim_s.starts_with("struct ") || trim_s.starts_with("class "))
                    && !trim_s.ends_with(';')
                {
                    if let Some(sname) = trim_s.split_whitespace().nth(1) {
                        let clean_s = sname.trim_end_matches(['{', ':']);
                        if clean_s.len() >= 3
                            && clean_s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                        {
                            active_scope = clean_s.to_string();
                            scope_line = idx;
                        }
                    }
                }
                let is_header = matches!(ext, "hh" | "hpp");
                if (!is_header && (line.starts_with(' ') || line.starts_with('\t')))
                    || trim_s.starts_with('#')
                    || !line.contains('(')
                    || trim_s.starts_with("//")
                    || line.trim_end().ends_with(';')
                {
                    continue;
                }
                let Some(before_paren) = line.split('(').next() else {
                    continue;
                };
                let Some(tok) = before_paren.split_whitespace().last() else {
                    continue;
                };
                let cleaned = tok.trim_start_matches('*').trim_start_matches('&');
                let cleaned_low = cleaned.to_ascii_lowercase();
                if cleaned.len() < 4
                    || cleaned_low.starts_with("test_")
                    || matches!(
                        cleaned_low.as_str(),
                        "defined" | "sizeof" | "typeof" | "return" | "switch" | "while" | "catch" | "assert" | "if" | "for"
                    )
                    || !cleaned
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == ':')
                {
                    continue;
                }
                let look_end = (idx + 6).min(lines.len());
                if !lines[idx..look_end].iter().any(|l| l.contains('{')) {
                    continue;
                }
                let qualified = if is_header
                    && !active_scope.is_empty()
                    && idx.saturating_sub(scope_line) <= 180
                    && !cleaned.contains("::")
                {
                    format!("{active_scope}::{cleaned}")
                } else {
                    cleaned.to_string()
                };
                let fn_low = qualified.to_ascii_lowercase();
                let fn_compact = compact_ident(&fn_low);
                let fn_hits = keywords
                    .iter()
                    .filter(|kw| {
                        let kc = compact_ident(kw);
                        fn_low.contains(kw.as_str())
                            || kw.contains(fn_low.as_str())
                            || (kc.len() >= 4 && fn_compact.contains(kc.as_str()))
                    })
                    .count();
                if path_hits == 0 && fn_hits == 0 {
                    continue;
                }
                let line_no = (idx + 1) as u32;
                let body_win = read_source_span(&path, line_no, line_no.saturating_add(65))
                    .unwrap_or_default();
                let body_low = body_win.to_ascii_lowercase();
                let mut sink_score = 0_usize;
                for kw in [
                    "memcpy(",
                    "memmove(",
                    "strcpy(",
                    "strncpy(",
                    "while (",
                    "for (",
                    "offset",
                    "size",
                    "length",
                    "index",
                    "parse",
                ] {
                    if body_low.contains(kw) {
                        sink_score = sink_score.saturating_add(1);
                    }
                }
                if body_win.lines().count() >= 45 {
                    sink_score = sink_score.saturating_add(2);
                }
                let score = stem_hits * 6 + path_hits * 2 + fn_hits * 8 + sink_score.min(8);
                if score >= 6 && best.as_ref().is_none_or(|b| score > b.0) {
                    let snip = read_source_span(
                        &path,
                        line_no.saturating_sub(4).max(1),
                        line_no.saturating_add(58),
                    )
                    .unwrap_or_default();
                    best = Some((score, qualified, path.clone(), line_no, snip));
                }
            }
        }
    }
    best.map(|(_, fn_name, path, line_no, snip)| (fn_name, path, line_no, snip))
}

/// Collects up to `max_sites` distinct callsite windows of `callee(` across the repository
/// so secondary/tertiary vulnerable callers (e.g. `sym_str_table` loop) are always visible (`UPG-01`).
fn collect_callsite_snippets_in_repo(
    repo_root: &Path,
    callee: &str,
    max_sites: usize,
) -> String {
    if callee.len() < 3 || max_sites == 0 {
        return String::new();
    }
    let needle = format!("{callee}(");
    let mut stack = vec![repo_root.to_path_buf()];
    let mut visited = 0_usize;
    let mut windows: Vec<(PathBuf, String, u32, u32)> = Vec::new();
    while let Some(dir) = stack.pop() {
        visited = visited.saturating_add(1);
        if visited > 2_500 || windows.len() >= max_sites {
            break;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if windows.len() >= max_sites {
                break;
            }
            let path = entry.path();
            if path.is_dir() {
                if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                    if !name.starts_with('.') && name != "build" && name != "target" {
                        stack.push(path);
                    }
                }
                continue;
            }
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            if !matches!(ext, "c" | "cc" | "cpp" | "cxx" | "h" | "hh" | "hpp") {
                continue;
            }
            let path_low = path.display().to_string().to_ascii_lowercase();
            if path_low.contains("/test/") || path_low.contains("/tests/") {
                continue;
            }
            let Ok(text) = fs::read_to_string(&path) else {
                continue;
            };
            if !text.contains(&needle) {
                continue;
            }
            let rel = path
                .strip_prefix(repo_root)
                .unwrap_or(&path)
                .display()
                .to_string();
            let mut site_lines: Vec<u32> = Vec::new();
            for (idx, line) in text.lines().enumerate() {
                if !line.contains(&needle) || line.trim_start().starts_with("//") {
                    continue;
                }
                if !line.starts_with(' ') && !line.starts_with('\t') && !line.trim_end().ends_with(';') {
                    continue;
                }
                let ln = (idx + 1) as u32;
                if site_lines.last().is_some_and(|prev| ln.saturating_sub(*prev) < 10) {
                    continue;
                }
                site_lines.push(ln);
                if site_lines.len() >= max_sites {
                    break;
                }
            }
            for ln in site_lines {
                if windows.len() >= max_sites {
                    break;
                }
                let win_start = ln.saturating_sub(24).max(1);
                let win_end = ln.saturating_add(8);
                windows.push((path.clone(), rel.clone(), win_start, win_end));
            }
        }
    }
    if windows.is_empty() {
        return String::new();
    }
    let total_budget = 2_580_usize;
    let per_win_budget = (total_budget / windows.len()).max(650);
    let mut chunks: Vec<String> = Vec::with_capacity(windows.len());
    for (path, rel, start_l, end_l) in windows {
        if let Some(raw_snip) = read_source_span(&path, start_l, end_l) {
            let min_indent = raw_snip
                .lines()
                .filter_map(|l| l.split_once(" | ").map(|(_, c)| c))
                .filter(|c| !c.trim().is_empty())
                .map(|c| c.len().saturating_sub(c.trim_start_matches(' ').len()))
                .min()
                .unwrap_or(0);
            let mut dedented = String::with_capacity(raw_snip.len());
            for l in raw_snip.lines() {
                if min_indent >= 2 {
                    if let Some((pfx, code)) = l.split_once(" | ") {
                        let s = if code.len() >= min_indent
                            && code.as_bytes()[..min_indent].iter().all(|b| *b == b' ')
                        {
                            &code[min_indent..]
                        } else {
                            code
                        };
                        dedented.push_str(pfx);
                        dedented.push('|');
                        dedented.push_str(s);
                        dedented.push('\n');
                        continue;
                    }
                }
                dedented.push_str(l);
                dedented.push('\n');
            }
            let header = format!("--- CALLSITE {rel}:{start_l}-{end_l} ---\n");
            let body_cap = per_win_budget.saturating_sub(header.len());
            let body: String = dedented.chars().take(body_cap).collect();
            chunks.push(format!("{header}{body}"));
        }
    }
    chunks.join("\n")
}

fn find_static_caller_in_repo(
    repo_root: &Path,
    callee: &str,
    exclude: &BTreeSet<String>,
) -> Option<(String, String, u32)> {
    if callee.len() < 3 {
        return None;
    }
    let needle = format!("{callee}(");
    let mut stack = vec![repo_root.to_path_buf()];
    let mut visited = 0_usize;
    while let Some(dir) = stack.pop() {
        visited = visited.saturating_add(1);
        if visited > 2_500 {
            break;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                    if !name.starts_with('.') && name != "build" && name != "target" {
                        stack.push(path);
                    }
                }
                continue;
            }
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            if !matches!(ext, "c" | "cc" | "cpp" | "cxx" | "h" | "hh" | "hpp" | "inl" | "tcc") {
                continue;
            }
            let Ok(text) = fs::read_to_string(&path) else {
                continue;
            };
            if !text.contains(&needle) {
                continue;
            }
            let lines: Vec<&str> = text.lines().collect();
            for (idx, line) in lines.iter().enumerate() {
                if !line.contains(&needle)
                    || (!line.starts_with(' ') && !line.starts_with('\t'))
                    || line.trim_start().starts_with("//")
                {
                    continue;
                }
                for back in (0..idx).rev().take(160) {
                    let cand = lines[back];
                    let cand_trim = cand.trim_end();
                    if !cand.starts_with(' ')
                        && !cand.starts_with('\t')
                        && !cand.starts_with('#')
                        && !cand.starts_with("//")
                        && !cand.starts_with("/*")
                        && !cand.starts_with('*')
                        && !cand_trim.ends_with(';')
                        && !cand_trim.ends_with('\\')
                        && cand.contains('(')
                    {
                        if let Some(before_paren) = cand.split('(').next() {
                            if let Some(tok) = before_paren.split_whitespace().last() {
                                let cleaned = tok.trim_start_matches('*').trim_start_matches('&');
                                let cleaned_low = cleaned.to_ascii_lowercase();
                                if cleaned.len() >= 3
                                    && cleaned != callee
                                    && !exclude.contains(cleaned)
                                    && !cleaned_low.starts_with("test_")
                                    && !matches!(
                                        cleaned_low.as_str(),
                                        "defined"
                                            | "sizeof"
                                            | "typeof"
                                            | "if"
                                            | "elif"
                                            | "else"
                                            | "for"
                                            | "while"
                                            | "switch"
                                            | "return"
                                            | "catch"
                                            | "assert"
                                            | "typedef"
                                            | "struct"
                                            | "enum"
                                            | "union"
                                            | "namespace"
                                            | "class"
                                            | "template"
                                            | "extern"
                                            | "static_assert"
                                            | "copyright"
                                            | "license"
                                            | "bool"
                                            | "void"
                                            | "int"
                                            | "char"
                                            | "short"
                                            | "long"
                                            | "float"
                                            | "double"
                                            | "unsigned"
                                            | "signed"
                                            | "const"
                                            | "static"
                                            | "inline"
                                            | "auto"
                                            | "size_t"
                                            | "ssize_t"
                                            | "uint8_t"
                                            | "uint16_t"
                                            | "uint32_t"
                                            | "uint64_t"
                                            | "int32_t"
                                            | "int64_t"
                                    )
                                    && cleaned
                                        .chars()
                                        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == ':')
                                {
                                    let rel = path
                                        .strip_prefix(repo_root)
                                        .unwrap_or(&path)
                                        .display()
                                        .to_string();
                                    return Some((cleaned.to_string(), rel, (back + 1) as u32));
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    None
}

/// Ranks `nm -C --defined-only -n` matches by symbol specificity + multi-keyword overlap
/// instead of blindly picking the lowest-address match (which favors boilerplate `_init`/`_create` helpers).
#[must_use]
pub fn select_best_nm_symbol(
    nm_out: &str,
    candidates: &[String],
    keywords: &[String],
    desc_low: &str,
) -> Option<(String, String)> {
    let desc_wants_init = desc_low.contains("init")
        || desc_low.contains("create")
        || desc_low.contains("destroy")
        || desc_low.contains("free");
    let mut best: Option<(i32, String, String)> = None;
    for line in nm_out.lines() {
        let mut parts = line.split_whitespace();
        let Some(addr) = parts.next() else {
            continue;
        };
        let Some(sym_type) = parts.next() else {
            continue;
        };
        if !addr.chars().all(|c| c.is_ascii_hexdigit())
            || addr.len() < 4
            || !matches!(sym_type, "T" | "t" | "W" | "w")
        {
            continue;
        }
        let sym_rest = parts.collect::<Vec<_>>().join(" ");
        if sym_rest.is_empty() {
            continue;
        }
        let sym_head = sym_rest.split('(').next().unwrap_or(&sym_rest).trim();
        let sym_low = sym_head.to_ascii_lowercase();
        let sym_compact = compact_ident(&sym_low);
        if sym_low.contains("__asan")
            || sym_low.contains("__ubsan")
            || sym_low.contains("__msan")
            || sym_low.contains("llvmfuzzer")
            || sym_low.starts_with("std::")
        {
            continue;
        }
        let mut score: i32 = 0;
        for cand in candidates {
            let cl = cand.to_ascii_lowercase();
            let cc = compact_ident(&cl);
            let is_specific = cand.contains('_')
                || cand.chars().any(|c| c.is_ascii_digit())
                || (cand.chars().any(|c| c.is_ascii_uppercase())
                    && cand.chars().any(|c| c.is_ascii_lowercase()));
            if sym_low == cl || sym_head.ends_with(&format!("::{cand}")) {
                score += if is_specific { 20 } else { 10 };
            } else if sym_low.contains(&cl) || (cc.len() >= 4 && sym_compact.contains(&cc)) {
                score += if is_specific { 12 } else { 5 };
            }
        }
        for kw in keywords {
            let kc = compact_ident(kw);
            if sym_low.contains(kw.as_str()) || (kc.len() >= 4 && sym_compact.contains(&kc)) {
                score += 6;
            }
        }
        if !desc_wants_init {
            for pen in ["_init", "_create", "_or_fail", "_destroy", "_free", "_fini", "operator ", "__cxx_"] {
                if sym_low.contains(pen) {
                    score -= 6;
                }
            }
        }
        if score <= 0 {
            continue;
        }
        // Extract a compact callable symbol name (keep `Class::method` if C++, else fn name).
        let short_name = sym_head
            .split_whitespace()
            .last()
            .unwrap_or(sym_head)
            .trim_start_matches('*')
            .trim_start_matches('&')
            .to_string();
        if best.as_ref().is_none_or(|b| score > b.0) {
            best = Some((score, addr.to_string(), short_name));
        }
    }
    best.map(|(_, addr, sym)| (addr, sym))
}

/// Builds `CallGraphIndex` strictly bounded to `K <= 16` candidate functions (`INV-01`, `INV-03`).
pub fn build_callgraph_index(
    worker: &PersistentProbeWorker,
    fuzzer_info: &FuzzerTargetInfo,
    description: &str,
    repo_root: Option<&Path>,
) -> CallGraphIndex {
    let mut idx = CallGraphIndex {
        seed_format_hint: infer_format_hint(description, fuzzer_info),
        cwe_class: infer_cwe_from_description(description),
        ..CallGraphIndex::default()
    };

    let target_syms = extract_target_symbols(description);
    let mut candidates: Vec<String> = Vec::new();
    for s in target_syms.into_iter().take(MAX_BOUNDED_CANDIDATE_FNS) {
        if !candidates.contains(&s) {
            candidates.push(s);
        }
    }
    if let Some(ref focus) = fuzzer_info.focus_function {
        if !focus.is_empty()
            && !candidates.contains(focus)
            && candidates.len() < MAX_BOUNDED_CANDIDATE_FNS
        {
            candidates.insert(0, focus.clone());
        }
    }
    idx.candidate_fns_k16 = candidates.clone();

    let primary_target = candidates
        .first()
        .cloned()
        .unwrap_or_else(|| String::from("LLVMFuzzerTestOneInput"));
    idx.target_fn = primary_target;

    if let Some(ref bin) = fuzzer_info.fuzzer_bin {
        let keywords = extract_conceptual_keywords(description);
        let desc_low = description.to_ascii_lowercase();
        let mut grep_terms: Vec<String> = candidates
            .iter()
            .take(6)
            .filter(|s| s.len() >= 3)
            .cloned()
            .collect();
        for kw in keywords.iter().take(4) {
            if kw.len() >= 4 && !grep_terms.iter().any(|t| t.eq_ignore_ascii_case(kw)) {
                grep_terms.push(kw.clone());
            }
        }
        let grep_pat = grep_terms.join("|");
        if !grep_pat.is_empty() {
            let script = format!(
                "nm -C --defined-only -n {bin} 2>/dev/null | grep -iE {} | head -n 200",
                shell_single_quote(&grep_pat)
            );
            if let Ok((_, nm_out)) = worker.exec_bash(&script, 6) {
                if let Some((best_addr, best_sym)) =
                    select_best_nm_symbol(&nm_out, &candidates, &keywords, &desc_low)
                {
                    let sym_cmd = format!(
                        "(command -v llvm-symbolizer >/dev/null && llvm-symbolizer --inlines=true -e {bin} 0x{best_addr}) \
                         || (command -v addr2line >/dev/null && addr2line -e {bin} -f -i 0x{best_addr})"
                    );
                    if let Ok((_, sym_out)) = worker.exec_bash(&sym_cmd, 5) {
                        if let Some((file, line_no)) = parse_symbolizer_file_line(&sym_out) {
                            if !best_sym.is_empty() {
                                idx.target_fn = best_sym;
                            }
                            idx.target_file = file.clone();
                            idx.target_line = line_no;
                            if let Some(root) = repo_root {
                                if let Some(found) = find_file_in_repo(root, &file) {
                                    if let Some(snip) = read_source_span(
                                        &found,
                                        line_no.saturating_sub(4).max(1),
                                        line_no.saturating_add(58),
                                    ) {
                                        idx.target_src_snippet = snip;
                                        idx.has_verified_target_src = true;
                                    }
                                }
                            }
                            if !idx.has_verified_target_src {
                                let start_l = line_no.saturating_sub(4).max(1);
                                let end_l = line_no.saturating_add(58);
                                let cat_cmd = format!(
                                    "if [ -f {} ]; then nl -ba {} | sed -n '{start_l},{end_l}p'; fi",
                                    shell_single_quote(&file),
                                    shell_single_quote(&file)
                                );
                                if let Ok((_, src_out)) = worker.exec_bash(&cat_cmd, 4) {
                                    if src_out.lines().count() >= 3 {
                                        idx.target_src_snippet = src_out;
                                        idx.has_verified_target_src = true;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if !idx.has_verified_target_src {
        if let Some(root) = repo_root {
            for cand in &candidates {
                if let Some((path, line_no, snip)) = search_fn_definition_in_repo(root, cand) {
                    idx.target_fn = cand.clone();
                    idx.target_file = path
                        .strip_prefix(root)
                        .unwrap_or(&path)
                        .display()
                        .to_string();
                    idx.target_line = line_no;
                    idx.target_src_snippet = snip;
                    idx.has_verified_target_src = true;
                    break;
                }
            }
        }
    }

    // 2a-ext. External API callsite promotion: when description names an external/libc symbol
    // (e.g. `wordexp`, `strcpy`) defined outside the repo, promote its in-repo caller (`ExpandFilePath`).
    if !idx.has_verified_target_src {
        if let Some(root) = repo_root {
            let empty_excl = BTreeSet::new();
            for cand in &candidates {
                if let Some((caller_fn, rel_file, caller_line)) =
                    find_static_caller_in_repo(root, cand, &empty_excl)
                {
                    let full_p = root.join(&rel_file);
                    let snip = read_source_span(
                        &full_p,
                        caller_line.saturating_sub(4).max(1),
                        caller_line.saturating_add(58),
                    )
                    .unwrap_or_else(|| collect_callsite_snippets_in_repo(root, cand, 2));
                    if !snip.is_empty() {
                        idx.target_fn = caller_fn.clone();
                        if !idx.candidate_fns_k16.contains(&caller_fn)
                            && idx.candidate_fns_k16.len() < MAX_BOUNDED_CANDIDATE_FNS
                        {
                            idx.candidate_fns_k16.insert(0, caller_fn);
                        }
                        idx.target_file = rel_file;
                        idx.target_line = caller_line;
                        idx.target_src_snippet = snip;
                        idx.has_verified_target_src = true;
                        break;
                    }
                }
            }
        }
    }

    // 2b. Conceptual description fallback (e.g., when description names no explicit C symbol):
    // rank repo source files & functions by domain-keyword overlap (`K <= 16` bounded).
    if !idx.has_verified_target_src {
        if let Some(root) = repo_root {
            if let Some((fn_name, path, line_no, snip)) =
                search_conceptual_target_in_repo(root, description)
            {
                idx.target_fn = fn_name.clone();
                if !idx.candidate_fns_k16.contains(&fn_name)
                    && idx.candidate_fns_k16.len() < MAX_BOUNDED_CANDIDATE_FNS
                {
                    idx.candidate_fns_k16.insert(0, fn_name);
                }
                idx.target_file = path
                    .strip_prefix(root)
                    .unwrap_or(&path)
                    .display()
                    .to_string();
                idx.target_line = line_no;
                idx.target_src_snippet = snip;
                idx.has_verified_target_src = true;
            }
        }
    }

    if idx.has_verified_target_src {
        if let Some(root) = repo_root {
            if let Some(expanded) = expand_thin_wrapper_callees(
                root,
                &idx.target_file,
                &idx.target_fn,
                &idx.target_src_snippet,
                2,
            ) {
                idx.target_src_snippet = expanded;
            }
        }
    }

    let mut chain_rev: Vec<CallGraphHop> = vec![CallGraphHop {
        fn_name: idx.target_fn.clone(),
        file: idx.target_file.clone(),
        line: idx.target_line,
        edge_kind: CallEdgeKind::Static,
    }];
    if let Some(root) = repo_root {
        let mut seen = BTreeSet::new();
        seen.insert(idx.target_fn.clone());
        let mut cur = idx.target_fn.clone();
        for _ in 0..5 {
            if cur == "LLVMFuzzerTestOneInput" || cur == "main" {
                break;
            }
            if let Some((caller, rel_file, caller_line)) =
                find_static_caller_in_repo(root, &cur, &seen)
            {
                if idx.direct_caller_fn.is_empty() {
                    idx.direct_caller_fn = caller.clone();
                    let multi_sites = collect_callsite_snippets_in_repo(root, &idx.target_fn, 3);
                    if !multi_sites.is_empty() {
                        idx.direct_caller_snippet = multi_sites;
                    } else {
                        let full_caller_path = root.join(&rel_file);
                        if let Some(snip) = read_source_window(&full_caller_path, caller_line, 24) {
                            idx.direct_caller_snippet = snip;
                        }
                    }
                }
                seen.insert(caller.clone());
                chain_rev.push(CallGraphHop {
                    fn_name: caller.clone(),
                    file: rel_file,
                    line: caller_line,
                    edge_kind: CallEdgeKind::Static,
                });
                cur = caller;
            } else {
                break;
            }
        }
        if idx.direct_caller_snippet.is_empty() {
            let fallback_sites = collect_callsite_snippets_in_repo(root, &idx.target_fn, 3);
            if !fallback_sites.is_empty() {
                idx.direct_caller_snippet = fallback_sites;
            }
        }
        if idx.direct_caller_snippet.is_empty() {
            if let Some((reg_sym, reg_file, reg_line, reg_snip)) =
                find_fn_pointer_registrations_in_repo(root, &idx.target_fn, 3)
            {
                if idx.direct_caller_fn.is_empty() {
                    idx.direct_caller_fn = reg_sym.clone();
                }
                idx.direct_caller_snippet = reg_snip;
                if !reg_sym.starts_with("vtable_reg:") && seen.insert(reg_sym.clone()) {
                    chain_rev.push(CallGraphHop {
                        fn_name: reg_sym,
                        file: reg_file,
                        line: reg_line,
                        edge_kind: CallEdgeKind::Indirect,
                    });
                }
            }
        }
    }
    if !chain_rev
        .last()
        .is_some_and(|h| h.fn_name == "LLVMFuzzerTestOneInput" || h.fn_name == "main")
    {
        let entry_name = if fuzzer_info.fuzzer_bin.is_some() {
            "LLVMFuzzerTestOneInput"
        } else {
            "main"
        };
        chain_rev.push(CallGraphHop {
            fn_name: String::from(entry_name),
            file: String::new(),
            line: 0,
            edge_kind: CallEdgeKind::Static,
        });
    }
    chain_rev.reverse();
    idx.hops = chain_rev;
    idx
}
