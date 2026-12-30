// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The seal of Core on the agent events that let the isolated executor change a resource.
//!
//! Every service of an installation reaches the same database, and the name of a publisher is only
//! text in a row. Core and the executor share a token that no other service has. Core seals an event
//! with it, so the executor can tell the event from a row that something else wrote or changed.

use fdai_contracts::digest::{canonical_json_string, hex_lower, now_unix_secs_i64};
use ring::hmac;
use serde_json::{json, Value};

/// The topics that the executor relies on before it changes anything: an approval, and the proof
/// that an earlier undo worked.
pub const SEALED_TOPICS: [&str; 2] = ["object.approval", "object.recovery-effect-observation"];
const TOKEN: &str = "FDAI_EXECUTOR_DISPATCH_TOKEN";
/// The executor refuses a shorter token as well.
const MIN_TOKEN_BYTES: usize = 16;
const VERSION: &str = "v1";

/// Seals events with the token of this process, or `None` when there is no usable token.
#[must_use]
pub fn seal(topic: &str, publisher: &str, payload: &Value) -> Option<String> {
    seal_with(&std::env::var(TOKEN).ok()?, topic, publisher, payload, now_unix_secs_i64())
}

/// When Core sealed this event (UNIX seconds), or `None` when the seal does not fit the event.
#[must_use]
pub fn sealed_at(seal: &str, topic: &str, publisher: &str, payload: &Value) -> Option<i64> {
    sealed_at_with(&std::env::var(TOKEN).ok()?, seal, topic, publisher, payload)
}

/// A key of its own, so a seal says nothing about the token and is of no use as one.
fn key(token: &str) -> Option<hmac::Key> {
    let token = token.trim();
    if token.len() < MIN_TOKEN_BYTES {
        return None;
    }
    let root = hmac::Key::new(hmac::HMAC_SHA256, token.as_bytes());
    let derived = hmac::sign(&root, b"fdai.agent-event-seal.v1");
    Some(hmac::Key::new(hmac::HMAC_SHA256, derived.as_ref()))
}

fn message(topic: &str, publisher: &str, payload: &Value, at_s: i64) -> String {
    canonical_json_string(&json!([VERSION, at_s, topic, publisher, payload]))
}

fn seal_with(
    token: &str,
    topic: &str,
    publisher: &str,
    payload: &Value,
    at_s: i64,
) -> Option<String> {
    let tag = hmac::sign(&key(token)?, message(topic, publisher, payload, at_s).as_bytes());
    Some(format!("{VERSION}:{at_s}:{}", hex_lower(tag.as_ref())))
}

fn sealed_at_with(
    token: &str,
    seal: &str,
    topic: &str,
    publisher: &str,
    payload: &Value,
) -> Option<i64> {
    use subtle::ConstantTimeEq as _;
    let at_s = seal.strip_prefix(VERSION)?.strip_prefix(':')?.split(':').next()?.parse().ok()?;
    let expected = seal_with(token, topic, publisher, payload, at_s)?;
    bool::from(expected.as_bytes().ct_eq(seal.as_bytes())).then_some(at_s)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "a-token-that-only-two-services-have";

    #[test]
    fn a_seal_fits_one_event_and_one_token() {
        let (topic, payload) = (SEALED_TOPICS[0], json!({"decision": "approved", "n": 1.0}));
        let seal = seal_with(TOKEN, topic, "Var", &payload, 1_000).expect("seal");
        let check = |token, seal: &str, topic, publisher, payload: &Value| {
            sealed_at_with(token, seal, topic, publisher, payload)
        };
        assert_eq!(check(TOKEN, &seal, topic, "Var", &payload), Some(1_000));
        // The database returns the fields of a document in another order.
        let stored = serde_json::from_str(r#"{"n": 1.0, "decision": "approved"}"#).expect("json");
        assert_eq!(check(TOKEN, &seal, topic, "Var", &stored), Some(1_000));

        assert_eq!(check("another-token-of-another-service", &seal, topic, "Var", &payload), None);
        assert_eq!(check(TOKEN, &seal, SEALED_TOPICS[1], "Var", &payload), None);
        assert_eq!(check(TOKEN, &seal, topic, "Thor", &payload), None);
        assert_eq!(check(TOKEN, &seal, topic, "Var", &json!({"decision": "approved"})), None);
        let newer = seal.replace(":1000:", ":2000:");
        for broken in [newer.as_str(), "", "v1", "v1:", "v1:1000:", "v2:1000:00", &seal[..70]] {
            assert_eq!(check(TOKEN, broken, topic, "Var", &payload), None, "{broken}");
        }
    }

    #[test]
    fn without_a_usable_token_nothing_is_sealed() {
        for token in ["", "   ", "short"] {
            assert_eq!(seal_with(token, SEALED_TOPICS[0], "Var", &Value::Null, 1), None);
        }
    }
}
