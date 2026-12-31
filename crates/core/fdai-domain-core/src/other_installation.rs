// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Another FDAI that somebody installs in a subscription that this FDAI watches.
//!
//! Core notes who installs it and where. An Owner can confirm in the Console that this account installs
//! FDAI in this resource group for the organization. Until then its alert stays critical.

use fdai_contracts::digest::sha256_hex_raw;
use serde_json::Value;

/// What Core knows about one installation. Only Core writes these rows.
pub const INSTALLATION_KEY_PREFIX: &str = "runtime:other-installation:";
/// What an Owner confirmed. Only the Console writes these rows.
pub const CONFIRMED_KEY_PREFIX: &str = "runtime:other-installation-confirmed:";
/// A confirmation that nobody looks at any more must not lower alerts for ever.
pub const CONFIRMED_SECS: i64 = 30 * 86_400;

/// The same account in the same resource group. `group` is `/subscriptions/<id>/resourcegroups/<name>`.
#[must_use]
pub fn installation_id(by: &str, group: &str) -> String {
    let text = format!("other-installation\n{}\n{}", by.trim().to_ascii_lowercase(), group.trim().to_ascii_lowercase());
    sha256_hex_raw(text.as_bytes())[..24].to_string()
}

#[must_use]
pub fn is_installation_id(id: &str) -> bool {
    id.len() == 24 && id.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

/// Whether the stored confirmation holds for this account and group now. A damaged one confirms nothing.
#[must_use]
pub fn is_confirmed(confirmation: &Value, by: &str, group: &str, now: i64) -> bool {
    let (Some(from), Some(until)) = (confirmation["from"].as_i64(), confirmation["until"].as_i64()) else { return false };
    let is_same = |key: &str, value: &str| confirmation[key].as_str().is_some_and(|text| !text.is_empty() && text.eq_ignore_ascii_case(value));
    confirmation.get("ended_at").is_some_and(Value::is_null)
        && from <= now
        && now < until
        && until - from <= CONFIRMED_SECS
        && is_same("by", by)
        && is_same("group", group)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const GROUP: &str = "/subscriptions/s/resourcegroups/rg-two";

    #[test]
    fn a_confirmation_holds_for_one_account_one_group_and_a_limited_time() {
        let good = json!({ "by": "a1", "group": GROUP, "from": 100, "until": 100 + CONFIRMED_SECS, "ended_at": null });
        assert!(is_confirmed(&good, "A1", GROUP, 200));
        assert!(!is_confirmed(&good, "a2", GROUP, 200) && !is_confirmed(&good, "a1", "/subscriptions/s/resourcegroups/rg-one", 200));
        assert!(!is_confirmed(&good, "a1", GROUP, 99) && !is_confirmed(&good, "a1", GROUP, 100 + CONFIRMED_SECS));
        for (key, value) in [("ended_at", json!(150)), ("until", json!(101 + CONFIRMED_SECS)), ("until", json!("x")), ("by", json!("")), ("from", Value::Null)] {
            let mut bad = good.clone();
            bad[key] = value;
            assert!(!is_confirmed(&bad, "a1", GROUP, 120), "{key}");
        }
        let mut unread = good;
        unread.as_object_mut().map(|fields| fields.remove("ended_at"));
        assert!(!is_confirmed(&unread, "a1", GROUP, 120) && !is_confirmed(&Value::Null, "", "", 0));
    }

    #[test]
    fn the_id_belongs_to_the_account_and_the_group() {
        let id = installation_id("A1", GROUP);
        assert!(is_installation_id(&id) && id == installation_id("a1", &GROUP.to_uppercase()));
        assert!(id != installation_id("a2", GROUP) && id != installation_id("a1", "/subscriptions/s/resourcegroups/rg-one"));
        assert!(!is_installation_id("x'; --") && !is_installation_id(""));
    }
}
