// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The system map: every Azure resource with its recorded links and addresses, and the corrections
//! that people made to the groups.
//!
//! The browser groups and draws. This module only reads what the inventory stored. It returns no
//! setting of a resource except its addresses, a few tags, and whether it is open to the internet.

use crate::repos::resource_kinds::RIGHT_SQL;
use super::*;
use fdai_http_runtime::rule_switch::SwitchedBy;

/// More resources than this are left out, and the answer says so.
const MAX_RESOURCES: usize = 20_000;
const LINKS: &str = "'contains', 'attached_to', 'depends_on', 'peered_with', 'routes_to', 'emits_to'";
/// The tags that say which resources belong together. No other tag leaves the database.
const TAGS: &[&str] = &[
    "createdbypolicy", "aca-managed-env-id", "application", "app", "project", "system", "service",
    "workload", "fdai:workload", "fdai:component",
];
/// Where Azure keeps an address, below the ARM `properties`.
const ADDRESSES: &[&str] = &[
    "$.addressSpace.addressPrefixes[*]", "$.addressPrefix", "$.addressPrefixes[*]", "$.ipAddress", "$.staticIp",
    "$.ipConfigurations[*].properties.privateIPAddress",
    "$.frontendIPConfigurations[*].properties.privateIPAddress",
];
const GROUPS_KEY: &str = "governance:system-map:groups";
const MAX_EDITS: usize = 5_000;
const EDIT_KINDS: &[&str] = &["joined", "moved", "names", "made", "kinds"];

fn resources_sql() -> String {
    let addresses = ADDRESSES
        .iter()
        .map(|path| format!("jsonb_path_query_array(properties #> '{{properties,properties}}', '{path}')"))
        .collect::<Vec<_>>()
        .join(" || ");
    format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=every part is a constant of this module
        "SELECT id, COALESCE(properties->>'name', ''), COALESCE(properties->>'type', ''), \
                COALESCE(properties->>'location', ''), \
                COALESCE(properties #> '{{properties,tags}}', properties->'tags', '{{}}'::jsonb)::text, \
                CASE WHEN properties->>'type' LIKE 'network.%' \
                       OR properties->>'type' = 'compute.container-app-environment' \
                     THEN COALESCE({addresses}, '[]'::jsonb)::text ELSE '[]' END \
         FROM ontology_resource \
         WHERE object_type = 'Resource' AND split_part(id, '/', 2) = 'resource-group' \
           AND NOT {RIGHT_SQL} \
         ORDER BY id LIMIT {}",
        MAX_RESOURCES + 1
    )
}

/// `None` when the database did not answer: the screen then says so, and never draws an empty map.
pub async fn fetch_system_map(db: &DbHandle) -> Option<Value> {
    let links_sql = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=the link types are a constant of this module
        "SELECT from_id, link_type, to_id FROM ontology_link WHERE link_type IN ({LINKS}) AND from_id <> to_id"
    );
    let resources_sql = resources_sql();
    let (resources, links, exposure, seen, groups) = tokio::join!(
        db.query_single_readonly(&resources_sql),
        db.query_single_readonly(&links_sql),
        public_exposure::load_exposure(db),
        db.query_single_readonly(
            "SELECT to_char(max(updated_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
             FROM ontology_resource WHERE object_type = 'Resource'"
        ),
        fetch_map_groups(db),
    );
    let (mut rows, links) = (resources.ok()?.rows, links.ok()?.rows);
    let truncated = rows.len() > MAX_RESOURCES;
    rows.truncate(MAX_RESOURCES);
    // Without the settings nothing is known to be open or closed, and the map still stands.
    let exposure = exposure.unwrap_or_default();

    let mut place: HashMap<String, usize> = HashMap::with_capacity(rows.len());
    let mut nodes = Vec::with_capacity(rows.len());
    for row in &rows {
        let id = cell_str(row, 0);
        let mut node = json!({ "id": id, "name": cell_str(row, 1), "resource_type": cell_str(row, 2) });
        let location = cell_str(row, 3);
        if !location.is_empty() {
            node["location"] = json!(location);
        }
        let tags = grouping_tags(&serde_json::from_str(&cell_str(row, 4)).unwrap_or(Value::Null));
        if !tags.is_empty() {
            node["tags"] = Value::Object(tags);
        }
        let found = serde_json::from_str(&cell_str(row, 5)).unwrap_or(Value::Null);
        let net = addresses(&found);
        if !net.is_empty() {
            node["net"] = json!(net);
        }
        if let Some(open) = exposure.get(&id) {
            node["open_to_internet"] = json!(open);
        }
        place.insert(id, nodes.len());
        nodes.push(node);
    }
    // A link names its ends by their place in the list, because an ID is long.
    let links: Vec<Value> = links
        .iter()
        .filter_map(|row| {
            let (from, to) = (place.get(&cell_str(row, 0))?, place.get(&cell_str(row, 2))?);
            Some(json!([from, cell_str(row, 1), to]))
        })
        .collect();
    Some(json!({
        "nodes": nodes,
        "links": links,
        "truncated": truncated,
        "as_of": seen.ok().and_then(|r| r.rows.first().map(|row| cell_str(row, 0))).filter(|at| !at.is_empty()),
        "groups": groups?,
    }))
}

fn grouping_tags(tags: &Value) -> Map<String, Value> {
    crate::repos::overview::sanitize_resource_tags(tags)
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(key, value)| value.is_string() && TAGS.contains(&key.to_ascii_lowercase().as_str()))
        .map(|(key, value)| (key.to_ascii_lowercase(), value.clone()))
        .collect()
}

fn addresses(found: &Value) -> Vec<&str> {
    let mut out: Vec<&str> = Vec::new();
    for address in found.as_array().into_iter().flatten().filter_map(Value::as_str) {
        if !address.is_empty() && !out.contains(&address) {
            out.push(address);
        }
    }
    out
}

/// The saved corrections with their revision. `None` when they could not be read: saving on top of
/// an unknown state would drop the work of someone else.
async fn fetch_map_groups(db: &DbHandle) -> Option<Value> {
    let sql = format!("SELECT value::text FROM state_kv WHERE key = {}", pg_quote_literal(GROUPS_KEY));
    let rows = db.query_single_readonly(&sql).await.ok()?.rows;
    match rows.first() {
        Some(row) => serde_json::from_str(&cell_str(row, 0)).ok(),
        None => Some(json!({ "revision": 0, "edits": {} })),
    }
}

/// Keeps the known corrections and refuses anything that is not one.
///
/// `joined`: group to group. `moved`: resource to group. `names` and `made`: group to its name.
/// `kinds`: group to where the map lists it.
pub fn map_edits(raw: &Value) -> Option<Value> {
    let raw = raw.as_object()?;
    if raw.keys().any(|k| !EDIT_KINDS.contains(&k.as_str())) {
        return None;
    }
    let mut out = Map::new();
    let mut count = 0;
    for (kind, entries) in raw {
        let entries = entries.as_object()?;
        count += entries.len();
        let longest = if matches!(kind.as_str(), "names" | "made") { 80 } else { MAX_GOVERNANCE_TEXT_BYTES };
        for (key, value) in entries {
            let text = value.as_str()?;
            let fits = |s: &str, max: usize| !s.trim().is_empty() && s.chars().count() <= max && !has_forbidden_control_chars(s);
            let listed = kind != "kinds" || matches!(text, "service" | "shared" | "noapp");
            if !listed || !fits(key, MAX_GOVERNANCE_TEXT_BYTES) || !fits(text, longest) {
                return None;
            }
        }
        if !entries.is_empty() {
            out.insert(kind.clone(), Value::Object(entries.clone()));
        }
    }
    (count <= MAX_EDITS).then_some(Value::Object(out))
}

/// Saves the corrections together with who made them and what they replaced. `false` when someone
/// else saved after `revision` was read.
pub async fn save_map_groups(db: &DbHandle, edits: &Value, revision: i64, by: SwitchedBy<'_>) -> Result<bool, String> {
    db.save_counted(&save_sql(edits, revision, by)).await.map(|saved| saved == 1)
}

fn save_sql(edits: &Value, revision: i64, by: SwitchedBy<'_>) -> String {
    let next = revision + 1;
    let key = pg_quote_literal(GROUPS_KEY);
    let value = pg_quote_literal(&json!({ "revision": next, "edits": edits }).to_string());
    let audit_key = pg_quote_literal(&format!("console-audit:governance.system-map.groups:{next}"));
    let audit = pg_quote_literal(
        &json!({
            "schema_version": "1.0.0", "key": GROUPS_KEY, "action_kind": "governance.system-map.groups",
            "actor": by.id, "actor_name": by.name, "revision": next
        })
        .to_string(),
    );
    // The first save adds the row. A later one replaces exactly the revision that the person saw.
    format!(
        "WITH before AS (SELECT value FROM state_kv WHERE key = {key}), \
         saved AS ( \
             INSERT INTO state_kv (key, value, updated_at) SELECT {key}, {value}::jsonb, now() \
             WHERE {revision} = 0 OR EXISTS (SELECT 1 FROM before) \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = now() \
             WHERE (state_kv.value->>'revision')::bigint = {revision} \
             RETURNING key), \
         audited AS ( \
             INSERT INTO state_kv (key, value, updated_at) \
             SELECT {audit_key}, {audit}::jsonb || jsonb_build_object('recorded_at', now(), \
                    'before', (SELECT value->'edits' FROM before)), now() FROM saved \
             ON CONFLICT (key) DO NOTHING) \
         SELECT count(*) FROM saved"
    )
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]

    use super::*;
    use crate::repos::test_graph::TestGraph;

    #[test]
    fn only_known_corrections_are_kept() {
        let good = json!({ "joined": { "a": "b" }, "names": { "a": "Shop" }, "moved": {} });
        assert_eq!(map_edits(&good), Some(json!({ "joined": { "a": "b" }, "names": { "a": "Shop" } })));
        assert_eq!(map_edits(&json!({})), Some(json!({})));
        for bad in [
            json!([]),
            json!({ "script": { "a": "b" } }),
            json!({ "joined": { "a": 1 } }),
            json!({ "names": { "a": "" } }),
            json!({ "names": { "a": "x".repeat(81) } }),
            json!({ "names": { "a": "line\u{0}" } }),
            json!({ "moved": { "": "b" } }),
            json!({ "kinds": { "a": "other" } }),
        ] {
            assert_eq!(map_edits(&bad), None, "{bad}");
        }
    }

    #[test]
    fn a_tag_that_does_not_group_stays_in_the_database() {
        let tags = grouping_tags(&json!({ "Application": "shop", "owner": "someone@example.com", "costCenter": "1" }));
        assert_eq!(Value::Object(tags), json!({ "application": "shop" }));
    }

    #[tokio::test]
    #[ignore = "needs a disposable PostgreSQL server"]
    async fn the_map_carries_addresses_links_and_exposure() {
        let rg = "resource-group/rg-shop";
        let graph = TestGraph::create(
            "system_map",
            &[
                "resource-group/rg-shop/net network.vnet",
                "resource-group/rg-shop/net/apps network.subnet",
                "resource-group/rg-shop/nic network.interface",
                "resource-group/rg-shop/vault secret-store",
                "resource-group/rg-shop/role authorization.role-assignment",
            ],
            &[
                "resource-group/rg-shop/net contains resource-group/rg-shop/net/apps",
                "resource-group/rg-shop/nic attached_to resource-group/rg-shop/net/apps",
                "resource-group/rg-shop/role authorization_targets resource-group/rg-shop/vault",
                "resource-group/rg-shop/role depends_on resource-group/rg-shop/vault",
            ],
        )
        .await;
        for (name, arm) in [
            ("net", json!({ "addressSpace": { "addressPrefixes": ["10.0.0.0/16", "10.1.0.0/16"] } })),
            ("net/apps", json!({ "addressPrefix": "10.0.1.0/24" })),
            ("nic", json!({ "ipConfigurations": [{ "properties": { "privateIPAddress": "10.0.1.4" } }] })),
            ("vault", json!({ "publicNetworkAccess": "Enabled", "vaultUri": "https://not-shown.example" })),
        ] {
            let inner = json!({ "properties": { "properties": arm, "tags": { "app": "shop", "owner": "x" } } });
            graph
                .run(&format!(
                    "UPDATE ontology_resource SET properties = properties || {}::jsonb WHERE id = 'scope-1/{rg}/{name}'",
                    pg_quote_literal(&inner.to_string())
                ))
                .await;
        }
        graph
            .run("CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb NOT NULL, updated_at timestamptz NOT NULL DEFAULT now())")
            .await;
        let map = fetch_system_map(&graph.db).await;

        let db = graph.writable();
        let by = SwitchedBy { id: "person", name: None };
        let (one, two) = (json!({ "names": { "a": "Shop" } }), json!({ "names": { "a": "Store" } }));
        let missing = save_map_groups(&db, &one, 3, by).await;
        let first = save_map_groups(&db, &one, 0, by).await;
        let late = save_map_groups(&db, &two, 0, by).await;
        let second = save_map_groups(&db, &two, 1, by).await;
        let groups = fetch_map_groups(&graph.db).await;
        let audit = graph
            .db
            .query_single_readonly("SELECT value->>'actor', value#>>'{before,names,a}' FROM state_kv WHERE key LIKE 'console-audit:%' ORDER BY key")
            .await;
        graph.remove().await;

        let map = map.expect("the map");
        assert_eq!(map["groups"], json!({ "revision": 0, "edits": {} }));
        let nodes = map["nodes"].as_array().expect("nodes");
        let node = |name: &str| nodes.iter().find(|n| n["id"] == json!(format!("scope-1/{rg}/{name}"))).expect("a node");
        assert_eq!(nodes.len(), 4, "a role assignment is no part of the picture");
        assert_eq!(node("net")["net"], json!(["10.0.0.0/16", "10.1.0.0/16"]));
        assert_eq!(node("net/apps")["net"], json!(["10.0.1.0/24"]));
        assert_eq!(node("nic")["net"], json!(["10.0.1.4"]));
        assert_eq!(node("nic").get("open_to_internet"), None);
        assert_eq!(node("vault")["open_to_internet"], json!(true));
        assert_eq!(node("vault")["tags"], json!({ "app": "shop" }));
        assert!(!map.to_string().contains("not-shown"));
        assert_eq!(map["links"].as_array().map(Vec::len), Some(2));

        assert_eq!((missing, first, late, second), (Ok(false), Ok(true), Ok(false), Ok(true)));
        assert_eq!(groups, Some(json!({ "revision": 2, "edits": two })));
        let audit = audit.expect("the change records").rows;
        assert_eq!(audit.len(), 2);
        assert_eq!((cell_str(&audit[1], 0), cell_str(&audit[1], 1)), ("person".into(), "Shop".into()));
    }
}
