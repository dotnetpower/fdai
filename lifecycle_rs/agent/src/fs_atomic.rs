// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Crash-safe owner-only (0600) atomic file replacement shared by the installation key store
//! and the transition journal: create temp (0600) -> write -> fsync -> rename -> fsync dir.

use std::fs::{self, File, OpenOptions};
use std::io::Write as _;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Atomically replaces `path` with `bytes`. The temp file is created with mode 0600 from the
/// first byte (never world-readable), fsynced, renamed over the target, and the parent
/// directory is fsynced so the rename survives power loss.
pub fn write_private_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)
        .map_err(|e| format!("failed to create directory {}: {e}", parent.display()))?;
    let file_name = path
        .file_name()
        .ok_or_else(|| format!("invalid target path {}", path.display()))?
        .to_string_lossy()
        .into_owned();
    let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp_path = parent.join(format!(".{file_name}.tmp.{}.{seq}", std::process::id()));
    let result = write_and_rename(&tmp_path, path, parent, bytes);
    if result.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }
    result
}

fn write_and_rename(tmp_path: &Path, path: &Path, parent: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        opts.mode(0o600);
    }
    let mut file = opts
        .open(tmp_path)
        .map_err(|e| format!("failed to create temp file {}: {e}", tmp_path.display()))?;
    file.write_all(bytes)
        .map_err(|e| format!("failed to write temp file {}: {e}", tmp_path.display()))?;
    file.sync_all()
        .map_err(|e| format!("failed to fsync temp file {}: {e}", tmp_path.display()))?;
    drop(file);
    fs::rename(tmp_path, path)
        .map_err(|e| format!("failed to atomically replace {}: {e}", path.display()))?;
    sync_dir(parent);
    Ok(())
}

/// Best-effort directory fsync (no-op where directories cannot be opened, e.g. Windows).
fn sync_dir(dir: &Path) {
    if let Ok(handle) = File::open(dir) {
        let _ = handle.sync_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_owner_only_and_replaces_atomically() -> Result<(), String> {
        let dir = std::env::temp_dir().join(format!("fdai-fs-atomic-{}", std::process::id()));
        let target = dir.join("nested").join("secret.bin");
        write_private_atomic(&target, b"one")?;
        write_private_atomic(&target, b"two")?;
        assert_eq!(fs::read(&target).map_err(|e| e.to_string())?, b"two");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = fs::metadata(&target).map_err(|e| e.to_string())?.permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let leftovers = fs::read_dir(target.parent().ok_or("parent")?)
            .map_err(|e| e.to_string())?
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp."))
            .count();
        assert_eq!(leftovers, 0);
        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }
}
