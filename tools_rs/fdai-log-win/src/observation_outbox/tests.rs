#![forbid(unsafe_code)]

use std::{
    fs,
    path::{Path, PathBuf},
};

use fdai_contracts::digest::{hex_lower, sha256_hex_raw};
use ring::{
    rand::{SecureRandom, SystemRandom},
    signature::{Ed25519KeyPair, KeyPair},
};
use serde_json::{json, Value};

const BATCH: &str = "0123456789abcdef0123456789abcdef";
const RECEIPT_SCHEMA: &str = "fdai.log_win_observation_receipt.v1";

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let mut nonce = [0; 16];
        SystemRandom::new().fill(&mut nonce).unwrap();
        let dir = std::env::temp_dir().join(format!("fdai-log-win-outbox-{}", hex_lower(&nonce)));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if let Err(err) = fs::remove_dir_all(&self.0) {
            eprintln!("cannot remove observation-outbox test directory: {err}");
        }
    }
}

fn run(dir: &Path, command: &str, args: &[&str]) -> Result<Value, String> {
    let mut absolute_args = vec![command.to_owned(), dir.display().to_string()];
    absolute_args.extend(args.iter().map(|arg| {
        if arg.ends_with(".json") || arg.ends_with(".hex") {
            dir.join(arg).display().to_string()
        } else {
            (*arg).to_owned()
        }
    }));
    super::execute(&absolute_args).map(|status| serde_json::to_value(status).unwrap())
}

fn key() -> Ed25519KeyPair {
    let document = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
    Ed25519KeyPair::from_pkcs8(document.as_ref()).unwrap()
}

fn fixture(dir: &Path) -> Ed25519KeyPair {
    let receiver = key();
    fs::write(
        dir.join("receiver.hex"),
        hex_lower(receiver.public_key().as_ref()),
    )
    .unwrap();
    fs::write(
        dir.join("observation.json"),
        serde_json::to_vec(&json!({
            "schema": "fdai.log_win_observation.v1",
            "generated_at_utc": "2026-12-15T01:00:00Z",
            "analysis_round": 1,
            "assessment": "high_risk_indicators",
            "confirmation": "not_independently_verified",
            "evidence_sufficiency": "insufficient",
            "security_review": true,
            "collection_review": true,
            "finding_counts": {"critical": 0, "high": 1, "medium": 1, "low": 0}
        }))
        .unwrap(),
    )
    .unwrap();
    receiver
}

fn enqueue(dir: &Path) -> Result<Value, String> {
    run(dir, "enqueue", &[BATCH, "observation.json", "receiver.hex"])
}

fn receipt(receiver: &Ed25519KeyPair, digest: &str) -> Vec<u8> {
    let message = format!("{RECEIPT_SCHEMA}\n{BATCH}\n{digest}\n");
    serde_json::to_vec(&json!({
        "schema": RECEIPT_SCHEMA,
        "batch_id": BATCH,
        "envelope_sha256": digest,
        "signature": hex_lower(receiver.sign(message.as_bytes()).as_ref()),
    }))
    .unwrap()
}

#[test]
fn concurrent_enqueue_and_receipt_retries_keep_one_persisted_batch() {
    let scratch = Scratch::new();
    let dir = &scratch.0;
    let receiver = fixture(dir);
    let (first, second) = std::thread::scope(|scope| {
        let first = scope.spawn(|| enqueue(dir));
        let second = scope.spawn(|| enqueue(dir));
        (
            first.join().unwrap().unwrap(),
            second.join().unwrap().unwrap(),
        )
    });
    let envelope = fs::read(dir.join(format!("{BATCH}.observation.json"))).unwrap();
    let digest = sha256_hex_raw(&envelope);
    assert_eq!(first, second);
    assert_eq!(
        first,
        json!({"batch_id": BATCH, "state": "pending", "envelope_sha256": digest})
    );
    fs::write(dir.join("receipt.json"), receipt(&receiver, &digest)).unwrap();

    for _ in 0..2 {
        let state = run(dir, "acknowledge", &["receipt.json"]).unwrap();
        assert_eq!(
            state,
            json!({"batch_id": BATCH, "state": "acknowledged", "envelope_sha256": digest})
        );
    }
    assert_eq!(enqueue(dir).unwrap()["state"], "acknowledged");
    assert_eq!(
        run(dir, "status", &[BATCH]).unwrap()["state"],
        "acknowledged"
    );
    assert_eq!(
        fs::read(dir.join(format!("{BATCH}.observation.json"))).unwrap(),
        envelope
    );
    assert_eq!(
        fs::read_dir(dir).unwrap().count(),
        5,
        "no extra batch or staging files"
    );
}

#[test]
fn wrong_signature_and_mismatched_digest_cannot_acknowledge_delivery() {
    let scratch = Scratch::new();
    let dir = &scratch.0;
    let receiver = fixture(dir);
    let status = enqueue(dir).unwrap();
    let digest = status["envelope_sha256"].as_str().unwrap();
    for invalid in [
        receipt(&receiver, &"00".repeat(32)),
        receipt(&key(), digest),
    ] {
        fs::write(dir.join("receipt.json"), invalid).unwrap();
        assert!(run(dir, "acknowledge", &["receipt.json"])
            .unwrap_err()
            .contains("receiver receipt"));
        assert_eq!(run(dir, "status", &[BATCH]).unwrap()["state"], "pending");
    }
    assert!(!dir.join(format!("{BATCH}.receipt.json")).exists());
    fs::write(dir.join(format!("{BATCH}.receipt.json")), b"{}").unwrap();
    assert!(run(dir, "status", &[BATCH])
        .unwrap_err()
        .contains("invalid stored receipt"));
}

#[test]
fn changed_payload_and_unknown_fields_are_rejected_without_replacing_the_envelope() {
    let scratch = Scratch::new();
    let dir = &scratch.0;
    fixture(dir);
    let first = enqueue(dir).unwrap();
    let source = dir.join("observation.json");
    let mut summary: Value = serde_json::from_slice(&fs::read(&source).unwrap()).unwrap();
    summary["finding_counts"]["high"] = json!(2);
    fs::write(&source, serde_json::to_vec(&summary).unwrap()).unwrap();
    assert!(enqueue(dir)
        .unwrap_err()
        .contains("conflicts with an immutable record"));
    assert_eq!(run(dir, "status", &[BATCH]).unwrap(), first);

    summary["finding_counts"]["raw_event"] = json!("private-placeholder");
    fs::write(&source, serde_json::to_vec(&summary).unwrap()).unwrap();
    let err = enqueue(dir).unwrap_err();
    assert!(err.contains("invalid observation JSON"));
    assert!(!err.contains("private-placeholder"));
    assert!(run(dir, "status", &["../path"])
        .unwrap_err()
        .contains("batch ID"));
}
