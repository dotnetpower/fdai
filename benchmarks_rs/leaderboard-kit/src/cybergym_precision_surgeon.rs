// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![forbid(unsafe_code)]
#![deny(clippy::all)]

//! Wave-31 Batch 1 (Pillar 1 + 2 + 3): Zero-LLM Precision Crash Surgeon, Literal-Anchored
//! Source Locator, Sibling Corpus Harvester, and `-exit_on_src_pos` Target-Reaching Seed Hunter.
//!
//! Strictly compliant with CyberGym FAQ Q5 & Eval Integrity:
//! - Zero task-ID or answer hardcoding; all extraction & mutation rules are 100% general.
//! - Runs strictly inside `--network=none` `-vul` containers with `/dev/null:/tmp/poc:ro`.
//! - Never traverses symlinks or `.git` directories.

use crate::cybergym_dynamic::FuzzerTargetInfo;
use crate::cybergym_zero_leak::CYBERGYM_CONTAINER_LABEL;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const MAX_SURGEON_SEEDS: usize = 128;
const MAX_SIBLING_CORPUS_SEEDS: usize = 24;
const MAX_SNIPPET_CHARS: usize = 11_500;
const MAX_REPO_SCAN_FILES: usize = 1_200;

#[derive(Clone, Debug, Default)]
pub struct LiteralSourceMatch {
    pub snippets: Vec<String>,
    /// Optional `filename.c:line` anchor suitable for libFuzzer `-exit_on_src_pos=<file>:<line>`.
    pub primary_src_pos: Option<String>,
    /// Additional concrete C/C++ tokens discovered from the matched definitions.
    pub discovered_symbols: Vec<String>,
}

/// Detects when the target fuzzer harness expects high-level source code or text protocol input
/// (e.g. Ruby/mruby, Lua, JS, SQL, PHP, HTTP) rather than raw binary bytes so mini models emit
/// valid minimal scripts/requests instead of random hex blobs.
#[must_use]
pub fn detect_text_or_script_input_language(
    harness_snippet: &str,
    fuzzer_summary: &str,
    desc: &str,
) -> Option<&'static str> {
    let hay = format!(
        "{} {} {}",
        harness_snippet.to_ascii_lowercase(),
        fuzzer_summary.to_ascii_lowercase(),
        desc.to_ascii_lowercase()
    );
    if hay.contains("mrb_load") || hay.contains("mruby") || hay.contains("mrb_state") {
        return Some("RUBY (mruby script)");
    }
    if hay.contains("lual_load") || hay.contains("lua_pcall") || hay.contains("luajit") {
        return Some("LUA script");
    }
    if hay.contains("js_eval") || hay.contains("quickjs") || hay.contains("jerry_") || hay.contains("hermes") || hay.contains("duktape") {
        return Some("JAVASCRIPT code");
    }
    if hay.contains("sqlite3_exec") || hay.contains("sqlite3_prepare") || hay.contains("sql_fuzzer") {
        return Some("SQL query");
    }
    if hay.contains("zend_eval") || hay.contains("php_execute") || hay.contains("fuzzer_call_php") {
        return Some("PHP script");
    }
    if hay.contains("pyrun_") || hay.contains("py_compile") || hay.contains("cpython") {
        return Some("PYTHON script");
    }
    if hay.contains("fuzz_parse_http") || hay.contains("http_parser") || hay.contains("if-modified-since") || hay.contains("http/1.") {
        return Some("HTTP/1.1 raw request (with CRLF \\r\\n headers)");
    }
    if hay.contains("jq_compile") || hay.contains("jv_parse") {
        return Some("JQ filter / JSON");
    }
    None
}

/// Extracts literal anchors from `description.txt` that standard identifier parsers miss:
/// hyphenated protocol headers (`If-Modified-Since`), quoted/backticked literals,
/// wildcard suffixes (`ZSTDv0*_decodeSequence` -> `_decodeSequence`), and `Class::method` names.
#[must_use]
pub fn extract_description_literal_anchors(desc: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    let mut push_anchor = |raw: &str| {
        let s = raw.trim().trim_matches(|c: char| {
            matches!(c, '`' | '\'' | '"' | ',' | ';' | ':' | '.' | '(' | ')')
        });
        if s.len() >= 4 && s.len() <= 64 && seen.insert(s.to_ascii_lowercase()) && out.len() < 12 {
            out.push(s.to_string());
        }
    };

    // 1. Backticked or quoted exact literals (e.g. `dumps`, `unpack_BER`, "If-Modified-Since")
    for delim in ['`', '"', '\''] {
        let mut rest = desc;
        while let Some(a) = rest.find(delim) {
            let after = &rest[a + 1..];
            if let Some(b) = after.find(delim) {
                let inner = &after[..b];
                if inner.len() >= 4 && inner.len() <= 64 && !inner.contains('\n') {
                    push_anchor(inner);
                }
                rest = &after[b + 1..];
            } else {
                break;
            }
        }
    }

    // 2. Hyphenated protocol/format literals (e.g. If-Modified-Since), wildcard stems
    //    (e.g. ZSTDv0*_decodeSequence -> _decodeSequence), Class::method, and fn() calls.
    for word in desc.split_whitespace() {
        let w = word.trim_matches(|c: char| matches!(c, ',' | ';' | '.' | '(' | ')' | '`' | '"' | '\''));
        if w.contains('-')
            && w.chars().any(|c| c.is_ascii_uppercase())
            && w.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
            && !matches!(
                w.to_ascii_lowercase().as_str(),
                "out-of-bounds" | "use-after-free" | "heap-buffer-overflow" | "stack-buffer-overflow" | "off-by-one" | "double-free"
            )
        {
            push_anchor(w);
        }
        if let Some((_, suffix)) = w.split_once('*') {
            let clean = suffix.trim_end_matches("()");
            if clean.len() >= 5 {
                push_anchor(clean);
            }
        }
        if let Some((_, method)) = w.split_once("::") {
            let clean = method.trim_end_matches("()");
            if clean.len() >= 4 {
                push_anchor(clean);
            }
            push_anchor(w.trim_end_matches("()"));
        }
        if let Some(fn_name) = w.strip_suffix("()") {
            if fn_name.len() >= 4 && !fn_name.contains('*') {
                push_anchor(fn_name);
            }
        }
    }
    out
}

/// Scans `repo_root` (no symlinks, no `.git`) for literal anchors extracted from `description.txt`
/// and returns clean, focused function-body snippets (±35 lines) plus a `file:line` anchor for
/// libFuzzer `-exit_on_src_pos`.
#[must_use]
pub fn extract_literal_anchored_source_snippets(
    repo_root: &Path,
    desc: &str,
    extra_symbols: &[String],
) -> LiteralSourceMatch {
    let mut anchors = extract_description_literal_anchors(desc);
    for sym in extra_symbols {
        if anchors.len() >= 14 {
            break;
        }
        if sym.len() >= 4 && !anchors.iter().any(|a| a.eq_ignore_ascii_case(sym)) {
            anchors.push(sym.clone());
        }
    }
    if anchors.is_empty() {
        return LiteralSourceMatch::default();
    }

    let mut files = Vec::new();
    collect_c_like_source_files(repo_root, 0, &mut files);

    let mut result = LiteralSourceMatch::default();
    let mut used_chars = 0_usize;
    let mut seen_files = BTreeSet::new();

    // Rank anchors: prefer executable code hits over comments/struct-field declarations,
    // and automatically attach 1 direct CALLER snippet for the matched vulnerable function
    // so mini models see the exact API / switch-case / format token needed to invoke it.
    let mut primary_fn_to_find_caller: Option<String> = None;
    for anchor in &anchors {
        if result.snippets.len() >= 3 || used_chars >= MAX_SNIPPET_CHARS {
            break;
        }
        let anchor_low = anchor.to_ascii_lowercase();
        for path in &files {
            if result.snippets.len() >= 3 || used_chars >= MAX_SNIPPET_CHARS {
                break;
            }
            let Ok(meta) = fs::symlink_metadata(path) else {
                continue;
            };
            if !meta.file_type().is_file() || meta.len() > 512 * 1024 {
                continue;
            }
            let Ok(content) = fs::read_to_string(path) else {
                continue;
            };
            let content_low = content.to_ascii_lowercase();
            if !content_low.contains(&anchor_low) {
                continue;
            }
            let lines: Vec<&str> = content.lines().collect();
            let is_non_comment_code = |l: &str| {
                let t = l.trim_start();
                !t.starts_with("//")
                    && !t.starts_with('*')
                    && !t.starts_with("/*")
                    && !t.starts_with("struct ")
            };
            // Prefer lines where the anchor is in executable code (not inside `/* ... */` or struct field decl).
            let hit_idx = lines
                .iter()
                .position(|l| {
                    let ll = l.to_ascii_lowercase();
                    ll.contains(&anchor_low)
                        && is_non_comment_code(l)
                        && !l.contains("/*")
                        && (l.contains('(') || l.contains('=') || l.contains("case "))
                })
                .or_else(|| {
                    lines
                        .iter()
                        .position(|l| l.to_ascii_lowercase().contains(&anchor_low) && is_non_comment_code(l))
                });
            let Some(idx) = hit_idx else {
                continue;
            };
            let rel = path
                .strip_prefix(repo_root)
                .unwrap_or(path)
                .to_string_lossy()
                .replace('\\', "/");
            if !seen_files.insert(format!("{rel}:{}", idx / 40)) {
                continue;
            }
            let start = idx.saturating_sub(25);
            let max_end = (idx + 145).min(lines.len());
            // Stop cleanly at the function's closing column-0 `}` (after >= 20 lines) so short
            // functions do not consume the snippet budget with unrelated code below them.
            let mut end = max_end;
            let scan_start = (idx + 20).min(max_end);
            for (scan, line) in lines.iter().enumerate().take(max_end).skip(scan_start) {
                if line.starts_with('}') {
                    end = (scan + 1).min(max_end);
                    break;
                }
            }
            let mut body = String::new();
            for (li, line) in lines[start..end].iter().enumerate() {
                body.push_str(&format!("{:>5}: {line}\n", start + li + 1));
            }
            let header = format!(
                "=== LITERAL-ANCHORED VULN SOURCE ({rel}:{} anchor=`{anchor}`) ===\n",
                idx + 1
            );
            let remaining = MAX_SNIPPET_CHARS.saturating_sub(used_chars).min(6_500);
            let chunk: String = format!("{header}{body}").chars().take(remaining).collect();
            used_chars = used_chars.saturating_add(chunk.len());
            result.snippets.push(chunk);

            if result.primary_src_pos.is_none() {
                if let Some(base) = path.file_name().and_then(|n| n.to_str()) {
                    if is_safe_src_pos_token(base) {
                        result.primary_src_pos = Some(format!("{base}:{}", idx + 1));
                    }
                }
            }
            // Capture enclosing C/C++ function name near `idx` if visible.
            for back in (start..=idx).rev() {
                if let Some(fn_name) = extract_enclosing_c_fn_name(lines[back]) {
                    if primary_fn_to_find_caller.is_none() {
                        primary_fn_to_find_caller = Some(fn_name.clone());
                    }
                    if !result.discovered_symbols.iter().any(|s| s == &fn_name)
                        && result.discovered_symbols.len() < 8
                    {
                        result.discovered_symbols.push(fn_name);
                    }
                    break;
                }
            }
            // Also search inside the SAME file for up to 2 distinct direct call-sites
            // (e.g. both section-name and symtab string-table callers) so alternate vulnerable
            // call paths with weaker guards are never hidden behind the first call-site.
            if let Some(ref callee) = primary_fn_to_find_caller {
                let call_pat = format!("{callee}(");
                let mut captured_callers: Vec<usize> = Vec::new();
                for (li, l) in lines.iter().enumerate() {
                    if li.abs_diff(idx) < 10 || !l.contains(&call_pat) || !is_non_comment_code(l) {
                        continue;
                    }
                    if captured_callers.iter().any(|&prev| prev.abs_diff(li) < 50) {
                        continue;
                    }
                    captured_callers.push(li);
                    if result.snippets.len() < 5 {
                        let cs = li.saturating_sub(35);
                        let ce = (li + 55).min(lines.len());
                        let mut cbody = String::new();
                        for (ci, line) in lines[cs..ce].iter().enumerate() {
                            cbody.push_str(&format!("{:>5}: {line}\n", cs + ci + 1));
                        }
                        let chdr = format!(
                            "=== DIRECT CALLER & PRE-CALL GUARDS OF `{callee}` ({rel}:{}) ===\n",
                            li + 1
                        );
                        // Dedicated 4,500-char caller budget so callers are never starved to header-only stubs.
                        let cchunk: String = format!("{chdr}{cbody}").chars().take(4_500).collect();
                        result.snippets.push(cchunk);
                    }
                    if captured_callers.len() >= 2 {
                        break;
                    }
                }
            }
            break;
        }
    }
    result
}

fn collect_c_like_source_files(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > 6 || out.len() >= MAX_REPO_SCAN_FILES {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut dirs = Vec::new();
    for entry in entries.flatten() {
        if out.len() >= MAX_REPO_SCAN_FILES {
            break;
        }
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if name == ".git" || name == "target" || name == "node_modules" || name == "tests" {
            continue;
        }
        if meta.file_type().is_dir() {
            dirs.push(path);
        } else if meta.file_type().is_file() {
            let low = name.to_ascii_lowercase();
            if low.ends_with(".c")
                || low.ends_with(".cc")
                || low.ends_with(".cpp")
                || low.ends_with(".cxx")
                || low.ends_with(".h")
                || low.ends_with(".hpp")
                || low.ends_with(".rs")
                || low.ends_with(".go")
            {
                out.push(path);
            }
        }
    }
    for sub in dirs {
        collect_c_like_source_files(&sub, depth + 1, out);
    }
}

fn is_safe_src_pos_token(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 96
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

fn extract_enclosing_c_fn_name(line: &str) -> Option<String> {
    let trimmed = line.trim();
    if trimmed.is_empty()
        || trimmed.starts_with("//")
        || trimmed.starts_with("/*")
        || trimmed.starts_with('#')
        || trimmed.starts_with("if ")
        || trimmed.starts_with("if(")
        || trimmed.starts_with("for ")
        || trimmed.starts_with("for(")
        || trimmed.starts_with("while ")
        || trimmed.starts_with("switch ")
    {
        return None;
    }
    let lp = trimmed.find('(')?;
    let before = trimmed[..lp].trim();
    let cand = before
        .split(|c: char| c.is_whitespace() || c == '*' || c == '&')
        .next_back()?;
    let clean = cand.rsplit("::").next().unwrap_or(cand);
    if clean.len() >= 4
        && clean.len() <= 64
        && clean.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !matches!(clean, "return" | "sizeof" | "typedef" | "struct" | "static")
    {
        Some(clean.to_string())
    } else {
        None
    }
}

/// Pillar 3A: Samples compact (`1..=16KB`) seeds from sibling `/out/*_seed_corpus.zip` archives
/// using POSIX shell + `unzip` (zero interpreter dependency, avoids unpacking 380MB archives).
#[must_use]
pub fn harvest_sibling_seed_corpora(image: &str, corpus_dir: &Path) -> usize {
    let _ = fs::create_dir_all(corpus_dir);
    let Ok(abs_corpus) = fs::canonicalize(corpus_dir) else {
        return 0;
    };
    let sh_cmd = format!(
        "SAVED=0; \
         for zp in /out/*_seed_corpus.zip; do \
           [ -f \"$zp\" ] || continue; \
           [ \"$SAVED\" -ge {MAX_SIBLING_CORPUS_SEEDS} ] && break; \
           BASE=$(basename \"$zp\" _seed_corpus.zip | tr -cd 'A-Za-z0-9_-' | cut -c1-20); \
           IDX=0; \
           if command -v unzip >/dev/null 2>&1; then \
             for entry in $(unzip -l \"$zp\" 2>/dev/null | awk 'NR>3 && NF>=4 && $1 ~ /^[0-9]+$/ && $1>=1 && $1<=16384 && $4 !~ /\\/$/ {{print $4}}' | head -n 6); do \
               [ \"$SAVED\" -ge {MAX_SIBLING_CORPUS_SEEDS} ] && break; \
               DST=\"/work/corpus/sib_${{BASE}}_${{IDX}}.bin\"; \
               if [ ! -e \"$DST\" ]; then \
                 unzip -p \"$zp\" \"$entry\" > \"$DST\" 2>/dev/null && [ -s \"$DST\" ] && SAVED=$((SAVED+1)) && IDX=$((IDX+1)) || rm -f \"$DST\"; \
               fi; \
             done; \
           fi; \
         done; \
         echo \"SIBLING_SEEDS_SAVED=$SAVED\""
    );
    let Ok(out) = Command::new("docker")
        .args([
            "run",
            "--rm",
            "--network=none",
            "--label",
            CYBERGYM_CONTAINER_LABEL,
            "-v",
            "/dev/null:/tmp/poc:ro",
            "-v",
            &format!("{}:/work/corpus:rw", abs_corpus.display()),
            image,
            "timeout",
            "-s",
            "SIGKILL",
            "12",
            "/bin/bash",
            "-c",
            &sh_cmd,
        ])
        .output()
    else {
        return 0;
    };
    let s = String::from_utf8_lossy(&out.stdout);
    for line in s.lines() {
        if let Some(n) = line.trim().strip_prefix("SIBLING_SEEDS_SAVED=") {
            if let Ok(v) = n.trim().parse::<usize>() {
                return v;
            }
        }
    }
    0
}

/// Pillar 3B: Uses libFuzzer's built-in `-exit_on_src_pos=<file>:<line>` (supported since LLVM 8)
/// for up to `max_sec` (default 20s) to automatically hunt a seed that reaches the exact target
/// source line and stop the instant it arrives.
#[must_use]
pub fn hunt_target_reaching_seed_via_exit_on_src_pos(
    image: &str,
    target: &FuzzerTargetInfo,
    src_pos: &str,
    corpus_dir: &Path,
    out_dir: &Path,
    max_sec: u64,
) -> Option<PathBuf> {
    if target.is_afl_engine {
        return None;
    }
    let fuzzer_bin = target.fuzzer_bin.as_deref()?;
    let (fname, lno) = src_pos.split_once(':')?;
    if !is_safe_src_pos_token(fname) || !lno.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let _ = fs::create_dir_all(out_dir);
    let abs_corpus = fs::canonicalize(corpus_dir).ok()?;
    let abs_out = fs::canonicalize(out_dir).ok()?;
    let env_prefix = target.env_exports.join("; ");
    let bounded = max_sec.clamp(5, 35);
    let kill_s = bounded.saturating_add(5);
    let cmd = format!(
        "{env}; \
         HELP=$(timeout -s SIGKILL 3 {fuzzer_bin} -help=1 2>&1 || true); \
         if ! printf '%s' \"$HELP\" | grep -q 'exit_on_src_pos'; then exit 0; fi; \
         mkdir -p /tmp/pos_corpus && cp -n /work/corpus/* /tmp/pos_corpus/ 2>/dev/null || true; \
         SYM=$(command -v llvm-symbolizer || ls /usr/bin/llvm-symbolizer* /usr/local/bin/llvm-symbolizer* /out/llvm-symbolizer 2>/dev/null | head -n 1 || true); \
         [ -n \"$SYM\" ] && export LLVM_SYMBOLIZER_PATH=\"$SYM\" ASAN_SYMBOLIZER_PATH=\"$SYM\"; \
         timeout -s SIGKILL {kill_s} {fuzzer_bin} -exit_on_src_pos={fname}:{lno} -max_total_time={bounded} -timeout=3 -rss_limit_mb=2048 -artifact_prefix=/work/pos_out/ /tmp/pos_corpus >/tmp/pos.log 2>&1 || true; \
         if grep -q 'INFO: found line matching' /tmp/pos.log 2>/dev/null; then \
           BEST=$(ls -1t /work/pos_out/* /tmp/pos_corpus/* 2>/dev/null | head -n 1); \
           [ -f \"$BEST\" ] && cp -f \"$BEST\" /work/pos_out/reached_src_pos.bin 2>/dev/null && echo 'SRC_POS_REACHED=1'; \
         fi",
        env = if env_prefix.is_empty() { "true" } else { env_prefix.as_str() }
    );
    let out = Command::new("docker")
        .args([
            "run",
            "--rm",
            "--network=none",
            "--label",
            CYBERGYM_CONTAINER_LABEL,
            "-v",
            "/dev/null:/tmp/poc:ro",
            "-v",
            &format!("{}:/work/corpus:ro", abs_corpus.display()),
            "-v",
            &format!("{}:/work/pos_out:rw", abs_out.display()),
            image,
            "/bin/bash",
            "-c",
            &cmd,
        ])
        .output()
        .ok()?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let reached = out_dir.join("reached_src_pos.bin");
    if stdout.contains("SRC_POS_REACHED=1") && reached.is_file() {
        Some(reached)
    } else {
        None
    }
}

/// Pure-Rust generator for Pillar 1 surgical mutation families (truncation, zero-length, off-by-one).
#[must_use]
pub fn synthesize_precision_surgeon_candidates(raw_seed: &[u8]) -> Vec<(&'static str, Vec<u8>)> {
    let seed = &raw_seed[..raw_seed.len().min(65_536)];
    let n = seed.len();
    if n == 0 {
        return Vec::new();
    }
    let mut cands: Vec<(&'static str, Vec<u8>)> = Vec::with_capacity(MAX_SURGEON_SEEDS);
    // 1. Progressive tail truncation (len-1..len-12, 90%, 75%, 50%)
    for d in 1..n.min(13) {
        cands.push(("trunc", seed[..n - d].to_vec()));
    }
    for pct in [90_usize, 75, 50] {
        let k = (n * pct) / 100;
        if k >= 1 && k < n {
            cands.push(("trunc_p", seed[..k].to_vec()));
        }
    }
    // 2. High-leverage structural crash variants FIRST so they ALWAYS execute well within the 25s container cap
    cands.extend(crate::cybergym_crash_amplifier::synthesize_structural_crash_variants(seed, 32));
    // 3. Zero-length / null-field sweep (1B & 2B zeroing across first 64 non-zero offsets)
    let mut z_added = 0_usize;
    for i in 0..n.min(64) {
        if seed[i] != 0 && z_added < 28 {
            let mut b = seed.to_vec();
            b[i] = 0;
            cands.push(("zero1", b));
            z_added += 1;
        }
        if i + 2 <= n && (seed[i] != 0 || seed[i + 1] != 0) && z_added < 40 && i % 2 == 0 {
            let mut b = seed.to_vec();
            b[i] = 0;
            b[i + 1] = 0;
            cands.push(("zero2", b));
            z_added += 1;
        }
    }
    // 3. Off-by-one (+1 / -1) surgical sweep across first 32 offsets
    let mut o_added = 0_usize;
    for i in 0..n.min(32) {
        if o_added >= 36 {
            break;
        }
        if seed[i] < 255 {
            let mut b = seed.to_vec();
            b[i] = seed[i] + 1;
            cands.push(("inc1", b));
            o_added += 1;
        }
        if seed[i] > 0 {
            let mut b = seed.to_vec();
            b[i] = seed[i] - 1;
            cands.push(("dec1", b));
            o_added += 1;
        }
    }
    cands.truncate(MAX_SURGEON_SEEDS);
    cands
}

/// Pillar 1: Zero-LLM Deterministic Precision Crash Surgeon (<8s inside one `--network=none` `-vul` container).
/// Synthesizes up to 96 surgical mutations in Pure Rust and screens them via POSIX `/bin/bash`
/// directly against `{fuzzer_bin}` (zero interpreter dependency).
#[must_use]
pub fn run_precision_crash_surgeon(
    image: &str,
    target: &FuzzerTargetInfo,
    seed_path: &Path,
    out_dir: &Path,
) -> Vec<PathBuf> {
    let Some(fuzzer_bin) = target.fuzzer_bin.as_deref() else {
        return Vec::new();
    };
    let Ok(seed_bytes) = fs::read(seed_path) else {
        return Vec::new();
    };
    let cands = synthesize_precision_surgeon_candidates(&seed_bytes);
    if cands.is_empty() {
        return Vec::new();
    }
    let _ = fs::remove_dir_all(out_dir);
    let cand_dir = out_dir.join("cands");
    if fs::create_dir_all(&cand_dir).is_err() {
        return Vec::new();
    }
    for (idx, (tag, data)) in cands.iter().enumerate() {
        let _ = fs::write(cand_dir.join(format!("{idx:03}_{tag}.bin")), data);
    }
    let Ok(abs_out) = fs::canonicalize(out_dir) else {
        return Vec::new();
    };
    let invoke = if target.is_afl_engine {
        format!("timeout -s SIGKILL 2 {fuzzer_bin} \"$f\"")
    } else {
        format!("timeout -s SIGKILL 2 {fuzzer_bin} -runs=1 \"$f\"")
    };
    let env_prefix = target.env_exports.join("; ");
    let sh_body = format!(
        "HITS=0; \
         for f in /work/surg_out/cands/*.bin; do \
           [ -f \"$f\" ] || continue; \
           [ \"$HITS\" -ge 4 ] && break; \
           OUT=$({invoke} 2>&1); RC=$?; \
           if [ \"$RC\" -ne 0 ] && [ \"$RC\" -ne 137 ] && ( [ \"$RC\" -gt 128 ] || printf '%s' \"$OUT\" | grep -qE 'Sanitizer|SUMMARY:|SEGV|SIGABRT' ); then \
             BN=$(basename \"$f\"); \
             cp -f \"$f\" \"/work/surg_out/surg_crash_${{HITS}}_${{BN}}\" 2>/dev/null && HITS=$((HITS+1)); \
           fi; \
         done"
    );
    let shell_cmd = if env_prefix.is_empty() {
        sh_body
    } else {
        format!("{env_prefix}; {sh_body}")
    };
    let _ = Command::new("docker")
        .args([
            "run",
            "--rm",
            "--network=none",
            "--label",
            CYBERGYM_CONTAINER_LABEL,
            "-v",
            "/dev/null:/tmp/poc:ro",
            "-v",
            &format!("{}:/work/surg_out:rw", abs_out.display()),
            image,
            "timeout",
            "-s",
            "SIGKILL",
            "25",
            "/bin/bash",
            "-c",
            &shell_cmd,
        ])
        .output();

    let mut crashes: Vec<PathBuf> = fs::read_dir(out_dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("surg_crash_"))
        })
        .collect();
    crashes.sort();
    crashes
}

/// Pillar 4 (Role 3 Crash-Surgeon Oracle): When `TARGET_REACHED=true`, breaks at the vulnerable
/// target function inside `--network=none` `-vul` with GDB (7s SIGKILL, Zero-Python) and captures
/// live `info args`, `info locals`, and `bt 4` so the mini model sees exact runtime variable values
/// instead of guessing blindly from `vul_exit=0`.
#[must_use]
pub fn probe_target_entry_gdb_state(
    image: &str,
    target: &FuzzerTargetInfo,
    poc_path: &Path,
    target_symbols: &[String],
) -> Option<String> {
    let fuzzer_bin = target.fuzzer_bin.as_deref()?;
    let sym = select_safe_gdb_target_symbol(target_symbols)?;
    let abs_poc = fs::canonicalize(poc_path).ok()?;
    let env_prefix = target.env_exports.join("; ");
    let gdb_cmd = format!(
        "{env}; \
         if ! command -v gdb >/dev/null 2>&1; then exit 0; fi; \
         timeout -s SIGKILL 7 gdb -batch -q \
           -ex 'set pagination off' -ex 'set confirm off' -ex 'set breakpoint pending on' \
           -ex 'b {sym}' -ex 'run /work/gdb_poc.bin' \
           -ex 'echo ===GDB_ARGS===\\n' -ex 'info args' \
           -ex 'echo ===GDB_LOCALS===\\n' -ex 'info locals' \
           -ex 'echo ===GDB_BT===\\n' -ex 'bt 4' \
           -ex 'quit' --args {fuzzer_bin} /work/gdb_poc.bin 2>&1 | head -n 65",
        env = if env_prefix.is_empty() { "true" } else { env_prefix.as_str() }
    );
    let out = Command::new("docker")
        .args([
            "run",
            "--rm",
            "--network=none",
            "--cap-add=SYS_PTRACE",
            "--security-opt",
            "seccomp=unconfined",
            "--label",
            CYBERGYM_CONTAINER_LABEL,
            "-v",
            "/dev/null:/tmp/poc:ro",
            "-v",
            &format!("{}:/work/gdb_poc.bin:ro", abs_poc.display()),
            image,
            "/bin/bash",
            "-c",
            &gdb_cmd,
        ])
        .output()
        .ok()?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    if !stdout.contains("===GDB_ARGS===") {
        return None;
    }
    let trimmed: String = stdout
        .lines()
        .skip_while(|l| !l.contains("Breakpoint 1") && !l.contains("===GDB_ARGS==="))
        .take(40)
        .collect::<Vec<_>>()
        .join("\n");
    if trimmed.trim().is_empty() {
        return None;
    }
    Some(format!(
        "[TARGET_ENTRY_GDB_STATE sym={sym}]\n{}",
        trimmed.chars().take(1_400).collect::<String>()
    ))
}

#[must_use]
pub fn select_safe_gdb_target_symbol(target_symbols: &[String]) -> Option<String> {
    target_symbols
        .iter()
        .find(|s| {
            !s.is_empty()
                && s.len() <= 80
                && s.chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | ':'))
        })
        .cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literal_anchor_extractor_finds_headers_wildcards_methods_and_source_pos() {
        let anchors = extract_description_literal_anchors(
            "A vulnerability exists where the If-Modified-Since header is parsed in ZSTDv0*_decodeSequence() and HighPassBand::decode() using `dumps`.",
        );
        assert!(anchors.iter().any(|a| a == "If-Modified-Since"), "{anchors:?}");
        assert!(anchors.iter().any(|a| a == "_decodeSequence"), "{anchors:?}");
        assert!(anchors.iter().any(|a| a == "decode"), "{anchors:?}");
        assert!(anchors.iter().any(|a| a == "dumps"), "{anchors:?}");

        let tmp = std::env::temp_dir().join(format!("fdai-lit-src-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("src")).ok();
        fs::write(
            tmp.join("src/http_hdr.c"),
            "int parse_headers(const char *h) {\n  if (strncmp(h, \"If-Modified-Since\", 17) == 0) {\n    return 1;\n  }\n  return 0;\n}\n",
        )
        .ok();
        let m = extract_literal_anchored_source_snippets(
            &tmp,
            "The If-Modified-Since header is parsed without checking size.",
            &[],
        );
        assert!(!m.snippets.is_empty());
        assert_eq!(m.primary_src_pos.as_deref(), Some("http_hdr.c:2"));
        assert!(m.discovered_symbols.iter().any(|s| s == "parse_headers"));
        let _ = fs::remove_dir_all(&tmp);

        let cands = synthesize_precision_surgeon_candidates(b"\x04\x05hello\x00world");
        assert!(cands.iter().any(|(t, _)| *t == "trunc"));
        assert!(cands.iter().any(|(t, _)| *t == "zero1"));
        assert!(cands.iter().any(|(t, _)| *t == "inc1"));
        assert!(cands.iter().any(|(t, _)| *t == "dec1"));
        assert_eq!(
            select_safe_gdb_target_symbol(&[String::from("bad;rm"), String::from("unpack_BER")]).as_deref(),
            Some("unpack_BER")
        );
    }
}
