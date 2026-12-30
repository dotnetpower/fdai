// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! A private JSON document next to the signed catalog, for records that must not be able to stop the
//! catalog: a failed or conflicting catalog write closes the Hub until it restarts.

use crate::hub_blob_store::{BlobSaveOutcome, HubBlobStore};
use crate::hub_state::CatalogError;
use serde::{de::DeserializeOwned, Serialize};
use std::path::{Path, PathBuf};

pub(crate) enum PrivateDocument {
    Blob(HubBlobStore),
    File(PathBuf),
    Memory(Option<String>),
    Unavailable,
}

fn storage_error(_: impl std::fmt::Debug) -> CatalogError {
    CatalogError::unavailable("Installation record storage is unavailable.")
}

impl PrivateDocument {
    /// The document `name` beside the catalog: in the same container, or in the same directory.
    pub(crate) fn beside(
        blob_store: &Result<Option<HubBlobStore>, &'static str>,
        state_path: Option<&Path>,
        name: &str,
    ) -> Self {
        match (blob_store, state_path) {
            (Ok(Some(blob)), _) => {
                blob.sibling(&format!("state/{name}")).map_or(Self::Unavailable, Self::Blob)
            }
            (Err(_), _) => Self::Unavailable,
            (Ok(None), Some(path)) => Self::File(path.with_file_name(name)),
            (Ok(None), None) => Self::Memory(None),
        }
    }

    pub(crate) async fn load<T: DeserializeOwned + Default>(&self) -> Result<T, CatalogError> {
        let raw = match self {
            Self::Blob(blob) => blob.load_state_json().await.map_err(storage_error)?.map(|(raw, _)| raw),
            // fdai-ignore: fdai-ql/rust-path-traversal reason=the path is the state file of the operator plus a fixed name, never request data
            Self::File(path) => match std::fs::read_to_string(path) {
                Ok(raw) => Some(raw),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                Err(error) => return Err(storage_error(error)),
            },
            Self::Memory(raw) => raw.clone(),
            Self::Unavailable => return Err(storage_error("not configured")),
        };
        raw.map_or_else(|| Ok(T::default()), |raw| serde_json::from_str(&raw).map_err(storage_error))
    }

    /// `false` means another Hub replica saved first; load again and repeat the change.
    pub(crate) async fn save<T: Serialize>(&mut self, document: &T) -> Result<bool, CatalogError> {
        let raw = serde_json::to_string(document).map_err(storage_error)?;
        match self {
            Self::Blob(blob) => match blob.save_or_create_json(&raw).await.map_err(storage_error)? {
                BlobSaveOutcome::Saved { .. } => return Ok(true),
                BlobSaveOutcome::Conflict => return Ok(false),
            },
            Self::File(path) => write_private(path, raw.as_bytes()).map_err(storage_error)?,
            Self::Memory(current) => *current = Some(raw),
            Self::Unavailable => return Err(storage_error("not configured")),
        }
        Ok(true)
    }
}

fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    let temporary = path.with_extension(format!("json.tmp.{}", std::process::id()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    if let Some(parent) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    let mut file = options.open(&temporary)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    // fdai-ignore: fdai-ql/rust-path-traversal reason=the path is the state file of the operator plus a fixed name, never request data
    std::fs::rename(&temporary, path)
}
