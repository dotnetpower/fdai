// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Reads from the stored ontology links which resources a change can reach.
//!
//! The Console shows the result and Core uses it as a limit, so both read the same edges here.

use crate::pg_quote_literal;

/// Object types that describe knowledge, not a resource that a change can break.
pub const NON_RESOURCE_OBJECT_TYPES_SQL: &str = "'ResourceType','ResourceClass','Property','Change','CausalHypothesis','CostObservation','BenchmarkValidation','DiagnosticMechanism','FrameworkControl','PolicyArtifact','Rule','Framework','ControlObjective','RuleObjectiveBinding','SignalType','ActionType','ActionRun','Approval','ObservedOutcome','ReviewCase','ReviewCheck','EvidenceArtifact','AuditEvent','Conversation','ConversationTurn'";

/// Links whose two ends affect each other.
pub const IMPACT_BOTH_WAYS: &[&str] = &[
    "kubernetes_exposes_endpoint_slice",
    "kubernetes_exposes_endpoints",
    "kubernetes_selects",
    "peered_with",
];

/// Resources through which others are reached, so their change also affects what they route to.
const TRAFFIC_FRONT_TYPES: &[&str] = &[
    "kubernetes.endpoint-slice",
    "kubernetes.ingress",
    "network.application-gateway",
    "network.load-balancer",
];

fn quoted(names: &[&str]) -> String {
    format!("'{}'", names.join("','"))
}

/// `WITH` items that end in `directed_edges(src_id, dst_id, link_type)`: a change of `src_id`
/// directly affects `dst_id`. A change of the `to` end of a `to_holder` link affects its `from`
/// end; `fdai_domain_core::impact_direction` owns that list.
///
/// `contains` leads from the container to its content only, because a change must not climb to a
/// scope and fan out into unrelated siblings. Link types that carry evidence, classification, or
/// authorization scope are left out: they say nothing about what a change breaks.
#[must_use]
pub fn impact_edges_sql(to_holder: &[&str]) -> String {
    let (to_holder, both) = (quoted(to_holder), quoted(IMPACT_BOTH_WAYS));
    let fronts = quoted(TRAFFIC_FRONT_TYPES);
    let node_type = |alias: &str| {
        format!(
            "lower(COALESCE({alias}.properties->>'type', {alias}.properties->>'resource_type', {alias}.object_type))"
        )
    };
    let (from_type, to_type) = (node_type("rf"), node_type("rt"));
    // A role assignment carries the permissions of the identity it is attached to.
    let grants = "link_type = 'attached_to' AND from_type = 'authorization.role-assignment'";
    format!(
        "valid_links AS ( \
            SELECT l.from_id, l.to_id, lower(l.link_type) AS link_type, \
                   {from_type} AS from_type, {to_type} AS to_type \
            FROM ontology_link l \
            JOIN ontology_resource rf ON rf.id = l.from_id \
            JOIN ontology_resource rt ON rt.id = l.to_id \
            WHERE lower(l.link_type) IN ('contains', {to_holder}, {both}) \
              AND rf.object_type NOT IN ({NON_RESOURCE_OBJECT_TYPES_SQL}) \
              AND rt.object_type NOT IN ({NON_RESOURCE_OBJECT_TYPES_SQL}) \
              AND COALESCE(rf.properties->>'type', rf.object_type) NOT IN ({NON_RESOURCE_OBJECT_TYPES_SQL}) \
              AND COALESCE(rt.properties->>'type', rt.object_type) NOT IN ({NON_RESOURCE_OBJECT_TYPES_SQL}) \
         ), \
         directed_edges AS ( \
            SELECT from_id AS src_id, to_id AS dst_id, link_type \
            FROM valid_links \
            WHERE link_type IN ('contains', {both}) \
               OR ({grants}) \
               OR (link_type = 'routes_to' AND from_type IN ({fronts})) \
               OR (link_type = 'attached_to' AND from_type = 'network.private-endpoint' \
                   AND to_type NOT LIKE 'network.%') \
            UNION ALL \
            SELECT to_id AS src_id, from_id AS dst_id, link_type \
            FROM valid_links \
            WHERE link_type IN ({to_holder}, {both}) AND NOT ({grants}) \
         )"
    )
}

/// Selects the id of every resource that a change of `target` reaches within `depth` links, the
/// nearest first. An empty `links` follows every link that carries impact.
#[must_use]
pub fn affected_resources_sql(
    to_holder: &[&str],
    target: &str,
    depth: u64,
    links: &[String],
    limit: usize,
) -> String {
    let edges = impact_edges_sql(to_holder);
    let target = pg_quote_literal(target);
    let only = if links.is_empty() {
        String::new()
    } else {
        let names: Vec<String> = links.iter().map(|name| pg_quote_literal(name)).collect();
        format!(" AND edge.link_type IN ({})", names.join(", "))
    };
    format!(
        "WITH RECURSIVE {edges}, \
         edge AS MATERIALIZED (SELECT src_id, dst_id, link_type FROM directed_edges), \
         reached(id, hop) AS ( \
            SELECT {target}::text, 0 \
            UNION \
            SELECT edge.dst_id, reached.hop + 1 FROM reached JOIN edge ON edge.src_id = reached.id \
            WHERE reached.hop < {depth}{only}) \
         SELECT id FROM reached WHERE id <> {target} \
         GROUP BY id ORDER BY min(hop), id LIMIT {limit}"
    )
}
