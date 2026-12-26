//! Offline OSV.dev Vulnerability Database Loader & Matcher (`osv.rs`).
//!
//! Supports 3 strictly offline formats with zero network calls during `scan`:
//! 1. Pre-built fast compact index: `<db_dir>/osv-index.json` (<150ms load, O(1) lookup)
//! 2. Official OSV.dev ZIP bundles: `<db_dir>/<Ecosystem>/all.zip` (Pure-Rust ZIP reader + `miniz_oxide`
//!    `decompress_to_vec_with_limit` zip-bomb defense, zero C FFI, zero `unsafe`)
//! 3. Plain JSON advisory directories: `<db_dir>/**/*.json` (tests & air-gapped custom advisories)

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::lockfiles::LockedDependency;
use crate::version::{compare_ecosystem_versions, normalize_package_name, Ecosystem};

const MAX_ZIP_FILE_BYTES: u64 = 512 * 1024 * 1024;
const MAX_SINGLE_ENTRY_BYTES: usize = 2 * 1024 * 1024;
const MAX_TOTAL_INFLATED_BYTES: u64 = 1536 * 1024 * 1024;
const MAX_COMPRESSION_RATIO: usize = 100;
const MAX_ZIP_ENTRIES: usize = 500_000;
const MAX_INDEX_FILE_BYTES: u64 = 384 * 1024 * 1024;

#[cfg(all(
    target_os = "linux",
    any(target_arch = "aarch64", target_arch = "arm", target_arch = "powerpc", target_arch = "powerpc64")
))]
const O_NOFOLLOW_OSV: i32 = 0o100_000 | 0o4_000;
#[cfg(all(
    target_os = "linux",
    not(any(target_arch = "aarch64", target_arch = "arm", target_arch = "powerpc", target_arch = "powerpc64"))
))]
const O_NOFOLLOW_OSV: i32 = 0o400_000 | 0o4_000;
#[cfg(any(target_os = "macos", target_os = "freebsd", target_os = "netbsd", target_os = "openbsd"))]
const O_NOFOLLOW_OSV: i32 = 0x0100 | 0x0004;
#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "freebsd", target_os = "netbsd", target_os = "openbsd")))]
const O_NOFOLLOW_OSV: i32 = 0;

/// Opens a regular non-symlink OSV advisory/index file with `O_NOFOLLOW | O_NONBLOCK`, verifies
/// `fstat` regular file and byte cap, and reads at most `max_bytes` bytes (prevents TOCTOU/FIFO DoS).
pub fn open_regular_non_symlink_bounded(path: &Path, max_bytes: u64) -> Option<Vec<u8>> {
    let mut opts = fs::OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        opts.custom_flags(O_NOFOLLOW_OSV);
    }
    let file = opts.open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > max_bytes {
        return None;
    }
    let mut buf = Vec::with_capacity(usize::try_from(meta.len()).unwrap_or(0).min(1024 * 1024));
    file.take(max_bytes.saturating_add(1))
        .read_to_end(&mut buf)
        .ok()?;
    if buf.len() as u64 > max_bytes {
        return None;
    }
    Some(buf)
}

/// Pure-Rust, zero-dependency FIPS 180-4 SHA-256 digest (hex lowercase) for OSV shard integrity.
#[must_use]
pub fn sha256_hex_bytes(input: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (input.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(input.len() + 72);
    padded.extend_from_slice(input);
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0_u32; 64];
    for chunk in padded.as_chunks::<64>().0 {
        for (i, word) in chunk.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(*word);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    let mut out = String::with_capacity(64);
    for word in h {
        use std::fmt::Write as _;
        let _ = write!(out, "{word:08x}");
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct VersionRangeEvent {
    pub introduced: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fixed: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_affected: Option<String>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CompactAdvisory {
    pub id: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    pub ecosystem: Ecosystem,
    /// Optional OS distribution release qualifier from OSV (e.g. `"12"` from `"Debian:12"`, `"3.20"` from `"Alpine:v3.20"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ecosystem_release: Option<String>,
    pub package_norm: String,
    pub severity: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cvss_score: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cwe_ids: Vec<String>,
    pub summary: String,
    /// The advisory only says that nobody maintains the package. It names no weakness.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unmaintained: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ranges: Vec<VersionRangeEvent>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exact_versions: Vec<String>,
}

fn normalize_osv_release_qualifier(eco_str: &str) -> Option<String> {
    let (_, raw_rel) = eco_str.split_once(':')?;
    let clean = raw_rel
        .trim()
        .trim_start_matches('v')
        .trim_start_matches('V')
        .to_ascii_lowercase();
    if clean.is_empty() {
        None
    } else {
        Some(clean)
    }
}

/// Extracts a canonical `CVE-YYYY-NNNN...` identifier from an advisory ID (e.g. `DEBIAN-CVE-2024-4741`)
/// or its alias list.
fn extract_canonical_cve(id: &str, aliases: &[String]) -> Option<String> {
    let find_in = |raw: &str| -> Option<String> {
        let up = raw.trim().to_ascii_uppercase();
        let pos = up.find("CVE-")?;
        let tok: String = up[pos..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
            .collect();
        if tok.len() >= 13 {
            Some(tok)
        } else {
            None
        }
    };
    if let Some(c) = find_in(id) {
        return Some(c);
    }
    aliases.iter().find_map(|a| find_in(a))
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct CompactOsvIndexMeta {
    pub schema_version: u32,
    pub built_at_unix_s: u64,
    pub ecosystems: Vec<String>,
    pub total_advisories: usize,
    pub total_packages: usize,
    pub sharded: bool,
    /// Per-shard SHA-256 hex digests keyed by shard filename (`osv-index-<eco>.json`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub shard_sha256: BTreeMap<String, String>,
}

/// Canonical filename for a per-ecosystem sharded OSV index (`osv-index-npm.json`, etc.).
#[must_use]
pub fn ecosystem_index_filename(eco: Ecosystem) -> String {
    let slug = match eco {
        Ecosystem::CratesIo => "crates-io",
        Ecosystem::Npm => "npm",
        Ecosystem::PyPi => "pypi",
        Ecosystem::Go => "go",
        Ecosystem::Maven => "maven",
        Ecosystem::NuGet => "nuget",
        Ecosystem::Packagist => "packagist",
        Ecosystem::RubyGems => "rubygems",
        Ecosystem::Pub => "pub",
        Ecosystem::Hex => "hex",
        Ecosystem::SwiftURL => "swift",
        Ecosystem::Alpine => "alpine",
        Ecosystem::Debian => "debian",
        Ecosystem::Ubuntu => "ubuntu",
        Ecosystem::RedHat => "redhat",
    };
    format!("osv-index-{slug}.json")
}

/// Canonical filename for a per-release OS sub-shard (e.g. `osv-index-debian-12.json`,
/// `osv-index-alpine-3.20.json`) enabling sub-second, low-RAM container image scans.
#[must_use]
pub fn ecosystem_release_index_filename(eco: Ecosystem, release: &str) -> String {
    let base = ecosystem_index_filename(eco);
    let stem = base.trim_end_matches(".json");
    let safe_rel: String = release
        .trim()
        .trim_start_matches(['v', 'V'])
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-')
        .collect::<String>()
        .to_ascii_lowercase();
    format!("{stem}-{safe_rel}.json")
}

/// Parses ZIP64 extra field (`0x0001`) if any 32-bit size/offset sentinel is `0xFFFF_FFFF`.
fn resolve_zip64_entry_fields(
    extra: &[u8],
    uncomp32: u32,
    comp32: u32,
    local_off32: u32,
) -> (u64, u64, u64) {
    let mut uncomp = u64::from(uncomp32);
    let mut comp = u64::from(comp32);
    let mut local_off = u64::from(local_off32);
    if uncomp32 != 0xFFFF_FFFF && comp32 != 0xFFFF_FFFF && local_off32 != 0xFFFF_FFFF {
        return (uncomp, comp, local_off);
    }
    let mut pos = 0_usize;
    while pos + 4 <= extra.len() {
        let Some(header_id) = read_u16_le(extra, pos) else {
            break;
        };
        let Some(data_sz) = read_u16_le(extra, pos + 2).map(usize::from) else {
            break;
        };
        let body_start = pos + 4;
        let body_end = body_start.saturating_add(data_sz);
        if body_end > extra.len() {
            break;
        }
        if header_id == 0x0001 {
            let mut off = body_start;
            if uncomp32 == 0xFFFF_FFFF {
                if let Some(v) = read_u64_le(extra, off) {
                    uncomp = v;
                    off += 8;
                }
            }
            if comp32 == 0xFFFF_FFFF {
                if let Some(v) = read_u64_le(extra, off) {
                    comp = v;
                    off += 8;
                }
            }
            if local_off32 == 0xFFFF_FFFF {
                if let Some(v) = read_u64_le(extra, off) {
                    local_off = v;
                }
            }
            break;
        }
        pos = body_end;
    }
    (uncomp, comp, local_off)
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct CompactOsvIndex {
    pub schema_version: u32,
    pub built_at_unix_s: u64,
    pub ecosystems: Vec<String>,
    pub total_advisories: usize,
    /// Keyed by `"{osv_ecosystem}::{normalized_package}"`.
    pub by_package: BTreeMap<String, Vec<CompactAdvisory>>,
}

#[derive(Clone, Debug)]
pub struct AdvisoryMatch {
    pub advisory_id: String,
    pub primary_cve: Option<String>,
    pub aliases: Vec<String>,
    pub severity: String,
    pub cvss_score: Option<f64>,
    pub cwe_ids: Vec<String>,
    pub summary: String,
    pub unmaintained: bool,
    pub fixed_version: Option<String>,
}

fn pkg_index_key(ecosystem: Ecosystem, norm_pkg: &str) -> String {
    format!("{}::{norm_pkg}", ecosystem.osv_name())
}

fn read_u16_le(buf: &[u8], off: usize) -> Option<u16> {
    let b = buf.get(off..off + 2)?;
    Some(u16::from_le_bytes([b[0], b[1]]))
}

fn read_u32_le(buf: &[u8], off: usize) -> Option<u32> {
    let b = buf.get(off..off + 4)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn read_u64_le(buf: &[u8], off: usize) -> Option<u64> {
    let b = buf.get(off..off + 8)?;
    Some(u64::from_le_bytes([
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
    ]))
}

/// Pure-Rust streaming ZIP reader with strict zip-bomb and path-traversal guards.
/// Invokes `on_entry(entry_name, utf8_bytes)` for each valid `.json` entry.
fn for_each_json_in_zip<F>(zip_path: &Path, mut on_entry: F) -> Result<usize, String>
where
    F: FnMut(&str, &[u8]),
{
    let meta = fs::symlink_metadata(zip_path)
        .map_err(|e| format!("cannot stat zip {}: {e}", zip_path.display()))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(format!("rejected symlink or non-file zip: {}", zip_path.display()));
    }
    if meta.len() > MAX_ZIP_FILE_BYTES {
        return Err(format!("zip exceeds max size ({} bytes)", meta.len()));
    }
    let data = fs::read(zip_path)
        .map_err(|e| format!("cannot read zip {}: {e}", zip_path.display()))?;
    if data.len() < 22 {
        return Err(String::from("zip_too_small"));
    }

    // Locate End-of-Central-Directory signature (0x06054b50) in trailing 65,557 bytes.
    let search_start = data.len().saturating_sub(65_557);
    let mut eocd_off: Option<usize> = None;
    let mut pos = data.len().saturating_sub(22);
    loop {
        if read_u32_le(&data, pos) == Some(0x0605_4b50) {
            eocd_off = Some(pos);
            break;
        }
        if pos <= search_start {
            break;
        }
        pos -= 1;
    }
    let eocd = eocd_off.ok_or_else(|| String::from("zip_eocd_not_found"))?;
    let mut cd_entries = u64::from(read_u16_le(&data, eocd + 10).unwrap_or(0));
    let mut cd_offset = u64::from(read_u32_le(&data, eocd + 16).unwrap_or(0));

    // Handle ZIP64 EOCD locator (0x07064b50) if 32-bit fields overflowed.
    if (cd_entries == 0xFFFF || cd_offset == 0xFFFF_FFFF) && eocd >= 20 {
        let loc_off = eocd - 20;
        if read_u32_le(&data, loc_off) == Some(0x0706_4b50) {
            let z64_off = read_u64_le(&data, loc_off + 8).unwrap_or(0) as usize;
            if read_u32_le(&data, z64_off) == Some(0x0606_4b50) {
                if let (Some(ent), Some(off)) = (
                    read_u64_le(&data, z64_off + 32),
                    read_u64_le(&data, z64_off + 48),
                ) {
                    cd_entries = ent;
                    cd_offset = off;
                }
            }
        }
    }

    let mut cursor = cd_offset as usize;
    let max_iter = (cd_entries as usize).min(MAX_ZIP_ENTRIES);
    let mut processed = 0_usize;
    let mut total_inflated = 0_u64;

    for _ in 0..max_iter {
        if read_u32_le(&data, cursor) != Some(0x0201_4b50) {
            break;
        }
        let Some(method) = read_u16_le(&data, cursor + 10) else {
            break;
        };
        let Some(comp_size32) = read_u32_le(&data, cursor + 20) else {
            break;
        };
        let Some(uncomp_size32) = read_u32_le(&data, cursor + 24) else {
            break;
        };
        let Some(name_len) = read_u16_le(&data, cursor + 28) else {
            break;
        };
        let Some(extra_len) = read_u16_le(&data, cursor + 30) else {
            break;
        };
        let Some(comment_len) = read_u16_le(&data, cursor + 32) else {
            break;
        };
        let Some(local_off32) = read_u32_le(&data, cursor + 42) else {
            break;
        };

        let name_start = cursor + 46;
        let name_end = name_start.saturating_add(usize::from(name_len));
        let extra_end = name_end.saturating_add(usize::from(extra_len));
        let next_cursor = extra_end.saturating_add(usize::from(comment_len));
        if next_cursor > data.len() || next_cursor <= cursor {
            break;
        }

        let name_str = std::str::from_utf8(&data[name_start..name_end]).unwrap_or("");
        let extra_slice = &data[name_end..extra_end];
        cursor = next_cursor;

        if !name_str.ends_with(".json")
            || name_str.contains("..")
            || name_str.starts_with('/')
            || name_str.contains('\\')
        {
            continue;
        }

        let (uncomp64, comp64, lfh64) =
            resolve_zip64_entry_fields(extra_slice, uncomp_size32, comp_size32, local_off32);
        let comp_size = comp64 as usize;
        let uncomp_size = uncomp64 as usize;
        if uncomp_size > MAX_SINGLE_ENTRY_BYTES || comp_size > MAX_SINGLE_ENTRY_BYTES {
            continue;
        }
        // Reject suspicious compression-ratio zip bombs before inflating.
        if comp_size >= 64 && uncomp_size > comp_size.saturating_mul(MAX_COMPRESSION_RATIO) {
            continue;
        }
        if total_inflated.saturating_add(uncomp64) > MAX_TOTAL_INFLATED_BYTES {
            break;
        }

        let lfh = lfh64 as usize;
        if read_u32_le(&data, lfh) != Some(0x0403_4b50) {
            continue;
        }
        let Some(lf_name_len) = read_u16_le(&data, lfh + 26) else {
            continue;
        };
        let Some(lf_extra_len) = read_u16_le(&data, lfh + 28) else {
            continue;
        };
        let data_start = lfh
            .saturating_add(30)
            .saturating_add(usize::from(lf_name_len))
            .saturating_add(usize::from(lf_extra_len));
        let data_end = data_start.saturating_add(comp_size);
        let Some(raw_slice) = data.get(data_start..data_end) else {
            continue;
        };

        match method {
            0 => {
                total_inflated = total_inflated.saturating_add(raw_slice.len() as u64);
                if total_inflated > MAX_TOTAL_INFLATED_BYTES {
                    break;
                }
                on_entry(name_str, raw_slice);
                processed += 1;
            }
            8 => {
                if let Ok(decompressed) =
                    miniz_oxide::inflate::decompress_to_vec_with_limit(raw_slice, MAX_SINGLE_ENTRY_BYTES)
                {
                    if comp_size >= 64
                        && decompressed.len() > comp_size.saturating_mul(MAX_COMPRESSION_RATIO)
                    {
                        continue;
                    }
                    total_inflated = total_inflated.saturating_add(decompressed.len() as u64);
                    if total_inflated > MAX_TOTAL_INFLATED_BYTES {
                        break;
                    }
                    on_entry(name_str, &decompressed);
                    processed += 1;
                }
            }
            _ => {}
        }
    }

    Ok(processed)
}

/// Estimates a CVSS v3.x numeric base score from a vector string (e.g. `CVSS:3.1/AV:N/AC:L/...`)
/// when no explicit numeric score is supplied, or parses a direct numeric score.
fn parse_cvss_score(val: &Value) -> Option<f64> {
    if let Some(n) = val.as_f64() {
        if n.is_finite() && (0.0..=10.0).contains(&n) {
            return Some(n);
        }
    }
    let s = val.as_str()?.trim();
    if let Ok(n) = s.parse::<f64>() {
        if n.is_finite() && (0.0..=10.0).contains(&n) {
            return Some(n);
        }
    }
    if !s.starts_with("CVSS:3") && !s.starts_with("CVSS:4") {
        return None;
    }
    // Deterministic conservative estimate from CVSS v3.1 base metrics (AV, AC, PR, UI, S, C, I, A).
    let mut av = 0.85_f64;
    let mut ac = 0.77_f64;
    let mut pr_level = 'N';
    let mut ui = 0.85_f64;
    let mut scope_changed = false;
    let mut c = 0.0_f64;
    let mut i = 0.0_f64;
    let mut a = 0.0_f64;
    for part in s.split('/') {
        if let Some((k, v)) = part.split_once(':') {
            match (k, v) {
                ("AV", "N") => av = 0.85,
                ("AV", "A") => av = 0.62,
                ("AV", "L") => av = 0.55,
                ("AV", "P") => av = 0.20,
                ("AC", "L") => ac = 0.77,
                ("AC", "H") => ac = 0.44,
                ("PR", "N") => pr_level = 'N',
                ("PR", "L") => pr_level = 'L',
                ("PR", "H") => pr_level = 'H',
                ("UI", "N") => ui = 0.85,
                ("UI", "R") => ui = 0.62,
                ("S", "C") => scope_changed = true,
                ("S", "U") => scope_changed = false,
                ("C", "H") | ("VC", "H") => c = c.max(0.56),
                ("C", "L") | ("VC", "L") => c = c.max(0.22),
                ("I", "H") | ("VI", "H") => i = i.max(0.56),
                ("I", "L") | ("VI", "L") => i = i.max(0.22),
                ("A", "H") | ("VA", "H") => a = a.max(0.56),
                ("A", "L") | ("VA", "L") => a = a.max(0.22),
                // CVSS v4.0 subsequent system impact metrics (SC/SI/SA).
                ("SC", "H") => {
                    c = c.max(0.56);
                    scope_changed = true;
                }
                ("SC", "L") => {
                    c = c.max(0.22);
                    scope_changed = true;
                }
                ("SI", "H") => {
                    i = i.max(0.56);
                    scope_changed = true;
                }
                ("SI", "L") => {
                    i = i.max(0.22);
                    scope_changed = true;
                }
                ("SA", "H") => {
                    a = a.max(0.56);
                    scope_changed = true;
                }
                ("SA", "L") => {
                    a = a.max(0.22);
                    scope_changed = true;
                }
                _ => {}
            }
        }
    }
    let pr = match (pr_level, scope_changed) {
        ('N', _) => 0.85,
        ('L', false) => 0.62,
        ('L', true) => 0.68,
        ('H', false) => 0.27,
        ('H', true) => 0.50,
        _ => 0.62,
    };
    let iss = 1.0 - ((1.0 - c) * (1.0 - i) * (1.0 - a));
    if iss <= 0.0 {
        return None;
    }
    let impact = if scope_changed {
        7.52 * (iss - 0.029) - 3.25 * (iss - 0.02).powf(15.0)
    } else {
        6.42 * iss
    };
    if impact <= 0.0 {
        return Some(0.0);
    }
    let exploitability = 8.22 * av * ac * pr * ui;
    let raw = if scope_changed {
        (1.08 * (impact + exploitability)).min(10.0)
    } else {
        (impact + exploitability).min(10.0)
    };
    let rounded = (raw * 10.0).ceil() / 10.0;
    if rounded.is_finite() {
        Some(rounded.clamp(0.0, 10.0))
    } else {
        None
    }
}

fn severity_from_osv(doc: &Value, cvss: Option<f64>) -> String {
    if let Some(s) = doc
        .pointer("/database_specific/severity")
        .and_then(Value::as_str)
    {
        match s.trim().to_ascii_uppercase().as_str() {
            "CRITICAL" => return String::from("critical"),
            "HIGH" => return String::from("high"),
            "MODERATE" | "MEDIUM" => return String::from("medium"),
            "LOW" => return String::from("low"),
            _ => {}
        }
    }
    if let Some(score) = cvss {
        if score >= 9.0 {
            return String::from("critical");
        } else if score >= 7.0 {
            return String::from("high");
        } else if score >= 4.0 {
            return String::from("medium");
        } else if score > 0.0 {
            return String::from("low");
        }
    }
    String::from("medium")
}

/// Parses one raw OSV.dev advisory JSON into zero or more per-package `CompactAdvisory` entries.
#[must_use]
pub fn parse_osv_advisory_json(raw: &[u8]) -> Vec<CompactAdvisory> {
    let Ok(doc) = serde_json::from_slice::<Value>(raw) else {
        return Vec::new();
    };
    // Skip withdrawn advisories.
    if doc.get("withdrawn").and_then(Value::as_str).is_some_and(|s| !s.is_empty()) {
        return Vec::new();
    }
    let Some(id) = doc.get("id").and_then(Value::as_str).map(str::trim) else {
        return Vec::new();
    };
    if id.is_empty() {
        return Vec::new();
    }
    let aliases: Vec<String> = doc
        .get("aliases")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .take(8)
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default();

    let cvss_score = doc
        .get("severity")
        .and_then(Value::as_array)
        .and_then(|arr| {
            arr.iter()
                .filter_map(|s| s.get("score").and_then(parse_cvss_score))
                .max_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal))
        });
    let severity = severity_from_osv(&doc, cvss_score);

    let cwe_ids: Vec<String> = doc
        .pointer("/database_specific/cwe_ids")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(|s| s.trim().to_ascii_uppercase())
                .filter(|s| s.starts_with("CWE-"))
                .take(6)
                .collect()
        })
        .unwrap_or_default();

    let summary_raw = doc
        .get("summary")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .or_else(|| doc.get("details").and_then(Value::as_str))
        .unwrap_or(id);
    let summary: String = summary_raw
        .lines()
        .next()
        .unwrap_or(id)
        .trim()
        .chars()
        .take(180)
        .collect();

    let Some(affected_list) = doc.get("affected").and_then(Value::as_array) else {
        return Vec::new();
    };

    type GroupedKey = (Ecosystem, Option<String>, String);
    let mut grouped: BTreeMap<GroupedKey, (Vec<VersionRangeEvent>, BTreeSet<String>)> =
        BTreeMap::new();

    for aff in affected_list {
        let Some(eco_str) = aff.pointer("/package/ecosystem").and_then(Value::as_str) else {
            continue;
        };
        let Some(ecosystem) = Ecosystem::from_osv_name(eco_str) else {
            continue;
        };
        let eco_release = normalize_osv_release_qualifier(eco_str);
        let Some(pkg_name) = aff.pointer("/package/name").and_then(Value::as_str) else {
            continue;
        };
        let norm_pkg = normalize_package_name(ecosystem, pkg_name);
        if norm_pkg.is_empty() {
            continue;
        }
        let entry = grouped.entry((ecosystem, eco_release, norm_pkg)).or_default();

        if let Some(ranges) = aff.get("ranges").and_then(Value::as_array) {
            for r in ranges {
                let r_type = r.get("type").and_then(Value::as_str).unwrap_or("");
                if !matches!(r_type, "SEMVER" | "ECOSYSTEM") {
                    continue;
                }
                let Some(events) = r.get("events").and_then(Value::as_array) else {
                    continue;
                };
                let mut cur_intro: Option<String> = None;
                for ev in events {
                    if let Some(intro) = ev.get("introduced").and_then(Value::as_str) {
                        if let Some(prev) = cur_intro.take() {
                            entry.0.push(VersionRangeEvent {
                                introduced: prev,
                                fixed: None,
                                last_affected: None,
                            });
                        }
                        cur_intro = Some(intro.trim().to_string());
                    } else if let Some(fixed) = ev.get("fixed").and_then(Value::as_str) {
                        let intro = cur_intro.take().unwrap_or_else(|| String::from("0"));
                        entry.0.push(VersionRangeEvent {
                            introduced: intro,
                            fixed: Some(fixed.trim().to_string()),
                            last_affected: None,
                        });
                    } else if let Some(last) = ev.get("last_affected").and_then(Value::as_str) {
                        let intro = cur_intro.take().unwrap_or_else(|| String::from("0"));
                        entry.0.push(VersionRangeEvent {
                            introduced: intro,
                            fixed: None,
                            last_affected: Some(last.trim().to_string()),
                        });
                    }
                }
                if let Some(open_intro) = cur_intro {
                    entry.0.push(VersionRangeEvent {
                        introduced: open_intro,
                        fixed: None,
                        last_affected: None,
                    });
                }
            }
        }

        if let Some(vers) = aff.get("versions").and_then(Value::as_array) {
            for v in vers.iter().take(256) {
                if let Some(vs) = v.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                    entry.1.insert(vs.to_string());
                }
            }
        }
    }

    // RustSec says it per package; every package of one advisory carries the same word.
    let unmaintained = doc.get("affected").and_then(Value::as_array).is_some_and(|all| {
        all.iter().any(|aff| {
            aff.pointer("/database_specific/informational").and_then(Value::as_str) == Some("unmaintained")
        })
    });
    grouped
        .into_iter()
        .filter(|(_, (ranges, vers))| !ranges.is_empty() || !vers.is_empty())
        .map(|((ecosystem, ecosystem_release, package_norm), (ranges, vers))| CompactAdvisory {
            id: id.to_string(),
            aliases: aliases.clone(),
            ecosystem,
            ecosystem_release,
            package_norm,
            severity: severity.clone(),
            cvss_score,
            cwe_ids: cwe_ids.clone(),
            summary: summary.clone(),
            unmaintained,
            ranges,
            exact_versions: vers.into_iter().collect(),
        })
        .collect()
}

/// Checks whether `installed_version` falls inside a `CompactAdvisory` and returns the
/// earliest applicable `fixed` version if affected.
#[must_use]
pub fn match_advisory_version(
    adv: &CompactAdvisory,
    installed_version: &str,
) -> Option<Option<String>> {
    let mut affected = false;
    let mut best_fix: Option<String> = None;

    for r in &adv.ranges {
        let ge_intro = r.introduced == "0"
            || r.introduced.is_empty()
            || compare_ecosystem_versions(adv.ecosystem, installed_version, &r.introduced)
                != Ordering::Less;
        if !ge_intro {
            continue;
        }
        let in_upper = if let Some(ref fix) = r.fixed {
            compare_ecosystem_versions(adv.ecosystem, installed_version, fix) == Ordering::Less
        } else if let Some(ref last) = r.last_affected {
            compare_ecosystem_versions(adv.ecosystem, installed_version, last) != Ordering::Greater
        } else {
            true
        };
        if in_upper {
            affected = true;
            if let Some(ref fix) = r.fixed {
                let replace = best_fix.as_ref().is_none_or(|cur| {
                    compare_ecosystem_versions(adv.ecosystem, fix, cur) == Ordering::Less
                });
                if replace {
                    best_fix = Some(fix.clone());
                }
            }
        }
    }

    if !affected
        && !adv.exact_versions.is_empty()
        && adv.exact_versions.iter().any(|v| {
            compare_ecosystem_versions(adv.ecosystem, installed_version, v) == Ordering::Equal
        })
    {
        affected = true;
    }

    if affected {
        Some(best_fix)
    } else {
        None
    }
}

/// Compiles all `<dir>/<Ecosystem>/all.zip` and `<dir>/**/*.json` OSV files into a single
/// compact `CompactOsvIndex` for sub-150ms offline scanning.
pub fn build_compact_index_from_dir(db_dir: &Path) -> Result<CompactOsvIndex, String> {
    let mut index = CompactOsvIndex {
        schema_version: 1,
        built_at_unix_s: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
        ecosystems: Vec::new(),
        total_advisories: 0,
        by_package: BTreeMap::new(),
    };

    let mut seen_eco: BTreeSet<String> = BTreeSet::new();
    let mut zip_paths: Vec<PathBuf> = Vec::new();
    let mut json_paths: Vec<PathBuf> = Vec::new();

    collect_db_files(db_dir, 0, &mut zip_paths, &mut json_paths);
    zip_paths.sort();
    json_paths.sort();

    for zp in &zip_paths {
        let _ = for_each_json_in_zip(zp, |_name, bytes| {
            for adv in parse_osv_advisory_json(bytes) {
                seen_eco.insert(adv.ecosystem.osv_name().to_string());
                let key = pkg_index_key(adv.ecosystem, &adv.package_norm);
                index.by_package.entry(key).or_default().push(adv);
                index.total_advisories += 1;
            }
        });
    }

    for jp in &json_paths {
        if jp.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
            n.starts_with("osv-index") || n == "current.json" || n == "metadata.json"
        }) {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(jp) else {
            continue;
        };
        if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > MAX_SINGLE_ENTRY_BYTES as u64 {
            continue;
        }
        if let Ok(bytes) = fs::read(jp) {
            for adv in parse_osv_advisory_json(&bytes) {
                seen_eco.insert(adv.ecosystem.osv_name().to_string());
                let key = pkg_index_key(adv.ecosystem, &adv.package_norm);
                index.by_package.entry(key).or_default().push(adv);
                index.total_advisories += 1;
            }
        }
    }

    index.ecosystems = seen_eco.into_iter().collect();
    Ok(index)
}

fn collect_db_files(dir: &Path, depth: usize, zips: &mut Vec<PathBuf>, jsons: &mut Vec<PathBuf>) {
    if depth > 6 {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let p = entry.path();
        let Ok(meta) = fs::symlink_metadata(&p) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            collect_db_files(&p, depth + 1, zips, jsons);
        } else if meta.is_file() {
            match p.extension().and_then(|e| e.to_str()) {
                Some("zip") => zips.push(p),
                Some("json") => jsons.push(p),
                _ => {}
            }
        }
    }
}

pub type AdvisoryByPackageMap = BTreeMap<String, Vec<CompactAdvisory>>;

/// Loaded offline OSV advisory subset for the scanned repository.
pub struct LoadedOsvDb {
    pub advisories_by_package: AdvisoryByPackageMap,
    pub ecosystems: Vec<String>,
    pub scanned_count: usize,
    pub corrupted_shards: Vec<String>,
    pub index_sha256_verified: bool,
}

const MAX_OFFSET_INDEX_BYTES: u64 = 32 * 1024 * 1024;
const MAX_OFFSET_SLICE_BYTES: usize = 16 * 1024 * 1024;

/// Serializes one OSV shard JSON AND its compact sorted byte-offset jump table (`<fname>.off`,
/// format: `<pkg_key>\t<byte_start>\t<byte_len>\t<slice_sha256_16>\n`) with atomic writes and
/// full SHA-256 digests recorded in `shard_sha256`.
fn write_shard_with_offset_index(
    db_dir: &Path,
    fname: &str,
    shard: &CompactOsvIndex,
    pid: u32,
    shard_sha256: &mut BTreeMap<String, String>,
) -> Result<(), String> {
    let tmp_p = db_dir.join(format!("{fname}.tmp.{pid}"));
    let fin_p = db_dir.join(fname);
    if fs::symlink_metadata(&tmp_p).is_ok_and(|m| m.file_type().is_symlink())
        || fs::symlink_metadata(&fin_p).is_ok_and(|m| m.file_type().is_symlink())
    {
        return Err(format!("refused symlink shard target: {fname}"));
    }

    let eco_json = serde_json::to_string(&shard.ecosystems)
        .map_err(|e| format!("failed serializing ecosystems for {fname}: {e}"))?;
    let mut json_buf: Vec<u8> = Vec::with_capacity(64 * 1024);
    let header = format!(
        "{{\"schema_version\":{},\"built_at_unix_s\":{},\"ecosystems\":{eco_json},\"total_advisories\":{},\"by_package\":{{",
        shard.schema_version, shard.built_at_unix_s, shard.total_advisories
    );
    json_buf.extend_from_slice(header.as_bytes());

    let mut off_buf = String::with_capacity(shard.by_package.len() * 48);
    for (idx, (pkg_key, advs)) in shard.by_package.iter().enumerate() {
        if idx > 0 {
            json_buf.push(b',');
        }
        let key_json = serde_json::to_vec(pkg_key)
            .map_err(|e| format!("failed serializing key for {fname}: {e}"))?;
        let val_json = serde_json::to_vec(advs)
            .map_err(|e| format!("failed serializing advs for {fname}: {e}"))?;
        json_buf.extend_from_slice(&key_json);
        json_buf.push(b':');
        let slice_start = json_buf.len() as u64;
        let slice_len = val_json.len();
        let slice_sha16 = &sha256_hex_bytes(&val_json)[..16];
        json_buf.extend_from_slice(&val_json);
        off_buf.push_str(&format!("{pkg_key}\t{slice_start}\t{slice_len}\t{slice_sha16}\n"));
    }
    json_buf.extend_from_slice(b"}}");

    let digest = sha256_hex_bytes(&json_buf);
    fs::write(&tmp_p, &json_buf).map_err(|e| format!("failed writing {fname}: {e}"))?;
    fs::rename(&tmp_p, &fin_p).map_err(|e| format!("failed committing {fname}: {e}"))?;
    shard_sha256.insert(fname.to_owned(), digest);

    let off_fname = format!("{fname}.off");
    let off_tmp = db_dir.join(format!("{off_fname}.tmp.{pid}"));
    let off_fin = db_dir.join(&off_fname);
    if !fs::symlink_metadata(&off_tmp).is_ok_and(|m| m.file_type().is_symlink())
        && !fs::symlink_metadata(&off_fin).is_ok_and(|m| m.file_type().is_symlink())
    {
        let off_bytes = off_buf.as_bytes();
        let off_digest = sha256_hex_bytes(off_bytes);
        if fs::write(&off_tmp, off_bytes).is_ok() && fs::rename(&off_tmp, &off_fin).is_ok() {
            shard_sha256.insert(off_fname, off_digest);
        }
    }
    Ok(())
}

/// Fast O(needed_keys) byte-offset seek reader (`<fname>.off` + per-slice SHA-256 verification).
/// Returns:
/// - `Some(Ok(map))` when `.off` verified cleanly and all needed package slices passed SHA-256
/// - `Some(Err(reason))` when `.off` or any sought slice failed integrity verification (Fail-Closed!)
/// - `None` when `.off` is absent (caller falls back to full streaming JSON shard verification).
fn try_load_shard_via_offset_index(
    db_dir: &Path,
    fname: &str,
    idx_meta: &CompactOsvIndexMeta,
    needed_keys: &BTreeSet<String>,
) -> Option<Result<BTreeMap<String, Vec<CompactAdvisory>>, String>> {
    let off_fname = format!("{fname}.off");
    let expected_off_sha = idx_meta.shard_sha256.get(&off_fname)?;
    let off_path = db_dir.join(&off_fname);
    let off_meta = fs::symlink_metadata(&off_path).ok()?;
    if off_meta.file_type().is_symlink()
        || !off_meta.is_file()
        || off_meta.len() > MAX_OFFSET_INDEX_BYTES
    {
        return Some(Err(format!("{off_fname}:unsafe_or_oversize")));
    }
    let off_bytes = match fs::read(&off_path) {
        Ok(b) => b,
        Err(_) => return Some(Err(format!("{off_fname}:read_failed"))),
    };
    let actual_off_sha = sha256_hex_bytes(&off_bytes);
    if !actual_off_sha.eq_ignore_ascii_case(expected_off_sha) {
        return Some(Err(format!("{off_fname}:sha256_mismatch")));
    }
    let Ok(off_text) = std::str::from_utf8(&off_bytes) else {
        return Some(Err(format!("{off_fname}:utf8_corrupted")));
    };

    let mut targets: Vec<(&str, u64, usize, &str)> = Vec::new();
    for line in off_text.lines() {
        let mut cols = line.split('\t');
        let (Some(pk), Some(st_s), Some(ln_s), Some(sha16)) =
            (cols.next(), cols.next(), cols.next(), cols.next())
        else {
            continue;
        };
        if !needed_keys.contains(pk) {
            continue;
        }
        let Ok(start) = st_s.parse::<u64>() else {
            return Some(Err(format!("{off_fname}:invalid_offset")));
        };
        let Ok(len) = ln_s.parse::<usize>() else {
            return Some(Err(format!("{off_fname}:invalid_len")));
        };
        if len > MAX_OFFSET_SLICE_BYTES {
            return Some(Err(format!("{off_fname}:slice_oversize")));
        }
        targets.push((pk, start, len, sha16));
    }

    let mut matched: BTreeMap<String, Vec<CompactAdvisory>> = BTreeMap::new();
    if targets.is_empty() {
        return Some(Ok(matched));
    }

    let shard_path = db_dir.join(fname);
    let Ok(sm) = fs::symlink_metadata(&shard_path) else {
        return Some(Err(format!("{fname}:missing")));
    };
    if sm.file_type().is_symlink() || !sm.is_file() || sm.len() > MAX_INDEX_FILE_BYTES {
        return Some(Err(format!("{fname}:unsafe_or_oversize")));
    }
    let Ok(mut file) = fs::File::open(&shard_path) else {
        return Some(Err(format!("{fname}:open_failed")));
    };
    let mut slice_buf: Vec<u8> = Vec::new();
    for (pk, start, len, expected_sha16) in targets {
        if start.saturating_add(len as u64) > sm.len() {
            return Some(Err(format!("{fname}:slice_sha256_mismatch_oob")));
        }
        if file.seek(SeekFrom::Start(start)).is_err() {
            return Some(Err(format!("{fname}:seek_failed")));
        }
        slice_buf.resize(len, 0);
        if file.read_exact(&mut slice_buf).is_err() {
            return Some(Err(format!("{fname}:slice_read_failed")));
        }
        let actual_sha16 = &sha256_hex_bytes(&slice_buf)[..16];
        if !actual_sha16.eq_ignore_ascii_case(expected_sha16) {
            return Some(Err(format!("{fname}:slice_sha256_mismatch")));
        }
        match serde_json::from_slice::<Vec<CompactAdvisory>>(&slice_buf) {
            Ok(advs) => {
                matched.entry(pk.to_owned()).or_default().extend(advs);
            }
            Err(_) => return Some(Err(format!("{fname}:slice_json_corrupted"))),
        }
    }
    Some(Ok(matched))
}

/// Writes per-ecosystem sharded OSV indexes (`osv-index-<eco>.json`) plus a tiny
/// `osv-index-meta.json` manifest with SHA-256 digests AND byte-offset jump indexes (`.off`)
/// so offline scans seek ONLY the installed packages with per-slice SHA-256 verification.
pub fn write_sharded_osv_index(
    db_dir: &Path,
    index: &CompactOsvIndex,
) -> Result<CompactOsvIndexMeta, String> {
    let mut by_eco: BTreeMap<Ecosystem, BTreeMap<String, Vec<CompactAdvisory>>> = BTreeMap::new();
    for (pkg_key, list) in &index.by_package {
        if let Some(first) = list.first() {
            by_eco
                .entry(first.ecosystem)
                .or_default()
                .insert(pkg_key.clone(), list.clone());
        }
    }

    let pid = std::process::id();
    let mut written_ecos: Vec<String> = Vec::new();
    let mut shard_sha256: BTreeMap<String, String> = BTreeMap::new();
    for (eco, pkg_map) in by_eco {
        let adv_cnt: usize = pkg_map.values().map(Vec::len).sum();
        let shard = CompactOsvIndex {
            schema_version: 2,
            built_at_unix_s: index.built_at_unix_s,
            ecosystems: vec![eco.osv_name().to_string()],
            total_advisories: adv_cnt,
            by_package: pkg_map,
        };
        let fname = ecosystem_index_filename(eco);
        write_shard_with_offset_index(db_dir, &fname, &shard, pid, &mut shard_sha256)?;
        written_ecos.push(eco.osv_name().to_string());

        // Write per-release OS sub-shards (`osv-index-debian-12.json` + `.off`)
        if matches!(eco, Ecosystem::Debian | Ecosystem::Alpine | Ecosystem::Ubuntu) {
            let mut by_rel: BTreeMap<String, BTreeMap<String, Vec<CompactAdvisory>>> =
                BTreeMap::new();
            for (pk, advs) in &shard.by_package {
                for adv in advs {
                    if let Some(ref rel) = adv.ecosystem_release {
                        if !rel.is_empty() && rel.len() <= 16 {
                            by_rel
                                .entry(rel.clone())
                                .or_default()
                                .entry(pk.clone())
                                .or_default()
                                .push(adv.clone());
                        }
                    }
                }
            }
            for (rel, rel_map) in by_rel {
                let rel_adv_cnt: usize = rel_map.values().map(Vec::len).sum();
                let rel_shard = CompactOsvIndex {
                    schema_version: 2,
                    built_at_unix_s: index.built_at_unix_s,
                    ecosystems: vec![eco.osv_name().to_string()],
                    total_advisories: rel_adv_cnt,
                    by_package: rel_map,
                };
                let rel_fname = ecosystem_release_index_filename(eco, &rel);
                let _ = write_shard_with_offset_index(
                    db_dir,
                    &rel_fname,
                    &rel_shard,
                    pid,
                    &mut shard_sha256,
                );
            }
        }
    }
    written_ecos.sort();

    let meta = CompactOsvIndexMeta {
        schema_version: 2,
        built_at_unix_s: index.built_at_unix_s,
        ecosystems: written_ecos,
        total_advisories: index.total_advisories,
        total_packages: index.by_package.len(),
        sharded: true,
        shard_sha256,
    };
    let meta_tmp = db_dir.join(format!("osv-index-meta.json.tmp.{pid}"));
    let meta_fin = db_dir.join("osv-index-meta.json");
    if let Ok(m) = fs::symlink_metadata(&meta_tmp) {
        if m.file_type().is_symlink() {
            return Err(format!("refused symlink meta tmp target: {}", meta_tmp.display()));
        }
    }
    if let Ok(m) = fs::symlink_metadata(&meta_fin) {
        if m.file_type().is_symlink() {
            return Err(format!("refused symlink meta target: {}", meta_fin.display()));
        }
    }
    let meta_bytes = serde_json::to_vec_pretty(&meta)
        .map_err(|e| format!("failed serializing osv-index-meta.json: {e}"))?;
    fs::write(&meta_tmp, &meta_bytes)
        .map_err(|e| format!("failed writing osv-index-meta.json: {e}"))?;
    fs::rename(&meta_tmp, &meta_fin)
        .map_err(|e| format!("failed committing osv-index-meta.json: {e}"))?;
    // Remove legacy monolithic `osv-index.json` if present to reclaim disk space.
    let legacy = db_dir.join("osv-index.json");
    if fs::symlink_metadata(&legacy).is_ok_and(|m| !m.file_type().is_symlink() && m.is_file()) {
        let _ = fs::remove_file(&legacy);
    }
    Ok(meta)
}

/// Loads an offline OSV database from `db_dir`:
/// 1. Prefers sharded `<db_dir>/osv-index-<eco>.json` (loads ONLY needed ecosystems, verifies SHA-256)
/// 2. Falls back to legacy `<db_dir>/osv-index.json`
/// 3. Falls back to streaming `<db_dir>/**/*.zip` and `<db_dir>/**/*.json` for matching packages.
pub fn load_or_match_offline_db(
    db_dir: &Path,
    deps: &[LockedDependency],
) -> Result<LoadedOsvDb, String> {
    load_or_match_offline_db_with_releases(db_dir, deps, &BTreeMap::new())
}

/// Zero-waste streaming JSON deserializer for `CompactOsvIndex` shards.
/// Skips allocating or deserializing advisories for any package key NOT in `needed_keys`
/// via `serde::de::IgnoredAny`, slashing CPU time and peak RAM by 3x-5x on 75MB+ OS shards.
struct FilteredByPackageMap<'a> {
    needed_keys: &'a BTreeSet<String>,
    matched: BTreeMap<String, Vec<CompactAdvisory>>,
}

impl<'de, 'a> serde::de::DeserializeSeed<'de> for &mut FilteredByPackageMap<'a> {
    type Value = ();

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct MapVis<'b, 'a>(&'b mut FilteredByPackageMap<'a>);
        impl<'de, 'b, 'a> serde::de::Visitor<'de> for MapVis<'b, 'a> {
            type Value = ();
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("by_package map")
            }
            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: serde::de::MapAccess<'de>,
            {
                while let Some(key) = map.next_key::<String>()? {
                    if self.0.needed_keys.contains(&key) {
                        let advs: Vec<CompactAdvisory> = map.next_value()?;
                        self.0.matched.entry(key).or_default().extend(advs);
                    } else {
                        let _ = map.next_value::<serde::de::IgnoredAny>()?;
                    }
                }
                Ok(())
            }
        }
        deserializer.deserialize_map(MapVis(self))
    }
}

struct StreamingOsvShardSummary {
    ecosystems: Vec<String>,
    total_advisories: usize,
    matched: BTreeMap<String, Vec<CompactAdvisory>>,
}

fn parse_osv_shard_streaming(
    bytes: &[u8],
    needed_keys: &BTreeSet<String>,
) -> Result<StreamingOsvShardSummary, serde_json::Error> {
    struct RootSeed<'a> {
        needed_keys: &'a BTreeSet<String>,
    }
    impl<'de, 'a> serde::de::DeserializeSeed<'de> for RootSeed<'a> {
        type Value = StreamingOsvShardSummary;
        fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
        where
            D: serde::Deserializer<'de>,
        {
            struct RootVis<'a>(&'a BTreeSet<String>);
            impl<'de, 'a> serde::de::Visitor<'de> for RootVis<'a> {
                type Value = StreamingOsvShardSummary;
                fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                    f.write_str("CompactOsvIndex JSON object")
                }
                fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
                where
                    A: serde::de::MapAccess<'de>,
                {
                    let mut ecosystems = Vec::new();
                    let mut total_advisories = 0_usize;
                    let mut collector = FilteredByPackageMap {
                        needed_keys: self.0,
                        matched: BTreeMap::new(),
                    };
                    while let Some(field) = map.next_key::<String>()? {
                        match field.as_str() {
                            "ecosystems" => ecosystems = map.next_value()?,
                            "total_advisories" => total_advisories = map.next_value()?,
                            "by_package" => {
                                map.next_value_seed(&mut collector)?;
                            }
                            _ => {
                                let _ = map.next_value::<serde::de::IgnoredAny>()?;
                            }
                        }
                    }
                    Ok(StreamingOsvShardSummary {
                        ecosystems,
                        total_advisories,
                        matched: collector.matched,
                    })
                }
            }
            deserializer.deserialize_map(RootVis(self.needed_keys))
        }
    }

    let mut de = serde_json::Deserializer::from_slice(bytes);
    serde::de::DeserializeSeed::deserialize(RootSeed { needed_keys }, &mut de)
}

/// Loads an offline OSV database, preferring tiny per-release OS sub-shards
/// (`osv-index-debian-12.json`) when `os_releases` specifies a known distribution release.
pub fn load_or_match_offline_db_with_releases(
    db_dir: &Path,
    deps: &[LockedDependency],
    os_releases: &BTreeMap<Ecosystem, String>,
) -> Result<LoadedOsvDb, String> {
    let mut needed_keys: BTreeSet<String> = BTreeSet::new();
    let mut needed_ecos: BTreeSet<Ecosystem> = BTreeSet::new();
    for d in deps {
        needed_keys.insert(pkg_index_key(d.ecosystem, &d.normalized_name));
        needed_ecos.insert(d.ecosystem);
    }

    // 1. Fast sharded per-ecosystem (and per-OS-release) index path.
    let meta_file = db_dir.join("osv-index-meta.json");
    if let Ok(meta) = fs::symlink_metadata(&meta_file) {
        if !meta.file_type().is_symlink() && meta.is_file() && meta.len() <= 256 * 1024 {
            if let Ok(meta_bytes) = fs::read(&meta_file) {
                if let Ok(idx_meta) = serde_json::from_slice::<CompactOsvIndexMeta>(&meta_bytes) {
                    let mut filtered: BTreeMap<String, Vec<CompactAdvisory>> = BTreeMap::new();
                    let mut corrupted_shards: Vec<String> = Vec::new();
                    let mut all_digests_ok = !idx_meta.shard_sha256.is_empty();
                    let declared_ecos: BTreeSet<String> = idx_meta
                        .ecosystems
                        .iter()
                        .map(|e| e.to_ascii_lowercase())
                        .collect();
                    for eco in &needed_ecos {
                        // Prefer tiny OS release sub-shard (`osv-index-debian-12.json`) if available!
                        let rel_sub_fname = os_releases
                            .get(eco)
                            .map(|r| ecosystem_release_index_filename(*eco, r))
                            .filter(|rf| db_dir.join(rf).is_file());
                        let fname = rel_sub_fname.unwrap_or_else(|| ecosystem_index_filename(*eco));
                        // Ultra-fast O(needed_keys) Byte-Offset Seek path (`.off` + per-slice SHA-256):
                        // reads ONLY ~100KB of matched package slices instead of 75MB full shard!
                        if let Some(off_res) =
                            try_load_shard_via_offset_index(db_dir, &fname, &idx_meta, &needed_keys)
                        {
                            match off_res {
                                Ok(part) => {
                                    for (k, list) in part {
                                        filtered.entry(k).or_default().extend(list);
                                    }
                                }
                                Err(err_tag) => {
                                    corrupted_shards.push(err_tag);
                                    all_digests_ok = false;
                                }
                            }
                            continue;
                        }
                        let shard_path = db_dir.join(&fname);
                        let eco_declared = declared_ecos.contains(&eco.osv_name().to_ascii_lowercase());
                        let Ok(sm) = fs::symlink_metadata(&shard_path) else {
                            if eco_declared {
                                corrupted_shards.push(format!("{fname}:missing"));
                                all_digests_ok = false;
                            }
                            continue;
                        };
                        if sm.file_type().is_symlink()
                            || !sm.is_file()
                            || sm.len() > MAX_INDEX_FILE_BYTES
                        {
                            corrupted_shards.push(format!("{fname}:unsafe_or_oversize"));
                            all_digests_ok = false;
                            continue;
                        }
                        let Ok(s_bytes) = fs::read(&shard_path) else {
                            corrupted_shards.push(format!("{fname}:read_failed"));
                            all_digests_ok = false;
                            continue;
                        };
                        if let Some(expected_sha) = idx_meta.shard_sha256.get(&fname) {
                            let actual_sha = sha256_hex_bytes(&s_bytes);
                            if !actual_sha.eq_ignore_ascii_case(expected_sha) {
                                corrupted_shards.push(format!("{fname}:sha256_mismatch"));
                                all_digests_ok = false;
                                continue;
                            }
                        } else if !idx_meta.shard_sha256.is_empty() {
                            all_digests_ok = false;
                        }
                        match parse_osv_shard_streaming(&s_bytes, &needed_keys) {
                            Ok(parsed) => {
                                for (k, list) in parsed.matched {
                                    filtered.entry(k).or_default().extend(list);
                                }
                            }
                            Err(_) => {
                                corrupted_shards.push(format!("{fname}:json_corrupted"));
                                all_digests_ok = false;
                            }
                        }
                    }
                    return Ok(LoadedOsvDb {
                        advisories_by_package: filtered,
                        ecosystems: idx_meta.ecosystems,
                        scanned_count: idx_meta.total_advisories,
                        corrupted_shards,
                        index_sha256_verified: all_digests_ok,
                    });
                }
            }
        }
    }

    // 2. Legacy monolithic `osv-index.json`.
    let index_file = db_dir.join("osv-index.json");
    if let Ok(meta) = fs::symlink_metadata(&index_file) {
        if !meta.file_type().is_symlink() && meta.is_file() && meta.len() <= MAX_INDEX_FILE_BYTES {
            let bytes = fs::read(&index_file)
                .map_err(|e| format!("cannot read osv-index.json: {e}"))?;
            let parsed = parse_osv_shard_streaming(&bytes, &needed_keys)
                .map_err(|e| format!("invalid osv-index.json: {e}"))?;
            return Ok(LoadedOsvDb {
                advisories_by_package: parsed.matched,
                ecosystems: parsed.ecosystems,
                scanned_count: parsed.total_advisories,
                corrupted_shards: Vec::new(),
                index_sha256_verified: false,
            });
        }
    }

    // Fallback: stream directly from `<db_dir>/**/*.zip` and `<db_dir>/**/*.json`, keeping ONLY
    // advisories for packages actually present in `deps` so memory stays tiny.
    let mut zips: Vec<PathBuf> = Vec::new();
    let mut jsons: Vec<PathBuf> = Vec::new();
    collect_db_files(db_dir, 0, &mut zips, &mut jsons);
    zips.sort();
    jsons.sort();

    let mut matched_map: BTreeMap<String, Vec<CompactAdvisory>> = BTreeMap::new();
    let mut ecosystems: BTreeSet<String> = BTreeSet::new();
    let mut scanned_count = 0_usize;

    for zp in &zips {
        // Skip ecosystem ZIPs that have zero dependencies in `deps`.
        if let Some(parent_eco) = zp
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .and_then(Ecosystem::from_osv_name)
        {
            if !deps.iter().any(|d| d.ecosystem == parent_eco) {
                continue;
            }
            ecosystems.insert(parent_eco.osv_name().to_string());
        }
        let _ = for_each_json_in_zip(zp, |_name, bytes| {
            scanned_count += 1;
            for adv in parse_osv_advisory_json(bytes) {
                ecosystems.insert(adv.ecosystem.osv_name().to_string());
                let key = pkg_index_key(adv.ecosystem, &adv.package_norm);
                if needed_keys.contains(&key) {
                    matched_map.entry(key).or_default().push(adv);
                }
            }
        });
    }

    for jp in &jsons {
        if jp.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
            n.starts_with("osv-index") || n == "current.json" || n == "metadata.json"
        }) {
            continue;
        }
        if let Some(bytes) = open_regular_non_symlink_bounded(jp, MAX_SINGLE_ENTRY_BYTES as u64) {
            scanned_count += 1;
            for adv in parse_osv_advisory_json(&bytes) {
                ecosystems.insert(adv.ecosystem.osv_name().to_string());
                let key = pkg_index_key(adv.ecosystem, &adv.package_norm);
                if needed_keys.contains(&key) {
                    matched_map.entry(key).or_default().push(adv);
                }
            }
        }
    }

    Ok(LoadedOsvDb {
        advisories_by_package: matched_map,
        ecosystems: ecosystems.into_iter().collect(),
        scanned_count,
        corrupted_shards: Vec::new(),
        index_sha256_verified: false,
    })
}

/// Evaluates all advisories for a single `LockedDependency`.
#[must_use]
pub fn match_dependency_advisories(
    dep: &LockedDependency,
    db: &BTreeMap<String, Vec<CompactAdvisory>>,
) -> Vec<AdvisoryMatch> {
    match_dependency_advisories_with_release(dep, db, None)
}

/// Evaluates all advisories for a single `LockedDependency`, optionally filtering OS-scoped
/// advisories by exact distribution release (e.g. `"12"` for Debian 12, `"3.20"` for Alpine 3.20).
#[must_use]
pub fn match_dependency_advisories_with_release(
    dep: &LockedDependency,
    db: &BTreeMap<String, Vec<CompactAdvisory>>,
    os_release: Option<&str>,
) -> Vec<AdvisoryMatch> {
    let key = pkg_index_key(dep.ecosystem, &dep.normalized_name);
    let Some(advisories) = db.get(&key) else {
        return Vec::new();
    };
    let want_rel = os_release
        .map(|r| {
            r.trim()
                .trim_start_matches('v')
                .trim_start_matches('V')
                .to_ascii_lowercase()
        })
        .filter(|s| !s.is_empty());

    let mut matches: Vec<AdvisoryMatch> = Vec::new();
    let mut seen_ids: BTreeSet<String> = BTreeSet::new();

    for adv in advisories {
        if let (Some(ref want), Some(ref adv_rel)) = (&want_rel, &adv.ecosystem_release) {
            let rel_match = adv_rel == want
                || adv_rel.starts_with(&format!("{want}."))
                || want.starts_with(&format!("{adv_rel}."));
            if !rel_match {
                continue;
            }
        }
        let Some(fixed_version) = match_advisory_version(adv, &dep.version) else {
            continue;
        };
        let primary_cve = extract_canonical_cve(&adv.id, &adv.aliases);
        let dedup_id = primary_cve.clone().unwrap_or_else(|| adv.id.clone());
        if !seen_ids.insert(dedup_id) {
            continue;
        }
        let mut all_aliases = vec![adv.id.clone()];
        for a in &adv.aliases {
            if !all_aliases.contains(a) {
                all_aliases.push(a.clone());
            }
        }
        matches.push(AdvisoryMatch {
            advisory_id: adv.id.clone(),
            primary_cve,
            aliases: all_aliases,
            severity: adv.severity.clone(),
            cvss_score: adv.cvss_score,
            cwe_ids: adv.cwe_ids.clone(),
            summary: adv.summary.clone(),
            unmaintained: adv.unmaintained,
            fixed_version,
        });
    }

    matches
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_osv_json_and_matches_introduced_fixed_ranges() {
        let sample = br#"{
          "id": "GHSA-test-1234-5678",
          "aliases": ["CVE-2026-99999"],
          "summary": "Heap buffer overflow in pillow",
          "severity": [{"type": "CVSS_V3", "score": "CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:U/C:H/I:H/A:H"}],
          "database_specific": {"severity": "CRITICAL", "cwe_ids": ["CWE-122"]},
          "affected": [{
            "package": {"ecosystem": "PyPI", "name": "Pillow"},
            "ranges": [{
              "type": "ECOSYSTEM",
              "events": [{"introduced": "10.0.0"}, {"fixed": "12.2.1"}]
            }]
          }]
        }"#;
        let advs = parse_osv_advisory_json(sample);
        assert_eq!(advs.len(), 1);
        assert_eq!(advs[0].package_norm, "pillow");
        assert_eq!(advs[0].severity, "critical");
        assert!(advs[0].cvss_score.is_some_and(|s| s >= 9.0));
        assert_eq!(
            match_advisory_version(&advs[0], "12.2.0"),
            Some(Some(String::from("12.2.1")))
        );
        assert_eq!(match_advisory_version(&advs[0], "12.2.1"), None);
        assert_eq!(match_advisory_version(&advs[0], "9.5.0"), None);
    }

    #[test]
    fn an_unmaintained_notice_is_told_from_a_vulnerability() {
        let doc = |word: &str| {
            format!(
                r#"{{"id":"RUSTSEC-2025-0001","summary":"x","affected":[{{"package":{{"name":"old","ecosystem":"crates.io"}},
                "ranges":[{{"type":"SEMVER","events":[{{"introduced":"0.0.0-0"}}]}}],"database_specific":{{"informational":{word}}}}}]}}"#
            )
        };
        let read = |word: &str| parse_osv_advisory_json(doc(word).as_bytes()).remove(0).unmaintained;
        assert!(read("\"unmaintained\""));
        assert!(!read("\"unsound\""));
        assert!(!read("null"));
    }

    #[test]
    fn sha256_matches_nist_vector_and_rejects_tampered_shard() {
        assert_eq!(
            sha256_hex_bytes(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        // CVSS v4.0 subsequent system impact (SC/SI/SA) elevates score.
        let v4 = serde_json::json!("CVSS:4.0/AV:N/AC:L/PR:N/UI:N/VC:N/VI:N/VA:N/SC:H/SI:H/SA:H");
        assert!(parse_cvss_score(&v4).is_some_and(|s| s >= 9.0));

        let tmp = std::env::temp_dir().join(format!("fdai_osv_sha_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        assert!(fs::create_dir_all(&tmp).is_ok());
        let mut by_pkg = BTreeMap::new();
        by_pkg.insert(
            String::from("PyPI::pillow"),
            vec![CompactAdvisory {
                id: String::from("GHSA-sha-1"),
                aliases: vec![String::from("CVE-2026-0001")],
                ecosystem: Ecosystem::PyPi,
                ecosystem_release: None,
                package_norm: String::from("pillow"),
                severity: String::from("high"),
                cvss_score: Some(8.1),
                cwe_ids: vec![String::from("CWE-122")],
                summary: String::from("test"),
                unmaintained: false,
                ranges: vec![VersionRangeEvent {
                    introduced: String::from("0"),
                    fixed: Some(String::from("12.0.0")),
                    last_affected: None,
                }],
                exact_versions: Vec::new(),
            }],
        );
        let idx = CompactOsvIndex {
            schema_version: 2,
            built_at_unix_s: 1_700_000_000,
            ecosystems: vec![String::from("PyPI")],
            total_advisories: 1,
            by_package: by_pkg,
        };
        let meta = write_sharded_osv_index(&tmp, &idx);
        assert!(meta.is_ok());
        let dep = LockedDependency {
            ecosystem: Ecosystem::PyPi,
            name: String::from("Pillow"),
            normalized_name: String::from("pillow"),
            version: String::from("11.0.0"),
            purl: String::from("pkg:pypi/pillow@11.0.0"),
            lockfile_path: String::from("requirements.txt"),
            lockfile_line: 1,
            direct: true,
            license_spdx: String::from("MIT"),
        };
        let loaded_ok = load_or_match_offline_db(&tmp, std::slice::from_ref(&dep));
        assert!(loaded_ok.as_ref().is_ok_and(|l| l.index_sha256_verified && l.corrupted_shards.is_empty()));

        // Tamper with the shard bytes -> must fail-closed and report corrupted shard.
        let shard = tmp.join("osv-index-pypi.json");
        assert!(fs::write(&shard, b"{\"tampered\":true}").is_ok());
        let loaded_bad = load_or_match_offline_db(&tmp, &[dep]);
        assert!(loaded_bad.as_ref().is_ok_and(|l| !l.index_sha256_verified
            && l.corrupted_shards.iter().any(|c| c.contains("sha256_mismatch"))));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn wave9_streaming_osv_visitor_matches_and_skips_unneeded_packages() {
        let mut by_pkg = BTreeMap::new();
        for i in 0..200 {
            by_pkg.insert(
                format!("pypi:pkg-{i}"),
                vec![CompactAdvisory {
                    id: format!("GHSA-w9-{i:04}"),
                    aliases: vec![format!("CVE-2026-{i:04}")],
                    ecosystem: Ecosystem::PyPi,
                    ecosystem_release: None,
                    package_norm: format!("pkg-{i}"),
                    severity: String::from("high"),
                    cvss_score: Some(8.2),
                    cwe_ids: vec![String::from("CWE-79")],
                    summary: format!("Synthetic advisory {i}"),
                    unmaintained: false,
                    ranges: vec![VersionRangeEvent {
                        introduced: String::from("1.0.0"),
                        fixed: Some(String::from("2.0.0")),
                        last_affected: None,
                    }],
                    exact_versions: Vec::new(),
                }],
            );
        }
        let idx = CompactOsvIndex {
            schema_version: 2,
            built_at_unix_s: 1_700_000_000,
            ecosystems: vec![String::from("PyPI")],
            total_advisories: 200,
            by_package: by_pkg,
        };
        let bytes = serde_json::to_vec(&idx).unwrap_or_default();
        let mut needed = BTreeSet::new();
        needed.insert(String::from("pypi:pkg-42"));
        needed.insert(String::from("pypi:pkg-199"));
        let parsed = parse_osv_shard_streaming(&bytes, &needed);
        assert!(parsed.is_ok());
        if let Ok(p) = parsed {
            assert_eq!(p.total_advisories, 200);
            assert_eq!(p.matched.len(), 2);
            assert!(p.matched.contains_key("pypi:pkg-42"));
            assert!(p.matched.contains_key("pypi:pkg-199"));
            assert!(!p.matched.contains_key("pypi:pkg-0"));
        }
    }

    #[test]
    fn wave10_byte_offset_seek_index_verifies_slice_sha256_and_rejects_tamper() {
        let tmp = std::env::temp_dir().join(format!("fdai_osv_off_w10_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        assert!(fs::create_dir_all(&tmp).is_ok());

        let mut by_pkg = BTreeMap::new();
        for i in 0..50 {
            let norm = format!("lib-{i}");
            let key = pkg_index_key(Ecosystem::PyPi, &norm);
            by_pkg.insert(
                key,
                vec![CompactAdvisory {
                    id: format!("GHSA-off-{i:04}"),
                    aliases: vec![format!("CVE-2026-9{i:03}")],
                    ecosystem: Ecosystem::PyPi,
                    ecosystem_release: None,
                    package_norm: norm,
                    severity: String::from("high"),
                    cvss_score: Some(8.4),
                    cwe_ids: vec![String::from("CWE-78")],
                    summary: format!("Offset test advisory {i}"),
                    unmaintained: false,
                    ranges: vec![VersionRangeEvent {
                        introduced: String::from("0"),
                        fixed: Some(String::from("2.0.0")),
                        last_affected: None,
                    }],
                    exact_versions: Vec::new(),
                }],
            );
        }
        let idx = CompactOsvIndex {
            schema_version: 2,
            built_at_unix_s: 1_700_000_000,
            ecosystems: vec![String::from("PyPI")],
            total_advisories: 50,
            by_package: by_pkg,
        };
        let meta = write_sharded_osv_index(&tmp, &idx);
        assert!(meta.is_ok());
        assert!(tmp.join("osv-index-pypi.json.off").is_file());

        let dep = LockedDependency {
            ecosystem: Ecosystem::PyPi,
            name: String::from("lib-37"),
            normalized_name: String::from("lib-37"),
            version: String::from("1.0.0"),
            purl: String::from("pkg:pypi/lib-37@1.0.0"),
            lockfile_path: String::from("requirements.txt"),
            lockfile_line: 1,
            direct: true,
            license_spdx: String::from("MIT"),
        };
        let key37 = pkg_index_key(Ecosystem::PyPi, "lib-37");
        let ok = load_or_match_offline_db(&tmp, std::slice::from_ref(&dep));
        assert!(ok.as_ref().is_ok_and(|l| l.index_sha256_verified && l.advisories_by_package.contains_key(&key37)));

        // Tamper 1 byte inside the JSON shard -> slice SHA-256 verification MUST fail closed!
        let shard_p = tmp.join("osv-index-pypi.json");
        let mut raw = fs::read(&shard_p).unwrap_or_default();
        if let Some(pos) = raw.windows(16).position(|w| w == b"Offset test advi") {
            raw[pos] = b'X';
        }
        assert!(fs::write(&shard_p, &raw).is_ok());
        // Check tampered package (`lib-0`) triggers slice_sha256_mismatch!
        let dep0 = LockedDependency {
            ecosystem: Ecosystem::PyPi,
            name: String::from("lib-0"),
            normalized_name: String::from("lib-0"),
            version: String::from("1.0.0"),
            purl: String::from("pkg:pypi/lib-0@1.0.0"),
            lockfile_path: String::from("requirements.txt"),
            lockfile_line: 1,
            direct: true,
            license_spdx: String::from("MIT"),
        };
        let bad = load_or_match_offline_db(&tmp, &[dep0]);
        assert!(bad.as_ref().is_ok_and(|l| !l.index_sha256_verified
            && l.corrupted_shards.iter().any(|c| c.contains("slice_sha256_mismatch"))));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn open_regular_non_symlink_bounded_rejects_oversized() {
        let tmp = std::env::temp_dir().join(format!("fdai_osv_bnd_{}", std::process::id()));
        let _ = fs::create_dir_all(&tmp);
        let fp = tmp.join("sample.json");
        assert!(fs::write(&fp, b"{\"id\":\"OSV-1\"}").is_ok());
        assert!(open_regular_non_symlink_bounded(&fp, 64).is_some());
        assert!(open_regular_non_symlink_bounded(&fp, 4).is_none());
        let _ = fs::remove_dir_all(&tmp);
    }
}
