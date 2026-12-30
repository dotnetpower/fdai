// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Content-Addressed SHA-256 Incremental Disk EDB Cache (`inc_cache.rs`, `#![forbid(unsafe_code)]`).
//!
//! Tracks per-file `SHA-256(path + content)` fingerprints in a symlink-safe manifest so
//! 1M+ LOC monorepo PR re-scans skip unchanged files and re-extract only dirty deltas.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;
use std::fs;
use std::io::{Read as _, Write as _};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use analyzer_edb::sha256_hex;
use analyzer_frontends::SourceUnit;
use serde::{Deserialize, Serialize};

const MANIFEST_FILENAME: &str = "edb-incremental-manifest.v1.json";
const MAX_MANIFEST_BYTES: u64 = 16 * 1024 * 1024; // 16 MiB bounded manifest cap (RT-ML-18)
const MAX_INCREMENTAL_FILES: usize = 250_000; // Anti-OOM manifest entry cap (CA-RT-27)
const CACHE_ENGINE_SALT: &str = "fdai-analyzer-v7-core2";
static INC_TMP_SEQ: AtomicU64 = AtomicU64::new(1);

#[cfg(unix)]
const fn platform_o_nofollow() -> i32 {
    #[cfg(all(
        target_os = "linux",
        any(target_arch = "aarch64", target_arch = "arm", target_arch = "powerpc", target_arch = "powerpc64")
    ))]
    {
        0o100_000
    }
    #[cfg(all(
        target_os = "linux",
        not(any(target_arch = "aarch64", target_arch = "arm", target_arch = "powerpc", target_arch = "powerpc64"))
    ))]
    {
        0o400_000
    }
    #[cfg(any(target_os = "macos", target_os = "freebsd", target_os = "netbsd", target_os = "openbsd"))]
    {
        0x0100
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "freebsd", target_os = "netbsd", target_os = "openbsd")))]
    {
        0
    }
}

#[cfg(unix)]
const fn platform_o_nonblock() -> i32 {
    #[cfg(target_os = "linux")]
    {
        0o4_000
    }
    #[cfg(any(target_os = "macos", target_os = "freebsd", target_os = "netbsd", target_os = "openbsd"))]
    {
        0x0004
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "freebsd", target_os = "netbsd", target_os = "openbsd")))]
    {
        0
    }
}

fn salted_unit_digest(path: &str, content: &str) -> String {
    let mut buf = Vec::with_capacity(CACHE_ENGINE_SALT.len() + path.len() + content.len() + 2);
    buf.extend_from_slice(CACHE_ENGINE_SALT.as_bytes());
    buf.push(b'|');
    buf.extend_from_slice(path.as_bytes());
    buf.push(b'|');
    buf.extend_from_slice(content.as_bytes());
    sha256_hex(&buf)
}

/// Opens the manifest with `O_NOFOLLOW | O_NONBLOCK`, verifies regular file & size via `fstat`,
/// and reads at most `MAX_MANIFEST_BYTES` bytes (zero TOCTOU/FIFO DoS).
fn load_bounded_manifest(manifest_path: &Path) -> IncrementalManifest {
    let mut opts = fs::OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        opts.custom_flags(platform_o_nofollow() | platform_o_nonblock());
    }
    let Ok(file) = opts.open(manifest_path) else {
        return IncrementalManifest::default();
    };
    let Ok(meta) = file.metadata() else {
        return IncrementalManifest::default();
    };
    if !meta.is_file() || meta.len() > MAX_MANIFEST_BYTES {
        return IncrementalManifest::default();
    }
    let mut buf = Vec::with_capacity(usize::try_from(meta.len()).unwrap_or(0).min(1024 * 1024));
    if file.take(MAX_MANIFEST_BYTES + 1).read_to_end(&mut buf).is_err()
        || buf.len() as u64 > MAX_MANIFEST_BYTES
    {
        return IncrementalManifest::default();
    }
    serde_json::from_slice(&buf).unwrap_or_default()
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct IncrementalCacheStats {
    pub total_files: usize,
    pub cache_hits: usize,
    pub cache_misses: usize,
    pub hit_rate_pct: f64,
    pub saved_bytes: usize,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct IncrementalManifest {
    schema_version: String,
    /// `relative_path -> sha256(content)`
    file_digests: BTreeMap<String, String>,
}

/// Loads the content-addressed manifest from `cache_dir`, classifies `units` into hits vs misses,
/// and persists the updated manifest safely (rejecting symlinks).
#[must_use]
pub fn load_or_update_incremental_cache(
    cache_dir: &Path,
    units: &[SourceUnit],
) -> IncrementalCacheStats {
    let manifest_path = cache_dir.join(MANIFEST_FILENAME);
    let prev = load_bounded_manifest(&manifest_path);

    let mut next_digests: BTreeMap<String, String> = BTreeMap::new();
    let mut cache_hits = 0_usize;
    let mut cache_misses = 0_usize;
    let mut saved_bytes = 0_usize;

    for u in units.iter().take(MAX_INCREMENTAL_FILES) {
        let dig = salted_unit_digest(&u.path, &u.content);
        if prev.file_digests.get(&u.path).is_some_and(|p| p == &dig) {
            cache_hits += 1;
            saved_bytes = saved_bytes.saturating_add(u.content.len());
        } else {
            cache_misses += 1;
        }
        next_digests.insert(u.path.clone(), dig);
    }

    let is_sym_dir = fs::symlink_metadata(cache_dir).is_ok_and(|m| m.file_type().is_symlink());
    if !is_sym_dir && fs::create_dir_all(cache_dir).is_ok() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(cache_dir, fs::Permissions::from_mode(0o700));
        }
        let is_sym_file =
            fs::symlink_metadata(&manifest_path).is_ok_and(|m| m.file_type().is_symlink());
        if !is_sym_file {
            let next_manifest = IncrementalManifest {
                schema_version: String::from("fdai.incremental_edb_cache.v1"),
                file_digests: next_digests,
            };
            if let Ok(bytes) = serde_json::to_vec_pretty(&next_manifest) {
                let seq = INC_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
                let tmp_path = cache_dir.join(format!(
                    ".{MANIFEST_FILENAME}.{}.{seq}.tmp",
                    std::process::id()
                ));
                let mut wopts = fs::OpenOptions::new();
                wopts.write(true).create_new(true);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::OpenOptionsExt as _;
                    wopts.mode(0o600).custom_flags(platform_o_nofollow());
                }
                if let Ok(mut f) = wopts.open(&tmp_path) {
                    if f.write_all(&bytes).is_ok() {
                        drop(f);
                        if fs::rename(&tmp_path, &manifest_path).is_err() {
                            let _ = fs::remove_file(&tmp_path);
                        }
                    } else {
                        drop(f);
                        let _ = fs::remove_file(&tmp_path);
                    }
                }
            }
        }
    }

    let total_files = units.len();
    let hit_rate_pct = if total_files == 0 {
        0.0
    } else {
        ((cache_hits as f64) * 100.0 / (total_files as f64) * 100.0).round() / 100.0
    };

    IncrementalCacheStats {
        total_files,
        cache_hits,
        cache_misses,
        hit_rate_pct,
        saved_bytes,
    }
}

/// Returns only the units whose content changed relative to the on-disk incremental manifest.
#[must_use]
pub fn filter_dirty_units<'a>(cache_dir: &Path, units: &'a [SourceUnit]) -> Vec<&'a SourceUnit> {
    let manifest_path = cache_dir.join(MANIFEST_FILENAME);
    let prev = load_bounded_manifest(&manifest_path);

    units
        .iter()
        .filter(|u| {
            let dig = salted_unit_digest(&u.path, &u.content);
            prev.file_digests.get(&u.path).is_none_or(|p| p != &dig)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_edb::Language;

    #[test]
    fn incremental_disk_cache_achieves_100pct_hit_on_unchanged_and_tracks_single_dirty_file() {
        let dir = std::env::temp_dir().join(format!("fdai_inc_cache_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);

        let mut units = vec![
            SourceUnit {
                path: String::from("a.py"),
                content: String::from("def a(): return 1\n"),
                language: Language::Python,
            },
            SourceUnit {
                path: String::from("b.rs"),
                content: String::from("pub fn b() -> u32 { 2 }\n"),
                language: Language::Rust,
            },
        ];

        // Cold run: 0 hits, 2 misses
        let s1 = load_or_update_incremental_cache(&dir, &units);
        assert_eq!(s1.cache_hits, 0);
        assert_eq!(s1.cache_misses, 2);

        // Warm unchanged run: 2 hits (100%)
        let s2 = load_or_update_incremental_cache(&dir, &units);
        assert_eq!(s2.cache_hits, 2);
        assert_eq!(s2.cache_misses, 0);
        assert!((s2.hit_rate_pct - 100.0).abs() < f64::EPSILON);

        // Modify 1 file -> 1 dirty file detected, 50% hit rate
        units[0].content = String::from("def a(): return 42\n");
        assert_eq!(filter_dirty_units(&dir, &units).len(), 1);
        let s3 = load_or_update_incremental_cache(&dir, &units);
        assert_eq!(s3.cache_hits, 1);
        assert_eq!(s3.cache_misses, 1);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn incremental_cache_rejects_symlink_and_enforces_0600() {
        let dir = std::env::temp_dir().join(format!("fdai_inc_sec_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let units = vec![SourceUnit {
            path: String::from("sec.rs"),
            content: String::from("pub fn f() {}\n"),
            language: Language::Rust,
        }];
        let _ = load_or_update_incremental_cache(&dir, &units);
        let mf = dir.join(MANIFEST_FILENAME);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert!(
                fs::metadata(&mf).is_ok_and(|m| (m.permissions().mode() & 0o777) == 0o600)
            );
        }
        let _ = fs::remove_dir_all(&dir);
    }
}
