// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Tells a setting that FDAI only learned from one that somebody changed.
//!
//! A new version collects settings that it did not know before, or keeps more of a known one. The stored
//! rows then differ from Azure although nothing happened there, so they are updated without a change.

use super::part2_existing_row_fingerprint::existing_row_fingerprint;
use super::part1_resourcetyperule::raw_props_digest;
use super::setting_reads::OBSERVED_SETTINGS_KEY;
use fdai_http_runtime::serde_json::{self, json, Value};

/// Grows by itself every day. Only a smaller value says that somebody replaced a secret.
const AGE: &str = "age_days";

fn settings_of(envelope: &Value) -> &Value {
    &envelope["properties"]["properties"][OBSERVED_SETTINGS_KEY]
}

pub(super) fn has_settings(envelope: &Value) -> bool {
    settings_of(envelope).is_object()
}

/// The separately read settings of a row, and a digest of everything else in it.
#[derive(Clone, Debug)]
pub(super) struct SettingsApart {
    settings: Value,
    /// `None` for a row that was cut to its size limit: nobody can tell what else differs.
    others: Option<String>,
}

impl SettingsApart {
    pub(super) fn of(envelope: &Value) -> Self {
        let settings = settings_of(envelope).clone();
        if envelope["properties"]["_truncated"] == json!(true) {
            return Self { settings, others: None };
        }
        let mut rest = envelope.clone();
        let inner = &mut rest["properties"];
        if let Some(fields) = inner["properties"].as_object_mut() {
            fields.remove(OBSERVED_SETTINGS_KEY);
        }
        let digest = raw_props_digest(&inner["properties"], inner.get("zones"), inner["identity_principal_id"].as_str());
        inner["_raw_props_sha256"] = json!(digest);
        Self { settings, others: Some(existing_row_fingerprint(&rest)) }
    }

    /// Whether `now` holds the same values as this stored row and only more of the settings.
    pub(super) fn only_grew_to(&self, now: &Value) -> bool {
        let now = Self::of(now);
        if self.others.is_none() || self.others != now.others {
            return false;
        }
        let none = serde_json::Map::new();
        let (before, after) = (self.settings.as_object().unwrap_or(&none), now.settings.as_object().unwrap_or(&none));
        before.iter().all(|(name, old)| {
            after.get(name).is_some_and(|new| match (name.as_str(), old.as_i64(), new.as_i64()) {
                (AGE, Some(old), Some(new)) => new >= old,
                _ => is_fuller(old, new),
            })
        })
    }
}

/// The same value, or the same one with more fields.
fn is_fuller(old: &Value, new: &Value) -> bool {
    match (old, new) {
        (Value::Object(old), Value::Object(new)) => old.iter().all(|(key, value)| new.get(key).is_some_and(|new| is_fuller(value, new))),
        (Value::Array(old), Value::Array(new)) => old.len() == new.len() && old.iter().zip(new).all(|(old, new)| is_fuller(old, new)),
        _ => old == new,
    }
}

#[cfg(test)]
mod tests {
    use super::super::part1_resourcetyperule::project_arg_row;
    use super::*;

    fn stored(size: &str, settings: Value) -> Value {
        let mut properties = json!({ "hardwareProfile": { "vmSize": size } });
        if !settings.is_null() {
            properties[OBSERVED_SETTINGS_KEY] = settings;
        }
        let id = "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg/providers/Microsoft.Compute/virtualMachines/vm";
        project_arg_row(&json!({ "id": id, "name": "vm", "type": "microsoft.compute/virtualmachines", "location": "westus", "properties": properties })).0[0]
            .envelope_json
            .clone()
    }

    #[test]
    fn a_setting_that_is_new_to_fdai_is_no_change_and_a_changed_value_is_one() {
        let grew = |before: Value, after: Value| SettingsApart::of(&stored("B2s", before)).only_grew_to(&stored("B2s", after));
        // A row of the version before, without any setting, without the new one, and with the shorter form.
        assert!(grew(Value::Null, json!({ "backup_enabled": false })));
        assert!(grew(json!({ "diagnostic_settings": [{ "name": "a" }], "age_days": 3 }), json!({ "diagnostic_settings": [{ "name": "a", "workspace": "w" }], "age_days": 4, "expiry_next": ["2027-02-01"] })));
        // Somebody did something.
        assert!(!grew(json!({ "backup_enabled": true }), json!({ "backup_enabled": false })));
        assert!(!grew(json!({ "backup_enabled": true }), json!({})));
        assert!(!grew(json!({ "diagnostic_settings": [] }), json!({ "diagnostic_settings": [{ "name": "a", "workspace": "w" }] })));
        assert!(!grew(json!({ "age_days": 40 }), json!({ "age_days": 0 })));
        assert!(!SettingsApart::of(&stored("B2s", Value::Null)).only_grew_to(&stored("B4ms", json!({ "backup_enabled": false }))));
    }
}
