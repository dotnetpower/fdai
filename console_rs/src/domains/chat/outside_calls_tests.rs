// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use axum::http::{HeaderName, HeaderValue};

const NOW: i64 = 1_797_550_200;
const BODY: &[u8] = br#"{"alert":"cpu","value":97}"#;

fn key() -> String {
    key_from("a-secret-of-this-installation", &"a".repeat(32), 0)
}

fn tag(key: &[u8], content: &[u8]) -> Vec<u8> {
    hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, key), content).as_ref().to_vec()
}

fn with(pairs: &[(&str, String)]) -> HeaderMap {
    pairs.iter().map(|(name, value)| (name.parse::<HeaderName>().expect("name"), HeaderValue::from_str(value).expect("value"))).collect()
}

fn standard(at: i64, body: &[u8]) -> HeaderMap {
    let raw = STANDARD.decode(key().strip_prefix("whsec_").expect("prefix")).expect("base64");
    let signature = STANDARD.encode(tag(&raw, &[format!("msg-1.{at}.").as_bytes(), body].concat()));
    with(&[("webhook-id", String::from("msg-1")), ("webhook-timestamp", at.to_string()), ("webhook-signature", format!("v1,AAAA v1,{signature}"))])
}

#[test]
fn each_check_and_each_renewal_has_its_own_key() {
    let of = |secret: &str, id: &str, number| key_from(secret, id, number);
    let first = of("secret-secret-secret", "a", 0);
    assert_eq!(first, of("secret-secret-secret", "a", 0));
    for other in [of("secret-secret-secret", "b", 0), of("secret-secret-secret", "a", 1), of("another-secret-secret", "a", 0)] {
        assert_ne!(first, other);
    }
    assert_eq!(STANDARD.decode(first.strip_prefix("whsec_").expect("prefix")).expect("base64").len(), 32);
}

#[test]
fn the_three_ways_to_sign_are_known_and_nothing_else() {
    let hex = fdai_contracts::digest::hex_lower(&tag(key().as_bytes(), BODY));
    let body_once = Some(Signed { unique: format!("body:{}", sha256_hex_raw(BODY)), once_for: ONCE_FOR_SECONDS });
    assert_eq!(signed(&with(&[("x-hub-signature-256", format!("sha256={hex}"))]), BODY, &key(), NOW), body_once);
    assert_eq!(signed(&with(&[("x-grafana-alerting-signature", hex.clone())]), BODY, &key(), NOW), body_once);
    assert_eq!(signed(&standard(NOW - 200, BODY), BODY, &key(), NOW).map(|s| s.unique).as_deref(), Some("id:msg-1"));

    for (headers, body) in [
        (HeaderMap::new(), BODY),
        (with(&[("x-hub-signature-256", hex.clone())]), BODY),
        (with(&[("x-hub-signature-256", String::from("sha256="))]), BODY),
        (with(&[("x-grafana-alerting-signature", "0".repeat(64))]), BODY),
        (with(&[("x-hub-signature-256", format!("sha256={hex}"))]), &b"{}"[..]),
        (standard(NOW - 400, BODY), BODY),
        (standard(NOW + 400, BODY), BODY),
        (standard(i64::MIN, BODY), BODY),
        (standard(i64::MAX, BODY), BODY),
        (standard(NOW, BODY), &b"{}"[..]),
    ] {
        assert_eq!(signed(&headers, body, &key(), NOW), None, "{headers:?}");
    }
    let other = key_from("a-secret-of-this-installation", &"b".repeat(32), 0);
    assert_eq!(signed(&standard(NOW, BODY), BODY, &other, NOW), None);
}

#[test]
fn what_was_sent_becomes_readable_text() {
    assert_eq!(material(BODY), "{\n  \"alert\": \"cpu\",\n  \"value\": 97\n}");
    assert_eq!(material(b" plain\x07 text\n"), "plain text");
    assert_eq!(material(b""), "");
}

#[test]
fn only_the_calls_of_the_last_day_count() {
    let run = |at, by_hand| records::Run { at, by_hand, ..records::Run::default() };
    let progress = Progress { runs: vec![run(NOW, false), run(NOW - 10, true), run(NOW - 86_500, false)], ..Progress::default() };
    assert_eq!(calls_of_today(&progress, NOW), 1);
}

/// The sign-in of Azure stands before the Console, so the deployment has to let the same address through.
#[test]
fn the_deployment_opens_this_address() {
    let script = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../scripts/deployment/azure/lib/az-common.sh")).expect("script");
    let open = script.lines().find(|line| line.starts_with("FDAI_CONSOLE_OPEN_PATHS=(")).expect("list");
    assert!(open.trim_end_matches(')').split(' ').any(|path| path == PATH), "{open}");
}
