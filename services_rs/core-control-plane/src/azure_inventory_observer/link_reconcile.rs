// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Catalog pins and link reconciliation for observed Resource rows.
//!
//! Pins come from the synchronized catalog tables, never from rows written earlier, so the first
//! cycle on an empty database can already write `contains` links, which the schema accepts only
//! with a type version. Every cycle compares the observed links with the stored ones, so a missing
//! or wrongly pinned link is repaired even when no resource changed. Links that the observed
//! resources no longer show are found by the same comparison.

use super::mapped_links::{DERIVED_LINK_TYPES, MAPPING_ID_KEY};
use super::{json, pg_quote_literal, PgWireClient, ProjectedLink};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

pub(super) type LinkKey = (String, String, String);

/// Versions declared by the catalog release that is currently synchronized.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct CatalogPins {
    digest: Option<String>,
    resource_version: Option<String>,
    link_versions: HashMap<String, String>,
}

impl CatalogPins {
    pub(super) async fn load(client: &mut PgWireClient) -> Result<Self, String> {
        let result = client
            .simple_query(
                "SELECT 'digest', '', digest FROM (\
                   SELECT r.digest FROM ontology_release r \
                   ORDER BY r.digest = (SELECT value->>'ontology_release_digest' FROM state_kv \
                       WHERE key = 'operator-projection:operations:ontology.graph') DESC NULLS LAST, \
                     r.created_at DESC LIMIT 1) current_release \
                 UNION ALL SELECT 'resource', name, version FROM ontology_object_type \
                   WHERE name = 'Resource' \
                 UNION ALL SELECT 'link', name, version FROM ontology_link_type",
            )
            .await?;
        let mut pins = Self::default();
        for row in result.rows {
            let mut cells = row.into_iter().map(Option::unwrap_or_default);
            let (Some(kind), Some(name), Some(value)) = (cells.next(), cells.next(), cells.next())
            else {
                continue;
            };
            match kind.as_str() {
                "digest" => pins.digest = Some(value),
                "resource" => pins.resource_version = Some(value),
                _ => {
                    pins.link_versions.insert(name, value);
                }
            }
        }
        Ok(pins)
    }

    /// SQL for `type_version, catalog_digest`; the schema requires both or neither.
    pub(super) fn resource_sql(&self) -> (String, String) {
        self.pair_sql(self.resource_version.as_deref())
    }

    pub(super) fn link_sql(&self, link_type: &str) -> (String, String) {
        self.pair_sql(self.link_versions.get(link_type).map(String::as_str))
    }

    fn pair_sql(&self, version: Option<&str>) -> (String, String) {
        match (version, self.digest.as_deref()) {
            (Some(v), Some(d)) => (pg_quote_literal(v), pg_quote_literal(d)),
            _ => (String::from("NULL"), String::from("NULL")),
        }
    }
}

fn scope_predicate(column: &str, scope: &str) -> String {
    format!(
        "({column} = {} OR {column} LIKE {})",
        pg_quote_literal(scope),
        pg_quote_literal(&format!("{scope}/%"))
    )
}

/// What one cycle has to change so that the stored links equal the observed ones.
pub(super) struct LinkPlan {
    /// Observed links that are absent, or stored without the current type version.
    pub(super) write: HashSet<LinkKey>,
    /// Stored `contains` links and links of [`DERIVED_LINK_TYPES`] that are no longer observed.
    pub(super) stale: Vec<LinkKey>,
}

/// Compare the observed links with the stored ones.
///
/// `writable` tells whether both endpoints exist, because a link to an unobserved resource cannot
/// be stored. `disproved` tells whether this cycle read enough to prove that a missing link is
/// gone; its second argument is true for a link that came from a relationship mapping.
pub(super) async fn plan_links(
    client: &mut PgWireClient,
    scopes: &BTreeSet<String>,
    observed: &BTreeMap<LinkKey, ProjectedLink>,
    pins: &CatalogPins,
    writable: impl Fn(&ProjectedLink) -> bool,
    disproved: impl Fn(&LinkKey, bool) -> bool,
) -> Result<LinkPlan, String> {
    let types: BTreeSet<&str> = observed
        .values()
        .map(|l| l.link_type.as_str())
        .chain(DERIVED_LINK_TYPES.iter().copied())
        .collect();
    let type_list: Vec<String> = types.iter().map(|t| pg_quote_literal(t)).collect();
    let mut stored: HashMap<LinkKey, Option<String>> = HashMap::new();
    let mut stale = Vec::new();
    for scope in scopes {
        let result = client
            .simple_query(&format!(
                "SELECT from_id, link_type, to_id, type_version, \
                        jsonb_exists(properties, '{MAPPING_ID_KEY}') \
                 FROM ontology_link WHERE link_type IN ({}) AND {}",
                type_list.join(", "),
                scope_predicate("from_id", scope)
            ))
            .await?;
        for row in result.rows {
            if let [Some(from), Some(link_type), Some(to), version, mapped] = row.as_slice() {
                let key = (from.clone(), link_type.clone(), to.clone());
                if (link_type == "contains" || DERIVED_LINK_TYPES.contains(&link_type.as_str()))
                    && !observed.contains_key(&key)
                    && disproved(&key, mapped.as_deref() == Some("t"))
                {
                    stale.push(key.clone());
                }
                stored.insert(key, version.clone());
            }
        }
    }
    let write = select_links_to_write(observed, &stored, pins, writable);
    Ok(LinkPlan { write, stale })
}

fn select_links_to_write(
    observed: &BTreeMap<LinkKey, ProjectedLink>,
    stored: &HashMap<LinkKey, Option<String>>,
    pins: &CatalogPins,
    writable: impl Fn(&ProjectedLink) -> bool,
) -> HashSet<LinkKey> {
    observed
        .iter()
        .filter(|(_, link)| writable(link))
        .filter(|(key, link)| match stored.get(*key) {
            None => true,
            Some(version) => pins
                .digest
                .as_ref()
                .and_then(|_| pins.link_versions.get(&link.link_type))
                .is_some_and(|current| version.as_ref() != Some(current)),
        })
        .map(|(key, _)| key.clone())
        .collect()
}

/// Let a part start its `contains` link at the resource that its id names, instead of the group.
///
/// `type_of` gives the type of a resource that is observed or stored. A part whose parent is not
/// known keeps the group, because a link needs both ends. The other lane may see the parent later:
/// a full generation then removes the link from the group.
pub(super) fn start_at_parent(
    links: &mut BTreeMap<LinkKey, ProjectedLink>,
    type_of: impl Fn(&str) -> Option<String>,
) {
    let moved: Vec<(LinkKey, String, String)> = links
        .iter()
        .filter(|(_, link)| link.link_type == "contains" && link.from_type == "resource-group")
        .filter_map(|(key, link)| {
            let parent = super::deletions::parent_of_nested(&link.to_id)?;
            Some((key.clone(), parent.to_owned(), type_of(parent)?))
        })
        .collect();
    for (key, parent, parent_type) in moved {
        if let Some(mut link) = links.remove(&key) {
            link.from_id = parent;
            link.from_type = parent_type;
            links.insert((link.from_id.clone(), link.link_type.clone(), link.to_id.clone()), link);
        }
    }
}

/// Insert one link, or correct the pin of the stored one. Returns whether a row was written.
///
/// `mapping_id` names the relationship mapping that the link came from.
pub(super) async fn write_link(
    client: &mut PgWireClient,
    link: &ProjectedLink,
    mapping_id: Option<&str>,
    pins: &CatalogPins,
) -> Result<bool, String> {
    let (version, digest) = pins.link_sql(&link.link_type);
    let properties = mapping_id.map_or_else(|| json!({}), |id| json!({ MAPPING_ID_KEY: id }));
    client
        .simple_query(&format!(
            "INSERT INTO ontology_link \
               (link_type, from_id, to_id, properties, type_version, catalog_digest) \
             VALUES ({}, {}, {}, {}::jsonb, {version}, {digest}) \
             ON CONFLICT (from_id, link_type, to_id) DO UPDATE SET \
               type_version = EXCLUDED.type_version, catalog_digest = EXCLUDED.catalog_digest \
             WHERE EXCLUDED.type_version IS NOT NULL \
               AND ontology_link.type_version IS DISTINCT FROM EXCLUDED.type_version \
             RETURNING 1",
            pg_quote_literal(&link.link_type),
            pg_quote_literal(&link.from_id),
            pg_quote_literal(&link.to_id),
            pg_quote_literal(&properties.to_string()),
        ))
        .await
        .map(|result| !result.rows.is_empty())
}

/// Delete one stored link.
pub(super) async fn delete_link(client: &mut PgWireClient, key: &LinkKey) -> Result<(), String> {
    client
        .simple_query(&format!(
            "DELETE FROM ontology_link WHERE from_id = {} AND link_type = {} AND to_id = {}",
            pg_quote_literal(&key.0),
            pg_quote_literal(&key.1),
            pg_quote_literal(&key.2),
        ))
        .await
        .map(|_| ())
}

/// Close the open topology edges between observed resources whose link is no longer stored.
///
/// Every such edge is written together with its link. Other writers use other identifiers.
pub(super) fn close_ended_edges_sql(now_iso: &str) -> String {
    let types: Vec<String> = DERIVED_LINK_TYPES
        .iter()
        .chain(&["contains"])
        .map(|t| pg_quote_literal(t))
        .collect();
    format!(
        "UPDATE ontology_topology_bitemporal t \
         SET valid_to = GREATEST({}::timestamptz, valid_from + INTERVAL '1 millisecond') \
         WHERE valid_to IS NULL AND relation_type IN ({}) \
           AND source_ref LIKE 'scope-%' AND target_ref LIKE 'scope-%' \
           AND NOT EXISTS (SELECT 1 FROM ontology_link l WHERE l.from_id = t.source_ref \
             AND l.link_type = t.relation_type AND l.to_id = t.target_ref)",
        pg_quote_literal(now_iso),
        types.join(", ")
    )
}

/// Count Resource rows of the observed scopes that carry no catalog pin although one is known.
pub(super) async fn count_unpinned_resources(
    client: &mut PgWireClient,
    scopes: &BTreeSet<String>,
    pins: &CatalogPins,
) -> Result<usize, String> {
    let Some(filter) = unpinned_filter(scopes, pins) else {
        return Ok(0);
    };
    let result = client
        .simple_query(&format!("SELECT count(*) FROM ontology_resource WHERE {filter}"))
        .await?;
    Ok(result
        .rows
        .first()
        .and_then(|row| row.first()?.as_deref()?.trim().parse().ok())
        .unwrap_or(0))
}

/// Pin the rows found by [`count_unpinned_resources`]. Neither `updated_at` nor `revision` moves,
/// because the observed resource itself did not change.
pub(super) async fn pin_resources(
    client: &mut PgWireClient,
    scopes: &BTreeSet<String>,
    pins: &CatalogPins,
) -> Result<(), String> {
    let Some(filter) = unpinned_filter(scopes, pins) else {
        return Ok(());
    };
    let (version, digest) = pins.resource_sql();
    client
        .simple_query(&format!(
            "UPDATE ontology_resource SET type_version = {version}, catalog_digest = {digest} \
             WHERE {filter}"
        ))
        .await
        .map(|_| ())
}

/// Count the resources of the observed scopes that are not linked to their declared type.
pub(super) async fn count_unclassified(
    client: &mut PgWireClient,
    scopes: &BTreeSet<String>,
) -> Result<usize, String> {
    let sql = crate::catalog_types::count_unclassified_sql(&any_scope("r.id", scopes));
    let result = client.simple_query(&sql).await?;
    Ok(result
        .rows
        .first()
        .and_then(|row| row.first()?.as_deref()?.trim().parse().ok())
        .unwrap_or(0))
}

/// Link the resources found by [`count_unclassified`], also the ones stored in this transaction.
pub(super) async fn classify_resources(
    client: &mut PgWireClient,
    scopes: &BTreeSet<String>,
) -> Result<(), String> {
    let sql = crate::catalog_types::classify_sql(&any_scope("r.id", scopes));
    client.simple_query(&sql).await.map(|_| ())
}

fn any_scope(column: &str, scopes: &BTreeSet<String>) -> String {
    let scoped: Vec<String> = scopes.iter().map(|s| scope_predicate(column, s)).collect();
    if scoped.is_empty() { String::from("false") } else { format!("({})", scoped.join(" OR ")) }
}

fn unpinned_filter(scopes: &BTreeSet<String>, pins: &CatalogPins) -> Option<String> {
    if scopes.is_empty() || pins.digest.is_none() || pins.resource_version.is_none() {
        return None;
    }
    Some(format!(
        "object_type = 'Resource' AND type_version IS NULL AND {}",
        any_scope("id", scopes)
    ))
}

#[cfg(test)]
#[path = "link_reconcile_pg_tests.rs"]
mod pg_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn link(from: &str, link_type: &str, to: &str) -> (LinkKey, ProjectedLink) {
        (
            (from.to_string(), link_type.to_string(), to.to_string()),
            ProjectedLink {
                from_id: from.to_string(),
                from_type: String::from("resource-group"),
                link_type: link_type.to_string(),
                to_id: to.to_string(),
                to_type: String::from("compute.vm"),
            },
        )
    }

    #[test]
    fn a_part_starts_at_its_parent_only_when_the_parent_is_known() {
        let group = "azure:s/rg";
        let zone = "azure:s/rg/providers/net/zones/z";
        let part = format!("{zone}/links/l");
        let grant = format!("{zone}/providers/authorization/roleassignments/r");
        let all = || -> BTreeMap<LinkKey, ProjectedLink> {
            BTreeMap::from([link(group, "contains", zone), link(group, "contains", &part), link(group, "contains", &grant)])
        };
        let from = |links: &BTreeMap<LinkKey, ProjectedLink>, to: &str| {
            let (key, value) = links.iter().find(|(key, _)| key.2 == to).expect("link");
            assert_eq!(key.0, value.from_id);
            (value.from_id.clone(), value.from_type.clone())
        };
        let known = |id: &str| (id == zone).then(|| String::from("dns-zone"));

        let mut links = all();
        start_at_parent(&mut links, known);
        assert_eq!(links.len(), 3);
        assert_eq!(from(&links, &part), (zone.to_string(), String::from("dns-zone")));
        for direct in [zone, grant.as_str()] {
            assert_eq!(from(&links, direct).0, group);
        }

        let mut links = all();
        start_at_parent(&mut links, |_| None);
        assert_eq!(from(&links, &part).0, group);
    }

    fn pins() -> CatalogPins {
        CatalogPins {
            digest: Some(String::from("sha256:current")),
            resource_version: Some(String::from("1.1.0")),
            link_versions: HashMap::from([
                (String::from("contains"), String::from("2.1.0")),
                (String::from("attached_to"), String::from("1.2.0")),
            ]),
        }
    }

    #[test]
    fn each_link_type_uses_its_own_catalog_version() {
        assert_eq!(pins().link_sql("contains").0, "'2.1.0'");
        assert_eq!(pins().link_sql("attached_to").0, "'1.2.0'");
        assert_eq!(pins().resource_sql().0, "'1.1.0'");
        let unknown = pins().link_sql("not_in_catalog");
        assert_eq!(unknown, (String::from("NULL"), String::from("NULL")));
    }

    #[test]
    fn missing_unpinned_and_mispinned_links_are_selected() {
        let observed = BTreeMap::from([
            link("rg", "contains", "missing"),
            link("rg", "contains", "current"),
            link("rg", "contains", "endpoint-not-stored"),
            link("vm", "attached_to", "wrong-version"),
            link("vm", "attached_to", "unpinned"),
            link("vm", "not_in_catalog", "unpinned"),
        ]);
        let key = |f: &str, t: &str, d: &str| (f.to_string(), t.to_string(), d.to_string());
        let stored = HashMap::from([
            (key("rg", "contains", "current"), Some(String::from("2.1.0"))),
            (key("vm", "attached_to", "wrong-version"), Some(String::from("2.1.0"))),
            (key("vm", "attached_to", "unpinned"), None),
            (key("vm", "not_in_catalog", "unpinned"), None),
        ]);
        let selected =
            select_links_to_write(&observed, &stored, &pins(), |l| l.to_id != "endpoint-not-stored");
        assert_eq!(
            selected,
            HashSet::from([
                key("rg", "contains", "missing"),
                key("vm", "attached_to", "wrong-version"),
                key("vm", "attached_to", "unpinned"),
            ])
        );
    }

    #[test]
    fn stored_links_stay_untouched_while_the_catalog_is_unknown() {
        let observed = BTreeMap::from([link("rg", "contains", "vm")]);
        let stored = HashMap::from([(
            (String::from("rg"), String::from("contains"), String::from("vm")),
            Some(String::from("2.0.0")),
        )]);
        let selected = select_links_to_write(&observed, &stored, &CatalogPins::default(), |_| true);
        assert!(selected.is_empty());
        assert_eq!(unpinned_filter(&BTreeSet::from([String::from("s")]), &CatalogPins::default()), None);
    }
}
