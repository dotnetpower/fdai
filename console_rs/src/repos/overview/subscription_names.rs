// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The connected Azure subscriptions with their names, so a screen can say "Payments production"
//! where a record only holds a subscription ID or the scope hash of a stored resource ID.

use super::subscription_scope_hash;
use crate::db::{cell_str, DbHandle, EFFECTIVE_AZURE_SCOPE_SELECT};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// The inventory holds one resource per subscription, stored under the scope hash itself.
const NAMES_SQL: &str = "SELECT id, COALESCE(properties->>'name', '') FROM ontology_resource \
    WHERE object_type = 'Resource' AND id LIKE 'scope-%' AND id NOT LIKE '%/%' \
      AND lower(COALESCE(properties->>'type', '')) = 'subscription' LIMIT 1000";

/// One entry per subscription. `id` or `name` is `null` when no record holds it.
fn combine(named: &[(String, String)], saved_scope: &Value) -> Vec<Value> {
    let mut found: BTreeMap<String, (Option<String>, Option<String>)> = BTreeMap::new();
    for (scope, name) in named {
        let name = name.trim();
        let name = (!name.is_empty() && name != scope).then(|| name.to_string());
        found.insert(scope.to_ascii_lowercase(), (None, name));
    }
    for id in saved_scope["scopes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|scope| scope["subscriptionId"].as_str())
        .map(|id| id.trim().to_ascii_lowercase())
        .filter(|id| !id.is_empty())
    {
        found.entry(subscription_scope_hash(&id)).or_default().0 = Some(id.clone());
    }
    found
        .into_iter()
        .map(|(scope, (id, name))| json!({ "scope": scope, "id": id, "name": name }))
        .collect()
}

/// The subscriptions that FDAI should read, also one that it never could. `None` when nothing could be read.
pub(crate) async fn connected_subscriptions(db: &DbHandle) -> Option<Vec<Value>> {
    let (named, saved) = tokio::join!(db.query_single_readonly(NAMES_SQL), db.query_single_readonly(EFFECTIVE_AZURE_SCOPE_SELECT));
    if named.is_err() && saved.is_err() {
        return None;
    }
    let named: Vec<(String, String)> = named
        .map(|res| res.rows.iter().map(|row| (cell_str(row, 0), cell_str(row, 1))).collect())
        .unwrap_or_default();
    let saved = saved
        .ok()
        .and_then(|res| res.rows.first().map(|row| cell_str(row, 0)))
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or(Value::Null);
    Some(combine(&named, &saved))
}

pub async fn fetch_subscription_names(db: &DbHandle) -> Value {
    let (found, products) = tokio::join!(connected_subscriptions(db), crate::icon_catalog::load_image_products(db));
    let Some(found) = found else {
        return json!({ "measurement_status": "not-measured", "subscriptions": [], "execution_authority": false });
    };
    json!({
        "measurement_status": "measured",
        "subscriptions": found,
        // Virtual machines that run the image of another company, for their icon and name.
        "products": products,
        "execution_authority": false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "00000000-0000-0000-0000-000000000001";

    #[test]
    fn a_name_and_an_id_of_one_subscription_become_one_entry() {
        let scope = subscription_scope_hash(ID);
        let saved = json!({ "scopes": [{ "subscriptionId": ID.to_uppercase() }] });
        assert_eq!(
            combine(&[(scope.clone(), String::from("Example production"))], &saved),
            [json!({ "scope": scope, "id": ID, "name": "Example production" })]
        );
    }

    #[test]
    fn what_no_record_holds_stays_null() {
        let scope = subscription_scope_hash(ID);
        let saved = json!({ "scopes": [{ "subscriptionId": ID }] });
        assert_eq!(combine(&[], &saved), [json!({ "scope": scope, "id": ID, "name": null })]);
        // A name that only repeats the scope hash is no name.
        assert_eq!(
            combine(&[(scope.clone(), scope.clone())], &Value::Null),
            [json!({ "scope": scope, "id": null, "name": null })]
        );
    }
}
