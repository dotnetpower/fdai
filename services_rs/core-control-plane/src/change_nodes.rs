// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! One way to store an observed change as a `Change` node with a link to its target.
#![deny(clippy::all)]

use fdai_http_runtime::pg_adapter::pg_quote_literal;
use fdai_http_runtime::serde_json::{json, Value};

pub(crate) struct ObservedChange<'a> {
    pub(crate) id: &'a str,
    pub(crate) kind: &'a str,
    pub(crate) target_ref: &'a str,
    /// Who made the change; empty when the source does not tell.
    pub(crate) actor_ref: &'a str,
    pub(crate) occurred_at: &'a str,
    /// The source record that proves the change.
    pub(crate) evidence_ref: &'a str,
    /// More properties, such as a name for screens.
    pub(crate) details: Value,
}

impl ObservedChange<'_> {
    /// The properties with everything that the `Change` type requires.
    fn properties(&self) -> Value {
        let mut properties = self.details.clone();
        let actor = Some(self.actor_ref.trim()).filter(|actor| !actor.is_empty()).unwrap_or("unknown");
        for (name, value) in [
            ("id", self.id),
            ("change_kind", self.kind),
            ("target_ref", self.target_ref),
            ("target_resource_id", self.target_ref),
            ("actor_ref", actor),
            ("status", "completed"),
            ("occurred_at", self.occurred_at),
            ("evidence_ref", self.evidence_ref),
        ] {
            properties[name] = json!(value);
        }
        properties
    }

    /// Inserts the node once and returns its id only then. `needs_target` skips a change whose
    /// target is not in the inventory.
    pub(crate) fn node_sql(&self, needs_target: bool) -> String {
        let condition = if needs_target {
            format!(
                "EXISTS (SELECT 1 FROM ontology_resource WHERE id = {})",
                pg_quote_literal(self.target_ref)
            )
        } else {
            String::from("true")
        };
        format!(
            "INSERT INTO ontology_resource (id, object_type, properties, created_at, updated_at) \
             SELECT {}, 'Change', {}::jsonb, NOW(), NOW() WHERE {condition} \
             ON CONFLICT (id) DO NOTHING RETURNING id",
            pg_quote_literal(self.id),
            pg_quote_literal(&self.properties().to_string())
        )
    }

    /// Links the node to its target when both exist.
    pub(crate) fn link_sql(&self) -> String {
        format!(
            "INSERT INTO ontology_link (link_type, from_id, to_id, properties) \
             SELECT 'change_targets_resource', c.id, r.id, '{{}}'::jsonb \
             FROM ontology_resource c, ontology_resource r \
             WHERE c.id = {} AND c.object_type = 'Change' AND r.id = {} AND r.object_type = 'Resource' \
             ON CONFLICT (from_id, link_type, to_id) DO NOTHING",
            pg_quote_literal(self.id),
            pg_quote_literal(self.target_ref)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_carries_every_property_that_its_type_requires() {
        let change = ObservedChange {
            id: "change:1",
            kind: "inventory.delta",
            target_ref: "scope/vm",
            actor_ref: " ",
            occurred_at: "2026-12-26T00:00:00Z",
            evidence_ref: "cycle:1",
            details: json!({ "name": "A change" }),
        };
        let raw = std::fs::read_to_string(
            crate::catalog_materializer::resolve_repo_root()
                .join("rule-catalog/vocabulary/object-types/Change.yaml"),
        )
        .unwrap();
        let declared = crate::catalog_yaml::parse(&raw).unwrap();
        let properties = change.properties();
        for (name, body) in declared["properties"].as_object().unwrap() {
            assert!(body["required"] != true || properties[name].is_string(), "{name} is missing");
        }
        assert_eq!(properties["actor_ref"], "unknown");
        assert_eq!(properties["name"], "A change");
    }
}
