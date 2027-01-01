// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! A change, its approval and its observed effect are objects of the ontology with links.

use super::*;
use crate::ontology_writes_pg_tests::WRONG_ENDS;

impl Lab {
    async fn objects(&self, kind: &str, fields: &str) -> Vec<Vec<String>> {
        self.db.query(&format!("SELECT {fields} FROM ontology_resource WHERE object_type = '{kind}' ORDER BY id")).await
    }

    /// Lets Muninn copy the records now.
    async fn copied(&self) {
        self.db.query("DELETE FROM agent_state WHERE agent = 'Muninn' AND key = 'run_records'").await;
        self.settle().await;
        assert_eq!(self.db.scalar("SELECT count(*) FROM agent_state \
            WHERE agent = 'Muninn' AND key = 'run_records'").await, "1", "the copy worked");
    }
}

/// Properties that the stored type requires and an object of it lacks.
const LACKING: &str = "SELECT r.id || ' ' || p.key FROM ontology_resource r \
    JOIN ontology_object_type t ON t.name = r.object_type, jsonb_each(t.properties) p \
    WHERE r.object_type IN ('ActionRun', 'Approval', 'ObservedOutcome') \
      AND p.value->>'required' = 'true' AND NOT r.properties ? p.key";

agent_tests! {
    a_change_its_approval_and_its_effect_become_linked_objects(lab) {
        crate::catalog_sync::synchronize(&crate::catalog_materializer::resolve_repo_root(), &lab.db.cfg, false)
            .await.expect("declarations");
        lab.enforce().await;
        lab.resource("vm-1").await;
        let finding = lab.finding("vm-1", "high").await;
        lab.settle().await;
        lab.copied().await;
        assert_eq!(lab.objects("ActionRun", "properties->>'status'").await, [["awaiting_approval"]]);
        assert_eq!(lab.objects("Approval", "properties->>'status', properties ? 'decided_at'").await, [["pending", "f"]]);

        lab.decide_all("approve").await;
        lab.resolve(&finding, "vm-1").await;
        lab.settle().await;
        lab.copied().await;
        assert_eq!(lab.run_state("vm-1").await, "succeeded");
        assert_eq!(lab.objects("ActionRun", "properties->>'status', properties->>'target_ref', \
            properties->>'action_type_version' ~ '^[0-9.]+$', properties->>'ended_at' >= (properties->>'started_at')").await,
            [["succeeded", "vm-1", "t", "t"]]);
        assert_eq!(lab.objects("Approval", "properties->>'status', properties->>'approver_id' <> '', \
            properties->>'no_self_approval', properties->>'quorum'").await, [["approved", "t", "true", "1"]]);
        assert_eq!(lab.objects("ObservedOutcome", "properties->>'verification', properties->>'scorable'").await,
            [["verified", "true"]]);
        assert_eq!(lab.db.scalar("SELECT string_agg(l.link_type || ' ' || b.object_type, ', ' ORDER BY l.link_type) \
            FROM ontology_link l JOIN ontology_resource a ON a.id = l.from_id JOIN ontology_resource b ON b.id = l.to_id \
            WHERE a.object_type IN ('ActionRun', 'Approval')").await,
            "action_run_of_type ActionType, action_run_targets_resource Resource, \
             approval_decides_action_run ActionRun, resulted_in ObservedOutcome");
        assert_eq!(lab.db.scalar(WRONG_ENDS).await, "0");
        assert_eq!(lab.db.query(LACKING).await, Vec::<Vec<String>>::new());

        // The records stay when the event log no longer has them, and a second copy changes nothing.
        let before = lab.objects("ActionRun", "properties::text, revision").await;
        lab.copied().await;
        assert_eq!(lab.objects("ActionRun", "properties::text, revision").await, before);
    }

    an_object_that_does_not_fit_its_type_is_reported_and_stays(lab) {
        crate::catalog_sync::synchronize(&crate::catalog_materializer::resolve_repo_root(), &lab.db.cfg, false)
            .await.expect("declarations");
        lab.db.query("INSERT INTO ontology_resource (id, object_type, properties) VALUES \
            ('good', 'Resource', '{\"id\": \"good\", \"type\": \"disk\"}'), \
            ('bad', 'Resource', '{\"id\": \"bad\", \"location\": 7}'), ('type-1', 'ResourceType', '{}'); \
            INSERT INTO ontology_link (link_type, from_id, to_id) VALUES ('action_run_of_type', 'good', 'bad'); \
            DELETE FROM agent_state WHERE key = 'object_checks'").await;
        lab.settle().await;
        let found = lab.db.query(&format!("SELECT value->'objects'->0->>'type', value->'objects'->0->>'objects', \
            value->'objects'->0->>'missing', value->'objects'->0->>'wrong_kind', value->'links'->0->>'type' \
            FROM state_kv WHERE key = '{}'", agents::object_checks::RESULT_KEY)).await;
        assert_eq!(found, [["Resource", "1", "[\"type\"]", "[\"location\"]", "action_run_of_type"]]);
        assert_eq!(lab.db.scalar("SELECT count(*) FROM ontology_resource WHERE id = 'bad'").await, "1");
    }

    a_proposal_that_nobody_was_asked_about_is_no_run(lab) {
        crate::catalog_sync::synchronize(&crate::catalog_materializer::resolve_repo_root(), &lab.db.cfg, false)
            .await.expect("declarations");
        for n in 0..30 {
            lab.finding(&format!("vm-{n}"), "low").await;
        }
        lab.settle().await;
        lab.copied().await;
        assert_eq!(lab.objects("Approval", "id").await.len(), 20);
        assert_eq!(lab.objects("ActionRun", "id").await.len(), 20);
    }
}
