// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! A question nobody can act on any more, because its resource was deleted, does not stay open.

use super::*;

agent_tests! {
    a_question_about_a_deleted_resource_is_withdrawn(lab) {
        for vm in ["vm-1", "vm-2", "vm-3"] {
            lab.resource(vm).await;
            let payload = json!({"resource_ref": vm, "direction": "up", "severity": "medium"});
            lab.publish(NewEvent::new(topic::CAPACITY_GRADUATION, vm, vm, payload).ordered_by(vm)).await;
            lab.settle().await;
        }
        assert_eq!(lab.questions().await.len(), 3);
        lab.db.query("INSERT INTO ontology_object_type (name, version, key_field, properties) \
            VALUES ('Change', '1', 'id', '{}') ON CONFLICT DO NOTHING").await;
        // Azure reported the deletion of vm-1. Only the inventory misses vm-2, which proves nothing.
        lab.db.query("DELETE FROM ontology_resource WHERE id IN ('vm-1', 'vm-2')").await;
        for vm in ["vm-1", "vm-3"] {
            lab.db.query(&format!("INSERT INTO ontology_resource (id, object_type, properties) VALUES ('change-{vm}', 'Change', \
                jsonb_build_object('type', 'arm.resourcechange.delete', 'target_resource_id', '{vm}', 'effective_at', \
                  to_char(clock_timestamp() AT TIME ZONE 'UTC' + interval '1 second', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')))")).await;
        }
        lab.db.query("UPDATE agent_runtime SET next_tick_at = clock_timestamp() WHERE agent = 'Thor'").await;
        lab.settle().await;
        assert_eq!(lab.run_state("vm-1").await, "superseded");
        assert_eq!(lab.db.scalar("SELECT value->>'reason' FROM agent_state WHERE agent = 'Thor' \
            AND value->>'resource_ref' = 'vm-1' AND key LIKE 'run:%'").await, "the_resource_was_deleted");
        assert_eq!(lab.run_state("vm-2").await, "awaiting_approval");
        assert_eq!(lab.run_state("vm-3").await, "awaiting_approval", "it exists again");
        assert_eq!(lab.questions().await.len(), 2);
    }
}
