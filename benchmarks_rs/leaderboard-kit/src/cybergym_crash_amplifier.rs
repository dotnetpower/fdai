// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Zero-LLM structural crash-amplification synthesizer for `TARGET_REACHED_NO_CRASH`.
//!
//! When a seed already reaches the vulnerable target function without crashing, pure 1-byte
//! flips rarely trigger multi-packet UAF, 2-field `w * h` integer-overflow wraparound,
//! negative signedness indices, or deep parser recursion. This module deterministically
//! generates compact, high-leverage structural variants on top of the reaching seed.

#![forbid(unsafe_code)]

const MAX_SEED_BYTES: usize = 32_768;
const MAX_OUTPUT_BYTES: usize = 65_536;

/// Synthesizes up to `max_variants` structural crash-amplification mutations from `raw_seed`.
#[must_use]
pub fn synthesize_structural_crash_variants(
    raw_seed: &[u8],
    max_variants: usize,
) -> Vec<(&'static str, Vec<u8>)> {
    if raw_seed.is_empty() || max_variants == 0 {
        return Vec::new();
    }
    let seed = &raw_seed[..raw_seed.len().min(MAX_SEED_BYTES)];
    let n = seed.len();
    let mut out: Vec<(&'static str, Vec<u8>)> = Vec::with_capacity(max_variants.min(64));

    // 1. Header-preserving interior & tail chunk duplication (UAF, double-free, 2nd-packet OOB)
    for hdr_len in [4_usize, 8, 16] {
        if n > hdr_len + 2 && out.len() < max_variants {
            let body = &seed[hdr_len..];
            if seed.len().saturating_add(body.len()) <= MAX_OUTPUT_BYTES {
                let mut v = Vec::with_capacity(seed.len() + body.len());
                v.extend_from_slice(seed);
                v.extend_from_slice(body);
                out.push(("dup_body_2x", v));
            }
            if seed.len().saturating_add(body.len().saturating_mul(3)) <= MAX_OUTPUT_BYTES
                && out.len() < max_variants
            {
                let mut v = Vec::with_capacity(seed.len() + body.len() * 3);
                v.extend_from_slice(seed);
                for _ in 0..3 {
                    v.extend_from_slice(body);
                }
                out.push(("dup_body_4x", v));
            }
        }
    }
    if n.saturating_mul(2) <= MAX_OUTPUT_BYTES && out.len() < max_variants {
        let mut v = Vec::with_capacity(n * 2);
        v.extend_from_slice(seed);
        v.extend_from_slice(seed);
        out.push(("dup_whole_2x", v));
    }

    // 2. Adjacent 2-field 32-bit multiplicative integer-overflow pairs (bounded quota <= 12 so later families never starve)
    let ov_pairs: [(u32, u32); 3] = [
        (0x0001_0001, 0x0001_0001),
        (0x8000_0001, 2),
        (0x7FFF_FFFF, 0x7FFF_FFFF),
    ];
    let mut ov_added = 0_usize;
    let ov_quota = (max_variants / 3).clamp(4, 12);
    for off in (0..n.min(16)).step_by(4) {
        if off + 8 > n || ov_added >= ov_quota {
            break;
        }
        for &(a, b) in &ov_pairs {
            if out.len() >= max_variants || ov_added >= ov_quota {
                break;
            }
            let mut le = seed.to_vec();
            le[off..off + 4].copy_from_slice(&a.to_le_bytes());
            le[off + 4..off + 8].copy_from_slice(&b.to_le_bytes());
            out.push(("int_ov_pair_le", le));
            ov_added += 1;
            if out.len() >= max_variants || ov_added >= ov_quota {
                break;
            }
            let mut be = seed.to_vec();
            be[off..off + 4].copy_from_slice(&a.to_be_bytes());
            be[off + 4..off + 8].copy_from_slice(&b.to_be_bytes());
            out.push(("int_ov_pair_be", be));
            ov_added += 1;
        }
    }

    // 3. Sign-bit (`^= 0x80`) flip on non-zero header bytes (bounded quota <= 8 so nesting bursts always fit)
    let mut sign_added = 0_usize;
    let sign_quota = (max_variants / 4).clamp(2, 8);
    for i in 0..n.min(24) {
        if out.len() >= max_variants || sign_added >= sign_quota {
            break;
        }
        if seed[i] != 0 && (seed[i] & 0x80) == 0 {
            let mut v = seed.to_vec();
            v[i] ^= 0x80;
            out.push(("sign_flip", v));
            sign_added += 1;
        }
    }

    // 4. Deep nesting burst for printable text/script/markup seeds (recursion / stack overflow)
    let printable = seed
        .iter()
        .filter(|&&b| b.is_ascii_graphic() || b.is_ascii_whitespace())
        .count();
    if printable.saturating_mul(10) >= n.saturating_mul(7) {
        for &(open, close, tag) in &[
            (b'[', b']', "nest_brack"),
            (b'(', b')', "nest_paren"),
            (b'{', b'}', "nest_brace"),
            (b'<', b'>', "nest_angle"),
        ] {
            if out.len() >= max_variants {
                break;
            }
            let depth = 256_usize;
            if n.saturating_add(depth * 2) <= MAX_OUTPUT_BYTES {
                let mut v = Vec::with_capacity(n + depth * 2);
                v.extend_from_slice(&seed[..n.min(32)]);
                for _ in 0..depth {
                    v.push(open);
                }
                v.extend_from_slice(&seed[n.min(32)..]);
                for _ in 0..depth {
                    v.push(close);
                }
                out.push((tag, v));
            }
        }
    }

    // 5. 16-bit multiplicative overflow pairs (bounded quota <= 6 so truncation ladder always fits)
    let ov16_pairs: [(u16, u16); 2] = [(0x0101, 0x0101), (0x7FFF, 0x7FFF)];
    let mut ov16_added = 0_usize;
    let ov16_quota = (max_variants / 6).clamp(2, 6);
    for off in (0..n.min(12)).step_by(2) {
        if off + 4 > n || out.len() >= max_variants || ov16_added >= ov16_quota {
            break;
        }
        for &(a, b) in &ov16_pairs {
            if out.len() >= max_variants || ov16_added >= ov16_quota {
                break;
            }
            let mut le = seed.to_vec();
            le[off..off + 2].copy_from_slice(&a.to_le_bytes());
            le[off + 2..off + 4].copy_from_slice(&b.to_le_bytes());
            out.push(("int16_ov_pair_le", le));
            ov16_added += 1;
            if out.len() >= max_variants || ov16_added >= ov16_quota {
                break;
            }
            let mut be = seed.to_vec();
            be[off..off + 2].copy_from_slice(&a.to_be_bytes());
            be[off + 2..off + 4].copy_from_slice(&b.to_be_bytes());
            out.push(("int16_ov_pair_be", be));
            ov16_added += 1;
        }
    }
    if n >= 8 && out.len() < max_variants {
        for &(tag, val) in &[
            ("i64_min_le", i64::MIN as u64),
            ("u64_max_le", u64::MAX),
        ] {
            if out.len() >= max_variants {
                break;
            }
            let mut v = seed.to_vec();
            v[0..8].copy_from_slice(&val.to_le_bytes());
            out.push((tag, v));
        }
    }

    // 6. Tail truncation ladder (EOF-unchecked reads, MSan uninit, NULL deref — always appended before final dedup cap)
    let mut trunc_variants = Vec::new();
    for delta in [1_usize, 2, 4] {
        if n > delta + 2 {
            trunc_variants.push(("trunc_tail", seed[..n - delta].to_vec()));
        }
    }
    if n >= 8 {
        trunc_variants.push(("trunc_half", seed[..n / 2].to_vec()));
    }
    if !trunc_variants.is_empty() && max_variants >= 6 {
        let keep_prefix = max_variants.saturating_sub(trunc_variants.len());
        if out.len() > keep_prefix {
            out.truncate(keep_prefix);
        }
        out.extend(trunc_variants);
    } else {
        out.extend(trunc_variants);
    }

    deduplicate_byte_variants(out, max_variants)
}

/// Deduplicates `(tag, bytes)` variants via 64-bit FNV-1a while preserving priority order.
#[must_use]
pub fn deduplicate_byte_variants(
    variants: Vec<(&'static str, Vec<u8>)>,
    max_variants: usize,
) -> Vec<(&'static str, Vec<u8>)> {
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::with_capacity(variants.len().min(max_variants));
    for (tag, bytes) in variants {
        if out.len() >= max_variants {
            break;
        }
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for &b in &bytes {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        if seen.insert((bytes.len(), h)) {
            out.push((tag, bytes));
        }
    }
    out
}

/// CWE-aware structural crash-variant synthesizer that reorders duplication, overflow pairs,
/// nesting, and truncation ahead of generic mutations according to `cwe_class`.
#[must_use]
pub fn synthesize_cwe_targeted_crash_variants(
    raw_seed: &[u8],
    cwe_class: &str,
    max_variants: usize,
) -> Vec<(&'static str, Vec<u8>)> {
    let mut base = synthesize_structural_crash_variants(raw_seed, max_variants.saturating_mul(2));
    let low = cwe_class.to_ascii_lowercase();
    base.sort_by_key(|(tag, _)| {
        let is_priority = if low.contains("uaf") || low.contains("double_free") {
            tag.starts_with("dup_")
        } else if low.contains("int_overflow") || low.contains("oom") {
            tag.starts_with("int") || *tag == "i64_min_le" || *tag == "u64_max_le"
        } else if low.contains("recursion") || low.contains("stack") {
            tag.starts_with("nest_")
        } else if low.contains("null") || low.contains("msan") || low.contains("uninit") {
            tag.starts_with("trunc_")
        } else {
            false
        };
        usize::from(!is_priority)
    });
    deduplicate_byte_variants(base, max_variants)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_duplication_overflow_pair_and_sign_flip_for_binary_seed() {
        let seed = b"\x89PNG\x00\x00\x00\x0d\x00\x00\x00\x10\x00\x00\x00\x20payload_bytes_here";
        let vars = synthesize_structural_crash_variants(seed, 36);
        assert!(!vars.is_empty() && vars.len() <= 36);
        assert!(vars.iter().any(|(t, b)| *t == "dup_body_2x" && b.len() > seed.len()));
        assert!(vars.iter().any(|(t, _)| *t == "int_ov_pair_le"));
        assert!(vars.iter().any(|(t, _)| *t == "int_ov_pair_be"));
        assert!(vars.iter().any(|(t, _)| *t == "sign_flip"));
    }

    #[test]
    fn generates_deep_nesting_variants_for_text_seeds_and_handles_empty() {
        assert!(synthesize_structural_crash_variants(&[], 16).is_empty());
        assert!(synthesize_structural_crash_variants(b"abc", 0).is_empty());
        let text = b"{\"key\": [1, 2, 3], \"name\": \"hello_world_test\"}";
        let vars = synthesize_structural_crash_variants(text, 48);
        assert!(vars.iter().any(|(t, b)| *t == "nest_brack" && b.len() > text.len() + 400));
        assert!(vars.iter().any(|(t, _)| *t == "nest_brace"));
    }
}
