// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Resource groups of the managed scope: what they hold, and what may be read or changed there.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

/// More groups than any observed estate has. Protects the page, not a reading limit.
const GROUP_LIMIT: usize = 5000;

/// One row for each subscription, resource group and resource type.
pub(super) const SCOPE_GROUPS_SQL: &str = concat!("SELECT split_part(id, '/', 1), split_part(id, '/', 3), \
        lower(COALESCE(NULLIF(properties->>'type', ''), object_type, '')), count(*), \
        COALESCE(string_agg(DISTINCT lower(COALESCE( \
          properties->'properties'->'tags'->>'environment', properties->'properties'->'tags'->>'env', \
          properties->'tags'->>'environment', properties->'tags'->>'env')), ','), ''), \
        COALESCE(to_char(max(updated_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') \
     FROM ontology_resource \
     WHERE ", crate::repos::resource_kinds::counted_resource_sql!(), " AND split_part(id, '/', 2) = 'resource-group' \
     GROUP BY 1, 2, 3");

/// Resources that belong to no resource group, such as a subscription. Every other screen counts them too.
pub(super) const OUTSIDE_GROUPS_SQL: &str = concat!("SELECT count(*) FROM ontology_resource \
     WHERE ", crate::repos::resource_kinds::counted_resource_sql!(), " AND split_part(id, '/', 2) <> 'resource-group'");

/// Whether an axis covers a resource group. The entry of the group wins over the entry of its
/// subscription, and an exclusion wins over an inclusion of the same level. `None`: no entry.
fn covered(entries: &[Value], scope: &str, group: &str) -> Option<bool> {
    let text = |e: &Value, k: &str| e.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string();
    let mut found: Option<(bool, bool)> = None;
    for e in entries {
        let address = text(e, "address");
        let mut sub = text(e, "subscription");
        if sub.is_empty() {
            sub = address.split('/').next().unwrap_or("").to_string();
        }
        if !sub.is_empty() && crate::repos::overview::subscription_scope_hash(&sub) != scope {
            continue;
        }
        let rg = text(e, "resource_group");
        if !rg.is_empty() && !rg.eq_ignore_ascii_case(group) || sub.is_empty() && rg.is_empty() {
            continue;
        }
        let exact = !rg.is_empty();
        let allowed = !text(e, "state").eq_ignore_ascii_case("excluded");
        found = Some(match found {
            Some((was_exact, _)) if exact && !was_exact => (exact, allowed),
            Some((was_exact, was)) if exact == was_exact => (exact, was && allowed),
            Some(kept) => kept,
            None => (exact, allowed),
        });
    }
    found.map(|(_, allowed)| allowed)
}

#[derive(Default)]
struct Group {
    count: i64,
    types: BTreeMap<String, i64>,
    environments: BTreeSet<String>,
    updated_at: String,
}

/// Every observed resource group, the largest first.
pub(super) fn scope_groups(
    rows: &[Vec<Option<String>>],
    monitoring: &[Value],
    action: &[Value],
    subscriptions: &BTreeMap<String, String>,
) -> Vec<Value> {
    let mut groups: BTreeMap<(String, String), Group> = BTreeMap::new();
    for row in rows {
        let g = groups.entry((cell_str(row, 0), cell_str(row, 1))).or_default();
        let count = cell_i64(row, 3).unwrap_or(0);
        g.count += count;
        *g.types.entry(cell_str(row, 2)).or_default() += count;
        g.environments.extend(
            cell_str(row, 4)
                .split(',')
                .map(str::trim)
                .filter(|t| !t.is_empty() && !t.contains("[redacted]"))
                .map(str::to_string),
        );
        g.updated_at = g.updated_at.clone().max(cell_str(row, 5));
    }
    let mut list: Vec<_> = groups.into_iter().collect();
    list.sort_by(|a, b| b.1.count.cmp(&a.1.count).then_with(|| a.0.cmp(&b.0)));
    list.truncate(GROUP_LIMIT);
    list.into_iter()
        .map(|((scope, group), g)| {
            let mut types: Vec<_> = g.types.into_iter().collect();
            types.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            json!({
                "key": format!("{scope}/{group}"),
                "resource_group": group,
                "subscription": subscriptions.get(&scope),
                "resource_count": g.count,
                "environments": g.environments,
                "types": types.iter().map(|(t, n)| json!({"type": t, "count": n})).collect::<Vec<_>>(),
                "last_observed_at": g.updated_at,
                "monitored": covered(monitoring, &scope, &group),
                "changeable": covered(action, &scope, &group),
            })
        })
        .collect()
}

/// Registered resource groups in which nothing was observed.
pub(super) fn unobserved_entries(entries: &[Value], groups: &[Value]) -> Vec<Value> {
    entries
        .iter()
        .filter(|e| {
            let rg = e.get("resource_group").and_then(Value::as_str).unwrap_or("");
            let sub = e.get("subscription").and_then(Value::as_str).unwrap_or("");
            !rg.is_empty()
                && e.get("state").and_then(Value::as_str) != Some("excluded")
                && !groups.iter().any(|g| {
                    g["resource_group"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(rg))
                        && (sub.is_empty()
                            || g["subscription"].as_str().is_none_or(|s| s.eq_ignore_ascii_case(sub)))
                })
        })
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SUB: &str = "00000000-0000-0000-0000-0000000000aa";

    fn row(scope: &str, group: &str, kind: &str, count: i64, env: &str) -> Vec<Option<String>> {
        [scope, group, kind, &count.to_string(), env, "2026-01-01T00:00:00Z"].map(|v| Some(v.to_string())).to_vec()
    }

    #[test]
    fn each_group_gets_its_own_permission_and_subscription() {
        let scope = crate::repos::overview::subscription_scope_hash(SUB);
        let subs = BTreeMap::from([(scope.clone(), SUB.to_string())]);
        let monitoring = [json!({"subscription": SUB, "state": "included"})];
        let action = [json!({"subscription": SUB, "resource_group": "RG-APP", "state": "included"})];
        let rows = [
            row(&scope, "rg-app", "compute.vm", 2, "prd"),
            row(&scope, "rg-app", "network.nic", 3, "prd,[redacted]"),
            row(&scope, "rg-db", "sql", 1, ""),
            row("scope-other", "rg-app", "compute.vm", 9, "dev"),
        ];
        let groups = scope_groups(&rows, &monitoring, &action, &subs);
        assert_eq!(groups.len(), 3, "the same name in two subscriptions is two groups");
        assert_eq!(groups[0]["subscription"], Value::Null);
        assert_eq!(groups[0]["monitored"], Value::Null, "not registered");
        assert_eq!(groups[1]["resource_count"], 5);
        assert_eq!(groups[1]["environments"], json!(["prd"]));
        assert_eq!(groups[1]["types"][0]["type"], "network.nic");
        assert_eq!(groups[1]["changeable"], true);
        assert_eq!(groups[2]["monitored"], true);
        assert_eq!(groups[2]["changeable"], Value::Null, "one allowed group does not allow the others");
    }

    #[test]
    fn the_entry_of_the_group_wins_over_the_subscription() {
        let scope = crate::repos::overview::subscription_scope_hash(SUB);
        let entries = [
            json!({"subscription": SUB, "resource_group": "rg-app", "state": "excluded"}),
            json!({"subscription": SUB, "state": "included"}),
        ];
        assert_eq!(covered(&entries, &scope, "rg-app"), Some(false));
        assert_eq!(covered(&entries, &scope, "rg-db"), Some(true));
        assert_eq!(covered(&entries, "scope-other", "rg-db"), None);
    }

    #[test]
    fn a_registered_group_without_resources_is_reported() {
        let groups = [json!({"resource_group": "rg-app", "subscription": SUB})];
        let entries = [
            json!({"subscription": SUB, "resource_group": "rg-app", "state": "included"}),
            json!({"subscription": SUB, "resource_group": "rg-new", "state": "included"}),
            json!({"subscription": SUB, "resource_group": "rg-out", "state": "excluded"}),
        ];
        let missing = unobserved_entries(&entries, &groups);
        assert_eq!(missing.len(), 1);
        assert_eq!(missing[0]["resource_group"], "rg-new");
    }
}
