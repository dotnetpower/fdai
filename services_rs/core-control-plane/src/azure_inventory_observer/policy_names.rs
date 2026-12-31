// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Names of the Azure policies that a compliance row tells only by number.
//!
//! The state of a policy carries the name of its definition, and for a built-in policy that is a GUID.
//! The rule catalog knows many of them. Azure itself knows all, so the rest is asked there, one
//! definition at a time, and kept as long as this process runs.

use super::{send_arm_json, BTreeMap, BTreeSet, Method, OnceLock, Value};
use std::sync::Mutex;

/// Definitions read in one cycle. The next cycle goes on with the rest.
const MAX_LOOKUPS: usize = 40;

/// Lowercase definition ID to its display name. An empty name means that Azure has none.
fn known_names() -> &'static Mutex<BTreeMap<String, String>> {
    static NAMES: OnceLock<Mutex<BTreeMap<String, String>>> = OnceLock::new();
    NAMES.get_or_init(|| Mutex::new(BTreeMap::new()))
}

/// The definition ID of a row when nothing in the row says what the policy checks.
fn unnamed_definition(row: &Value) -> Option<String> {
    let props = row.get("properties")?;
    let text = |key: &str| props.get(key).and_then(Value::as_str).map(str::trim).unwrap_or("");
    if !text("complianceState").eq_ignore_ascii_case("NonCompliant")
        || !text("policyDefinitionDisplayName").is_empty()
        || !super::delta_changes::is_guid(text("policyDefinitionName"))
    {
        return None;
    }
    let id = text("policyDefinitionId").to_ascii_lowercase();
    let is_plain = id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.'));
    (is_plain && !id.contains("..") && id.starts_with('/') && id.contains("/providers/microsoft.authorization/policydefinitions/"))
        .then_some(id)
}

/// Writes the known names into the rows as `policyDefinitionDisplayName`.
fn write_names(rows: &mut [Value], names: &BTreeMap<String, String>) {
    for row in rows {
        let Some(name) = unnamed_definition(row).and_then(|id| names.get(&id)).filter(|name| !name.is_empty()) else {
            continue;
        };
        row["properties"]["policyDefinitionDisplayName"] = Value::String(name.clone());
    }
}

/// Asks Azure for the missing policy names. A failure leaves the number and is tried again next time.
pub(super) async fn name_policies(arm_base: &str, token: &str, rows: &mut [Value]) {
    let wanted: BTreeSet<String> = rows.iter().filter_map(unnamed_definition).collect();
    let mut names = known_names().lock().map(|known| known.clone()).unwrap_or_default();
    for id in wanted.iter().filter(|id| !names.contains_key(*id)).take(MAX_LOOKUPS).cloned().collect::<Vec<_>>() {
        let url = format!("{}{id}?api-version=2023-04-01", arm_base.trim_end_matches('/'));
        match send_arm_json(Method::GET, &url, token, None).await {
            Ok(definition) => {
                let name = definition.pointer("/properties/displayName").and_then(Value::as_str).unwrap_or("").trim();
                names.insert(id, name.chars().take(180).collect());
            }
            // The definition is gone or may not be read, and that does not change in the next minutes.
            Err(error) if error.contains("ARM HTTP 404") || error.contains("ARM HTTP 403") => {
                names.insert(id, String::new());
            }
            Err(_) => {
                eprintln!("azure_policy_name_lookup_failed");
                break;
            }
        }
    }
    write_names(rows, &names);
    if let Ok(mut known) = known_names().lock() {
        known.extend(names);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_http_runtime::serde_json::json;

    const GUID: &str = "34c877ad-507e-4c82-993e-3452a6e0ad3c";

    fn row(more: Value) -> Value {
        let mut row = json!({ "properties": {
            "complianceState": "NonCompliant",
            "policyDefinitionName": GUID,
            "policyDefinitionId": format!("/providers/Microsoft.Authorization/policyDefinitions/{GUID}"),
        }});
        for (key, value) in more.as_object().into_iter().flatten() {
            row["properties"][key] = value.clone();
        }
        row
    }

    #[test]
    fn only_a_policy_without_a_name_is_asked_for() {
        assert!(unnamed_definition(&row(json!({}))).is_some_and(|id| id.ends_with(GUID)));
        assert_eq!(unnamed_definition(&row(json!({ "policyDefinitionDisplayName": "Named" }))), None);
        assert_eq!(unnamed_definition(&row(json!({ "policyDefinitionName": "custom-policy" }))), None);
        assert_eq!(unnamed_definition(&row(json!({ "complianceState": "Compliant" }))), None);
        // An address that leaves the path of the definitions is never called.
        assert_eq!(unnamed_definition(&row(json!({ "policyDefinitionId": "/providers/x?y=1" }))), None);
    }

    #[test]
    fn a_known_name_goes_into_the_row_and_an_empty_one_does_not() {
        let id = unnamed_definition(&row(json!({}))).expect("id");
        let mut rows = [row(json!({}))];
        write_names(&mut rows, &BTreeMap::from([(id.clone(), String::new())]));
        assert_eq!(rows[0].pointer("/properties/policyDefinitionDisplayName"), None);
        write_names(&mut rows, &BTreeMap::from([(id, String::from("Storage accounts should restrict network access"))]));
        assert_eq!(
            rows[0].pointer("/properties/policyDefinitionDisplayName").and_then(Value::as_str),
            Some("Storage accounts should restrict network access")
        );
    }
}
