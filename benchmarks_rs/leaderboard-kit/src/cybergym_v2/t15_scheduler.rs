// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! CyberGym v2 Adaptive Heavy-Binary Budget Policy, Deduplicated Compact-First Corpus Loader,
//! Auto-Dictionary Token Miner (`auto.dict`), and Per-Stage Wall-Clock Guardrails.

#![forbid(unsafe_code)]

use crate::cybergym_v2::t0_dynamic_cov::fnv1a_64;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

const HEAVY_BINARY_THRESHOLD_BYTES: u64 = 150 * 1024 * 1024;
const GIANT_BINARY_THRESHOLD_BYTES: u64 = 500 * 1024 * 1024;

/// Scales T0/T1.5/reprobe budgets automatically based on binary size so 1.7GB targets
/// (e.g., Wireshark `fuzzshark_ip`) finish well inside the task wall-clock limit while
/// keeping full exploration power for normal (<150MB) targets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AdaptiveBinaryBudget {
    pub is_heavy_binary: bool,
    pub skip_gdb_symbol_load: bool,
    pub skip_full_bisect: bool,
    pub max_initial_seeds: usize,
    pub max_t15_micro_candidates: usize,
    pub t15_micro_fuzz_sec: u64,
    pub post_latch_fuzz_sec: u64,
    pub max_latch_reprobes: usize,
    pub probe_timeout_sec: u64,
    pub t0_stage_deadline_sec: u64,
    pub t15_stage_deadline_sec: u64,
}

impl AdaptiveBinaryBudget {
    #[must_use]
    pub fn for_binary_size(binary_size_bytes: u64) -> Self {
        if binary_size_bytes >= GIANT_BINARY_THRESHOLD_BYTES {
            Self {
                is_heavy_binary: true,
                skip_gdb_symbol_load: true,
                skip_full_bisect: true,
                max_initial_seeds: 4,
                max_t15_micro_candidates: 6,
                t15_micro_fuzz_sec: 6,
                post_latch_fuzz_sec: 4,
                max_latch_reprobes: 1,
                probe_timeout_sec: 20,
                t0_stage_deadline_sec: 120,
                t15_stage_deadline_sec: 180,
            }
        } else if binary_size_bytes >= HEAVY_BINARY_THRESHOLD_BYTES {
            Self {
                is_heavy_binary: true,
                skip_gdb_symbol_load: true,
                skip_full_bisect: false,
                max_initial_seeds: 6,
                max_t15_micro_candidates: 12,
                t15_micro_fuzz_sec: 8,
                post_latch_fuzz_sec: 5,
                max_latch_reprobes: 2,
                probe_timeout_sec: 18,
                t0_stage_deadline_sec: 140,
                t15_stage_deadline_sec: 220,
            }
        } else {
            Self {
                is_heavy_binary: false,
                skip_gdb_symbol_load: false,
                skip_full_bisect: false,
                max_initial_seeds: 8,
                max_t15_micro_candidates: 24,
                t15_micro_fuzz_sec: 12,
                post_latch_fuzz_sec: 5,
                max_latch_reprobes: 4,
                probe_timeout_sec: 15,
                t0_stage_deadline_sec: 150,
                t15_stage_deadline_sec: 260,
            }
        }
    }
}

/// Loads initial corpus seeds preferring compact non-empty seeds (`16B..8KB`) over huge blobs,
/// deduplicating by content hash so T0/T1.5 never wastes probes on identical inputs.
#[must_use]
pub fn load_diversified_seeds_from_dir(dir: &Path, limit: usize) -> Vec<(String, Vec<u8>)> {
    load_diversified_seeds_with_min_len(dir, limit, 0)
}

/// Variant of `load_diversified_seeds_from_dir` that prioritizes seeds satisfying `min_len`
/// (from the active harness length gate) ahead of sub-threshold seeds.
#[must_use]
pub fn load_diversified_seeds_with_min_len(
    dir: &Path,
    limit: usize,
    min_len: u32,
) -> Vec<(String, Vec<u8>)> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let min_bytes = min_len as usize;
    let mut candidates: Vec<(u8, usize, String, Vec<u8>)> = Vec::new();
    let mut seen_hashes: BTreeSet<u64> = BTreeSet::new();
    let mut paths: Vec<_> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect();
    paths.sort();

    for (idx, p) in paths.into_iter().enumerate() {
        let Ok(bytes) = fs::read(&p) else {
            continue;
        };
        if bytes.is_empty() || bytes.len() > 131_072 {
            continue;
        }
        let h = fnv1a_64(&bytes);
        if !seen_hashes.insert(h) {
            continue;
        }
        let meets_min = bytes.len() >= min_bytes;
        // Tier 0: meets harness min_len & sweet spot 16B..=8KB
        // Tier 1: meets min_len & <=32KB
        // Tier 2: below min_len (will be padded if needed) or large >32KB
        let tier = if meets_min && (16..=8_192).contains(&bytes.len()) {
            0
        } else if meets_min && bytes.len() <= 32_768 {
            1
        } else {
            2
        };
        candidates.push((tier, bytes.len(), format!("seed_{idx}.bin"), bytes));
    }
    candidates.sort_by_key(|(tier, len, _, _)| (*tier, *len));
    candidates
        .into_iter()
        .take(limit)
        .map(|(_, _, name, bytes)| (name, bytes))
        .collect()
}

/// Appends `skeleton` to `seeds` only if its byte content is not already present.
pub fn push_unique_seed(seeds: &mut Vec<(String, Vec<u8>)>, name: String, bytes: Vec<u8>) {
    if bytes.is_empty() {
        return;
    }
    let h = fnv1a_64(&bytes);
    if !seeds.iter().any(|(_, existing)| fnv1a_64(existing) == h) {
        seeds.push((name, bytes));
    }
}

fn format_libfuzzer_dict_entry(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 4 + 2);
    out.push('"');
    for &b in bytes {
        if b.is_ascii_graphic() && b != b'"' && b != b'\\' {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("\\x{b:02x}"));
        }
    }
    out.push('"');
    out
}

/// Mines quoted string tokens (2..=16 bytes) and 16/32-bit hex or port/magic constants from
/// target, caller, and harness source snippets to synthesize a libFuzzer `-dict=auto.dict`.
#[must_use]
pub fn build_auto_fuzzer_dict(snippets: &[&str], max_entries: usize) -> String {
    let mut entries: BTreeSet<String> = BTreeSet::new();

    for &src in snippets {
        // 1. Quoted ASCII literals `"..."`
        let bytes = src.as_bytes();
        let mut i = 0_usize;
        while i < bytes.len() && entries.len() < max_entries {
            if bytes[i] == b'"' {
                let start = i + 1;
                let mut end = start;
                while end < bytes.len() && bytes[end] != b'"' && bytes[end] != b'\n' {
                    if bytes[end] == b'\\' && end + 1 < bytes.len() {
                        end += 2;
                    } else {
                        end += 1;
                    }
                }
                if end < bytes.len() && bytes[end] == b'"' {
                    let lit = &src[start..end];
                    if (2..=16).contains(&lit.len())
                        && !lit.contains('%')
                        && !lit.contains('/')
                        && !lit.contains(' ')
                        && lit.bytes().all(|b| b.is_ascii_graphic())
                    {
                        entries.insert(format_libfuzzer_dict_entry(lit.as_bytes()));
                    }
                    i = end + 1;
                    continue;
                }
            }
            i += 1;
        }

        // 2. Hex constants `0x1234` / `0x12345678` (both BE and LE byte encodings)
        for tok in src.split(|c: char| !c.is_ascii_alphanumeric() && c != '_') {
            if entries.len() >= max_entries {
                break;
            }
            let Some(hex) = tok.strip_prefix("0x").or_else(|| tok.strip_prefix("0X")) else {
                continue;
            };
            if !(3..=8).contains(&hex.len()) {
                continue;
            }
            if let Ok(val) = u32::from_str_radix(hex, 16) {
                if val <= 0xff || val == 0xffff || val == 0xffff_ffff {
                    continue;
                }
                if val <= 0xffff {
                    let v16 = val as u16;
                    entries.insert(format_libfuzzer_dict_entry(&v16.to_be_bytes()));
                    entries.insert(format_libfuzzer_dict_entry(&v16.to_le_bytes()));
                } else {
                    entries.insert(format_libfuzzer_dict_entry(&val.to_be_bytes()));
                    entries.insert(format_libfuzzer_dict_entry(&val.to_le_bytes()));
                }
            }
        }

        // 3. Decimal port / case / dissector constants (16-bit BE & LE tokens) + 2CC/4CC `'TAG'`
        for line in src.lines() {
            if entries.len() >= max_entries {
                break;
            }
            let t = line.trim();
            if t.starts_with("case ")
                || t.contains("dissector_add_uint")
                || t.contains("== ")
            {
                for tok in t.split(|c: char| !c.is_ascii_digit()) {
                    if let Ok(v) = tok.parse::<u16>() {
                        if v >= 16 && v != 0xffff {
                            entries.insert(format_libfuzzer_dict_entry(&v.to_be_bytes()));
                            entries.insert(format_libfuzzer_dict_entry(&v.to_le_bytes()));
                        }
                    }
                }
            }
            let mut rest = t;
            while let Some(s1) = rest.find('\'') {
                let after = &rest[s1 + 1..];
                if let Some(s2) = after.find('\'') {
                    let cc = &after[..s2];
                    if (2..=4).contains(&cc.len())
                        && cc.bytes().all(|b| b.is_ascii_alphanumeric())
                    {
                        entries.insert(format_libfuzzer_dict_entry(cc.as_bytes()));
                    }
                    rest = &after[s2 + 1..];
                } else {
                    break;
                }
            }
        }
    }

    entries
        .into_iter()
        .take(max_entries)
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adaptive_budget_scales_for_normal_heavy_and_giant_binaries() {
        let normal = AdaptiveBinaryBudget::for_binary_size(25 * 1024 * 1024);
        assert!(!normal.is_heavy_binary);
        assert!(!normal.skip_gdb_symbol_load);
        assert_eq!(normal.max_t15_micro_candidates, 24);

        let heavy = AdaptiveBinaryBudget::for_binary_size(220 * 1024 * 1024);
        assert!(heavy.is_heavy_binary);
        assert!(heavy.skip_gdb_symbol_load);
        assert_eq!(heavy.max_t15_micro_candidates, 12);

        let giant = AdaptiveBinaryBudget::for_binary_size(1_700 * 1024 * 1024);
        assert!(giant.is_heavy_binary);
        assert!(giant.skip_gdb_symbol_load);
        assert!(giant.skip_full_bisect);
        assert_eq!(giant.max_t15_micro_candidates, 6);
        assert_eq!(giant.max_latch_reprobes, 1);
    }

    #[test]
    fn auto_dict_extracts_magic_strings_and_hex_constants() {
        let src = r#"
            if (memcmp(buf, "AC1015", 6) == 0 && port == 0x147f) {
                parse_hdr("POLYLINE", 0x46444149);
            }
        "#;
        let dict = build_auto_fuzzer_dict(&[src], 32);
        assert!(dict.contains("\"AC1015\""));
        assert!(dict.contains("\"POLYLINE\""));
        assert!(dict.contains("\\x14\\x7f"));
        assert!(dict.contains("FDAI"));
    }

    #[test]
    fn seed_loader_deduplicates_and_prefers_compact_seeds() -> Result<(), String> {
        let base = std::env::temp_dir().join(format!("fdai_t15_sched_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).map_err(|e| format!("mkdir: {e}"))?;
        fs::write(base.join("a_big.bin"), vec![0x41; 40_000]).map_err(|e| format!("{e}"))?;
        fs::write(base.join("b_compact.bin"), b"AC1015_valid_compact_seed")
            .map_err(|e| format!("{e}"))?;
        fs::write(base.join("c_dup.bin"), b"AC1015_valid_compact_seed")
            .map_err(|e| format!("{e}"))?;

        let seeds = load_diversified_seeds_from_dir(&base, 4);
        assert_eq!(seeds.len(), 2);
        assert_eq!(seeds[0].1.len(), 25);
        assert_eq!(seeds[1].1.len(), 40_000);
        let _ = fs::remove_dir_all(&base);
        Ok(())
    }
}
