//! Local observation batches and acknowledgments from a pinned receiver.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::Path;

use fdai_contracts::digest::{hex_lower, hex_nibble, sha256_hex_raw};
use ring::rand::{SecureRandom, SystemRandom};
use ring::signature::{UnparsedPublicKey, ED25519};
use serde::{de::DeserializeOwned, Deserialize, Serialize};

use crate::observation::Observation;

#[cfg(test)]
mod tests;

const MAX_RECORD_BYTES: u64 = 16 * 1024;
const RECEIPT_DOMAIN: &str = "fdai.log_win_observation_receipt.v1";

#[derive(Deserialize, Serialize)]
enum EnvelopeSchema {
    #[serde(rename = "fdai.log_win_observation_envelope.v1")]
    V1,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    schema: EnvelopeSchema,
    batch_id: String,
    receiver_public_key: String,
    observation: Observation,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    schema: String,
    batch_id: String,
    envelope_sha256: String,
    signature: String,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum DeliveryState {
    Pending,
    Acknowledged,
}

#[derive(Serialize)]
struct OutboxStatus {
    batch_id: String,
    state: DeliveryState,
    envelope_sha256: String,
}

pub(super) fn run(args: &[String]) -> Result<(), String> {
    let status = execute(args)?;
    let json = serde_json::to_string(&status)
        .map_err(|err| format!("cannot serialize outbox status: {err}"))?;
    writeln!(io::stdout().lock(), "{json}")
        .map_err(|err| format!("cannot write outbox status: {err}"))
}

fn execute(args: &[String]) -> Result<OutboxStatus, String> {
    match args {
        [command, dir, id, observation, receiver_key] if command == "enqueue" => {
            let dir = checked_directory(dir)?;
            batch_id(id)?;
            let observation = read_required(Path::new(observation), "observation")?;
            let observation: Observation = parse_json(&observation, "observation")?;
            observation.validate()?;
            let key = read_required(Path::new(receiver_key), "receiver public key")?;
            let key = std::str::from_utf8(&key)
                .map_err(|_| String::from("receiver public key must be lowercase hexadecimal"))?
                .trim();
            decode_hex::<32>(key, "receiver public key")?;
            let envelope = Envelope {
                schema: EnvelopeSchema::V1,
                batch_id: id.clone(),
                receiver_public_key: key.to_owned(),
                observation,
            };
            publish(
                dir,
                &format!("{id}.observation.json"),
                &encode_json(&envelope)?,
            )?;
            status(dir, id)
        }
        [command, dir, id] if command == "status" => status(checked_directory(dir)?, id),
        [command, dir, receipt] if command == "acknowledge" => {
            let dir = checked_directory(dir)?;
            let receipt: Receipt = parse_json(
                &read_required(Path::new(receipt), "receiver receipt")?,
                "receiver receipt",
            )?;
            let id = &receipt.batch_id;
            let (envelope, digest) = load_envelope(dir, id)?;
            verify_receipt(&receipt, &envelope, &digest)?;
            publish(dir, &format!("{id}.receipt.json"), &encode_json(&receipt)?)?;
            status(dir, id)
        }
        _ => Err(String::from(
            "outbox requires enqueue, status, or acknowledge (use --help)",
        )),
    }
}

fn checked_directory(dir: &str) -> Result<&Path, String> {
    let path = Path::new(dir);
    if !fs::symlink_metadata(path)
        .map_err(|err| format!("cannot open the operator-managed outbox directory: {err}"))?
        .is_dir()
    {
        return Err(String::from(
            "outbox requires a regular directory, not a symlink",
        ));
    }
    Ok(path)
}

fn status(dir: &Path, id: &str) -> Result<OutboxStatus, String> {
    let (envelope, digest) = load_envelope(dir, id)?;
    let state = match read_optional(&dir.join(format!("{id}.receipt.json")), "stored receipt")? {
        None => DeliveryState::Pending,
        Some(bytes) => {
            let receipt: Receipt = parse_json(&bytes, "stored receipt")?;
            verify_receipt(&receipt, &envelope, &digest)?;
            DeliveryState::Acknowledged
        }
    };
    Ok(OutboxStatus {
        batch_id: id.to_owned(),
        state,
        envelope_sha256: digest,
    })
}

fn load_envelope(dir: &Path, id: &str) -> Result<(Envelope, String), String> {
    batch_id(id)?;
    let bytes = read_required(
        &dir.join(format!("{id}.observation.json")),
        "observation envelope",
    )?;
    let envelope: Envelope = parse_json(&bytes, "observation envelope")?;
    if envelope.batch_id != id {
        return Err(String::from("stored envelope does not match its batch ID"));
    }
    envelope.observation.validate()?;
    decode_hex::<32>(&envelope.receiver_public_key, "receiver public key")?;
    Ok((envelope, sha256_hex_raw(&bytes)))
}

fn verify_receipt(receipt: &Receipt, envelope: &Envelope, digest: &str) -> Result<(), String> {
    if receipt.schema != RECEIPT_DOMAIN
        || receipt.batch_id != envelope.batch_id
        || receipt.envelope_sha256 != digest
    {
        return Err(String::from(
            "receiver receipt does not match the stored observation envelope",
        ));
    }
    let key = decode_hex::<32>(&envelope.receiver_public_key, "receiver public key")?;
    let signature = decode_hex::<64>(&receipt.signature, "receiver signature")?;
    let message = format!("{RECEIPT_DOMAIN}\n{}\n{digest}\n", receipt.batch_id);
    UnparsedPublicKey::new(&ED25519, key)
        .verify(message.as_bytes(), &signature)
        .map_err(|_| String::from("receiver receipt signature is not valid for the pinned key"))
}

fn batch_id(id: &str) -> Result<(), String> {
    decode_hex::<16>(id, "batch ID").map(|_| ())
}

fn decode_hex<const N: usize>(value: &str, field: &str) -> Result<[u8; N], String> {
    let bytes = value.as_bytes();
    let invalid = || {
        format!(
            "{field} must be exactly {} lowercase hexadecimal characters",
            2 * N
        )
    };
    if bytes.len() != 2 * N || bytes.iter().any(u8::is_ascii_uppercase) {
        return Err(invalid());
    }
    let mut decoded = [0; N];
    for (pair, byte) in bytes.chunks_exact(2).zip(&mut decoded) {
        let high = hex_nibble(pair[0]).ok_or_else(invalid)?;
        let low = hex_nibble(pair[1]).ok_or_else(invalid)?;
        *byte = high << 4 | low;
    }
    Ok(decoded)
}

fn parse_json<T: DeserializeOwned>(bytes: &[u8], kind: &str) -> Result<T, String> {
    serde_json::from_slice(bytes).map_err(|err| {
        format!(
            "invalid {kind} JSON at line {}, column {}",
            err.line(),
            err.column()
        )
    })
}

fn encode_json(value: &impl Serialize) -> Result<Vec<u8>, String> {
    serde_json::to_vec(value).map_err(|err| format!("cannot serialize outbox record: {err}"))
}

fn read_required(path: &Path, kind: &str) -> Result<Vec<u8>, String> {
    read_optional(path, kind)?.ok_or_else(|| format!("{kind} does not exist"))
}

fn read_optional(path: &Path, kind: &str) -> Result<Option<Vec<u8>>, String> {
    match fs::symlink_metadata(path) {
        Ok(meta) if !meta.is_file() => return Err(format!("{kind} must be a regular file")),
        Ok(meta) if meta.len() > MAX_RECORD_BYTES => return Err(format!("{kind} exceeds 16 KiB")),
        Ok(_) => {}
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(format!("cannot inspect {kind}: {err}")),
    }
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take(MAX_RECORD_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|err| format!("cannot read {kind}: {err}"))?;
    if bytes.len() as u64 > MAX_RECORD_BYTES {
        return Err(format!("{kind} exceeds 16 KiB"));
    }
    Ok(Some(bytes))
}

fn publish(dir: &Path, name: &str, bytes: &[u8]) -> Result<(), String> {
    let mut nonce = [0; 16];
    SystemRandom::new()
        .fill(&mut nonce)
        .map_err(|_| String::from("cannot generate an outbox staging file name"))?;
    let staging = dir.join(format!(".{}.staging", hex_lower(&nonce)));
    let target = dir.join(name);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&staging)
        .map_err(|err| format!("cannot create outbox staging file: {err}"))?;
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);

    // Link a complete record without replacing any previously published bytes.
    let result = written
        .map_err(|err| format!("cannot synchronize outbox record: {err}"))
        .and_then(|()| match fs::hard_link(&staging, &target) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
                if read_required(&target, "existing outbox record")? == bytes {
                    Ok(())
                } else {
                    Err(String::from(
                        "outbox batch conflicts with an immutable record",
                    ))
                }
            }
            Err(err) => Err(format!(
                "cannot publish outbox record on this filesystem: {err}"
            )),
        });
    let cleanup =
        fs::remove_file(staging).map_err(|err| format!("cannot remove outbox staging file: {err}"));
    match (result, cleanup) {
        (Err(err), Err(cleanup_err)) => return Err(format!("{err}; {cleanup_err}")),
        (Err(err), Ok(())) | (Ok(()), Err(err)) => return Err(err),
        (Ok(()), Ok(())) => {}
    }
    #[cfg(unix)]
    File::open(dir)
        .and_then(|file| file.sync_all())
        .map_err(|err| format!("cannot synchronize outbox directory: {err}"))?;
    Ok(())
}
