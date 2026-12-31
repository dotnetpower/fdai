// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The `state` of a Slack sign-in, signed instead of stored.

use fdai_http_runtime::base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use fdai_http_runtime::ring::hmac;
use serde_json::json;
use std::time::{SystemTime, UNIX_EPOCH};

/// A Slack sign-in that one person began.
#[derive(Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) struct PendingOauthState {
    pub(super) expires_at: u64,
    /// Makes two sign-ins of the same second different.
    pub(super) nonce: String,
    pub(super) client_id: String,
    pub(super) redirect_uri: String,
}

/// The key comes from the client secret, which every Console of an installation has.
pub(super) fn oauth_state_key() -> Option<hmac::Key> {
    let secret = fdai_contracts::runtime_settings::var("FDAI_SLACK_OAUTH_CLIENT_SECRET").ok()?;
    let secret = secret.trim();
    (!secret.is_empty()).then(|| {
        let own = hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes()), b"fdai:slack-oauth-state:v1");
        hmac::Key::new(hmac::HMAC_SHA256, own.as_ref())
    })
}

fn signed_text(content: &str, person: &str) -> String {
    format!("{content}\n{person}")
}

/// The `state` of a sign-in. Slack brings it back, perhaps to another Console, so it carries what that
/// Console needs and nothing is stored. The signature also covers the person, whose name is not inside.
pub(super) fn write_oauth_state(key: &hmac::Key, person: &str, pending: &PendingOauthState) -> String {
    let content = URL_SAFE_NO_PAD.encode(json!(pending).to_string());
    let signature = hmac::sign(key, signed_text(&content, person).as_bytes());
    format!("{content}.{}", URL_SAFE_NO_PAD.encode(signature.as_ref()))
}

/// `None` when it was changed, is too old, or belongs to a sign-in that another person began.
pub(super) fn read_oauth_state(key: &hmac::Key, person: &str, raw: &str, now: u64) -> Option<PendingOauthState> {
    let (content, signature) = raw.split_once('.')?;
    let signature = URL_SAFE_NO_PAD.decode(signature).ok()?;
    hmac::verify(key, signed_text(content, person).as_bytes(), &signature).ok()?;
    let pending: PendingOauthState = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(content).ok()?).ok()?;
    (now < pending.expires_at).then_some(pending)
}

pub(super) fn unix_seconds() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use super::super::part5_slack_oauth_and_webhooks::{percent_encode_rfc3986, SLACK_OAUTH_CALLBACK_PATH};
    use super::*;

    #[test]
    fn a_sign_in_comes_back_to_any_console_but_only_for_the_person_who_began_it() {
        let key = |secret: &[u8]| hmac::Key::new(hmac::HMAC_SHA256, secret);
        let pending = PendingOauthState {
            expires_at: 1_000,
            nonce: "n".into(),
            client_id: "123.456".into(),
            redirect_uri: format!("https://console.example.com{SLACK_OAUTH_CALLBACK_PATH}"),
        };
        let raw = write_oauth_state(&key(b"one"), "person-a", &pending);
        assert!(!raw.contains("person-a"));
        assert_eq!(percent_encode_rfc3986(&raw), raw, "it travels in an address");
        // Another Console has the same secret and nothing else.
        assert_eq!(read_oauth_state(&key(b"one"), "person-a", &raw, 999).as_ref(), Some(&pending));

        assert!(read_oauth_state(&key(b"one"), "person-a", &raw, 1_000).is_none(), "too old");
        assert!(read_oauth_state(&key(b"one"), "person-b", &raw, 999).is_none(), "another person");
        assert!(read_oauth_state(&key(b"two"), "person-a", &raw, 999).is_none(), "another installation");
        let (_, signature) = raw.split_once('.').expect("two parts");
        let other = PendingOauthState { expires_at: 9_000, ..pending };
        let forged = format!("{}.{signature}", URL_SAFE_NO_PAD.encode(json!(other).to_string()));
        for bad in [forged.as_str(), "", ".", "a.b", signature] {
            assert!(read_oauth_state(&key(b"one"), "person-a", bad, 999).is_none(), "{bad}");
        }
    }
}
