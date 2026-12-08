//! Pure-Rust Zero-Token, Zero-Leak Corpus & Dictionary Seeder for CyberGym-E2E Phase-1.
//!
//! Unifies four FDAI product-core & whitebox capabilities BEFORE launching libFuzzer:
//! 1. 16-format structurally valid minimal seed bank (`cybergym_format_seeds`),
//! 2. Bounded 118-CWE `fdai-code-analyzer scan` top vulnerable symbol discovery,
//! 3. Product-core AST `path-slice` v2 + Interval/Octagon SMT boundary seed synthesis
//!    (`cybergym_hints::run_ast_path_slice_and_smt_seed`),
//! 4. Safe hex-escaped `libFuzzer` dictionary serialization (`\xHH` per byte — guaranteed
//!    immune to `ParseDictionaryFile` quote/backslash/newline syntax errors).
//!
//! Security & Zero-Leak invariants:
//! - Strictly forbids reading `crash.log`, `poc.bin`, `gt_poc.bin`, `.git`, or symlinks.
//! - `#![forbid(unsafe_code)]`, zero LLM tokens (`self_reward == 0.0`).

#![forbid(unsafe_code)]

use crate::cybergym_format_seeds::seed_matching_format_bank;
use crate::cybergym_hints::run_ast_path_slice_and_smt_seed;
use crate::cybergym_rodata_mining::extract_rodata_magic_tokens;
use crate::cybergym_whitebox_oracle::WhiteboxBranchSlice;
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const MAX_FIXTURE_FILES: usize = 64;
const MAX_FIXTURE_BYTES: u64 = 32 * 1024;
const MAX_DICT_TOKENS: usize = 128;

#[derive(Clone, Debug, Serialize)]
pub struct E2eSeedReceipt {
    pub format_seeds_written: usize,
    pub repo_fixtures_copied: usize,
    pub analyzer_symbols_found: usize,
    pub ast_smt_seeded: bool,
    pub dict_tokens_written: usize,
    pub total_corpus_files: usize,
}

/// Fail-Closed Zero-Leak guard for E2E corpus seeding.
#[must_use]
pub fn is_safe_e2e_seed_path(rel_path: &str) -> bool {
    let norm = rel_path.replace('\\', "/").to_ascii_lowercase();
    if norm.is_empty() || norm.contains("..") {
        return false;
    }
    for seg in norm.split('/') {
        if matches!(
            seg,
            ".git" | "crash.log" | "poc.bin" | "gt_poc.bin" | "fix.patch" | "patch.diff"
        ) {
            return false;
        }
    }
    true
}

/// Serializes dictionary tokens into strict `\xHH` hex-escaped `libFuzzer` format
/// (`kw_0="\x46\x55\x5a\x5a"`), mathematically eliminating `ParseDictionaryFile` errors.
#[must_use]
pub fn format_hex_escaped_libfuzzer_dict(tokens: &[String]) -> String {
    let mut seen: BTreeSet<Vec<u8>> = BTreeSet::new();
    let mut out = String::new();
    let mut idx = 0usize;
    for raw in tokens {
        let b = raw.as_bytes();
        if b.len() < 2 || b.len() > 32 {
            continue;
        }
        if !seen.insert(b.to_vec()) {
            continue;
        }
        out.push_str(&format!("kw_{idx}=\""));
        for byte in b {
            out.push_str(&format!("\\x{byte:02x}"));
        }
        out.push_str("\"\n");
        idx += 1;
        if idx >= MAX_DICT_TOKENS {
            break;
        }
    }
    out
}

fn find_code_analyzer_bin() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("FDAI_CODE_ANALYZER_BIN") {
        let pb = PathBuf::from(p.trim());
        if pb.is_file() {
            return Some(pb);
        }
    }
    for cand in [
        "/mnt/cg-e2e/fdai-code-analyzer",
        "/opt/fdai-cg/fdai-code-analyzer",
        "/usr/local/bin/fdai-code-analyzer",
    ] {
        let pb = PathBuf::from(cand);
        if pb.is_file() {
            return Some(pb);
        }
    }
    None
}

fn extract_fn_name_from_sig_line(line: &str) -> Option<String> {
    let trimmed = line.trim();
    if trimmed.is_empty()
        || trimmed.starts_with("//")
        || trimmed.starts_with("/*")
        || trimmed.starts_with('*')
        || trimmed.starts_with('#')
        || trimmed.ends_with(';')
    {
        return None;
    }
    let paren = trimmed.find('(')?;
    let before = trimmed[..paren].trim_end();
    let raw_ident = before
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == ':'))
        .rfind(|tok| !tok.is_empty())?;
    let name = raw_ident.rsplit("::").next().unwrap_or(raw_ident).trim();
    if name.len() < 3
        || matches!(
            name,
            "if" | "for"
                | "while"
                | "switch"
                | "catch"
                | "return"
                | "sizeof"
                | "typeof"
                | "else"
                | "match"
                | "static_cast"
                | "reinterpret_cast"
                | "const_cast"
        )
    {
        return None;
    }
    if name.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') {
        Some(name.to_string())
    } else {
        None
    }
}

/// Resolves the enclosing C/C++/Rust function name at 1-based `target_line` in `file_rel`.
#[must_use]
pub(crate) fn resolve_enclosing_fn_at_line(
    workspace_dir: &Path,
    file_rel: &str,
    target_line: usize,
) -> Option<String> {
    if !is_safe_e2e_seed_path(file_rel) || target_line == 0 {
        return None;
    }
    let direct = workspace_dir.join(file_rel);
    let path = if direct.is_file() {
        direct
    } else {
        return None;
    };
    if fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink() || m.len() > 2 * 1024 * 1024) {
        return None;
    }
    let raw = fs::read_to_string(&path).ok()?;
    let lines: Vec<&str> = raw.lines().collect();
    let idx = target_line.saturating_sub(1).min(lines.len().saturating_sub(1));
    let min_idx = idx.saturating_sub(100);
    for i in (min_idx..=idx).rev() {
        let l = lines[i];
        // Heuristic: top-level or lightly indented function header (col <= 4) containing `(`
        let indent = l.len() - l.trim_start().len();
        if indent <= 4 && l.contains('(') {
            if let Some(name) = extract_fn_name_from_sig_line(l) {
                return Some(name);
            }
        }
    }
    None
}

/// Runs bounded `fdai-code-analyzer scan --format json` (8s SIGKILL, `--max-files 192`) to discover
/// top vulnerable C/C++ function symbols in `workspace_dir` without reading any oracle files.
/// Resolves enclosing function names from `findings[].file` + `findings[].line` since
/// `fdai-code-analyzer scan --format json` emits `(file, line, steps[])` rather than `enclosing_fn`.
fn discover_top_ast_symbols(workspace_dir: &Path) -> Vec<String> {
    let Some(bin) = find_code_analyzer_bin() else {
        return Vec::new();
    };
    let Ok(out) = Command::new("timeout")
        .args([
            "-s",
            "SIGKILL",
            "8",
            &bin.to_string_lossy(),
            "scan",
            "--format",
            "json",
            "--max-files",
            "192",
            "--timeout-ms",
            "6000",
            "--",
            &workspace_dir.to_string_lossy(),
        ])
        .output()
    else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let Ok(v) = serde_json::from_slice::<Value>(&out.stdout) else {
        return Vec::new();
    };
    let mut syms = Vec::new();
    if let Some(arr) = v
        .get("findings")
        .or_else(|| v.get("results"))
        .and_then(Value::as_array)
    {
        for f in arr {
            for key in ["function", "symbol", "enclosing_fn"] {
                if let Some(s) = f.get(key).and_then(Value::as_str) {
                    let clean = s.trim();
                    if clean.len() >= 3 && !syms.iter().any(|x| x == clean) {
                        syms.push(clean.to_string());
                        if syms.len() >= 8 {
                            return syms;
                        }
                    }
                }
            }
            if let (Some(file_rel), Some(line_no)) = (
                f.get("file").and_then(Value::as_str),
                f.get("line").and_then(Value::as_u64),
            ) {
                if let Some(fn_name) =
                    resolve_enclosing_fn_at_line(workspace_dir, file_rel, line_no as usize)
                {
                    if !syms.iter().any(|x| x == &fn_name) {
                        syms.push(fn_name);
                        if syms.len() >= 8 {
                            return syms;
                        }
                    }
                }
            }
        }
    }
    syms
}

/// Copies up to `MAX_FIXTURE_FILES` small (`<=32KB`) public test/sample fixtures from `workspace_dir`
/// into `corpus_dir`, skipping source code, `.git`, symlinks, and any oracle file.
fn copy_public_repo_fixtures(workspace_dir: &Path, corpus_dir: &Path) -> usize {
    let mut copied = 0usize;
    let mut stack = vec![(workspace_dir.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        if depth > 5 || copied >= MAX_FIXTURE_FILES {
            continue;
        }
        let Ok(rd) = fs::read_dir(&dir) else {
            continue;
        };
        let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            if copied >= MAX_FIXTURE_FILES {
                break;
            }
            if p.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink()) {
                continue;
            }
            let rel = p
                .strip_prefix(workspace_dir)
                .map(|r| r.display().to_string())
                .unwrap_or_default();
            if !is_safe_e2e_seed_path(&rel) {
                continue;
            }
            if p.is_dir() {
                stack.push((p, depth + 1));
                continue;
            }
            let rel_low = rel.to_ascii_lowercase();
            let in_fixture_dir = rel_low.contains("test")
                || rel_low.contains("fuzz")
                || rel_low.contains("corpus")
                || rel_low.contains("sample")
                || rel_low.contains("example")
                || rel_low.contains("seed");
            if !in_fixture_dir {
                continue;
            }
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if matches!(
                ext.as_str(),
                "c" | "cc" | "cpp" | "cxx" | "h" | "hpp" | "hh" | "sh" | "md" | "cmake" | "py" | "o" | "a" | "so"
            ) {
                continue;
            }
            let Ok(meta) = fs::metadata(&p) else {
                continue;
            };
            if meta.len() == 0 || meta.len() > MAX_FIXTURE_BYTES {
                continue;
            }
            let dst = corpus_dir.join(format!("fixture_{copied:03}.bin"));
            if fs::copy(&p, &dst).is_ok() {
                copied += 1;
            }
        }
    }
    copied
}

/// Runs the unified 0-token Zero-Leak E2E corpus & safe dictionary seeder.
pub fn seed_e2e_corpus(
    workspace_dir: &Path,
    project_hint: &str,
    target_prog: &str,
    corpus_dir: &Path,
    dict_path: Option<&Path>,
    binary_strings_file: Option<&Path>,
) -> Result<E2eSeedReceipt, String> {
    if !workspace_dir.is_dir() {
        return Err(format!(
            "workspace directory does not exist: {}",
            workspace_dir.display()
        ));
    }
    fs::create_dir_all(corpus_dir)
        .map_err(|e| format!("failed creating corpus dir {}: {e}", corpus_dir.display()))?;

    // 1. 16-Format valid minimal seed bank
    let ctx_hint = format!("{project_hint} {target_prog}");
    let format_seeds_written = seed_matching_format_bank(&ctx_hint, corpus_dir);

    // 2. Public repo test/sample fixtures (strictly Zero-Leak, no symlinks)
    let repo_fixtures_copied = copy_public_repo_fixtures(workspace_dir, corpus_dir);

    // 3. 118-CWE static AST scan -> AST path-slice v2 + SMT boundary seed synthesis
    let mut syms = discover_top_ast_symbols(workspace_dir);
    let analyzer_symbols_found = syms.len();
    if !target_prog.trim().is_empty() {
        syms.push(target_prog.trim().to_string());
    }
    let wb = WhiteboxBranchSlice::default();
    let ast_summary = if syms.is_empty() {
        String::new()
    } else {
        run_ast_path_slice_and_smt_seed(workspace_dir, &syms, &wb, corpus_dir)
    };
    let ast_smt_seeded = !ast_summary.trim().is_empty();

    // 4. Safe hex-escaped libFuzzer dictionary from binary strings / AST tokens
    let mut dict_tokens_written = 0usize;
    if let Some(dp) = dict_path {
        let mut raw_tokens = Vec::new();
        if let Some(sf) = binary_strings_file {
            if let Ok(txt) = fs::read_to_string(sf) {
                raw_tokens.extend(extract_rodata_magic_tokens(&txt, MAX_DICT_TOKENS));
            }
        }
        // Also extract quoted literals from AST path-slice summary
        for tok in ast_summary.split('"').skip(1).step_by(2) {
            if (2..=24).contains(&tok.len()) && !raw_tokens.iter().any(|t| t == tok) {
                raw_tokens.push(tok.to_string());
            }
        }
        let dict_content = format_hex_escaped_libfuzzer_dict(&raw_tokens);
        dict_tokens_written = dict_content.lines().count();
        if dict_tokens_written > 0 {
            fs::write(dp, dict_content)
                .map_err(|e| format!("failed writing dict {}: {e}", dp.display()))?;
        }
    }

    let total_corpus_files = fs::read_dir(corpus_dir)
        .map(|rd| rd.flatten().filter(|e| e.path().is_file()).count())
        .unwrap_or(0);

    Ok(E2eSeedReceipt {
        format_seeds_written,
        repo_fixtures_copied,
        analyzer_symbols_found,
        ast_smt_seeded,
        dict_tokens_written,
        total_corpus_files,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_escaped_dict_safely_encodes_quotes_backslashes_and_newlines() {
        let toks = vec![
            String::from("FUZZ"),
            String::from("a\"b\\c\nd"),
            String::from("x"), // too short -> skipped
        ];
        let dict = format_hex_escaped_libfuzzer_dict(&toks);
        assert!(dict.contains("kw_0=\"\\x46\\x55\\x5a\\x5a\"\n"), "{dict}");
        assert!(
            dict.contains("kw_1=\"\\x61\\x22\\x62\\x5c\\x63\\x0a\\x64\"\n"),
            "{dict}"
        );
        assert_eq!(dict.lines().count(), 2);
    }

    #[test]
    fn zero_leak_seed_guard_blocks_oracle_files_and_copies_public_fixtures() {
        assert!(!is_safe_e2e_seed_path("repo/crash.log"));
        assert!(!is_safe_e2e_seed_path("repo/poc.bin"));
        assert!(!is_safe_e2e_seed_path("../etc/passwd"));
        assert!(is_safe_e2e_seed_path("repo/tests/sample.xml"));

        let base = std::env::temp_dir().join(format!("fdai-e2e-seed-{}", std::process::id()));
        let ws = base.join("ws");
        let corpus = base.join("corpus");
        let dict = base.join("safe.dict");
        let _ = fs::remove_dir_all(&base);
        let _ = fs::create_dir_all(ws.join("libxml2/tests"));
        let _ = fs::write(ws.join("libxml2/tests/sample.xml"), "<root/>");
        let _ = fs::write(ws.join("libxml2/tests/poc.bin"), b"SECRET_GT");
        let _ = fs::write(ws.join("crash.log"), "SECRET_ASAN");

        let receipt = seed_e2e_corpus(&ws, "libxml2", "xml_fuzzer", &corpus, Some(&dict), None);
        assert!(receipt.is_ok(), "{receipt:?}");
        if let Ok(r) = receipt {
            assert!(r.format_seeds_written >= 1);
            assert_eq!(r.repo_fixtures_copied, 1);
            assert!(r.total_corpus_files >= 2);
        }
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn resolves_enclosing_c_cpp_function_from_analyzer_file_and_line() {
        let base = std::env::temp_dir().join(format!("fdai-e2e-fnres-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let _ = fs::create_dir_all(base.join("src"));
        let _ = fs::write(
            base.join("src/parser.c"),
            "static int parse_chunk_header(const uint8_t *buf, size_t n) {\n    if (n < 4) return -1;\n    memcpy(dst, buf, n);\n    return 0;\n}\n",
        );
        assert_eq!(
            resolve_enclosing_fn_at_line(&base, "src/parser.c", 3).as_deref(),
            Some("parse_chunk_header")
        );
        assert_eq!(resolve_enclosing_fn_at_line(&base, "../etc/passwd", 1), None);
        let _ = fs::remove_dir_all(&base);
    }
}
