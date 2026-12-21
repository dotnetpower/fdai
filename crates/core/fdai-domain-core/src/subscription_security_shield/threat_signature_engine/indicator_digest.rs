//! Compile-time one-way rolling digest matcher for high-signal threat indicators.
//!
//! Evaluates dual independent 64-bit polynomial rolling digests (128-bit effective digest)
//! at compile time via `const fn` so source rules stay readable and auditable while
//! compiled release binaries do not embed raw offensive tool/module command strings
//! in `.rdata` (preventing static AV/Defender false positives on defensive DFIR binaries).
//! No strings are ever obfuscated or reconstructed at runtime.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

const BASE_1: u64 = 0x0000_0100_0000_01b3;
const BASE_2: u64 = 0x9e37_79b9_7f4a_7c15;

#[inline]
const fn ascii_lower_val(b: u8) -> u64 {
    let lower = if b >= b'A' && b <= b'Z' { b + 32 } else { b };
    (lower as u64) + 1
}

/// Compile-time one-way rolling digest of an ASCII case-insensitive indicator pattern.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IndicatorDigest {
    pub len: usize,
    pub h1: u64,
    pub h2: u64,
    pub pow1: u64,
    pub pow2: u64,
}

impl IndicatorDigest {
    /// Computes the dual 64-bit rolling digest of `bytes` (ASCII-lowercased) at compile time.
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

/// Returns `true` if `haystack` contains a substring matching `needle` (ASCII case-insensitive)
/// in O(haystack.len()) time without allocating or reconstructing any pattern string.
#[must_use]
pub fn contains_digest(haystack: &str, needle: &IndicatorDigest) -> bool {
    let k = needle.len;
    let bytes = haystack.as_bytes();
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

/// Returns `true` if `haystack` contains any of `needles` (ASCII case-insensitive).
#[must_use]
pub fn contains_any_digest(haystack: &str, needles: &[IndicatorDigest]) -> bool {
    needles.iter().any(|n| contains_digest(haystack, n))
}

/// Returns `true` if `value` equals `target` (ASCII case-insensitive).
#[must_use]
pub fn equals_digest(value: &str, target: &IndicatorDigest) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != target.len {
        return false;
    }
    let mut h1: u64 = 0;
    let mut h2: u64 = 0;
    for &b in bytes {
        let v = ascii_lower_val(b);
        h1 = h1.wrapping_mul(BASE_1).wrapping_add(v);
        h2 = h2.wrapping_mul(BASE_2).wrapping_add(v);
    }
    h1 == target.h1 && h2 == target.h2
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
}
