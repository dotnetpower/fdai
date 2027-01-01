// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! A question nobody can act on any more, because its resource was deleted, does not stay open.

use super::*;

const A: &str = "scope-1/providers/microsoft.compute/virtualmachinescalesets/vm-1";
const B: &str = "scope-1/providers/microsoft.compute/virtualmachinescalesets/vm-2";
const C: &str = "scope-1/providers/microsoft.compute/virtualmachinescalesets/vm-3";

agent_tests! {
    a_question_about_a_deleted_resource_is_withdrawn(lab) {
        for vm in [A, B, C] {
            lab.resource(vm).await;
            let payload = json!({"resource_ref": vm, "direction": "up", "severity": "medium"});
            lab.publish(NewEvent::new(topic::CAPACITY_GRADUATION, vm, vm, payload).ordered_by(vm)).await;
            lab.settle().await;
        }
        assert_eq!(lab.questions().await.len(), 3);
        lab.db.query("INSERT INTO ontology_object_type (name, version, key_field, properties) \
            VALUES ('Change', '1', 'id', '{}') ON CONFLICT DO NOTHING").await;
        // Azure reported the deletion of vm-1. Only the inventory misses vm-2, which proves nothing.
        lab.db.query(&format!("DELETE FROM ontology_resource WHERE id IN ('{A}', '{B}')")).await;
        for vm in [A, C] {
            lab.db.query(&format!("INSERT INTO ontology_resource (id, object_type, properties) VALUES ('change-{vm}', 'Change', \
                jsonb_build_object('type', 'arm.resourcechange.delete', 'target_resource_id', '{vm}', 'effective_at', \
                  to_char(clock_timestamp() AT TIME ZONE 'UTC' + interval '1 second', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')))")).await;
        }
        lab.db.query("UPDATE agent_runtime SET next_tick_at = clock_timestamp() WHERE agent = 'Thor'").await;
        lab.settle().await;
        assert_eq!(lab.run_state(A).await, "superseded");
        assert_eq!(lab.db.scalar(&format!("SELECT value->>'reason' FROM agent_state WHERE agent = 'Thor' \
            AND value->>'resource_ref' = '{A}' AND key LIKE 'run:%'")).await, "the_resource_was_deleted");
        assert_eq!(lab.run_state(B).await, "awaiting_approval");
        assert_eq!(lab.run_state(C).await, "awaiting_approval", "it exists again");
        assert_eq!(lab.questions().await.len(), 2);
    }
}
