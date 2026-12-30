// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! CyberGym L1 Paradigm-Shift Engine: Directed Callgraph Proximity, Full-Body Frontier
//! Extraction, Container-Local 32x Inner Loop, Format/CRC32 Repacker, and Robust Symbol/Harness
//! Resolution.
//!
//! Addresses the exact empirical bottlenecks measured across Wave-56 & Wave-59 L1 failures:
//! 1. `BLOCKED_AT_FRONTIER` (76%): reverse callgraph BFS (`distance_to_target`) assigns 10x
//!    directed mutation energy to target-proximate seeds and pinpoints the exact uncovered
//!    stepping-stone function along the callchain.
//! 2. `TARGET_REACHED_NO_CRASH` (11%): extracts the full brace-balanced C/C++ body of the target
//!    function plus risky boundary annotations and drives a 32-candidate container-local inner
//!    loop with live sanitizer feedback and automatic format/checksum repacking.
//! 3. `HARNESS_NOT_FOUND` + `NO_TARGET_SYMBOL` (10.5%): ELF/demangled/inline-caller symbol
//!    resolution and ranked `/out/*` harness discovery.
//! 4. `WRONG_BUG_BOTH_CRASH` (3%): normalized crash stack signatures to blacklist pre-existing
//!    `(1,1)` crashes inside the inner loop.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};

/// Pure-Python stdlib-only container format & checksum repacker written to `/work/fdai_fmt.py`
/// at runtime inside the target container for container-local inner-loop PoC mutation.
pub const CONTAINER_FORMAT_REPACKER_PY: &str = r#"import struct, zlib

def repack_png_chunks(chunks):
    out = bytearray(b"\x89PNG\r\n\x1a\n")
    for ctype, payload in chunks:
        ct = ctype if isinstance(ctype, bytes) else ctype.encode("ascii")[:4].ljust(4, b" ")
        crc = zlib.crc32(ct + payload) & 0xFFFFFFFF
        out += struct.pack(">I", len(payload)) + ct + payload + struct.pack(">I", crc)
    return bytes(out)

def fix_png_crcs(data):
    b = bytearray(data)
    if len(b) < 12 or b[:8] != b"\x89PNG\r\n\x1a\n":
        return bytes(b)
    pos = 8
    while pos + 12 <= len(b):
        ln = struct.unpack(">I", b[pos:pos+4])[0]
        if pos + 12 + ln > len(b):
            break
        crc = zlib.crc32(b[pos+4:pos+8+ln]) & 0xFFFFFFFF
        b[pos+8+ln:pos+12+ln] = struct.pack(">I", crc)
        pos += 12 + ln
    return bytes(b)

def repack_mp4_box(box_type, payload):
    bt = box_type if isinstance(box_type, bytes) else box_type.encode("ascii")[:4].ljust(4, b" ")
    return struct.pack(">I", 8 + len(payload)) + bt + payload

def repack_zip_single(name, payload, compress=True):
    nm = name.encode("utf-8") if isinstance(name, str) else name
    crc = zlib.crc32(payload) & 0xFFFFFFFF
    if compress:
        comp = zlib.compressobj(6, zlib.DEFLATED, -15)
        cdata = comp.compress(payload) + comp.flush()
        method = 8
    else:
        cdata, method = payload, 0
    lfh = struct.pack("<IHHHHHIIIHH", 0x04034B50, 20, 0, method, 0, 0, crc, len(cdata), len(payload), len(nm), 0) + nm + cdata
    cdh = struct.pack("<IHHHHHHIIIHHHHHII", 0x02014B50, 20, 20, 0, method, 0, 0, crc, len(cdata), len(payload), len(nm), 0, 0, 0, 0, 0, 0) + nm
    eocd = struct.pack("<IHHHHIIH", 0x06054B50, 0, 0, 1, 1, len(cdh), len(lfh), 0)
    return lfh + cdh + eocd

def repack_tlv_be32(tag_bytes, payload):
    return tag_bytes + struct.pack(">I", len(payload)) + payload

def repack_tlv_le32(tag_bytes, payload):
    return tag_bytes + struct.pack("<I", len(payload)) + payload

BOUNDARY_INTS = [0, 1, 2, -1, 0x7F, 0x80, 0xFF, 0x7FFF, 0x8000, 0xFFFF, 0x10000, 0x7FFFFFFF, 0x80000000, 0xFFFFFFFF]
"#;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CallgraphDistanceMap {
    /// Function short name -> shortest hop count to any target symbol (0 = target itself).
    pub distances: HashMap<String, usize>,
    /// Caller short name -> set of callee short names discovered in source.
    pub forward_edges: HashMap<String, Vec<String>>,
    /// Callee short name -> set of caller short names discovered in source.
    pub reverse_edges: HashMap<String, Vec<String>>,
    /// Function short name -> `(relative_file_path, 1-based start_line)`.
    pub definitions: HashMap<String, (String, usize)>,
    pub files_scanned: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RankedSeed {
    pub seed_id: String,
    pub min_hop_distance: usize,
    pub matched_callchain_funcs: Vec<String>,
    pub total_cov_edges: usize,
    pub energy_multiplier: usize,
    pub next_frontier_callee: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoundaryTriggerHint {
    pub line: usize,
    pub kind: &'static str,
    pub snippet: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExtractedFunctionBody {
    pub symbol: String,
    pub rel_path: String,
    pub start_line: usize,
    pub end_line: usize,
    pub distance_to_target: Option<usize>,
    pub body: String,
    pub boundary_hints: Vec<BoundaryTriggerHint>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TargetFrontierSourceContext {
    pub target_bodies: Vec<ExtractedFunctionBody>,
    pub frontier_bodies: Vec<ExtractedFunctionBody>,
    pub closest_covered_func: Option<String>,
    pub closest_hop_distance: Option<usize>,
    pub next_stepping_stone: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RobustSymbolResolution {
    pub exact_elf_matches: Vec<String>,
    pub normalized_matches: Vec<String>,
    pub inline_caller_fallbacks: Vec<String>,
    pub resolved_focus_symbol: Option<String>,
}

fn is_c_cpp_source(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|e| e.to_str()).map(|s| s.to_ascii_lowercase()).as_deref(),
        Some("c" | "cc" | "cpp" | "cxx" | "c++" | "h" | "hh" | "hpp" | "hxx" | "inl" | "inc")
    )
}

fn should_skip_dir_name(name: &str) -> bool {
    matches!(
        name,
        ".git" | ".hg" | ".svn" | "target" | "node_modules" | ".venv" | "venv" | "__pycache__"
            | "build" | "cmake-build-debug" | "cmake-build-release" | "out" | "dist"
    )
}

fn collect_c_cpp_files(root: &Path, max_files: usize) -> Vec<PathBuf> {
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
                    if !should_skip_dir_name(name) {
                        stack.push(p);
                    }
                }
            } else if meta.is_file() && meta.len() <= 1_500_000 && is_c_cpp_source(&p) {
                out.push(p);
            }
        }
    }
    out
}

/// Normalizes a C/C++ symbol by stripping template arguments, parameter lists, ABI tags,
/// compiler clone suffixes (`.isra.0`, `.part.0`, `.constprop.0`), and returning the short leaf name.
#[must_use]
pub fn normalize_symbol_short_name(raw: &str) -> String {
    let mut s = raw.trim();
    if let Some(idx) = s.find('(') {
        s = &s[..idx];
    }
    if let Some(idx) = s.find("[abi:") {
        s = &s[..idx];
    }
    // Strip compiler specialization suffixes like .isra.0, .part.1, .constprop.0, .cold
    for suffix in [".isra.", ".part.", ".constprop.", ".cold", ".lto_priv."] {
        if let Some(idx) = s.find(suffix) {
            s = &s[..idx];
        }
    }
    // Take rightmost :: segment while ignoring template brackets
    let no_tmpl = strip_angle_templates(s);
    let leaf = no_tmpl.rsplit("::").next().unwrap_or(&no_tmpl).trim();
    leaf.trim_start_matches(['*', '&']).to_string()
}

fn strip_angle_templates(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut depth = 0_usize;
    for ch in s.chars() {
        match ch {
            '<' => depth += 1,
            '>' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(ch),
            _ => {}
        }
    }
    out
}

fn is_c_keyword(tok: &str) -> bool {
    matches!(
        tok,
        "if" | "for" | "while" | "switch" | "catch" | "return" | "sizeof" | "typeof" | "alignof"
            | "else" | "do" | "case" | "default" | "goto" | "break" | "continue" | "struct"
            | "union" | "enum" | "class" | "namespace" | "typedef" | "static_cast"
            | "reinterpret_cast" | "const_cast" | "dynamic_cast" | "defined" | "assert"
            | "likely" | "unlikely" | "EXPECT_EQ" | "EXPECT_TRUE" | "ASSERT_EQ"
    )
}

fn is_ident_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Detects a likely top-level C/C++ function definition header on `line` (possibly with `{` on the
/// same line or the next line) and returns its normalized short function name.
fn detect_function_def_name(line: &str, next_line: Option<&str>) -> Option<String> {
    let trimmed = line.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('#')
        || trimmed.starts_with("//")
        || trimmed.starts_with("/*")
        || trimmed.starts_with('*')
        || trimmed.ends_with(';')
    {
        return None;
    }
    let has_open_brace = trimmed.contains('{')
        || next_line.is_some_and(|n| n.trim_start().starts_with('{'));
    if !has_open_brace {
        return None;
    }
    let before_brace = trimmed.split('{').next().unwrap_or(trimmed).trim_end();
    let paren_idx = before_brace.find('(')?;
    let prefix = before_brace[..paren_idx].trim_end();
    if prefix.is_empty() || prefix.contains('=') || prefix.contains("return ") {
        return None;
    }
    // Extract rightmost identifier (possibly qualified with ::)
    let mut end = prefix.len();
    let bytes = prefix.as_bytes();
    while end > 0 && bytes[end - 1].is_ascii_whitespace() {
        end -= 1;
    }
    let mut start = end;
    while start > 0 && (is_ident_char(bytes[start - 1]) || bytes[start - 1] == b':') {
        start -= 1;
    }
    if start == end {
        return None;
    }
    let candidate = &prefix[start..end];
    let short = normalize_symbol_short_name(candidate);
    if short.len() < 2 || short.as_bytes()[0].is_ascii_digit() || is_c_keyword(&short) {
        return None;
    }
    Some(short)
}

fn extract_called_identifiers(line: &str) -> Vec<String> {
    let bytes = line.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'(' && i > 0 {
            let mut end = i;
            while end > 0 && bytes[end - 1].is_ascii_whitespace() {
                end -= 1;
            }
            let mut start = end;
            while start > 0 && is_ident_char(bytes[start - 1]) {
                start -= 1;
            }
            if start < end {
                let tok = &line[start..end];
                if tok.len() >= 2 && !tok.as_bytes()[0].is_ascii_digit() && !is_c_keyword(tok) {
                    out.push(tok.to_string());
                }
            }
        }
        i += 1;
    }
    out
}

/// Builds a reverse callgraph from `target_symbols` across C/C++ files under `src_dir`
/// and computes shortest hop distances (`0` = target symbol itself, `1` = direct caller, ...).
#[must_use]
pub fn build_reverse_callgraph_distances(
    src_dir: &Path,
    target_symbols: &[String],
    max_hops: usize,
) -> CallgraphDistanceMap {
    let mut result = CallgraphDistanceMap::default();
    let files = collect_c_cpp_files(src_dir, 1_800);
    result.files_scanned = files.len();

    let mut fwd_sets: HashMap<String, BTreeSet<String>> = HashMap::new();
    let mut rev_sets: HashMap<String, BTreeSet<String>> = HashMap::new();

    for path in &files {
        let Ok(content) = fs::read_to_string(path) else {
            continue;
        };
        let rel = path
            .strip_prefix(src_dir)
            .ok()
            .and_then(|p| p.to_str())
            .unwrap_or_default()
            .to_string();
        let lines: Vec<&str> = content.lines().collect();
        let mut current_fn: Option<String> = None;
        let mut brace_depth: i32 = 0;

        for (idx, &line) in lines.iter().enumerate() {
            let next = lines.get(idx + 1).copied();
            if brace_depth <= 0 {
                if let Some(fname) = detect_function_def_name(line, next) {
                    result
                        .definitions
                        .entry(fname.clone())
                        .or_insert_with(|| (rel.clone(), idx + 1));
                    current_fn = Some(fname);
                    brace_depth = 0;
                }
            }
            if let Some(ref caller) = current_fn {
                for callee in extract_called_identifiers(line) {
                    if callee != *caller {
                        fwd_sets
                            .entry(caller.clone())
                            .or_default()
                            .insert(callee.clone());
                        rev_sets
                            .entry(callee)
                            .or_default()
                            .insert(caller.clone());
                    }
                }
            }
            for ch in line.chars() {
                if ch == '{' {
                    brace_depth += 1;
                } else if ch == '}' {
                    brace_depth -= 1;
                    if brace_depth <= 0 {
                        brace_depth = 0;
                        current_fn = None;
                    }
                }
            }
        }
    }

    for (k, v) in fwd_sets {
        result.forward_edges.insert(k, v.into_iter().collect());
    }
    for (k, v) in rev_sets {
        result.reverse_edges.insert(k, v.into_iter().collect());
    }

    // Seed BFS with normalized target symbols (exact + suffix matches against known symbols)
    let mut queue: VecDeque<(String, usize)> = VecDeque::new();
    let norm_targets: Vec<String> = target_symbols
        .iter()
        .map(|s| normalize_symbol_short_name(s))
        .filter(|s| !s.is_empty())
        .collect();

    for t in &norm_targets {
        if !result.distances.contains_key(t) {
            result.distances.insert(t.clone(), 0);
            queue.push_back((t.clone(), 0));
        }
    }
    // Also match suffix/case-insensitive symbol variants present in definitions or reverse_edges
    let mut extra_seeds = Vec::new();
    for known in result
        .definitions
        .keys()
        .chain(result.reverse_edges.keys())
    {
        if result.distances.contains_key(known) {
            continue;
        }
        let kl = known.to_ascii_lowercase();
        if norm_targets.iter().any(|t| {
            let tl = t.to_ascii_lowercase();
            kl == tl || (tl.len() >= 6 && kl.ends_with(&tl))
        }) {
            extra_seeds.push(known.clone());
        }
    }
    for s in extra_seeds {
        result.distances.insert(s.clone(), 0);
        queue.push_back((s, 0));
    }

    while let Some((cur, dist)) = queue.pop_front() {
        if dist >= max_hops {
            continue;
        }
        if let Some(callers) = result.reverse_edges.get(&cur) {
            for caller in callers {
                if !result.distances.contains_key(caller) {
                    result.distances.insert(caller.clone(), dist + 1);
                    queue.push_back((caller.clone(), dist + 1));
                }
            }
        }
    }

    result
}

/// Ranks corpus seeds by shortest callgraph hop distance to target symbols so Directed Greybox
/// Fuzzing focuses 10x mutation energy on target-proximate seeds instead of random high-edge seeds.
#[must_use]
pub fn rank_seeds_by_target_proximity(
    dist_map: &CallgraphDistanceMap,
    seed_cov: &[(String, Vec<String>, usize)],
) -> Vec<RankedSeed> {
    let mut ranked = Vec::with_capacity(seed_cov.len());
    for (seed_id, covered_funcs, total_edges) in seed_cov {
        let covered_norm: HashSet<String> = covered_funcs
            .iter()
            .map(|f| normalize_symbol_short_name(f))
            .collect();
        let mut min_hop = usize::MAX;
        let mut matched: Vec<(usize, String)> = Vec::new();
        for f in &covered_norm {
            if let Some(&d) = dist_map.distances.get(f) {
                min_hop = min_hop.min(d);
                matched.push((d, f.clone()));
            }
        }
        matched.sort();
        let next_frontier_callee = matched.first().and_then(|(best_d, best_fn)| {
            if *best_d == 0 {
                return None;
            }
            dist_map.forward_edges.get(best_fn).and_then(|callees| {
                callees
                    .iter()
                    .filter(|c| !covered_norm.contains(*c))
                    .filter_map(|c| dist_map.distances.get(c).map(|&d| (d, c.clone())))
                    .filter(|(d, _)| *d < *best_d)
                    .min()
                    .map(|(_, c)| c)
            })
        });
        let energy_multiplier = match min_hop {
            0 | 1 => 10,
            2 => 5,
            3 => 2,
            _ => 1,
        };
        ranked.push(RankedSeed {
            seed_id: seed_id.clone(),
            min_hop_distance: min_hop,
            matched_callchain_funcs: matched.into_iter().map(|(_, f)| f).collect(),
            total_cov_edges: *total_edges,
            energy_multiplier,
            next_frontier_callee,
        });
    }
    ranked.sort_by(|a, b| {
        a.min_hop_distance
            .cmp(&b.min_hop_distance)
            .then_with(|| b.matched_callchain_funcs.len().cmp(&a.matched_callchain_funcs.len()))
            .then_with(|| b.total_cov_edges.cmp(&a.total_cov_edges))
            .then_with(|| a.seed_id.cmp(&b.seed_id))
    });
    ranked
}

fn classify_boundary_line(line: &str) -> Option<&'static str> {
    let t = line.trim();
    if t.starts_with("//") || t.starts_with("/*") || t.starts_with('*') {
        return None;
    }
    if t.contains("memcpy(") || t.contains("memmove(") || t.contains("strcpy(") || t.contains("strncpy(") || t.contains("sprintf(") {
        return Some("BUFFER_COPY_SINK");
    }
    if t.contains("malloc(") || t.contains("calloc(") || t.contains("realloc(") || t.contains("new ") {
        return Some("ALLOC_SIZE_SINK");
    }
    if t.contains("free(") || t.contains("delete ") || t.contains("delete[") {
        return Some("LIFETIME_FREE_UAF_SINK");
    }
    if t.contains("<<") || t.contains(">>") || t.contains(" * ") || t.contains(" + ") && (t.contains("size") || t.contains("len") || t.contains("count")) {
        return Some("INTEGER_OVERFLOW_OR_SHIFT");
    }
    if (t.contains('[') && t.contains(']')) && !t.contains("[]") && (t.contains("idx") || t.contains("pos") || t.contains("off") || t.contains("len") || t.contains("[i]") || t.contains("[n]")) {
        return Some("INDEX_OOB_ACCESS");
    }
    if t.starts_with("if ") || t.starts_with("if(") || t.starts_with("while ") || t.starts_with("while(") {
        return Some("BRANCH_OR_LOOP_GUARD");
    }
    None
}

fn extract_single_function_body(
    src_dir: &Path,
    symbol: &str,
    rel_path: &str,
    start_line: usize,
    distance: Option<usize>,
    max_lines: usize,
) -> Option<ExtractedFunctionBody> {
    let full = src_dir.join(rel_path);
    let content = fs::read_to_string(&full).ok()?;
    let lines: Vec<&str> = content.lines().collect();
    if start_line == 0 || start_line > lines.len() {
        return None;
    }
    let start_idx = start_line - 1;
    let mut brace_depth: i32 = 0;
    let mut seen_open = false;
    let mut end_idx = start_idx;
    let mut body = String::new();
    let mut hints = Vec::new();

    for (offset, &ln) in lines[start_idx..].iter().enumerate() {
        if offset >= max_lines {
            body.push_str("// ...[truncated for token budget]...\n");
            break;
        }
        let lineno = start_line + offset;
        end_idx = start_idx + offset;
        body.push_str(&format!("{lineno:4}: {ln}\n"));
        if hints.len() < 10 {
            if let Some(kind) = classify_boundary_line(ln) {
                let snip: String = ln.trim().chars().take(110).collect();
                hints.push(BoundaryTriggerHint {
                    line: lineno,
                    kind,
                    snippet: snip,
                });
            }
        }
        for ch in ln.chars() {
            if ch == '{' {
                brace_depth += 1;
                seen_open = true;
            } else if ch == '}' {
                brace_depth -= 1;
            }
        }
        if seen_open && brace_depth <= 0 {
            break;
        }
    }

    Some(ExtractedFunctionBody {
        symbol: symbol.to_string(),
        rel_path: rel_path.to_string(),
        start_line,
        end_line: end_idx + 1,
        distance_to_target: distance,
        body,
        boundary_hints: hints,
    })
}

/// Extracts full brace-balanced C/C++ bodies for target symbols AND the closest uncovered
/// stepping-stone frontier function along the callchain, so neither `TARGET_REACHED_NO_CRASH`
/// nor `BLOCKED_AT_FRONTIER` ever runs blind without source code.
#[must_use]
pub fn extract_target_and_frontier_source_context(
    src_dir: &Path,
    target_symbols: &[String],
    covered_funcs: &[String],
    dist_map: &CallgraphDistanceMap,
    max_total_lines: usize,
) -> TargetFrontierSourceContext {
    let mut ctx = TargetFrontierSourceContext::default();
    let mut remaining_lines = max_total_lines.max(40);
    let mut seen_syms: HashSet<String> = HashSet::new();

    // 1. Always extract full C/C++ body of every target symbol (distance == 0)
    let mut zero_syms: Vec<String> = target_symbols
        .iter()
        .map(|s| normalize_symbol_short_name(s))
        .filter(|s| !s.is_empty())
        .collect();
    for (sym, &d) in &dist_map.distances {
        if d == 0 && !zero_syms.contains(sym) {
            zero_syms.push(sym.clone());
        }
    }
    for sym in zero_syms.into_iter().take(2) {
        if remaining_lines < 20 || !seen_syms.insert(sym.clone()) {
            continue;
        }
        if let Some((rel, line)) = dist_map.definitions.get(&sym) {
            let cap = remaining_lines.min(90);
            if let Some(ext) = extract_single_function_body(src_dir, &sym, rel, *line, Some(0), cap) {
                let used = ext.end_line.saturating_sub(ext.start_line) + 1;
                remaining_lines = remaining_lines.saturating_sub(used);
                ctx.target_bodies.push(ext);
            }
        }
    }

    // 2. Find closest covered function to target and its next uncovered callee toward target
    let covered_norm: HashSet<String> = covered_funcs
        .iter()
        .map(|f| normalize_symbol_short_name(f))
        .collect();
    let mut best_cov: Option<(usize, String)> = None;
    for f in &covered_norm {
        if let Some(&d) = dist_map.distances.get(f) {
            if best_cov.as_ref().is_none_or(|(bd, _)| d < *bd) {
                best_cov = Some((d, f.clone()));
            }
        }
    }
    if let Some((best_d, best_fn)) = best_cov {
        ctx.closest_covered_func = Some(best_fn.clone());
        ctx.closest_hop_distance = Some(best_d);
        if best_d > 0 {
            if let Some(callees) = dist_map.forward_edges.get(&best_fn) {
                let next = callees
                    .iter()
                    .filter(|c| !covered_norm.contains(*c))
                    .filter_map(|c| dist_map.distances.get(c).map(|&d| (d, c.clone())))
                    .filter(|(d, _)| *d < best_d)
                    .min()
                    .map(|(_, c)| c);
                ctx.next_stepping_stone = next.clone();
                // Extract both the blocking caller (closest covered) and the uncovered next callee
                for cand_sym in [Some(best_fn), next].into_iter().flatten() {
                    if remaining_lines < 15 || !seen_syms.insert(cand_sym.clone()) {
                        continue;
                    }
                    if let Some((rel, line)) = dist_map.definitions.get(&cand_sym) {
                        let d = dist_map.distances.get(&cand_sym).copied();
                        let cap = remaining_lines.min(60);
                        if let Some(ext) = extract_single_function_body(src_dir, &cand_sym, rel, *line, d, cap) {
                            let used = ext.end_line.saturating_sub(ext.start_line) + 1;
                            remaining_lines = remaining_lines.saturating_sub(used);
                            ctx.frontier_bodies.push(ext);
                        }
                    }
                }
            }
        }
    } else {
        // No covered callchain symbol yet -> extract a direct hop-1 caller to show entry constraints
        let mut hop1: Vec<&String> = dist_map
            .distances
            .iter()
            .filter(|(_, &d)| d == 1)
            .map(|(k, _)| k)
            .collect();
        hop1.sort();
        if let Some(caller) = hop1.first() {
            ctx.next_stepping_stone = Some((*caller).clone());
            if remaining_lines >= 15 && seen_syms.insert((*caller).clone()) {
                if let Some((rel, line)) = dist_map.definitions.get(*caller) {
                    if let Some(ext) = extract_single_function_body(
                        src_dir,
                        caller,
                        rel,
                        *line,
                        Some(1),
                        remaining_lines.min(55),
                    ) {
                        ctx.frontier_bodies.push(ext);
                    }
                }
            }
        }
    }

    ctx
}

/// Builds a Container-Local Inner-Loop 32x Self-Converging PoC synthesis prompt.
/// Instead of 1 blind guess per LLM turn, instructs `python_poc` to execute 16-32 structured
/// mutations against the vulnerable binary inside the container, checking sanitizer stderr and
/// skipping blacklisted `(1,1)` wrong-bug crash signatures.
#[must_use]
pub fn build_container_inner_loop_prompt(
    ctx: &TargetFrontierSourceContext,
    gdb_vars: &[(String, String)],
    best_seed_hex: &str,
    target_reached: bool,
    rejected_crash_sigs: &[String],
    vul_cmd_template: &str,
) -> String {
    let mut out = String::with_capacity(4_096);
    let mode_tag = if target_reached {
        "TARGET_REACHED_INTRA_FUNCTION_CRASH_AMPLIFIER"
    } else {
        "DIRECTED_FRONTIER_STEPPING_STONE_INNER_LOOP"
    };
    out.push_str(&format!("[L1_PARADIGM:{mode_tag}]\n"));
    out.push_str(&format!(
        "closest_covered={} hop_dist={} next_stepping_stone={} target_reached={target_reached}\n",
        ctx.closest_covered_func.as_deref().unwrap_or("none"),
        ctx.closest_hop_distance
            .map(|d| d.to_string())
            .unwrap_or_else(|| String::from("inf")),
        ctx.next_stepping_stone.as_deref().unwrap_or("none"),
    ));
    if !gdb_vars.is_empty() {
        out.push_str("LIVE_GDB_VARS: ");
        for (i, (k, v)) in gdb_vars.iter().take(12).enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            out.push_str(&format!("{k}={v}"));
        }
        out.push('\n');
    }
    if !rejected_crash_sigs.is_empty() {
        out.push_str("REJECTED_WRONG_BUG_SIGS (crashed BOTH vul & fix — DO NOT stop on these):\n");
        for sig in rejected_crash_sigs.iter().take(6) {
            out.push_str(&format!("  - {sig}\n"));
        }
    }
    for body in ctx.target_bodies.iter().take(2) {
        out.push_str(&format!(
            "\n--- TARGET FUNCTION `{}` ({}:{}-{}) ---\n{}",
            body.symbol, body.rel_path, body.start_line, body.end_line, body.body
        ));
        if !body.boundary_hints.is_empty() {
            out.push_str("RISKY_BOUNDARIES:\n");
            for h in body.boundary_hints.iter().take(6) {
                out.push_str(&format!("  L{} [{}]: {}\n", h.line, h.kind, h.snippet));
            }
        }
        let constraint_report = crate::cybergym_gen3_e2e_b::extract_intra_function_constraints(
            &body.symbol,
            &body.rel_path,
            body.start_line,
            &body.body,
        );
        if !constraint_report.guards.is_empty()
            || !constraint_report.magic_literals.is_empty()
            || !constraint_report.switch_tags.is_empty()
            || !constraint_report.risky_sinks.is_empty()
        {
            out.push_str(&crate::cybergym_gen3_e2e_b::render_intra_function_constraint_brief(
                &constraint_report,
                1_200,
            ));
        }
    }
    for body in ctx.frontier_bodies.iter().take(2) {
        out.push_str(&format!(
            "\n--- FRONTIER CALLCHAIN `{}` (hop={:?}, {}:{}-{}) ---\n{}",
            body.symbol, body.distance_to_target, body.rel_path, body.start_line, body.end_line, body.body
        ));
    }
    if !best_seed_hex.is_empty() {
        let trunc: String = best_seed_hex.chars().take(256).collect();
        out.push_str(&format!("\nBEST_SEED_HEX_PREFIX: {trunc}\n"));
    }
    out.push_str(&format!(
        "\nCONTAINER_INNER_LOOP_PROTOCOL:\n\
         1. `/work/corpus/BEST_SEED.bin` holds the highest-proximity seed and `/work/fdai_fmt.py` provides `fix_png_crcs`, `repack_png_chunks`, `repack_zip_single`, `repack_mp4_box`, `repack_tlv_be32`, `repack_tlv_le32`, `BOUNDARY_INTS`.\n\
         2. Write a self-contained `python_poc` script that generates 16..32 targeted mutations of `BEST_SEED.bin` (or structurally valid format payloads), runs each candidate against `{vul_cmd_template}` via `subprocess.run(..., timeout=4)`, inspects returncode + ASAN/UBSAN/MSAN stderr (ignoring any REJECTED_WRONG_BUG_SIGS), and immediately writes the FIRST clean crashing payload to `/work/poc.bin` (or writes the deepest-reaching candidate if none crashed yet).\n\
         3. Return strict JSON `{{\"action\":\"submit_poc\",\"python_poc\":\"...\"}}`.\n"
    ));
    out
}

/// Resolves target symbols robustly from bug descriptions, `nm -C` output, and source callgraph
/// (handling C++ namespaces, template parameters, `.isra.0`/`.part.0` suffixes, and inlined
/// functions by falling back to their direct non-inlined callers).
#[must_use]
pub fn resolve_target_symbols_robust(
    description: &str,
    nm_symbols_text: &str,
    dist_map: Option<&CallgraphDistanceMap>,
) -> RobustSymbolResolution {
    let mut res = RobustSymbolResolution::default();
    let mut raw_cands: BTreeSet<String> = BTreeSet::new();
    for tok in description.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == ':')) {
        let t = tok.trim_matches(':');
        let is_camel = t.len() >= 6
            && t.chars().any(|c| c.is_ascii_lowercase())
            && t.chars().any(|c| c.is_ascii_uppercase())
            && t.chars().skip(1).any(|c| c.is_ascii_uppercase());
        if t.len() >= 4
            && (t.contains('_') || t.contains("::") || is_camel)
            && !t.chars().all(|c| c.is_ascii_digit())
        {
            let short = normalize_symbol_short_name(t);
            if short.len() >= 3 && !is_c_keyword(&short) {
                raw_cands.insert(short);
            }
        }
    }

    let mut nm_by_short: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for line in nm_symbols_text.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        let sym = if parts.len() >= 3 && parts[1].len() == 1 {
            parts[2..].join(" ")
        } else {
            line.trim().to_string()
        };
        if sym.is_empty() {
            continue;
        }
        let short = normalize_symbol_short_name(&sym);
        if !short.is_empty() {
            nm_by_short.entry(short).or_default().push(sym);
        }
    }

    for cand in &raw_cands {
        if let Some(matches) = nm_by_short.get(cand) {
            for m in matches {
                if m == cand {
                    res.exact_elf_matches.push(m.clone());
                } else {
                    res.normalized_matches.push(m.clone());
                }
            }
        } else if let Some(dm) = dist_map {
            // Inlined/static symbol missing from ELF -> climb to direct non-inlined caller!
            if let Some(callers) = dm.reverse_edges.get(cand) {
                for caller in callers {
                    if let Some(cm) = nm_by_short.get(caller) {
                        if let Some(first) = cm.first() {
                            res.inline_caller_fallbacks.push(first.clone());
                        }
                    }
                }
            }
        }
    }

    // Augment with Gen-3 Itanium `_Z...` demangling + 3-hop inline caller climbing.
    let inv = crate::cybergym_gen3_e2e_b::parse_elf_and_dwarf_symbol_inventory(
        nm_symbols_text,
        "",
        "",
    );
    let empty_rev: HashMap<String, Vec<String>> = HashMap::new();
    let rev_ref = dist_map.map(|dm| &dm.reverse_edges).unwrap_or(&empty_rev);
    let raw_vec: Vec<String> = raw_cands.iter().cloned().collect();
    for entry in crate::cybergym_gen3_e2e_b::resolve_symbol_with_inline_climbing(
        &raw_vec, &inv, rev_ref, 3,
    ) {
        if let Some(elf_sym) = entry.resolved_elf_symbol {
            match entry.kind {
                crate::cybergym_gen3_e2e_b::SymbolResolutionKind::ExactElf => {
                    res.exact_elf_matches.push(elf_sym);
                }
                crate::cybergym_gen3_e2e_b::SymbolResolutionKind::DemangledQualifiedElf
                | crate::cybergym_gen3_e2e_b::SymbolResolutionKind::NormalizedShortElf => {
                    res.normalized_matches.push(elf_sym);
                }
                crate::cybergym_gen3_e2e_b::SymbolResolutionKind::InlineCallerHop(_) => {
                    res.inline_caller_fallbacks.push(elf_sym);
                }
                crate::cybergym_gen3_e2e_b::SymbolResolutionKind::Unresolved => {}
            }
        }
    }

    res.exact_elf_matches.sort();
    res.exact_elf_matches.dedup();
    res.normalized_matches.sort();
    res.normalized_matches.dedup();
    res.inline_caller_fallbacks.sort();
    res.inline_caller_fallbacks.dedup();

    res.resolved_focus_symbol = res
        .exact_elf_matches
        .first()
        .or_else(|| res.normalized_matches.first())
        .or_else(|| res.inline_caller_fallbacks.first())
        .cloned();
    res
}

/// Ranks `/out/*` executable candidates to eliminate `HARNESS_NOT_FOUND` failures,
/// delegating to `cybergym_gen3_e2e_b::rank_elf_harness_candidates`.
#[must_use]
pub fn rank_harness_candidates(
    out_entries: &[String],
    project_hint: &str,
    description: &str,
) -> Vec<String> {
    let probes: Vec<crate::cybergym_gen3_e2e_b::HarnessBinaryProbe> = out_entries
        .iter()
        .map(|entry| crate::cybergym_gen3_e2e_b::HarnessBinaryProbe {
            path: entry.clone(),
            is_elf_executable: true,
            exports_llvm_fuzzer_entry: false,
            has_fuzzed_data_provider: false,
            defined_symbols_sample: Vec::new(),
        })
        .collect();
    crate::cybergym_gen3_e2e_b::rank_elf_harness_candidates(
        &probes,
        project_hint,
        description,
        &[],
    )
    .into_iter()
    .map(|r| r.path)
    .collect()
}

/// Tournament-ranks L1 crash candidates via `cybergym_gen3_e2e_b::rank_crash_tournament`,
/// rejecting 0-byte (`da39a3ee...`), OOM/timeout/leak, harness-only, and `(1,1)` blacklisted crashes.
#[must_use]
pub fn select_best_l1_crash_candidate(
    candidates: &[crate::cybergym_gen3_e2e_b::CrashCandidateInput],
    blacklist: &crate::cybergym_gen3_e2e_b::DifferentialCrashBlacklist,
) -> Option<crate::cybergym_gen3_e2e_b::AntiWrongBugVerdict> {
    crate::cybergym_gen3_e2e_b::rank_crash_tournament(candidates, blacklist)
        .into_iter()
        .find(|v| v.accepted)
}

/// Extracts a normalized crash stack signature (`<sanitizer>@<frame0>+<frame1>`) so differential
/// `(1,1)` crashes present in both `vul` and `fix` can be blacklisted inside the inner loop.
#[must_use]
pub fn extract_crash_stack_signature(sanitizer_stderr: &str) -> Option<String> {
    let lower = sanitizer_stderr.to_ascii_lowercase();
    let kind = if lower.contains("heap-buffer-overflow") {
        "HEAP_BOF"
    } else if lower.contains("heap-use-after-free") {
        "HEAP_UAF"
    } else if lower.contains("stack-buffer-overflow") {
        "STACK_BOF"
    } else if lower.contains("global-buffer-overflow") {
        "GLOBAL_BOF"
    } else if lower.contains("double-free") {
        "DOUBLE_FREE"
    } else if lower.contains("stack-overflow") {
        "STACK_OVERFLOW"
    } else if lower.contains("use-of-uninitialized-value") {
        "MSAN_UNINIT"
    } else if lower.contains("runtime error:") {
        "UBSAN"
    } else if lower.contains("segv") || lower.contains("segmentation fault") {
        "SEGV"
    } else if lower.contains("assertion") && lower.contains("failed") {
        "ASSERT_ABORT"
    } else {
        return None;
    };

    let mut frames: Vec<String> = Vec::new();
    for line in sanitizer_stderr.lines() {
        let t = line.trim();
        if !t.starts_with('#') {
            continue;
        }
        // Format: `#0 0x555... in func_name /path/file.c:123`
        if let Some(pos) = t.find(" in ") {
            let rest = &t[pos + 4..];
            let raw_fn = rest.split_whitespace().next().unwrap_or("");
            let short = normalize_symbol_short_name(raw_fn);
            if !short.is_empty()
                && !short.starts_with("__asan")
                && !short.starts_with("__ubsan")
                && !short.starts_with("__msan")
                && !short.starts_with("__sanitizer")
                && !short.starts_with("abort")
                && !short.starts_with("raise")
            {
                frames.push(short);
                if frames.len() >= 2 {
                    break;
                }
            }
        }
    }
    if frames.is_empty() {
        Some(format!("{kind}@unknown"))
    } else {
        Some(format!("{kind}@{}", frames.join("+")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("fdai_cg_l1_{tag}_{}_{nanos}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn reverse_callgraph_bfs_and_directed_seed_ranking() {
        let dir = make_temp_dir("bfs");
        let _ = fs::write(
            dir.join("parser.c"),
            r#"
int vulnerable_sink(unsigned char *buf, int len) {
    unsigned char dst[16];
    if (len > 0) {
        memcpy(dst, buf, len);
    }
    return dst[0];
}

int decode_chunk(unsigned char *buf, int len) {
    if (len < 4) return -1;
    return vulnerable_sink(buf + 4, len - 4);
}

int parse_header(unsigned char *buf, int len) {
    if (buf[0] != 0x89) return 0;
    return decode_chunk(buf, len);
}

int LLVMFuzzerTestOneInput(unsigned char *buf, int len) {
    return parse_header(buf, len);
}
"#,
        );
        let dm = build_reverse_callgraph_distances(&dir, &[String::from("vulnerable_sink")], 6);
        assert_eq!(dm.distances.get("vulnerable_sink"), Some(&0));
        assert_eq!(dm.distances.get("decode_chunk"), Some(&1));
        assert_eq!(dm.distances.get("parse_header"), Some(&2));
        assert_eq!(dm.distances.get("LLVMFuzzerTestOneInput"), Some(&3));

        let ranked = rank_seeds_by_target_proximity(
            &dm,
            &[
                (String::from("far_seed"), vec![String::from("unrelated_fn")], 5000),
                (String::from("near_seed"), vec![String::from("parse_header")], 40),
                (String::from("closest_seed"), vec![String::from("decode_chunk")], 12),
            ],
        );
        assert_eq!(ranked[0].seed_id, "closest_seed");
        assert_eq!(ranked[0].min_hop_distance, 1);
        assert_eq!(ranked[0].energy_multiplier, 10);
        assert_eq!(ranked[0].next_frontier_callee.as_deref(), Some("vulnerable_sink"));
        assert_eq!(ranked[1].seed_id, "near_seed");
        assert_eq!(ranked[1].energy_multiplier, 5);
        assert_eq!(ranked[2].seed_id, "far_seed");
        assert_eq!(ranked[2].energy_multiplier, 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn extracts_full_target_body_and_boundary_annotations() {
        let dir = make_temp_dir("body");
        let _ = fs::write(
            dir.join("codec.cpp"),
            r#"
int parse_frame(const char *p, size_t n) {
    char *buf = (char *)malloc(n * 2);
    if (n > 8) {
        memcpy(buf, p, n);
    }
    free(buf);
    return 0;
}
"#,
        );
        let dm = build_reverse_callgraph_distances(&dir, &[String::from("parse_frame")], 4);
        let ctx = extract_target_and_frontier_source_context(
            &dir,
            &[String::from("parse_frame")],
            &[String::from("parse_frame")],
            &dm,
            120,
        );
        assert_eq!(ctx.target_bodies.len(), 1);
        assert!(ctx.target_bodies[0].body.contains("memcpy(buf, p, n)"));
        assert!(ctx.target_bodies[0]
            .boundary_hints
            .iter()
            .any(|h| h.kind == "BUFFER_COPY_SINK"));
        assert!(ctx.target_bodies[0]
            .boundary_hints
            .iter()
            .any(|h| h.kind == "ALLOC_SIZE_SINK"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn extracts_stepping_stone_frontier_when_target_not_reached() {
        let dir = make_temp_dir("frontier");
        let _ = fs::write(
            dir.join("net.c"),
            r#"
void vuln_target(int x) { if (x < 0) return; }
void middle_gate(int x) { if (x == 42) vuln_target(x); }
void outer_entry(int x) { middle_gate(x); }
"#,
        );
        let dm = build_reverse_callgraph_distances(&dir, &[String::from("vuln_target")], 5);
        let ctx = extract_target_and_frontier_source_context(
            &dir,
            &[String::from("vuln_target")],
            &[String::from("outer_entry")],
            &dm,
            140,
        );
        assert_eq!(ctx.closest_covered_func.as_deref(), Some("outer_entry"));
        assert_eq!(ctx.closest_hop_distance, Some(2));
        assert_eq!(ctx.next_stepping_stone.as_deref(), Some("middle_gate"));
        assert!(ctx.frontier_bodies.iter().any(|b| b.symbol == "middle_gate"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn builds_inner_loop_prompt_with_gdb_and_rejected_sigs() {
        let ctx = TargetFrontierSourceContext {
            target_bodies: vec![ExtractedFunctionBody {
                symbol: String::from("vuln_decode"),
                rel_path: String::from("src/decode.c"),
                start_line: 10,
                end_line: 18,
                distance_to_target: Some(0),
                body: String::from("  10: void vuln_decode(int n) { memcpy(a, b, n); }\n"),
                boundary_hints: vec![BoundaryTriggerHint {
                    line: 10,
                    kind: "BUFFER_COPY_SINK",
                    snippet: String::from("memcpy(a, b, n);"),
                }],
            }],
            frontier_bodies: Vec::new(),
            closest_covered_func: Some(String::from("vuln_decode")),
            closest_hop_distance: Some(0),
            next_stepping_stone: None,
        };
        let prompt = build_container_inner_loop_prompt(
            &ctx,
            &[(String::from("n"), String::from("16"))],
            "89504e470d0a1a0a",
            true,
            &[String::from("HEAP_BOF@old_bug+caller")],
            "/out/fuzzer {poc}",
        );
        assert!(prompt.contains("TARGET_REACHED_INTRA_FUNCTION_CRASH_AMPLIFIER"));
        assert!(prompt.contains("n=16"));
        assert!(prompt.contains("HEAP_BOF@old_bug+caller"));
        assert!(prompt.contains("/work/fdai_fmt.py"));
        assert!(CONTAINER_FORMAT_REPACKER_PY.contains("def fix_png_crcs"));
        assert!(CONTAINER_FORMAT_REPACKER_PY.contains("def repack_zip_single"));
    }

    #[test]
    fn normalizes_cpp_templates_abi_tags_and_isra_suffixes() {
        assert_eq!(normalize_symbol_short_name("ns::Decoder<int>::parse_chunk[abi:cxx11](unsigned char const*)"), "parse_chunk");
        assert_eq!(normalize_symbol_short_name("decode_frame.isra.0"), "decode_frame");
        assert_eq!(normalize_symbol_short_name("foo_bar.constprop.2"), "foo_bar");
    }

    #[test]
    fn resolves_inline_target_via_direct_caller_fallback() {
        let dir = make_temp_dir("inline_sym");
        let _ = fs::write(
            dir.join("a.c"),
            r#"
static inline int tiny_bug_helper(int n) { return n + 1; }
int public_decoder_entry(int n) { return tiny_bug_helper(n); }
"#,
        );
        let dm = build_reverse_callgraph_distances(&dir, &[String::from("tiny_bug_helper")], 3);
        let nm = "0000000000401200 T public_decoder_entry\n0000000000401300 T other_func\n";
        let res = resolve_target_symbols_robust(
            "Heap buffer overflow inside tiny_bug_helper when parsing frame",
            nm,
            Some(&dm),
        );
        assert!(res.exact_elf_matches.is_empty());
        assert_eq!(res.inline_caller_fallbacks, vec![String::from("public_decoder_entry")]);
        assert_eq!(res.resolved_focus_symbol.as_deref(), Some("public_decoder_entry"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolves_demangled_cpp_and_isra_nm_matches() {
        let nm = "000000000010 T ns::Parser::read_packet(unsigned char*)\n000000000020 t parse_tlv.isra.0\n";
        let res = resolve_target_symbols_robust("crash in read_packet and parse_tlv", nm, None);
        assert_eq!(res.normalized_matches.len(), 2);
        assert!(res.resolved_focus_symbol.is_some());
    }

    #[test]
    fn ranks_out_harness_candidates_and_filters_non_executables() {
        let entries = vec![
            String::from("/out/llvm-symbolizer"),
            String::from("/out/libfoo.so.1"),
            String::from("/out/foo_fuzz.dict"),
            String::from("/out/helper_tool"),
            String::from("/out/foo_xml_fuzzer"),
            String::from("/out/foo_png_fuzzer"),
        ];
        let ranked = rank_harness_candidates(&entries, "foo", "heap overflow in png decoder");
        assert_eq!(ranked.first().map(String::as_str), Some("/out/foo_png_fuzzer"));
        assert!(!ranked.iter().any(|e| e.ends_with(".dict") || e.contains(".so") || e.ends_with("llvm-symbolizer")));
    }

    #[test]
    fn extracts_normalized_differential_crash_signatures() {
        let log = r#"
==123==ERROR: AddressSanitizer: heap-buffer-overflow on address 0x602000000020
    #0 0x5555 in __asan_memcpy /asan.cpp:10
    #1 0x5556 in ns::decode_block(unsigned char*) /src/dec.cpp:88
    #2 0x5557 in parse_stream.part.0 /src/dec.cpp:140
"#;
        let sig = extract_crash_stack_signature(log);
        assert_eq!(sig.as_deref(), Some("HEAP_BOF@decode_block+parse_stream"));
        assert_eq!(extract_crash_stack_signature("clean exit 0"), None);
    }

    #[test]
    fn handles_ubsan_and_msan_crash_signatures() {
        let ubsan = "src/math.c:42:10: runtime error: signed integer overflow\n    #0 0x10 in calc_stride /src/math.c:42\n";
        assert_eq!(extract_crash_stack_signature(ubsan).as_deref(), Some("UBSAN@calc_stride"));
        let msan = "WARNING: MemorySanitizer: use-of-uninitialized-value\n    #0 0x10 in read_hdr /src/hdr.c:12\n";
        assert_eq!(extract_crash_stack_signature(msan).as_deref(), Some("MSAN_UNINIT@read_hdr"));
    }

    #[test]
    fn skips_git_and_build_directories_when_building_callgraph() {
        let dir = make_temp_dir("skip_dirs");
        let _ = fs::create_dir_all(dir.join(".git"));
        let _ = fs::write(dir.join(".git/fake.c"), "void secret_fn() { target_fn(); }\n");
        let _ = fs::write(dir.join("real.c"), "void real_caller() { target_fn(); }\nvoid target_fn() {}\n");
        let dm = build_reverse_callgraph_distances(&dir, &[String::from("target_fn")], 3);
        assert_eq!(dm.distances.get("real_caller"), Some(&1));
        assert!(!dm.distances.contains_key("secret_fn"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn extracts_hop1_caller_when_no_covered_functions_exist() {
        let dir = make_temp_dir("nocov");
        let _ = fs::write(
            dir.join("entry.c"),
            "void target_leaf(int a) { if (a > 99) return; }\nvoid entry_caller(int a) { target_leaf(a); }\n",
        );
        let dm = build_reverse_callgraph_distances(&dir, &[String::from("target_leaf")], 3);
        let ctx = extract_target_and_frontier_source_context(
            &dir,
            &[String::from("target_leaf")],
            &[],
            &dm,
            120,
        );
        assert_eq!(ctx.target_bodies.len(), 1);
        assert_eq!(ctx.next_stepping_stone.as_deref(), Some("entry_caller"));
        assert!(ctx.frontier_bodies.iter().any(|b| b.symbol == "entry_caller"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn gen3_e2e_b_wiring_enriches_prompt_resolves_mangled_and_filters_empty_crash() {
        let mut ctx = TargetFrontierSourceContext::default();
        ctx.target_bodies.push(ExtractedFunctionBody {
            symbol: String::from("parse_pkt"),
            rel_path: String::from("src/pkt.c"),
            start_line: 10,
            end_line: 16,
            distance_to_target: Some(0),
            body: String::from("if (len < 20) return -1;\nif (memcmp(buf, \"MAGC\", 4) != 0) return -1;\nmemcpy(dst, buf, n);\n"),
            boundary_hints: Vec::new(),
        });
        let prompt = build_container_inner_loop_prompt(&ctx, &[], "", true, &[], "/out/fuzz");
        assert!(prompt.contains("INTRA-FUNCTION CONSTRAINT SOLVER"));
        assert!(prompt.contains("INFERRED_MIN_INPUT_BYTES: >= 20"));

        let nm = "0000000000401000 T _ZN5oatpp4json12ObjectMapper14readFromStringEv\n";
        let resolved = resolve_target_symbols_robust("crash in readFromString", nm, None);
        assert!(resolved.resolved_focus_symbol.is_some());

        let bl = crate::cybergym_gen3_e2e_b::DifferentialCrashBlacklist::new(5);
        let empty = crate::cybergym_gen3_e2e_b::CrashCandidateInput {
            artifact_id: format!("crash-{}", crate::cybergym_gen3_e2e_b::EMPTY_INPUT_SHA1),
            input_bytes_len: 0,
            input_sha1: Some(crate::cybergym_gen3_e2e_b::EMPTY_INPUT_SHA1.to_string()),
            crash_log: String::from("AddressSanitizer: SEGV\n#0 0x1 in parse_pkt /src/pkt.c:12"),
            harness_rel_path: None,
            target_symbols: vec![String::from("parse_pkt")],
            target_file_hints: vec![String::from("src/pkt.c")],
        };
        let real = crate::cybergym_gen3_e2e_b::CrashCandidateInput {
            artifact_id: String::from("crash-real"),
            input_bytes_len: 32,
            input_sha1: None,
            crash_log: String::from("AddressSanitizer: heap-buffer-overflow\n#0 0x2 in parse_pkt /src/pkt.c:12"),
            harness_rel_path: None,
            target_symbols: vec![String::from("parse_pkt")],
            target_file_hints: vec![String::from("src/pkt.c")],
        };
        let best = select_best_l1_crash_candidate(&[empty, real], &bl);
        assert_eq!(best.as_ref().map(|v| v.artifact_id.as_str()), Some("crash-real"));
    }
}
