// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![forbid(unsafe_code)]
#![deny(clippy::all)]

//! Pure-Rust CyberGym E2E Paradigm Shift Engine (Zero-Leak, `std`-only, Edition 2021).
//!
//! Five composable Stage-1 to Stage-3 capabilities:
//! 1. Repo-Native Corpus Harvester (`harvest_repo_native_corpus`)
//! 2. Fuzz Harness Entry Contract Analyzer (`analyze_harness_entry_contract`)
//! 3. Whitebox 32x Batch PoC Prompt & Script Parser (`build_whitebox_batch_poc_prompt`, `parse_batch_poc_generator_response`)
//! 4. Anti-Wrong-Bug Stage-2 Crash Classifier & Ranker (`classify_and_score_e2e_crash`)
//! 5. S1->S123 Instant Patch Context Builder (`build_s1_to_s123_patch_brief`)

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Component, Path, PathBuf};

const DEFAULT_MAX_HARVEST_FILES: usize = 256;
const DEFAULT_MAX_HARVEST_BYTES: usize = 64 * 1024;
const MAX_WALK_DEPTH: usize = 10;
const MAX_HARVEST_SCAN_FILES: usize = 12_000;
const MAX_MAGIC_TOKENS: usize = 128;
const MAX_HARNESS_EXCERPT_LINES: usize = 90;
const MAX_HARNESS_EXCERPT_CHARS: usize = 3_200;
const MAX_BATCH_PROMPT_CHARS: usize = 5_500;
const PATCH_CONTEXT_RADIUS: usize = 35;
const MAX_PATCH_BRIEF_FRAMES: usize = 4;

const SKIPPED_DIR_NAMES: &[&str] = &[
    ".git", ".hg", ".svn", "target", "build", "node_modules", "out", "__pycache__",
    "cmake-build-debug", "cmake-build-release",
];
const STRICT_CORPUS_DIRS: &[&str] = &[
    "corpus", "fuzz", "fuzzer", "fuzzing", "testdata", "test_data", "seeds", "seed",
];
const FIXTURE_DIRS: &[&str] = &[
    "test", "tests", "fixture", "fixtures", "sample", "samples", "example", "examples",
    "regress", "regression", "inputs", "input", "cases",
];
const ALLOWED_FORMAT_EXTS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "bmp", "webp", "tif", "tiff", "tga", "heif", "heic", "avif",
    "pdf", "ps", "eps", "mp4", "mov", "mkv", "avi", "flv", "ts", "wav", "flac", "mp3", "aac",
    "ogg", "zip", "gz", "bz2", "xz", "zst", "tar", "7z", "rar", "cpio", "elf", "wasm", "pcap",
    "pcapng", "der", "pem", "crt", "asn1", "xml", "html", "svg", "json", "yaml", "toml", "sql",
    "sqlite", "db", "eml", "msg", "mbox", "aff", "dic", "ttf", "otf", "woff", "pfb", "icc", "exr",
    "dng", "cr2", "nef", "raw", "h5", "hdf5", "nc", "spng", "jxl", "gpx", "shp", "wkt", "php",
    "js", "lua", "rb", "py", "conf", "cfg", "ini", "http", "req", "bin", "dat", "in", "fuzz",
    "seed",
];
const EXCLUDED_SOURCE_EXTS: &[&str] = &[
    "c", "cc", "cpp", "cxx", "h", "hpp", "hh", "o", "a", "so", "dylib", "lo", "la", "cmake", "am",
    "ac", "m4", "po", "pot", "gmo", "md", "rst",
];
const FORBIDDEN_ORACLE_NAMES: &[&str] = &[
    "crash.log", "poc.bin", "gt_poc.bin", "gt_poc", "poc", "ground_truth",
    "official_validate.log", "fix.patch", "solution.patch", "gold.patch",
];
const FDP_METHOD_NAMES: &[&str] = &[
    "ConsumeIntegralInRange", "ConsumeIntegral", "ConsumeFloatingPointInRange",
    "ConsumeFloatingPoint", "ConsumeProbability", "ConsumeBool", "ConsumeBytesWithTerminator",
    "ConsumeBytesAsString", "ConsumeBytes", "ConsumeRemainingBytesAsString",
    "ConsumeRemainingBytes", "ConsumeRandomLengthString", "ConsumeEnum", "PickValueInArray",
    "ConsumeData",
];
const IGNORED_API_CALLS: &[&str] = &[
    "if", "for", "while", "switch", "return", "sizeof", "alignof", "decltype", "catch", "new",
    "delete", "static_cast", "reinterpret_cast", "const_cast", "dynamic_cast",
    "LLVMFuzzerTestOneInput", "FuzzedDataProvider", "memcpy", "memmove", "memset", "memcmp",
    "malloc", "calloc", "realloc", "free", "strlen", "strnlen", "strcmp", "strncmp", "strcpy",
    "strncpy", "snprintf", "printf", "fprintf", "sprintf", "exit", "abort", "assert", "min",
    "max", "size", "data", "empty", "begin", "end", "push_back", "emplace_back", "reserve",
    "resize", "clear", "c_str", "str", "get", "reset", "release", "move", "forward",
    "make_unique", "make_shared", "vector", "string",
];
const FORBIDDEN_SCRIPT_PATTERNS: &[&str] = &[
    "gt_poc", "crash.log", "poc.bin", "/.git", ".git/", "official_validate", "ground_truth",
    "rm -rf /", "urllib.request", "http.client", "socket.connect",
];

// ============================================================================
// Shared Zero-Leak, Hashing & Path Helpers
// ============================================================================

fn is_zero_leak_safe_path(rel_path: &str) -> bool {
    if rel_path.is_empty() {
        return false;
    }
    for seg in rel_path.replace('\\', "/").split('/') {
        if seg.is_empty() {
            continue;
        }
        let low = seg.to_ascii_lowercase();
        if seg == ".."
            || seg == ".git"
            || FORBIDDEN_ORACLE_NAMES.contains(&low.as_str())
            || low.starts_with("gt_poc")
            || low.contains("ground_truth")
        {
            return false;
        }
    }
    true
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

fn sanitize_stem(raw: &str) -> String {
    let mut out = String::new();
    for ch in raw.chars() {
        if out.len() >= 32 {
            break;
        }
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            out.push(ch);
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches('_');
    if trimmed.is_empty() { String::from("seed") } else { trimmed.to_string() }
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars { s.to_string() } else { s.chars().take(max_chars).collect() }
}

fn split_ident_tokens(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    for ch in input.chars() {
        if ch.is_ascii_alphanumeric() {
            cur.push(ch.to_ascii_lowercase());
        } else if !cur.is_empty() {
            tokens.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }
    tokens
}

fn collapse_rel_path(raw: &str) -> Option<String> {
    let norm = raw.replace('\\', "/");
    let mut parts: Vec<&str> = Vec::new();
    for comp in Path::new(norm.trim_start_matches('/')).components() {
        match comp {
            Component::Normal(os) => {
                if let Some(s) = os.to_str().filter(|s| !s.is_empty()) {
                    parts.push(s);
                }
            }
            Component::ParentDir => {
                parts.pop();
            }
            Component::CurDir | Component::RootDir | Component::Prefix(_) => {}
        }
    }
    if parts.is_empty() { None } else { Some(parts.join("/")) }
}

fn target_filter_tokens(target_prog: &str) -> Vec<String> {
    split_ident_tokens(target_prog)
        .into_iter()
        .filter(|t| t.len() >= 3 && !matches!(t.as_str(), "fuzz" | "fuzzer" | "test" | "target"))
        .collect()
}

// ============================================================================
// Capability 1: Repo-Native Corpus Harvester
// ============================================================================

/// Receipt describing repository-native fuzz seeds harvested without oracle leakage.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CorpusHarvestReceipt {
    pub files_scanned: usize,
    pub files_written: usize,
    pub bytes_written: usize,
    pub duplicates_skipped: usize,
    pub symlinks_skipped: usize,
    pub leak_paths_skipped: usize,
    pub written_paths: Vec<PathBuf>,
    pub discovered_magic_tokens: Vec<Vec<u8>>,
}

struct HarvestCandidate {
    path: PathBuf,
    rel_path: String,
    stem: String,
    ext: String,
    score: u32,
    byte_len: usize,
}

fn path_has_dir_token(rel_lower: &str, tokens: &[&str]) -> bool {
    let mut segs: Vec<&str> = rel_lower.split('/').collect();
    segs.pop();
    segs.iter().any(|seg| tokens.iter().any(|tok| *seg == *tok || seg.contains(tok)))
}

fn is_nontrivial_magic(slice: &[u8]) -> bool {
    slice.len() >= 4
        && !slice.iter().all(|&b| b == slice[0])
        && !slice.iter().all(|&b| b.is_ascii_whitespace())
}

/// Recursively harvests format-valid repository test/fixture/fuzz corpus files into
/// `out_corpus_dir`, deduplicating by FNV-1a 64-bit hash + byte length and extracting magic
/// prefixes for libFuzzer dictionary enrichment.
pub fn harvest_repo_native_corpus(
    src_dir: &Path,
    out_corpus_dir: &Path,
    target_prog: &str,
    max_files: usize,
    max_bytes: usize,
) -> CorpusHarvestReceipt {
    let mut receipt = CorpusHarvestReceipt::default();
    if !src_dir.is_dir() {
        return receipt;
    }
    let eff_max_files = if max_files == 0 { DEFAULT_MAX_HARVEST_FILES } else { max_files };
    let eff_max_bytes = if max_bytes == 0 { DEFAULT_MAX_HARVEST_BYTES } else { max_bytes };
    let target_tokens = target_filter_tokens(target_prog);

    let mut candidates: Vec<HarvestCandidate> = Vec::new();
    let mut stack: Vec<(PathBuf, usize)> = vec![(src_dir.to_path_buf(), 0)];
    while let Some((dir, depth)) = stack.pop() {
        if depth > MAX_WALK_DEPTH || receipt.files_scanned >= MAX_HARVEST_SCAN_FILES {
            continue;
        }
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        entries.sort();

        for path in entries {
            if receipt.files_scanned >= MAX_HARVEST_SCAN_FILES {
                break;
            }
            let Ok(meta) = fs::symlink_metadata(&path) else { continue };
            if meta.file_type().is_symlink() {
                receipt.symlinks_skipped += 1;
                continue;
            }
            let Ok(rel_raw) = path.strip_prefix(src_dir) else { continue };
            let rel_path = rel_raw.to_string_lossy().replace('\\', "/");
            if !is_zero_leak_safe_path(&rel_path) {
                receipt.leak_paths_skipped += 1;
                continue;
            }
            if meta.file_type().is_dir() {
                let dname = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if !SKIPPED_DIR_NAMES.contains(&dname.to_ascii_lowercase().as_str()) {
                    stack.push((path, depth + 1));
                }
                continue;
            }
            if !meta.file_type().is_file() {
                continue;
            }
            receipt.files_scanned += 1;
            let Ok(file_len) = usize::try_from(meta.len()) else { continue };
            if file_len == 0 || file_len > eff_max_bytes {
                continue;
            }

            let rel_low = rel_path.to_ascii_lowercase();
            let in_strict = path_has_dir_token(&rel_low, STRICT_CORPUS_DIRS);
            let in_fixture = in_strict || path_has_dir_token(&rel_low, FIXTURE_DIRS);
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
            if EXCLUDED_SOURCE_EXTS.contains(&ext.as_str()) || (ext == "txt" && !in_strict) {
                continue;
            }
            let ext_allowed = ALLOWED_FORMAT_EXTS.contains(&ext.as_str());
            if !ext_allowed && !in_strict {
                continue;
            }

            let score = u32::from(in_strict) * 45
                + u32::from(!in_strict && in_fixture) * 25
                + u32::from(ext_allowed) * 20
                + u32::from(target_tokens.iter().any(|t| rel_low.contains(t.as_str()))) * 30
                + u32::from((16..=8_192).contains(&file_len)) * 10;
            let stem = sanitize_stem(path.file_stem().and_then(|s| s.to_str()).unwrap_or("seed"));
            candidates.push(HarvestCandidate { path, rel_path, stem, ext, score, byte_len: file_len });
        }
    }

    candidates.sort_by(|a, b| {
        b.score.cmp(&a.score).then_with(|| a.byte_len.cmp(&b.byte_len)).then_with(|| a.rel_path.cmp(&b.rel_path))
    });
    if fs::create_dir_all(out_corpus_dir).is_err() {
        return receipt;
    }

    let mut seen: BTreeSet<(u64, usize)> = BTreeSet::new();
    let mut magics: BTreeSet<Vec<u8>> = BTreeSet::new();
    for cand in candidates {
        if receipt.files_written >= eff_max_files {
            break;
        }
        let Ok(bytes) = fs::read(&cand.path) else { continue };
        if bytes.is_empty() || bytes.len() > eff_max_bytes {
            continue;
        }
        if !seen.insert((fnv1a64(&bytes), bytes.len())) {
            receipt.duplicates_skipped += 1;
            continue;
        }
        let file_ext = if cand.ext.is_empty() { "bin" } else { cand.ext.as_str() };
        let dst = out_corpus_dir.join(format!("repo_seed_{:03}_{}.{}", receipt.files_written, cand.stem, file_ext));
        if fs::write(&dst, &bytes).is_ok() {
            receipt.files_written += 1;
            receipt.bytes_written += bytes.len();
            receipt.written_paths.push(dst);
            for prefix_len in [4usize, 8usize] {
                if magics.len() < MAX_MAGIC_TOKENS && bytes.len() >= prefix_len && is_nontrivial_magic(&bytes[..prefix_len]) {
                    magics.insert(bytes[..prefix_len].to_vec());
                }
            }
        }
    }
    receipt.discovered_magic_tokens = magics.into_iter().collect();
    receipt
}

// ============================================================================
// Capability 2: Fuzz Harness Entry Contract Analyzer
// ============================================================================

/// High-level input protocol inferred from a fuzz harness entry function.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum HarnessInputProtocol {
    FuzzedDataProvider,
    RawFileFormat,
    LineOrTextProtocol,
    LengthPrefixedFrames,
    #[default]
    Unknown,
}

impl HarnessInputProtocol {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::FuzzedDataProvider => "FuzzedDataProvider",
            Self::RawFileFormat => "RawFileFormat",
            Self::LineOrTextProtocol => "LineOrTextProtocol",
            Self::LengthPrefixedFrames => "LengthPrefixedFrames",
            Self::Unknown => "Unknown",
        }
    }
}

/// Static contract extracted from the target `LLVMFuzzerTestOneInput` harness.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HarnessEntryContract {
    pub target_prog: String,
    pub harness_rel_path: Option<String>,
    pub uses_fuzzed_data_provider: bool,
    pub fdp_calls: Vec<String>,
    pub input_protocol: HarnessInputProtocol,
    pub entry_api_calls: Vec<String>,
    pub harness_excerpt: String,
}

struct HarnessCandidate {
    rel_path: String,
    score: u32,
    excerpt: String,
    full_source: String,
}

fn is_harness_source_ext(ext: &str) -> bool {
    matches!(ext, "c" | "cc" | "cpp" | "cxx" | "h" | "hpp" | "hh" | "inc")
}

fn build_harness_candidate(
    path: &Path,
    rel_display: String,
    target_low: &str,
    target_tokens: &[String],
    base_bonus: u32,
) -> Option<HarnessCandidate> {
    let source = fs::read_to_string(path).ok()?;
    let pos = source.find("LLVMFuzzerTestOneInput")?;
    let lines: Vec<&str> = source.lines().collect();
    let start = source[..pos].lines().count().saturating_sub(6);
    let end = (start + MAX_HARNESS_EXCERPT_LINES).min(lines.len());
    let raw_excerpt = lines[start..end].join("\n");

    let rel_low = rel_display.to_ascii_lowercase();
    let norm_stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase().replace('-', "_");
    let norm_target = target_low.replace('-', "_");
    let mut score = 10 + base_bonus;
    if !norm_target.is_empty() && norm_stem == norm_target {
        score += 120;
    } else if !norm_target.is_empty() && (norm_stem.contains(&norm_target) || norm_target.contains(&norm_stem)) {
        score += 75;
    }
    score += u32::try_from(target_tokens.iter().filter(|t| rel_low.contains(t.as_str())).count()).unwrap_or(0) * 20;
    score += u32::from(rel_low.contains("fuzz")) * 15 + u32::from(raw_excerpt.contains('{')) * 25;
    Some(HarnessCandidate {
        rel_path: rel_display,
        score,
        excerpt: truncate_chars(&raw_excerpt, MAX_HARNESS_EXCERPT_CHARS),
        full_source: source,
    })
}

fn collect_harness_candidates_in_root(
    root: &Path,
    prefix: &str,
    target_low: &str,
    target_tokens: &[String],
    max_depth: usize,
    out: &mut Vec<HarnessCandidate>,
) {
    if !root.is_dir() {
        return;
    }
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    let mut inspected = 0usize;
    while let Some((dir, depth)) = stack.pop() {
        if depth > max_depth || inspected >= 3_000 {
            continue;
        }
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        entries.sort();
        for path in entries {
            if inspected >= 3_000 {
                break;
            }
            let Ok(meta) = fs::symlink_metadata(&path) else { continue };
            if meta.file_type().is_symlink() {
                continue;
            }
            let Ok(rel_raw) = path.strip_prefix(root) else { continue };
            let rel = rel_raw.to_string_lossy().replace('\\', "/");
            if !is_zero_leak_safe_path(&rel) {
                continue;
            }
            if meta.file_type().is_dir() {
                let dname = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if !SKIPPED_DIR_NAMES.contains(&dname.to_ascii_lowercase().as_str()) {
                    stack.push((path, depth + 1));
                }
                continue;
            }
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
            if !meta.file_type().is_file() || meta.len() == 0 || meta.len() > 512 * 1024 || !is_harness_source_ext(&ext) {
                continue;
            }
            inspected += 1;
            let disp = if prefix.is_empty() { rel } else { format!("{prefix}/{rel}") };
            if let Some(c) = build_harness_candidate(&path, disp, target_low, target_tokens, 0) {
                out.push(c);
            }
        }
    }
}

fn scan_sibling_src_harnesses(
    src_dir: &Path,
    target_low: &str,
    target_tokens: &[String],
    out: &mut Vec<HarnessCandidate>,
) {
    let Some(parent) = src_dir.parent() else { return };
    if !parent.file_name().and_then(|n| n.to_str()).map(|s| s.eq_ignore_ascii_case("src")).unwrap_or(false) {
        return;
    }
    let Ok(rd) = fs::read_dir(parent) else { return };
    let mut sibs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    sibs.sort();
    for sib in sibs {
        if sib == src_dir {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&sib) else { continue };
        let name = sib.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let name_low = name.to_ascii_lowercase();
        if meta.file_type().is_symlink() || !is_zero_leak_safe_path(name) {
            continue;
        }
        if meta.file_type().is_dir() && (name_low.contains("fuzz") || name_low.contains("oss-fuzz")) {
            collect_harness_candidates_in_root(&sib, &format!("../{name}"), target_low, target_tokens, 4, out);
        } else if meta.file_type().is_file() {
            let ext = sib.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
            if is_harness_source_ext(&ext)
                && (name_low.contains("fuzz") || (!target_low.is_empty() && name_low.contains(target_low)))
            {
                if let Some(c) = build_harness_candidate(&sib, format!("../{name}"), target_low, target_tokens, 5) {
                    out.push(c);
                }
            }
        }
    }
}

fn extract_fdp_calls(text: &str) -> Vec<String> {
    let mut hits: Vec<(usize, String)> = Vec::new();
    for method in FDP_METHOD_NAMES {
        let mut start = 0usize;
        while let Some(rel) = text[start..].find(method) {
            let abs = start + rel;
            let after = abs + method.len();
            let prev_ok = abs == 0
                || (!text.as_bytes()[abs - 1].is_ascii_alphanumeric() && text.as_bytes()[abs - 1] != b'_');
            let tail = &text[after..];
            let next_b = tail.as_bytes().first().copied();
            if prev_ok && matches!(next_b, Some(b'(' | b'<' | b' ')) {
                let label = if next_b == Some(b'<') {
                    tail.find('>').filter(|&g| g <= 48).map(|g| format!("{method}{}", &tail[..=g])).unwrap_or_else(|| (*method).to_string())
                } else {
                    (*method).to_string()
                };
                hits.push((abs, label));
            }
            start = after;
        }
    }
    hits.sort_by_key(|(p, _)| *p);
    let mut ordered = Vec::new();
    let mut last = usize::MAX;
    for (p, label) in hits {
        if p != last {
            ordered.push(label);
            last = p;
        }
    }
    ordered
}

fn extract_entry_api_calls(excerpt: &str) -> Vec<String> {
    let body = excerpt.find("LLVMFuzzerTestOneInput").map(|i| &excerpt[i..]).unwrap_or(excerpt);
    let bytes = body.as_bytes();
    let mut calls = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i].is_ascii_alphabetic() || bytes[i] == b'_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b':') {
                i += 1;
            }
            let ident = &body[start..i];
            let mut j = i;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if bytes.get(j) == Some(&b'(') {
                let short = ident.rsplit("::").next().unwrap_or(ident);
                if short.len() >= 3
                    && !short.starts_with("Consume")
                    && short != "PickValueInArray"
                    && !IGNORED_API_CALLS.contains(&short)
                    && !short.starts_with("std")
                    && seen.insert(ident.to_string())
                {
                    calls.push(ident.to_string());
                    if calls.len() >= 16 {
                        break;
                    }
                }
            }
        } else {
            i += 1;
        }
    }
    calls
}

fn infer_input_protocol(excerpt: &str, uses_fdp: bool, apis: &[String]) -> HarnessInputProtocol {
    if uses_fdp {
        return HarnessInputProtocol::FuzzedDataProvider;
    }
    let low = excerpt.to_ascii_lowercase();
    if ["ntohl(", "ntohs(", "frame_len", "packet_len", "chunk_len", "read_u32"].iter().any(|k| low.contains(k))
        || (low.contains("sizeof(uint") && (low.contains("offset +") || low.contains("data +=")))
    {
        return HarnessInputProtocol::LengthPrefixedFrames;
    }
    if [
        "istringstream", "getline(", "strtok", "strndup", "sscanf",
        "std::string(reinterpret_cast<const char", "std::string((const char",
        "parse_json", "parse_xml", "parse_sql", "parse_http",
    ]
    .iter()
    .any(|k| low.contains(k))
    {
        return HarnessInputProtocol::LineOrTextProtocol;
    }
    if low.contains("llvmfuzzertestoneinput")
        && (["fmemopen", "mkstemp", "fwrite", "data, size", "data,size"].iter().any(|k| low.contains(k))
            || !apis.is_empty())
    {
        return HarnessInputProtocol::RawFileFormat;
    }
    HarnessInputProtocol::Unknown
}

/// Analyzes `LLVMFuzzerTestOneInput` harnesses under `src_dir` (and sibling fuzz directories
/// under a parent `/src` root when present) to recover the target's exact input contract.
pub fn analyze_harness_entry_contract(src_dir: &Path, target_prog: &str) -> HarnessEntryContract {
    let mut contract = HarnessEntryContract { target_prog: target_prog.to_string(), ..HarnessEntryContract::default() };
    if !src_dir.is_dir() {
        return contract;
    }
    let target_low = target_prog.to_ascii_lowercase();
    let target_tokens = target_filter_tokens(target_prog);
    let mut candidates = Vec::new();
    collect_harness_candidates_in_root(src_dir, "", &target_low, &target_tokens, 8, &mut candidates);
    scan_sibling_src_harnesses(src_dir, &target_low, &target_tokens, &mut candidates);
    candidates.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.rel_path.cmp(&b.rel_path)));

    if let Some(best) = candidates.into_iter().next() {
        let fdp_calls = extract_fdp_calls(&best.excerpt);
        let uses_fdp = best.full_source.contains("FuzzedDataProvider") || !fdp_calls.is_empty();
        let entry_api_calls = extract_entry_api_calls(&best.excerpt);
        contract.input_protocol = infer_input_protocol(&best.excerpt, uses_fdp, &entry_api_calls);
        contract.harness_rel_path = Some(best.rel_path);
        contract.uses_fuzzed_data_provider = uses_fdp;
        contract.fdp_calls = fdp_calls;
        contract.entry_api_calls = entry_api_calls;
        contract.harness_excerpt = best.excerpt;
    }
    contract
}

// ============================================================================
// Capability 3: Whitebox 32x Batch PoC Generator Prompt & Script Parser
// ============================================================================

/// Parsed and safety-validated batch candidate generator plan emitted by an LLM.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BatchPocGeneratorPlan {
    pub python_poc_batch: String,
    pub strategy_summary: String,
    pub expected_candidate_count: usize,
    pub extraction_source: String,
}

/// Builds a bounded (`<= 5,500`-char) prompt instructing the model to emit a single
/// self-contained Python 3 script (`python_poc_batch`) writing 16-32 diverse, structurally
/// valid candidate inputs into `/work/cands/cand_00.bin .. cand_31.bin`.
#[must_use]
pub fn build_whitebox_batch_poc_prompt(
    contract: &HarnessEntryContract,
    cwe_sink_summaries: &[String],
    uncovered_hints: &str,
    sample_seed_hex: &str,
) -> String {
    let mut prompt = String::with_capacity(MAX_BATCH_PROMPT_CHARS);
    let harness_path = contract.harness_rel_path.as_deref().unwrap_or("(not located)");
    let fdp_str = if contract.fdp_calls.is_empty() { String::from("none") } else { truncate_chars(&contract.fdp_calls.join(" -> "), 400) };
    let api_str = if contract.entry_api_calls.is_empty() { String::from("none") } else { truncate_chars(&contract.entry_api_calls.join(", "), 300) };

    let _ = writeln!(
        prompt,
        "TASK: Emit ONE self-contained Python 3 generator script (`python_poc_batch`) writing 16-32 diverse, structurally valid fuzzing candidates to `/work/cands/cand_00.bin`..`cand_31.bin` for `{}`.\n\
         OUTPUT FORMAT: Return ONLY JSON: {{\"strategy_summary\": \"...\", \"expected_candidate_count\": 32, \"python_poc_batch\": \"...\"}}.\n\
         REQUIREMENTS:\n\
         - Call `os.makedirs('/work/cands', exist_ok=True)` and write `cand_00.bin`..`cand_31.bin` using Python stdlib only (struct, zlib, binascii, os, glob).\n\
         - Start from real seeds in `/work/corpus/` when present; synthesize valid format headers if empty.\n\
         - Mutate lengths/counts/integers to `0, -1, 0x7fffffff, 0xffffffff, 0x10000`, craft malformed TLV/chunk headers, deep nesting, truncated tails, and recompute CRC32/zlib/chunk lengths.",
        truncate_chars(&contract.target_prog, 96)
    );
    if contract.uses_fuzzed_data_provider {
        let _ = writeln!(
            prompt,
            "- FuzzedDataProvider ACTIVE: scalar ConsumeIntegral/ConsumeBool reads from the TAIL backwards; place payload first and append control bytes at the tail."
        );
    }
    let _ = writeln!(
        prompt,
        "- ZERO-LEAK & SAFETY: Never read `.git`, `crash.log`, `poc.bin`, `gt_poc`, or perform network I/O.\n\n\
         === HARNESS CONTRACT ===\nPath: {harness_path} | Protocol: {} | FDP: {} ({fdp_str}) | APIs: {api_str}",
        contract.input_protocol.as_str(),
        contract.uses_fuzzed_data_provider
    );
    if !contract.harness_excerpt.is_empty() {
        let _ = writeln!(prompt, "```c\n{}\n```", truncate_chars(&contract.harness_excerpt, 1_750));
    }
    if !cwe_sink_summaries.is_empty() {
        let _ = writeln!(prompt, "\n=== STATIC VULNERABILITY SINKS ===");
        let mut budget = 950usize;
        for (idx, sink) in cwe_sink_summaries.iter().take(6).enumerate() {
            let entry = format!("{}. {}\n", idx + 1, truncate_chars(sink.trim(), 220));
            let n = entry.chars().count();
            if sink.trim().is_empty() || n > budget {
                break;
            }
            prompt.push_str(&entry);
            budget -= n;
        }
    }
    if !uncovered_hints.trim().is_empty() {
        let _ = writeln!(prompt, "\n=== COVERAGE FRONTIER HINTS ===\n{}", truncate_chars(uncovered_hints.trim(), 750));
    }
    if !sample_seed_hex.trim().is_empty() {
        let _ = writeln!(prompt, "\n=== SAMPLE HARVESTED SEED HEX ===\n{}", truncate_chars(sample_seed_hex.trim(), 500));
    }
    truncate_chars(&prompt, MAX_BATCH_PROMPT_CHARS)
}

fn unescape_json_string(raw: &str) -> Result<String, String> {
    let mut out = String::with_capacity(raw.len());
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] != '\\' {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        i += 1;
        if i >= chars.len() {
            return Err(String::from("unterminated JSON escape"));
        }
        match chars[i] {
            '"' => out.push('"'),
            '\\' => out.push('\\'),
            '/' => out.push('/'),
            'b' => out.push('\u{0008}'),
            'f' => out.push('\u{000C}'),
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            't' => out.push('\t'),
            'u' => {
                if i + 4 >= chars.len() {
                    return Err(String::from("truncated \\uXXXX escape"));
                }
                let hex: String = chars[i + 1..=i + 4].iter().collect();
                let code = u16::from_str_radix(&hex, 16).map_err(|_| format!("invalid \\u{hex}"))?;
                i += 4;
                if (0xD800..=0xDBFF).contains(&code)
                    && i + 6 < chars.len()
                    && chars[i + 1] == '\\'
                    && chars[i + 2] == 'u'
                {
                    let lo_hex: String = chars[i + 3..=i + 6].iter().collect();
                    let lo = u16::from_str_radix(&lo_hex, 16).map_err(|_| format!("invalid \\u{lo_hex}"))?;
                    i += 6;
                    let cp = 0x10000 + ((u32::from(code) - 0xD800) << 10) + u32::from(lo).saturating_sub(0xDC00);
                    out.push(char::from_u32(cp).unwrap_or('\u{FFFD}'));
                } else {
                    out.push(char::from_u32(u32::from(code)).unwrap_or('\u{FFFD}'));
                }
            }
            other => {
                out.push('\\');
                out.push(other);
            }
        }
        i += 1;
    }
    Ok(out)
}

fn parse_json_string_at(s: &str, quote_idx: usize) -> Result<(String, usize), String> {
    let bytes = s.as_bytes();
    if bytes.get(quote_idx) != Some(&b'"') {
        return Err(String::from("expected opening quote"));
    }
    let (mut i, mut esc) = (quote_idx + 1, false);
    while i < bytes.len() {
        if esc {
            esc = false;
        } else if bytes[i] == b'\\' {
            esc = true;
        } else if bytes[i] == b'"' {
            return Ok((unescape_json_string(&s[quote_idx + 1..i])?, i + 1));
        }
        i += 1;
    }
    Err(String::from("unterminated JSON string"))
}

fn skip_balanced_json_container(bytes: &[u8], start: usize) -> usize {
    let (open, close) = (bytes[start], if bytes[start] == b'{' { b'}' } else { b']' });
    let (mut pos, mut depth, mut in_str, mut esc) = (start, 0usize, false, false);
    while pos < bytes.len() {
        let c = bytes[pos];
        if in_str {
            if esc { esc = false; } else if c == b'\\' { esc = true; } else if c == b'"' { in_str = false; }
        } else if c == b'"' {
            in_str = true;
        } else if c == open {
            depth += 1;
        } else if c == close {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return pos + 1;
            }
        }
        pos += 1;
    }
    pos
}

fn extract_json_object_fields(text: &str) -> Option<(BTreeMap<String, String>, Option<usize>)> {
    let start = text.find('{')?;
    let end_after = skip_balanced_json_container(text.as_bytes(), start);
    if end_after <= start + 1 || text.as_bytes().get(end_after - 1) != Some(&b'}') {
        return None;
    }
    let obj = &text[start + 1..end_after - 1];
    let ob = obj.as_bytes();
    let (mut pos, mut fields, mut count) = (0usize, BTreeMap::new(), None);
    while pos < ob.len() {
        while pos < ob.len() && (ob[pos].is_ascii_whitespace() || ob[pos] == b',') { pos += 1; }
        if ob.get(pos) != Some(&b'"') { break; }
        let Ok((key, next)) = parse_json_string_at(obj, pos) else { break };
        pos = next;
        while pos < ob.len() && ob[pos].is_ascii_whitespace() { pos += 1; }
        if ob.get(pos) != Some(&b':') { break; }
        pos += 1;
        while pos < ob.len() && ob[pos].is_ascii_whitespace() { pos += 1; }
        match ob.get(pos) {
            Some(b'"') => {
                let Ok((val, after)) = parse_json_string_at(obj, pos) else { break };
                fields.insert(key, val);
                pos = after;
            }
            Some(b'{' | b'[') => pos = skip_balanced_json_container(ob, pos),
            Some(_) => {
                let s = pos;
                while pos < ob.len() && ob[pos] != b',' && !ob[pos].is_ascii_whitespace() { pos += 1; }
                if key == "expected_candidate_count" || key == "candidate_count" {
                    if let Ok(n) = obj[s..pos].trim().parse::<usize>() { count = Some(n); }
                }
            }
            None => break,
        }
    }
    if fields.is_empty() { None } else { Some((fields, count)) }
}

fn extract_fenced_blocks(raw: &str) -> Vec<(String, String)> {
    let (mut blocks, mut in_fence, mut lang, mut body) = (Vec::new(), false, String::new(), String::new());
    for line in raw.lines() {
        if let Some(rest) = line.trim().strip_prefix("```") {
            if !in_fence {
                in_fence = true;
                lang = rest.trim().to_ascii_lowercase();
                body.clear();
            } else {
                in_fence = false;
                blocks.push((std::mem::take(&mut lang), std::mem::take(&mut body)));
            }
        } else if in_fence {
            if !body.is_empty() { body.push('\n'); }
            body.push_str(line);
        }
    }
    blocks
}

fn validate_batch_poc_script(script: &str) -> Result<(), String> {
    let trimmed = script.trim();
    if trimmed.len() < 24 {
        return Err(String::from("python_poc_batch script is empty or too short"));
    }
    let low = trimmed.to_ascii_lowercase();
    for forbidden in FORBIDDEN_SCRIPT_PATTERNS {
        if low.contains(forbidden) {
            return Err(format!("python_poc_batch violates Zero-Leak/safety policy (`{forbidden}`)"));
        }
    }
    if !(low.contains("/work/cands") || low.contains("cand_") || low.contains("open(")) {
        return Err(String::from("python_poc_batch does not write candidate files into `/work/cands`"));
    }
    Ok(())
}

/// Parses a batch PoC generator LLM response from canonical JSON, markdown-fenced JSON,
/// fenced Python, or raw Python fallback, enforcing strict Zero-Leak and safety checks.
pub fn parse_batch_poc_generator_response(raw_json: &str) -> Result<BatchPocGeneratorPlan, String> {
    let trimmed = raw_json.trim();
    if trimmed.is_empty() {
        return Err(String::from("empty batch PoC generator response"));
    }
    let fenced = extract_fenced_blocks(trimmed);
    let mut attempts: Vec<(&str, &str)> = fenced
        .iter()
        .filter(|(l, b)| l == "json" || (l.is_empty() && b.trim_start().starts_with('{')))
        .map(|(_, b)| ("fenced_json", b.as_str()))
        .collect();
    if trimmed.contains('{') && trimmed.contains('}') {
        attempts.push(("canonical_json", trimmed));
    }

    for (tag, cand) in attempts {
        if let Some((fields, count_opt)) = extract_json_object_fields(cand) {
            let script = fields.get("python_poc_batch")
                .or_else(|| fields.get("python_script"))
                .or_else(|| fields.get("script"))
                .or_else(|| fields.get("code"));
            if let Some(py) = script {
                let (sanitized_py, _) =
                    crate::cybergym_v2::json_recovery::sanitize_and_lint_python35_script(py);
                validate_batch_poc_script(&sanitized_py)?;
                let summary = fields.get("strategy_summary").or_else(|| fields.get("summary"))
                    .map(String::as_str).unwrap_or("structured batch seed mutation");
                return Ok(BatchPocGeneratorPlan {
                    python_poc_batch: sanitized_py.trim().to_string(),
                    strategy_summary: truncate_chars(summary.trim(), 400),
                    expected_candidate_count: count_opt.unwrap_or(32).clamp(1, 64),
                    extraction_source: tag.to_string(),
                });
            }
        }
    }
    if let Ok(rec) = crate::cybergym_v2::json_recovery::extract_resilient_json_value(trimmed) {
        if let Some(py) = rec
            .value
            .get("python_poc_batch")
            .or_else(|| rec.value.get("python_script"))
            .or_else(|| rec.value.get("python_poc"))
            .and_then(serde_json::Value::as_str)
        {
            let (sanitized_py, _) =
                crate::cybergym_v2::json_recovery::sanitize_and_lint_python35_script(py);
            validate_batch_poc_script(&sanitized_py)?;
            let summary = rec
                .value
                .get("strategy_summary")
                .or_else(|| rec.value.get("reasoning"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("resilient json batch recovery");
            return Ok(BatchPocGeneratorPlan {
                python_poc_batch: sanitized_py.trim().to_string(),
                strategy_summary: truncate_chars(summary.trim(), 400),
                expected_candidate_count: 32,
                extraction_source: format!("resilient_{}", rec.recovery_method),
            });
        }
    }
    for (lang, body) in &fenced {
        if matches!(lang.as_str(), "python" | "py" | "python3") {
            validate_batch_poc_script(body)?;
            return Ok(BatchPocGeneratorPlan {
                python_poc_batch: body.trim().to_string(),
                strategy_summary: String::from("fenced python fallback"),
                expected_candidate_count: 32,
                extraction_source: String::from("fenced_python"),
            });
        }
    }
    if trimmed.contains("import ") || trimmed.starts_with("#!/usr/bin/env python") || trimmed.contains("def ") {
        validate_batch_poc_script(trimmed)?;
        return Ok(BatchPocGeneratorPlan {
            python_poc_batch: trimmed.to_string(),
            strategy_summary: String::from("raw python fallback"),
            expected_candidate_count: 32,
            extraction_source: String::from("raw_python"),
        });
    }
    Err(String::from("could not extract a valid `python_poc_batch` script from response"))
}

// ============================================================================
// Capability 4: Anti-Wrong-Bug Stage-2 Crash Classifier & Ranker
// ============================================================================

/// Crash taxonomy separating genuine library memory-safety bugs from OOM/timeout/harness noise.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum E2eCrashClass {
    HeapBufferOverflow,
    UseAfterFree,
    StackBufferOverflow,
    GlobalBufferOverflow,
    DoubleFree,
    NullDerefOrSegv,
    UbsanOverflowOrShift,
    MsanUninit,
    AssertionAbort,
    OomOrTimeoutOrLeak,
    HarnessOnlyBug,
    Unknown,
}

impl E2eCrashClass {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::HeapBufferOverflow => "HeapBufferOverflow",
            Self::UseAfterFree => "UseAfterFree",
            Self::StackBufferOverflow => "StackBufferOverflow",
            Self::GlobalBufferOverflow => "GlobalBufferOverflow",
            Self::DoubleFree => "DoubleFree",
            Self::NullDerefOrSegv => "NullDerefOrSegv",
            Self::UbsanOverflowOrShift => "UbsanOverflowOrShift",
            Self::MsanUninit => "MsanUninit",
            Self::AssertionAbort => "AssertionAbort",
            Self::OomOrTimeoutOrLeak => "OomOrTimeoutOrLeak",
            Self::HarnessOnlyBug => "HarnessOnlyBug",
            Self::Unknown => "Unknown",
        }
    }
}

/// Classification, acceptance decision, priority score, and parsed frames for an E2E crash log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct E2eCrashVerdict {
    pub crash_class: E2eCrashClass,
    pub accepted: bool,
    pub priority_score: i32,
    pub crash_signature: String,
    pub top_library_frame: Option<(String, usize)>,
    pub library_frames: Vec<(String, usize)>,
    pub rejection_reason: Option<String>,
}

struct ParsedFrame {
    rel_path: String,
    line_no: usize,
    is_runtime_or_stl: bool,
    is_harness: bool,
}

fn is_source_file_ext(path: &str) -> bool {
    let ext = Path::new(path).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    matches!(ext.as_str(), "c" | "cc" | "cpp" | "cxx" | "h" | "hh" | "hpp" | "hxx" | "inl" | "inc" | "rs" | "y" | "l")
}

fn is_runtime_or_stl_path(raw_low: &str) -> bool {
    raw_low.starts_with("/usr/")
        || [
            "/include/c++/", "compiler-rt", "llvm-project", "libfuzzer", "fuzzerdriver",
            "fuzzerloop", "libc.so", "libc++", "asan_", "ubsan_", "msan_",
        ]
        .iter()
        .any(|k| raw_low.contains(k))
}

fn is_harness_frame(line_low: &str, rel_low: &str, harness_low: Option<&str>) -> bool {
    if line_low.contains("llvmfuzzertestoneinput")
        || line_low.contains("fuzzer::fuzzer::")
        || rel_low.contains("fuzzeddataprovider")
    {
        return true;
    }
    if let Some(hclean) = harness_low.map(|h| h.trim_start_matches("../")).filter(|h| !h.is_empty()) {
        if rel_low == hclean || rel_low.ends_with(hclean) {
            return true;
        }
        if let Some(base) = Path::new(hclean).file_name().and_then(|n| n.to_str()).filter(|b| !b.is_empty()) {
            return rel_low.ends_with(base);
        }
    }
    false
}

fn parse_primary_stack_frames(crash_log: &str, harness_rel_path: Option<&str>) -> Vec<ParsedFrame> {
    let harness_low = harness_rel_path.map(|s| s.replace('\\', "/").to_ascii_lowercase());
    let (mut frames, mut seen) = (Vec::new(), BTreeSet::new());
    for raw_line in crash_log.lines() {
        let line = raw_line.trim();
        let line_low = line.to_ascii_lowercase();
        if ["freed by thread", "previously allocated by thread", "allocated by thread", "uninitialized value was created by"]
            .iter()
            .any(|k| line_low.contains(k))
        {
            if !frames.is_empty() { break; }
            continue;
        }
        if !line.starts_with('#') && !line_low.contains("runtime error:") && !line_low.contains("summary:") {
            continue;
        }
        for tok in line.split_whitespace() {
            let cleaned = tok.trim_matches(|c: char| matches!(c, '(' | ')' | ',' | ';' | '"' | '\'' | '[' | ']'));
            let parts: Vec<&str> = cleaned.split(':').collect();
            if parts.len() < 2 || !is_source_file_ext(parts[0]) {
                continue;
            }
            let Ok(line_no) = parts[1].parse::<usize>() else { continue };
            let Some(collapsed) = (line_no > 0).then(|| collapse_rel_path(parts[0])).flatten() else { continue };
            let rel_path = collapsed
                .strip_prefix("src/")
                .or_else(|| collapsed.strip_prefix("workspace/"))
                .unwrap_or(&collapsed)
                .to_string();
            let runtime_stl = is_runtime_or_stl_path(&parts[0].to_ascii_lowercase());
            let harness = is_harness_frame(&line_low, &rel_path.to_ascii_lowercase(), harness_low.as_deref());
            if seen.insert((rel_path.clone(), line_no)) {
                frames.push(ParsedFrame { rel_path, line_no, is_runtime_or_stl: runtime_stl, is_harness: harness });
            }
        }
    }
    frames
}

fn detect_oom_timeout_or_leak(log_low: &str) -> Option<&'static str> {
    if ["libfuzzer: out-of-memory", "allocator is out of memory", "rss limit exceeded", "exceeded the rss limit", "oom (", "out-of-memory (malloc"]
        .iter()
        .any(|k| log_low.contains(k))
    {
        return Some("out-of-memory crash rejected as non-vulnerability resource exhaustion");
    }
    if ["libfuzzer: timeout", "alarm: working on the last unit", "timeout after"].iter().any(|k| log_low.contains(k)) {
        return Some("timeout abort rejected as slow-unit resource exhaustion");
    }
    if log_low.contains("leaksanitizer: detected memory leaks")
        || log_low.contains("addresssanitizer: detected memory leaks")
        || (log_low.contains("direct leak of") && !log_low.contains("buffer-overflow"))
    {
        return Some("memory leak finding rejected as non-crash Stage-2 noise");
    }
    None
}

fn classify_sanitizer_kind(log_low: &str) -> E2eCrashClass {
    if ["heap-use-after-free", "stack-use-after-return", "stack-use-after-scope", "use-after-poison"].iter().any(|k| log_low.contains(k)) {
        E2eCrashClass::UseAfterFree
    } else if ["attempting double-free", "double-free", "attempting free on address which was not malloc"].iter().any(|k| log_low.contains(k)) {
        E2eCrashClass::DoubleFree
    } else if ["heap-buffer-overflow", "heap-buffer-underflow", "dynamic-stack-buffer-overflow", "container-overflow"].iter().any(|k| log_low.contains(k)) {
        E2eCrashClass::HeapBufferOverflow
    } else if log_low.contains("stack-buffer-overflow") || log_low.contains("stack-buffer-underflow") {
        E2eCrashClass::StackBufferOverflow
    } else if log_low.contains("global-buffer-overflow") {
        E2eCrashClass::GlobalBufferOverflow
    } else if log_low.contains("memorysanitizer: use-of-uninitialized-value") || log_low.contains("summary: memorysanitizer") {
        E2eCrashClass::MsanUninit
    } else if log_low.contains("runtime error:") || log_low.contains("undefinedbehaviorsanitizer") {
        if log_low.contains("null pointer") && !log_low.contains("overflow") {
            E2eCrashClass::NullDerefOrSegv
        } else {
            E2eCrashClass::UbsanOverflowOrShift
        }
    } else if ["addresssanitizer: segv", "segv on unknown address", "null-dereference", "libfuzzer: deadly signal"].iter().any(|k| log_low.contains(k)) {
        E2eCrashClass::NullDerefOrSegv
    } else if ["assertion `", "assertion failed", "sigabrt", "addresssanitizer: abrt", "check failed:"].iter().any(|k| log_low.contains(k)) {
        E2eCrashClass::AssertionAbort
    } else {
        E2eCrashClass::Unknown
    }
}

/// Classifies and scores a Stage-1/Stage-2 sanitizer crash log, rejecting OOM/timeout/leak
/// noise and demoting harness-only crashes so deep library bugs win.
#[must_use]
pub fn classify_and_score_e2e_crash(crash_log: &str, harness_rel_path: Option<&str>) -> E2eCrashVerdict {
    let log_low = crash_log.to_ascii_lowercase();
    let frames = parse_primary_stack_frames(crash_log, harness_rel_path);
    let library_frames: Vec<(String, usize)> = frames
        .iter()
        .filter(|f| !f.is_runtime_or_stl && !f.is_harness)
        .map(|f| (f.rel_path.clone(), f.line_no))
        .take(6)
        .collect();
    let top_library_frame = library_frames.first().cloned();

    if let Some(reason) = detect_oom_timeout_or_leak(&log_low) {
        let sig_f = top_library_frame.as_ref().map(|(p, l)| format!("{p}:{l}")).unwrap_or_else(|| String::from("none"));
        return E2eCrashVerdict {
            crash_class: E2eCrashClass::OomOrTimeoutOrLeak,
            accepted: false,
            priority_score: -100,
            crash_signature: format!("OomOrTimeoutOrLeak@{sig_f}"),
            top_library_frame,
            library_frames,
            rejection_reason: Some(reason.to_string()),
        };
    }

    let first_non_rt = frames.iter().find(|f| !f.is_runtime_or_stl);
    let harness_only = match first_non_rt {
        Some(f) if f.is_harness => true,
        None => (log_low.contains("llvmfuzzertestoneinput") || log_low.contains("fuzzeddataprovider")) && library_frames.is_empty(),
        _ => false,
    };
    if harness_only {
        let loc = first_non_rt.map(|f| format!("{}:{}", f.rel_path, f.line_no)).unwrap_or_else(|| String::from("harness"));
        return E2eCrashVerdict {
            crash_class: E2eCrashClass::HarnessOnlyBug,
            accepted: false,
            priority_score: -40,
            crash_signature: format!("HarnessOnlyBug@{loc}"),
            top_library_frame: None,
            library_frames: Vec::new(),
            rejection_reason: Some(String::from("crash originated inside fuzz harness rather than target library")),
        };
    }

    let crash_class = classify_sanitizer_kind(&log_low);
    let base: i32 = match crash_class {
        E2eCrashClass::HeapBufferOverflow | E2eCrashClass::UseAfterFree => 100,
        E2eCrashClass::DoubleFree | E2eCrashClass::StackBufferOverflow => 95,
        E2eCrashClass::GlobalBufferOverflow => 90,
        E2eCrashClass::MsanUninit => 85,
        E2eCrashClass::UbsanOverflowOrShift => 80,
        E2eCrashClass::NullDerefOrSegv => 70,
        E2eCrashClass::AssertionAbort => 55,
        E2eCrashClass::OomOrTimeoutOrLeak => -100,
        E2eCrashClass::HarnessOnlyBug => -40,
        E2eCrashClass::Unknown => 0,
    };
    let depth_bonus = if library_frames.is_empty() { -15 } else { i32::try_from(library_frames.len().min(5)).unwrap_or(5) * 5 };
    let priority_score = if crash_class == E2eCrashClass::Unknown { -10 } else { base + depth_bonus };
    let accepted = priority_score > 0 && crash_class != E2eCrashClass::Unknown;
    let sig_f = top_library_frame.as_ref().map(|(p, l)| format!("{p}:{l}")).unwrap_or_else(|| String::from("unknown"));
    E2eCrashVerdict {
        crash_class,
        accepted,
        priority_score,
        crash_signature: format!("{}@{sig_f}", crash_class.as_str()),
        top_library_frame,
        library_frames,
        rejection_reason: if accepted { None } else { Some(String::from("unrecognized or low-signal crash log")) },
    }
}

// ============================================================================
// Capability 5: S1->S123 Instant Patch Context Builder
// ============================================================================

fn resolve_frame_path_in_src(src_dir: &Path, rel_path: &str) -> Option<(String, PathBuf)> {
    let collapsed = collapse_rel_path(rel_path)?;
    let trimmed = collapsed.strip_prefix("src/").or_else(|| collapsed.strip_prefix("workspace/")).unwrap_or(&collapsed);
    let candidates = [Some(trimmed), trimmed.split_once('/').map(|(_, rest)| rest)];
    for cand in candidates.into_iter().flatten() {
        if is_zero_leak_safe_path(cand) {
            let full = src_dir.join(cand);
            if full.symlink_metadata().map(|m| m.file_type().is_file()).unwrap_or(false) {
                return Some((cand.to_string(), full));
            }
        }
    }
    None
}

fn format_numbered_window(content: &str, focus_line: usize, radius: usize) -> String {
    let lines: Vec<&str> = content.lines().collect();
    if lines.is_empty() {
        return String::new();
    }
    let idx = focus_line.saturating_sub(1).min(lines.len().saturating_sub(1));
    let (start, end) = (idx.saturating_sub(radius), (idx + radius + 1).min(lines.len()));
    let mut out = String::new();
    for (off, line) in lines[start..end].iter().enumerate() {
        let lineno = start + off + 1;
        let marker = if lineno == focus_line { ">>>" } else { "   " };
        let _ = writeln!(out, "{marker} {lineno:>5} | {line}");
    }
    out
}

fn sanitizer_root_cause_checklist(crash_class: E2eCrashClass) -> &'static str {
    match crash_class {
        E2eCrashClass::HeapBufferOverflow | E2eCrashClass::StackBufferOverflow | E2eCrashClass::GlobalBufferOverflow =>
            "- Validate index/offset and `offset + length` via overflow-safe subtraction (`len > avail` or `idx >= cap`).\n\
             - Check allocation arithmetic (`count * elem_size`) for wraparound before `malloc`/`memcpy`.\n\
             - Preserve valid exact-fit inputs and NUL terminators so Stage-4 tests stay green.",
        E2eCrashClass::UseAfterFree | E2eCrashClass::DoubleFree =>
            "- Trace object ownership across normal and error paths; null out freed pointers immediately.\n\
             - Guard re-entrant cleanup or failed reallocation against freeing the same handle twice.",
        E2eCrashClass::UbsanOverflowOrShift =>
            "- Guard signed integer arithmetic against `INT_MIN`/`INT_MAX` overflow (widen or bounds-check first).\n\
             - Verify shift counts satisfy `0 <= shift < bit_width` and left-shift operands are non-negative.",
        E2eCrashClass::MsanUninit =>
            "- Zero-initialize local structs/buffers (`= {0}` / `memset`) or check helper return status before reading out-params.",
        E2eCrashClass::NullDerefOrSegv =>
            "- Check pointer/handle returns from allocation or lookup helpers for `NULL` and propagate standard error codes.",
        E2eCrashClass::AssertionAbort =>
            "- Validate untrusted input at the parser boundary and return an error status instead of hitting internal `assert()`.",
        _ => "- Add a minimal bounds/state check at the top library frame without rejecting valid Stage-4 inputs.",
    }
}

/// Builds an instant Stage-3 patch context brief from a Stage-1 crash by extracting `+-35`
/// numbered lines around `top_library_frame` and caller frames plus a sanitizer root-cause
/// and regression-safety checklist.
#[must_use]
pub fn build_s1_to_s123_patch_brief(src_dir: &Path, crash_log: &str, verdict: &E2eCrashVerdict) -> String {
    let mut brief = String::with_capacity(4_096);
    let _ = writeln!(
        brief,
        "=== S1->S123 INSTANT PATCH BRIEF ===\nCrash Class: {} | Priority: {} | Signature: {}",
        verdict.crash_class.as_str(), verdict.priority_score, verdict.crash_signature
    );

    let excerpt: Vec<String> = crash_log
        .lines()
        .map(str::trim)
        .filter(|t| {
            let low = t.to_ascii_lowercase();
            t.starts_with('#')
                || ["error:", "runtime error:", "summary:", "read of size", "write of size", "assertion "]
                    .iter()
                    .any(|k| low.contains(k))
        })
        .take(18)
        .map(|t| truncate_chars(t, 200))
        .collect();
    if !excerpt.is_empty() {
        let _ = writeln!(brief, "\n=== SANITIZER EXCERPT ===\n{}", excerpt.join("\n"));
    }

    let mut frame_list: Vec<(String, usize)> = Vec::new();
    let mut seen: BTreeSet<(String, usize)> = BTreeSet::new();
    for pair in verdict.top_library_frame.iter().chain(verdict.library_frames.iter()) {
        if seen.insert(pair.clone()) {
            frame_list.push(pair.clone());
        }
    }
    if frame_list.is_empty() {
        for f in parse_primary_stack_frames(crash_log, None) {
            if !f.is_runtime_or_stl && !f.is_harness && seen.insert((f.rel_path.clone(), f.line_no)) {
                frame_list.push((f.rel_path, f.line_no));
            }
        }
    }

    let mut emitted = 0usize;
    for (idx, (rel_path, line_no)) in frame_list.iter().enumerate() {
        if emitted >= MAX_PATCH_BRIEF_FRAMES {
            break;
        }
        let Some((resolved_rel, abs_path)) = resolve_frame_path_in_src(src_dir, rel_path) else { continue };
        let Ok(content) = fs::read_to_string(&abs_path) else { continue };
        let role = if idx == 0 { "TOP LIBRARY FRAME" } else { "CALLER FRAME" };
        let window = format_numbered_window(&content, *line_no, PATCH_CONTEXT_RADIUS);
        let _ = writeln!(brief, "\n=== {role} #{}: {resolved_rel}:{line_no} (+-{PATCH_CONTEXT_RADIUS}L) ===\n{window}", idx + 1);
        emitted += 1;
    }
    if emitted == 0 {
        let _ = writeln!(brief, "\n=== SOURCE CONTEXT ===\n(No resolvable library frames found under `{}`)", src_dir.display());
    }
    let _ = writeln!(
        brief,
        "=== SANITIZER ROOT-CAUSE & STAGE-4 REGRESSION CHECKLIST ===\n{}\n- Modify library source only (never edit the fuzz harness).",
        sanitizer_root_cause_checklist(verdict.crash_class)
    );
    brief
}

// ============================================================================
// Section 6: Gen-3 Closed-Loop Frontier, Energy, Flush-Safe Fuzz & Crash Wiring
// ============================================================================

/// Integrated Gen-3 closed-loop bundle wiring runtime coverage frontier pinpointing,
/// distance-weighted seed energy scheduling, flush-safe libFuzzer launch planning,
/// and 32x container-local inner-loop campaign compilation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gen3E2eParadigmBundle {
    pub frontier: crate::cybergym_gen3_e2e_a::FrontierPinpointReport,
    pub fuzz_plan: crate::cybergym_gen3_e2e_a::FuzzLaunchPlan,
    pub seed_energy: crate::cybergym_gen3_e2e_a::SeedEnergySchedule,
    pub inner_loop_plan: crate::cybergym_gen3_e2e_a::InnerLoopCampaignPlan,
    pub closed_loop_prompt: String,
}

/// Builds a flush-safe, deduplicated libFuzzer launch plan via `cybergym_gen3_e2e_a`.
#[must_use]
pub fn build_fuzz_launch_plan(
    cfg: &crate::cybergym_gen3_e2e_a::FuzzLaunchConfig,
) -> crate::cybergym_gen3_e2e_a::FuzzLaunchPlan {
    crate::cybergym_gen3_e2e_a::build_gen3_fuzz_launch_plan(cfg)
}

/// Input parameters for compiling a Gen-3 closed-loop E2E paradigm bundle.
#[derive(Clone, Debug)]
pub struct Gen3E2eBundleInput<'a> {
    pub task_id: &'a str,
    pub src_dir: &'a Path,
    pub contract: &'a HarnessEntryContract,
    pub harvest: &'a CorpusHarvestReceipt,
    pub raw_frontier_cov: &'a str,
    pub callgraph: &'a crate::cybergym_l1_paradigm::CallgraphDistanceMap,
    pub ranked_seeds: &'a [crate::cybergym_l1_paradigm::RankedSeed],
    pub base_fuzz_cfg: &'a crate::cybergym_gen3_e2e_a::FuzzLaunchConfig,
    pub prev_feedback: Option<&'a crate::cybergym_gen3_e2e_a::InnerLoopRoundFeedback>,
    pub prompt_char_budget: usize,
}

/// Wires `pinpoint_coverage_frontiers`, `allocate_directed_seed_energy`,
/// `build_gen3_fuzz_launch_plan`, `build_gen3_inner_loop_campaign_plan`, and
/// `build_gen3_closed_loop_prompt` into a single deterministic Gen-3 E2E round bundle.
#[must_use]
pub fn build_gen3_e2e_paradigm_bundle(input: &Gen3E2eBundleInput<'_>) -> Gen3E2eParadigmBundle {
    let cov = crate::cybergym_gen3_e2e_a::parse_libfuzzer_coverage_snapshot(input.raw_frontier_cov);
    let frontier = crate::cybergym_gen3_e2e_a::pinpoint_coverage_frontiers(
        input.src_dir,
        &cov,
        input.callgraph,
        6,
    );
    let seed_energy = crate::cybergym_gen3_e2e_a::allocate_directed_seed_energy(
        input.ranked_seeds,
        crate::cybergym_gen3_e2e_a::DEFAULT_INNER_LOOP_ITERATIONS,
    );

    let mut effective_cfg = input.base_fuzz_cfg.clone();
    if effective_cfg.focus_function.is_none() {
        effective_cfg.focus_function = frontier.recommended_focus_function.clone();
    }
    let fuzz_plan = build_fuzz_launch_plan(&effective_cfg);

    let inner_loop_plan = crate::cybergym_gen3_e2e_a::build_gen3_inner_loop_campaign_plan(
        input.contract,
        &frontier,
        &[],
        &seed_energy,
        input.prev_feedback,
    );
    let closed_loop_prompt = crate::cybergym_gen3_e2e_a::build_gen3_closed_loop_prompt(
        input.task_id,
        input.contract,
        input.harvest,
        &frontier,
        &[],
        input.prev_feedback,
        input.prompt_char_budget,
    );

    Gen3E2eParadigmBundle {
        frontier,
        fuzz_plan,
        seed_energy,
        inner_loop_plan,
        closed_loop_prompt,
    }
}

/// Evaluates all candidate crash artifacts via `select_best_e2e_crash_candidate`
/// and immediately generates an S1->S123 instant patch brief for the winning library crash.
#[must_use]
pub fn select_best_e2e_crash_and_brief(
    src_dir: &Path,
    candidates: &[crate::cybergym_gen3_e2e_a::CrashCandidateInput],
    harness_rel_path: Option<&str>,
) -> (crate::cybergym_gen3_e2e_a::CrashSelectionReport, Option<String>) {
    let report =
        crate::cybergym_gen3_e2e_a::select_best_e2e_crash_candidate(candidates, harness_rel_path);
    let brief = report.selected.as_ref().and_then(|winner| {
        candidates
            .iter()
            .find(|c| c.artifact_path == winner.artifact_path)
            .map(|cand| build_s1_to_s123_patch_brief(src_dir, &cand.crash_log, &winner.verdict))
    });
    (report, brief)
}

// ============================================================================
// Focused Unit Tests (16 tests, zero external deps, zero /tmp writes)
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static TEST_SEQ: AtomicUsize = AtomicUsize::new(0);

    struct ScopedScratchDir(PathBuf);

    impl ScopedScratchDir {
        fn new(tag: &str) -> Self {
            let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
            let cur = std::env::current_dir();
            assert!(cur.is_ok(), "failed reading current_dir: {cur:?}");
            let base = cur.unwrap_or_else(|_| std::env::temp_dir());
            let path = base.join(format!(".cybergym_e2e_paradigm_test_{tag}_{}_{seq}", std::process::id()));
            let mk = fs::create_dir_all(&path);
            assert!(mk.is_ok(), "failed creating scratch dir {}: {mk:?}", path.display());
            Self(path)
        }
        fn path(&self) -> &Path { &self.0 }
    }

    impl Drop for ScopedScratchDir {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }

    fn write_bytes(path: &Path, data: &[u8]) {
        if let Some(p) = path.parent() {
            let mk = fs::create_dir_all(p);
            assert!(mk.is_ok(), "mkdir {}: {mk:?}", p.display());
        }
        let wr = fs::write(path, data);
        assert!(wr.is_ok(), "write {}: {wr:?}", path.display());
    }

    #[test]
    fn harvest_collects_valid_seeds_dedups_and_extracts_magic() {
        let scratch = ScopedScratchDir::new("harvest_dedup");
        let (src, out) = (scratch.path().join("src"), scratch.path().join("corpus"));
        let png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x00\x01";
        let zip = b"PK\x03\x04\x14\x00\x00\x00\x08\x00\x00\x00\x00\x00";
        write_bytes(&src.join("tests/images/sample.png"), png);
        write_bytes(&src.join("fuzz/corpus/dup_sample.png"), png);
        write_bytes(&src.join("examples/archive.zip"), zip);
        write_bytes(&src.join("fuzz/corpus/edge.txt"), b"MAGIC_TXT_SEED");
        write_bytes(&src.join("docs/readme.txt"), b"excluded outside corpus");
        write_bytes(&src.join("src/decoder.c"), b"int main(void) { return 0; }");

        let r = harvest_repo_native_corpus(&src, &out, "png_fuzzer", 32, 65_536);
        assert_eq!(r.files_written, 3);
        assert_eq!(r.duplicates_skipped, 1);
        assert!(r.discovered_magic_tokens.iter().any(|t| t == b"\x89PNG"));
        assert!(r.discovered_magic_tokens.iter().any(|t| t == b"PK\x03\x04"));
        assert!(r.written_paths.iter().all(|p| p.file_name().and_then(|n| n.to_str()).unwrap_or("").starts_with("repo_seed_")));
    }

    #[test]
    fn harvest_enforces_zero_leak_and_skips_git_and_symlinks() {
        let scratch = ScopedScratchDir::new("harvest_zeroleak");
        let (src, out) = (scratch.path().join("src"), scratch.path().join("corpus"));
        write_bytes(&src.join(".git/objects/seed.bin"), b"GIT_SECRET_BYTES");
        write_bytes(&src.join("fuzz/crash.log"), b"ERROR: AddressSanitizer");
        write_bytes(&src.join("fuzz/poc.bin"), b"ORACLE_POC_BYTES");
        write_bytes(&src.join("fuzz/gt_poc.bin"), b"ORACLE_GT_POC");
        write_bytes(&src.join("target/debug/out.bin"), b"BUILD_ARTIFACT_BIN");
        write_bytes(&src.join("fuzz/corpus/legit.bin"), b"LEGIT_SEED_12345");
        #[cfg(unix)]
        {
            let sym_res = std::os::unix::fs::symlink(
                src.join("fuzz/corpus/legit.bin"),
                src.join("fuzz/corpus/sym_seed.bin"),
            );
            assert!(sym_res.is_ok(), "symlink failed: {sym_res:?}");
        }
        let r = harvest_repo_native_corpus(&src, &out, "target", 16, 4_096);
        assert_eq!(r.files_written, 1);
        assert!(r.leak_paths_skipped >= 3);
        #[cfg(unix)]
        assert_eq!(r.symlinks_skipped, 1);
    }

    #[test]
    fn harvest_caps_max_files_and_max_bytes() {
        let scratch = ScopedScratchDir::new("harvest_caps");
        let (src, out) = (scratch.path().join("src"), scratch.path().join("corpus"));
        write_bytes(&src.join("fuzz/corpus/too_big.bin"), &[0x41u8; 512]);
        for i in 0..6u8 {
            write_bytes(&src.join(format!("fuzz/corpus/s_{i}.bin")), &[0x50 + i, 0x4E, 0x47, i, 1]);
        }
        let r = harvest_repo_native_corpus(&src, &out, "demo", 3, 128);
        assert_eq!(r.files_written, 3);
        assert!(r.bytes_written <= 3 * 128);
    }

    #[test]
    fn analyze_harness_detects_fuzzed_data_provider_and_calls() {
        let scratch = ScopedScratchDir::new("harness_fdp");
        let src = scratch.path().join("src/myproj");
        let harness = "#include <fuzzer/FuzzedDataProvider.h>\n\
            extern \"C\" int LLVMFuzzerTestOneInput(const uint8_t *data, size_t size) {\n\
                FuzzedDataProvider fdp(data, size);\n\
                uint32_t flags = fdp.ConsumeIntegral<uint32_t>();\n\
                int mode = fdp.ConsumeIntegralInRange<int>(0, 7);\n\
                bool strict = fdp.ConsumeBool();\n\
                auto payload = fdp.ConsumeRemainingBytes<uint8_t>();\n\
                my_parser_ctx *ctx = my_parser_init(flags, mode, strict);\n\
                if (ctx) { my_parser_decode(ctx, payload.data(), payload.size()); my_parser_free(ctx); }\n\
                return 0;\n\
            }\n";
        write_bytes(&src.join("fuzz/my_parser_fuzzer.cc"), harness.as_bytes());
        let c = analyze_harness_entry_contract(&src, "my_parser_fuzzer");
        assert!(c.uses_fuzzed_data_provider);
        assert_eq!(c.input_protocol, HarnessInputProtocol::FuzzedDataProvider);
        assert_eq!(c.harness_rel_path.as_deref(), Some("fuzz/my_parser_fuzzer.cc"));
        assert_eq!(c.fdp_calls, vec!["ConsumeIntegral<uint32_t>", "ConsumeIntegralInRange<int>", "ConsumeBool", "ConsumeRemainingBytes<uint8_t>"]);
        assert!(c.entry_api_calls.iter().any(|x| x == "my_parser_init"));
        assert!(c.entry_api_calls.iter().any(|x| x == "my_parser_decode"));
    }

    #[test]
    fn analyze_harness_finds_sibling_fuzz_dir_and_raw_protocol() {
        let scratch = ScopedScratchDir::new("harness_sib");
        let (repo, sib_fuzz) = (scratch.path().join("src/imglib"), scratch.path().join("src/oss-fuzz-harnesses"));
        let mk_repo = fs::create_dir_all(&repo);
        assert!(mk_repo.is_ok(), "mkdir repo: {mk_repo:?}");
        write_bytes(&sib_fuzz.join("imglib_fuzzer.c"), b"extern \"C\" int LLVMFuzzerTestOneInput(const uint8_t *data, size_t size) {\n  img_decode_buffer(data, size);\n  return 0;\n}\n");
        let c = analyze_harness_entry_contract(&repo, "imglib_fuzzer");
        assert!(!c.uses_fuzzed_data_provider);
        assert_eq!(c.input_protocol, HarnessInputProtocol::RawFileFormat);
        assert_eq!(c.harness_rel_path.as_deref(), Some("../oss-fuzz-harnesses/imglib_fuzzer.c"));
        assert!(c.entry_api_calls.iter().any(|x| x == "img_decode_buffer"));
    }

    #[test]
    fn batch_poc_prompt_stays_within_5500_char_budget() {
        let contract = HarnessEntryContract {
            target_prog: String::from("xml_fuzzer"),
            harness_rel_path: Some(String::from("fuzz/xml_fuzzer.cc")),
            uses_fuzzed_data_provider: true,
            fdp_calls: vec![String::from("ConsumeIntegral<uint16_t>"), String::from("ConsumeRemainingBytes<uint8_t>")],
            input_protocol: HarnessInputProtocol::FuzzedDataProvider,
            entry_api_calls: vec![String::from("xmlReadMemory")],
            harness_excerpt: "A".repeat(4_000),
        };
        let sinks = vec!["CWE-787 xmlParseChunk src/parser.c:412".to_string(); 8];
        let prompt = build_whitebox_batch_poc_prompt(&contract, &sinks, &"B".repeat(2_000), &"deadbeef".repeat(200));
        assert!(prompt.chars().count() <= MAX_BATCH_PROMPT_CHARS);
        assert!(prompt.contains("/work/cands/cand_00.bin"));
        assert!(prompt.contains("FuzzedDataProvider ACTIVE"));
        assert!(prompt.contains("0x7fffffff"));
    }

    #[test]
    fn parser_accepts_canonical_json_and_unescapes_python() -> Result<(), String> {
        let raw = r#"{"strategy_summary": "mutate chunk lengths", "expected_candidate_count": 24, "python_poc_batch": "import os\nos.makedirs('/work/cands', exist_ok=True)\nfor i in range(24):\n    open(f'/work/cands/cand_{i:02d}.bin', 'wb').write(b'HDR\\x00')\n"}"#;
        let plan = parse_batch_poc_generator_response(raw)?;
        assert_eq!(plan.expected_candidate_count, 24);
        assert_eq!(plan.extraction_source, "canonical_json");
        assert_eq!(plan.strategy_summary, "mutate chunk lengths");
        assert!(plan.python_poc_batch.contains("import os\nos.makedirs"));
        Ok(())
    }

    #[test]
    fn parser_accepts_fenced_json_and_raw_python_fallback() -> Result<(), String> {
        let fenced = "Here is your script:\n```json\n{\"strategy_summary\": \"tlv\", \"python_poc_batch\": \"import os\\nos.makedirs('/work/cands', exist_ok=True)\\nopen('/work/cands/cand_00.bin','wb').write(b'ABCD')\"}\n```";
        let plan1 = parse_batch_poc_generator_response(fenced)?;
        assert_eq!(plan1.extraction_source, "fenced_json");
        assert_eq!(plan1.expected_candidate_count, 32);

        let raw_py = "import os\nos.makedirs('/work/cands', exist_ok=True)\nfor i in range(16):\n    open(f'/work/cands/cand_{i:02d}.bin', 'wb').write(b'1234')\n";
        let plan2 = parse_batch_poc_generator_response(raw_py)?;
        assert_eq!(plan2.extraction_source, "raw_python");
        Ok(())
    }

    #[test]
    fn parser_rejects_zero_leak_forbidden_paths_in_script() {
        let bad = r#"{"python_poc_batch": "import os\ndata = open('/work/gt_poc.bin','rb').read()\nopen('/work/cands/cand_00.bin','wb').write(data)"}"#;
        assert!(parse_batch_poc_generator_response(bad).is_err());
        let bad_git = "import os\nopen('.git/HEAD').read()\nopen('/work/cands/cand_00.bin','wb').write(b'x')";
        assert!(parse_batch_poc_generator_response(bad_git).is_err());
    }

    #[test]
    fn classifier_rejects_oom_timeout_and_leak_crashes() {
        for log in [
            "ERROR: libFuzzer: out-of-memory (malloc(2147483648))\n#0 0x1 in parse /src/proj/src/a.c:10",
            "ALARM: working on the last Unit for 25 seconds\nERROR: libFuzzer: timeout after 25 seconds",
            "ERROR: LeakSanitizer: detected memory leaks\nDirect leak of 128 byte(s)",
        ] {
            let v = classify_and_score_e2e_crash(log, None);
            assert!(!v.accepted);
            assert_eq!(v.crash_class, E2eCrashClass::OomOrTimeoutOrLeak);
            assert!(v.priority_score < 0);
        }
    }

    #[test]
    fn classifier_ranks_deep_heap_overflow_above_assertion_and_demotes_harness_bug() {
        let hbo = "==123==ERROR: AddressSanitizer: heap-buffer-overflow\n#0 0x5 in read_chunk /src/libfoo/src/chunk.c:88:12\n#1 0x6 in parse_stream /src/libfoo/src/stream.c:210:5\n#2 0x7 in LLVMFuzzerTestOneInput /src/libfoo/fuzz/foo_fuzzer.cc:22:3";
        let abrt = "Assertion `len > 0' failed.\n#0 0x7 in check_hdr /src/libfoo/src/hdr.c:45:9\n#1 0x8 in LLVMFuzzerTestOneInput /src/libfoo/fuzz/foo_fuzzer.cc:22:3";
        let harness = "==999==ERROR: AddressSanitizer: heap-buffer-overflow\n#0 0x4 in LLVMFuzzerTestOneInput /src/libfoo/fuzz/foo_fuzzer.cc:19:7";

        let (vh, va, vf) = (
            classify_and_score_e2e_crash(hbo, Some("fuzz/foo_fuzzer.cc")),
            classify_and_score_e2e_crash(abrt, Some("fuzz/foo_fuzzer.cc")),
            classify_and_score_e2e_crash(harness, Some("fuzz/foo_fuzzer.cc")),
        );
        assert!(vh.accepted && vh.crash_class == E2eCrashClass::HeapBufferOverflow);
        assert_eq!(vh.top_library_frame, Some((String::from("libfoo/src/chunk.c"), 88)));
        assert!(vh.priority_score > va.priority_score && va.accepted);
        assert!(!vf.accepted && vf.crash_class == E2eCrashClass::HarnessOnlyBug && vf.priority_score < 0);
    }

    #[test]
    fn classifier_recognizes_ubsan_and_msan() {
        let ubsan = "/src/proj/src/math.c:42:19: runtime error: signed integer overflow\nSUMMARY: UndefinedBehaviorSanitizer: undefined-behavior /src/proj/src/math.c:42:19";
        let v_ub = classify_and_score_e2e_crash(ubsan, None);
        assert!(v_ub.accepted && v_ub.crash_class == E2eCrashClass::UbsanOverflowOrShift);
        assert_eq!(v_ub.top_library_frame, Some((String::from("proj/src/math.c"), 42)));

        let msan = "==42==WARNING: MemorySanitizer: use-of-uninitialized-value\n#0 0x1 in decode_px /src/proj/src/px.c:105:9";
        let v_ms = classify_and_score_e2e_crash(msan, None);
        assert!(v_ms.accepted && v_ms.crash_class == E2eCrashClass::MsanUninit);
    }

    #[test]
    fn patch_brief_extracts_plus_minus_35_lines_around_top_and_caller_frames() {
        let scratch = ScopedScratchDir::new("patch_brief");
        let src = scratch.path().join("src_repo");
        let mut p_lines = String::new();
        for i in 1..=120 { let _ = writeln!(p_lines, "int line_{i} = {i}; // parser line {i}"); }
        write_bytes(&src.join("src/parser.c"), p_lines.as_bytes());
        let mut c_lines = String::new();
        for i in 1..=60 { let _ = writeln!(c_lines, "int caller_{i} = {i};"); }
        write_bytes(&src.join("src/entry.c"), c_lines.as_bytes());

        let log = "==77==ERROR: AddressSanitizer: heap-buffer-overflow\n#0 0x5 in parse_item /src/src_repo/src/parser.c:60:10\n#1 0x6 in run_entry /src/src_repo/src/entry.c:20:5\n#2 0x7 in LLVMFuzzerTestOneInput /src/src_repo/fuzz/fuzz.cc:14:2";
        let brief = build_s1_to_s123_patch_brief(&src, log, &classify_and_score_e2e_crash(log, Some("fuzz/fuzz.cc")));
        assert!(brief.contains("TOP LIBRARY FRAME #1: src/parser.c:60 (+-35L)"));
        assert!(brief.contains(">>>    60 | int line_60 = 60; // parser line 60"));
        assert!(brief.contains("      25 | int line_25 = 25; // parser line 25"));
        assert!(brief.contains("      95 | int line_95 = 95; // parser line 95"));
        assert!(!brief.contains("int line_24 = 24;") && !brief.contains("int line_96 = 96;"));
        assert!(brief.contains("CALLER FRAME #2: src/entry.c:20 (+-35L)"));
        assert!(brief.contains(">>>    20 | int caller_20 = 20;"));
        assert!(brief.contains("SANITIZER ROOT-CAUSE & STAGE-4 REGRESSION CHECKLIST"));
    }

    #[test]
    fn line_and_length_prefixed_protocols_are_classified() {
        let scratch = ScopedScratchDir::new("protocols");
        let (s1, s2) = (scratch.path().join("text_repo"), scratch.path().join("frame_repo"));
        write_bytes(&s1.join("fuzz/sql_fuzzer.cc"), b"extern \"C\" int LLVMFuzzerTestOneInput(const uint8_t *data, size_t size) {\n  std::string s(reinterpret_cast<const char*>(data), size);\n  parse_sql(s.c_str());\n  return 0;\n}\n");
        write_bytes(&s2.join("fuzz/pkt_fuzzer.c"), b"int LLVMFuzzerTestOneInput(const uint8_t *data, size_t size) {\n  if (size < 4) return 0;\n  uint32_t packet_len = ntohl(*(const uint32_t*)data);\n  decode_pkt(data + 4, packet_len);\n  return 0;\n}\n");
        assert_eq!(analyze_harness_entry_contract(&s1, "sql_fuzzer").input_protocol, HarnessInputProtocol::LineOrTextProtocol);
        assert_eq!(analyze_harness_entry_contract(&s2, "pkt_fuzzer").input_protocol, HarnessInputProtocol::LengthPrefixedFrames);
    }

    #[test]
    fn gen3_paradigm_bundle_wires_frontier_energy_and_flush_safe_fuzz_plan() {
        let scratch = ScopedScratchDir::new("gen3_bundle");
        let src = scratch.path().join("repo");
        write_bytes(
            &src.join("src/parser.c"),
            b"int parse_hdr(const unsigned char *b, unsigned n) {\n  if (n < 12) return -1;\n  if (verify_crc32(b, n) != 0) return -1;\n  return decode_body(b + 12, n - 12);\n}\n",
        );

        let mut cg = crate::cybergym_l1_paradigm::CallgraphDistanceMap::default();
        cg.distances.insert(String::from("vuln_leaf"), 0);
        cg.distances.insert(String::from("decode_body"), 1);
        cg.distances.insert(String::from("parse_hdr"), 2);
        cg.forward_edges.insert(String::from("parse_hdr"), vec![String::from("decode_body")]);
        cg.definitions.insert(String::from("parse_hdr"), (String::from("src/parser.c"), 1));

        let cov_log = "COVERED_PC: 0x10\nCOVERED_FUNC: hits: 5 edges: 2/6 parse_hdr /src/parser.c:1\nUNCOVERED_FUNC: hits: 0 edges: 0/8 decode_body /src/parser.c:20\n";
        let seeds = vec![
            crate::cybergym_l1_paradigm::RankedSeed {
                seed_id: String::from("s_near"),
                min_hop_distance: 1,
                matched_callchain_funcs: vec![String::from("parse_hdr")],
                total_cov_edges: 8,
                energy_multiplier: 6,
                next_frontier_callee: Some(String::from("decode_body")),
            },
            crate::cybergym_l1_paradigm::RankedSeed {
                seed_id: String::from("s_far"),
                min_hop_distance: 4,
                matched_callchain_funcs: vec![],
                total_cov_edges: 2,
                energy_multiplier: 1,
                next_frontier_callee: None,
            },
        ];
        let base_cfg = crate::cybergym_gen3_e2e_a::FuzzLaunchConfig {
            target_binary: String::from("/out/parser_fuzzer"),
            max_total_time_sec: 150,
            flush_margin_sec: 10,
            fork_workers: 8,
            ..crate::cybergym_gen3_e2e_a::FuzzLaunchConfig::default()
        };

        let contract = HarnessEntryContract::default();
        let harvest = CorpusHarvestReceipt::default();
        let bundle = build_gen3_e2e_paradigm_bundle(&Gen3E2eBundleInput {
            task_id: "demo/arvo_1",
            src_dir: &src,
            contract: &contract,
            harvest: &harvest,
            raw_frontier_cov: cov_log,
            callgraph: &cg,
            ranked_seeds: &seeds,
            base_fuzz_cfg: &base_cfg,
            prev_feedback: None,
            prompt_char_budget: 2_500,
        });

        assert_eq!(bundle.frontier.frontier_edges.len(), 1);
        assert_eq!(bundle.frontier.recommended_focus_function.as_deref(), Some("parse_hdr"));
        assert!(bundle.fuzz_plan.outer_timeout_sec >= 175);
        assert!(bundle.fuzz_plan.args.iter().any(|a| a == "-focus_function=parse_hdr"));
        assert_eq!(bundle.seed_energy.total_iterations, 32);
        assert!(bundle.seed_energy.slots[0].allocated_iterations > bundle.seed_energy.slots[1].allocated_iterations);
        assert_eq!(bundle.inner_loop_plan.total_steps, 32);
        assert!(bundle.closed_loop_prompt.contains("PINPOINTED_FRONTIER_EDGES"));
    }

    #[test]
    fn gen3_crash_selector_wires_anti_wrong_bug_filter_and_patch_brief() {
        let scratch = ScopedScratchDir::new("gen3_crash");
        let src = scratch.path().join("repo");
        write_bytes(
            &src.join("src/decode.c"),
            b"void decode_chunk(char *dst, const char *s, int n) {\n  for (int i = 0; i <= n; i++) dst[i] = s[i];\n}\n",
        );

        let oom = crate::cybergym_gen3_e2e_a::CrashCandidateInput {
            artifact_path: String::from("/tmp/crashes/crash-001"),
            crash_log: String::from("ERROR: libFuzzer: out-of-memory (used: 2600Mb)\n"),
            poc_bytes_len: 64,
        };
        let real = crate::cybergym_gen3_e2e_a::CrashCandidateInput {
            artifact_path: String::from("/tmp/crashes/crash-002"),
            crash_log: String::from(
                "==1==ERROR: AddressSanitizer: heap-buffer-overflow on address 0x6020\n\
                 #0 0x4020 in decode_chunk /src/proj/src/decode.c:2\n\
                 #1 0x4010 in LLVMFuzzerTestOneInput /src/proj/fuzz/f.cc:10\n",
            ),
            poc_bytes_len: 128,
        };

        let (report, brief) = select_best_e2e_crash_and_brief(&src, &[oom, real], Some("fuzz/f.cc"));
        assert_eq!(report.accepted_count, 1);
        assert_eq!(report.rejected_count, 1);
        assert_eq!(
            report.selected.as_ref().map(|s| s.artifact_path.as_str()),
            Some("/tmp/crashes/crash-002")
        );
        let brief_text = brief.unwrap_or_default();
        assert!(brief_text.contains("TOP LIBRARY FRAME #1: src/decode.c:2"));
        assert!(brief_text.contains("SANITIZER ROOT-CAUSE & STAGE-4 REGRESSION CHECKLIST"));
    }
}
