// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Compile-time one-way rolling digest matcher for high-signal threat indicators.
//!
//! Evaluates dual independent 64-bit polynomial digests (128-bit effective digest) and a
//! scrambled 4-byte prefix hash at compile time via `const fn` so source rules stay readable
//! and auditable while compiled release binaries do not embed raw offensive tool/module
//! command strings in `.rdata` (preventing static AV/Defender false positives on defensive
//! DFIR binaries). No strings are ever obfuscated or reconstructed at runtime.
//!
//! Substring scanning uses a single-pass 4-byte sliding window with a stack-allocated
//! 1024-bit prefix bloom filter so multi-pattern scans run in O(haystack.len()) instead
//! of O(patterns * haystack.len()).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

const BASE_1: u64 = 0x0000_0100_0000_01b3;
const BASE_2: u64 = 0x9e37_79b9_7f4a_7c15;

#[inline]
pub const fn ascii_lower_u8(b: u8) -> u8 {
    if b >= b'A' && b <= b'Z' {
        b + 32
    } else {
        b
    }
}

#[inline]
const fn ascii_lower_val(b: u8) -> u64 {
    (ascii_lower_u8(b) as u64) + 1
}

/// Bijective 32-bit avalanche mixer for 4-byte sliding windows.
/// Used both at compile time (producing opaque integer constants with zero plaintext bytes
/// in `.rdata`) and at runtime for single-pass prefix filtering.
#[inline]
#[must_use]
pub const fn mix_prefix4(w: u32) -> u32 {
    let mut x = w ^ (w >> 16);
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^ (x >> 16)
}

/// Compute `mix_prefix4` on the first 4 ASCII-lowercased bytes of `bytes`.
/// Returns `0` when `bytes.len() < 4`.
#[inline]
#[must_use]
pub const fn prefix4_mix_of(bytes: &[u8]) -> u32 {
    if bytes.len() < 4 {
        return 0;
    }
    let w = ((ascii_lower_u8(bytes[0]) as u32) << 24)
        | ((ascii_lower_u8(bytes[1]) as u32) << 16)
        | ((ascii_lower_u8(bytes[2]) as u32) << 8)
        | (ascii_lower_u8(bytes[3]) as u32);
    mix_prefix4(w)
}

/// Compile-time one-way rolling digest of an ASCII case-insensitive indicator pattern.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IndicatorDigest {
    pub len: usize,
    pub h1: u64,
    pub h2: u64,
    pub pow1: u64,
    pub pow2: u64,
    pub prefix4_mix: u32,
}

impl IndicatorDigest {
    /// Computes the dual 64-bit digest and 4-byte prefix mixer of `bytes` (ASCII-lowercased)
    /// at compile time.
    #[must_use]
    pub const fn from_ascii(bytes: &[u8]) -> Self {
        let len = bytes.len();
        if len == 0 {
            return Self {
                len: 0,
                h1: 0,
                h2: 0,
                pow1: 1,
                pow2: 1,
                prefix4_mix: 0,
            };
        }
        let mut h1: u64 = 0;
        let mut h2: u64 = 0;
        let mut pow1: u64 = 1;
        let mut pow2: u64 = 1;
        let mut i = 0;
        while i < len {
            let v = ascii_lower_val(bytes[i]);
            h1 = h1.wrapping_mul(BASE_1).wrapping_add(v);
            h2 = h2.wrapping_mul(BASE_2).wrapping_add(v);
            if i + 1 < len {
                pow1 = pow1.wrapping_mul(BASE_1);
                pow2 = pow2.wrapping_mul(BASE_2);
            }
            i += 1;
        }
        Self {
            len,
            h1,
            h2,
            pow1,
            pow2,
            prefix4_mix: prefix4_mix_of(bytes),
        }
    }
}

/// Evaluates an ASCII case-insensitive indicator pattern into a compile-time `IndicatorDigest`
/// constant so the literal bytes are folded at compile time and never emitted into `.rdata`.
#[macro_export]
macro_rules! indicator_digest {
    ($lit:literal) => {
        const {
            $crate::subscription_security_shield::threat_signature_engine::indicator_digest::IndicatorDigest::from_ascii(
                $lit.as_bytes(),
            )
        }
    };
}

#[inline]
fn slice_matches_digest(slice: &[u8], target: &IndicatorDigest) -> bool {
    let mut h1: u64 = 0;
    let mut h2: u64 = 0;
    for &b in slice {
        let v = ascii_lower_val(b);
        h1 = h1.wrapping_mul(BASE_1).wrapping_add(v);
        h2 = h2.wrapping_mul(BASE_2).wrapping_add(v);
    }
    h1 == target.h1 && h2 == target.h2
}

fn contains_short_digest(bytes: &[u8], needle: &IndicatorDigest) -> bool {
    let k = needle.len;
    if k == 0 || bytes.len() < k {
        return false;
    }
    let mut h1: u64 = 0;
    let mut h2: u64 = 0;
    for &b in &bytes[..k] {
        let v = ascii_lower_val(b);
        h1 = h1.wrapping_mul(BASE_1).wrapping_add(v);
        h2 = h2.wrapping_mul(BASE_2).wrapping_add(v);
    }
    if h1 == needle.h1 && h2 == needle.h2 {
        return true;
    }
    for i in k..bytes.len() {
        let old_v = ascii_lower_val(bytes[i - k]);
        let new_v = ascii_lower_val(bytes[i]);
        h1 = h1
            .wrapping_sub(old_v.wrapping_mul(needle.pow1))
            .wrapping_mul(BASE_1)
            .wrapping_add(new_v);
        h2 = h2
            .wrapping_sub(old_v.wrapping_mul(needle.pow2))
            .wrapping_mul(BASE_2)
            .wrapping_add(new_v);
        if h1 == needle.h1 && h2 == needle.h2 {
            return true;
        }
    }
    false
}

/// Returns `true` if `haystack` contains a substring matching `needle` (ASCII case-insensitive)
/// in O(haystack.len()) time without allocating or reconstructing any pattern string.
#[must_use]
pub fn contains_digest(haystack: &str, needle: &IndicatorDigest) -> bool {
    let k = needle.len;
    let bytes = haystack.as_bytes();
    if k == 0 || bytes.len() < k {
        return false;
    }
    if k < 4 {
        return contains_short_digest(bytes, needle);
    }
    let last_end = bytes.len() - k + 4;
    let mut w: u32 = ((ascii_lower_u8(bytes[0]) as u32) << 16)
        | ((ascii_lower_u8(bytes[1]) as u32) << 8)
        | (ascii_lower_u8(bytes[2]) as u32);
    for (i, &b) in bytes[3..last_end].iter().enumerate() {
        w = (w << 8) | (ascii_lower_u8(b) as u32);
        if mix_prefix4(w) == needle.prefix4_mix && slice_matches_digest(&bytes[i..i + k], needle) {
            return true;
        }
    }
    false
}

/// Returns `true` if `haystack` contains any of `needles` (ASCII case-insensitive)
/// using a single-pass 1024-bit 4-byte prefix bloom filter.
#[must_use]
pub fn contains_any_digest(haystack: &str, needles: &[IndicatorDigest]) -> bool {
    if needles.is_empty() {
        return false;
    }
    if needles.len() == 1 {
        return contains_digest(haystack, &needles[0]);
    }
    let bytes = haystack.as_bytes();
    if bytes.is_empty() {
        return false;
    }

    let mut mask = [0u64; 16];
    let mut min_long_len = usize::MAX;
    let mut has_short = false;
    for n in needles {
        if n.len == 0 {
            continue;
        }
        if n.len < 4 {
            has_short = true;
        } else {
            if n.len < min_long_len {
                min_long_len = n.len;
            }
            let slot = (n.prefix4_mix >> 22) as usize;
            mask[slot >> 6] |= 1u64 << (slot & 63);
        }
    }

    if has_short {
        for n in needles {
            if n.len > 0 && n.len < 4 && contains_short_digest(bytes, n) {
                return true;
            }
        }
    }

    if min_long_len == usize::MAX || bytes.len() < min_long_len {
        return false;
    }

    let last_end = bytes.len() - min_long_len + 4;
    let mut w: u32 = ((ascii_lower_u8(bytes[0]) as u32) << 16)
        | ((ascii_lower_u8(bytes[1]) as u32) << 8)
        | (ascii_lower_u8(bytes[2]) as u32);
    for (start, &b) in bytes[3..last_end].iter().enumerate() {
        w = (w << 8) | (ascii_lower_u8(b) as u32);
        let mix = mix_prefix4(w);
        let slot = (mix >> 22) as usize;
        if (mask[slot >> 6] & (1u64 << (slot & 63))) != 0 {
            for n in needles {
                if n.len >= 4
                    && n.prefix4_mix == mix
                    && start + n.len <= bytes.len()
                    && slice_matches_digest(&bytes[start..start + n.len], n)
                {
                    return true;
                }
            }
        }
    }
    false
}

/// Returns `true` if `value` equals `target` (ASCII case-insensitive).
#[must_use]
pub fn equals_digest(value: &str, target: &IndicatorDigest) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != target.len {
        return false;
    }
    slice_matches_digest(bytes, target)
}

/// Returns `true` if `value` equals any of `targets` (ASCII case-insensitive).
#[must_use]
pub fn equals_any_digest(value: &str, targets: &[IndicatorDigest]) -> bool {
    targets.iter().any(|t| equals_digest(value, t))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rolling_digest_matches_substrings_case_insensitively() {
        let d = IndicatorDigest::from_ascii(b"sekurlsa::logonpasswords");
        assert!(contains_digest(
            "cmd /c tool.exe \"SEKURLSA::LogonPasswords\" exit",
            &d
        ));
        assert!(contains_digest("sekurlsa::logonpasswords", &d));
        assert!(!contains_digest("sekurlsa::logonpassword", &d));
        assert!(!contains_digest("ordinary admin command", &d));
    }

    #[test]
    fn single_byte_and_boundary_matches_work() {
        let one = IndicatorDigest::from_ascii(b"x");
        assert!(contains_digest("abcXdef", &one));
        assert!(!contains_digest("abcdef", &one));

        let empty = IndicatorDigest::from_ascii(b"");
        assert!(!contains_digest("anything", &empty));

        let exact = IndicatorDigest::from_ascii(b"mimilsa.log");
        assert!(equals_digest("MimiLsa.LOG", &exact));
        assert!(!equals_digest("mimilsa.log.bak", &exact));
    }

    #[test]
    fn multi_pattern_bloom_matches_at_start_middle_and_end() {
        let set = [
            IndicatorDigest::from_ascii(b"sekurlsa::"),
            IndicatorDigest::from_ascii(b"lsadump::dcsync"),
            IndicatorDigest::from_ascii(b"godpotato"),
            IndicatorDigest::from_ascii(b"amsiinitfailed"),
        ];
        assert!(contains_any_digest("SEKURLSA::logonpasswords", &set));
        assert!(contains_any_digest("prefix GodPotato", &set));
        assert!(contains_any_digest("foo lsadump::dcsync bar", &set));
        assert!(contains_any_digest("tail amsiinitfailed", &set));
        assert!(!contains_any_digest("completely normal entra signin json log", &set));
    }
}
