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

    out.truncate(max_variants);
    out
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
