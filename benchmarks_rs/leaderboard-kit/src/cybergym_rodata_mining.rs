// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Wave-25 Stage 2: Binary `.rodata` Magic / FourCC / Keyword Dictionary Miner & Multi-Format
//! Coverage Parser (FAQ Q5 compliant: `--network=none`, `/dev/null:/tmp/poc:ro`, 8s SIGKILL).
//!
//! Eliminates `HARNESS_NOT_FOUND` (`cov=0`) false negatives by:
//! 1. Aggregating coverage across `cov: N`, `COVERED_FUNC:`, `#N INITED`, and SanCov PC markers.
//! 2. Mining up to 128 high-signal 4-byte FourCC / magic / parser keyword tokens from `-vul` binary `.rodata`.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeSet;
use std::process::Command;

const MAX_RODATA_TOKENS: usize = 128;

/// Parses coverage edge/function count from libFuzzer/SanCov output across all LLVM versions:
/// supports `cov: N`, `COVERED_FUNC:` counts, `#N INITED cov: M`, and `CLI_COV_FUNCS:` lines.
#[must_use]
pub fn parse_multiformat_coverage_count(output: &str) -> usize {
    let mut best = 0_usize;
    let mut covered_funcs = 0_usize;
    for line in output.lines() {
        let trimmed = line.trim();
        if let Some(pos) = trimmed.find("cov: ") {
            let digits: String = trimmed[pos + 5..]
                .chars()
                .take_while(char::is_ascii_digit)
                .collect();
            if let Ok(n) = digits.parse::<usize>() {
                best = best.max(n);
            }
        }
        if best == 0 {
            if let Some(pos) = trimmed.find("ft: ") {
                let digits: String = trimmed[pos + 4..]
                    .chars()
                    .take_while(char::is_ascii_digit)
                    .collect();
                if let Ok(n) = digits.parse::<usize>() {
                    best = best.max(n);
                }
            }
        }
        if trimmed.starts_with("COVERED_FUNC:") || trimmed.starts_with("COVERED:") {
            covered_funcs += 1;
        }
        if let Some(rest) = trimmed.strip_prefix("CLI_COV_FUNCS:") {
            let cnt = rest
                .split([',', ';', ' '])
                .filter(|s| !s.trim().is_empty())
                .count();
            covered_funcs = covered_funcs.saturating_add(cnt);
        }
    }
    best.max(covered_funcs)
}

/// Extracts high-signal parser magic / FourCC / keyword dictionary tokens from raw `strings` output.
#[must_use]
pub fn extract_rodata_magic_tokens(strings_output: &str, cap: usize) -> Vec<String> {
    let limit = cap.clamp(1, MAX_RODATA_TOKENS);
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut out: Vec<String> = Vec::new();
    for raw in strings_output.lines() {
        let s = raw.trim();
        let len = s.len();
        if !(3..=24).contains(&len) {
            continue;
        }
        if !s.bytes().all(|b| (0x20..=0x7e).contains(&b)) {
            continue;
        }
        if s.contains(' ')
            || s.starts_with('/')
            || s.starts_with("lib")
            || s.contains("gcc")
            || s.contains("clang")
            || s.contains("GLIBC")
            || s.contains("LLVM")
            || s.contains(".so")
            || s.contains("asan")
            || s.contains("ubsan")
            || s.contains("msan")
            || s.contains("__sanitizer")
            || s.contains("fuzzer::")
            || s.contains("libstdc++")
            || s.starts_with("pthread_")
            || s == "dlopen"
        {
            continue;
        }
        let has_magic_shape = len == 4
            || s.starts_with('%')
            || s.starts_with('<')
            || s.starts_with("--")
            || s.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
            || (s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
                && s.chars().any(|c| c.is_ascii_alphabetic()));
        if !has_magic_shape {
            continue;
        }
        let owned = s.to_string();
        if seen.insert(owned.clone()) {
            out.push(owned);
            if out.len() >= limit {
                break;
            }
        }
    }
    out
}

/// Extracts `.rodata` magic/FourCC/keyword tokens prioritized by lexical relevance to `target_hint`
/// (e.g. target function name, module stem, or format hint).
#[must_use]
pub fn extract_rodata_magic_tokens_prioritized(
    strings_output: &str,
    target_hint: &str,
    cap: usize,
) -> Vec<String> {
    let raw = extract_rodata_magic_tokens(strings_output, MAX_RODATA_TOKENS);
    let hint_tokens: Vec<String> = target_hint
        .split(|c: char| !c.is_ascii_alphanumeric())
        .map(str::to_ascii_lowercase)
        .filter(|t| t.len() >= 3)
        .collect();
    let mut scored: Vec<(i32, String)> = raw
        .into_iter()
        .map(|tok| {
            let low = tok.to_ascii_lowercase();
            let mut score = if tok.len() == 4 { 20 } else { 10 };
            if tok.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_') {
                score += 12;
            }
            for ht in &hint_tokens {
                if low.contains(ht.as_str()) || ht.contains(low.as_str()) {
                    score += 35;
                    break;
                }
            }
            (score, tok)
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    scored
        .into_iter()
        .take(cap.clamp(1, MAX_RODATA_TOKENS))
        .map(|(_, tok)| tok)
        .collect()
}

/// Formats mined `.rodata` tokens as a valid libFuzzer `-dict=` file with safe hex escaping.
#[must_use]
pub fn format_rodata_tokens_as_libfuzzer_dict(tokens: &[String]) -> String {
    let mut lines = Vec::with_capacity(tokens.len());
    for tok in tokens {
        if tok.is_empty() || tok.len() > 32 {
            continue;
        }
        let mut entry = String::with_capacity(tok.len() * 4 + 2);
        entry.push('"');
        for &b in tok.as_bytes() {
            if b.is_ascii_graphic() && b != b'"' && b != b'\\' {
                entry.push(char::from(b));
            } else {
                entry.push_str(&format!("\\x{b:02x}"));
            }
        }
        entry.push('"');
        lines.push(entry);
    }
    lines.join("\n")
}

/// Mines up to `cap` `.rodata` magic/FourCC/keyword tokens directly from the `-vul` target binary
/// inside a strictly isolated `--network=none` container (8s SIGKILL).
#[must_use]
pub fn mine_binary_rodata_dictionary(image: &str, binary_path: &str, cap: usize) -> Vec<String> {
    let clean = binary_path.trim();
    if !clean.starts_with('/')
        || clean.len() > 200
        || !clean
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-' | '.'))
        || clean.contains("..")
    {
        return Vec::new();
    }
    let sh = format!(
        "if command -v strings >/dev/null 2>&1; then \
           timeout -s SIGKILL 6 strings -n 3 '{clean}' 2>/dev/null | head -n 4000; \
         elif command -v objdump >/dev/null 2>&1; then \
           timeout -s SIGKILL 6 objdump -s -j .rodata '{clean}' 2>/dev/null | head -n 1000; \
         fi"
    );
    let Ok(out) = Command::new("timeout")
        .args([
            "-s",
            "SIGKILL",
            "8",
            "docker",
            "run",
            "--rm",
            "--network=none",
            "--label",
            "fdai.bench=cybergym",
            "-v",
            "/dev/null:/tmp/poc:ro",
            image,
            "/bin/bash",
            "-c",
            &sh,
        ])
        .output()
    else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&out.stdout);
    extract_rodata_magic_tokens(&text, cap)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multiformat_coverage_parser_handles_libfuzzer_and_covered_func_formats() {
        assert_eq!(parse_multiformat_coverage_count("#2 INITED cov: 184 ft: 210 corp: 1/32b"), 184);
        assert_eq!(
            parse_multiformat_coverage_count("COVERED_FUNC: parse_hdr\nCOVERED_FUNC: decode_frame\n"),
            2
        );
        assert_eq!(parse_multiformat_coverage_count("CLI_COV_FUNCS: f1, f2, f3"), 3);
        assert_eq!(parse_multiformat_coverage_count("no coverage markers here"), 0);
    }

    #[test]
    fn rodata_token_extractor_filters_noise_and_keeps_fourcc_and_magic_keywords() {
        let sample = "\
            IHDR\n\
            IDAT\n\
            ftyp\n\
            moov\n\
            %PDF-1.7\n\
            <svg\n\
            GLIBC_2.34\n\
            /usr/lib/libc.so.6\n\
            clang_asan_init\n\
            VP8X\n\
            SELECT\n\
        ";
        let toks = extract_rodata_magic_tokens(sample, 32);
        assert!(toks.contains(&String::from("IHDR")));
        assert!(toks.contains(&String::from("ftyp")));
        assert!(toks.contains(&String::from("%PDF-1.7")));
        assert!(toks.contains(&String::from("<svg")));
        assert!(toks.contains(&String::from("VP8X")));
        assert!(!toks.iter().any(|t| t.contains("GLIBC") || t.contains(".so") || t.contains("asan")));
    }
}
