// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Safe (`#![forbid(unsafe_code)]`) Disk-Spill Arena for cold Datalog strata.
//!
//! Spills `ColumnarRelation`s to temporary binary pages (`u32` little-endian) inside a private
//! mode-`0700` directory with `O_NOFOLLOW | 0o600` files, collision-free slot names, and
//! SHA-256 tamper verification on restore. Temporary files are cleaned up on Drop.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{BufReader, BufWriter, Read, Write};
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::csr::ColumnarRelation;
use crate::sha256_hex;

pub const MAX_SPILL_ARITY: usize = 32;
pub const MAX_SPILL_ROWS: usize = 5_000_000;
const INITIAL_RESTORE_RESERVE_CAP: usize = 65_536;

static SPILL_SEQ: AtomicU64 = AtomicU64::new(1);
static SLOT_FILE_SEQ: AtomicU64 = AtomicU64::new(1);

#[cfg(unix)]
const fn spill_o_nofollow() -> i32 {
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

#[derive(Clone, Debug)]
struct SpillSlot {
    path: PathBuf,
    arity: usize,
    row_count: usize,
    sha256: String,
}

/// Manages spilled cold relations on disk under an isolated private `0700` temporary directory.
#[derive(Debug)]
pub struct DiskSpillArena {
    root_dir: PathBuf,
    slots: BTreeMap<String, SpillSlot>,
    pub total_bytes_spilled: u64,
    pub total_spills: usize,
}

impl DiskSpillArena {
    pub fn new(base_dir: Option<&Path>) -> std::io::Result<Self> {
        let seq = SPILL_SEQ.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let parent = base_dir
            .map(Path::to_path_buf)
            .unwrap_or_else(std::env::temp_dir);
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0_u128, |d| d.as_nanos());
        let root_dir = parent.join(format!("fdai_analyzer_spill_{pid}_{seq}_{nonce:x}"));
        let mut builder = DirBuilder::new();
        #[cfg(unix)]
        {
            builder.mode(0o700);
        }
        builder.create(&root_dir)?;
        Ok(Self {
            root_dir,
            slots: BTreeMap::new(),
            total_bytes_spilled: 0,
            total_spills: 0,
        })
    }

    fn sanitize_filename(name: &str) -> String {
        name.chars()
            .take(64)
            .map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' })
            .collect()
    }

    /// Writes `rel` to disk with `O_NOFOLLOW | 0o600` + SHA-256 digest and clears its in-memory rows.
    /// Rejects oversized arity/rows Fail-Closed BEFORE clearing memory (zero silent data loss).
    pub fn spill_relation(&mut self, rel: &mut ColumnarRelation) -> std::io::Result<u64> {
        if rel.arity > MAX_SPILL_ARITY || rel.rows.len() > MAX_SPILL_ROWS {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "relation exceeds MAX_SPILL_ARITY or MAX_SPILL_ROWS",
            ));
        }
        let slot_seq = SLOT_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
        let fname = format!("{slot_seq}_{}.spill", Self::sanitize_filename(&rel.name));
        let path = self.root_dir.join(fname);

        let mut payload = Vec::with_capacity(16 + rel.rows.len().saturating_mul(rel.arity).saturating_mul(4));
        let arity_u32 = u32::try_from(rel.arity).unwrap_or(0);
        let rows_u64 = u64::try_from(rel.rows.len()).unwrap_or(0);
        payload.extend_from_slice(b"FSP1");
        payload.extend_from_slice(&arity_u32.to_le_bytes());
        payload.extend_from_slice(&rows_u64.to_le_bytes());
        for row in &rel.rows {
            for &val in row {
                payload.extend_from_slice(&val.to_le_bytes());
            }
        }
        let digest = sha256_hex(&payload);

        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            opts.mode(0o600).custom_flags(spill_o_nofollow());
        }
        let file = opts.open(&path)?;
        let mut writer = BufWriter::new(file);
        writer.write_all(&payload)?;
        writer.flush()?;

        let bytes = payload.len() as u64;
        let slot = SpillSlot {
            path,
            arity: rel.arity,
            row_count: rel.rows.len(),
            sha256: digest,
        };
        if let Some(old_slot) = self.slots.insert(rel.name.clone(), slot) {
            let _ = fs::remove_file(&old_slot.path);
        }
        self.total_bytes_spilled = self.total_bytes_spilled.saturating_add(bytes);
        self.total_spills = self.total_spills.saturating_add(1);

        // Immediately release heap memory.
        rel.rows.clear();
        rel.rows.shrink_to_fit();
        Ok(bytes)
    }

    /// Restores a previously spilled relation losslessly after verifying `O_NOFOLLOW` and SHA-256 integrity.
    pub fn restore_relation(&self, name: &str) -> std::io::Result<Option<ColumnarRelation>> {
        let Some(slot) = self.slots.get(name) else {
            return Ok(None);
        };
        let mut opts = OpenOptions::new();
        opts.read(true);
        #[cfg(unix)]
        {
            opts.custom_flags(spill_o_nofollow());
        }
        let file = opts.open(&slot.path)?;
        let meta = file.metadata()?;
        let expected_bytes = 16_u64
            .saturating_add((slot.row_count as u64).saturating_mul(slot.arity as u64).saturating_mul(4));
        if !meta.is_file() || meta.len() != expected_bytes {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "spill file type or byte length mismatch",
            ));
        }
        let mut raw = Vec::with_capacity(usize::try_from(expected_bytes).unwrap_or(0));
        BufReader::new(file).take(expected_bytes.saturating_add(1)).read_to_end(&mut raw)?;
        if sha256_hex(&raw) != slot.sha256 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "spill file SHA-256 integrity mismatch",
            ));
        }
        let mut cursor = std::io::Cursor::new(&raw);

        let mut magic = [0_u8; 4];
        cursor.read_exact(&mut magic)?;
        if &magic != b"FSP1" {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "invalid spill header magic",
            ));
        }
        let mut arity_buf = [0_u8; 4];
        cursor.read_exact(&mut arity_buf)?;
        let arity = u32::from_le_bytes(arity_buf) as usize;
        if arity > MAX_SPILL_ARITY {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "spill arity exceeds MAX_SPILL_ARITY",
            ));
        }

        let mut count_buf = [0_u8; 8];
        cursor.read_exact(&mut count_buf)?;
        let count_u64 = u64::from_le_bytes(count_buf);
        if count_u64 > MAX_SPILL_ROWS as u64 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "spill row count exceeds MAX_SPILL_ROWS",
            ));
        }
        let count = count_u64 as usize;

        let mut rel = ColumnarRelation::new(name, arity);
        rel.rows.reserve(count.min(INITIAL_RESTORE_RESERVE_CAP));
        let mut val_buf = [0_u8; 4];
        for _ in 0..count {
            let mut row = Vec::with_capacity(arity);
            for _ in 0..arity {
                cursor.read_exact(&mut val_buf)?;
                row.push(u32::from_le_bytes(val_buf));
            }
            rel.rows.push(row);
        }
        if arity != slot.arity || count != slot.row_count {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "spill slot metadata mismatch",
            ));
        }
        Ok(Some(rel))
    }

    #[must_use]
    pub fn is_spilled(&self, name: &str) -> bool {
        self.slots.contains_key(name)
    }

    #[must_use]
    pub fn spilled_count(&self) -> usize {
        self.slots.len()
    }
}

impl Drop for DiskSpillArena {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root_dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spill_rejects_tampered_file_and_prevents_name_collision() {
        let arena_res = DiskSpillArena::new(None);
        assert!(arena_res.is_ok());
        if let Ok(mut arena) = arena_res {
            let mut r1 = ColumnarRelation::new("rel-a", 2);
            r1.push_unchecked(vec![1, 2]);
            r1.canonicalize();
            let mut r2 = ColumnarRelation::new("rel_a", 2);
            r2.push_unchecked(vec![3, 4]);
            r2.canonicalize();
            assert!(arena.spill_relation(&mut r1).is_ok());
            assert!(arena.spill_relation(&mut r2).is_ok());
            assert!(arena
                .restore_relation("rel-a")
                .is_ok_and(|o| o.is_some_and(|r| r.rows == vec![vec![1, 2]])));
            assert!(arena
                .restore_relation("rel_a")
                .is_ok_and(|o| o.is_some_and(|r| r.rows == vec![vec![3, 4]])));
            // Tamper 1 byte in spilled file -> SHA-256 verification MUST fail closed!
            if let Some(slot) = arena.slots.get("rel-a") {
                let p = slot.path.clone();
                if let Ok(mut raw) = fs::read(&p) {
                    if let Some(last) = raw.last_mut() {
                        *last ^= 0xFF;
                    }
                    assert!(fs::write(&p, &raw).is_ok());
                }
            }
            assert!(arena.restore_relation("rel-a").is_err());
        }
    }
}
