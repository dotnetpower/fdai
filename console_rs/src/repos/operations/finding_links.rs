// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Links next to the resources that findings name.
//!
//! The links are read for those resources only. A fixed number of links from the whole graph
//! would leave most findings without neighbours in a large environment.

use crate::db::{cell_str, DbHandle};
use crate::repos::overview::stored_resource_id;
use fdai_http_runtime::pg_adapter::pg_quote_literal;
use std::collections::{BTreeMap, BTreeSet};

/// Links shown for each finding. An access right is no neighbour, see [`crate::repos::resource_kinds`].
const LINKS_PER_FINDING: usize = 4;

/// The resource that a reference names, and the links next to it.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct LinkedResource {
    /// Lower-case resource ID.
    pub id: String,
    /// `from --[link type]--> to`, with short names.
    pub hops: Vec<String>,
}

/// The form in which references are compared.
pub(super) fn normalized_ref(resource_ref: &str) -> String {
    resource_ref.trim().trim_end_matches('/').to_ascii_lowercase()
}

/// A reference is a resource ID or a name. One that is neither a stored ID nor an ARM ID is compared
/// by its last segments, and counts only when exactly one resource matches.
fn finding_links_sql(refs: &BTreeSet<String>) -> String {
    // An ARM ID names one resource, which is stored under an ID of its own form.
    let refs = refs
        .iter()
        .map(|r| {
            let stored = stored_resource_id(r);
            let stored = stored.as_deref().unwrap_or(r);
            format!("({}, {})", pg_quote_literal(r), pg_quote_literal(stored))
        })
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "WITH refs (ref, stored) AS (VALUES {refs}), \
         exact AS (SELECT ref, min(id) AS id FROM refs JOIN ontology_resource ON lower(id) = stored \
                   WHERE object_type <> 'Change' GROUP BY ref), \
         loose AS (SELECT ref, substring(ref FROM '[^/]+/[^/]+$') AS typed_name FROM refs \
                   WHERE stored = ref AND ref NOT IN (SELECT ref FROM exact)), \
         tails AS (SELECT id, substring(lower(id) FROM '[^/]+$') AS name, \
                          substring(lower(id) FROM '[^/]+/[^/]+$') AS typed_name \
                   FROM ontology_resource WHERE object_type = 'Resource'), \
         matched AS (SELECT ref, id FROM loose JOIN tails USING (typed_name) \
                     UNION ALL \
                     SELECT ref, id FROM loose JOIN tails ON name = ref \
                     WHERE loose.typed_name IS NULL), \
         target AS (SELECT ref, id FROM exact UNION ALL \
                    SELECT ref, min(id) FROM matched GROUP BY ref HAVING count(*) = 1) \
         SELECT t.ref, lower(t.id), l.from_id, l.link_type, l.to_id \
         FROM target t LEFT JOIN LATERAL ( \
           SELECT DISTINCT from_id, link_type, to_id, \
                  array_position(ARRAY['routes_to', 'peered_with', 'depends_on', 'attached_to', \
                                       'contains'], link_type) AS rank \
           FROM ontology_link \
           WHERE (from_id = t.id OR to_id = t.id) \
             AND from_id NOT ILIKE '%/roleassignments/%' AND to_id NOT ILIKE '%/roleassignments/%' \
             AND link_type IN ('routes_to', 'peered_with', 'depends_on', 'attached_to', 'contains') \
           ORDER BY rank, from_id, to_id LIMIT {LINKS_PER_FINDING}) l ON true \
         ORDER BY t.ref, l.rank, l.from_id, l.to_id"
    )
}

/// Find the resources that `resource_refs` name, by normalized reference. `None` means that the
/// links could not be read.
pub(super) async fn fetch_finding_links(
    db: &DbHandle,
    resource_refs: impl Iterator<Item = &str>,
) -> Option<BTreeMap<String, LinkedResource>> {
    let refs: BTreeSet<String> =
        resource_refs.map(normalized_ref).filter(|r| !r.is_empty()).collect();
    let mut found: BTreeMap<String, LinkedResource> = BTreeMap::new();
    if refs.is_empty() {
        return Some(found);
    }
    let result = db.query_single_readonly(&finding_links_sql(&refs)).await.ok()?;
    for row in &result.rows {
        let entry = found.entry(cell_str(row, 0)).or_default();
        entry.id = cell_str(row, 1);
        let link_type = cell_str(row, 3);
        if link_type.is_empty() {
            continue;
        }
        let hop = format!(
            "{} --[{link_type}]--> {}",
            super::vulnerability_risk::short_arm_tail(&cell_str(row, 2)),
            super::vulnerability_risk::short_arm_tail(&cell_str(row, 4)),
        );
        if !entry.hops.contains(&hop) {
            entry.hops.push(hop);
        }
    }
    Some(found)
}

#[cfg(test)]
mod pg_tests {
    #![allow(clippy::expect_used)]
    use super::*;
    use crate::repos::test_graph::TestGraph;
    use serde_json::json;

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn every_finding_gets_the_links_of_its_own_resource() {
        let graph = TestGraph::create(
            "finding_links",
            &[
                "vnets/v1 network.vnet",
                "subnets/default network.subnet",
                "rg2/subnets/default network.subnet",
                "accounts/st1 object-storage",
                "accounts/st2 object-storage",
            ],
            &[
                "vnets/v1 contains subnets/default",
                "zz depends_on accounts/st1",
                "vnets/v1 authorization_targets accounts/st1",
                // A right on the account is no neighbour of it.
                "accounts/st1/providers/microsoft.authorization/roleassignments/1 attached_to accounts/st1",
            ],
        )
        .await;
        // More links than any fixed limit, all of which used to be read first.
        graph
            .run(
                "INSERT INTO ontology_link SELECT 'a' || i, 'routes_to', 'b' || i \
                   FROM generate_series(1, 20000) i; \
                 UPDATE ontology_resource SET properties = properties || \
                   '{\"properties\": {\"properties\": {\"publicNetworkAccess\": \"Enabled\"}}}' \
                   WHERE id = 'scope-1/rg2/subnets/default' OR id = 'scope-1/accounts/st1'; \
                 INSERT INTO ontology_resource SELECT 'pub/' || i, 'Resource', \
                   '{\"properties\": {\"properties\": {\"publicNetworkAccess\": \"Enabled\"}}}' \
                   FROM generate_series(1, 300) i; \
                 INSERT INTO ontology_resource VALUES \
                   ('scope-e72d310dbb213f4c/resource-group/rg/accounts/st9', 'Resource', '{}'); \
                 INSERT INTO ontology_finding (rule_id, resource_ref, severity, state, detected_at) \
                   VALUES ('r', 'scope-1/subnets/default', 'high', 'open', now())",
            )
            .await;
        let refs = [
            "scope-1/Accounts/ST1/",
            "st1",
            // The same name in another subscription is another resource.
            "/subscriptions/s/accounts/st1",
            "/subscriptions/S9/resourceGroups/RG/accounts/ST9",
            "st2",
            "default",
            "gone/vaults/st1",
        ];
        let found = fetch_finding_links(&graph.db, refs.into_iter()).await;
        let posture = super::super::vulnerability_risk::build_vulnerability_risk_posture(
            &graph.db,
            &[],
            &[json!({"finding_id": "f1", "signal": "object-storage.public", "resource_ref": "st1"})],
            &json!(null),
        )
        .await;
        graph.remove().await;

        let mut found = found.expect("links");
        let st1 = LinkedResource {
            id: "scope-1/accounts/st1".into(),
            hops: vec!["zz --[depends_on]--> st1".into()],
        };
        assert_eq!(found.remove("scope-1/accounts/st1").as_ref(), Some(&st1));
        assert_eq!(found.remove("st1").as_ref(), Some(&st1));
        assert!(found.remove("/subscriptions/s9/resourcegroups/rg/accounts/st9").is_some());
        assert_eq!(found.remove("st2").expect("st2").hops, Vec::<String>::new());
        // Two subnets have the name `default`, and no vault has the name `st1`.
        assert!(found.is_empty(), "{found:?}");

        let findings = posture["cloud_findings"].as_array().expect("findings");
        assert_eq!(findings[0]["topology_hops"], json!(["zz --[depends_on]--> st1"]));
        assert_eq!(findings[0]["public_network_exposed"], true);
        // The other subnet with this name is the public one.
        assert_eq!(findings[1]["topology_hops"], json!(["v1 --[contains]--> default"]));
        assert_eq!(findings[1]["public_network_exposed"], false);
        assert_eq!(posture["coverage_boundaries"]["ontology_public_network_resources"], 302);
        assert_eq!(posture["coverage_boundaries"]["ontology_topology_edges_loaded"], 2);
    }
}
