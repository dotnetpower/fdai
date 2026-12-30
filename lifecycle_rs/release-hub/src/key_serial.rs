// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use crate::hub_state::{CatalogError, ReleaseHubState};
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgWireClient};
use fdai_http_runtime::release_key_serial::{
    normalize_serial, serial_origin, ReleaseKeyBinding, SignedReleaseKeyBinding,
};
use fdai_http_runtime::ring::{
    rand::{SecureRandom, SystemRandom},
    signature::{Ed25519KeyPair, KeyPair},
};
use std::{
    fs,
    io::{self, Write},
    path::Path,
    time::Duration,
};

const STORAGE_ERROR: &str = "Release key serial registry is unavailable.";
const SERIAL_CONFLICT: &str = "Release key serial is already bound to another key.";

pub struct SerialPublisher {
    pub origin: String,
    signer: Ed25519KeyPair,
    proof: tokio::sync::OnceCell<SignedReleaseKeyBinding>,
}

impl SerialPublisher {
    pub fn from_env(remote_origin: Option<&str>) -> Result<Option<Self>, &'static str> {
        let origin = std::env::var_os("FDAI_RELEASE_HUB_SERIAL_ORIGIN");
        let key = std::env::var_os("FDAI_RELEASE_HUB_SERIAL_SIGNING_KEY_FILE");
        let (origin, path) = match (origin, key) {
            (None, None) => return Ok(None),
            (Some(origin), Some(path)) => (origin, path),
            _ => return Err("Configure both the Release key serial origin and signing key file."),
        };
        let origin = origin
            .to_str()
            .and_then(serial_origin)
            .ok_or("Invalid Release key serial origin.")?;
        if remote_origin.is_some_and(|remote| serial_origin(remote).as_deref() != Some(&origin)) {
            return Err("Release key serial origin does not match the deployed Hub origin.");
        }
        let bytes =
            fs::read(path).map_err(|_| "Cannot read the Release key serial signing key file.")?;
        let signer = Ed25519KeyPair::from_pkcs8_maybe_unchecked(&bytes)
            .map_err(|_| "Release key serial signing key must be an Ed25519 PKCS#8 DER file.")?;
        Ok(Some(Self {
            origin,
            signer,
            proof: tokio::sync::OnceCell::new(),
        }))
    }
}

pub async fn publish<'a>(
    st: &'a ReleaseHubState,
    requested: Option<&str>,
) -> Result<Option<&'a SignedReleaseKeyBinding>, CatalogError> {
    let requested = requested
        .map(|serial| {
            normalize_serial(serial).ok_or_else(|| {
                CatalogError::bad_request(
                    "Invalid Release key serial; use four groups of four letters or digits.",
                )
            })
        })
        .transpose()?;
    let publisher = st
        .serial_publisher
        .as_ref()
        .map_err(|msg| CatalogError::unavailable(*msg))?;
    let Some(publisher) = publisher else {
        if requested.is_some() {
            return Err(CatalogError::unavailable(
                "Release key serial lookup is not configured.",
            ));
        }
        return Ok(None);
    };
    if publisher.signer.public_key().as_ref() == st.public_key_bytes.as_slice() {
        return Err(CatalogError::unavailable(
            "The Release key serial signer must differ from the Release signing key.",
        ));
    }
    let binding = ReleaseKeyBinding::new(&publisher.origin, &st.public_key_pem)
        .ok_or_else(|| CatalogError::unavailable("Release signing public key is unavailable."))?;
    if requested
        .as_ref()
        .is_some_and(|serial| serial != &binding.serial)
    {
        return Err(CatalogError::new(
            404,
            "Release key serial is not active on this Hub.",
        ));
    }
    publisher
        .proof
        .get_or_try_init(|| async {
            persist(st, &binding).await?;
            Ok(binding.sign(&publisher.signer))
        })
        .await
        .map(Some)
}

async fn persist(st: &ReleaseHubState, binding: &ReleaseKeyBinding) -> Result<(), CatalogError> {
    let encoded =
        serde_json::to_string(binding).map_err(|_| CatalogError::unavailable(STORAGE_ERROR))?;
    if let Some(pg) = &st.pg_ledger {
        let stored = tokio::time::timeout(Duration::from_secs(3), async {
            PgWireClient::query_once(&pg.cfg, "CREATE TABLE IF NOT EXISTS fdai_release_key_serials (serial TEXT PRIMARY KEY, binding_json TEXT NOT NULL)").await?;
            let serial = pg_quote_literal(&binding.serial);
            let json = pg_quote_literal(&encoded);
            PgWireClient::query_once(&pg.cfg, &format!("INSERT INTO fdai_release_key_serials (serial, binding_json) VALUES ({serial}, {json}) ON CONFLICT (serial) DO NOTHING")).await?;
            PgWireClient::query_once(&pg.cfg, &format!("SELECT binding_json FROM fdai_release_key_serials WHERE serial = {serial}")).await
        }).await.map_err(|_| CatalogError::unavailable(STORAGE_ERROR))?
            .map_err(|_| CatalogError::unavailable(STORAGE_ERROR))?;
        let value = stored
            .rows
            .first()
            .and_then(|row| row.first())
            .and_then(Option::as_deref)
            .ok_or_else(|| CatalogError::unavailable(STORAGE_ERROR))?;
        if !same_binding(value, binding) {
            return Err(CatalogError::conflict(SERIAL_CONFLICT));
        }
    } else {
        let directory = st
            .state_path
            .as_ref()
            .ok_or_else(|| CatalogError::unavailable(STORAGE_ERROR))?
            .with_extension("key-serials");
        let binding = binding.clone();
        let matched =
            tokio::task::spawn_blocking(move || persist_file(&directory, &binding, &encoded))
                .await
                .map_err(|_| CatalogError::unavailable(STORAGE_ERROR))?
                .map_err(|_| CatalogError::unavailable(STORAGE_ERROR))?;
        if !matched {
            return Err(CatalogError::conflict(SERIAL_CONFLICT));
        }
    }
    Ok(())
}

fn same_binding(stored: &str, expected: &ReleaseKeyBinding) -> bool {
    serde_json::from_str::<ReleaseKeyBinding>(stored).is_ok_and(|record| {
        record.serial == expected.serial
            && record.origin == expected.origin
            && record.fingerprint_sha256 == expected.fingerprint_sha256
            && ReleaseKeyBinding::new(&record.origin, &record.public_key_pem).is_some_and(
                |derived| {
                    derived.serial == expected.serial
                        && derived.fingerprint_sha256 == expected.fingerprint_sha256
                },
            )
    })
}

fn persist_file(directory: &Path, binding: &ReleaseKeyBinding, data: &str) -> io::Result<bool> {
    let path = directory.join(&binding.serial);
    match fs::read_to_string(&path) {
        Ok(stored) => return Ok(same_binding(&stored, binding)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }

    fs::create_dir_all(directory)?;
    let mut random = [0; 8];
    SystemRandom::new()
        .fill(&mut random)
        .map_err(|_| io::Error::other("random source unavailable"))?;
    let temp = directory.join(format!(".key-{:016x}.tmp", u64::from_ne_bytes(random)));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)?;
    let result = (|| {
        file.write_all(data.as_bytes())?;
        file.sync_all()?;
        match fs::hard_link(&temp, &path) {
            Ok(()) => {
                #[cfg(unix)]
                fs::File::open(directory)?.sync_all()?;
                Ok(true)
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                Ok(same_binding(&fs::read_to_string(&path)?, binding))
            }
            Err(e) => Err(e),
        }
    })();
    if let Err(e) = fs::remove_file(temp) {
        eprintln!("fdai-release-hub: could not remove temporary serial record: {e}");
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_key_serial_storage_never_reassigns_an_existing_number() -> io::Result<()> {
        let mut random = [0; 8];
        SystemRandom::new()
            .fill(&mut random)
            .map_err(|_| io::Error::other("random source unavailable"))?;
        let directory = std::env::temp_dir().join(format!(
            "fdai-serial-test-{:016x}",
            u64::from_ne_bytes(random)
        ));
        let pem = "-----BEGIN PUBLIC KEY-----\nMCowBQYDK2VwAyEAqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqo=\n-----END PUBLIC KEY-----\n";
        let binding = ReleaseKeyBinding::new("https://example.com", pem)
            .ok_or_else(|| io::Error::other("binding"))?;
        let original = serde_json::to_string(&binding)?;
        let mut rotated = binding.clone();
        rotated.fingerprint_sha256 = String::new();
        let result = (|| {
            assert!(persist_file(&directory, &binding, &original)?);
            assert!(persist_file(&directory, &binding, &original)?);
            assert!(!persist_file(
                &directory,
                &rotated,
                &serde_json::to_string(&rotated)?
            )?);
            assert_eq!(
                fs::read_to_string(directory.join(&binding.serial))?,
                original
            );
            Ok(())
        })();
        fs::remove_dir_all(&directory)?;
        result
    }
}
