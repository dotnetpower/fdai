// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The saved Azure scope record in `state_kv`: what a save and a disconnect write, and how it is read.
#![deny(clippy::all)]

use super::part7_azure_scope::{normalize_azure_scopes, AzureScopeEntry};
use super::*;

/// Parses a stored `state_kv` record back into the typed model, re-validating it.
pub(super) fn parse_stored_azure_scopes(stored: &Value) -> Option<Vec<AzureScopeEntry>> {
    let raw = stored.get("scopes")?.clone();
    let entries: Vec<AzureScopeEntry> = serde_json::from_value(raw).ok()?;
    normalize_azure_scopes(entries).ok()
}

/// The record written by a save. `autoInclude` is always present, so Core can tell an operator's
/// choice from the scope it wrote itself at first start.
pub(super) fn azure_scope_record(scopes: &[AzureScopeEntry], auto_include: bool) -> Value {
    json!({ "version": 1, "scopes": scopes, "autoInclude": auto_include })
}

pub(super) fn stored_auto_include(stored: &Value) -> bool {
    stored.get("autoInclude").and_then(Value::as_bool) == Some(true)
}

/// The record written by a disconnect: an explicit marker plus an empty scope list.
///
/// It is a tombstone rather than a row delete so the audit trail keeps the transition and a
/// later read reports a measured "not connected" state instead of an invalid record.
pub(super) fn azure_scope_disconnect_record() -> Value {
    json!({ "version": 1, "scopes": [], "disconnected": true })
}

/// True only for the exact disconnect tombstone; any other empty or malformed record stays invalid.
pub(super) fn is_azure_scope_disconnect_record(stored: &Value) -> bool {
    stored.get("disconnected").and_then(Value::as_bool) == Some(true)
        && stored
            .get("scopes")
            .and_then(Value::as_array)
            .is_some_and(Vec::is_empty)
}

#[cfg(test)]
mod tests {
    use super::super::part7_azure_scope::AzureScopeSaveRequest;
    use super::*;

    const SUB_A: &str = "00000000-0000-0000-0000-00000000000a";

    #[test]
    fn auto_include_is_optional_on_input_and_always_recorded() {
        let read = |body| serde_json::from_value::<AzureScopeSaveRequest>(body).map(|r| r.auto_include);
        assert_eq!(read(json!({"scopes": []})).ok(), Some(false));
        assert_eq!(read(json!({"scopes": [], "autoInclude": true})).ok(), Some(true));
        assert!(read(json!({"scopes": [], "auto_include": true})).is_err());

        for choice in [true, false] {
            let record = azure_scope_record(&[], choice);
            assert_eq!(record["autoInclude"], json!(choice));
            assert_eq!(stored_auto_include(&record), choice);
        }
        assert!(!stored_auto_include(&json!({"version": 1, "scopes": []})));
    }

    #[test]
    fn stored_record_is_revalidated_on_read() {
        let good = json!({ "version": 1, "scopes": [
            { "subscriptionId": SUB_A, "mode": "all", "resourceGroups": [] }
        ]});
        assert_eq!(parse_stored_azure_scopes(&good).map(|s| s.len()), Some(1));
        let tampered = json!({ "version": 1, "scopes": [
            { "subscriptionId": SUB_A, "mode": "resourceGroups", "resourceGroups": [] }
        ]});
        assert!(parse_stored_azure_scopes(&tampered).is_none());
        assert!(parse_stored_azure_scopes(&json!({ "deleted": true })).is_none());
        assert!(!is_azure_scope_disconnect_record(
            &json!({ "deleted": true })
        ));
        assert!(!is_azure_scope_disconnect_record(
            &json!({ "version": 1, "scopes": [] })
        ));
        assert!(!is_azure_scope_disconnect_record(&tampered));
    }

    #[test]
    fn disconnect_record_is_a_measured_not_connected_tombstone() {
        let record = azure_scope_disconnect_record();
        assert_eq!(
            record,
            json!({ "version": 1, "scopes": [], "disconnected": true })
        );
        assert!(is_azure_scope_disconnect_record(&record));
        // The tombstone carries no scope, so it never parses as a connected selection.
        assert!(parse_stored_azure_scopes(&record).is_none());
        let still_connected = json!({ "version": 1, "disconnected": true, "scopes": [
            { "subscriptionId": SUB_A, "mode": "all", "resourceGroups": [] }
        ]});
        assert!(!is_azure_scope_disconnect_record(&still_connected));
    }
}
