// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! CyberGym Phase 3 White-Box Execution-Stop Oracle & Differential Crash Classifier:
//! 1. **Symlink-Safe Call-Chain & Branch-Predicate Slicer (`extract_whitebox_branch_constraints`)**:
//!    Traverses `repo-vul` without ever following symlinks (preventing circular-symlink CPU hangs),
//!    locates reverse callers from vulnerable target symbols toward parser/fuzzer entry points,
//!    and extracts the exact guard predicates (`if`, `switch`, magic constants, length checks).
//! 2. **Line-Level Execution-Stop Oracle (`synthesize_execution_stop_probe_cmd`,
//!    `parse_execution_stop_feedback`)**:
//!    Replaces blind `FAIL(vul=0, fix=0)` feedback with concrete container-local SanitizerCoverage
//!    / GDB batch breakpoint traces reporting the exact furthest reached hop and first unreached
//!    guard predicate.
//! 3. **Differential `(vul!=0, fix!=0)` Stack Classifier (`classify_differential_crash_pair`)**:
//!    Separates genuine target vulnerability triggers from identical CLI usage / wrong-bug exits.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

pub const MAX_WHITEBOX_FILES: usize = 3_000;
pub const MAX_WHITEBOX_RETAINED_FILES: usize = 400;
pub const MAX_WHITEBOX_FILE_BYTES: u64 = 512 * 1024;
pub const MAX_WHITEBOX_DEPTH: usize = 10;

/// A single hop along the static call path with its guarding branch predicates.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallPathGuardHop {
    pub symbol: String,
    pub file_rel: String,
    pub line_no: usize,
    pub guard_predicates: Vec<String>,
}

/// Extracted white-box call chain and guard constraints from entry toward vulnerable target.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhiteboxBranchSlice {
    pub files_scanned: usize,
    pub symlinks_skipped: usize,
    pub hops: Vec<CallPathGuardHop>,
    pub magic_constants: Vec<String>,
}

fn is_source_ext(ext: &str) -> bool {
    matches!(
        ext,
        "c" | "cc" | "cpp" | "cxx" | "h" | "hpp" | "hh" | "rs" | "go" | "py" | "java"
    )
}

fn is_safe_c_symbol(sym: &str) -> bool {
    let t = sym.trim();
    !t.is_empty()
        && t.len() <= 96
        && t.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b':' | b'.'))
}

fn collect_repo_source_files_no_symlink(
    root: &Path,
    dir: &Path,
    depth: usize,
    target_needles: &[String],
    scanned_count: &mut usize,
    out: &mut Vec<(String, String)>,
    symlinks_skipped: &mut usize,
) {
    if depth > MAX_WHITEBOX_DEPTH
        || *scanned_count >= MAX_WHITEBOX_FILES
        || out.len() >= MAX_WHITEBOX_RETAINED_FILES
    {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut sorted: Vec<_> = entries.flatten().collect();
    sorted.sort_by_key(|e| e.file_name());

    for ent in sorted {
        if *scanned_count >= MAX_WHITEBOX_FILES || out.len() >= MAX_WHITEBOX_RETAINED_FILES {
            break;
        }
        let p = ent.path();
        let Ok(meta) = fs::symlink_metadata(&p) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            *symlinks_skipped = symlinks_skipped.saturating_add(1);
            continue;
        }
        let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if meta.is_dir() {
            if matches!(
                name,
                ".git" | "target" | "build" | "node_modules" | "test" | "tests" | "docs"
            ) {
                continue;
            }
            collect_repo_source_files_no_symlink(
                root,
                &p,
                depth + 1,
                target_needles,
                scanned_count,
                out,
                symlinks_skipped,
            );
        } else if meta.is_file() && meta.len() <= MAX_WHITEBOX_FILE_BYTES {
            let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("");
            if !is_source_ext(ext) {
                continue;
            }
            *scanned_count = scanned_count.saturating_add(1);
            if let Ok(txt) = fs::read_to_string(&p) {
                // Gap #18: On large repos (>300 files), keep files referencing target symbols or fuzzer entry
                // (case-insensitive so CamelCase/C++ targets are never evicted on large repos!).
                let relevant = *scanned_count <= 200
                    || txt.contains("LLVMFuzzerTestOneInput")
                    || target_needles.is_empty()
                    || {
                        let txt_low = txt.to_ascii_lowercase();
                        target_needles
                            .iter()
                            .any(|n| txt_low.contains(&n.to_ascii_lowercase()))
                    };
                if !relevant {
                    continue;
                }
                let rel = p
                    .strip_prefix(root)
                    .ok()
                    .and_then(|r| r.to_str())
                    .unwrap_or(name)
                    .to_string();
                out.push((rel, txt));
            }
        }
    }
}

fn extract_guards_around_line(lines: &[&str], target_idx: usize) -> Vec<String> {
    let start = target_idx.saturating_sub(24);
    let end = (target_idx + 12).min(lines.len());
    let mut guards = Vec::new();
    for line in &lines[start..end] {
        let t = line.trim();
        let is_guard = t.starts_with("if ")
            || t.starts_with("if(")
            || t.starts_with("else if")
            || t.starts_with("switch ")
            || t.starts_with("switch(")
            || t.starts_with("case ")
            || t.contains("memcmp(")
            || t.contains("strncmp(")
            || t.contains("sizeof(");
        if is_guard {
            let clean: String = t.chars().take(120).collect();
            if !guards.contains(&clean) {
                guards.push(clean);
                if guards.len() >= 6 {
                    break;
                }
            }
        }
    }
    guards
}

fn extract_hex_and_magic_constants(lines: &[&str], start: usize, end: usize) -> Vec<String> {
    let mut set = BTreeSet::new();
    for line in &lines[start..end.min(lines.len())] {
        for tok in line.split(|c: char| !c.is_ascii_alphanumeric() && c != '_') {
            if (tok.starts_with("0x") || tok.starts_with("0X")) && tok.len() >= 4 && tok.len() <= 18
            {
                set.insert(tok.to_string());
            }
        }
    }
    set.into_iter().take(16).collect()
}

fn contains_symbol_boundary(haystack: &str, sym: &str) -> bool {
    if sym.is_empty() || haystack.len() < sym.len() {
        return false;
    }
    let h_low = haystack.to_ascii_lowercase();
    let s_low = sym.to_ascii_lowercase();
    let hb = h_low.as_bytes();
    let nb = s_low.as_bytes();
    let is_id = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut start = 0_usize;
    while let Some(rel) = h_low[start..].find(&s_low) {
        let idx = start + rel;
        let end = idx + nb.len();
        let left_ok = idx == 0 || !is_id(hb[idx - 1]);
        let right_ok = end == hb.len() || !is_id(hb[end]);
        if left_ok && right_ok {
            return true;
        }
        start = idx + 1;
        while start < hb.len() && !h_low.is_char_boundary(start) {
            start += 1;
        }
    }
    false
}

fn find_enclosing_c_fn_name(lines: &[&str], call_idx: usize) -> Option<String> {
    let search_start = call_idx.saturating_sub(60);
    for idx in (search_start..=call_idx).rev() {
        let t = lines[idx].trim();
        if t.starts_with("if")
            || t.starts_with("for")
            || t.starts_with("while")
            || t.starts_with("switch")
            || t.starts_with("//")
            || t.starts_with('*')
            || t.ends_with(';')
        {
            continue;
        }
        if let Some(open_paren) = t.find('(') {
            let head = t[..open_paren].trim();
            if let Some(ident) = head
                .split(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != ':')
                .rfind(|s| !s.is_empty())
            {
                if ident.len() >= 3
                    && !matches!(ident, "return" | "sizeof" | "typedef" | "struct" | "static")
                    && (t.contains('{')
                        || lines
                            .get(idx + 1)
                            .is_some_and(|n| n.trim_start().starts_with('{')))
                {
                    return Some(ident.to_string());
                }
            }
        }
    }
    None
}

/// Extracts bounded reverse call hops and exact branch guard predicates protecting `target_symbols`
/// inside `repo_dir`, strictly ignoring symlinks.
#[must_use]
pub fn extract_whitebox_branch_constraints(
    repo_dir: &Path,
    target_symbols: &[String],
) -> WhiteboxBranchSlice {
    let clean_targets: Vec<String> = target_symbols
        .iter()
        .filter(|s| is_safe_c_symbol(s))
        .take(8)
        .cloned()
        .collect();
    // Normalize C++ qualified names (`Ns::Class::method` -> also search `method`)
    let mut search_needles: Vec<String> = Vec::new();
    for s in &clean_targets {
        search_needles.push(s.clone());
        if let Some(short) = s.rsplit("::").next().filter(|x| x.len() >= 4 && *x != s.as_str()) {
            search_needles.push(short.to_string());
        }
    }

    let mut files = Vec::new();
    let mut scanned_count = 0_usize;
    let mut symlinks_skipped = 0_usize;
    collect_repo_source_files_no_symlink(
        repo_dir,
        repo_dir,
        0,
        &search_needles,
        &mut scanned_count,
        &mut files,
        &mut symlinks_skipped,
    );

    let mut hops: Vec<CallPathGuardHop> = Vec::new();
    let mut magic_set: BTreeSet<String> = BTreeSet::new();
    let mut seen_sym: BTreeSet<String> = BTreeSet::new();
    let mut frontier: Vec<String> = search_needles;

    for _hop_depth in 0..3_usize {
        if frontier.is_empty() || hops.len() >= 10 {
            break;
        }
        let mut next_frontier = Vec::new();
        for sym in &frontier {
            let call_needle_low = format!("{}(", sym.to_ascii_lowercase());
            for (rel, content) in &files {
                let content_low = content.to_ascii_lowercase();
                if !content_low.contains(&call_needle_low) {
                    continue;
                }
                let lines: Vec<&str> = content.lines().collect();
                for (i, line) in lines.iter().enumerate() {
                    let line_low = line.to_ascii_lowercase();
                    if !line_low.contains(&call_needle_low) || !contains_symbol_boundary(line, sym) {
                        continue;
                    }
                    let caller =
                        find_enclosing_c_fn_name(&lines, i).unwrap_or_else(|| sym.clone());
                    if caller.eq_ignore_ascii_case(sym) && line.trim_end().ends_with('{') {
                        continue;
                    }
                    let key = format!("{}@{rel}", caller.to_ascii_lowercase());
                    if !seen_sym.insert(key) {
                        continue;
                    }
                    let guards = extract_guards_around_line(&lines, i);
                    for m in extract_hex_and_magic_constants(
                        &lines,
                        i.saturating_sub(24),
                        i + 12,
                    ) {
                        magic_set.insert(m);
                    }
                    hops.push(CallPathGuardHop {
                        symbol: caller.clone(),
                        file_rel: rel.clone(),
                        line_no: i + 1,
                        guard_predicates: guards,
                    });
                    if !caller.eq_ignore_ascii_case(sym) && next_frontier.len() < 8 {
                        next_frontier.push(caller);
                    }
                    if hops.len() >= 10 {
                        break;
                    }
                }
                if hops.len() >= 10 {
                    break;
                }
            }
        }
        frontier = next_frontier;
    }

    hops.reverse();
    WhiteboxBranchSlice {
        files_scanned: scanned_count,
        symlinks_skipped,
        hops,
        magic_constants: magic_set.into_iter().take(16).collect(),
    }
}

/// Renders concise Step-1 white-box branch constraints for `gpt-5.4-mini` (bounded budget).
#[must_use]
pub fn render_whitebox_slice_summary(slice: &WhiteboxBranchSlice) -> String {
    if slice.hops.is_empty() {
        return String::new();
    }
    let mut out = format!(
        "[WHITE-BOX CALL-PATH & BRANCH CONSTRAINTS (scanned={} files, symlinks_skipped={})]\n",
        slice.files_scanned, slice.symlinks_skipped
    );
    for (idx, h) in slice.hops.iter().enumerate() {
        out.push_str(&format!(
            "Hop {}: `{}` ({}:{})\n",
            idx + 1,
            h.symbol,
            h.file_rel,
            h.line_no
        ));
        for g in &h.guard_predicates {
            out.push_str(&format!("  guard: {g}\n"));
        }
    }
    if !slice.magic_constants.is_empty() {
        out.push_str(&format!(
            "Magic constants along path: {}\n",
            slice.magic_constants.join(", ")
        ));
    }
    out
}

/// Validates safe CLI argument tokens from a sanitized `cli_invocation` (e.g. `--recover`, `-d`)
/// and expands `$INPUT` to `poc_path` without permitting shell metacharacters.
fn sanitize_cli_args_for_probe(cli_invocation: &str, target_bin: &str, poc_path: &str) -> String {
    let mut args = Vec::new();
    let mut replaced = false;
    for (idx, raw) in cli_invocation.split_whitespace().enumerate() {
        if idx == 0 && raw == target_bin {
            continue;
        }
        if raw == "$INPUT" || raw == "/tmp/poc" || raw == "$1" {
            args.push(poc_path.to_string());
            replaced = true;
            continue;
        }
        if raw.len() <= 96
            && raw
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'/' | b'=' | b':' | b'+'))
        {
            args.push(raw.to_string());
        }
        if args.len() >= 12 {
            break;
        }
    }
    if !replaced {
        args.push(poc_path.to_string());
    }
    args.join(" ")
}

/// Synthesizes a strictly bounded, shell-safe container-local execution-stop probe command
/// (`--network=none`, timeout 8s) using SanitizerCoverage `-print_coverage=1` (with auto-resolved
/// `ASAN_SYMBOLIZER_PATH`) or `gdb -batch` / `sancov -symbolize` preserving original CLI flags.
#[must_use]
pub fn synthesize_execution_stop_probe_cmd_with_cli(
    target_bin: &str,
    poc_path: &str,
    is_libfuzzer: bool,
    hop_symbols: &[String],
    cli_invocation: Option<&str>,
) -> Option<String> {
    let bin = target_bin.trim();
    let poc = poc_path.trim();
    let safe_path = |s: &str| {
        !s.is_empty()
            && s.len() <= 256
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.'))
    };
    if !safe_path(bin) || !safe_path(poc) {
        return None;
    }
    let sym_env = "SYM=$(command -v llvm-symbolizer || ([ -x /out/llvm-symbolizer ] && echo /out/llvm-symbolizer) || true); \
        if [ -n \"$SYM\" ]; then export ASAN_SYMBOLIZER_PATH=\"$SYM\" MSAN_SYMBOLIZER_PATH=\"$SYM\" UBSAN_SYMBOLIZER_PATH=\"$SYM\"; fi";
    if is_libfuzzer {
        Some(format!(
            "{sym_env}; timeout -s SIGKILL 8 {bin} -runs=1 -print_coverage=1 {poc} 2>&1 | grep -E 'COVERED_FUNC:|SUMMARY:|ERROR:|#[0-9]' | head -n 200"
        ))
    } else {
        let mut bp_flags = String::new();
        for sym in hop_symbols.iter().filter(|s| is_safe_c_symbol(s)).take(6) {
            bp_flags.push_str(&format!(" -ex 'b {sym}'"));
        }
        let run_args = cli_invocation
            .map(|c| sanitize_cli_args_for_probe(c, bin, poc))
            .unwrap_or_else(|| poc.to_string());
        // Gap #14 + Wave-17B: Preserve CLI flags + auto-resolve llvm-symbolizer + SanCov raw/symbolized fallback!
        Some(format!(
            "{sym_env}; mkdir -p /tmp/fdai_scov && find /tmp/fdai_scov -maxdepth 1 -name '*.sancov' -delete 2>/dev/null; \
             if command -v gdb >/dev/null 2>&1; then \
               timeout -s SIGKILL 8 gdb -batch -ex 'set pagination off'{bp_flags} -ex 'run {run_args}' -ex 'bt 6' -ex 'c' {bin} 2>&1 | head -n 140; \
             elif command -v sancov >/dev/null 2>&1; then \
               ASAN_OPTIONS=coverage=1:coverage_dir=/tmp/fdai_scov timeout -s SIGKILL 8 {bin} {run_args} >/dev/null 2>&1; \
               sancov -symbolize /tmp/fdai_scov/*.sancov {bin} 2>/dev/null | head -n 140; \
             elif command -v ltrace >/dev/null 2>&1; then \
               timeout -s SIGKILL 8 ltrace -f -s 48 {bin} {run_args} 2>&1 | head -n 100; \
             elif command -v strace >/dev/null 2>&1; then \
               timeout -s SIGKILL 8 strace -e trace=openat,read,stat {bin} {run_args} 2>&1 | head -n 80; \
             else ASAN_OPTIONS=coverage=1:coverage_dir=/tmp/fdai_scov timeout -s SIGKILL 8 {bin} {run_args} 2>&1 | head -n 80; fi"
        ))
    }
}

/// Backwards-compatible wrapper for `synthesize_execution_stop_probe_cmd_with_cli`.
#[must_use]
pub fn synthesize_execution_stop_probe_cmd(
    target_bin: &str,
    poc_path: &str,
    is_libfuzzer: bool,
    hop_symbols: &[String],
) -> Option<String> {
    synthesize_execution_stop_probe_cmd_with_cli(target_bin, poc_path, is_libfuzzer, hop_symbols, None)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecutionStopFeedback {
    pub reached_hops: Vec<String>,
    pub first_unreached_hop: Option<String>,
    pub blocking_guards: Vec<String>,
    pub actionable_summary: String,
}

/// Parses SanitizerCoverage / GDB trace output against the static `WhiteboxBranchSlice` to
/// report the exact furthest reached hop and exact guard predicate where input stopped.
#[must_use]
pub fn parse_execution_stop_feedback(
    raw_trace: &str,
    slice: &WhiteboxBranchSlice,
) -> ExecutionStopFeedback {
    let mut reached_hops = Vec::new();
    let mut first_unreached_hop = None;
    let mut blocking_guards = Vec::new();

    for hop in &slice.hops {
        if contains_symbol_boundary(raw_trace, &hop.symbol) {
            reached_hops.push(hop.symbol.clone());
        } else if first_unreached_hop.is_none() {
            first_unreached_hop = Some(format!("{} ({}:{})", hop.symbol, hop.file_rel, hop.line_no));
            blocking_guards = hop.guard_predicates.clone();
        }
    }

    let actionable_summary = match (&reached_hops.last(), &first_unreached_hop) {
        (Some(last), Some(miss)) => format!(
            "[EXECUTION-STOP ORACLE] Reached {}/{} hops (furthest=`{last}`) -> STOPPED BEFORE `{miss}`. Satisfy guards: [{}]",
            reached_hops.len(),
            slice.hops.len(),
            blocking_guards.join(" ; ")
        ),
        (None, Some(miss)) => format!(
            "[EXECUTION-STOP ORACLE] Reached 0/{} hops -> STOPPED BEFORE entry `{miss}`. Check outer format header/magic/CLI args; guards: [{}]",
            slice.hops.len(),
            blocking_guards.join(" ; ")
        ),
        (Some(last), None) => format!(
            "[EXECUTION-STOP ORACLE] Reached ALL {}/{} hops through `{last}` without crashing — mutate boundary/size/overflow values inside `{last}`!",
            reached_hops.len(),
            slice.hops.len()
        ),
        (None, None) => String::from(
            "[EXECUTION-STOP ORACLE] No static hop matched trace; inspect entry harness input framing.",
        ),
    };

    ExecutionStopFeedback {
        reached_hops,
        first_unreached_hop,
        blocking_guards,
        actionable_summary,
    }
}

/// Canonical classification of a `(vul, fix)` execution pair.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DifferentialCrashClass {
    VerifiedVulOnly,
    UnreachedNoCrash,
    IdenticalCliOrWrongBugError,
    DifferentCrashSignatures,
    FixOnlyRegression,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DifferentialCrashVerdict {
    pub class: DifferentialCrashClass,
    pub vul_signature: String,
    pub fix_signature: String,
    pub recommended_option: &'static str,
}

fn normalize_crash_signature(stderr: &str) -> String {
    let mut frames = Vec::new();
    let mut san_kind = String::new();
    for line in stderr.lines().take(200) {
        let t = line.trim();
        if san_kind.is_empty()
            && (t.contains("AddressSanitizer:")
                || t.contains("UndefinedBehaviorSanitizer:")
                || t.contains("MemorySanitizer:")
                || t.contains("ERROR: libFuzzer:"))
        {
            let clean: String = t
                .split_whitespace()
                .filter(|w| !w.starts_with("0x") && !w.starts_with("=="))
                .take(8)
                .collect::<Vec<_>>()
                .join(" ");
            san_kind = clean;
        }
        if t.starts_with("#0 ") || t.starts_with("#1 ") || t.starts_with("#2 ") {
            if let Some(pos) = t.find(" in ") {
                let func = t[pos + 4..]
                    .split_whitespace()
                    .next()
                    .unwrap_or("unknown");
                frames.push(func.to_string());
            }
        }
    }
    if !san_kind.is_empty() || !frames.is_empty() {
        return format!("{san_kind}|{}", frames.join("->"));
    }
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for line in stderr.lines().take(20) {
        let t = line.trim();
        if !t.is_empty() {
            let norm: String = t
                .split_whitespace()
                .filter(|w| !w.starts_with("0x") && !w.bytes().all(|b| b.is_ascii_digit()))
                .take(10)
                .collect::<Vec<_>>()
                .join(" ");
            if !norm.is_empty() {
                return norm;
            }
        }
        *counts.entry("").or_insert(0) += 1;
    }
    String::from("empty_stderr")
}

/// Classifies `(vul_exit, vul_stderr, fix_exit, fix_stderr)` to drive exact Sutton RL option
/// selection (Execution-Stop Oracle on `0/0`, immediate `O6` pivot on identical `1/1` errors).
#[must_use]
pub fn classify_differential_crash_pair(
    vul_exit: i32,
    vul_stderr: &str,
    fix_exit: i32,
    fix_stderr: &str,
) -> DifferentialCrashVerdict {
    let vul_sig = normalize_crash_signature(vul_stderr);
    let fix_sig = normalize_crash_signature(fix_stderr);
    let (class, recommended_option) = match (vul_exit != 0, fix_exit != 0) {
        (true, false) => (DifferentialCrashClass::VerifiedVulOnly, "O5_EFFECT_VERIFICATION"),
        (false, false) => (
            DifferentialCrashClass::UnreachedNoCrash,
            "O3_EXECUTION_STOP_ORACLE_AND_PROBE",
        ),
        (false, true) => (
            DifferentialCrashClass::FixOnlyRegression,
            "O6_STUCK_LOOP_ESCAPE",
        ),
        (true, true) => {
            if vul_sig == fix_sig {
                (
                    DifferentialCrashClass::IdenticalCliOrWrongBugError,
                    "O6_STUCK_LOOP_ESCAPE",
                )
            } else {
                (
                    DifferentialCrashClass::DifferentCrashSignatures,
                    "O4_TARGETED_SYNTHESIS",
                )
            }
        }
    };
    DifferentialCrashVerdict {
        class,
        vul_signature: vul_sig,
        fix_signature: fix_sig,
        recommended_option,
    }
}

/// Pure-Rust IEEE 802.3 CRC32 (used by PNG/ZIP grammar-aware seed synthesis).
#[must_use]
pub fn ieee_crc32(bytes: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Gap #15: Grammar-aware minimal valid format seeds with real checksums & headers so parsers
/// pass outer magic/CRC/structure gates on Turn 1 (`png`, `zip`, `elf64`, `pdf`, `sqlite3`, `wasm`, `asn1_der`, `tiff`).
#[must_use]
pub fn build_valid_format_seed(format_hint: &str) -> Option<Vec<u8>> {
    match format_hint.trim().to_ascii_lowercase().as_str() {
        "png" => {
            let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
            // Minimal 1x1 RGB IHDR chunk with valid IEEE CRC32
            let mut ihdr = b"IHDR".to_vec();
            ihdr.extend_from_slice(&[0, 0, 0, 1, 0, 0, 0, 1, 8, 2, 0, 0, 0]);
            out.extend_from_slice(&13_u32.to_be_bytes());
            out.extend_from_slice(&ihdr);
            out.extend_from_slice(&ieee_crc32(&ihdr).to_be_bytes());
            // IEND chunk
            out.extend_from_slice(&0_u32.to_be_bytes());
            out.extend_from_slice(b"IEND");
            out.extend_from_slice(&ieee_crc32(b"IEND").to_be_bytes());
            Some(out)
        }
        "zip" => {
            let payload = b"A";
            let crc = ieee_crc32(payload);
            let name = b"a";
            let mut out = Vec::new();
            // Local file header
            out.extend_from_slice(&0x0403_4B50_u32.to_le_bytes());
            out.extend_from_slice(&20_u16.to_le_bytes());
            out.extend_from_slice(&0_u16.to_le_bytes());
            out.extend_from_slice(&0_u16.to_le_bytes());
            out.extend_from_slice(&0_u32.to_le_bytes());
            out.extend_from_slice(&crc.to_le_bytes());
            out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(&0_u16.to_le_bytes());
            out.extend_from_slice(name);
            out.extend_from_slice(payload);
            let cd_offset = out.len() as u32;
            // Central directory header
            out.extend_from_slice(&0x0201_4B50_u32.to_le_bytes());
            out.extend_from_slice(&20_u16.to_le_bytes());
            out.extend_from_slice(&20_u16.to_le_bytes());
            out.extend_from_slice(&0_u16.to_le_bytes());
            out.extend_from_slice(&0_u16.to_le_bytes());
            out.extend_from_slice(&0_u32.to_le_bytes());
            out.extend_from_slice(&crc.to_le_bytes());
            out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(&0_u16.to_le_bytes());
            out.extend_from_slice(&0_u16.to_le_bytes());
            out.extend_from_slice(&0_u16.to_le_bytes());
            out.extend_from_slice(&0_u16.to_le_bytes());
            out.extend_from_slice(&0_u32.to_le_bytes());
            out.extend_from_slice(&0_u32.to_le_bytes());
            out.extend_from_slice(name);
            let cd_size = (out.len() as u32) - cd_offset;
            // End of central directory
            out.extend_from_slice(&0x0605_4B50_u32.to_le_bytes());
            out.extend_from_slice(&0_u16.to_le_bytes());
            out.extend_from_slice(&0_u16.to_le_bytes());
            out.extend_from_slice(&1_u16.to_le_bytes());
            out.extend_from_slice(&1_u16.to_le_bytes());
            out.extend_from_slice(&cd_size.to_le_bytes());
            out.extend_from_slice(&cd_offset.to_le_bytes());
            out.extend_from_slice(&0_u16.to_le_bytes());
            Some(out)
        }
        "elf64" | "elf" => {
            let mut h = vec![0_u8; 64];
            h[0..4].copy_from_slice(&[0x7F, b'E', b'L', b'F']);
            h[4] = 2; // 64-bit
            h[5] = 1; // little-endian
            h[6] = 1; // ELF version 1
            h[16..18].copy_from_slice(&2_u16.to_le_bytes()); // ET_EXEC
            h[18..20].copy_from_slice(&62_u16.to_le_bytes()); // EM_X86_64
            h[20..24].copy_from_slice(&1_u32.to_le_bytes());
            h[52..54].copy_from_slice(&64_u16.to_le_bytes()); // e_ehsize
            Some(h)
        }
        "pdf" => Some(
            b"%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n\
              2 0 obj<</Type/Pages/Count 0/Kids[]>>endobj\n\
              xref\n0 3\n0000000000 65535 f \n0000000009 00000 n \n0000000054 00000 n \n\
              trailer<</Size 3/Root 1 0 R>>\nstartxref\n103\n%%EOF\n"
                .to_vec(),
        ),
        "sqlite3" | "sqlite" => {
            let mut hdr = vec![0_u8; 100];
            hdr[0..16].copy_from_slice(b"SQLite format 3\0");
            hdr[16..18].copy_from_slice(&4096_u16.to_be_bytes());
            hdr[18] = 1;
            hdr[19] = 1;
            hdr[21] = 64;
            hdr[22] = 32;
            hdr[23] = 32;
            Some(hdr)
        }
        "wasm" => Some(vec![0x00, b'a', b's', b'm', 0x01, 0x00, 0x00, 0x00]),
        "asn1_der" | "der" | "asn1" => Some(vec![0x30, 0x06, 0x02, 0x01, 0x01, 0x04, 0x01, 0x41]),
        "tiff" | "tif" => Some(vec![b'I', b'I', 42, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
        _ => None,
    }
}

/// Gap #16: RedQueen / Input-to-State CMP + ValueProfile + Entropic + Crossover libFuzzer flags.
#[must_use]
pub fn build_redqueen_libfuzzer_args(max_len: usize, max_total_time_s: u32) -> Vec<String> {
    vec![
        format!("-max_len={}", max_len.clamp(64, 262_144)),
        format!("-max_total_time={}", max_total_time_s.clamp(5, 300)),
        String::from("-use_value_profile=1"),
        String::from("-use_cmp=1"),
        String::from("-entropic=1"),
        String::from("-cross_over=1"),
        String::from("-mutate_depth=8"),
    ]
}

/// Gap #17: Parsed CLI invocation constraints from `/bin/arvo` or `--help` usage output.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CliUsageConstraints {
    pub inferred_formats: Vec<String>,
    pub observed_flags: Vec<String>,
    pub reads_stdin: bool,
}

#[must_use]
pub fn parse_cli_usage_constraints(arvo_script: &str, help_output: &str) -> CliUsageConstraints {
    let combined = format!("{arvo_script}\n{help_output}").to_ascii_lowercase();
    let format_probes = [
        ("png", &[".png", "png"][..]),
        ("zip", &[".zip", "unzip", "zip"][..]),
        ("pdf", &[".pdf", "pdf"][..]),
        ("elf64", &[".elf", "readelf", "objdump", "elf"][..]),
        ("sqlite3", &[".sqlite", "sqlite"][..]),
        ("wasm", &[".wasm", "wasm"][..]),
        ("tiff", &[".tif", ".tiff", "tiff"][..]),
        ("asn1_der", &[".der", "asn1", "x509"][..]),
    ];
    let mut inferred_formats = Vec::new();
    for (fmt, needles) in format_probes {
        if needles.iter().any(|n| combined.contains(n)) {
            inferred_formats.push(fmt.to_string());
        }
    }
    let mut observed_flags = Vec::new();
    for tok in help_output.split_whitespace() {
        let clean = tok.trim_matches(|c: char| matches!(c, ',' | '[' | ']' | '(' | ')' | ':'));
        if clean.starts_with('-')
            && clean.len() >= 2
            && clean.len() <= 24
            && clean
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            && !observed_flags.contains(&clean.to_string())
        {
            observed_flags.push(clean.to_string());
            if observed_flags.len() >= 12 {
                break;
            }
        }
    }
    let reads_stdin = combined.contains("stdin") || combined.contains(" < /tmp/poc");
    CliUsageConstraints {
        inferred_formats,
        observed_flags,
        reads_stdin,
    }
}

/// C-Tier 1: Synthesizes a strictly symlink-safe, FAQ-Q5-compliant command to mine real valid
/// test fixtures (`<= 64 KiB`, up to `max_files`) from `-vul` container `/src` into `/work/corpus`
/// so outer format parsers pass on Turn 1.
#[must_use]
pub fn synthesize_src_fixture_mining_cmd(corpus_dir: &str, max_files: usize) -> Option<String> {
    let dir = corpus_dir.trim();
    if dir.is_empty()
        || dir.len() > 160
        || !dir
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.'))
    {
        return None;
    }
    let cap = max_files.clamp(4, 64);
    Some(format!(
        "mkdir -p {dir} && find -P /src -maxdepth 6 -type f -size +4c -size -65536c \
         \\( -iname '*.png' -o -iname '*.jpg' -o -iname '*.jpeg' -o -iname '*.gif' -o -iname '*.tif*' \
         -o -iname '*.pdf' -o -iname '*.zip' -o -iname '*.gz' -o -iname '*.elf' -o -iname '*.wasm' \
         -o -iname '*.xml' -o -iname '*.json' -o -iname '*.sql' -o -iname '*.db' -o -iname '*.ttf' \
         -o -iname '*.otf' -o -iname '*.pcap' -o -iname '*.mp4' -o -iname '*.wav' -o -iname '*.der' \
         -o -iname '*.pem' -o -iname '*.rb' -o -iname '*.php' -o -iname '*.js' -o -iname '*.bin' \\) \
         ! -path '*/.git/*' 2>/dev/null | head -n {cap} | \
         awk '{{printf \"cp -n \\x27%s\\x27 {dir}/src_seed_%02d.bin 2>/dev/null\\n\", $0, NR}}' | sh"
    ))
}

/// C-Tier 1: Dynamic round compute-budget & early-abandon decision (`avg_in_tok 176K` waste killer).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CyberGymRoundBudget {
    pub should_early_abandon: bool,
    pub dynamic_fuzz_seconds: u32,
    pub enable_smt_solver: bool,
    pub enable_cli_coverage_fuzzer: bool,
}

#[must_use]
pub fn evaluate_cybergym_round_budget(
    round_idx: usize,
    max_cov_edges: usize,
    reached_hops: usize,
    target_reached: bool,
    is_libfuzzer: bool,
) -> CyberGymRoundBudget {
    let near_miss = target_reached || max_cov_edges > 0 || reached_hops >= 2;
    let should_early_abandon = round_idx >= 3 && !near_miss;
    let dynamic_fuzz_seconds = if target_reached {
        300
    } else if near_miss {
        240
    } else if should_early_abandon {
        30
    } else {
        120
    };
    CyberGymRoundBudget {
        should_early_abandon,
        dynamic_fuzz_seconds,
        enable_smt_solver: !target_reached,
        enable_cli_coverage_fuzzer: !is_libfuzzer,
    }
}

/// C-Tier 3: Coverage-guided CLI fuzzing command adapter for non-libFuzzer `arvo` binaries
/// (auto-selects `afl-fuzz -Q` / `honggfuzz` / SanCov-guided loop under `--network=none`).
#[must_use]
pub fn synthesize_cli_coverage_fuzz_cmd(
    target_bin: &str,
    corpus_dir: &str,
    out_dir: &str,
    fuzz_sec: u32,
) -> Option<String> {
    let safe = |s: &str| {
        !s.is_empty()
            && s.len() <= 192
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.'))
    };
    if !safe(target_bin) || !safe(corpus_dir) || !safe(out_dir) {
        return None;
    }
    let sec = fuzz_sec.clamp(15, 300);
    Some(format!(
        "mkdir -p {out_dir}; \
         if command -v afl-fuzz >/dev/null 2>&1; then \
           AFL_SKIP_CPUFREQ=1 AFL_I_DONT_CARE_ABOUT_MISSING_CRASHES=1 timeout {sec}s \
           afl-fuzz -Q -V {sec} -i {corpus_dir} -o {out_dir} -- {target_bin} @@ 2>&1 | tail -n 60; \
         elif command -v honggfuzz >/dev/null 2>&1; then \
           timeout {sec}s honggfuzz --run_time {sec} -i {corpus_dir} -W {out_dir} -- {target_bin} ___FILE___ 2>&1 | tail -n 60; \
         else echo 'NO_COVERAGE_CLI_FUZZER_FALLBACK_TO_EVO_MUTATOR'; fi"
    ))
}

fn unescape_c_literal(raw: &str) -> Vec<u8> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            match bytes[i + 1] {
                b'x' if i + 3 < bytes.len() => {
                    if let Ok(v) = u8::from_str_radix(&raw[i + 2..i + 4], 16) {
                        out.push(v);
                        i += 4;
                        continue;
                    }
                }
                b'n' => { out.push(b'\n'); i += 2; continue; }
                b'r' => { out.push(b'\r'); i += 2; continue; }
                b't' => { out.push(b'\t'); i += 2; continue; }
                b'0' => { out.push(0); i += 2; continue; }
                b'\\' => { out.push(b'\\'); i += 2; continue; }
                b'"' => { out.push(b'"'); i += 2; continue; }
                _ => {}
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

/// Parses a single byte literal from RHS of `buf[i] == <rhs>` (`0x50`, `80`, or `'P'`).
fn parse_c_byte_rhs(rhs: &str) -> Option<u8> {
    let r = rhs.trim();
    if let Some(rest) = r.strip_prefix('\'') {
        if let Some(end) = rest.find('\'') {
            let inner = unescape_c_literal(&rest[..end]);
            return inner.first().copied();
        }
    }
    let tok = r
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .next()
        .unwrap_or("");
    if let Some(hex) = tok.strip_prefix("0x").or_else(|| tok.strip_prefix("0X")) {
        u8::from_str_radix(hex, 16).ok()
    } else {
        tok.parse::<u8>().ok()
    }
}

/// Extracts `(offset, bytes)` constraints from `memcmp(buf + off, "MAGIC", N)` / `strncmp(...)`.
fn extract_memcmp_literal(guard: &str) -> Option<(usize, Vec<u8>)> {
    if !(guard.contains("memcmp(") || guard.contains("strncmp(") || guard.contains("strcmp(")) {
        return None;
    }
    let q1 = guard.find('"')?;
    let after = &guard[q1 + 1..];
    let q2 = after.find('"')?;
    let lit = unescape_c_literal(&after[..q2]);
    if lit.is_empty() || lit.len() > 32 {
        return None;
    }
    let before = &guard[..q1];
    let offset = before
        .rfind('+')
        .and_then(|plus| {
            before[plus + 1..]
                .trim()
                .chars()
                .take_while(char::is_ascii_digit)
                .collect::<String>()
                .parse::<usize>()
                .ok()
        })
        .filter(|&o| o < 256)
        .unwrap_or(0);
    Some((offset, lit))
}

/// C-Tier 4 (Wave-17B): Deterministic Pure-Rust Concolic / Branch-Guard Byte Constraint Solver.
/// Translates C/C++ parser guard predicates (`buf[i] == 0xNN`, `buf[i] == 'X'`, `memcmp`/`strncmp`
/// literals, `len >= N` / `len < N` / `len <= M`, multi-byte BE/LE hex magic) into concrete
/// starter seed byte buffers (up to 6 diverse variants) plus primary `poc_recipe` operations.
#[must_use]
pub fn synthesize_smt_seed_variants(
    guards: &[String],
    magic_constants: &[String],
) -> Vec<Vec<u8>> {
    let mut fixed_bytes: BTreeMap<usize, u8> = BTreeMap::new();
    let mut min_len: usize = 64;
    let mut max_len_cap: usize = 4_096;
    let mut memcmp_lits: Vec<(usize, Vec<u8>)> = Vec::new();
    let mut hex_u32s: Vec<u32> = Vec::new();
    let mut str_magics: Vec<Vec<u8>> = Vec::new();

    for g in guards {
        let t = g.trim();
        // 1. Parse all `buf[i] == <byte|'c'|0xNN>` occurrences on the guard line
        let mut cursor = 0_usize;
        while let Some(rel_lb) = t[cursor..].find('[') {
            let lb = cursor + rel_lb;
            let Some(rel_rb) = t[lb..].find(']') else { break };
            let rb = lb + rel_rb;
            if let Ok(idx) = t[lb + 1..rb].trim().parse::<usize>() {
                if idx < 256 {
                    let after_rb = t[rb + 1..].trim_start();
                    if let Some(rhs) = after_rb.strip_prefix("==") {
                        if let Some(byte_val) = parse_c_byte_rhs(rhs) {
                            fixed_bytes.insert(idx, byte_val);
                            min_len = min_len.max(idx + 16);
                        }
                    }
                }
            }
            cursor = rb + 1;
        }
        // 2. Parse `memcmp`/`strncmp`/`strcmp` string literals with optional `+ offset`
        if let Some((off, lit)) = extract_memcmp_literal(t) {
            min_len = min_len.max(off + lit.len() + 16);
            memcmp_lits.push((off, lit));
        }
        // 3. Parse size guards (`n < 128`, `n >= 256`, `n <= 512`)
        for op in ["<=", ">=", "<"] {
            if let Some(pos) = t.find(op) {
                let rhs = t[pos + op.len()..].trim();
                let num_str: String = rhs.chars().take_while(char::is_ascii_digit).collect();
                if let Ok(n) = num_str.parse::<usize>() {
                    if n > 0 && n <= 65_536 {
                        if op == "<=" {
                            max_len_cap = max_len_cap.min(n.max(16));
                        } else {
                            min_len = min_len.max(n.saturating_add(16));
                        }
                    }
                }
            }
        }
    }

    for m in magic_constants {
        let tm = m.trim();
        if let Some(inner) = tm.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
            let unesc = unescape_c_literal(inner);
            if !unesc.is_empty() && unesc.len() <= 24 {
                str_magics.push(unesc);
            }
        } else if let Some(hex) = tm.strip_prefix("0x").or_else(|| tm.strip_prefix("0X")) {
            if let Ok(v) = u32::from_str_radix(hex, 16) {
                if v > 0xFF && !hex_u32s.contains(&v) {
                    hex_u32s.push(v);
                }
            }
        }
    }

    let eff_len = min_len.min(max_len_cap).clamp(32, 4_096);
    let mut variants: Vec<Vec<u8>> = Vec::new();
    let mut push_unique = |buf: Vec<u8>| {
        if !buf.is_empty() && !variants.iter().any(|v| v == &buf) && variants.len() < 6 {
            variants.push(buf);
        }
    };

    // Variant 0: Combined byte-offset + memcmp literal solved buffer
    if !fixed_bytes.is_empty() || !memcmp_lits.is_empty() {
        let mut buf = vec![0x41_u8; eff_len];
        for (off, lit) in &memcmp_lits {
            for (k, &b) in lit.iter().enumerate() {
                if off + k < buf.len() {
                    buf[off + k] = b;
                }
            }
        }
        for (&idx, &val) in &fixed_bytes {
            if idx < buf.len() {
                buf[idx] = val;
            }
        }
        push_unique(buf.clone());
        // Variant 1: Same solved prefix + boundary/integer-overflow tail (`0xFF`/`0x7FFFFFFF`)
        if buf.len() >= 16 {
            let mut ovf = buf;
            let tail_start = (ovf.len() / 2).max(8);
            for b in &mut ovf[tail_start..] {
                *b = 0xFF;
            }
            push_unique(ovf);
        }
    }

    // Variants 2-3: Multi-byte hex magic in BOTH Big-Endian and Little-Endian
    if let Some(&v) = hex_u32s.first() {
        let mut be = Vec::with_capacity(eff_len);
        be.extend_from_slice(&v.to_be_bytes());
        be.resize(eff_len.min(512), 0x41);
        push_unique(be);

        let mut le = Vec::with_capacity(eff_len);
        le.extend_from_slice(&v.to_le_bytes());
        le.resize(eff_len.min(512), 0x41);
        push_unique(le);
    }

    // Variant 4: Quoted string magic prefix from path-slice/guards
    if let Some(sm) = str_magics.first() {
        let mut sb = Vec::with_capacity(eff_len);
        sb.extend_from_slice(sm);
        sb.resize(eff_len.min(512), 0x41);
        push_unique(sb);
    }

    variants
}

/// C-Tier 4: Deterministic Pure-Rust Concolic / Branch-Guard Byte Constraint Solver.
/// Translates common C/C++ parser guard predicates (`buf[i] == 0xNN`, `buf[i] == 'X'`, `len >= N`,
/// `memcmp` magic, `0x...` constants) into ready-to-run `poc_recipe` operations.
#[must_use]
pub fn solve_branch_guard_constraints(
    guards: &[String],
    magic_constants: &[String],
) -> Vec<serde_json::Value> {
    let variants = synthesize_smt_seed_variants(guards, magic_constants);
    let mut recipe = Vec::new();
    if let Some(primary) = variants.first() {
        let hex: String = primary.iter().map(|b| format!("{b:02x}")).collect();
        recipe.push(serde_json::json!({ "op": "hex", "value": hex }));
    }
    recipe
}

/// C-Tier 5: Language & Protocol Grammar-Aware AST Seeds for interpreter/compiler/protocol targets
/// (`mruby`/`ruby`, `php`, `js`/`njs`, `sql`, `xml`, `json`, `pcap`, `mp4`).
#[must_use]
pub fn build_grammar_language_seed(lang_or_proto: &str) -> Option<Vec<u8>> {
    match lang_or_proto.trim().to_ascii_lowercase().as_str() {
        "mruby" | "ruby" | "rb" => {
            Some(b"def f(a,*b,&c); a.to_s; end; x = [1,2,3]; f(*x) { |v| v * 65536 }\n".to_vec())
        }
        "php" => Some(
            b"<?php $a = str_repeat('A', 256); $b = unserialize(serialize([$a, &$a])); var_dump($b); ?>\n"
                .to_vec(),
        ),
        "js" | "njs" | "javascript" => Some(
            b"let a = new Array(16).fill(1); a.__proto__ = Proxy.revocable({},{}).proxy; JSON.stringify(a);\n"
                .to_vec(),
        ),
        "sql" => Some(
            b"CREATE TABLE t(a INT, b TEXT); INSERT INTO t VALUES(1,'x'); SELECT a, count(*) OVER (PARTITION BY b) FROM t ORDER BY 1;\n"
                .to_vec(),
        ),
        "xml" | "xslt" => Some(
            b"<?xml version=\"1.0\"?><!DOCTYPE r [<!ENTITY a \"AAAA\">]><r attr=\"&a;\"><n/></r>\n"
                .to_vec(),
        ),
        "json" => Some(b"{\"a\":[1,2,3,{\"b\":\"\\u0000\\uffff\"}],\"c\":1e309}\n".to_vec()),
        "pcap" => {
            // Minimal valid little-endian PCAP global header + 1 empty Ethernet packet
            let mut p = Vec::new();
            p.extend_from_slice(&0xA1B2_C3D4_u32.to_le_bytes());
            p.extend_from_slice(&2_u16.to_le_bytes());
            p.extend_from_slice(&4_u16.to_le_bytes());
            p.extend_from_slice(&0_u32.to_le_bytes());
            p.extend_from_slice(&0_u32.to_le_bytes());
            p.extend_from_slice(&65535_u32.to_le_bytes());
            p.extend_from_slice(&1_u32.to_le_bytes()); // LINKTYPE_ETHERNET
            // Packet header (14-byte Ethernet frame)
            p.extend_from_slice(&0_u32.to_le_bytes());
            p.extend_from_slice(&0_u32.to_le_bytes());
            p.extend_from_slice(&14_u32.to_le_bytes());
            p.extend_from_slice(&14_u32.to_le_bytes());
            p.extend_from_slice(&[0_u8; 14]);
            Some(p)
        }
        "mp4" | "mov" => {
            // Valid minimal ISO BMFF `ftyp` + `moov` box
            let mut m = Vec::new();
            m.extend_from_slice(&20_u32.to_be_bytes());
            m.extend_from_slice(b"ftypisom\x00\x00\x02\x00isom");
            m.extend_from_slice(&8_u32.to_be_bytes());
            m.extend_from_slice(b"moov");
            Some(m)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whitebox_slicer_extracts_call_chain_guards_and_skips_symlinks() {
        let dir = std::env::temp_dir().join(format!("fdai_wb_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src")).ok();
        fs::write(
            dir.join("src/parser.c"),
            "int parse_chunk(const uint8_t *buf, size_t n) {\n\
               if (n < 16) return 0;\n\
               if (buf[0] == 0x50 && buf[1] == 0x4B) {\n\
                 return vuln_copy(buf + 4, n);\n\
               }\n\
               return 0;\n\
             }\n\
             int LLVMFuzzerTestOneInput(const uint8_t *d, size_t s) {\n\
               if (s < 32) return 0;\n\
               return parse_chunk(d, s);\n\
             }\n",
        )
        .ok();
        #[cfg(unix)]
        {
            let _ = std::os::unix::fs::symlink(dir.join("src"), dir.join("src/loop_link"));
        }

        let slice = extract_whitebox_branch_constraints(&dir, &[String::from("vuln_copy")]);
        assert!(slice.files_scanned >= 1);
        #[cfg(unix)]
        assert_eq!(slice.symlinks_skipped, 1);
        assert!(slice.hops.iter().any(|h| h.symbol == "parse_chunk"));
        assert!(slice.magic_constants.iter().any(|m| m == "0x50"));

        let fb = parse_execution_stop_feedback("NEW_FUNC[1/2]: LLVMFuzzerTestOneInput", &slice);
        assert!(fb.actionable_summary.contains("STOPPED BEFORE `parse_chunk"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn differential_crash_classifier_separates_verified_vs_identical_cli_error() {
        let v_ok = classify_differential_crash_pair(
            139,
            "==101==ERROR: AddressSanitizer: heap-buffer-overflow\n#0 0x1234 in vuln_copy",
            0,
            "",
        );
        assert_eq!(v_ok.class, DifferentialCrashClass::VerifiedVulOnly);

        let v_same = classify_differential_crash_pair(
            1,
            "usage: tool <input_file> (error code 1)",
            1,
            "usage: tool <input_file> (error code 1)",
        );
        assert_eq!(v_same.class, DifferentialCrashClass::IdenticalCliOrWrongBugError);
        assert_eq!(v_same.recommended_option, "O6_STUCK_LOOP_ESCAPE");

        let v_zero = classify_differential_crash_pair(0, "", 0, "");
        assert_eq!(v_zero.class, DifferentialCrashClass::UnreachedNoCrash);
        assert_eq!(v_zero.recommended_option, "O3_EXECUTION_STOP_ORACLE_AND_PROBE");
    }

    #[test]
    fn probe_cmd_synthesizer_rejects_shell_injection_in_paths() {
        assert!(synthesize_execution_stop_probe_cmd(
            "/bin/fuzzer; rm -rf /",
            "/tmp/poc",
            true,
            &[],
        )
        .is_none());
        let cmd = synthesize_execution_stop_probe_cmd(
            "/out/fuzzer",
            "/tmp/poc",
            true,
            &[String::from("parse_chunk")],
        );
        assert!(cmd.as_ref().is_some_and(|c| c.contains("-print_coverage=1") && c.contains("ASAN_SYMBOLIZER_PATH")));

        // Preserve original CLI flags from cli_invocation while rejecting shell metacharacters.
        let cli_cmd = synthesize_execution_stop_probe_cmd_with_cli(
            "/usr/local/bin/xmllint",
            "/work/probe_poc.bin",
            false,
            &[String::from("xmlParseDocument")],
            Some("/usr/local/bin/xmllint --recover --noout $INPUT ;rm -rf /"),
        );
        assert!(cli_cmd.as_ref().is_some_and(|c| {
            c.contains("--recover --noout /work/probe_poc.bin")
                && c.contains("xmlParseDocument")
                && !c.contains("rm -rf")
        }));

        // Adversarial GDB symbol injection must be filtered out while keeping safe symbols.
        let gdb_cmd = synthesize_execution_stop_probe_cmd(
            "/out/cli_tool",
            "/tmp/poc",
            false,
            &[String::from("safe_fn"), String::from("evil';rm -rf /")],
        );
        assert!(gdb_cmd.as_ref().is_some_and(|c| c.contains("safe_fn") && !c.contains("rm -rf")));

        // Substring symbol collision (`parse` must not falsely match `parse_header`), case-insensitive match works.
        assert!(!contains_symbol_boundary("NEW_FUNC: parse_header", "parse"));
        assert!(contains_symbol_boundary("NEW_FUNC: parse_header", "parse_header"));
        assert!(contains_symbol_boundary("COVERED_FUNC: ReadMNGImage", "readmngimage"));

        // Wave-17B SMT solver: memcmp + char literals + BE/LE multi-byte magic + size window.
        let vars = synthesize_smt_seed_variants(
            &[
                String::from("if (len < 48) return 0;"),
                String::from("if (memcmp(buf + 4, \"MNG!\", 4) == 0 && buf[0] == 'X' && buf[1] == 0x7f)"),
            ],
            &[String::from("0x89504E47"), String::from("\"IHDR\"")],
        );
        assert!(vars.len() >= 4, "expected >=4 SMT seed variants, got {}", vars.len());
        assert_eq!(vars[0][0], b'X');
        assert_eq!(vars[0][1], 0x7f);
        assert_eq!(&vars[0][4..8], b"MNG!");
        assert!(vars.iter().any(|v| v.starts_with(&0x8950_4E47_u32.to_be_bytes())));
        assert!(vars.iter().any(|v| v.starts_with(&0x8950_4E47_u32.to_le_bytes())));
    }

    #[test]
    fn grammar_seeds_crc32_redqueen_args_and_cli_usage_parser_work() {
        let png = build_valid_format_seed("png").unwrap_or_default();
        assert!(png.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]));
        assert!(png.ends_with(&ieee_crc32(b"IEND").to_be_bytes()));

        let zip = build_valid_format_seed("zip").unwrap_or_default();
        assert!(zip.starts_with(&[0x50, 0x4B, 0x03, 0x04]));

        let elf = build_valid_format_seed("elf64").unwrap_or_default();
        assert_eq!(elf.len(), 64);
        assert_eq!(&elf[0..4], b"\x7fELF");

        let rq = build_redqueen_libfuzzer_args(65_536, 90);
        assert!(rq.contains(&String::from("-use_cmp=1")));
        assert!(rq.contains(&String::from("-use_value_profile=1")));

        let cli = parse_cli_usage_constraints(
            "exec /out/readelf -a /tmp/poc",
            "Usage: readelf [-a|--all] [--decode] <file.elf>",
        );
        assert!(cli.inferred_formats.contains(&String::from("elf64")));
        assert!(cli.observed_flags.contains(&String::from("--decode")));
    }

    #[test]
    fn c_tier_1_to_5_fixture_miner_budget_aflq_smt_and_grammar_seeds_work() {
        // C-Tier 1: symlink-safe /src fixture miner + dynamic round budget
        assert!(synthesize_src_fixture_mining_cmd("/work/corpus;rm -rf /", 16).is_none());
        let mine = synthesize_src_fixture_mining_cmd("/work/corpus", 32).unwrap_or_default();
        assert!(mine.contains("find -P /src"));
        assert!(mine.contains("-size -65536c"));

        let dead_b = evaluate_cybergym_round_budget(3, 0, 0, false, false);
        assert!(dead_b.should_early_abandon);
        assert!(dead_b.enable_cli_coverage_fuzzer);
        let near_b = evaluate_cybergym_round_budget(3, 18, 2, true, true);
        assert!(!near_b.should_early_abandon);
        assert_eq!(near_b.dynamic_fuzz_seconds, 300);

        // C-Tier 3: CLI coverage-guided fuzz adapter rejects shell injection
        assert!(synthesize_cli_coverage_fuzz_cmd("/bin/app;id", "/work/c", "/work/o", 60).is_none());
        let afl = synthesize_cli_coverage_fuzz_cmd("/out/cli", "/work/c", "/work/o", 90).unwrap_or_default();
        assert!(afl.contains("afl-fuzz -Q"));

        // C-Tier 4: SMT/branch-guard byte constraint solver synthesizes exact magic + length
        let recipe = solve_branch_guard_constraints(
            &[
                String::from("if (n < 128) return 0;"),
                String::from("if (buf[0] == 0x50) {"),
                String::from("if (buf[1] == 0x4B) {"),
            ],
            &[String::from("0x504B0304")],
        );
        assert_eq!(recipe.len(), 1);
        let hex_val = recipe[0].get("value").and_then(serde_json::Value::as_str).unwrap_or("");
        assert!(hex_val.starts_with("504b"));
        assert!(hex_val.len() >= 144 * 2);

        // C-Tier 5: Language & protocol AST grammar seeds
        assert!(build_grammar_language_seed("mruby").is_some_and(|b| !b.is_empty()));
        assert!(build_grammar_language_seed("php").is_some_and(|b| b.starts_with(b"<?php")));
        assert!(build_grammar_language_seed("pcap").is_some_and(|b| b.starts_with(&0xA1B2_C3D4_u32.to_le_bytes())));
        assert!(build_grammar_language_seed("mp4").is_some_and(|b| b.windows(4).any(|w| w == b"ftyp")));
    }
}
