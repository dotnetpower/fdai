// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Defensive Harness-Reachability Static Finding Ranker & Fuzz-Corpus Profiler.
//!
//! Eliminates unreachable static-analysis noise during OSS-Fuzz / sanitizer regression testing
//! by computing forward callgraph reachability from `LLVMFuzzerTestOneInput` (and its entry APIs)
//! and prioritizing static analyzer findings that lie on reachable parser/decoder call paths.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ForwardReachabilityMap {
    /// Function short name -> shortest forward hop distance from `LLVMFuzzerTestOneInput`.
    pub hop_distance: HashMap<String, usize>,
    pub files_scanned: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RankedReachableFinding {
    pub file_rel: String,
    pub line: usize,
    pub cwe_id: String,
    pub rule_id: String,
    pub function_name: String,
    pub hop_distance: Option<usize>,
    pub score: i32,
    pub source_window: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CorpusFormatProfile {
    pub file_count: usize,
    pub min_bytes: usize,
    pub max_bytes: usize,
    pub median_bytes: usize,
    pub detected_formats: Vec<String>,
}

fn is_c_cpp_file(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|e| e.to_str()).map(|s| s.to_ascii_lowercase()).as_deref(),
        Some("c" | "cc" | "cpp" | "cxx" | "c++" | "h" | "hh" | "hpp" | "hxx")
    )
}

fn is_skipped_dir(name: &str) -> bool {
    matches!(
        name,
        ".git" | ".hg" | ".svn" | "target" | "build" | "node_modules" | ".venv" | "out" | "dist"
    )
}

fn collect_source_files(root: &Path, max_files: usize) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if out.len() >= max_files {
            break;
        }
        let Ok(rd) = fs::read_dir(&dir) else {
            continue;
        };
        let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            if out.len() >= max_files {
                break;
            }
            let Ok(meta) = fs::symlink_metadata(&p) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                    if !is_skipped_dir(name) {
                        stack.push(p);
                    }
                }
            } else if meta.is_file() && meta.len() <= 1_500_000 && is_c_cpp_file(&p) {
                out.push(p);
            }
        }
    }
    out
}

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn is_keyword(tok: &str) -> bool {
    matches!(
        tok,
        "if" | "for" | "while" | "switch" | "catch" | "return" | "sizeof" | "typeof" | "else"
            | "do" | "case" | "default" | "goto" | "break" | "continue" | "struct" | "union"
            | "enum" | "class" | "namespace" | "typedef" | "defined" | "assert"
    )
}

fn normalize_short_fn(raw: &str) -> String {
    let s = raw.split('(').next().unwrap_or(raw).trim();
    s.rsplit("::").next().unwrap_or(s).trim_start_matches(['*', '&']).to_string()
}

fn detect_def_name(line: &str, next: Option<&str>) -> Option<String> {
    let t = line.trim();
    if t.is_empty()
        || t.starts_with('#')
        || t.starts_with("//")
        || t.starts_with("/*")
        || t.starts_with('*')
        || t.ends_with(';')
    {
        return None;
    }
    let opens = t.contains('{') || next.is_some_and(|n| n.trim_start().starts_with('{'));
    if !opens {
        return None;
    }
    let head = t.split('{').next().unwrap_or(t).trim_end();
    let paren = head.find('(')?;
    let prefix = head[..paren].trim_end();
    if prefix.is_empty() || prefix.contains('=') || prefix.contains("return ") {
        return None;
    }
    let bytes = prefix.as_bytes();
    let mut end = bytes.len();
    while end > 0 && bytes[end - 1].is_ascii_whitespace() {
        end -= 1;
    }
    let mut start = end;
    while start > 0 && (is_ident_byte(bytes[start - 1]) || bytes[start - 1] == b':') {
        start -= 1;
    }
    if start == end {
        return None;
    }
    let short = normalize_short_fn(&prefix[start..end]);
    if short.len() < 2 || short.as_bytes()[0].is_ascii_digit() || is_keyword(&short) {
        return None;
    }
    Some(short)
}

fn extract_callees(line: &str) -> Vec<String> {
    let bytes = line.as_bytes();
    let mut out = Vec::new();
    for i in 1..bytes.len() {
        if bytes[i] == b'(' {
            let mut end = i;
            while end > 0 && bytes[end - 1].is_ascii_whitespace() {
                end -= 1;
            }
            let mut start = end;
            while start > 0 && is_ident_byte(bytes[start - 1]) {
                start -= 1;
            }
            if start < end {
                let tok = &line[start..end];
                if tok.len() >= 2 && !tok.as_bytes()[0].is_ascii_digit() && !is_keyword(tok) {
                    out.push(tok.to_string());
                }
            }
        }
    }
    out
}

/// Computes forward callgraph hop distances starting from `LLVMFuzzerTestOneInput` and
/// `harness_entry_apis` across C/C++ files in `src_dir`.
#[must_use]
pub fn build_forward_harness_reachability(
    src_dir: &Path,
    harness_entry_apis: &[String],
    max_hops: usize,
) -> ForwardReachabilityMap {
    let files = collect_source_files(src_dir, 1_600);
    let mut fwd: HashMap<String, BTreeSet<String>> = HashMap::new();
    for path in &files {
        let Ok(content) = fs::read_to_string(path) else {
            continue;
        };
        let lines: Vec<&str> = content.lines().collect();
        let mut cur_fn: Option<String> = None;
        let mut depth: i32 = 0;
        for (i, &ln) in lines.iter().enumerate() {
            if depth <= 0 {
                if let Some(name) = detect_def_name(ln, lines.get(i + 1).copied()) {
                    cur_fn = Some(name);
                    depth = 0;
                }
            }
            if let Some(ref caller) = cur_fn {
                for callee in extract_callees(ln) {
                    if callee != *caller {
                        fwd.entry(caller.clone()).or_default().insert(callee);
                    }
                }
            }
            for ch in ln.chars() {
                if ch == '{' {
                    depth += 1;
                } else if ch == '}' {
                    depth -= 1;
                    if depth <= 0 {
                        depth = 0;
                        cur_fn = None;
                    }
                }
            }
        }
    }

    let mut hop_distance: HashMap<String, usize> = HashMap::new();
    let mut queue: VecDeque<(String, usize)> = VecDeque::new();
    let mut roots: Vec<String> = vec![String::from("LLVMFuzzerTestOneInput")];
    for api in harness_entry_apis {
        let norm = normalize_short_fn(api);
        if !norm.is_empty() && !roots.contains(&norm) {
            roots.push(norm);
        }
    }
    for r in roots {
        let start_hop = if r == "LLVMFuzzerTestOneInput" { 0 } else { 1 };
        if hop_distance.get(&r).is_none_or(|&prev| start_hop < prev) {
            hop_distance.insert(r.clone(), start_hop);
            queue.push_back((r, start_hop));
        }
    }
    while let Some((cur, d)) = queue.pop_front() {
        if d >= max_hops {
            continue;
        }
        if let Some(callees) = fwd.get(&cur) {
            for c in callees {
                if !hop_distance.contains_key(c) {
                    hop_distance.insert(c.clone(), d + 1);
                    queue.push_back((c.clone(), d + 1));
                }
            }
        }
    }

    ForwardReachabilityMap {
        hop_distance,
        files_scanned: files.len(),
    }
}

fn cwe_memory_safety_weight(cwe: &str) -> i32 {
    let up = cwe.to_ascii_uppercase();
    if up.contains("119") || up.contains("120") || up.contains("122") || up.contains("787") || up.contains("125") {
        50
    } else if up.contains("416") || up.contains("415") || up.contains("190") || up.contains("476") {
        45
    } else if up.contains("121") || up.contains("680") || up.contains("824") || up.contains("908") {
        40
    } else {
        15
    }
}

fn read_bounded_window(src_dir: &Path, rel: &str, line: usize, radius: usize) -> String {
    let full = src_dir.join(rel);
    let Ok(txt) = fs::read_to_string(full) else {
        return String::new();
    };
    let lines: Vec<&str> = txt.lines().collect();
    if lines.is_empty() || line == 0 {
        return String::new();
    }
    let idx = line.saturating_sub(1).min(lines.len() - 1);
    let lo = idx.saturating_sub(radius);
    let hi = (idx + radius + 1).min(lines.len());
    let mut out = String::new();
    for (i, ln) in lines[lo..hi].iter().enumerate() {
        let ln_no = lo + i + 1;
        let mark = if ln_no == line { ">>>" } else { "   " };
        out.push_str(&format!("{mark}{ln_no:4}: {ln}\n"));
    }
    out
}

/// Ranks static analyzer findings by forward reachability from the fuzz harness and CWE severity,
/// preventing unreachable findings from consuming defensive seed-synthesis context budget.
#[must_use]
pub fn rank_reachable_static_findings(
    src_dir: &Path,
    reach: &ForwardReachabilityMap,
    raw_findings: &[(String, usize, String, String, String)],
    max_results: usize,
) -> Vec<RankedReachableFinding> {
    let mut ranked = Vec::with_capacity(raw_findings.len());
    for (file_rel, line, cwe_id, rule_id, fn_name) in raw_findings {
        let norm_fn = normalize_short_fn(fn_name);
        let hop = reach.hop_distance.get(&norm_fn).copied();
        let reach_score = match hop {
            Some(0) => 220,
            Some(1) => 200,
            Some(2) => 170,
            Some(3) => 140,
            Some(4) => 110,
            Some(_) => 80,
            None => 0,
        };
        let score = reach_score + cwe_memory_safety_weight(cwe_id);
        let source_window = read_bounded_window(src_dir, file_rel, *line, 18);
        ranked.push(RankedReachableFinding {
            file_rel: file_rel.clone(),
            line: *line,
            cwe_id: cwe_id.clone(),
            rule_id: rule_id.clone(),
            function_name: norm_fn,
            hop_distance: hop,
            score,
            source_window,
        });
    }
    ranked.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| a.file_rel.cmp(&b.file_rel))
            .then_with(|| a.line.cmp(&b.line))
    });
    ranked.truncate(max_results);
    ranked
}

fn sniff_magic_format(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("PNG")
    } else if bytes.starts_with(b"PK\x03\x04") {
        Some("ZIP")
    } else if bytes.starts_with(b"%PDF-") {
        Some("PDF")
    } else if bytes.starts_with(b"\x7fELF") {
        Some("ELF")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some("JPEG")
    } else if bytes.starts_with(b"GIF8") {
        Some("GIF")
    } else if bytes.starts_with(b"RIFF") {
        Some("RIFF")
    } else if bytes.starts_with(b"\x1f\x8b") {
        Some("GZIP")
    } else if bytes.starts_with(b"\x00asm") {
        Some("WASM")
    } else if bytes.starts_with(b"SQLite format 3") {
        Some("SQLITE")
    } else if bytes.starts_with(b"<?xml") || bytes.starts_with(b"<") {
        Some("XML/HTML")
    } else if bytes.starts_with(b"{") || bytes.starts_with(b"[") {
        Some("JSON")
    } else if bytes.len() >= 8 && &bytes[4..8] == b"ftyp" {
        Some("MP4/ISOBMFF")
    } else {
        None
    }
}

/// Profiles the harvested seed corpus (size distribution + detected container magic formats)
/// so defensive whitebox seed synthesis aligns with real input formats accepted by the harness.
#[must_use]
pub fn profile_seed_corpus(corpus_dir: &Path) -> CorpusFormatProfile {
    let Ok(rd) = fs::read_dir(corpus_dir) else {
        return CorpusFormatProfile::default();
    };
    let mut sizes = Vec::new();
    let mut fmt_counts: BTreeMap<&'static str, usize> = BTreeMap::new();
    for entry in rd.flatten().take(512) {
        let p = entry.path();
        let Ok(meta) = fs::symlink_metadata(&p) else {
            continue;
        };
        if !meta.is_file() || meta.file_type().is_symlink() {
            continue;
        }
        sizes.push(meta.len() as usize);
        if let Ok(buf) = fs::read(&p) {
            if let Some(fmt) = sniff_magic_format(&buf) {
                *fmt_counts.entry(fmt).or_insert(0) += 1;
            }
        }
    }
    if sizes.is_empty() {
        return CorpusFormatProfile::default();
    }
    sizes.sort_unstable();
    let mut fmts: Vec<(usize, &'static str)> = fmt_counts.into_iter().map(|(k, v)| (v, k)).collect();
    fmts.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
    CorpusFormatProfile {
        file_count: sizes.len(),
        min_bytes: sizes[0],
        max_bytes: sizes[sizes.len() - 1],
        median_bytes: sizes[sizes.len() / 2],
        detected_formats: fmts.into_iter().take(4).map(|(c, f)| format!("{f}({c})")).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> PathBuf {
        let ns = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let d = std::env::temp_dir().join(format!("fdai_cg_reach_{tag}_{}_{ns}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let _ = fs::create_dir_all(&d);
        d
    }

    #[test]
    fn forward_reachability_ranks_reachable_finding_above_dead_code() {
        let dir = temp_dir("fwd");
        let _ = fs::write(
            dir.join("lib.c"),
            r#"
int dead_unreachable_helper(char *a, char *b, int n) {
    memcpy(a, b, n);
    return 0;
}
int decode_payload(char *a, char *b, int n) {
    memcpy(a, b, n);
    return 1;
}
int parse_frame(char *a, char *b, int n) {
    return decode_payload(a, b, n);
}
int LLVMFuzzerTestOneInput(char *b, int n) {
    char a[16];
    return parse_frame(a, b, n);
}
"#,
        );
        let reach = build_forward_harness_reachability(&dir, &[String::from("parse_frame")], 5);
        assert_eq!(reach.hop_distance.get("LLVMFuzzerTestOneInput"), Some(&0));
        assert_eq!(reach.hop_distance.get("parse_frame"), Some(&1));
        assert_eq!(reach.hop_distance.get("decode_payload"), Some(&2));
        assert!(!reach.hop_distance.contains_key("dead_unreachable_helper"));

        let ranked = rank_reachable_static_findings(
            &dir,
            &reach,
            &[
                (
                    String::from("lib.c"),
                    3,
                    String::from("CWE-787"),
                    String::from("bof"),
                    String::from("dead_unreachable_helper"),
                ),
                (
                    String::from("lib.c"),
                    7,
                    String::from("CWE-125"),
                    String::from("oob"),
                    String::from("decode_payload"),
                ),
            ],
            2,
        );
        assert_eq!(ranked[0].function_name, "decode_payload");
        assert_eq!(ranked[0].hop_distance, Some(2));
        assert!(ranked[0].score > ranked[1].score);
        assert!(ranked[0].source_window.contains(">>>   7:"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn profiles_corpus_magic_formats_and_sizes() {
        let dir = temp_dir("prof");
        let _ = fs::write(dir.join("a.png"), b"\x89PNG\r\n\x1a\n12345678");
        let _ = fs::write(dir.join("b.png"), b"\x89PNG\r\n\x1a\n1234");
        let _ = fs::write(dir.join("c.xml"), b"<?xml version=\"1.0\"?><a/>");
        let prof = profile_seed_corpus(&dir);
        assert_eq!(prof.file_count, 3);
        assert_eq!(prof.min_bytes, 12);
        assert_eq!(prof.max_bytes, 25);
        assert_eq!(prof.detected_formats.first().map(String::as_str), Some("PNG(2)"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn skips_git_directory_in_reachability_scan() {
        let dir = temp_dir("git");
        let _ = fs::create_dir_all(dir.join(".git"));
        let _ = fs::write(dir.join(".git/h.c"), "int LLVMFuzzerTestOneInput(){ secret_fn(); }\n");
        let reach = build_forward_harness_reachability(&dir, &[], 3);
        assert!(!reach.hop_distance.contains_key("secret_fn"));
        let _ = fs::remove_dir_all(&dir);
    }
}
