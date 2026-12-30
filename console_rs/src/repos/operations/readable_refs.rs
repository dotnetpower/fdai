// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Turns machine identifiers in operations payloads into values an operator can read or filter by:
//! Azure Policy definition GUIDs into policy names, and scope hashes into subscription ids.

use super::*;
use std::collections::BTreeSet;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const POLICY_NAME_TTL: Duration = Duration::from_secs(600);

type PolicyNameCache = Mutex<BTreeMap<String, (Option<String>, Instant)>>;

fn policy_name_cache() -> &'static PolicyNameCache {
    static CACHE: OnceLock<PolicyNameCache> = OnceLock::new();
    CACHE.get_or_init(PolicyNameCache::default)
}

fn is_guid(text: &str) -> bool {
    text.len() == 36
        && text.char_indices().all(|(i, c)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                c == '-'
            } else {
                c.is_ascii_hexdigit()
            }
        })
}

/// Definition GUID named by an Azure Policy title, rule id or summary, in lowercase.
fn azure_policy_guid(text: &str) -> Option<String> {
    let low = text.to_ascii_lowercase();
    ["azure policy noncompliant: ", "azure-policy."]
        .iter()
        .find_map(|marker| {
            let start = low.find(marker)? + marker.len();
            low.get(start..start + 36)
                .filter(|id| is_guid(id))
                .map(str::to_string)
        })
}

/// Replaces the GUID in an Azure Policy `title` with the policy name. The GUID stays available as
/// `policy_definition_id`; an unknown definition keeps its GUID.
fn apply_policy_names(items: &mut [Value], names: &BTreeMap<String, String>) {
    for item in items {
        let title = str_field(item, &["title"]);
        let fields = [
            title.clone(),
            str_field(item, &["rule_id"]),
            str_field(item, &["summary"]),
        ];
        let Some(guid) = fields.iter().find_map(|text| azure_policy_guid(text)) else {
            continue;
        };
        let Some(obj) = item.as_object_mut() else {
            continue;
        };
        if let Some((start, name)) = title.to_ascii_lowercase().find(&guid).zip(names.get(&guid)) {
            let named = format!("{}{name}{}", &title[..start], &title[start + guid.len()..]);
            obj.insert(String::from("title"), json!(named));
        }
        obj.insert(String::from("policy_definition_id"), json!(guid));
    }
}

/// Names the policies in the given rows from the materialized rule catalog.
pub(super) async fn name_azure_policies(db: &DbHandle, items: &mut [Value]) {
    let now = Instant::now();
    let wanted: BTreeSet<String> = items
        .iter()
        .filter_map(|item| azure_policy_guid(&str_field(item, &["title"])))
        .collect();
    let missing: Vec<String> = match policy_name_cache().lock() {
        Ok(cache) => wanted
            .iter()
            .filter(|id| {
                cache
                    .get(*id)
                    .is_none_or(|(_, at)| now.duration_since(*at) > POLICY_NAME_TTL)
            })
            .cloned()
            .collect(),
        Err(_) => return,
    };
    if !missing.is_empty() {
        // Every id passed `is_guid`, so the list holds only hex digits and dashes.
        let in_list = missing
            .iter()
            .map(|id| fdai_adapter_postgres::pg_quote_literal(id))
            .collect::<Vec<_>>()
            .join(", ");
        let sql = format!(
            "SELECT lower(d.value->'parameters'->>'azure_policy_name'), \
                    d.value->'parameters'->>'azure_policy_display_name' \
             FROM state_kv kv, jsonb_each(kv.value->'details') d \
             WHERE kv.key = 'operator-projection:workflow:rule.list' \
               AND lower(d.value->'parameters'->>'azure_policy_name') IN ({in_list})"
        );
        if let (Ok(res), Ok(mut cache)) = (
            db.query_single_readonly(&sql).await,
            policy_name_cache().lock(),
        ) {
            let found: BTreeMap<String, String> = res
                .rows
                .iter()
                .map(|row| (cell_str(row, 0), cell_str(row, 1)))
                .collect();
            for id in missing {
                let name = found
                    .get(&id)
                    .filter(|name| !name.trim().is_empty())
                    .cloned();
                cache.insert(id, (name, now));
            }
        }
    }
    let names: BTreeMap<String, String> = match policy_name_cache().lock() {
        Ok(cache) => wanted
            .into_iter()
            .filter_map(|id| {
                cache
                    .get(&id)
                    .and_then(|(name, _)| name.clone())
                    .map(|name| (id, name))
            })
            .collect(),
        Err(_) => return,
    };
    apply_policy_names(items, &names);
}

/// Subscription ids of the connected scope, keyed by the scope hash that prefixes neutral resource ids.
pub(super) fn subscriptions_by_scope_hash(effective_scope: &Value) -> BTreeMap<String, String> {
    let mut by_hash = BTreeMap::new();
    collect_scope_subscriptions_from_effective(effective_scope, &mut |candidate| {
        let id = candidate.trim();
        if is_guid(id) {
            by_hash.insert(
                crate::repos::overview::subscription_scope_hash(id),
                id.to_string(),
            );
        }
    });
    by_hash
}

/// Subscription that owns a neutral or ARM resource reference; `Null` when it cannot be told.
pub(super) fn subscription_of_resource(
    resource_ref: &str,
    by_hash: &BTreeMap<String, String>,
) -> Value {
    let low = resource_ref.trim().to_ascii_lowercase();
    if let Some(rest) = low.strip_prefix("/subscriptions/") {
        return json!(rest.split('/').next().unwrap_or(""));
    }
    low.split('/')
        .next()
        .and_then(|hash| by_hash.get(hash))
        .map_or(Value::Null, |id| json!(id))
}

#[cfg(test)]
mod tests {
    use super::*;

    const GUID: &str = "404c3081-a854-4457-ae30-26a93ef643f9";

    #[test]
    fn policy_titles_show_the_catalog_name_and_keep_the_guid_as_a_field() {
        let mut items = vec![
            json!({ "title": format!("Azure Policy NonCompliant: {GUID} (3 resources)") }),
            json!({ "title": "Azure Policy NonCompliant: 11111111-2222-3333-4444-555555555555" }),
            json!({ "title": "Azure Policy NonCompliant: Named policy", "rule_id": format!("azure-policy.{GUID}") }),
            json!({ "title": "Key Vault purge protection" }),
        ];
        let names = BTreeMap::from([(
            GUID.to_string(),
            String::from("Secure transfer to storage accounts should be enabled"),
        )]);
        apply_policy_names(&mut items, &names);
        assert_eq!(
            items[0]["title"],
            "Azure Policy NonCompliant: Secure transfer to storage accounts should be enabled (3 resources)"
        );
        assert_eq!(items[0]["policy_definition_id"], GUID);
        assert_eq!(
            items[1]["title"],
            "Azure Policy NonCompliant: 11111111-2222-3333-4444-555555555555"
        );
        assert_eq!(items[2]["title"], "Azure Policy NonCompliant: Named policy");
        assert_eq!(items[2]["policy_definition_id"], GUID);
        assert!(items[3].get("policy_definition_id").is_none());
    }

    #[test]
    fn resource_subscription_comes_from_the_connected_scope_or_stays_unknown() {
        let sub = "00000000-0000-0000-0000-000000000001";
        let map = subscriptions_by_scope_hash(
            &json!({ "monitoring": { "entries": [{ "subscription": sub }] } }),
        );
        let hash = crate::repos::overview::subscription_scope_hash(sub);
        assert_eq!(
            subscription_of_resource(&format!("{hash}/resource-group/rg/x"), &map),
            sub
        );
        assert_eq!(
            subscription_of_resource(&format!("/subscriptions/{sub}/resourceGroups/rg"), &map),
            sub
        );
        assert_eq!(
            subscription_of_resource("scope-unknown/x", &map),
            Value::Null
        );
    }
}
