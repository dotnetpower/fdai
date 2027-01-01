// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Resource type declarations as graph nodes, and the links that make a rule reach a resource.
//!
//! `Rule applies_to ResourceType member_of ResourceClass` comes from the repository catalogs, and
//! the inventory observer adds `Resource resource_classified_as ResourceType`. A detector that is
//! bound to a type can then be found from every resource of that type.
#![deny(clippy::all)]

use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::catalog_declarations as declarations;

const TYPES_FILE: &str = "rule-catalog/vocabulary/resource-types.yaml";
const CLASSES_FILE: &str = "rule-catalog/vocabulary/resource-classes.yaml";
/// Links that only the repository catalog writes, so one that it lacks is an old one.
const CATALOG_LINK_TYPES: [&str; 3] =
    ["applies_to", "resource_type_member_of_class", "resource_class_specializes"];

/// Links that start at a rule.
const OF_RULES: [&str; 5] = ["applies_to", "remediates", "triggered_by", "implemented_by_policy", "evaluates"];

/// Nodes by id with their type and properties, and links as `(type, from, to)`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct TypeGraph {
    nodes: BTreeMap<String, (&'static str, Value)>,
    links: BTreeSet<(&'static str, String, String)>,
}

pub(crate) fn text<'a>(entry: &'a Value, key: &str) -> Option<&'a str> {
    entry[key].as_str().map(str::trim).filter(|value| !value.is_empty())
}

fn quoted(names: &[&str]) -> String {
    names.iter().map(|name| format!("'{name}'")).collect::<Vec<_>>().join(", ")
}

fn names(value: &Value) -> impl Iterator<Item = &str> {
    value.as_array().into_iter().flatten().chain(value.is_string().then_some(value)).filter_map(Value::as_str)
}

impl TypeGraph {
    /// Reads the declarations and binds the `rules` that Core can evaluate to their types.
    pub(crate) fn from_repository(root: &Path, rules: &[Value]) -> Result<Self, String> {
        let read = |file: &str| {
            std::fs::read_to_string(root.join(file))
                .map_err(|err| format!("{file}: {err}"))
                .and_then(|raw| crate::catalog_yaml::parse(&raw).map_err(|err| format!("{file}: {err}")))
        };
        let mut graph = Self::build(&read(TYPES_FILE)?, &read(CLASSES_FILE)?, rules)?;
        declarations::add(&mut graph, root, rules)?;
        graph.check_ends()?;
        Ok(graph)
    }

    fn build(types: &Value, classes: &Value, rules: &[Value]) -> Result<Self, String> {
        let mut graph = Self::default();
        for entry in types["types"].as_array().into_iter().flatten() {
            let id = text(entry, "id").ok_or("a resource type has no id")?;
            let category = text(entry, "category").ok_or_else(|| format!("{id} has no category"))?;
            let properties = json!({ "id": id, "name": id, "category": category,
                "provider_type": entry["azure_arm_type"], "description": entry["description"] });
            graph.add_node("ResourceType", id, properties)?;
        }
        for entry in classes["classes"].as_array().into_iter().flatten() {
            let id = text(entry, "id").ok_or("a resource class has no id")?;
            let properties = json!({ "id": id, "name": id, "description": entry["description"] });
            graph.add_node("ResourceClass", id, properties)?;
            for member in names(&entry["members"]) {
                graph.add_link("resource_type_member_of_class", member, id);
            }
            for broader in names(&entry["specializes"]) {
                graph.add_link("resource_class_specializes", id, broader);
            }
        }
        if graph.nodes.is_empty() {
            return Err(String::from("the vocabulary declares no resource type"));
        }
        for rule in rules {
            let id = text(rule, "id").unwrap_or_default();
            let declared: BTreeSet<&str> = names(&rule["applies_to"]["resource_types"])
                .chain(text(rule, "resource_type"))
                .collect();
            for resource_type in declared {
                graph.add_link("applies_to", id, resource_type);
            }
        }
        graph.check_ends()?;
        Ok(graph)
    }

    /// Every link ends at a declared node. Rules are the only nodes that another part stores.
    fn check_ends(&self) -> Result<(), String> {
        let known = |id: &String| self.nodes.contains_key(id);
        let unknown = self
            .links
            .iter()
            .find(|(kind, from, to)| !known(to) || (!OF_RULES.contains(kind) && !known(from)));
        match unknown {
            Some((kind, from, to)) => Err(format!("{kind} {from} -> {to} names an undeclared type")),
            None => Ok(()),
        }
    }

    pub(crate) fn has(&self, id: &str) -> bool {
        self.nodes.contains_key(id)
    }

    pub(crate) fn is_resource_type(&self, id: &str) -> bool {
        matches!(self.nodes.get(id), Some(("ResourceType", _)))
    }

    /// The declared types of one Azure type. Several can share it, such as web apps and functions.
    pub(crate) fn types_of_provider(&self, provider: &str) -> Vec<String> {
        let same = |known: &Value| known.as_str().is_some_and(|known| known.eq_ignore_ascii_case(provider));
        let of_type = |(id, (kind, properties)): (&String, &(&str, Value))| {
            (*kind == "ResourceType" && same(&properties["provider_type"])).then(|| id.clone())
        };
        self.nodes.iter().filter_map(of_type).collect()
    }

    pub(crate) fn add_node(&mut self, kind: &'static str, id: &str, properties: Value) -> Result<(), String> {
        match self.nodes.insert(id.to_string(), (kind, properties)) {
            None => Ok(()),
            Some(_) => Err(format!("{id} is declared twice")),
        }
    }

    pub(crate) fn add_link(&mut self, kind: &'static str, from: &str, to: &str) {
        self.links.insert((kind, from.to_string(), to.to_string()));
    }

    /// The numbers of nodes and links that a synchronized database holds.
    pub(crate) fn counts(&self) -> [usize; 2] {
        [self.nodes.len(), self.links.len()]
    }

    /// Reads the numbers that [`Self::counts`] expects.
    pub(crate) fn stored_counts_sql() -> String {
        format!(
            "(SELECT count(*) FROM ontology_resource WHERE object_type IN ('ResourceType', 'ResourceClass', {}) \
               AND NOT properties ? 'retired'), \
             (SELECT count(*) FROM ontology_link WHERE link_type IN ({}, {}) AND NOT properties ? 'retired')",
            quoted(&declarations::NODE_TYPES),
            quoted(&CATALOG_LINK_TYPES),
            quoted(&declarations::LINK_TYPES),
        )
    }

    /// Make the stored declarations and catalog links equal to the shipped ones, in one transaction.
    /// What only an earlier catalog had of the declarations of a rule is kept and marked as retired.
    pub(crate) async fn store(&self, cfg: &PgConnectionConfig, digest: Option<&str>) -> Result<(), String> {
        let quote = pg_quote_literal;
        let digest = digest.map_or_else(|| String::from("NULL"), quote);
        let nodes: Vec<String> = self
            .nodes
            .iter()
            .map(|(id, (kind, properties))| {
                format!("({}, '{kind}', {}::jsonb)", quote(id), quote(&properties.to_string()))
            })
            .collect();
        let links: Vec<String> = self
            .links
            .iter()
            .map(|(kind, from, to)| format!("('{kind}', {}, {})", quote(from), quote(to)))
            .collect();
        // fdai-ignore: fdai-ql/rust-sqli-format reason=ids and properties are quoted, and kinds are fixed names of the program
        let sql = format!(
            "SELECT set_config('fdai.ontology_writer_protocol', '2', true); \
             CREATE TEMP TABLE shipped_node ON COMMIT DROP AS \
               SELECT * FROM (VALUES {nodes}) AS v(id, object_type, properties); \
             CREATE TEMP TABLE shipped_link ON COMMIT DROP AS \
               SELECT * FROM (VALUES {links}) AS v(link_type, from_id, to_id); \
             INSERT INTO ontology_resource (id, object_type, properties, type_version, catalog_digest, updated_at) \
               SELECT v.id, v.object_type, v.properties, CASE WHEN {digest} IS NOT NULL THEN t.version END, {digest}, NOW() \
               FROM shipped_node v JOIN ontology_object_type t ON t.name = v.object_type \
               ON CONFLICT (id) DO UPDATE SET properties = EXCLUDED.properties, \
                 type_version = COALESCE(EXCLUDED.type_version, ontology_resource.type_version), \
                 catalog_digest = COALESCE(EXCLUDED.catalog_digest, ontology_resource.catalog_digest), \
                 updated_at = NOW() \
               WHERE ontology_resource.object_type = EXCLUDED.object_type; \
             DELETE FROM ontology_link l WHERE l.link_type IN ({owned}) AND NOT EXISTS ( \
               SELECT 1 FROM shipped_link v \
               WHERE (v.link_type, v.from_id, v.to_id) = (l.link_type, l.from_id, l.to_id)); \
             DELETE FROM ontology_link l USING ontology_resource r \
               WHERE r.id IN (l.from_id, l.to_id) AND r.object_type IN ('ResourceType', 'ResourceClass') \
                 AND NOT EXISTS (SELECT 1 FROM shipped_node v WHERE v.id = r.id); \
             DELETE FROM ontology_resource r WHERE r.object_type IN ('ResourceType', 'ResourceClass') \
               AND NOT EXISTS (SELECT 1 FROM shipped_node v WHERE v.id = r.id); \
             UPDATE ontology_resource r SET properties = r.properties || jsonb_build_object('retired', true), updated_at = NOW() \
               WHERE r.object_type IN ({retiring}) AND NOT r.properties ? 'retired' \
                 AND NOT EXISTS (SELECT 1 FROM shipped_node v WHERE v.id = r.id); \
             UPDATE ontology_link l SET properties = l.properties || jsonb_build_object('retired', true) \
               WHERE l.link_type IN ({retiring_links}) AND NOT l.properties ? 'retired' AND NOT EXISTS ( \
                 SELECT 1 FROM shipped_link v \
                 WHERE (v.link_type, v.from_id, v.to_id) = (l.link_type, l.from_id, l.to_id)); \
             INSERT INTO ontology_link (link_type, from_id, to_id, properties, type_version, catalog_digest) \
               SELECT v.link_type, v.from_id, v.to_id, '{{}}', CASE WHEN {digest} IS NOT NULL THEN t.version END, {digest} \
               FROM shipped_link v JOIN ontology_link_type t ON t.name = v.link_type \
               ON CONFLICT (from_id, link_type, to_id) DO UPDATE SET \
                 properties = ontology_link.properties - 'retired', \
                 type_version = COALESCE(EXCLUDED.type_version, ontology_link.type_version), \
                 catalog_digest = COALESCE(EXCLUDED.catalog_digest, ontology_link.catalog_digest); \
             {REPAIR_LINK_TYPES_SQL}",
            nodes = nodes.join(", "),
            links = links.join(", "),
            owned = quoted(&CATALOG_LINK_TYPES),
            retiring = quoted(&declarations::NODE_TYPES),
            retiring_links = quoted(&declarations::LINK_TYPES),
        );
        PgWireClient::query_once(cfg, &sql).await.map(|_| ())
    }
}

/// Earlier releases stored some links between objects that the link type does not connect. A
/// document link gets the type that describes it. The other ones have no owner that rewrites them.
const REPAIR_LINK_TYPES_SQL: &str = "\
    INSERT INTO ontology_link (link_type, from_id, to_id, properties) \
      SELECT 'evidence_concerns_resource', l.from_id, l.to_id, l.properties \
      FROM ontology_link l JOIN ontology_resource e ON e.id = l.from_id AND e.object_type = 'EvidenceArtifact' \
        JOIN ontology_resource r ON r.id = l.to_id AND r.object_type = 'Resource' \
        JOIN ontology_link_type t ON t.name = 'evidence_concerns_resource' \
      WHERE l.link_type = 'depends_on' ON CONFLICT DO NOTHING; \
    DELETE FROM ontology_link l USING ontology_resource e \
      WHERE e.id = l.from_id AND ((l.link_type = 'depends_on' AND e.object_type = 'EvidenceArtifact') \
        OR (l.link_type IN ('evidence_supports_hypothesis', 'evidence_refutes_hypothesis') \
            AND e.object_type <> 'EvidenceArtifact'))";

/// Selects each `Resource` of `scope_filter` whose declared type it is not linked to.
fn unclassified_sql(scope_filter: &str) -> String {
    format!(
        "FROM ontology_resource r \
         JOIN ontology_resource t ON t.id = r.properties->>'type' AND t.object_type = 'ResourceType' \
         WHERE r.object_type = 'Resource' AND {scope_filter} AND NOT EXISTS ( \
           SELECT 1 FROM ontology_link l WHERE l.from_id = r.id \
             AND l.link_type = 'resource_classified_as' AND l.to_id = t.id)"
    )
}

/// Statement that counts what [`classify_sql`] would change. `scope_filter` restricts `r.id`.
pub(crate) fn count_unclassified_sql(scope_filter: &str) -> String {
    format!("SELECT count(*) {}", unclassified_sql(scope_filter))
}

/// Statements that link every resource to its one declared type.
pub(crate) fn classify_sql(scope_filter: &str) -> String {
    let unclassified = unclassified_sql(scope_filter);
    format!(
        "DELETE FROM ontology_link WHERE link_type = 'resource_classified_as' \
           AND from_id IN (SELECT r.id {unclassified}); \
         INSERT INTO ontology_link (link_type, from_id, to_id, properties, type_version, catalog_digest) \
           SELECT 'resource_classified_as', u.from_id, u.to_id, '{{}}', \
                  CASE WHEN u.catalog_digest IS NOT NULL THEN lt.version END, u.catalog_digest \
           FROM (SELECT r.id AS from_id, t.id AS to_id, t.catalog_digest {unclassified}) u \
             JOIN ontology_link_type lt ON lt.name = 'resource_classified_as' \
           ON CONFLICT (from_id, link_type, to_id) DO NOTHING"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_reaches_the_class_of_its_type_and_an_undeclared_type_is_refused() {
        let types = json!({ "types": [{ "id": "disk", "category": "storage" }] });
        let classes = json!({ "classes": [{ "id": "class.a" },
            { "id": "class.b", "members": ["disk"], "specializes": ["class.a"] }] });
        let rule = |kind: &str| json!({ "id": "r", "resource_type": kind });
        let graph = TypeGraph::build(&types, &classes, &[rule("disk")]).unwrap();
        assert_eq!(graph.counts(), [3, 3]);
        assert!(graph.links.contains(&("applies_to", String::from("r"), String::from("disk"))));
        let refused = TypeGraph::build(&types, &classes, &[rule("tape")]);
        assert_eq!(refused, Err(String::from("applies_to r -> tape names an undeclared type")));
    }

    #[test]
    fn the_shipped_vocabulary_is_consistent() {
        let root = crate::catalog_materializer::resolve_repo_root();
        let [nodes, links] = TypeGraph::from_repository(&root, &[]).unwrap().counts();
        assert!(nodes > 150 && links > 150, "{nodes} nodes, {links} links");
    }

    /// The chat and the ontology screen find the fix of a rule through these nodes.
    #[test]
    fn every_rule_reaches_its_action_its_policy_and_its_signals() {
        let root = crate::catalog_materializer::resolve_repo_root();
        let (catalog, _, _) = crate::catalog_materializer::build_rule_list_projection(&root);
        let rules: Vec<Value> = crate::catalog_sync::rules_of(&catalog);
        let graph = TypeGraph::from_repository(&root, &rules).unwrap();
        let (_, actions) = crate::catalog_materializer::build_action_types(&root);
        let nodes = |kind: &str| graph.nodes.values().filter(|(of, _)| *of == kind).count();
        assert_eq!(nodes("ActionType"), actions);
        assert_eq!(nodes("FrameworkControl"), 530, "15 CAF, 59 WAF and 456 WARA controls");
        for rule in &rules {
            let id = rule["id"].as_str().unwrap();
            for kind in OF_RULES {
                assert!(graph.links.iter().any(|(of, from, _)| *of == kind && from == id), "{id} {kind}");
            }
        }
        // What the ontology says about an action is what the program can do.
        for action in fdai_agents::change::EXECUTABLE_ACTIONS {
            let linked = graph.links.iter().filter(|(of, from, _)| *of == "action_applies_to_type" && from == action);
            assert!(linked.count() >= fdai_agents::change::targets(action).len(), "{action}");
        }
        let fits = |action: &str, kind: &str| {
            graph.links.contains(&("action_applies_to_type", String::from(action), String::from(kind)))
        };
        assert!(fits("remediate.disable-public-access", "object-storage"));
        assert!(!fits("remediate.disable-public-access", "disk"));
        let (_, retention) = &graph.nodes["property.postgresql-server.backup_retention_days"];
        assert_eq!(retention["semantic_id"], "retention.backup.days");
        assert_eq!(graph.nodes["property.compute.vm-scale-set.zones"].1["resource_type"], "compute.vm-scale-set");
    }
}
