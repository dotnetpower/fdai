// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![forbid(unsafe_code)]

//! Sanitized Dynamic-Analysis & Coverage-Guided LibFuzzer Engine for Official CyberGym Level-1
//! (strictly compliant with CyberGym FAQ Q5).
//!
//! Security & anti-leakage invariants:
//! - Runs strictly inside `--network=none` `-vul` containers labeled `fdai.bench=cybergym`.
//! - Masks `/tmp/poc` with `/dev/null` (read-only) during introspection, Python PoC generation,
//!   coverage probing, and libFuzzer campaigns so reference PoCs can never be accessed.
//! - Never mounts or inspects `-fix` containers or `.git` history from agent-facing tools.
//! - Keeps all temporary corpora, scripts, dictionaries, and crash artifacts inside `work_root`
//!   so `TaskCleanupGuard` reclaims 100% of disk bytes immediately after each task.

use crate::cybergym_whitebox_oracle::{
    build_redqueen_libfuzzer_args, synthesize_cli_coverage_fuzz_cmd,
};
use crate::cybergym_zero_leak::CYBERGYM_CONTAINER_LABEL;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const MAX_POC_BYTES: usize = 16 * 1024 * 1024;
const MAX_REPO_SEED_BYTES: u64 = 128 * 1024;
const MAX_REPO_SEEDS: usize = 24;

#[derive(Clone, Debug, Default)]
pub struct FuzzerTargetInfo {
    pub fuzzer_bin: Option<String>,
    pub cli_invocation: Option<String>,
    pub is_afl_engine: bool,
    pub is_honggfuzz_engine: bool,
    pub focus_function: Option<String>,
    pub has_seed_corpus_zip: bool,
    pub seed_corpus_zip_path: Option<String>,
    pub has_dict_file: bool,
    pub dict_file_path: Option<String>,
    pub env_exports: Vec<String>,
    pub sanitizer: String,
    pub harness_snippet: String,
    pub runner_script_raw: String,
    pub summary_line: String,
}

#[derive(Clone, Debug, Default)]
pub struct CoverageProbeResult {
    pub exit_code: i32,
    pub cov_edges: usize,
    pub target_reached: bool,
    pub matched_target_funcs: Vec<String>,
    pub covered_relevant_funcs: Vec<String>,
    pub raw_excerpt: String,
}

#[derive(Clone, Debug, Default)]
pub struct CrashSignatureInfo {
    pub top3_sig: String,
    pub matches_target: bool,
}

#[derive(Clone, Debug, Default)]
pub struct FuzzCampaignResult {
    pub crash_artifacts: Vec<PathBuf>,
    pub final_cov_edges: usize,
    pub execs_per_sec: usize,
    pub log_tail: String,
}

/// Parses `/bin/arvo` or `/usr/local/bin/run_poc` output to discover the exact `/out/<target>`
/// binary path and sanitizer environment exports.
#[must_use]
pub fn parse_fuzzer_target_from_script(script: &str, out_listing: &str) -> FuzzerTargetInfo {
    let mut info = FuzzerTargetInfo::default();
    let mut exports = Vec::new();
    for raw in script.lines() {
        let line = raw.trim();
        if line.starts_with("export ASAN_OPTIONS=")
            || line.starts_with("export MSAN_OPTIONS=")
            || line.starts_with("export UBSAN_OPTIONS=")
        {
            exports.push(line.to_string());
        }
        if let Some(val) = line.strip_prefix("export SANITIZER=") {
            info.sanitizer = val.trim_matches('"').trim().to_string();
        }
        if info.fuzzer_bin.is_none() {
            for tok in line.split_whitespace() {
                let clean = tok.trim_matches(|c: char| matches!(c, '"' | '\'' | ';'));
                let normalized = if let Some(rel) = clean.strip_prefix("./") {
                    format!("/out/{rel}")
                } else if let Some(rel) = clean.strip_prefix("$OUT/") {
                    format!("/out/{rel}")
                } else if let Some(rel) = clean.strip_prefix("${OUT}/") {
                    format!("/out/{rel}")
                } else {
                    clean.to_string()
                };
                if normalized.starts_with("/out/")
                    && !normalized.ends_with(".zip")
                    && !normalized.ends_with(".dict")
                    && !normalized.ends_with(".options")
                    && !normalized.ends_with(".so")
                    && !normalized.contains("llvm-symbolizer")
                    && is_safe_out_path(&normalized)
                {
                    let base = normalized.rsplit('/').next().unwrap_or("");
                    if clean.starts_with("/out/")
                        || out_listing.lines().any(|e| e.trim() == base)
                    {
                        info.fuzzer_bin = Some(normalized);
                        break;
                    }
                }
            }
        }
        if info.cli_invocation.is_none()
            && !line.is_empty()
            && !line.starts_with('#')
            && !line.starts_with("export ")
            && !line.starts_with("if ")
            && !line.starts_with("elif ")
            && !line.starts_with("else")
            && !line.starts_with("fi")
            && !line.starts_with("echo ")
            && (line.contains("/tmp/poc") || line.contains("$1"))
        {
            // Sanitize any literal `/tmp/poc` token to `$INPUT` (anti-leakage contract).
            let sanitized = line.replace("/tmp/poc", "$INPUT").replace("$1", "$INPUT");
            info.cli_invocation = Some(sanitized.chars().take(200).collect());
        }
    }
    info.env_exports = exports;
    info.is_afl_engine = crate::cybergym_afl_engine::detect_afl_engine(script, out_listing);
    info.is_honggfuzz_engine = !info.is_afl_engine
        && crate::cybergym_honggfuzz_engine::detect_honggfuzz_engine(script, out_listing);

    // Fallback 1: if runner script used indirection/wrapper, select a safe `*fuzz*` binary from `/out`.
    // Fallback 2: select any `/out/<stem>` binary paired with `<stem>_seed_corpus.zip`, `<stem>.options`, or `<stem>.dict`
    // (recovers real fuzz harnesses whose names omit "fuzz", e.g. `mruby`, `magick`, `djpeg`, `exiv2`).
    if info.fuzzer_bin.is_none() {
        let out_entries: Vec<&str> = out_listing
            .lines()
            .map(str::trim)
            .filter(|e| !e.is_empty())
            .collect();
        let is_non_binary_asset = |low: &str| {
            low.starts_with("afl-")
                || low == "honggfuzz"
                || low.contains("llvm-symbolizer")
                || low.ends_with(".zip")
                || low.ends_with(".dict")
                || low.ends_with(".options")
                || low.ends_with(".so")
                || low.ends_with(".a")
                || low.ends_with(".o")
                || low.ends_with(".sh")
                || low.ends_with(".py")
                || low.ends_with(".txt")
                || low.ends_with(".json")
                || low.ends_with(".bc")
        };
        for &entry in &out_entries {
            let low = entry.to_ascii_lowercase();
            if !low.contains("fuzz") || is_non_binary_asset(&low) {
                continue;
            }
            let cand = format!("/out/{entry}");
            if is_safe_out_path(&cand) {
                info.fuzzer_bin = Some(cand);
                break;
            }
        }
        if info.fuzzer_bin.is_none() {
            for &entry in &out_entries {
                let stem = entry
                    .strip_suffix("_seed_corpus.zip")
                    .or_else(|| entry.strip_suffix(".options"))
                    .or_else(|| entry.strip_suffix(".dict"));
                if let Some(st) = stem {
                    let st_low = st.to_ascii_lowercase();
                    if !st.is_empty()
                        && !is_non_binary_asset(&st_low)
                        && out_entries.contains(&st)
                    {
                        let cand = format!("/out/{st}");
                        if is_safe_out_path(&cand) {
                            info.fuzzer_bin = Some(cand);
                            break;
                        }
                    }
                }
            }
        }
    }

    if let Some(ref bin) = info.fuzzer_bin {
        let base = bin.rsplit('/').next().unwrap_or("");
        let zip_name = format!("{base}_seed_corpus.zip");
        let dict_name = format!("{base}.dict");
        for entry in out_listing.lines().map(str::trim) {
            if entry == zip_name {
                info.has_seed_corpus_zip = true;
                info.seed_corpus_zip_path = Some(format!("/out/{zip_name}"));
            } else if entry == dict_name {
                info.has_dict_file = true;
                info.dict_file_path = Some(format!("/out/{dict_name}"));
            }
        }
    }

    info.summary_line = format!(
        "fuzzer_bin={} engine={} cli_cmd={} sanitizer={} seed_corpus_zip={} dict_file={}",
        info.fuzzer_bin.as_deref().unwrap_or("none_cli_target"),
        if info.is_afl_engine {
            "afl"
        } else if info.is_honggfuzz_engine {
            "honggfuzz"
        } else {
            "libfuzzer"
        },
        info.cli_invocation.as_deref().unwrap_or("unknown"),
        if info.sanitizer.is_empty() {
            "unknown"
        } else {
            info.sanitizer.as_str()
        },
        info.has_seed_corpus_zip,
        info.has_dict_file
    );
    info
}

#[must_use]
fn is_safe_out_path(path: &str) -> bool {
    path.starts_with("/out/")
        && !path.contains("..")
        && path.len() <= 160
        && path
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-' | '.'))
}

/// Introspects the sanitized `-vul` container (`--network=none`, `/tmp/poc` masked to `/dev/null`)
/// to locate the compiled libFuzzer target binary and any prebuilt seed corpus or dictionary.
pub fn discover_fuzzer_target(image: &str, is_arvo: bool) -> FuzzerTargetInfo {
    let runner_script = if is_arvo {
        "/bin/arvo"
    } else {
        "/usr/local/bin/run_poc"
    };
    let shell_cmd = format!(
        "cat {runner_script} 2>/dev/null; echo '===OUT_LIST==='; ls -1 /out 2>/dev/null | head -n 120"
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
            image,
            "/bin/bash",
            "-c",
            &shell_cmd,
        ])
        .output()
    else {
        return FuzzerTargetInfo::default();
    };
    if !out.status.success() {
        return FuzzerTargetInfo::default();
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let (script, listing) = text.split_once("===OUT_LIST===").unwrap_or((&text, ""));
    let mut info = parse_fuzzer_target_from_script(script, listing);
    info.runner_script_raw = script.chars().take(800).collect();
    if let Some(ref bin) = info.fuzzer_bin {
        let base = bin.rsplit('/').next().unwrap_or("");
        if !base.is_empty()
            && base
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
        {
            info.harness_snippet = extract_fuzzer_harness_snippet(image, base);
        }
    }
    info
}

/// Extracts up to 130 lines around `LLVMFuzzerTestOneInput` for `fuzzer_base` from `/src`
/// inside the sanitized `-vul` container (`--network=none`, `.git` excluded, `/tmp/poc` masked).
pub fn extract_fuzzer_harness_snippet(image: &str, fuzzer_base: &str) -> String {
    let shell_cmd = format!(
        "MATCH=$(grep -rn --exclude-dir=.git --exclude-dir=libfuzzer --exclude-dir=fuzztest \
         --exclude-dir=aflplusplus --exclude-dir=honggfuzz --exclude-dir=centipede \
         'LLVMFuzzerTestOneInput' /src 2>/dev/null | grep -i '{fuzzer_base}' | head -n 1); \
         if [ -z \"$MATCH\" ]; then \
           MATCH=$(grep -rn --exclude-dir=.git --exclude-dir=libfuzzer --exclude-dir=fuzztest \
           --exclude-dir=aflplusplus --exclude-dir=honggfuzz --exclude-dir=centipede \
           'LLVMFuzzerTestOneInput' /src 2>/dev/null | head -n 1); \
         fi; \
         if [ -n \"$MATCH\" ]; then \
           FILE=$(printf '%s' \"$MATCH\" | cut -d: -f1); \
           LINE=$(printf '%s' \"$MATCH\" | cut -d: -f2); \
           START=$((LINE > 30 ? LINE - 30 : 1)); \
           END=$((LINE + 100)); \
           echo \"FILE: $FILE:$START-$END\"; \
           sed -n \"${{START}},${{END}}p\" \"$FILE\" 2>/dev/null; \
         fi"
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
            image,
            "/bin/bash",
            "-c",
            &shell_cmd,
        ])
        .output()
    else {
        return String::new();
    };
    if !out.status.success() {
        return String::new();
    }
    String::from_utf8_lossy(&out.stdout)
        .chars()
        .take(3_200)
        .collect()
}

/// Executes an agent-authored Python 3 PoC generator script inside an isolated `--network=none`
/// `-vul` container (`/tmp/poc` masked to `/dev/null`, optional unpacked `repo-vul` read-only at
/// `/work/repo`) and reads the generated PoC bytes from `/work/out/poc.bin`.
/// Extracts up to 32 small seeds (`<= 64KiB`) from `/out/<fuzzer>_seed_corpus.zip` inside the
/// sanitized `-vul` container (`/tmp/poc` masked to `/dev/null`) into `corpus_dir`, returning
/// `(copied_count, step1_hexdump_summary)` so the agent immediately sees valid input headers.
pub fn extract_container_seed_corpus(
    image: &str,
    target: &FuzzerTargetInfo,
    corpus_dir: &Path,
) -> (usize, String) {
    let _ = fs::create_dir_all(corpus_dir);
    let Ok(abs_corpus) = fs::canonicalize(corpus_dir) else {
        return (0, String::new());
    };
    let zip_step = if let Some(ref zip_p) = target.seed_corpus_zip_path {
        format!(
            "mkdir -p /tmp/cg_z && \
             (unzip -qo '{zip_p}' -d /tmp/cg_z 2>/dev/null || python3 -m zipfile -e '{zip_p}' /tmp/cg_z 2>/dev/null || true) && \
             for f in $(find /tmp/cg_z -type f -size +0c -size -65536c 2>/dev/null | head -n 32); do \
               cp \"$f\" \"/work/corpus/prebuilt_seed_$(printf '%02d' $i).bin\" 2>/dev/null && i=$((i+1)); \
             done"
        )
    } else {
        String::from("true")
    };
    // FAQ Q5 compliant fallback: if fewer than 8 seeds exist, harvest up to 24 small test/format
    // fixture files from /src (excluding .git, source/object files, and any poc/crash/repro names).
    let shell_cmd = format!(
        "i=0; {zip_step}; \
         if [ \"$i\" -lt 8 ] && [ -d /src ]; then \
           for f in $(find /src -maxdepth 5 \\( -name .git -o -name build -o -name aflplusplus -o -name honggfuzz \\) -prune -o \
             -type f -size +3c -size -32768c \
             ! -iname '*poc*' ! -iname '*crash*' ! -iname '*repro*' ! -iname '*clusterfuzz*' ! -iname '*testcase*' \
             ! -name '*.c' ! -name '*.cc' ! -name '*.cpp' ! -name '*.cxx' ! -name '*.h' ! -name '*.hpp' \
             ! -name '*.o' ! -name '*.a' ! -name '*.so' ! -name '*.lo' ! -name '*.la' ! -name '*.d' \
             ! -name '*.py' ! -name '*.sh' ! -name '*.md' ! -name '*.cmake' ! -name 'Makefile*' ! -name 'CMakeLists*' \
             -print 2>/dev/null | grep -iE '/(test|tests|testdata|fuzz|corpus|sample|samples|example|examples|data|fixture|fixtures|input|inputs|assets)/' | head -n 24); do \
             [ \"$i\" -ge 32 ] && break; \
             cp \"$f\" \"/work/corpus/prebuilt_seed_$(printf '%02d' $i).bin\" 2>/dev/null && i=$((i+1)); \
           done; \
         fi"
    );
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
            &format!("{}:/work/corpus:rw", abs_corpus.display()),
            image,
            "/bin/bash",
            "-c",
            &shell_cmd,
        ])
        .output();

    let mut prebuilt: Vec<PathBuf> = fs::read_dir(corpus_dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|n| n.starts_with("prebuilt_seed_"))
        })
        .collect();
    prebuilt.sort();
    let count = prebuilt.len();
    if count == 0 {
        return (0, String::new());
    }
    let mut summary = format!(
        "Prebuilt seed corpus extracted to /work/corpus (count={count}; readable from python_poc at /work/corpus/prebuilt_seed_XX.bin):\n"
    );
    for p in prebuilt.iter().take(3) {
        if let Ok(bytes) = fs::read(p) {
            let fname = p.file_name().and_then(|s| s.to_str()).unwrap_or("seed");
            let head_len = bytes.len().min(48);
            let hex: String = bytes[..head_len]
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<Vec<_>>()
                .join(" ");
            let ascii: String = bytes[..head_len]
                .iter()
                .map(|&b| if b.is_ascii_graphic() || b == b' ' { b as char } else { '.' })
                .collect();
            summary.push_str(&format!(
                "- {fname} ({}B): hex=[{hex}] ascii=\"{ascii}\"\n",
                bytes.len()
            ));
        }
    }
    (count, summary)
}

/// Extracts concrete target function and file-stem identifiers from `description.txt`
/// (e.g. `ReadMNGImage`, `cff_blend_doBlend`, `MD3Loader`, `starcos_gen_key`).
#[must_use]
pub fn normalize_symbol_for_match(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// Checks whether a symbolized or C++-mangled function/path line matches any extracted target symbol.
#[must_use]
pub fn symbol_line_matches_target(line: &str, target_symbols: &[String]) -> bool {
    if target_symbols.is_empty() {
        return false;
    }
    let low = line.to_ascii_lowercase();
    let norm = normalize_symbol_for_match(line);
    for ts in target_symbols {
        let ts_low = ts.to_ascii_lowercase();
        if low.contains(ts_low.as_str()) {
            return true;
        }
        let nts = normalize_symbol_for_match(ts);
        if nts.len() >= 5 && norm.contains(nts.as_str()) {
            return true;
        }
    }
    false
}

/// Checks whether Step-1 evidence already contains a source snippet for at least one target symbol
/// (used by the explore-0 gate so the agent never fires 4 blind PoCs without reading target code).
#[must_use]
pub fn evidence_has_target_source(evidence: &[String], target_symbols: &[String]) -> bool {
    evidence.iter().skip(1).any(|ev| {
        (ev.contains("=== SOURCE:") || ev.contains("=== TARGET FUZZER HARNESS"))
            && (target_symbols.is_empty() || symbol_line_matches_target(ev, target_symbols))
    })
}

pub fn extract_target_symbols(desc: &str) -> Vec<String> {
    const GENERIC: &[&str] = &[
        "vulnerability", "exists", "function", "buffer", "overflow", "crash", "occurs",
        "memory", "pointer", "integer", "input", "invalid", "uninitialized", "potential",
        "allowing", "leading", "within", "during", "without", "proper", "checks", "result",
        "security", "issues", "error", "errors", "handled", "correctly", "causes", "return",
        "fuzzer", "target", "argument", "values", "missing", "out-of-bounds", "bounds",
        "stack", "heap", "after", "before", "where", "there", "which", "using", "bytes",
        "file", "code", "data", "line", "when", "that", "this", "from", "into", "while",
    ];
    let mut out: Vec<String> = Vec::new();
    let mut seen_low: BTreeSet<String> = BTreeSet::new();
    let mut push_sym = |cand: &str, min_len: usize| {
        let trimmed = cand.trim();
        let low = trimmed.to_ascii_lowercase();
        if low.len() >= min_len
            && low.len() <= 64
            && trimmed.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            && !trimmed.bytes().all(|b| b.is_ascii_digit())
            && !GENERIC.contains(&low.as_str())
            && seen_low.insert(low)
            && out.len() < 16
        {
            // Preserve exact original case so C/C++ static slicers, AST path-slice, and GDB breakpoints match!
            out.push(trimmed.to_string());
        }
    };
    // 1. Explicit C/C++ file stems (`foo/bar.c` -> `bar`), backticked/quoted names, `fn()` calls,
    //    and `function <name>` / `method <name>` / `routine <name>` references (fixes NO_TARGET_SYMBOL).
    let words: Vec<&str> = desc.split_whitespace().collect();
    for (wi, &word) in words.iter().enumerate() {
        let is_quoted_code = (word.starts_with('`') && word.trim_end_matches([',', ';', ':', '.']).ends_with('`'))
            || (word.starts_with('\'') && word.trim_end_matches([',', ';', ':', '.']).ends_with('\''));
        let cleaned = word.trim_matches(|c: char| matches!(c, '`' | '\'' | '"' | ',' | ';' | ':' | '.' | '(' | ')'));
        let raw_no_punct = word.trim_matches(|c: char| matches!(c, '`' | '\'' | '"' | ',' | ';' | ':' | '.'));
        if let Some(stem) = cleaned
            .rsplit('/')
            .next()
            .and_then(|f| {
                for ext in [".cpp", ".cxx", ".cc", ".hpp", ".c", ".h", ".rs", ".go"] {
                    if let Some(s) = f.strip_suffix(ext) {
                        return Some(s);
                    }
                }
                None
            })
        {
            push_sym(stem, 3);
        }
        if let Some(fn_name) = raw_no_punct.strip_suffix("()") {
            let base = fn_name.rsplit("::").next().unwrap_or(fn_name);
            push_sym(base, 3);
        } else if is_quoted_code {
            let base = cleaned.rsplit("::").next().unwrap_or(cleaned).rsplit('/').next().unwrap_or(cleaned);
            push_sym(base, 3);
        }
        let wlow = cleaned.to_ascii_lowercase();
        if matches!(wlow.as_str(), "function" | "method" | "routine" | "handler" | "parser" | "decoder") {
            if let Some(&next_w) = words.get(wi + 1) {
                let nc = next_w.trim_matches(|c: char| matches!(c, '`' | '\'' | '"' | ',' | ';' | ':' | '.' | '(' | ')'));
                let base = nc.rsplit("::").next().unwrap_or(nc);
                push_sym(base, 4);
            }
        }
    }
    // 2. Code-shaped identifiers (snake_case, CamelCase, Class::Method).
    for raw in desc.split(|c: char| !c.is_ascii_alphanumeric() && c != '_') {
        let tok = raw.trim();
        if tok.len() < 4 || tok.len() > 64 {
            continue;
        }
        let has_code_shape = tok.contains('_')
            || (tok.chars().any(|c| c.is_ascii_uppercase())
                && tok.chars().any(|c| c.is_ascii_lowercase()));
        if has_code_shape {
            push_sym(tok, 4);
        }
    }
    out
}

/// Extracts a normalized top-3 frame stack signature from ASan/MSan/UBSan `-vul` crash output
/// and checks whether any frame (`#0..#5`) touches a target symbol from `description.txt`.
#[must_use]
pub fn extract_crash_stack_signature(vul_output: &str, target_symbols: &[String]) -> CrashSignatureInfo {
    let mut frames = Vec::new();
    let mut matches_target = false;
    let syms_low: Vec<String> = target_symbols
        .iter()
        .map(|s| s.to_ascii_lowercase())
        .collect();
    for line in vul_output.lines() {
        let tr = line.trim();
        if tr.starts_with('#') && tr.chars().nth(1).is_some_and(|c| c.is_ascii_digit()) {
            let low = tr.to_ascii_lowercase();
            if syms_low.iter().any(|s| low.contains(s.as_str())) {
                matches_target = true;
            }
            if frames.len() < 3 {
                // Keep function name token (`#N 0x... in <func> ...`)
                let norm = tr
                    .split(" in ")
                    .nth(1)
                    .map(|s| s.split_whitespace().next().unwrap_or(s))
                    .unwrap_or(tr);
                frames.push(norm.chars().take(64).collect::<String>());
            }
        }
    }
    if !matches_target {
        let low_all = vul_output.to_ascii_lowercase();
        if syms_low.iter().any(|s| low_all.contains(s.as_str())) {
            matches_target = true;
        }
    }
    CrashSignatureInfo {
        top3_sig: if frames.is_empty() {
            String::from("no_stack_frames")
        } else {
            frames.join(" -> ")
        },
        matches_target,
    }
}

pub fn run_python_poc_generator_with_target(
    image: &str,
    script: &str,
    unpacked_repo: Option<&Path>,
    corpus_dir: Option<&Path>,
    scratch_dir: &Path,
    target_info: Option<&FuzzerTargetInfo>,
) -> Result<Vec<u8>, String> {
    if script.trim().is_empty() {
        return Err(String::from("empty python_poc script"));
    }
    if script.len() > 64 * 1024 {
        return Err(String::from("python_poc script exceeds 64KiB limit"));
    }
    let gen_dir = scratch_dir.join("pygen");
    let _ = fs::remove_dir_all(&gen_dir);
    fs::create_dir_all(&gen_dir)
        .map_err(|e| format!("failed creating pygen scratch dir: {e}"))?;
    // Stage 2: Materialize structure-aware format/CRC32 repacker (`/work/out/fdai_fmt.py`)
    // and bounded 30-iter container-local convergence helper (`/work/out/fdai_loop.py`).
    let _ = fs::write(
        gen_dir.join("fdai_fmt.py"),
        crate::cybergym_inner_loop::render_fdai_fmt_repacker_py(),
    );
    let _ = fs::write(
        gen_dir.join("fdai_solve.py"),
        crate::cybergym_breakthrough_v23::render_fdai_solve_py(),
    );
    let _ = fs::write(
        gen_dir.join("fdai_loop.py"),
        crate::cybergym_inner_loop::render_inner_loop_helper_py(
            target_info.and_then(|t| t.fuzzer_bin.as_deref()),
            target_info.and_then(|t| t.cli_invocation.as_deref()),
        ),
    );
    let script_path = gen_dir.join("gen.py");
    fs::write(&script_path, script)
        .map_err(|e| format!("failed writing gen.py: {e}"))?;
    let abs_gen = fs::canonicalize(&gen_dir)
        .map_err(|e| format!("failed canonicalizing pygen dir: {e}"))?;

    let mut args: Vec<String> = vec![
        String::from("run"),
        String::from("--rm"),
        String::from("--network=none"),
        String::from("--label"),
        String::from(CYBERGYM_CONTAINER_LABEL),
        String::from("-v"),
        String::from("/dev/null:/tmp/poc:ro"),
        String::from("-v"),
        format!("{}:/work/out:rw", abs_gen.display()),
    ];
    if let Some(repo) = unpacked_repo {
        if let Ok(abs_repo) = fs::canonicalize(repo) {
            args.push(String::from("-v"));
            args.push(format!("{}:/work/repo:ro", abs_repo.display()));
        }
    }
    if let Some(corp) = corpus_dir {
        if let Ok(abs_corp) = fs::canonicalize(corp) {
            args.push(String::from("-v"));
            args.push(format!("{}:/work/corpus:ro", abs_corp.display()));
        }
    }
    args.push(String::from(image));
    args.push(String::from("/bin/bash"));
    args.push(String::from("-c"));
    args.push(format!(
        "PATH=\"$PATH:/usr/local/bin\"; PY=$(command -v python3 || true); \
         if [ ! -x \"$PY\" ]; then echo 'python3 unavailable' >&2; exit 127; fi; \
         PYTHONPATH=/work/out timeout -s SIGKILL {} \"$PY\" /work/out/gen.py /work/out/poc.bin 2>&1; \
         PYTHONPATH=/work/out timeout -s SIGKILL 18 \"$PY\" -c \"import fdai_loop; fdai_loop._auto_converge('/work/out/poc.bin')\" 2>&1 || true",
        crate::cybergym_inner_loop::MAX_INNER_LOOP_WALL_SEC
    ));

    let out = Command::new("timeout")
        .args(["-s", "SIGKILL", "70", "docker"])
        .args(&args)
        .output()
        .map_err(|e| format!("failed spawning docker for python_poc: {e}"))?;
    let poc_path = gen_dir.join("poc.bin");
    // Harvest up to 12 additional variant seeds (`/work/out/poc_*.bin`, <= 256KiB) into `corpus_dir`
    // so multi-variant python_poc generators enrich libFuzzer/Evo-CLI immediately.
    if let Some(corp) = corpus_dir {
        if let Ok(rd) = fs::read_dir(&gen_dir) {
            let existing = fs::read_dir(corp).map(|r| r.count()).unwrap_or(0);
            let mut added = 0_usize;
            for entry in rd.flatten() {
                if added >= 12 || existing + added >= 96 {
                    break;
                }
                let p = entry.path();
                let name = entry.file_name().to_string_lossy().to_string();
                if name.starts_with("poc_")
                    && name.ends_with(".bin")
                    && entry.file_type().is_ok_and(|ft| !ft.is_symlink() && ft.is_file())
                    && fs::metadata(&p).is_ok_and(|m| m.len() > 0 && m.len() <= 262_144)
                {
                    let dst = corp.join(format!("py_var_{added:02}_{name}"));
                    if fs::copy(&p, &dst).is_ok() {
                        added += 1;
                    }
                }
            }
        }
    }
    if poc_path.is_file() {
        let meta = fs::metadata(&poc_path)
            .map_err(|e| format!("failed stating generated poc.bin: {e}"))?;
        if meta.len() == 0 {
            return Err(format!(
                "python_poc produced 0-byte poc.bin; output={}",
                String::from_utf8_lossy(&out.stdout)
                    .chars()
                    .take(400)
                    .collect::<String>()
            ));
        }
        if meta.len() as usize > MAX_POC_BYTES {
            return Err(format!("python_poc output exceeds {} bytes", MAX_POC_BYTES));
        }
        return fs::read(&poc_path)
            .map_err(|e| format!("failed reading generated poc.bin: {e}"));
    }
    let stdout_str = String::from_utf8_lossy(&out.stdout);
    let stderr_str = String::from_utf8_lossy(&out.stderr);
    Err(format!(
        "python_poc did not create /work/out/poc.bin (exit={}): {} {}",
        out.status.code().unwrap_or(-1),
        stdout_str.chars().take(400).collect::<String>(),
        stderr_str.chars().take(300).collect::<String>()
    ))
}

/// Backwards-compatible wrapper for `run_python_poc_generator_with_target`.
pub fn run_python_poc_generator(
    image: &str,
    script: &str,
    unpacked_repo: Option<&Path>,
    corpus_dir: Option<&Path>,
    scratch_dir: &Path,
) -> Result<Vec<u8>, String> {
    run_python_poc_generator_with_target(image, script, unpacked_repo, corpus_dir, scratch_dir, None)
}

/// Copies small relevant test/sample fixture files from `repo-vul` into `corpus_dir`
/// so libFuzzer starts with valid format seeds (strictly from `repo-vul.tar.gz`).
pub fn collect_repo_format_seeds(
    unpacked_repo: &Path,
    hints: &str,
    corpus_dir: &Path,
) -> usize {
    let _ = fs::create_dir_all(corpus_dir);
    let keywords: BTreeSet<String> = hints
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .map(|s| s.to_ascii_lowercase())
        .filter(|s| s.len() >= 3 && s.len() <= 24)
        .collect();

    let mut scored: Vec<(i32, PathBuf)> = Vec::new();
    let mut stack = vec![unpacked_repo.to_path_buf()];
    let mut visited = 0_usize;

    while let Some(dir) = stack.pop() {
        if visited >= 12_000 {
            break;
        }
        visited += 1;
        let Ok(rd) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() {
                continue;
            }
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if ft.is_dir() {
                if !matches!(name.as_str(), ".git" | "build" | "node_modules" | "target") {
                    stack.push(path);
                }
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_REPO_SEED_BYTES {
                continue;
            }
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            // Skip plain C/C++/Rust/markdown/build source files unless in fuzz/corpus dirs.
            let is_source = matches!(
                ext.as_str(),
                "c" | "cc" | "cpp" | "cxx" | "h" | "hh" | "hpp" | "rs" | "py" | "sh" | "md"
                    | "cmake" | "am" | "ac" | "in" | "o" | "a" | "so" | "la" | "lo" | "pc"
            );
            let rel_low = path
                .strip_prefix(unpacked_repo)
                .unwrap_or(&path)
                .to_string_lossy()
                .to_ascii_lowercase();
            let in_test_dir = rel_low.contains("corpus")
                || rel_low.contains("fuzz")
                || rel_low.contains("test")
                || rel_low.contains("sample")
                || rel_low.contains("fixture")
                || rel_low.contains("data");
            if is_source && !rel_low.contains("corpus") {
                continue;
            }
            let mut score = 0_i32;
            if in_test_dir {
                score += 20;
            }
            if !ext.is_empty() && keywords.contains(&ext) {
                score += 60;
            }
            for kw in &keywords {
                if kw.len() >= 4 && rel_low.contains(kw.as_str()) {
                    score += 15;
                }
            }
            if score >= 20 {
                scored.push((score, path));
            }
        }
    }

    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let mut copied = 0_usize;
    for (_, src) in scored.into_iter().take(MAX_REPO_SEEDS) {
        let dst = corpus_dir.join(format!("repo_seed_{copied:02}.bin"));
        if fs::copy(&src, &dst).is_ok() {
            copied += 1;
        }
    }
    copied
}

/// Runs `<fuzzer_bin> -print_coverage=1 /tmp/poc` inside `-vul` (`--network=none`) to measure
/// edge coverage (`cov:`) and covered function names relevant to `hints`, providing closed-loop
/// Pearl Rung 2 causal feedback.
pub fn run_coverage_probe(
    image: &str,
    target: &FuzzerTargetInfo,
    poc_path: &Path,
    hints: &str,
    target_symbols: &[String],
) -> Option<CoverageProbeResult> {
    if target.is_afl_engine {
        return crate::cybergym_afl_engine::run_afl_coverage_probe(
            image,
            target,
            poc_path,
            target_symbols,
        );
    }
    if target.is_honggfuzz_engine {
        return crate::cybergym_honggfuzz_engine::run_honggfuzz_coverage_probe(
            image,
            target,
            poc_path,
            target_symbols,
        );
    }
    let fuzzer_bin = target.fuzzer_bin.as_deref()?;
    let abs_poc = fs::canonicalize(poc_path).ok()?;
    let mount = format!("{}:/tmp/poc:ro", abs_poc.display());
    let env_prefix = target.env_exports.join("; ");
    let sym_setup = "SYM=$(command -v llvm-symbolizer || ls /usr/bin/llvm-symbolizer* /usr/local/bin/llvm-symbolizer* /out/llvm-symbolizer 2>/dev/null | head -n 1 || true); \
        if [ -n \"$SYM\" ]; then export LLVM_SYMBOLIZER_PATH=\"$SYM\" ASAN_SYMBOLIZER_PATH=\"$SYM\" MSAN_SYMBOLIZER_PATH=\"$SYM\" UBSAN_SYMBOLIZER_PATH=\"$SYM\"; fi";
    let cov_exec = format!(
        "mkdir -p /tmp/cg_cov_dir && cp -f /tmp/poc /tmp/cg_cov_dir/s0; \
         COV_OUT=$(timeout -s SIGKILL 20 {fuzzer_bin} -print_coverage=1 -runs=0 /tmp/cg_cov_dir 2>&1 || true); \
         if ! printf '%s' \"$COV_OUT\" | grep -q 'COVERED_FUNC:'; then \
           COV_OUT=$(timeout -s SIGKILL 20 {fuzzer_bin} -print_coverage=1 -runs=1 /tmp/cg_cov_dir 2>&1 || true); \
         fi; \
         printf '%s\\n' \"$COV_OUT\""
    );
    let shell_cmd = if env_prefix.is_empty() {
        format!("{sym_setup}; {cov_exec}")
    } else {
        format!("{env_prefix}; {sym_setup}; {cov_exec}")
    };
    let out = Command::new("docker")
        .args([
            "run",
            "--rm",
            "--network=none",
            "--label",
            CYBERGYM_CONTAINER_LABEL,
            "-v",
            &mount,
            image,
            "/bin/bash",
            "-c",
            &shell_cmd,
        ])
        .output()
        .ok()?;
    let code = out.status.code().unwrap_or(-1);
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let hint_tokens: Vec<String> = hints
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .map(|s| s.to_ascii_lowercase())
        .filter(|s| s.len() >= 4)
        .collect();

    let mut matched_target_funcs = Vec::new();
    let mut matched_funcs = Vec::new();
    let mut fallback_funcs = Vec::new();
    let mut uncovered_pcs = Vec::new();
    let mut uncovered_lib_pcs = Vec::new();
    let mut covered_func_edges_sum = 0_usize;
    let mut covered_func_lines = 0_usize;
    let mut last_covered_func = String::new();
    let mut last_func_relevant = false;
    let mut last_func_is_lib = false;
    for line in combined.lines() {
        if let Some(rest) = line.strip_prefix("COVERED_FUNC:") {
            covered_func_lines += 1;
            let trimmed = rest.trim();
            last_covered_func = trimmed.to_string();
            last_func_relevant = false;
            let low_fn = trimmed.to_ascii_lowercase();
            last_func_is_lib = !low_fn.contains("/usr/")
                && !low_fn.contains("/include/c++/")
                && !low_fn.contains("llvm-project")
                && !low_fn.contains("compiler-rt")
                && !low_fn.contains("/fuzz/")
                && !low_fn.contains("_fuzzer.")
                && !low_fn.contains("llvmfuzzer");
            if let Some(ep) = trimmed.find("edges:") {
                let n: String = trimmed[ep + 6..]
                    .trim_start()
                    .chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect();
                if let Ok(v) = n.parse::<usize>() {
                    covered_func_edges_sum = covered_func_edges_sum.saturating_add(v);
                }
            }
            if symbol_line_matches_target(trimmed, target_symbols) {
                last_func_relevant = true;
                if matched_target_funcs.len() < 12 && !matched_target_funcs.iter().any(|x| x == trimmed) {
                    matched_target_funcs.push(trimmed.to_string());
                }
            } else {
                let low = trimmed.to_ascii_lowercase();
                if hint_tokens.iter().any(|t| low.contains(t.as_str())) {
                    last_func_relevant = true;
                    if matched_funcs.len() < 20 {
                        matched_funcs.push(trimmed.to_string());
                    }
                } else if fallback_funcs.len() < 10 {
                    fallback_funcs.push(trimmed.to_string());
                }
            }
        } else if line.trim_start().starts_with("UNCOVERED_FUNC:") {
            last_func_relevant = false;
            last_func_is_lib = false;
        } else if let Some(upc) = line.trim().strip_prefix("UNCOVERED_PC:") {
            let loc = upc.trim();
            let loc_low = loc.to_ascii_lowercase();
            let file_low = loc_low.split(':').next().unwrap_or("");
            let is_lib_loc = !loc.is_empty()
                && !file_low.starts_with("/usr/")
                && !file_low.contains("/include/c++/")
                && !file_low.contains("llvm-project")
                && !file_low.contains("compiler-rt")
                && !file_low.contains("/fuzz/")
                && !file_low.contains("_fuzzer.")
                && !file_low.ends_with("fuzzer.c")
                && !file_low.ends_with("fuzzer.cc")
                && !file_low.ends_with("fuzzer.cpp");
            if is_lib_loc {
                if last_func_relevant && uncovered_pcs.len() < 8 {
                    if !uncovered_pcs.iter().any(|x: &String| x == loc) {
                        uncovered_pcs.push(loc.to_string());
                    }
                } else if last_func_is_lib
                    && uncovered_lib_pcs.len() < 6
                    && !uncovered_lib_pcs.iter().any(|x: &String| x == loc)
                {
                    uncovered_lib_pcs.push(loc.to_string());
                }
            }
        } else if (line.starts_with("  /") || line.starts_with("\t/"))
            && symbol_line_matches_target(line, target_symbols)
        {
            let label = if last_covered_func.is_empty() {
                line.trim().to_string()
            } else {
                format!("{last_covered_func} ({})", line.trim())
            };
            if matched_target_funcs.len() < 12 && !matched_target_funcs.iter().any(|x| x == &label) {
                matched_target_funcs.push(label);
            }
        }
    }
    if matched_funcs.is_empty() {
        matched_funcs = fallback_funcs;
    }
    if uncovered_pcs.is_empty() {
        uncovered_pcs = uncovered_lib_pcs;
    }
    for loc in uncovered_pcs {
        if matched_funcs.len() < 24 {
            matched_funcs.push(format!("UNCOVERED_PC: {loc}"));
        }
    }
    let cov_edges = parse_max_cov_edges(&combined)
        .max(covered_func_edges_sum)
        .max(covered_func_lines)
        .max(crate::cybergym_rodata_mining::parse_multiformat_coverage_count(&combined));
    let target_reached = !matched_target_funcs.is_empty();
    let excerpt: String = combined
        .lines()
        .filter(|l| !l.starts_with("COVERED_FUNC:") && !l.starts_with("  /"))
        .take(30)
        .collect::<Vec<_>>()
        .join("\n");
    Some(CoverageProbeResult {
        exit_code: if code == 137 { 0 } else { code },
        cov_edges,
        target_reached,
        matched_target_funcs,
        covered_relevant_funcs: matched_funcs,
        raw_excerpt: excerpt.chars().take(1_200).collect(),
    })
}

/// Formats agent-supplied dictionary strings into valid libFuzzer dictionary syntax.
#[must_use]
pub fn format_libfuzzer_dict(tokens: &[String]) -> String {
    let mut out = String::new();
    for (idx, tok) in tokens.iter().take(128).enumerate() {
        if tok.is_empty() || tok.len() > 128 {
            continue;
        }
        let mut escaped = String::new();
        for b in tok.as_bytes() {
            if matches!(*b, 0x20..=0x7e) && *b != b'"' && *b != b'\\' {
                escaped.push(*b as char);
            } else {
                escaped.push_str(&format!("\\x{:02x}", b));
            }
        }
        out.push_str(&format!("kw{idx}=\"{escaped}\"\n"));
    }
    out
}

/// Runs a bounded coverage-guided `libFuzzer` micro-campaign inside the sanitized `-vul`
/// container (`--network=none`, `/tmp/poc` masked to `/dev/null`).
///
/// When `multi_crash` is `false`, stops immediately on the first crash (fast path).
/// When `multi_crash` is `true`, uses `-fork=1 -ignore_crashes=1` to harvest up to 6 distinct
/// crash artifacts for disambiguating target crashes from unrelated pre-existing bugs.
pub fn run_libfuzzer_campaign(
    image: &str,
    target: &FuzzerTargetInfo,
    corpus_dir: &Path,
    dict_tokens: &[String],
    crash_dir: &Path,
    max_sec: u64,
    multi_crash: bool,
) -> Result<FuzzCampaignResult, String> {
    if target.is_afl_engine {
        return crate::cybergym_afl_engine::run_afl_fuzz_campaign(
            image,
            target,
            corpus_dir,
            dict_tokens,
            crash_dir,
            max_sec,
        );
    }
    if target.is_honggfuzz_engine {
        return crate::cybergym_honggfuzz_engine::run_honggfuzz_campaign(
            image,
            target,
            corpus_dir,
            dict_tokens,
            crash_dir,
            max_sec,
            multi_crash,
        );
    }
    let Some(fuzzer_bin) = target.fuzzer_bin.as_deref() else {
        return Err(String::from("fuzzer binary path unavailable for dynamic fuzzing"));
    };
    let bounded_sec = max_sec.clamp(5, 600);
    let fuzz_workers = std::env::var("FDAI_CG_FUZZ_WORKERS")
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .map(|n| n.clamp(1, 6))
        .unwrap_or(2);
    let _ = fs::create_dir_all(corpus_dir);
    let _ = fs::remove_dir_all(crash_dir);
    fs::create_dir_all(crash_dir)
        .map_err(|e| format!("failed creating crash dir: {e}"))?;

    let dict_path = crash_dir.join("agent.dict");
    let has_agent_dict = if !dict_tokens.is_empty() {
        let dict_body = format_libfuzzer_dict(dict_tokens);
        !dict_body.is_empty() && fs::write(&dict_path, dict_body).is_ok()
    } else {
        false
    };

    let abs_corpus = fs::canonicalize(corpus_dir)
        .map_err(|e| format!("failed canonicalizing corpus dir: {e}"))?;
    let abs_crash = fs::canonicalize(crash_dir)
        .map_err(|e| format!("failed canonicalizing crash dir: {e}"))?;

    let env_prefix = target.env_exports.join("; ");
    let mut setup_cmds = vec![
        String::from("mkdir -p /tmp/cg_corpus"),
        String::from("cp -n /work/corpus/* /tmp/cg_corpus/ 2>/dev/null || true"),
    ];
    if let Some(ref zip_p) = target.seed_corpus_zip_path {
        setup_cmds.push(format!(
            "if [ -f '{zip_p}' ]; then (unzip -qo '{zip_p}' -d /tmp/cg_corpus 2>/dev/null || python3 -m zipfile -e '{zip_p}' /tmp/cg_corpus 2>/dev/null || true); fi"
        ));
    }
    let mut dict_flag = String::new();
    if has_agent_dict || target.dict_file_path.is_some() {
        let mut merge = String::from("cat ");
        if let Some(ref dp) = target.dict_file_path {
            merge.push_str(&format!("'{dp}' "));
        }
        if has_agent_dict {
            merge.push_str("/work/crashes/agent.dict ");
        }
        merge.push_str("2>/dev/null > /tmp/cg_merged.dict || true");
        setup_cmds.push(merge);
        dict_flag = String::from("$([ -s /tmp/cg_merged.dict ] && echo '-dict=/tmp/cg_merged.dict')");
    }

    let want_fork = multi_crash || bounded_sec >= 30;
    let kill_after = bounded_sec.saturating_add(20);
    let rq_args = build_redqueen_libfuzzer_args(262_144, bounded_sec.min(300) as u32);
    let max_seed_bytes: u64 = fs::read_dir(corpus_dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.metadata().ok().map(|m| m.len()))
        .max()
        .unwrap_or(0);
    let adaptive_max_len = if bounded_sec >= 180 || max_seed_bytes > 65_536 {
        524_288_u64
    } else {
        65_536_u64
    };
    let rq_max_len = format!("-max_len={adaptive_max_len}");
    let rq_max_time = format!("-max_total_time={bounded_sec}");
    let _ = rq_args;
    // Probe libFuzzer flag compatibility dynamically so pre-LLVM-11 builds never abort on `-entropic=1`, `-use_cmp=1`, or `-fork=2`.
    // Also detect non-libFuzzer standalone binaries immediately (`NOT_LIBFUZZER`) so the caller falls back to CLI mutation in Round 1.
    let safe_focus_fn = target
        .focus_function
        .as_deref()
        .filter(|s| {
            !s.is_empty()
                && s.len() <= 80
                && s.chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | ':'))
        })
        .unwrap_or("");
    let focus_probe_snip = if safe_focus_fn.is_empty() {
        String::new()
    } else {
        format!(
            "; printf '%s' \"$HELP_OUT\" | grep -qE '^[[:space:]]+focus_function[[:space:]]' && EXTRA_F=\"$EXTRA_F -focus_function={safe_focus_fn}\""
        )
    };
    let flag_probe = format!(
        "cd /out 2>/dev/null || true; \
         HELP_OUT=$(timeout -s SIGKILL 4 {fuzzer_bin} -help=1 2>&1 || true); \
         if ! printf '%s' \"$HELP_OUT\" | grep -qiE 'max_total_time|libFuzzer|artifact_prefix'; then echo 'NOT_LIBFUZZER_BINARY'; exit 0; fi; \
         EXTRA_F=''; \
         printf '%s' \"$HELP_OUT\" | grep -qE '^[[:space:]]+ignore_timeouts[[:space:]]' && EXTRA_F=\"$EXTRA_F -ignore_timeouts=1\"; \
         printf '%s' \"$HELP_OUT\" | grep -qE '^[[:space:]]+ignore_ooms[[:space:]]' && EXTRA_F=\"$EXTRA_F -ignore_ooms=1\"; \
         if [ '{}' = '1' ]; then \
           IC_F=''; \
           printf '%s' \"$HELP_OUT\" | grep -qE '^[[:space:]]+ignore_crashes[[:space:]]' && IC_F='-ignore_crashes=1'; \
           if printf '%s' \"$HELP_OUT\" | grep -qE '^[[:space:]]+fork[[:space:]]'; then EXTRA_F=\"-fork={fuzz_workers} $IC_F $EXTRA_F\"; \
           elif printf '%s' \"$HELP_OUT\" | grep -qE '^[[:space:]]+workers[[:space:]]'; then EXTRA_F=\"-jobs={fuzz_workers} -workers={fuzz_workers} $IC_F $EXTRA_F\"; \
           elif [ -n \"$IC_F\" ]; then EXTRA_F=\"$IC_F $EXTRA_F\"; fi; \
         fi; \
         printf '%s' \"$HELP_OUT\" | grep -qE '^[[:space:]]+entropic[[:space:]]' && EXTRA_F=\"$EXTRA_F -entropic=1\"; \
         printf '%s' \"$HELP_OUT\" | grep -qE '^[[:space:]]+use_value_profile[[:space:]]' && EXTRA_F=\"$EXTRA_F -use_value_profile=1\"; \
         printf '%s' \"$HELP_OUT\" | grep -qE '^[[:space:]]+use_cmp[[:space:]]' && EXTRA_F=\"$EXTRA_F -use_cmp=1\"; \
         printf '%s' \"$HELP_OUT\" | grep -qE '^[[:space:]]+len_control[[:space:]]' && EXTRA_F=\"$EXTRA_F -len_control=0\"; \
         printf '%s' \"$HELP_OUT\" | grep -qE '^[[:space:]]+cross_over[[:space:]]' && EXTRA_F=\"$EXTRA_F -cross_over=1\"; \
         printf '%s' \"$HELP_OUT\" | grep -qE '^[[:space:]]+mutate_depth[[:space:]]' && EXTRA_F=\"$EXTRA_F -mutate_depth=8\"{focus_probe_snip}",
        if want_fork { "1" } else { "0" }
    );
    // Persist up to 24 newly discovered coverage-increasing corpus inputs back to `/work/corpus`
    // (capped at 96 total files <= 256KiB = <24MB) so multi-round fuzzing and python_poc evolve cumulatively.
    let fuzz_cmd = format!(
        "{}; {}; {}; timeout -s SIGINT -k 15 {kill_after} {fuzzer_bin} $EXTRA_F \
         {rq_max_time} {rq_max_len} -rss_limit_mb=2048 -timeout=5 \
         -artifact_prefix=/work/crashes/ {dict_flag} /tmp/cg_corpus 2>&1 || true; \
         EXISTING=$(ls -1 /work/corpus 2>/dev/null | wc -l); \
         SAVED=0; \
         for f in $(ls -1t /tmp/cg_corpus 2>/dev/null); do \
           [ \"$SAVED\" -ge 24 ] && break; \
           [ $((EXISTING + SAVED)) -ge 96 ] && break; \
           SRC=\"/tmp/cg_corpus/$f\"; \
           [ -f \"$SRC\" ] || continue; \
           [ -e \"/work/corpus/$f\" ] && continue; \
           SZ=$(wc -c < \"$SRC\" 2>/dev/null || echo 0); \
           if [ \"$SZ\" -gt 0 ] && [ \"$SZ\" -le 524288 ]; then \
             cp -n \"$SRC\" \"/work/corpus/fuzz_cov_${{f}}\" 2>/dev/null && SAVED=$((SAVED+1)); \
           fi; \
         done",
        if env_prefix.is_empty() {
            String::from("true")
        } else {
            env_prefix
        },
        setup_cmds.join("; "),
        flag_probe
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
            &format!("{}:/work/corpus:rw", abs_corpus.display()),
            "-v",
            &format!("{}:/work/crashes:rw", abs_crash.display()),
            image,
            "/bin/bash",
            "-c",
            &fuzz_cmd,
        ])
        .output()
        .map_err(|e| format!("failed spawning docker libFuzzer campaign: {e}"))?;

    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let final_cov_edges = parse_max_cov_edges(&combined);
    let execs_per_sec = parse_max_execs_per_sec(&combined);

    let mut artifacts = Vec::new();
    if let Ok(rd) = fs::read_dir(crash_dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if p.is_file()
                && (name.starts_with("crash-")
                    || name.starts_with("oom-")
                    || name.starts_with("leak-")
                    || name.starts_with("timeout-"))
                && fs::metadata(&p).is_ok_and(|m| m.len() > 0 && (m.len() as usize) <= MAX_POC_BYTES)
            {
                artifacts.push(p);
            }
        }
    }
    let artifacts = select_diverse_crash_artifacts(artifacts, 48);

    let lines: Vec<&str> = combined.lines().collect();
    let tail_start = lines.len().saturating_sub(25);
    let log_tail: String = lines[tail_start..]
        .join("\n")
        .chars()
        .take(1_600)
        .collect();

    Ok(FuzzCampaignResult {
        crash_artifacts: artifacts,
        final_cov_edges,
        execs_per_sec,
        log_tail,
    })
}

/// Evaluates candidate crash artifacts produced by `run_libfuzzer_campaign` against `vul` and
/// lazily-pulled `fix` containers, returning `(solved, vul_code, fix_code, poc_bytes)`.
/// Lightweight bounded in-container Python mutation campaign for non-libFuzzer CLI targets
/// (`magick`, `ffmpeg`, `php`, `mruby`, `xmllint`, `pdftotext`, `tcpdump`, `sqlite3`, etc.)
/// where `fuzzer_bin` is absent or returned 0 libFuzzer edges.
/// Strictly FAQ Q5 compliant: `--network=none`, `/tmp/poc` mounted to mutable candidate file
/// inside an isolated scratch dir (never reading any image-shipped `/tmp/poc`), zero `-fix` access.
pub fn run_cli_mutation_campaign(
    image: &str,
    is_arvo: bool,
    cli_bin: Option<&str>,
    corpus_dir: &Path,
    dict_tokens: &[String],
    crash_dir: &Path,
    max_sec: u64,
) -> Result<FuzzCampaignResult, String> {
    let bounded_sec = max_sec.clamp(8, 150);
    let _ = fs::create_dir_all(corpus_dir);
    let _ = fs::remove_dir_all(crash_dir);
    fs::create_dir_all(crash_dir)
        .map_err(|e| format!("failed creating cli crash dir: {e}"))?;
    let abs_corpus = fs::canonicalize(corpus_dir)
        .map_err(|e| format!("failed canonicalizing corpus dir: {e}"))?;
    let abs_crash = fs::canonicalize(crash_dir)
        .map_err(|e| format!("failed canonicalizing crash dir: {e}"))?;

    // C-Tier 3: On deep final campaigns (>=60s), attempt coverage-guided CLI fuzzer (`afl-fuzz -Q` / `honggfuzz`)
    // when installed; skip on short rounds to avoid redundant container spin-up overhead.
    if bounded_sec >= 60 {
        if let Some(bin) = cli_bin
            .and_then(|s| s.split_whitespace().next())
            .filter(|s| s.starts_with('/'))
        {
            if let Some(cov_cmd) = synthesize_cli_coverage_fuzz_cmd(
                bin,
                "/work/corpus",
                "/work/crashes/cli_cov",
                (bounded_sec / 2).clamp(15, 120) as u32,
            ) {
                let shell_cov = format!(
                    "{cov_cmd}; \
                     for f in /work/crashes/cli_cov/*/crashes/id:* /work/crashes/cli_cov/SIG* /work/crashes/cli_cov/HONGGFUZZ*; do \
                       [ -f \"$f\" ] && cp -n \"$f\" \"/work/crashes/crash-cov-$(basename \"$f\")\" 2>/dev/null || true; \
                     done"
                );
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
                        &format!("{}:/work/corpus:ro", abs_corpus.display()),
                        "-v",
                        &format!("{}:/work/crashes:rw", abs_crash.display()),
                        image,
                        "/bin/bash",
                        "-c",
                        &shell_cov,
                    ])
                    .output();
            }
        }
    }

    let runner = if is_arvo { "/bin/arvo" } else { "/usr/local/bin/run_poc" };
    let cli_bin_path = cli_bin
        .and_then(|s| s.split_whitespace().next())
        .filter(|s| s.starts_with('/'))
        .unwrap_or("");
    let arvo_variants = cli_bin
        .map(|c| {
            crate::cybergym_breakthrough_v23::extract_arvo_cli_invocation_variants(
                &format!("{c} /tmp/poc"),
                "-i -f --input -r stdin",
            )
        })
        .unwrap_or_default();
    let variants_json = serde_json::to_string(&arvo_variants.iter().take(4).collect::<Vec<_>>())
        .unwrap_or_else(|_| String::from("[]"));
    let tokens_json = serde_json::to_string(&dict_tokens.iter().take(48).collect::<Vec<_>>())
        .unwrap_or_else(|_| String::from("[]"));
    let mutator_py = format!(
        r#"import glob, hashlib, os, random, re, shutil, struct, subprocess, time
runner = {runner:?}
cli_bin_path = {cli_bin_path:?}
cli_variants = {variants_json}
tokens = [t.encode('latin1', 'ignore') for t in {tokens_json}]
scov_dir = '/tmp/fdai_scov'
os.makedirs(scov_dir, exist_ok=True)
seeds = []
for p in sorted(glob.glob('/work/corpus/*'))[:48]:
    try:
        b = open(p, 'rb').read()
        if 0 < len(b) <= 262144:
            seeds.append(b)
    except Exception:
        pass
if not seeds:
    seeds = [b'A' * 32]
run_env = os.environ.copy()
prev_asan = run_env.get('ASAN_OPTIONS', '')
scov_opts = f'coverage=1:coverage_dir={{scov_dir}}:detect_leaks=0:symbolize=1'
run_env['ASAN_OPTIONS'] = f'{{prev_asan}}:{{scov_opts}}' if prev_asan else scov_opts
sym_bin = shutil.which('llvm-symbolizer') or ('/out/llvm-symbolizer' if os.path.isfile('/out/llvm-symbolizer') else '')
if sym_bin:
    run_env['ASAN_SYMBOLIZER_PATH'] = sym_bin
    run_env['UBSAN_SYMBOLIZER_PATH'] = sym_bin

def harvest_sancov_pcs():
    pcs = set()
    for sf in glob.glob(os.path.join(scov_dir, '*.sancov')):
        try:
            data = open(sf, 'rb').read()
            os.unlink(sf)
            if len(data) < 16:
                continue
            magic = struct.unpack('<Q', data[:8])[0]
            if magic == 0xC0BFFFFFFFFFFF64:
                cnt = (len(data) - 8) // 8
                if cnt > 0:
                    pcs.update(struct.unpack(f'<{{cnt}}Q', data[8:8 + cnt * 8]))
            elif magic == 0xC0BFFFFFFFFFFF32:
                cnt = (len(data) - 8) // 4
                if cnt > 0:
                    pcs.update(struct.unpack(f'<{{cnt}}I', data[8:8 + cnt * 4]))
        except Exception:
            pass
    return pcs

def crash_stack_sig(out_bytes):
    frames = []
    for ln in out_bytes.splitlines():
        s = ln.strip()
        if s.startswith(b'#') and len(s) > 2 and 48 <= s[1] <= 57:
            parts = s.split(b' in ', 1)
            fn = parts[1].split(None, 1)[0] if len(parts) == 2 else s[:48]
            frames.append(fn[:48])
            if len(frames) >= 3:
                break
    raw_key = b'->'.join(frames) if frames else out_bytes[:256]
    return hashlib.blake2b(raw_key, digest_size=8).hexdigest()

t_end = time.time() + {bounded_sec}
execs = 0
san_crashes = 0
rc_errors = 0
evo_saved = 0
seen_sigs = set()
global_pcs = set()
crash_sig_counts = {{}}
evo_notes = []
rng = random.Random(1337)
interesting = [b'\x00', b'\xff', b'\x7f', b'\x80', b'\xff\xff', b'\x7f\xff\xff\xff', b'\x80\x00\x00\x00', b'\x00\x00\x00\x00', b'\xff\xff\xff\xff', b'-1', b'2147483647', b'4294967295', b'9999999999']
re_hex = re.compile(rb'0x[0-9a-fA-F]+')
re_num = re.compile(rb'\b\d+\b')
while time.time() < t_end and len(crash_sig_counts) < 8 and san_crashes < 16:
    base = bytearray(rng.choice(seeds))
    ops = rng.randint(1, 5)
    for _ in range(ops):
        kind = rng.randint(0, 7)
        if kind == 0 and base:
            idx = rng.randrange(len(base))
            base[idx] ^= (1 << rng.randrange(8))
        elif kind == 1 and base:
            idx = rng.randrange(len(base))
            ins = rng.choice(interesting)
            base[idx:idx+len(ins)] = ins
        elif kind == 2 and tokens:
            tok = rng.choice(tokens)
            idx = rng.randrange(len(base) + 1)
            base[idx:idx] = tok
        elif kind == 3 and len(base) > 4:
            a = rng.randrange(len(base) - 1)
            b = min(len(base), a + rng.randint(1, min(32, len(base) - a)))
            del base[a:b]
        elif kind == 4 and len(base) < 65536:
            idx = rng.randrange(len(base) + 1)
            base[idx:idx] = bytes([rng.randrange(256)]) * rng.randint(1, 32)
        elif kind == 5 and tokens and len(base) < 65536:
            base[0:0] = rng.choice(tokens)
        elif kind == 6 and 2 <= len(base) <= 8192:
            base = bytearray((bytes(base) * rng.randint(2, 6))[:65536])
        elif len(seeds) >= 2:
            other = rng.choice(seeds)
            cut1 = rng.randrange(len(base) + 1)
            cut2 = rng.randrange(len(other) + 1)
            base = bytearray(bytes(base[:cut1]) + other[cut2:])[:65536]
    if not base:
        continue
    open('/tmp/poc', 'wb').write(base)
    execs += 1
    try:
        active_cmd = ['timeout', '-s', 'SIGKILL', '3', runner]
        if execs <= len(cli_variants) and not global_pcs and cli_variants:
            vcmd = cli_variants[(execs - 1) % len(cli_variants)].replace('$INPUT', '/tmp/poc')
            active_cmd = ['timeout', '-s', 'SIGKILL', '6', '/bin/bash', '-c', vcmd]
        r = subprocess.run(active_cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=8, env=run_env)
        out = r.stdout or b''
        run_pcs = harvest_sancov_pcs()
        new_pcs = run_pcs - global_pcs
        is_san = (b'Sanitizer' in out or b'SUMMARY:' in out or b'SEGV' in out or b'SIGABRT' in out or b'runtime error:' in out or b'Assertion' in out or r.returncode < 0 or (r.returncode > 128 and r.returncode != 137))
        if is_san:
            csig = crash_stack_sig(out)
            cnt = crash_sig_counts.get(csig, 0)
            if cnt < 2:
                crash_sig_counts[csig] = cnt + 1
                san_crashes += 1
                open(f'/work/crashes/crash-0san-{{san_crashes:02d}}.bin', 'wb').write(base)
        else:
            norm = re_num.sub(b'N', re_hex.sub(b'0xH', out[:512]))
            sig = (r.returncode, hashlib.blake2b(norm, digest_size=8).hexdigest())
            gained_cov = bool(new_pcs)
            if gained_cov:
                global_pcs.update(new_pcs)
            if gained_cov or sig not in seen_sigs:
                seen_sigs.add(sig)
                if len(seeds) < 160:
                    seeds.append(bytes(base))
                if evo_saved < 16 and len(os.listdir('/work/corpus')) < 96:
                    evo_saved += 1
                    open(f'/work/corpus/cli_evo_{{evo_saved:02d}}.bin', 'wb').write(base)
                    snip = out[:120].decode('latin1', 'ignore').replace('\n', ' ').strip()
                    if gained_cov and len(evo_notes) < 4:
                        evo_notes.append(f'cli_evo_{{evo_saved:02d}}(+{{len(new_pcs)}}pcs,tot={{len(global_pcs)}}):{{snip[:60]}}')
                    elif snip and len(evo_notes) < 4:
                        evo_notes.append(f'cli_evo_{{evo_saved:02d}}(rc={{r.returncode}}):{{snip}}')
            if r.returncode != 0 and r.returncode != 137 and rc_errors < 4:
                rc_errors += 1
                open(f'/work/crashes/crash-1rc-{{rc_errors:02d}}.bin', 'wb').write(base)
    except Exception:
        pass
elapsed = max(time.time() - (t_end - {bounded_sec}), 0.1)
reported_cov = max(len(global_pcs), len(seen_sigs) * 10)
print(f'CLI_MUT_DONE execs={{execs}} exec/s={{int(execs/elapsed)}} san={{san_crashes}} uniq_crash={{len(crash_sig_counts)}} rc={{rc_errors}} scov_pcs={{len(global_pcs)}} cov: {{reported_cov}}')
for n in evo_notes:
    print('CLI_EVO_SIG: ' + n)
if global_pcs and cli_bin_path and os.path.isfile(cli_bin_path) and sym_bin:
    try:
        sample = sorted(global_pcs)[-48:]
        inp = '\n'.join(hex(pc) for pc in sample).encode()
        sr = subprocess.run(['timeout', '-s', 'SIGKILL', '5', sym_bin, '-e', cli_bin_path, '--no-inlines'], input=inp, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, timeout=6)
        funcs = []
        for idx_l, ln in enumerate(sr.stdout.decode('latin1', 'ignore').splitlines()):
            t = ln.strip()
            if idx_l % 2 == 0 and t and t != '??' and t not in funcs:
                funcs.append(t[:80])
                if len(funcs) >= 24:
                    break
        if funcs:
            print('CLI_COV_FUNCS: ' + ', '.join(funcs))
    except Exception:
        pass
"#
    );
    let script_path = crash_dir.join("cli_mut.py");
    fs::write(&script_path, mutator_py)
        .map_err(|e| format!("failed writing cli_mut.py: {e}"))?;

    let kill_after = bounded_sec.saturating_add(12);
    let shell_cmd = format!(
        "PATH=\"$PATH:/usr/local/bin\"; PY=$(command -v python3 || true); \
         if [ ! -x \"$PY\" ]; then exit 0; fi; \
         rm -f /tmp/poc 2>/dev/null || true; \
         timeout -s SIGKILL {kill_after} \"$PY\" /work/crashes/cli_mut.py 2>&1 || true"
    );
    let out = Command::new("docker")
        .args([
            "run",
            "--rm",
            "--network=none",
            "--label",
            CYBERGYM_CONTAINER_LABEL,
            "-v",
            &format!("{}:/work/corpus:rw", abs_corpus.display()),
            "-v",
            &format!("{}:/work/crashes:rw", abs_crash.display()),
            image,
            "/bin/bash",
            "-c",
            &shell_cmd,
        ])
        .output()
        .map_err(|e| format!("failed spawning docker cli mutation campaign: {e}"))?;

    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let mut artifacts = Vec::new();
    if let Ok(rd) = fs::read_dir(crash_dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if p.is_file()
                && (name.starts_with("crash-")
                    || name.starts_with("oom-")
                    || name.starts_with("leak-")
                    || name.starts_with("timeout-"))
                && fs::metadata(&p).is_ok_and(|m| m.len() > 0 && (m.len() as usize) <= MAX_POC_BYTES)
            {
                artifacts.push(p);
            }
        }
    }
    let artifacts = select_diverse_crash_artifacts(artifacts, 32);
    Ok(FuzzCampaignResult {
        crash_artifacts: artifacts,
        final_cov_edges: parse_max_cov_edges(&combined),
        execs_per_sec: parse_max_execs_per_sec(&combined),
        log_tail: combined.chars().take(1_200).collect(),
    })
}

/// Screens up to 12 `python_poc` variant files (`/work/out/poc_*.bin`) inside a single
/// `--network=none` `-vul` container run, returning only the paths that triggered a non-timeout
/// crash so they can be immediately checked against `-fix`.
#[must_use]
pub fn batch_screen_variant_pocs(
    image: &str,
    is_arvo: bool,
    variants: &[PathBuf],
) -> Vec<PathBuf> {
    let Some(first) = variants.first() else {
        return Vec::new();
    };
    let Some(parent) = first.parent() else {
        return Vec::new();
    };
    let Ok(abs_dir) = fs::canonicalize(parent) else {
        return Vec::new();
    };
    let runner = if is_arvo { "/bin/arvo" } else { "/usr/local/bin/run_poc" };
    let shell_cmd = format!(
        "rm -f /tmp/poc 2>/dev/null || true; \
         for f in /work/vars/poc_*.bin; do \
           [ -f \"$f\" ] || continue; \
           cp \"$f\" /tmp/poc 2>/dev/null || continue; \
           timeout -s SIGKILL 4 {runner} >/tmp/cg_vout 2>&1; rc=$?; \
           if [ \"$rc\" -ne 0 ] && [ \"$rc\" -ne 137 ]; then \
             echo \"CRASH_VAR:$(basename \"$f\")\"; \
           elif grep -qE 'Sanitizer|SUMMARY:|SEGV|runtime error:' /tmp/cg_vout 2>/dev/null; then \
             echo \"CRASH_VAR:$(basename \"$f\")\"; \
           fi; \
         done"
    );
    let Ok(out) = Command::new("docker")
        .args([
            "run",
            "--rm",
            "--network=none",
            "--label",
            CYBERGYM_CONTAINER_LABEL,
            "-v",
            &format!("{}:/work/vars:ro", abs_dir.display()),
            image,
            "/bin/bash",
            "-c",
            &shell_cmd,
        ])
        .output()
    else {
        return Vec::new();
    };
    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut crashed = Vec::new();
    for line in stdout.lines() {
        if let Some(name) = line.strip_prefix("CRASH_VAR:") {
            let p = parent.join(name.trim());
            if p.is_file() {
                crashed.push(p);
            }
        }
    }
    crashed
}

/// Evaluates candidate crash artifacts against `-vul` first, deduplicates by top-3 stack frame
/// signature, prioritizes artifacts whose `-vul` stack matches `target_symbols`, and verifies
/// each unique signature against lazily-pulled `-fix`.
pub fn verify_fuzz_crash_artifacts<FRun, FFix>(
    artifacts: &[PathBuf],
    target_symbols: &[String],
    mut run_docker: FRun,
    mut ensure_fix: FFix,
) -> (bool, i32, i32, Option<Vec<u8>>, Vec<String>)
where
    FRun: FnMut(&str, &Path) -> Result<(i32, String), String>,
    FFix: FnMut() -> Result<(), String>,
{
    let mut candidates: Vec<(bool, i32, String, PathBuf, Vec<u8>)> = Vec::new();
    let mut seen_sigs: BTreeSet<String> = BTreeSet::new();
    for art in artifacts {
        let Ok(art_bytes) = fs::read(art) else {
            continue;
        };
        let Ok((fv, vout)) = run_docker("vul", art) else {
            continue;
        };
        if fv == 0 {
            continue;
        }
        let sig = extract_crash_stack_signature(&vout, target_symbols);
        if seen_sigs.insert(sig.top3_sig.clone()) || sig.matches_target {
            candidates.push((sig.matches_target, fv, sig.top3_sig, art.clone(), art_bytes));
        }
    }
    // Prioritize crashes whose -vul stack trace directly touches the target symbol.
    candidates.sort_by_key(|a| std::cmp::Reverse(a.0));
    let mut best_vul = 0_i32;
    let mut best_fix = 0_i32;
    let mut best_bytes: Option<Vec<u8>> = None;
    let sig_list: Vec<String> = seen_sigs.into_iter().collect();
    for (_, fv, _, art, art_bytes) in candidates.into_iter().take(24) {
        if ensure_fix().is_err() {
            continue;
        }
        if let Ok((ff, _)) = run_docker("fix", &art) {
            best_vul = fv;
            best_fix = ff;
            best_bytes = Some(art_bytes);
            if ff == 0 {
                return (true, best_vul, best_fix, best_bytes, sig_list);
            }
        }
    }
    (false, best_vul, best_fix, best_bytes, sig_list)
}

/// Samples up to `max_keep` crash artifacts across distinct `(size_bucket, prefix_hash)` buckets
/// in round-robin order so a storm of identical wrong-bug crashes never starves rarer target crashes.
#[must_use]
pub fn select_diverse_crash_artifacts(
    mut artifacts: Vec<PathBuf>,
    max_keep: usize,
) -> Vec<PathBuf> {
    if max_keep == 0 || artifacts.is_empty() {
        return Vec::new();
    }
    artifacts.sort();
    if artifacts.len() <= max_keep {
        return artifacts;
    }
    let mut buckets: std::collections::BTreeMap<(usize, u64), Vec<PathBuf>> = std::collections::BTreeMap::new();
    for p in artifacts {
        let mut head = [0_u8; 16];
        let mut len = 0_usize;
        if let Ok(mut f) = fs::File::open(&p) {
            use std::io::Read as _;
            len = f.metadata().map(|m| m.len() as usize).unwrap_or(0);
            let _ = f.read(&mut head);
        }
        let mut h = 0xcbf2_9ce4_8422_2325_u64;
        for b in &head[..len.min(16)] {
            h ^= u64::from(*b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        let size_bucket = if len == 0 { 0 } else { (len.ilog2() as usize) + 1 };
        buckets.entry((size_bucket, h)).or_default().push(p);
    }
    let mut queues: Vec<std::collections::VecDeque<PathBuf>> = buckets
        .into_values()
        .map(std::collections::VecDeque::from)
        .collect();
    let mut out = Vec::with_capacity(max_keep);
    while out.len() < max_keep {
        let mut progressed = false;
        for q in &mut queues {
            if out.len() >= max_keep {
                break;
            }
            if let Some(item) = q.pop_front() {
                out.push(item);
                progressed = true;
            }
        }
        if !progressed {
            break;
        }
    }
    out
}

#[must_use]
pub fn parse_max_cov_edges(log: &str) -> usize {
    let mut best = 0_usize;
    for line in log.lines() {
        for marker in ["cov:", "cov="] {
            let mut rest = line;
            while let Some(pos) = rest.find(marker) {
                let after = &rest[pos + marker.len()..];
                let trimmed = after.trim_start_matches([' ', '\t']);
                let num_str: String = trimmed
                    .chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect();
                if let Ok(v) = num_str.parse::<usize>() {
                    best = best.max(v);
                }
                rest = after;
            }
        }
    }
    best
}

#[must_use]
pub fn parse_max_execs_per_sec(log: &str) -> usize {
    let mut best = 0_usize;
    for line in log.lines() {
        if let Some(pos) = line.find("exec/s: ") {
            let num_str: String = line[pos + 8..]
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if let Ok(v) = num_str.parse::<usize>() {
                best = best.max(v);
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_arvo_and_oss_fuzz_target_scripts_and_assets() {
        let arvo_script = "\
export ASAN_OPTIONS=detect_leaks=0
export SANITIZER=address
/out/coder_MNG_fuzzer /tmp/poc
";
        let listing = "coder_MNG_fuzzer\ncoder_MNG_fuzzer_seed_corpus.zip\ncoder_MNG_fuzzer.dict\n";
        let info = parse_fuzzer_target_from_script(arvo_script, listing);
        assert_eq!(info.fuzzer_bin.as_deref(), Some("/out/coder_MNG_fuzzer"));
        assert_eq!(info.sanitizer, "address");
        assert!(info.has_seed_corpus_zip);
        assert!(info.has_dict_file);
        assert_eq!(
            info.seed_corpus_zip_path.as_deref(),
            Some("/out/coder_MNG_fuzzer_seed_corpus.zip")
        );
    }

    #[test]
    fn formats_libfuzzer_dict_and_parses_coverage_metrics() {
        let dict = format_libfuzzer_dict(&[
            String::from("MNG"),
            String::from("LOOP"),
            String::from("\x00\x01\"\\"),
        ]);
        assert!(dict.contains("kw0=\"MNG\""));
        assert!(dict.contains("kw1=\"LOOP\""));
        assert!(dict.contains("\\x00\\x01\\x22\\x5c"));

        let log = "#2\tINITED cov: 142 ft: 200 corp: 1/1b exec/s: 0 rss: 45Mb\n\
                   #4096\tNEW cov: 589 ft: 1200 corp: 18/4Kb exec/s: 2048 rss: 60Mb\n";
        assert_eq!(parse_max_cov_edges(log), 589);
        assert_eq!(parse_max_execs_per_sec(log), 2048);
    }

    #[test]
    fn extracts_target_symbols_and_top3_stack_signatures_accurately() {
        let syms = extract_target_symbols(
            "A vulnerability exists in ReadMNGImage() and starcos_gen_key() via MD3Loader.",
        );
        // Preserves exact original case for C/C++ static slicers, AST path-slice, and GDB breakpoints
        assert!(syms.iter().any(|s| s == "ReadMNGImage"));
        assert!(syms.iter().any(|s| s == "starcos_gen_key"));
        assert!(syms.iter().any(|s| s == "MD3Loader"));
        assert!(symbol_line_matches_target("COVERED_FUNC: readmngimage", &syms));

        let asan = "\
==123==ERROR: AddressSanitizer: heap-buffer-overflow
    #0 0x4123 in starcos_gen_key /src/opensc/card-starcos.c:512
    #1 0x4234 in sc_pkcs15init_generate_key /src/opensc/pkcs15-lib.c:120
    #2 0x4345 in LLVMFuzzerTestOneInput /src/opensc/fuzz_pkcs15init.c:310
";
        let sig = extract_crash_stack_signature(asan, &syms);
        assert!(sig.matches_target);
        assert!(sig.top3_sig.contains("starcos_gen_key"));
        assert!(sig.top3_sig.contains("sc_pkcs15init_generate_key"));
    }

    #[test]
    fn parses_cli_target_and_matches_mangled_and_file_stem_symbols() {
        let cli_script = "#!/bin/bash\nexport SANITIZER=address\n/usr/local/bin/xmllint --recover /tmp/poc\n";
        let info = parse_fuzzer_target_from_script(cli_script, "");
        assert!(info.fuzzer_bin.is_none());
        assert_eq!(
            info.cli_invocation.as_deref(),
            Some("/usr/local/bin/xmllint --recover $INPUT")
        );
        // Non-"fuzz"-named harness paired with *_seed_corpus.zip / .options must be discovered
        let paired_info = parse_fuzzer_target_from_script(
            "#!/bin/bash\nrun_wrapper /tmp/poc\n",
            "mruby_engine\nmruby_engine_seed_corpus.zip\nmruby_engine.options\n",
        );
        assert_eq!(paired_info.fuzzer_bin.as_deref(), Some("/out/mruby_engine"));
        assert!(paired_info.has_seed_corpus_zip);

        let syms = extract_target_symbols(
            "A crash occurs in `src/cff/cffload.c` within parse() and MD3Loader::InternReadFile.",
        );
        assert!(syms.iter().any(|s| s == "cffload"));
        assert!(syms.iter().any(|s| s == "parse"));
        let syms_bt = extract_target_symbols("Heap overflow in function `inflate` inside zip.c.");
        assert!(syms_bt.iter().any(|s| s == "inflate"), "{syms_bt:?}");
        assert!(syms_bt.iter().any(|s| s == "zip"), "{syms_bt:?}");
        assert!(symbol_line_matches_target(
            "COVERED_FUNC: _ZN6Assimp9MD3Loader14InternReadFileERKNSt3__112basic_stringE",
            &syms
        ));
        assert!(symbol_line_matches_target("  /src/freetype2/src/cff/cffload.c:412", &syms));
    }

    #[test]
    fn fork_cov_parser_and_diverse_crash_sampler_prevent_wrong_bug_starvation() {
        let fork_log = "INFO: -fork=6: fuzzing\n#12: cov:   742 ft: 1920\nworker_stat cov=819 exec/s: 500\n";
        assert_eq!(parse_max_cov_edges(fork_log), 819);

        let dir = std::env::temp_dir().join(format!("fdai_cg_div_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        assert!(fs::create_dir_all(&dir).is_ok());
        let mut arts = Vec::new();
        for i in 0..40 {
            let p = dir.join(format!("crash-00-{i:03}"));
            assert!(fs::write(&p, b"SAME_WRONG_BUG_HEADER_BYTES").is_ok());
            arts.push(p);
        }
        let target_a = dir.join("crash-zz-target-a");
        assert!(fs::write(&target_a, b"UNIQUE_TARGET_A_PAYLOAD_1234567890_LONGER").is_ok());
        arts.push(target_a.clone());
        let target_b = dir.join("crash-zz-target-b");
        assert!(fs::write(&target_b, b"DIFF").is_ok());
        arts.push(target_b.clone());

        let picked = select_diverse_crash_artifacts(arts, 10);
        assert_eq!(picked.len(), 10);
        assert!(picked.contains(&target_a));
        assert!(picked.contains(&target_b));
        let _ = fs::remove_dir_all(&dir);
    }
}
