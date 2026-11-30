//! Safe (`#![forbid(unsafe_code)]`) Disk-Spill Arena for cold Datalog strata.
//!
//! Spills `ColumnarRelation`s to temporary binary pages (`u32` little-endian) when memory
//! crosses the configured watermark, freeing heap memory deterministically and restoring
//! relations losslessly on demand. Temporary files are cleaned up on Drop.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Write};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::csr::ColumnarRelation;

pub const MAX_SPILL_ARITY: usize = 32;
pub const MAX_SPILL_ROWS: usize = 5_000_000;
const INITIAL_RESTORE_RESERVE_CAP: usize = 65_536;

static SPILL_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug)]
struct SpillSlot {
    path: PathBuf,
    arity: usize,
    row_count: usize,
}

/// Manages spilled cold relations on disk under an isolated temporary directory.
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
        let root_dir = parent.join(format!("fdai_analyzer_spill_{pid}_{seq}"));
        fs::create_dir_all(&root_dir)?;
        #[cfg(unix)]
        {
            let _ = fs::set_permissions(&root_dir, fs::Permissions::from_mode(0o700));
        }
        Ok(Self {
            root_dir,
            slots: BTreeMap::new(),
            total_bytes_spilled: 0,
            total_spills: 0,
        })
    }

    fn sanitize_filename(name: &str) -> String {
        name.chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' })
            .collect()
    }

    /// Writes `rel` to disk and clears its in-memory rows (`shrink_to_fit`) to reclaim RAM.
    pub fn spill_relation(&mut self, rel: &mut ColumnarRelation) -> std::io::Result<u64> {
        let fname = format!("{}.spill", Self::sanitize_filename(&rel.name));
        let path = self.root_dir.join(fname);
        let file = File::create(&path)?;
        let mut writer = BufWriter::new(file);

        let arity_u32 = u32::try_from(rel.arity).unwrap_or(0);
        let rows_u64 = u64::try_from(rel.rows.len()).unwrap_or(0);
        writer.write_all(b"FSP1")?;
        writer.write_all(&arity_u32.to_le_bytes())?;
        writer.write_all(&rows_u64.to_le_bytes())?;

        let mut bytes = 16_u64;
        for row in &rel.rows {
            for &val in row {
                writer.write_all(&val.to_le_bytes())?;
                bytes = bytes.saturating_add(4);
            }
        }
        writer.flush()?;

        let slot = SpillSlot {
            path,
            arity: rel.arity,
            row_count: rel.rows.len(),
        };
        self.slots.insert(rel.name.clone(), slot);
        self.total_bytes_spilled = self.total_bytes_spilled.saturating_add(bytes);
        self.total_spills = self.total_spills.saturating_add(1);

        // Immediately release heap memory.
        rel.rows.clear();
        rel.rows.shrink_to_fit();
        Ok(bytes)
    }

    /// Restores a previously spilled relation losslessly.
    pub fn restore_relation(&self, name: &str) -> std::io::Result<Option<ColumnarRelation>> {
        let Some(slot) = self.slots.get(name) else {
            return Ok(None);
        };
        let file = File::open(&slot.path)?;
        let mut reader = BufReader::new(file);

        let mut magic = [0_u8; 4];
        reader.read_exact(&mut magic)?;
        if &magic != b"FSP1" {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "invalid spill header magic",
            ));
        }
        let mut arity_buf = [0_u8; 4];
        reader.read_exact(&mut arity_buf)?;
        let arity = u32::from_le_bytes(arity_buf) as usize;
        if arity > MAX_SPILL_ARITY {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "spill arity exceeds MAX_SPILL_ARITY",
            ));
        }

        let mut count_buf = [0_u8; 8];
        reader.read_exact(&mut count_buf)?;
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
                reader.read_exact(&mut val_buf)?;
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
