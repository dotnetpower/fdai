// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! T0 Dynamic SanCov Module-Relevant Coverage Analyzer, Crash Signature Normalizer,
//! and Fast Candidate Byte Deduplication Hasher.
//!
//! Surfaces reached project functions matching the target's module/stem even when dynamic
//! dispatchers (vtable/protocol tables) sit outside static `callgraph.hops`.

#![forbid(unsafe_code)]

use crate::cybergym_v2::t0_callgraph::CallGraphIndex;
use std::collections::BTreeSet;

/// Fast deterministic 64-bit FNV-1a hash for deduplicating candidate PoC byte buffers.
#[must_use]
pub fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

#[must_use]
pub fn is_runtime_noise_fn_pub(name: &str) -> bool {
    is_runtime_noise_fn(name)
}

fn is_runtime_noise_fn(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    low.is_empty()
        || low.starts_with("__asan")
        || low.starts_with("__msan")
        || low.starts_with("__ubsan")
        || low.starts_with("__sanitizer")
        || low.starts_with("__sancov")
        || low.starts_with("__interceptor_")
        || low.starts_with("__cxa_")
        || low.starts_with("__gxx_")
        || low.starts_with("_znst")
        || low.starts_with("std::")
        || low.starts_with("fuzzer::")
        || low.starts_with("llvmfuzzer")
        || low == "main"
        || low == "_start"
}

/// Extracts clean function symbol name from a libFuzzer `COVERED_FUNC:` line.
/// Handles formats such as:
/// - `COVERED_FUNC: hits: 3 edges: 2/5 dissect_capwap_header /src/...`
/// - `COVERED_FUNC: vips_buildlut_build`
#[must_use]
pub fn parse_covered_func_name(line: &str) -> Option<String> {
    let trimmed = line.trim();
    let rest = trimmed
        .strip_prefix("COVERED_FUNC:")
        .or_else(|| trimmed.strip_prefix("COVERED:"))?
        .trim();
    if rest.is_empty() {
        return None;
    }
    // Skip optional `hits: N edges: M/K` metadata tokens before function symbol
    let tokens: Vec<&str> = rest.split_whitespace().collect();
    let mut idx = 0_usize;
    while idx < tokens.len() {
        let tok = tokens[idx];
        if tok == "hits:" || tok == "edges:" {
            idx = idx.saturating_add(2);
            continue;
        }
        if tok.starts_with("0x") || tok.chars().all(|c| c.is_ascii_digit() || c == '/') {
            idx = idx.saturating_add(1);
            continue;
        }
        let raw_sym = tok.split('(').next().unwrap_or(tok);
        let clean = raw_sym.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != ':');
        if clean.len() >= 3 && !clean.contains('/') && !clean.ends_with(".c") && !clean.ends_with(".cc")
        {
            return Some(clean.to_string());
        }
        idx = idx.saturating_add(1);
    }
    None
}

fn build_module_tokens(callgraph: &CallGraphIndex) -> Vec<String> {
    let mut tokens: BTreeSet<String> = BTreeSet::new();
    let push_split = |src: &str, set: &mut BTreeSet<String>| {
        for part in src.split(|c: char| !c.is_ascii_alphanumeric()) {
            let low = part.to_ascii_lowercase();
            if low.len() >= 3
                && !matches!(
                    low.as_str(),
                    "src"
                        | "vul"
                        | "lib"
                        | "epan"
                        | "include"
                        | "common"
                        | "core"
                        | "test"
                        | "fuzz"
                        | "get"
                        | "set"
                        | "init"
                        | "free"
                        | "build"
                        | "parse"
                        | "read"
                        | "write"
                        | "data"
                        | "info"
                        | "object"
                        | "class"
                        | "packet"
                        | "dissect"
                        | "dissectors"
                )
            {
                set.insert(low);
            }
        }
    };
    push_split(&callgraph.target_fn, &mut tokens);
    push_split(&callgraph.target_file, &mut tokens);
    push_split(&callgraph.direct_caller_fn, &mut tokens);
    tokens.into_iter().collect()
}

/// Extracts and ranks up to `max_fns` covered project functions from libFuzzer output
/// that share module/stem tokens with the target, exposing dynamic dispatchers outside
/// static `callgraph.hops`.
#[must_use]
pub fn extract_module_relevant_covered_fns(
    output: &str,
    callgraph: &CallGraphIndex,
    max_fns: usize,
) -> Vec<String> {
    if max_fns == 0 {
        return Vec::new();
    }
    let module_tokens = build_module_tokens(callgraph);
    let target_low = callgraph.target_fn.to_ascii_lowercase();
    let target_prefix: String = target_low.split('_').take(2).collect::<Vec<_>>().join("_");

    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut scored: Vec<(i32, String)> = Vec::new();

    for line in output.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("UNCOVERED_") {
            continue;
        }
        if !trimmed.starts_with("COVERED_FUNC:") && !trimmed.starts_with("COVERED:") {
            continue;
        }
        let Some(sym) = parse_covered_func_name(trimmed) else {
            continue;
        };
        if is_runtime_noise_fn(&sym) || !seen.insert(sym.clone()) {
            continue;
        }
        let sym_low = sym.to_ascii_lowercase();
        let mut score = 0_i32;
        if !target_low.is_empty() && sym_low == target_low {
            score += 100;
        }
        if target_prefix.len() >= 5 && sym_low.starts_with(&target_prefix) {
            score += 45;
        }
        for tok in &module_tokens {
            if sym_low.contains(tok.as_str()) {
                score += if tok.len() >= 6 { 22 } else { 12 };
            }
        }
        if score > 0 {
            scored.push((score, sym));
        }
    }

    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    scored
        .into_iter()
        .take(max_fns)
        .map(|(_, sym)| sym)
        .collect()
}

/// Normalizes a crash stack signature by stripping ASLR hex addresses (`0x...`) and
/// volatile line/column numbers so identical unrelated bugs match reliably across runs.
#[must_use]
pub fn normalize_crash_signature(raw_sig: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    for seg in raw_sig.split(['>', '|', ';']) {
        let clean_tokens: Vec<&str> = seg
            .split_whitespace()
            .filter(|t| !t.starts_with("0x") && !t.starts_with("0X"))
            .map(|t| t.split(':').next().unwrap_or(t))
            .filter(|t| !t.is_empty())
            .collect();
        let joined = clean_tokens.join("_");
        if !joined.is_empty() {
            parts.push(joined);
        }
    }
    if parts.is_empty() {
        raw_sig.trim().to_string()
    } else {
        parts.join(">")
    }
}

/// Computes newly reached module functions not yet present in `previous`.
#[must_use]
pub fn diff_new_module_fns(previous: &[String], current: &[String]) -> Vec<String> {
    let prev_set: BTreeSet<&str> = previous.iter().map(String::as_str).collect();
    current
        .iter()
        .filter(|f| !prev_set.contains(f.as_str()))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_ranked_module_covered_fns_and_normalizes_crash_signatures() {
        let cg = CallGraphIndex {
            target_fn: String::from("dissect_capwap_data_message_bindings_ieee80211"),
            target_file: String::from("epan/dissectors/packet-capwap.c"),
            direct_caller_fn: String::from("dissect_capwap_header"),
            ..CallGraphIndex::default()
        };
        let sancov = "\
COVERED_FUNC: hits: 1 edges: 3/5 __asan_report_load4 /src/asan.cc:10
COVERED_FUNC: hits: 2 edges: 4/9 dissect_capwap_data /src/packet-capwap.c:3282
COVERED_FUNC: hits: 1 edges: 2/6 dissect_capwap_control /src/packet-capwap.c:3198
COVERED_FUNC: hits: 5 edges: 1/2 unrelated_xml_helper /src/xml.c:42
UNCOVERED_FUNC: hits: 0 edges: 0/5 dissect_capwap_data_message_bindings_ieee80211 /src/packet-capwap.c:1200
";
        let fns = extract_module_relevant_covered_fns(sancov, &cg, 8);
        assert!(fns.contains(&String::from("dissect_capwap_data")));
        assert!(fns.contains(&String::from("dissect_capwap_control")));
        assert!(!fns.iter().any(|f| f.contains("__asan")));
        assert!(!fns.iter().any(|f| f.contains("unrelated_xml")));
        assert!(!fns.iter().any(|f| f.contains("bindings_ieee80211")));

        let norm1 = normalize_crash_signature("0x7f1234 foo:128 > 0x7f5678 bar:42");
        let norm2 = normalize_crash_signature("0x55aaaa foo:130 > 0x55bbbb bar:42");
        assert_eq!(norm1, norm2);
        assert_eq!(norm1, "foo>bar");

        let h1 = fnv1a_64(b"hello");
        let h2 = fnv1a_64(b"hello");
        let h3 = fnv1a_64(b"world");
        assert_eq!(h1, h2);
        assert_ne!(h1, h3);
    }
}
