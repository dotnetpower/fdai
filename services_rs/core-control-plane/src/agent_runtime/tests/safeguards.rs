// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What must be known before a change starts, what stops it, and what its end proves.

use super::*;
use fdai_agents::safeguard::VALUE_CHANGED;
use fdai_contracts::digest::{canonical_json_string, sha256_prefixed_hex};
use fdai_http_runtime::serde_json::from_str;

const DRILL: &str = "tool.run-chaos-experiment";
const GROUP: &str = "scope-1/resource-group/rg/providers";

// The scope is the hash of the subscription.
const CLUSTER: &str =
    "scope-7ac1b8d7010bb6cd/resource-group/rg/providers/microsoft.containerservice/managedclusters/aks-1";
const APP_IN_CLUSTER: &str = "scope-7ac1b8d7010bb6cd/resource-group/rg/providers/microsoft.containerservice/\
    managedclusters/aks-1/namespaces/shop/deployments/web";

/// Shows the same app for every question, or nothing when the cluster cannot be read.
#[derive(Default)]
pub(super) struct FakeClusters(Mutex<Option<Value>>);

impl Clusters for Arc<FakeClusters> {
    fn app<'a>(&'a self, cluster: &'a str, path: &'a str) -> AppAnswer<'a> {
        assert_eq!(cluster, "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg/\
            providers/microsoft.containerservice/managedclusters/aks-1");
        assert_eq!(path, "/apis/apps/v1/namespaces/shop/deployments/web");
        let shown = self.0.lock().expect("app").clone();
        Box::pin(async { shown.ok_or_else(|| String::from("cluster_not_reachable")) })
    }
}

impl Lab {
    /// What the cluster shows of the app from now on.
    fn app_shows(&self, copies: i64, restarted_for: &str) {
        *self.apps.0.lock().expect("app") = Some(json!({"spec": {"replicas": copies, "template":
            {"metadata": {"annotations": {"fdai.io/restarted-for-request-at": restarted_for}}}},
            "status": {"replicas": copies, "updatedReplicas": copies, "availableReplicas": copies}}));
    }

    /// The inventory row of the cluster.
    async fn cluster(&self, tags: Value) {
        self.vm(CLUSTER, "", json!({"tags": tags,
            "subscriptionId": "00000000-0000-0000-0000-000000000001"})).await;
    }

    /// A change of the app that a person asked for and another person approved.
    async fn ask_and_approve(&self, id: &str, action: &str, parameters: Value) {
        self.setting(&format!("hil_park:{id}"), &json!({
            "approval_id": id, "status": "pending", "submitter_oid": "person-9", "correlation_id": id,
            "action_type": action, "severity": "medium", "parked_at": "2026-12-29T05:00:00Z",
            "action": {"target_resource_ref": APP_IN_CLUSTER, "parameters": parameters},
            "approval_context": {"origin": "incident-action-launchpad", "reason": "asked"},
        })).await;
        self.settle().await;
        self.decide(id, "person-1", "approve").await;
        self.settle().await;
    }

    /// Changes what the catalog declares for an action type.
    async fn declare(&self, action: &str, field: &str, value: Value) {
        let key = crate::catalog_materializer::ACTION_TYPE_LIST_KEY;
        let sql = format!("SELECT value::text FROM state_kv WHERE key = '{key}'");
        let mut catalog: Value = from_str(&self.db.scalar(&sql).await).expect("catalog");
        let entries = catalog["action_types"].as_array_mut().expect("entries");
        let entry = entries.iter_mut().find(|entry| entry["name"] == action).expect("entry");
        entry[field] = value;
        if entry[field].is_null() {
            entry.as_object_mut().expect("entry").remove(field);
        }
        self.setting(key, &catalog).await;
    }

    async fn enforced(&self, action: &str) {
        self.setting(&agents::forseti::mode_key(action), &json!({"mode": "enforce"})).await;
    }

    /// The newest version of the run of this resource.
    async fn run(&self, resource: &str) -> Value {
        let sql = format!("SELECT payload::text FROM agent_event WHERE topic = 'object.action-run' \
            AND payload->>'resource_ref' = '{resource}' ORDER BY seq DESC LIMIT 1");
        from_str(&self.db.scalar(&sql).await).expect("run")
    }

    /// Forbids changes inside `scope` for the next hour.
    async fn freeze(&self, id: &str, scope: &str) {
        self.db.query(&format!("INSERT INTO change_window (window_id, window_kind, title, \
            scope_pattern, start_utc, end_utc) VALUES ('{id}', 'freeze', 'Year end', '{scope}', \
            now() - interval '1 hour', now() + interval '1 hour')")).await;
    }

    async fn work(&self, id: &str, state: &str, target: &str) {
        self.db.query(&format!("INSERT INTO change_request (change_id, change_model, state, risk_tier, \
            target_scope, summary, requested_by, planned_start_utc, planned_end_utc, rollback_ref, \
            idempotency_key, evidence_digest) VALUES ('{id}', 'normal', '{state}', 'A2', '{target}', \
            'New disk', 'person-9', now() - interval '1 hour', now() + interval '1 hour', 'restore', \
            '{id}', 'd') ON CONFLICT (change_id) DO UPDATE SET state = EXCLUDED.state")).await;
    }

    async fn decide_as(&self, person: &str, role: &str) {
        let id = self.questions().await.remove(0).remove(0);
        let key = format!("console_v1:operations:hil_decision:{id}");
        self.setting(&key, &json!({"decision": "approve", "reason": "checked", "actor": person,
            "actor_name": format!("{person}@example.com"), "actor_role": role})).await;
        self.settle().await;
    }

    async fn depends(&self, from: &str, on: &str) {
        self.resource(from).await;
        self.db.query("INSERT INTO ontology_object_type (name, version, key_field, properties) \
            VALUES ('Resource', '1', 'id', '{}') ON CONFLICT DO NOTHING").await;
        self.db.query("INSERT INTO ontology_link_type (name, version, from_type, to_type, \
            cardinality) VALUES ('depends_on', '1', 'Resource', 'Resource', 'many_to_many') \
            ON CONFLICT DO NOTHING").await;
        self.db.query(&format!("INSERT INTO ontology_link (link_type, from_id, to_id) \
            VALUES ('depends_on', '{from}', '{on}')")).await;
    }

    /// An approved drill that runs now.
    async fn running_drill(&self) {
        self.enforced(DRILL).await;
        let row = |count: i64| json!({"tags": {"fdai-drill": "allowed"}, "sku": {"capacity": count}});
        self.vm(SCALE_SET, "", row(3)).await;
        self.db.query("UPDATE agent_state SET value = '{\"at_s\": 1}' \
            WHERE agent = 'Loki' AND key = 'drill'").await;
        self.answer(200, json!({"execution_id": "exec-1", "provider_effect_applied": true,
            "value_before": 3, "value_after": 2}));
        self.settle().await;
        self.decide_all("approve").await;
        assert_eq!(self.run_state(SCALE_SET).await, "executed");
        self.vm(SCALE_SET, "", row(2)).await;
    }
}

agent_tests! {
    a_small_rise_of_a_cost_is_a_record_until_an_owner_lowers_the_minimum(lab) {
        let rise = |service: &str| {
            let values = [vec![0.0; 20], vec![7.0]].concat();
            NewEvent::new(topic::EVENT, service, service, json!({"kind": "sample.cost",
                "scope": "sub-1", "resource_ref": "sub-1", "service": service, "currency": "USD",
                "day": "2026-12-20", "values": values, "scope_amount": 40.0}))
        };
        lab.publish(rise("default minimum")).await;
        lab.settle().await;
        assert_eq!(lab.count(topic::COST_ANOMALY, "payload->>'severity' = 'low' \
            AND payload->>'below_alert_min' = 'true' AND payload->'alert_min' = '10' \
            AND payload->>'reason' LIKE '%Below the alert minimum of 10 USD a day'").await, 1);
        lab.setting("settings:runtime:v1", &json!({"revision": 1, "changes": {"cost_alert_min": 5}})).await;
        lab.publish(rise("lower minimum")).await;
        lab.settle().await;
        assert_eq!(lab.count(topic::COST_ANOMALY, "payload->>'severity' = 'high' \
            AND payload->>'below_alert_min' = 'false' AND payload->>'service' = 'lower minimum'").await, 1);
    }

    a_change_waits_until_somebody_has_seen_its_kind_of_undo_work(lab) {
        lab.enforced(ACTION).await;
        lab.finding("vm-1", "medium").await;
        lab.settle().await;
        let run = lab.run("vm-1").await;
        assert_eq!((&run["state"], &run["hold_reason"]), (&json!("held"), &json!("undo_not_tested")));
        assert_eq!(lab.executor.called("/dry-run"), 0);
        assert_eq!(lab.questions().await.len(), 0, "nobody is asked about a change that cannot start");
        assert_eq!(lab.count(topic::CHAOS_EXPERIMENT, "true").await, 0, "no owner allows a test");

        // The owner releases a resource, so Loki proposes the test there. A person approves it.
        let row = |tags: Value| json!({"tags": tags});
        lab.vm(VM, "running", row(json!({"fdai-drill": "allowed"}))).await;
        let day = lab.db.scalar("SELECT 'day-' || floor(extract(epoch FROM now()) / 86400)").await;
        lab.answer(200, json!({"execution_id": "exec-1", "provider_effect_applied": true,
            "value_before": null, "value_after": day}));
        lab.settle().await;
        let trigger = "payload->>'trigger' = 'undo_not_tested'";
        assert_eq!(lab.count(topic::CHAOS_EXPERIMENT, trigger).await, 1);
        assert_eq!(lab.run_state(VM).await, "awaiting_approval");
        let summary = lab.db.scalar("SELECT value->'approval_context'->>'summary' FROM state_kv \
            WHERE key LIKE 'hil_park:%'").await;
        assert!(summary.contains("Nobody has seen the undo of this kind"), "{summary}");
        lab.decide_all("approve").await;
        let request = lab.run(VM).await["request"].clone();
        assert_eq!((&request["rehearsal"], &request["rollback_tested"]), (&json!(true), &json!(false)));
        let accepted = "payload->>'accepts_untested_undo' = 'true' AND payload->>'decision' = 'approved'";
        assert_eq!(lab.count(topic::APPROVAL, accepted).await, 1);

        // The inventory shows the change, and after the undo the earlier value again. The observer
        // reads the resource at once in both cases, and not only with the hourly refresh.
        let read_at_once = || crate::azure_inventory_observer::setting_reads::changed_resources(
            Some(&lab.db.dsn));
        assert!(read_at_once().await.contains(VM), "the change is not confirmed yet");
        lab.vm(VM, "running", row(json!({"fdai-drill": "allowed",
            fdai_agents::change::REHEARSAL_TAG: day}))).await;
        lab.settle().await;
        assert_eq!(lab.run_state(VM).await, "succeeded");
        assert!(read_at_once().await.contains(VM), "the undo is not confirmed yet");
        assert_eq!(lab.run_state("vm-1").await, "held", "an executor's word is not enough");
        lab.vm(VM, "running", row(json!({"fdai-drill": "allowed"}))).await;
        lab.observed(-60).await;
        lab.settle().await;
        let seen = "payload->>'outcome' = 'undo_verified' AND payload->>'undo_kind' = 'tag'";
        assert_eq!(lab.count(topic::RECOVERY_EFFECT_OBSERVATION, seen).await, 1);
        assert!(!read_at_once().await.contains(VM), "nobody waits any more");
        assert_eq!(lab.run_state("vm-1").await, "awaiting_approval");
        assert_eq!(lab.count(topic::CHAOS_EXPERIMENT, trigger).await, 1, "one test is enough");
        lab.decide_all("approve").await;
        assert_eq!(lab.run("vm-1").await["request"]["rollback_tested"], true);
    }

    a_setting_that_azure_never_takes_back_says_so_and_needs_no_test_of_its_undo(lab) {
        const TLS: &str = "remediate.set-tls-policy";
        let account = format!("{GROUP}/microsoft.storage/storageaccounts/st");
        // The catalog entry of a change that has an undo, under the name of this action.
        lab.declare(fdai_agents::diagnostics::ENABLE, "name", json!(TLS)).await;
        lab.enforced(TLS).await;
        lab.vm(&account, "", json!({})).await;
        let mut client = PgWireClient::connect(&lab.db.cfg).await.expect("connect");
        for (rule, parameters) in [("r.tls", json!({"min_tls_version": "TLS1_2"})), ("r.https", json!({"https_only": true}))] {
            let change = json!({"change": "opened", "finding_id": rule, "rule_id": rule, "action_type": TLS,
                "category": "security", "severity": "medium", "resource_ref": account, "resource_name": "st",
                "resource_type": "object-storage", "reason": "old", "parameters": parameters});
            remember_findings(&mut client, &[change]).await.expect("remember");
        }
        client.terminate().await.expect("close");
        lab.settle().await;
        let verdict = |rule: &str, contract: &str| format!("payload->>'rule_id' = '{rule}' AND payload->>'rollback_contract' = '{contract}' AND payload->>'route' = 'hil'");
        assert_eq!(lab.count(topic::VERDICT, &verdict("r.tls", "state_forward_only")).await, 1);
        assert_eq!(lab.count(topic::VERDICT, &verdict("r.https", "snapshot_restore")).await, 1);
        let held = |rule: &str| format!("payload->>'rule_id' = '{rule}' AND payload->>'hold_reason' = 'undo_not_tested'");
        assert_eq!(lab.count(topic::ACTION_RUN, &held("r.tls")).await, 0);
    }

    people_read_why_an_undo_failed(lab) {
        lab.enforce().await;
        *lab.executor.rollback.lock().expect("rollback") =
            Some((409, json!({"error": "restore_failed", "message": "azure_400:InvalidRequestPropertyValue"})));
        lab.finding("vm-1", "high").await;
        lab.settle().await;
        lab.decide_all("approve").await;
        let mut later = lab;
        later.runtime.clock_offset_s = 3600;
        later.observed(-3600).await;
        later.settle().await;
        let run = later.run("vm-1").await;
        assert_eq!((&run["state"], &run["reason"]), (&json!("rollback_failed"), &json!("rollback_refused:azure_400:InvalidRequestPropertyValue")));
    }

    a_test_of_an_undo_that_a_missing_role_stopped_comes_again_within_hours(lab) {
        lab.enforced(ACTION).await;
        lab.vm(VM, "running", json!({"tags": {"fdai-drill": "allowed"}})).await;
        let refusal = "azure_403:AuthorizationFailed:Microsoft.Resources/tags/write:Tag Contributor";
        lab.answer(200, json!({"execution_id": "exec-1"}));
        lab.finding("vm-1", "medium").await;
        lab.settle().await;
        let tests = "payload->>'trigger' = 'undo_not_tested'";
        assert_eq!(lab.count(topic::CHAOS_EXPERIMENT, tests).await, 1);
        lab.answer(403, json!({"error": "provider_refused", "message": refusal}));
        lab.decide_all("approve").await;
        let run = lab.run(VM).await;
        assert_eq!((&run["state"], &run["reason"]), (&json!("failed"), &json!(format!("executor_refused:{refusal}"))));
        lab.tick_all().await;
        lab.settle().await;
        assert_eq!(lab.count(topic::CHAOS_EXPERIMENT, tests).await, 1, "not with every tick");
        assert_eq!(lab.questions().await.len(), 0);

        // An hour later somebody has given the role.
        lab.db.query("UPDATE agent_state SET value = value || jsonb_build_object('proposed_s', (value->>'proposed_s')::bigint - 3601) \
            WHERE agent = 'Loki' AND key = 'wanted:tag'").await;
        lab.answer(200, json!({"execution_id": "exec-1"}));
        lab.tick_all().await;
        lab.settle().await;
        assert_eq!(lab.count(topic::CHAOS_EXPERIMENT, tests).await, 2);
        assert_eq!(lab.run_state(VM).await, "awaiting_approval");
    }

    an_earlier_version_is_tested_on_its_own_app_and_a_sure_refusal_does_not_wait(lab) {
        const ROLLBACK: &str = "ops.rollback-container-app";
        const DELETE: &str = "remediate.remove-orphan-resource";
        let app = format!("{GROUP}/microsoft.app/containerapps/web");
        let disk = format!("{GROUP}/microsoft.compute/disks/disk-1");
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let (shipped, _) = crate::catalog_materializer::build_action_types(&root);
        lab.setting(crate::catalog_materializer::ACTION_TYPE_LIST_KEY, &shipped).await;
        lab.enforced(ROLLBACK).await;
        lab.enforced(DELETE).await;
        const CLOSE: &str = "remediate.disable-public-access";
        let account = format!("{GROUP}/microsoft.storage/storageaccounts/store1");
        lab.enforced(CLOSE).await;
        let subscription = "00000000-0000-0000-0000-000000000001";
        // The inventory does not list the earlier revisions. Only the executor reads them.
        for (id, row) in [
            (&app, json!({"subscriptionId": subscription, "tags": {"fdai-drill": "allowed"}, "properties": {
                "configuration": {"activeRevisionsMode": "Single"}, "latestReadyRevisionName": "web--0000002",
                "latestRevisionName": "web--0000002"}})),
            (&disk, json!({"subscriptionId": subscription, "managedBy": "/vm-1", "properties": {"diskState": "Attached"}})),
            (&account, json!({"subscriptionId": subscription, "properties": {"allowBlobPublicAccess": false}})),
        ] {
            lab.db.query(&format!("INSERT INTO ontology_resource (id, object_type, properties) VALUES ({}, 'Resource', {}::jsonb)",
                pg_quote_literal(id), store::json_literal(&json!({"properties": row})))).await;
        }
        for (id, action, resource, parameters) in
            [("ask-1", ROLLBACK, &app, json!({"revision": "web--0000001"})), ("ask-2", DELETE, &disk, json!({})),
                ("ask-3", CLOSE, &account, json!({}))]
        {
            lab.setting(&format!("hil_park:{id}"), &json!({
                "approval_id": id, "status": "pending", "submitter_oid": "person-9", "correlation_id": id,
                "action_type": action, "severity": "medium", "parked_at": "2026-12-29T05:00:00Z",
                "action": {"target_resource_ref": resource, "parameters": parameters},
                "approval_context": {"origin": "incident-action-launchpad", "reason": "asked"},
            })).await;
        }
        // While somebody else's change runs there, what the disk shows decides nothing.
        let lock = format!("agent = 'Thor' AND key = 'lock:{disk}'");
        lab.db.query(&format!("INSERT INTO agent_state (agent, key, value) VALUES ('Thor', 'lock:{disk}', '{{\"run_id\":\"other\"}}')")).await;
        lab.settle().await;
        assert_eq!(lab.run_state(&disk).await, "held");
        lab.db.query(&format!("DELETE FROM agent_state WHERE {lock}")).await;
        lab.db.query("UPDATE agent_state SET value = value - 'not_before_s' WHERE agent = 'Thor' AND key LIKE 'waiting:%'").await;
        lab.settle().await;
        lab.tick_all().await;
        lab.settle().await;
        assert_eq!(lab.count(topic::CHAOS_EXPERIMENT, &format!("payload->>'kind' = 'undo_rehearsal' \
            AND payload->>'resource_ref' = '{app}' AND payload->'parameters'->>'revision' = 'web--0000001'")).await, 1);
        let run = lab.run(&disk).await;
        assert_eq!((&run["state"], &run["reason"]), (&json!("failed"), &json!("dry_run_refused:the_disk_is_in_use")));
        let run = lab.run(&account).await;
        assert_eq!((&run["state"], &run["reason"]), (&json!("superseded"), &json!("the_resource_already_has_a_value")));
    }

    a_change_in_a_freeze_waits_for_an_administrator(lab) {
        lab.freeze("freeze-1", "vm-1/*").await;
        lab.freeze("freeze-elsewhere", "vm-2/*").await;
        lab.enforce().await;
        lab.answer(200, json!({"execution_id": "exec-1", "provider_effect_applied": true,
            "value_before": null, "value_after": "x"}));
        lab.finding("vm-1", "medium").await;
        lab.settle().await;
        lab.decide_as("person-1", "approver").await;
        assert_eq!(lab.run_state("vm-1").await, "awaiting_approval");
        assert_eq!(lab.executor.called("/execute"), 0);
        let note = lab.db.scalar("SELECT value->'approval_context'->>'note' FROM state_kv \
            WHERE key LIKE 'hil_park:%'").await;
        assert!(note.starts_with("A freeze period is active."), "{note}");

        lab.decide_as("person-2", "owner").await;
        assert_eq!(lab.executor.called("/execute"), 1, "one administrator is enough");
        let approval = lab.run("vm-1").await["safeguards"]["approval"].clone();
        assert_eq!(approval["accepted"]["administrator"], "person-2");
        assert_eq!(approval["during_freeze"].as_array().map(Vec::len), Some(1));
        assert_eq!(approval["during_freeze"][0]["window_id"], "freeze-1");
        let kept = lab.db.scalar("SELECT value->>'administrator_name' || ' ' || \
            (value->'during_freeze'->0->>'window_id') FROM state_kv WHERE key LIKE 'hil_park:%'").await;
        assert_eq!(kept, "person-2@example.com freeze-1");
    }

    a_freeze_that_began_after_the_approval_asks_an_administrator(lab) {
        lab.enforce().await;
        lab.finding("vm-1", "medium").await;
        lab.settle().await;
        // The emergency stop holds the approved change until the freeze is there.
        lab.setting(agents::thor::KILL_SWITCH_KEY, &json!({"stopped": true})).await;
        lab.decide_as("person-1", "approver").await;
        assert_eq!(lab.run_state("vm-1").await, "held");
        lab.freeze("freeze-1", "*").await;
        lab.setting(agents::thor::KILL_SWITCH_KEY, &json!({"stopped": false})).await;
        lab.db.query("UPDATE agent_state SET updated_at = now() - interval '1 hour' \
            WHERE key LIKE 'waiting:%'").await;
        lab.settle().await;
        assert_eq!(lab.run_state("vm-1").await, "awaiting_approval");
        assert_eq!(lab.executor.called("/execute"), 0);
        let summary = lab.db.scalar("SELECT value->'approval_context'->>'summary' FROM state_kv \
            WHERE key LIKE 'hil_park:%' AND value->>'status' = 'pending'").await;
        assert!(summary.contains("a freeze period began after the last approval"), "{summary}");
        lab.decide_as("person-1", "owner").await;
        assert_eq!(lab.executor.called("/execute"), 1);
    }

    a_change_waits_while_somebody_works_on_the_resource(lab) {
        lab.work("chg-2", "implementing", "vm-2").await;
        lab.enforce().await;
        lab.finding("vm-1", "medium").await;
        lab.settle().await;
        // The emergency stop holds the approved change until somebody starts to work.
        lab.setting(agents::thor::KILL_SWITCH_KEY, &json!({"stopped": true})).await;
        lab.decide_as("person-1", "approver").await;
        assert_eq!(lab.run_state("vm-1").await, "held", "work on another server holds nothing");
        lab.work("chg-1", "implementing", "VM-1").await;
        lab.setting(agents::thor::KILL_SWITCH_KEY, &json!({"stopped": false})).await;
        lab.db.query("UPDATE agent_state SET updated_at = now() - interval '1 hour' \
            WHERE key LIKE 'waiting:%'").await;
        lab.settle().await;
        assert_eq!(lab.run_state("vm-1").await, "awaiting_approval");
        let summary = lab.db.scalar("SELECT value->'approval_context'->>'summary' FROM state_kv \
            WHERE key LIKE 'hil_park:%' AND value->>'status' = 'pending'").await;
        assert!(summary.contains("somebody began to work on this resource"), "{summary}");
        lab.decide_as("person-1", "approver").await;
        assert_eq!(lab.executor.called("/execute"), 0);
        let note = lab.db.scalar("SELECT value->'approval_context'->>'note' FROM state_kv \
            WHERE key LIKE 'hil_park:%' AND value->>'status' = 'pending'").await;
        assert!(note.starts_with("Somebody works on this resource."), "{note}");
        // When the work is over, the approval of any approver is enough again.
        lab.work("chg-1", "closed", "vm-1").await;
        lab.decide_as("person-2", "approver").await;
        assert_eq!(lab.executor.called("/execute"), 1);
    }

    a_freeze_does_not_stop_a_practice_question(lab) {
        lab.freeze("freeze-1", "*").await;
        lab.finding("vm-1", "medium").await;
        lab.settle().await;
        lab.decide_as("person-1", "approver").await;
        assert_eq!(lab.count(topic::APPROVAL, "payload->>'decision' = 'approved'").await, 1);
    }

    a_run_that_waits_for_a_rehearsal_does_not_block_its_resource(lab) {
        lab.enforce().await;
        lab.finding("vm-1", "medium").await;
        lab.settle().await;
        assert_eq!(lab.run_state("vm-1").await, "awaiting_approval");
        // An undo of the same kind fails before the person answers.
        lab.db.query("DELETE FROM agent_state WHERE agent = 'Thor' AND key LIKE 'undo:%'").await;
        lab.decide_all("approve").await;
        let run = lab.run("vm-1").await;
        assert_eq!((&run["state"], &run["hold_reason"]), (&json!("held"), &json!("undo_not_tested")));
        assert_eq!(lab.executor.called("/execute"), 0);
        assert_eq!(lab.db.scalar("SELECT count(*) FROM agent_state WHERE key LIKE 'lock:%'").await, "0");
    }

    what_heimdall_saw_of_an_undo_is_kept_as_long_as_it_is_evidence(lab) {
        for (id, payload) in [("undo-worked", json!({"undo_kind": "tag", "outcome": "undo_verified"})),
            ("undo-failed", json!({"undo_kind": "tag", "outcome": "undo_not_observed"})),
            ("other", json!({"outcome": "verified"}))] {
            lab.db.query(&format!("INSERT INTO agent_event (topic, publisher, correlation_id, \
                idempotency_key, ordering_key, payload, emitted_at) VALUES \
                ('object.recovery-effect-observation', 'Heimdall', '{id}', '{id}', 'x', '{payload}', \
                 now() - interval '40 days')")).await;
        }
        let mut client = PgWireClient::connect(&lab.db.cfg).await.expect("connection");
        store::delete_expired(&mut client).await.expect("deleted");
        let kept = "SELECT string_agg(idempotency_key, ',' ORDER BY seq) FROM agent_event \
            WHERE emitted_at < now() - interval '39 days'";
        assert_eq!(lab.db.scalar(kept).await, "undo-worked,undo-failed");
    }

    copies_of_audited_and_inventory_events_leave_after_a_week(lab) {
        for (topic, kind) in [("object.audit-entry", "receipt"), ("object.change", "change.delta"),
            ("object.change", "change.anomaly"), ("object.verdict", "resource_verdict")] {
            for days in [6, 8] {
                lab.db.query(&format!("INSERT INTO agent_event (topic, publisher, correlation_id, \
                    idempotency_key, ordering_key, payload, emitted_at) VALUES ('{topic}', 'Saga', 'c', \
                    '{kind}-{days}', 'x', '{}', now() - interval '{days} days')", json!({"kind": kind}))).await;
            }
        }
        let mut client = PgWireClient::connect(&lab.db.cfg).await.expect("connection");
        // An update must not shorten the time of what an installation already holds.
        store::delete_expired(&mut client).await.expect("deleted");
        assert_eq!(lab.db.scalar("SELECT count(*) FROM agent_event WHERE correlation_id = 'c'").await, "8");
        lab.db.query("UPDATE agent_state SET value = to_jsonb(now() - interval '9 days') \
            WHERE key = 'short_copies_since'").await;
        store::delete_expired(&mut client).await.expect("deleted");
        let kept = "SELECT string_agg(idempotency_key, ',' ORDER BY seq) FROM agent_event WHERE correlation_id = 'c'";
        assert_eq!(lab.db.scalar(kept).await,
            "receipt-6,change.delta-6,change.anomaly-6,change.anomaly-8,resource_verdict-6,resource_verdict-8");
    }

    an_undo_that_nobody_can_see_proves_nothing(lab) {
        let run = |id: &str, seen: bool| json!({"run_id": id, "resource_ref": VM, "action_type": ACTION,
            "state": "rolled_back", "changed_value_seen": seen, "value_before": null,
            "parameters": {"tag_name": "owner", "tag_value": "team"},
            "rollback_answer": {"status": 200, "body": {"status": "rolled_back"}}});
        // The first change never showed up, so the inventory without the tag says nothing.
        lab.vm(VM, "running", json!({"tags": {}})).await;
        lab.observed(60).await;
        for (id, seen) in [("run-unseen", false), ("run-seen", true)] {
            let event = NewEvent::new(topic::ACTION_RUN, id, format!("run:{id}:1"), run(id, seen));
            lab.publish(event.ordered_by(VM)).await;
        }
        lab.settle().await;
        assert_eq!(lab.count(topic::RECOVERY_EFFECT_OBSERVATION, "true").await, 0,
            "the inventory is older than the undo");
        let mut later = lab;
        later.runtime.clock_offset_s = 3 * 3600;
        later.vm(VM, "running", json!({"tags": {"owner": "team"}})).await;
        later.observed(-3 * 3600).await;
        later.settle().await;
        let missed = "payload->>'outcome' = 'undo_not_observed' AND payload->>'run_id' = 'run-seen'";
        assert_eq!(later.count(topic::RECOVERY_EFFECT_OBSERVATION, missed).await, 1);
        assert_eq!(later.count(topic::RECOVERY_EFFECT_OBSERVATION, "true").await, 1);
    }

    a_question_waits_while_another_change_works_on_the_resource(lab) {
        lab.enforce().await;
        lab.db.query("INSERT INTO agent_state (agent, key, value) VALUES ('Thor', 'lock:vm-1', '{\"run_id\":\"other\"}')").await;
        lab.finding("vm-1", "medium").await;
        lab.settle().await;
        let run = lab.run("vm-1").await;
        assert_eq!((&run["state"], &run["hold_reason"]), (&json!("held"), &json!("another_change_works_on_it")));
        assert_eq!(lab.executor.called("/dry-run"), 0);
        lab.db.query("DELETE FROM agent_state WHERE agent = 'Thor' AND key = 'lock:vm-1'").await;
        let mut later = lab;
        later.runtime.clock_offset_s = 60;
        later.tick_all().await;
        later.settle().await;
        assert_eq!(later.run_state("vm-1").await, "awaiting_approval");
    }

    a_new_gateway_counts_before_its_network_shows_it(lab) {
        const DEPLOY: &str = "ops.deploy-waf-gateway";
        let network = format!("{GROUP}/microsoft.network/virtualnetworks/vnet-1");
        let gateway = format!("{GROUP}/microsoft.network/applicationgateways/agw-fdai-waf-vnet-1");
        let parameters = fdai_agents::change::example_parameters(DEPLOY, &network);
        // Azure's list of networks knows the new subnet, and not yet the gateway in it.
        let row = |id: &str, shown: Value| format!("INSERT INTO ontology_resource (id, object_type, properties) \
            VALUES ({}, 'Resource', {}::jsonb)", pg_quote_literal(id), store::json_literal(&json!({"properties": {"properties": shown}})));
        lab.db.query(&row(&network, json!({"subnets": [
            {"name": "snet-fdai-waf", "properties": {"addressPrefix": "10.0.0.0/24"}}]}))).await;
        let run = json!({"run_id": "run-gateway", "resource_ref": network, "action_type": DEPLOY, "state": "executed",
            "parameters": parameters, "value_before": {"gateway": null},
            "value_after": {"gateway": {"subnet": "10.0.0.0/24", "attached": true}}});
        lab.publish(NewEvent::new(topic::ACTION_RUN, "waf", "run:run-gateway:1", run).ordered_by(&network)).await;
        lab.settle().await;
        let mut later = lab;
        later.runtime.clock_offset_s = 20 * 60;
        later.observed(-20 * 60).await;
        later.settle().await;
        assert_eq!(later.count(topic::RECOVERY_EFFECT_OBSERVATION, "true").await, 0);
        later.db.query(&row(&gateway, json!({"provisioningState": "Succeeded", "gatewayIPConfigurations": [
            {"id": "x", "properties": {"subnet": {"id": format!("{network}/subnets/snet-fdai-waf")}}}]}))).await;
        later.runtime.clock_offset_s = 25 * 60;
        later.settle().await;
        assert_eq!(later.count(topic::RECOVERY_EFFECT_OBSERVATION, "payload->>'outcome' = 'verified'").await, 1);
    }

    the_person_approves_what_the_dry_run_showed_and_nothing_else(lab) {
        lab.enforce().await;
        lab.finding("vm-1", "medium").await;
        lab.settle().await;
        assert_eq!(lab.executor.called("/dry-run"), 1, "before the question");
        let shown = lab.db.scalar("SELECT value->'action'->'expected_change'->>'value_after' \
            FROM state_kv WHERE key LIKE 'hil_park:%'").await;
        assert_eq!(shown, "unassigned");
        let stop = lab.db.scalar("SELECT value->'action'->'stop_condition'->>'summary' \
            FROM state_kv WHERE key LIKE 'hil_park:%'").await;
        assert!(stop.contains("3 provider errors in a row, no result after 300 seconds"), "{stop}");

        // Somebody sets another value while the question waits.
        let expected = json!({"would_change": true, "subject": "tag environment",
            "value_before": "test", "value_after": "unassigned"});
        *lab.executor.dry_run.lock().expect("dry run") = Some(json!({"passed": true,
            "simulated": true, "dry_run_id": "dry-2", "dry_run_digest": "digest",
            "expected_change": expected, "evidence_digest": "evidence-2"}));
        lab.decide_all("approve").await;
        let run = lab.run("vm-1").await;
        assert_eq!((&run["state"], &run["asks_again"]), (&json!("awaiting_approval"), &json!(VALUE_CHANGED)));
        assert_eq!(lab.executor.called("/execute"), 0);
        assert_eq!(lab.db.scalar("SELECT count(*) FROM agent_state WHERE key LIKE 'lock:%'").await, "0");
        let open = lab.questions().await;
        assert!(open.len() == 1 && open[0][0].ends_with("-1"), "a new question: {open:?}");
        let summary = lab.db.scalar(&format!("SELECT value->'approval_context'->>'summary' \
            FROM state_kv WHERE key = 'hil_park:{}'", open[0][0])).await;
        assert!(summary.contains("tag environment from test to unassigned"), "{summary}");
        assert!(summary.contains("asks again"), "{summary}");

        // The value changes once more, after Thor looked and before the executor writes.
        lab.answer(403, json!({"error": "provider_refused", "message": VALUE_CHANGED}));
        lab.decide_all("approve").await;
        assert_eq!(lab.run_state("vm-1").await, "awaiting_approval");
        lab.decide_all("approve").await;
        let run = lab.run("vm-1").await;
        assert_eq!((&run["state"], &run["ask_round"]), (&json!("executed"), &json!(2)));
        let approved = "payload->>'dry_run_evidence' = 'evidence-2' AND payload->>'decision' = 'approved'";
        assert_eq!(lab.count(topic::APPROVAL, approved).await, 2);
    }

    a_change_of_an_unmeasured_resource_works_but_is_not_called_healthy(lab) {
        const OTHER: &str = "scope-1/resource-group/rg/providers/microsoft.compute/virtualmachines/vm-2";
        let action = "ops.start-vm";
        lab.enforced(action).await;
        lab.undo_was_seen(action, VM).await;
        // The first machine never sent a metric, and Azure once reported a problem of it. The second
        // one stopped sending them.
        lab.metrics(OTHER, false).await;
        lab.db.query(&format!("INSERT INTO azure_telemetry_series (subscription_id, resource_id, \
            resource_type, metric_or_change_concept, valid_at, value) VALUES ('sub-1', '{VM}', \
            'compute.vm', 'resource_health_availability', now() - interval '1 hour', 50)")).await;
        for id in [VM, OTHER] {
            lab.vm(id, "running", json!({})).await;
            let run = json!({"run_id": id, "resource_ref": id, "action_type": action, "state": "executed",
                "correlation_id": id, "value_before": "deallocated", "value_after": "running",
                "execution_id": id, "rollback_contract": "snapshot_restore", "revision": 1});
            lab.db.query(&format!("INSERT INTO agent_state (agent, key, value) \
                VALUES ('Thor', 'run:{id}', '{run}')")).await;
            let event = NewEvent::new(topic::ACTION_RUN, id, format!("run:{id}:1"), run);
            lab.publish(event.ordered_by(id)).await;
        }
        lab.settle().await;
        let mut later = lab;
        later.runtime.clock_offset_s = 700;
        later.observed(-700).await;
        later.settle().await;
        let run = later.run(VM).await;
        assert_eq!((&run["state"], &run["effect"], &run["health"]),
            (&json!("unverified"), &json!("verified"), &json!("unknown")));
        assert_eq!(later.count(topic::ISSUE, "payload->>'title' LIKE '%health%is not known'").await, 1);
        assert_eq!(later.run_state(OTHER).await, "executed", "a metric can still arrive");
        later.runtime.clock_offset_s = 3000;
        later.observed(-3000).await;
        later.settle().await;
        assert_eq!(later.run(OTHER).await["health"], "unknown");
        assert_eq!(later.run_state(OTHER).await, "unverified");
        assert_eq!(later.count(topic::ACTION_RUN, "payload->>'state' = 'succeeded'").await, 0);
        assert_eq!(later.executor.called("/rollback"), 0, "an unknown health is no reason to undo");
    }

    the_graph_decides_how_many_resources_a_change_reaches(lab) {
        lab.enforce().await;
        for (from, on) in [("app-1", "vm-1"), ("app-2", "app-1")] {
            lab.resource(on).await;
            lab.depends(from, on).await;
        }
        let limit = |max: u64| json!({"computation": "graph_derived", "max_affected_resources": max,
            "traversal_depth": 2, "traversal_links": ["depends_on"]});
        lab.declare(ACTION, "blast_radius", limit(2)).await;
        lab.finding("vm-1", "medium").await;
        lab.settle().await;
        let run = lab.run("vm-1").await;
        assert_eq!((&run["state"], &run["reason"]),
            (&json!("failed"), &json!("safeguard_missing:blast_radius_exceeded:3_of_2")));
        assert_eq!(lab.executor.called("/dry-run"), 0);

        lab.declare(ACTION, "blast_radius", limit(3)).await;
        for (from, on) in [("vm-2-front", "vm-2"), ("app-3", "vm-2-front")] {
            lab.resource(on).await;
            lab.depends(from, on).await;
        }
        // An old graph can miss a new dependency, so the change waits for the next check.
        lab.observed(1200).await;
        lab.finding("vm-2", "medium").await;
        lab.settle().await;
        assert_eq!(lab.run("vm-2").await["hold_reason"], "impact_graph_is_stale");
        assert_eq!(lab.executor.called("/dry-run"), 0);
        lab.observed(0).await;
        lab.settle().await;
        assert_eq!(lab.run_state("vm-2").await, "awaiting_approval");
        let impact = lab.db.scalar("SELECT value->'action'->'blast_radius'->>'summary' FROM state_kv \
            WHERE key LIKE 'hil_park:%'").await;
        assert_eq!(impact, "It affects 3 of at most 3 resources. 2 resources depend on it");
        lab.decide_all("approve").await;
        let request = lab.run("vm-2").await["request"].clone();
        assert_eq!((&request["affected_resources"], &request["blast_radius_limit"]), (&json!(3), &json!(3)));

        // A resource that the graph does not know has an unknown impact.
        lab.finding("vm-3", "medium").await;
        lab.db.query("UPDATE ontology_resource SET object_type = 'Rule' WHERE id = 'vm-3'").await;
        lab.settle().await;
        assert_eq!(lab.run("vm-3").await["reason"],
            "safeguard_missing:target_is_not_in_the_resource_graph");
    }

    an_action_type_without_a_measurable_stop_condition_never_starts(lab) {
        lab.enforce().await;
        for (n, (stop, reason)) in [
            (json!([{"kind": "error_rate_above", "threshold": 0.1}]),
                "no_declared_stop_condition_can_be_evaluated"),
            (json!([]), "the_catalog_declares_no_stop_condition"),
        ].into_iter().enumerate() {
            lab.declare(ACTION, "stop_conditions", stop).await;
            let resource = format!("vm-{n}");
            lab.finding(&resource, "medium").await;
            lab.settle().await;
            let run = lab.run(&resource).await;
            assert_eq!((&run["state"], &run["reason"]),
                (&json!("failed"), &json!(format!("safeguard_missing:{reason}"))));
        }
        assert_eq!(lab.executor.called("/dry-run") + lab.executor.called("/execute"), 0);
    }

    a_catalog_of_an_older_version_only_delays_a_change(lab) {
        lab.enforce().await;
        lab.declare(ACTION, "stop_conditions", Value::Null).await;
        lab.finding("vm-1", "medium").await;
        lab.settle().await;
        let run = lab.run("vm-1").await;
        assert_eq!((&run["state"], &run["hold_reason"]),
            (&json!("held"), &json!("the_catalog_is_not_updated_yet")));
        lab.declare(ACTION, "stop_conditions",
            json!([{"kind": "provider_api_error_streak", "count": 3}])).await;
        lab.settle().await;
        assert_eq!(lab.run_state("vm-1").await, "awaiting_approval");
    }

    an_older_executor_gets_no_change(lab) {
        lab.enforce().await;
        // It cannot bind the approval to its dry run yet.
        *lab.executor.dry_run.lock().expect("dry run") = Some(json!({"passed": true,
            "simulated": true, "dry_run_id": "dry-1", "dry_run_digest": "digest",
            "expected_change": {"would_change": true, "value_after": "unassigned"}}));
        lab.finding("vm-1", "medium").await;
        lab.settle().await;
        let run = lab.run("vm-1").await;
        assert_eq!((&run["state"], &run["hold_reason"]),
            (&json!("held"), &json!("the_executor_needs_an_update")));
        assert_eq!(lab.questions().await.len(), 0);
        *lab.executor.dry_run.lock().expect("dry run") = None;
        let mut later = lab;
        later.runtime.clock_offset_s = 1000;
        later.observed(-1000).await;
        later.settle().await;
        assert_eq!(later.run_state("vm-1").await, "awaiting_approval");
    }

    an_approval_that_an_older_version_asked_for_asks_again(lab) {
        lab.enforce().await;
        lab.resource("vm-1").await;
        let run = json!({"run_id": "run-old", "resource_ref": "vm-1", "action_type": ACTION,
            "state": "awaiting_approval", "mode": "enforce", "correlation_id": "old", "approver": "",
            "rollback": "prepared", "rollback_contract": "restore_previous_tags", "revision": 2,
            "severity": "medium", "route": "hil", "subject": "run",
            "parameters": {"tag_name": "environment", "tag_value": "unassigned"},
            "expires_s": 32_503_680_000_i64});
        lab.db.query(&format!("INSERT INTO agent_state (agent, key, value) VALUES \
            ('Thor', 'run:run-old', '{run}'), ('Var', 'open:agent-run-old', '{run}')")).await;
        lab.setting("hil_park:agent-run-old",
            &json!({"approval_id": "agent-run-old", "status": "pending"})).await;
        lab.decide("agent-run-old", "person-1", "approve").await;
        let run = lab.run("vm-1").await;
        assert_eq!(run["state"], "awaiting_approval");
        assert_eq!(run["asks_again"], "the_approval_came_before_the_dry_run");
        assert_eq!(lab.executor.called("/execute"), 0);
        lab.decide_all("approve").await;
        assert_eq!(lab.run_state("vm-1").await, "executed");
    }

    a_change_that_an_older_version_started_ends_normally(lab) {
        lab.enforce().await;
        let id = lab.finding("vm-1", "medium").await;
        let run = json!({"run_id": "run-old", "resource_ref": "vm-1", "action_type": ACTION,
            "finding_id": id, "state": "executing", "mode": "enforce", "correlation_id": "old",
            "approver": "person-1", "rollback": "prepared", "revision": 4,
            "rollback_contract": "restore_previous_tags", "severity": "medium",
            "parameters": {"tag_name": "environment", "tag_value": "unassigned"},
            "request": {"logical_target": "vm-1", "approver_id": "person-1", "idempotency_key": "agent-run:run-old",
                "stop_condition": "high or critical anomaly"}});
        lab.db.query(&format!("INSERT INTO agent_state (agent, key, value) VALUES \
            ('Thor', 'run:run-old', '{run}'), \
            ('Thor', 'waiting:run-old', '{{\"run_id\": \"run-old\", \"restores\": false}}'), \
            ('Thor', 'finding:{id}', '{{\"run_id\": \"run-old\"}}'), \
            ('Thor', 'lock:vm-1', '{{\"run_id\": \"run-old\"}}')")).await;
        lab.settle().await;
        let run = lab.run("vm-1").await;
        assert_eq!((&run["run_id"], &run["state"]), (&json!("run-old"), &json!("executed")));
        lab.resolve(&id, "vm-1").await;
        lab.settle().await;
        assert_eq!(lab.run_state("vm-1").await, "succeeded");
    }

    a_stop_that_the_executor_reports_undoes_the_change(lab) {
        lab.enforce().await;
        lab.finding("vm-1", "medium").await;
        lab.settle().await;
        let met = "provider_api_error_streak: 3 failed calls in a row";
        lab.answer(200, json!({"execution_id": "exec-1", "provider_effect_applied": true,
            "stopped_by": met}));
        *lab.executor.dry_run.lock().expect("dry run") = Some(dry_run(&json!({
            "logical_target": "vm-1", "affected_resources": 1,
            "parameters": {"tag_value": "unassigned"}}), None));
        lab.decide_all("approve").await;
        lab.settle().await;
        let run = lab.run("vm-1").await;
        assert_eq!((&run["state"], &run["reason"]), (&json!("rolled_back"), &json!(met)));
        assert_eq!(lab.executor.called("/rollback"), 1);
    }

    a_request_that_was_turned_away_keeps_its_action_on(lab) {
        lab.enforced(ACTION).await;
        lab.undo_was_seen(ACTION, "vm-1").await;
        lab.finding("vm-1", "medium").await;
        lab.settle().await;
        *lab.executor.dry_run.lock().expect("dry run") = Some(dry_run(&json!({
            "logical_target": "vm-1", "affected_resources": 1,
            "parameters": {"tag_value": "unassigned"}}), None));
        // A provider that turns the request away changes nothing, so the action stays on.
        lab.answer(403, json!({"error": "provider_refused", "message": "AuthorizationFailed"}));
        lab.decide_all("approve").await;
        lab.settle().await;
        assert_eq!(lab.run_state("vm-1").await, "failed");
        assert_eq!(lab.db.scalar(&format!("SELECT value->>'mode' \
            FROM state_kv WHERE key = '{}'", agents::forseti::mode_key(ACTION))).await, "enforce");
    }

    a_change_that_goes_wrong_returns_its_action_to_shadow_mode_once(lab) {
        let action = |controls: Value| controls["actions"].as_array().and_then(|rows| {
            rows.iter().find(|row| row["action_type"] == ACTION).cloned()
        }).expect("the action type is listed");
        let early = json!({"action_type": ACTION, "mode": "enforce", "actor": "owner", "override": true});
        lab.runtime.set_action_mode(&early).await.expect("turned on early");
        *lab.executor.dry_run.lock().expect("dry run") = Some(dry_run(&json!({
            "logical_target": "vm-2", "affected_resources": 1,
            "parameters": {"tag_value": "unassigned"}}), None));
        lab.undo_was_seen(ACTION, "vm-2").await;
        lab.finding("vm-2", "medium").await;
        lab.settle().await;
        lab.answer(200, json!({"execution_id": "exec-1", "provider_effect_applied": true,
            "stopped_by": "provider_api_error_streak: 3 failed calls in a row"}));
        lab.decide_all("approve").await;
        lab.settle().await;
        assert_eq!(lab.run_state("vm-2").await, "rolled_back", "the undo goes on in shadow mode");
        let row = action(lab.runtime.controls().await.expect("controls"));
        assert_eq!((&row["mode"], &row["overridden"], &row["changed_by"]),
            (&json!("shadow"), &json!(false), &json!("FDAI")));
        assert_eq!((&row["returned"]["cause"], &row["returned"]["resource_ref"]),
            (&json!("got_worse"), &json!("vm-2")));
        let back = "payload->>'action_kind' = 'governance.action_mode_returned'";
        assert_eq!(lab.count(topic::POLICY, back).await, 1);
        assert_eq!(lab.db.scalar("SELECT actor || (entry->>'cause') FROM audit_log \
            WHERE action_kind = 'governance.action_mode_returned'").await, "Mimirgot_worse");
        let told = "payload->>'resource_ref' = 'vm-2'";
        assert_eq!(lab.count(topic::ISSUE, told).await, 1, "one message about the whole case");
        assert_eq!(lab.count(topic::ISSUE, &format!("{told} AND payload->>'title' = \
            'A change did not work and was rolled back, and its action only observes again'")).await, 1);

        // The owner decides again. What is still said about the same change does not undo that.
        let stored = lab.runtime.set_action_mode(&early).await.expect("turned on again");
        assert_eq!(stored["after_return"]["cause"], "got_worse");
        let mut late = lab.run("vm-2").await;
        late["state"] = json!("rollback_failed");
        lab.publish(NewEvent::new(topic::ACTION_RUN, "late", "late", late)).await;
        lab.settle().await;
        let row = action(lab.runtime.controls().await.expect("controls"));
        assert_eq!((&row["mode"], &row["returned"]), (&json!("enforce"), &Value::Null));
        assert_eq!(lab.count(topic::POLICY, back).await, 1);
    }

    no_change_of_the_same_action_starts_before_a_change_that_went_wrong_is_handled(lab) {
        // Like settle(), but the work of Mimir may fail.
        async fn go_on(lab: &Lab, rounds: usize) {
            for _ in 0..rounds {
                lab.db.query("UPDATE agent_event_delivery SET next_attempt_at = now() \
                    WHERE state = 'pending'").await;
                while lab.runtime.run_next().await.expect("event") {}
                lab.tick_all().await;
            }
        }
        let simulate = |target: &str| *lab.executor.dry_run.lock().expect("dry run") = Some(dry_run(&json!({
            "logical_target": target, "affected_resources": 1,
            "parameters": {"tag_value": "unassigned"}}), None));
        let mode = format!("SELECT value->>'mode' FROM state_kv WHERE key = '{}'",
            agents::forseti::mode_key(ACTION));
        lab.enforced(ACTION).await;
        for resource in ["vm-1", "vm-2"] {
            simulate(resource);
            lab.undo_was_seen(ACTION, resource).await;
            lab.finding(resource, "medium").await;
            lab.settle().await;
        }
        let second = lab.run("vm-2").await["run_id"].as_str().expect("run").to_string();
        let state = format!("SELECT value->>'state' || ' ' || COALESCE(value->>'hold_reason', '') \
            FROM agent_state WHERE agent = 'Thor' AND key = 'run:{second}'");
        let approve = |resource: &str| format!("INSERT INTO state_kv (key, value, updated_at) \
            SELECT 'console_v1:operations:hil_decision:' || (value->>'approval_id'), \
              '{{\"decision\": \"approve\", \"reason\": \"checked\", \"actor\": \"person-1\"}}', now() \
            FROM state_kv WHERE key LIKE 'hil_park:%' AND value->>'status' = 'pending' \
              AND value::text LIKE '%{resource}%'");

        lab.db.query("CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql AS \
            $$ BEGIN RAISE EXCEPTION 'Mimir cannot write'; END $$").await;
        lab.db.query("CREATE TRIGGER refuse BEFORE INSERT ON agent_state FOR EACH ROW \
            WHEN (NEW.key LIKE 'returned:%') EXECUTE FUNCTION refuse()").await;
        simulate("vm-1");
        lab.answer(200, json!({"execution_id": "exec-1", "provider_effect_applied": true,
            "stopped_by": "provider_api_error_streak: 3 failed calls in a row"}));
        lab.db.query(&approve("vm-1")).await;
        go_on(&lab, 4).await;
        assert_eq!(lab.executor.called("/execute"), 1);
        let failing = "SELECT string_agg(DISTINCT state, ',') FROM agent_event_delivery \
            WHERE agent = 'Mimir' AND last_error IS NOT NULL";
        assert_eq!(lab.db.scalar(failing).await, "pending");

        // The second change was approved too. It waits while Mimir tries again, and after that.
        simulate("vm-2");
        lab.db.query(&approve("vm-2")).await;
        go_on(&lab, 2).await;
        assert_eq!(lab.db.scalar(failing).await, "pending");
        let waits = "held a_change_that_went_wrong_is_not_handled_yet";
        assert_eq!(lab.db.scalar(&state).await, waits);
        go_on(&lab, 40).await;
        assert_eq!(lab.db.scalar(failing).await, "dead");
        assert_eq!(lab.db.scalar(&state).await, waits);
        assert_eq!(lab.db.scalar(&mode).await, "enforce", "nobody returned the action yet");
        assert_eq!(lab.executor.called("/execute"), 1);

        // An operator sends the event again. The action returns, and the waiting change ends.
        lab.db.query("DROP TRIGGER refuse ON agent_state").await;
        let mut client = PgWireClient::connect(&lab.db.cfg).await.expect("connect");
        assert!(store::redrive(&mut client, None).await.expect("redrive") > 0);
        go_on(&lab, 40).await;
        assert_eq!(lab.db.scalar(&mode).await, "shadow");
        assert!(lab.db.scalar(&state).await.starts_with("superseded"));
        assert_eq!(lab.executor.called("/execute"), 1);
    }

    a_drill_ends_at_once_when_it_reaches_a_dependent_resource(lab) {
        let app = format!("{GROUP}/microsoft.web/sites/app-1");
        lab.vm(SCALE_SET, "", json!({})).await;
        lab.depends(&app, SCALE_SET).await;
        lab.running_drill().await;
        lab.send(lab.signal(SCALE_SET, "anomaly", "expected")).await;
        lab.settle().await;
        assert_eq!(lab.run_state(SCALE_SET).await, "executed", "a drill disturbs its target");
        lab.send(lab.signal(&app, "anomaly", "too-far")).await;
        lab.settle().await;
        lab.settle().await;
        let run = lab.run(SCALE_SET).await;
        assert_eq!(run["state"], "rolled_back", "without waiting for the end of the drill");
        assert!(run["reason"].as_str().is_some_and(|it| it.starts_with("dependent_resource_degraded")));
        assert_eq!(lab.executor.called("/rollback"), 1);
    }

    a_drill_ends_at_once_when_its_target_reaches_a_critical_level(lab) {
        // The same symptom from just before the drill must not hide the new one.
        lab.vm(SCALE_SET, "", json!({})).await;
        lab.send(lab.signal(SCALE_SET, "metric_stress_critical", "before")).await;
        lab.settle().await;
        lab.running_drill().await;
        lab.send(lab.signal(SCALE_SET, "metric_stress_critical", "during")).await;
        lab.settle().await;
        lab.settle().await;
        assert_eq!(lab.run_state(SCALE_SET).await, "rolled_back");
        assert_eq!(lab.count(topic::ANOMALY,
            "payload->>'severity' = 'low' AND payload->>'measured_severity' = 'critical'").await, 1);
    }

    a_drill_without_measurements_proves_no_resilience(lab) {
        lab.running_drill().await;
        let mut later = lab;
        later.runtime.clock_offset_s = 700;
        later.settle().await;
        let run = later.run(SCALE_SET).await;
        assert_eq!((&run["state"], &run["health"]), (&json!("unverified"), &json!("unknown")));
        assert_eq!(later.executor.called("/rollback"), 1, "the resource is restored anyway");
        assert_eq!(later.db.scalar("SELECT count(*) FROM agent_state \
            WHERE agent = 'Loki' AND key LIKE 'resilience:%'").await, "0");
    }

    a_drill_that_would_leave_its_resource_group_never_starts(lab) {
        let far = "scope-1/resource-group/other/providers/microsoft.web/sites/app-1";
        lab.vm(SCALE_SET, "", json!({"tags": {"fdai-drill": "allowed"}, "sku": {"capacity": 3}})).await;
        lab.depends(far, SCALE_SET).await;
        lab.enforced(DRILL).await;
        lab.db.query("UPDATE agent_state SET value = '{\"at_s\": 1}' \
            WHERE agent = 'Loki' AND key = 'drill'").await;
        lab.settle().await;
        assert_eq!(lab.run(SCALE_SET).await["reason"],
            "safeguard_missing:blast_radius_exceeded:it_leaves_the_resource_group");
    }

    the_receipt_names_the_safeguards_that_the_run_really_had(lab) {
        lab.enforce().await;
        let mut digests = Vec::new();
        for resource in ["vm-1", "vm-2"] {
            let id = lab.finding(resource, "medium").await;
            lab.settle().await;
            lab.decide_all("approve").await;
            let run = lab.run(resource).await;
            assert_eq!(run["state"], "executed");
            assert_eq!(run["safeguards"]["approval"]["approver"], "person-1");
            lab.resolve(&id, resource).await;
            lab.settle().await;
            let expected = json!({"run_id": run["run_id"], "execution_id": run["execution_id"],
                "safeguards": run["safeguards"], "request": run["request"],
                "stopped_by": run["stopped_by"]});
            let stored = lab.db.scalar(&format!("SELECT safeguard_bundle_digest \
                FROM independent_effect_observation WHERE observation_id = '{}'",
                run["run_id"].as_str().expect("id"))).await;
            assert_eq!(stored, sha256_prefixed_hex(canonical_json_string(&expected).as_bytes()));
            digests.push(stored);
        }
        assert_ne!(digests[0], digests[1]);
    }

    the_risk_table_asks_a_person_unless_the_resource_group_is_known_to_be_a_test(lab) {
        lab.declare(ACTION, "t0_max_autonomy", json!("enforce_auto")).await;
        lab.declare(ACTION, "operation", json!("tag")).await;
        lab.declare(ACTION, "interfaces", json!(["ControlPlane"])).await;
        let vm = |group: &str| {
            format!("scope-1/resource-group/{group}/providers/microsoft.compute/virtualmachines/vm-1")
        };
        let groups = [
            ("tagged", json!({"fdai:env": "dev", "environment": "prod"})),
            ("older", json!({"Environment": "Staging"})),
            ("live", json!({"fdai:env": "prod", "environment": "dev"})),
            ("untagged", json!({})),
        ];
        for (group, tags) in &groups {
            lab.vm(&format!("scope-1/resource-group/{group}"), "", json!({"tags": tags})).await;
            lab.resource(&vm(group)).await;
        }
        lab.settle().await;
        for (group, _) in &groups {
            lab.finding(&vm(group), "low").await;
        }
        lab.settle().await;
        for (group, state, rule) in [
            ("tagged", "recorded", "auto-low-risk"),
            ("older", "recorded", "auto-low-risk"),
            ("live", "awaiting_approval", "hil-prod"),
            ("untagged", "awaiting_approval", "hil-prod"),
        ] {
            assert_eq!(lab.run_state(&vm(group)).await, state, "{group}");
            let filter = format!("payload->>'resource_ref' = '{}' \
                AND payload->'grounds'->'risk'->>'rule' = '{rule}'", vm(group));
            assert_eq!(lab.count(topic::VERDICT, &filter).await, 1, "{group}");
        }
    }

    a_restart_from_the_chat_counts_from_the_moment_of_the_request(lab) {
        const APP: &str = "scope-1/resource-group/rg/providers/microsoft.app/containerapps/web";
        lab.setting("hil_park:ask-1", &json!({
            "approval_id": "ask-1", "status": "pending", "submitter_oid": "person-9",
            "correlation_id": "ask-1", "action_type": "ops.restart-service", "severity": "medium",
            "parked_at": "2026-12-29T05:00:00Z",
            // A time that came with the request does not count.
            "action": {"target_resource_ref": APP, "parameters": {"requested_at_s": 5}},
            "approval_context": {"origin": "incident-action-launchpad", "reason": "asked"},
        })).await;
        lab.decide("ask-1", "person-9", "approve").await;
        assert_eq!(lab.count(topic::ACTION_RUN, "true").await, 0, "nobody approves the own request");
        lab.decide("ask-1", "person-1", "approve").await;
        assert_eq!(lab.count(topic::APPROVAL, "payload->>'decision' = 'approved' \
            AND payload->'parameters'->>'requested_at_s' = '1798520400'").await, 1);
        assert_eq!(lab.run_state(APP).await, "recorded", "the action type only observes yet");
        assert_eq!(lab.executor.called("/execute"), 0);
    }

    an_owner_can_let_people_approve_only_their_own_restarts(lab) {
        const APP: &str = "scope-1/resource-group/rg/providers/microsoft.app/containerapps/web";
        let allow = |enabled: bool| json!({"changes": {"own_restart_approval": {"enabled": enabled,
            "by": "owner-1", "by_name": "Kim", "at_ms": 1_798_520_400_000_i64}}});
        let ask = |id: &str, action: &str, target: &str| (format!("hil_park:{id}"), json!({
            "approval_id": id, "status": "pending", "submitter_oid": "person-9",
            "correlation_id": id, "action_type": action, "severity": "medium",
            "parked_at": "2026-12-29T05:00:00Z", "action": {"target_resource_ref": target},
            "approval_context": {"origin": "incident-action-launchpad", "reason": "asked"},
        }));
        for (key, value) in [ask("ask-1", "ops.restart-service", APP), ask("ask-2", ACTION, "vm-1")] {
            lab.setting(&key, &value).await;
        }
        for enabled in [false, true] {
            lab.setting("settings:runtime:v1", &allow(enabled)).await;
            for id in ["ask-1", "ask-2"] {
                lab.decide(id, "person-9", "approve").await;
            }
            let own = "payload->>'decision' = 'approved'";
            assert_eq!(lab.count(topic::APPROVAL, own).await, usize::from(enabled), "{enabled}");
        }
        assert_eq!(lab.run_state(APP).await, "recorded");
        assert_eq!(lab.questions().await, [["ask-2", "vm-1"]], "any other change needs another person");
        // The audit log says that the person approved an own request, and which owner allowed it when.
        for (kind, own) in [("hil.approved", "true"), ("hil.own_restart_off", ""), ("hil.own_restart_on", "")] {
            assert_eq!(lab.db.query(&format!("SELECT COALESCE(entry->>'own_request', ''), \
                entry->'own_request_allowed_by'->>'by', entry->'own_request_allowed_by'->>'at_ms' \
                FROM audit_log WHERE action_kind = '{kind}'")).await,
                [[own, "owner-1", "1798520400000"]], "{kind}");
        }
        // Another person approves a restart as before, and nothing marks it.
        let (key, value) = ask("ask-3", "ops.restart-service", APP);
        lab.setting(&key, &value).await;
        lab.decide("ask-3", "person-1", "approve").await;
        assert_eq!(lab.count(topic::APPROVAL, "payload->>'approval_id' = 'ask-3' \
            AND payload->>'decision' = 'approved' AND payload->>'own_request' = 'false'").await, 1);
    }

    the_restart_of_an_app_in_a_cluster_counts_when_the_cluster_shows_new_copies(lab) {
        const RESTART: &str = "ops.restart-service";
        lab.declare(RESTART, "stop_conditions", json!([{"kind": "time_box_exceeded_seconds", "seconds": 300}])).await;
        lab.declare(RESTART, "blast_radius", json!({"computation": "static_enum", "static_bucket": "resource"})).await;
        lab.enforced(RESTART).await;
        lab.cluster(json!({})).await;
        lab.answer(200, json!({"execution_id": "exec-1", "provider_effect_applied": true,
            "value_before": "running_since_before_the_request", "value_after": "restarted"}));
        lab.ask_and_approve("ask-1", RESTART, json!({})).await;
        assert_eq!(lab.run_state(APP_IN_CLUSTER).await, "executed", "nobody could look into the cluster");
        // 2026-12-29T05:00:00Z, the time of the request.
        let asked = 1_798_520_400_i64;
        let mut lab = lab;
        lab.runtime.clock_offset_s = 700;
        lab.app_shows(2, &asked.to_string());
        lab.settle().await;
        assert_eq!(lab.run_state(APP_IN_CLUSTER).await, "succeeded");
        assert_eq!(lab.executor.called("/rollback"), 0);
    }

    a_request_is_checked_before_the_question_so_one_approval_is_enough(lab) {
        let ask = |id: &str, tag: &str| (format!("hil_park:{id}"), json!({
            "approval_id": id, "status": "pending", "submitter_oid": "person-9", "correlation_id": id,
            "action_type": ACTION, "severity": "medium", "parked_at": "2026-12-29T05:00:00Z",
            "action": {"target_resource_ref": format!("vm-{id}"),
                "parameters": {"tag_name": "environment", "tag_value": tag}},
            "approval_context": {"origin": "incident-action-launchpad", "reason": "asked", "title": "T"},
        }));
        let db = &lab.db;
        let field = |id: &'static str, path: &'static str| async move {
            db.scalar(&format!("SELECT COALESCE(value #>> '{{{path}}}', '') FROM state_kv \
                WHERE key = 'hil_park:{id}'")).await
        };
        lab.enforce().await;
        for id in ["1", "2", "3", "4"] {
            lab.resource(&format!("vm-{id}")).await;
        }
        lab.answer(200, json!({"execution_id": "exec-1", "provider_effect_applied": true,
            "value_before": null, "value_after": "test"}));

        // The same request now carries the dry run, and still knows who asked and why.
        let (key, value) = ask("1", "test");
        lab.setting(&key, &value).await;
        lab.settle().await;
        assert_eq!(field("1", "checks").await, "ready");
        assert!(field("1", "approval_context,summary").await.contains("The dry run shows"));
        assert_eq!(field("1", "approval_context,reason").await, "asked");
        assert_eq!(field("1", "submitter_oid").await, "person-9");
        assert_eq!(field("1", "action,parameters,tag_value").await, "test");
        assert_eq!(lab.questions().await, [["1", "vm-1"]], "no second question");
        assert_eq!(lab.executor.called("/execute"), 0);
        // Who asked still cannot approve it, and one other person is enough.
        lab.decide("1", "person-9", "approve").await;
        assert_eq!(lab.executor.called("/execute"), 0);
        lab.decide("1", "person-1", "approve").await;
        assert_eq!(lab.run_state("vm-1").await, "executed");
        assert_eq!(lab.executor.called("/execute"), 1);
        assert_eq!(field("1", "status").await, "approved");

        // While the checks wait, an approval does not count, and a rejection ends the request.
        *lab.executor.dry_run.lock().expect("dry run") = Some(json!({"passed": true,
            "simulated": true, "dry_run_id": "dry-1", "dry_run_digest": "digest",
            "expected_change": {"would_change": true, "value_after": "test"}}));
        let (key, value) = ask("2", "test");
        lab.setting(&key, &value).await;
        lab.settle().await;
        assert_eq!(lab.run_state("vm-2").await, "held");
        assert_eq!(field("2", "checks_wait_for").await, "the_executor_needs_an_update");
        lab.decide("2", "person-1", "approve").await;
        assert_eq!(lab.run_state("vm-2").await, "held");
        assert_eq!(field("2", "status").await, "pending");
        assert!(field("2", "approval_context,note").await.contains("not done yet"));
        lab.decide("2", "person-1", "reject").await;
        assert_eq!(lab.run_state("vm-2").await, "rejected");
        assert_eq!(field("2", "status").await, "rejected");

        // A change that the dry run refuses closes without a question.
        *lab.executor.dry_run.lock().expect("dry run") =
            Some(json!({"passed": false, "error": "target_not_found"}));
        let (key, value) = ask("3", "test");
        lab.setting(&key, &value).await;
        lab.settle().await;
        assert_eq!(lab.run_state("vm-3").await, "failed");
        assert_eq!(field("3", "status").await, "cancelled");
        assert_eq!(lab.executor.called("/execute"), 1);

        // Without any answer the request ends in time, also while the checks still wait.
        *lab.executor.dry_run.lock().expect("dry run") = Some(json!({"passed": true,
            "simulated": true, "expected_change": {"would_change": true, "value_after": "test"}}));
        let (key, mut value) = ask("4", "test");
        lab.setting(&key, &value).await;
        lab.settle().await;
        value["checks"] = json!("running");
        value["approval_context"]["expires_at"] = json!("2026-01-01T00:00:00Z");
        lab.setting(&key, &value).await;
        lab.settle().await;
        assert_eq!(lab.run_state("vm-4").await, "expired");
        assert_eq!(field("4", "status").await, "expired");
    }

    a_firewall_rule_and_the_replicas_of_an_app_need_one_approval_each(lab) {
        const WAF: &str = "scope-7ac1b8d7010bb6cd/resource-group/rg/providers/\
            microsoft.network/applicationgatewaywebapplicationfirewallpolicies/waf-1";
        const NETWORK: &str = "scope-7ac1b8d7010bb6cd/resource-group/rg/providers/\
            microsoft.network/virtualnetworks/vnet-1";
        const CONTAINER_APP: &str = "scope-7ac1b8d7010bb6cd/resource-group/rg/providers/microsoft.app/containerapps/web";
        // The catalog that ships, and not the short one of the other tests.
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let (shipped, _) = crate::catalog_materializer::build_action_types(&root);
        lab.setting(crate::catalog_materializer::ACTION_TYPE_LIST_KEY, &shipped).await;
        lab.app_shows(2, "");
        lab.cluster(json!({})).await;
        let gateway = fdai_agents::change::example_parameters("ops.deploy-waf-gateway", NETWORK);
        for (id, action, resource, parameters) in [
            ("waf-1", "remediate.add-waf-rule", WAF, json!({"cves": gateway["cves"], "effect": "block"})),
            ("waf-2", "ops.deploy-waf-gateway", NETWORK, gateway.clone()),
            ("aks-1", "ops.scale-out", APP_IN_CLUSTER, json!({"replica_count": 4})),
            ("app-1", "ops.rollback-container-app", CONTAINER_APP, json!({"revision": "web--0000001"})),
        ] {
            let change = fdai_agents::change::plan(action, resource, &parameters).expect("plan").expect("change");
            let kind = change.undo_kind(resource).expect("undo");
            lab.publish(NewEvent::new(topic::RECOVERY_EFFECT_OBSERVATION, id, format!("undo:{kind}"),
                json!({"outcome": "undo_verified", "undo_kind": kind, "run_id": "run-before",
                    "resource_ref": resource, "action_type": action}))).await;
            lab.enforced(action).await;
            if resource != APP_IN_CLUSTER {
                lab.vm(resource, "", json!({"subscriptionId": "00000000-0000-0000-0000-000000000001"})).await;
            }
            lab.answer(200, json!({"execution_id": format!("exec-{id}"), "provider_effect_applied": true,
                "value_before": {"replicas": 2}, "value_after": {"replicas": 4}}));
            lab.setting(&format!("hil_park:{id}"), &json!({
                "approval_id": id, "status": "pending", "submitter_oid": "person-9", "correlation_id": id,
                "action_type": action, "severity": "medium", "parked_at": "2026-12-29T05:00:00Z",
                "action": {"target_resource_ref": resource, "parameters": parameters},
                "approval_context": {"origin": "incident-action-launchpad", "reason": "asked"},
            })).await;
            if action == "ops.deploy-waf-gateway" {
                *lab.executor.dry_run.lock().expect("dry run") = Some(json!({"passed": true, "simulated": true,
                    "dry_run_id": "dry-1", "dry_run_digest": "digest", "evidence_digest": "evidence",
                    "expected_change": {"would_change": true, "subject": change.subject(),
                        "value_before": {"gateway": null, "_used": ["10.0.1.0/24"]},
                        "value_after": {"gateway": {"attached": true, "subnet": "10.0.0.0/24"}}}}));
            }
            lab.settle().await;
            if action == "ops.deploy-waf-gateway" {
                let shown = lab.db.scalar("SELECT value #>> '{approval_context,summary}' FROM state_kv \
                    WHERE key = 'hil_park:waf-2'").await;
                assert!(shown.contains("The dry run shows: the application gateway in front of the web servers \
                    from none to one in the new subnet 10.0.0.0/24, closed to the internet"), "{shown}");
            }
            let before = lab.executor.called("/execute");
            lab.decide(id, "person-9", "approve").await;
            assert_eq!(lab.executor.called("/execute"), before, "{action}: nobody approves an own request");
            lab.decide(id, "person-1", "approve").await;
            assert_eq!(lab.count(topic::APPROVAL, &format!("payload->>'decision' = 'approved' \
                AND payload->'approvers' = '[\"person-1\"]' AND payload->>'approval_id' = '{id}'")).await, 1, "{action}");
            assert_eq!(lab.executor.called("/execute"), before + 1, "{action}: one approval starts it");
            *lab.executor.dry_run.lock().expect("dry run") = None;
        }
    }

    a_replica_change_in_a_cluster_waits_for_an_undo_that_somebody_saw_work(lab) {
        const SCALE_OUT: &str = "ops.scale-out";
        lab.enforced(SCALE_OUT).await;
        lab.app_shows(2, "");
        lab.cluster(json!({})).await;
        lab.ask_and_approve("ask-1", SCALE_OUT, json!({"replica_count": 4})).await;
        assert_eq!(lab.executor.called("/execute"), 0, "nobody saw this undo work");
        assert_eq!(lab.count(topic::CHAOS_EXPERIMENT, "true").await, 0, "nobody allowed a test there");
        // The owner of the cluster allows tests, and a person approves the one that is proposed.
        lab.cluster(json!({"fdai-drill": "allowed"})).await;
        lab.answer(200, json!({"execution_id": "exec-1", "provider_effect_applied": true,
            "value_before": {"replicas": 2, "autoscaler": null}, "value_after": {"replicas": 4}}));
        lab.settle().await;
        assert_eq!(lab.count(topic::CHAOS_EXPERIMENT, &format!("payload->>'kind' = 'undo_rehearsal' \
            AND payload->>'resource_ref' = '{APP_IN_CLUSTER}'")).await, 1);
        *lab.executor.rollback.lock().expect("rollback") =
            Some((200, json!({"status": "rolled_back", "work": "/operations/1?s=signature"})));
        lab.decide_all("approve").await;
        lab.app_shows(4, "");
        let mut lab = lab;
        lab.runtime.clock_offset_s = 700;
        lab.settle().await;
        assert_eq!(lab.executor.called("/rollback"), 1, "the test takes its own change back");
        assert_eq!(lab.db.scalar("SELECT count(*) FROM agent_event WHERE payload::text LIKE '%signature%'").await, "0");
        assert_eq!(lab.db.scalar("SELECT count(*) FROM agent_state WHERE value::text LIKE '%signature%'").await, "0");
        lab.app_shows(2, "");
        lab.runtime.clock_offset_s = 710;
        lab.settle().await;
        assert_eq!(lab.count(topic::RECOVERY_EFFECT_OBSERVATION, "payload->>'outcome' = 'undo_verified' \
            AND payload->>'undo_kind' LIKE '%deployments|replicas-up'").await, 1);
    }

    nobody_can_start_a_change_that_the_risk_table_denies(lab) {
        let whole = json!({"computation": "static_enum", "static_bucket": "subscription"});
        lab.declare(ACTION, "blast_radius", whole).await;
        lab.enforce().await;
        lab.finding("vm-1", "high").await;
        lab.settle().await;
        assert_eq!(lab.count(topic::VERDICT, "payload->>'route' = 'deny' \
            AND payload->'route_reasons' = '[\"risk_table_denies\"]'").await, 1);
        assert_eq!(lab.questions().await.len(), 0);
        // A person asks for the same change, and another person approves it.
        lab.setting("hil_park:ask-1", &json!({
            "approval_id": "ask-1", "status": "pending", "submitter_oid": "person-2",
            "correlation_id": "ask-1", "action_type": ACTION, "severity": "medium",
            "action": {"target_resource_ref": "vm-1",
                "parameters": {"tag_name": "environment", "tag_value": "test"}},
            "approval_context": {"origin": "incident-action-launchpad", "reason": "asked"},
        })).await;
        lab.decide("ask-1", "person-1", "approve").await;
        assert_eq!(lab.count(topic::APPROVAL, "payload->>'decision' = 'rejected' \
            AND payload->>'reason' = 'risk_table_denies'").await, 1);
        assert_eq!(lab.count(topic::ACTION_RUN, "true").await, 0);
        assert_eq!(lab.executor.called("/execute"), 0);
    }
}

#[tokio::test]
#[ignore = "needs FDAI_VALIDATION_DATABASE_URL"]
async fn an_approval_keeps_a_valid_seal_in_the_database() {
    use fdai_http_runtime::event_seal;
    with_test_database(|db| async move {
        std::env::set_var("FDAI_EXECUTOR_DISPATCH_TOKEN", "a-token-that-only-two-services-have");
        let mut client = PgWireClient::connect(&db.cfg).await.expect("connect");
        // Values that PostgreSQL writes in another way than the ones that came in.
        let payload = json!({"zone": "한국\u{0}", "decision": "approved", "small": 0.000_000_1,
            "large": 1e20, "whole": 1.0, "nothing": null, "nested": {"b": [1, -2.50], "a": "'\\"}});
        for (topic, publisher, sealed) in [
            ("object.approval", AgentName::Var, true),
            ("object.audit-entry", AgentName::Saga, false),
        ] {
            let event = NewEvent::new(topic, "c-1", "key-1", payload.clone());
            store::publish(&mut client, publisher, &event, None, 0).await.expect("published");
            let row = db.query(&format!(
                "SELECT payload::text, COALESCE(seal, '') FROM agent_event WHERE topic = '{topic}'"
            )).await.remove(0);
            let stored: Value = serde_json::from_str(&row[0]).expect("json");
            let at = event_seal::sealed_at(&row[1], topic, &publisher.to_string(), &stored);
            assert_eq!(at.is_some(), sealed, "{topic}: {}", row[1]);
        }
    })
    .await;
}
