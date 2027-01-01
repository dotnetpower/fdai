// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! PostgreSQL tests for the agents: delivery rules first, then complete situations.
#![allow(clippy::expect_used, clippy::panic)]

use super::*;
use crate::test_database::{with_test_database, TestDatabase};
use fdai_agents::spec::topic;
use fdai_http_runtime::pg_adapter::pg_quote_literal;
use std::collections::BTreeSet;
use std::sync::Mutex;

/// Answers like the isolated executor and remembers what it was asked to do.
#[derive(Default)]
struct FakeExecutor {
    calls: Mutex<Vec<(String, Value)>>,
    /// How many calls fail as if the executor were not reachable.
    outages: Mutex<u32>,
    /// Answers the next execute request in place of a successful change.
    answer: Mutex<Option<(u16, Value)>>,
    /// Answers every rollback in place of a restored resource.
    rollback: Mutex<Option<(u16, Value)>>,
    /// Answers every dry run in place of the usual result.
    dry_run: Mutex<Option<Value>>,
}

impl FakeExecutor {
    fn called(&self, path: &str) -> usize {
        self.calls.lock().expect("calls").iter().filter(|(p, _)| p.ends_with(path)).count()
    }
}

/// A dry run that shows the values of the next execute answer, or the wanted tag.
fn dry_run(body: &Value, next: Option<&(u16, Value)>) -> Value {
    let (before, after) = match next {
        Some((_, answer)) if !answer["value_after"].is_null() => {
            (answer["value_before"].clone(), answer["value_after"].clone())
        }
        _ => (Value::Null, body["parameters"]["tag_value"].clone()),
    };
    let expected = json!({"would_change": true, "subject": "a value", "value_before": before,
        "value_after": after});
    let seen = json!([body["logical_target"], body["affected_resources"], expected]).to_string();
    json!({"passed": true, "simulated": true, "dry_run_id": "dry-1", "dry_run_digest": "digest",
        "expected_change": expected, "evidence_digest": format!("evidence:{seen}")})
}

struct SharedExecutor(Arc<FakeExecutor>);

impl Executor for SharedExecutor {
    fn call<'a>(&'a self, path: &'a str, body: &'a Value) -> ExecutorAnswer<'a> {
        Box::pin(async move {
            let mut outages = self.0.outages.lock().expect("outages");
            if *outages > 0 {
                *outages -= 1;
                return Err(String::from("executor_not_reachable"));
            }
            self.0.calls.lock().expect("calls").push((path.to_string(), body.clone()));
            Ok(match path {
                "/internal/executor/dry-run" => {
                    let next = self.0.answer.lock().expect("answer").clone();
                    let given = self.0.dry_run.lock().expect("dry run").clone();
                    (200, given.unwrap_or_else(|| dry_run(body, next.as_ref())))
                }
                "/internal/executor/execute" => {
                    // Only the request of a run that an older version started has a text here.
                    if !body["stop_condition"].is_string() {
                        let stop = fdai_agents::safeguard::StopCondition::parse(&body["stop_condition"]);
                        let affected = body["affected_resources"].as_u64().expect("a count");
                        assert!(stop.is_ok() && Some(affected) <= body["blast_radius_limit"].as_u64());
                    }
                    assert!(!body["approver_id"].as_str().unwrap_or("").is_empty());
                    let given = self.0.answer.lock().expect("answer").take();
                    given.unwrap_or_else(|| {
                        (200, json!({"execution_id": "exec-1", "provider_effect_applied": true}))
                    })
                }
                "/internal/executor/rollback" => {
                    let given = self.0.rollback.lock().expect("rollback").clone();
                    given.unwrap_or_else(|| (200, json!({"status": "rolled_back"})))
                }
                _ => (200, json!({})),
            })
        })
    }
}

/// Every size costs ten cents an hour.
struct ListPrice;

impl Prices for ListPrice {
    fn ask<'a>(&'a self, _: &'a str) -> PriceAnswer<'a> {
        Box::pin(async {
            Ok(json!({"Items": [{"skuName": "any", "productName": "any", "retailPrice": 0.1,
                "unitOfMeasure": "1 Hour", "currencyCode": "USD"}]}))
        })
    }
}

struct Lab {
    db: TestDatabase,
    runtime: AgentRuntime,
    executor: Arc<FakeExecutor>,
    apps: Arc<safeguards::FakeClusters>,
}

const VM: &str = "scope-1/resource-group/rg/providers/microsoft.compute/virtualmachines/vm-1";
const SCALE_SET: &str =
    "scope-1/resource-group/rg/providers/microsoft.compute/virtualmachinescalesets/set-1";
const RULE: &str = "vm.tag.required";
const ACTION: &str = "remediate.tag-add";

impl Lab {
    async fn new(db: TestDatabase) -> Self {
        let executor = Arc::new(FakeExecutor::default());
        let mut runtime = AgentRuntime::new(&db.dsn).expect("runtime");
        let apps = Arc::default();
        runtime.ports = Arc::new(Ports { executor: Box::new(SharedExecutor(Arc::clone(&executor))),
            prices: Box::new(ListPrice), clusters: Box::new(Arc::clone(&apps)) });
        let action = |name: &str, rollback: &str| {
            let drill = name == "tool.run-chaos-experiment";
            json!({
                "stop_conditions": [{"kind": "provider_api_error_streak", "count": 3},
                    {"kind": "time_box_exceeded_seconds", "seconds": if drill { 600 } else { 300 }}],
                "blast_radius": {"computation": "static_enum",
                    "static_bucket": if drill { "resource_group" } else { "resource" }},
                "preconditions": [{"kind": "graph_fresh_within_seconds", "value": 900}],
                "name": name, "irreversible": false, "rollback_contract": rollback,
                "t0_max_autonomy": "enforce_hil", "t1_max_autonomy": "enforce_hil",
                "min_shadow_samples": 2, "min_accuracy": 0.9, "min_shadow_days": 14,
            })
        };
        let lab = Self { db, runtime, executor, apps };
        lab.setting(
            crate::catalog_materializer::ACTION_TYPE_LIST_KEY,
            &json!({"action_types": [
                action(ACTION, "restore_previous_tags"),
                action("ops.scale-out", "scale_back"),
                action("ops.start-vm", "snapshot_restore"),
                action("remediate.right-size", "restore_size"),
                action("tool.run-chaos-experiment", "stop_experiment"),
                action("tool.run-python-on-vm", "state_forward_only"),
                action("ops.deallocate-vm", "inverse_action"),
                {"name": "ops.flush-cache", "irreversible": true, "t0_max_autonomy": "enforce_hil",
                    "rollback_contract": "state_forward_only", "min_shadow_samples": 2,
                    "min_accuracy": 0.9, "min_shadow_days": 14},
                {"name": "ops.restart-service", "operation": "restart", "irreversible": true, "t0_max_autonomy": "enforce_hil",
                    "rollback_contract": "state_forward_only", "min_shadow_samples": 2,
                    "min_accuracy": 0.9, "min_shadow_days": 14},
            ]}),
        )
        .await;
        // One rule judges virtual machines.
        lab.db.query("INSERT INTO ontology_object_type (name, version, key_field, properties) \
            VALUES ('Rule', '1', 'id', '{}'), ('ResourceType', '1', 'id', '{}') \
            ON CONFLICT DO NOTHING").await;
        lab.db.query("INSERT INTO ontology_link_type (name, version, from_type, to_type, cardinality) \
            VALUES ('applies_to', '1', 'Rule', 'ResourceType', 'many_to_many') \
            ON CONFLICT DO NOTHING").await;
        lab.db.query("INSERT INTO ontology_resource (id, object_type, properties) VALUES \
            ('some.rule', 'Rule', '{}'), ('compute.vm', 'ResourceType', '{}')").await;
        lab.db.query("INSERT INTO ontology_link (link_type, from_id, to_id) \
            VALUES ('applies_to', 'some.rule', 'compute.vm')").await;
        lab.observed(0).await;
        lab.tick_all().await;
        lab
    }

    /// Stores the result of the last resource check, `age_s` seconds ago.
    async fn observed(&self, age_s: i64) {
        self.db
            .query(&format!(
                "INSERT INTO state_kv (key, value, updated_at) VALUES ('{}', jsonb_build_object( \
                   'fast_interval_secs', 60, 'interval_secs', 300, 'synced_epoch_ms', \
                   (extract(epoch FROM clock_timestamp()) - {age_s})::bigint * 1000), now()) \
                 ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value",
                crate::azure_inventory_observer::OBSERVER_STATUS_KV_KEY
            ))
            .await;
    }

    async fn setting(&self, key: &str, value: &Value) {
        self.db
            .query(&format!(
                "INSERT INTO state_kv (key, value, updated_at) VALUES ({}, {}::jsonb, now()) \
                 ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value",
                pg_quote_literal(key),
                store::json_literal(value)
            ))
            .await;
    }

    /// Runs the scheduled work of every agent once.
    async fn tick_all(&self) {
        self.db.query("UPDATE agent_runtime SET next_tick_at = now()").await;
        // Heimdall looks at every resource only every five minutes. A test does not wait for that.
        self.db.query("DELETE FROM agent_state WHERE key = 'readiness-round'").await;
        // A waiting run rests between two attempts.
        self.db.query("UPDATE agent_state SET updated_at = updated_at - interval '1 minute' \
            WHERE key LIKE 'waiting:%'").await;
        for _ in SPECS {
            self.runtime.tick_next().await.expect("tick");
        }
    }

    /// Lets the agents work until no event waits, like the running service does.
    async fn settle(&self) {
        for _ in 0..4 {
            for _ in 0..3000 {
                if !self.runtime.run_next().await.expect("event") {
                    break;
                }
            }
            self.tick_all().await;
        }
        // Muninn takes a snapshot each hour. When an hour starts during the last round, it still waits.
        let failed = self
            .db
            .query(&format!(
                "SELECT d.agent, e.topic, d.last_error FROM agent_event_delivery d \
                 JOIN agent_event e USING (seq) WHERE d.last_error IS NOT NULL \
                 OR (d.state <> 'done' AND e.topic <> '{}')",
                topic::STATE_SNAPSHOT
            ))
            .await;
        assert!(failed.is_empty(), "unfinished events: {failed:?}");
        let errors = self
            .db
            .query("SELECT agent, last_error FROM agent_runtime WHERE last_error IS NOT NULL")
            .await;
        assert!(errors.is_empty(), "failed scheduled work: {errors:?}");
    }

    async fn publish(&self, event: NewEvent) {
        let publisher = fdai_agents::spec::owner_of(&event.topic).expect("owner");
        self.runtime.publish(publisher, &[event]).await.expect("publish");
    }

    async fn count(&self, topic: &str, filter: &str) -> usize {
        let sql =
            format!("SELECT count(*) FROM agent_event WHERE topic = '{topic}' AND ({filter})");
        self.db.scalar(&sql).await.parse().expect("count")
    }

    async fn resource(&self, id: &str) {
        self.db
            .query(&format!(
                "INSERT INTO ontology_resource (id, object_type, properties) \
                 VALUES ({}, 'Resource', '{{\"type\": \"compute.vm\"}}') ON CONFLICT DO NOTHING",
                pg_quote_literal(id)
            ))
            .await;
    }

    /// Stores the inventory row of a resource, the way the inventory observer does.
    async fn vm(&self, id: &str, power: &str, mut row: Value) {
        row["properties"] = json!({"provisioningState": "Succeeded", "extended":
            {"instanceView": {"powerState": {"code": format!("PowerState/{power}")}}}});
        self.db
            .query(&format!(
                "INSERT INTO ontology_resource (id, object_type, properties) \
                 VALUES ({}, 'Resource', {}::jsonb) \
                 ON CONFLICT (id) DO UPDATE SET properties = EXCLUDED.properties",
                pg_quote_literal(id),
                store::json_literal(&json!({"type": "compute.vm", "properties": row}))
            ))
            .await;
    }

    /// The executor's answer to the next execute request.
    fn answer(&self, status: u16, body: Value) {
        *self.executor.answer.lock().expect("answer") = Some((status, body));
    }

    /// Stores a finding the way the policy check does. Returns its id.
    async fn finding(&self, resource: &str, severity: &str) -> String {
        self.resource(resource).await;
        let id = self
            .db
            .scalar(&format!(
                "INSERT INTO ontology_finding (rule_id, resource_ref, severity, state, detected_at) \
                 VALUES ('{RULE}', '{resource}', '{severity}', 'open', now()) RETURNING id::text"
            ))
            .await;
        self.finding_change(&id, resource, severity, "opened").await;
        id
    }

    async fn finding_change(&self, id: &str, resource: &str, severity: &str, change: &str) {
        let mut client = PgWireClient::connect(&self.db.cfg).await.expect("connect");
        let change = json!({
            "change": change, "finding_id": id, "rule_id": RULE, "action_type": ACTION,
            "category": "security", "severity": severity, "resource_ref": resource,
            "resource_name": resource, "resource_type": "compute.vm", "reason": "tag_missing",
            "parameters": {"tag_name": "environment", "tag_value": "unassigned"},
        });
        remember_findings(&mut client, &[change]).await.expect("remember");
        client.terminate().await.expect("close");
    }

    async fn resolve(&self, id: &str, resource: &str) {
        self.db
            .query(&format!(
                "UPDATE ontology_finding SET state = 'resolved', resolved_at = now() \
                 WHERE id = '{id}'"
            ))
            .await;
        self.finding_change(id, resource, "low", "resolved").await;
    }

    /// Answers every open question like a person in the console does.
    async fn decide_all(&self, decision: &str) -> usize {
        let open = self
            .db
            .query(
                "SELECT value->>'approval_id' FROM state_kv \
                 WHERE key LIKE 'hil_park:%' AND value->>'status' = 'pending'",
            )
            .await;
        for row in &open {
            self.setting(
                &format!("console_v1:operations:hil_decision:{}", row[0]),
                &json!({"decision": decision, "reason": "checked", "actor": "person-1"}),
            )
            .await;
        }
        self.settle().await;
        open.len()
    }

    /// One person decides about one question.
    async fn decide(&self, id: &str, person: &str, decision: &str) {
        let key = format!("console_v1:operations:hil_decision:{id}");
        self.setting(&key, &json!({"decision": decision, "reason": "checked", "actor": person})).await;
        self.settle().await;
    }

    /// The questions that wait, as pairs of id and resource.
    async fn questions(&self) -> Vec<Vec<String>> {
        self.db
            .query(
                "SELECT value->>'approval_id', value->'action'->>'target_resource_ref' FROM state_kv \
                 WHERE key LIKE 'hil_park:%' AND value->>'status' = 'pending' ORDER BY 2, 1",
            )
            .await
    }

    async fn run_state(&self, resource: &str) -> String {
        self.db
            .scalar(&format!(
                "SELECT payload->>'state' FROM agent_event WHERE topic = 'object.action-run' \
                 AND payload->>'resource_ref' = '{resource}' ORDER BY seq DESC LIMIT 1"
            ))
            .await
    }

    async fn enforce(&self) {
        let mode = json!({"mode": "enforce"});
        self.setting(&agents::forseti::mode_key(ACTION), &mode).await;
        self.undo_was_seen(ACTION, "vm-1").await;
    }

    /// Heimdall saw the undo of this kind of change work.
    async fn undo_was_seen(&self, action: &str, resource: &str) {
        let parameters = json!({"tag_name": "a", "tag_value": "b", "retention_days": 14});
        let change = fdai_agents::change::plan(action, resource, &parameters).expect("plan");
        let kind = change.expect("change").undo_kind(resource).expect("kind");
        let payload = json!({"outcome": "undo_verified", "undo_kind": kind, "run_id": "run-before",
            "resource_ref": resource, "action_type": action});
        let id = format!("undo:{kind}:{resource}");
        self.publish(NewEvent::new(topic::RECOVERY_EFFECT_OBSERVATION, id.clone(), id, payload)).await;
    }

    /// Metrics from before the change and, when `after` is set, also from now on.
    async fn metrics(&self, resource: &str, after: bool) {
        let hours = if after { "generate_series(-1, 72)" } else { "generate_series(1, 72)" };
        self.db.query(&format!("INSERT INTO azure_telemetry_series (subscription_id, resource_id, \
            resource_type, metric_or_change_concept, valid_at, value) \
            SELECT 'sub-1', '{resource}', 'compute.vm', 'cpu_utilization', \
              now() - n * interval '1 hour', 20 + n % 3 FROM {hours} n")).await;
    }

    fn signal(&self, resource: &str, kind: &str, id: &str) -> IncomingSignal {
        IncomingSignal {
            resource_id: resource.into(),
            resource_type: "compute.vm".into(),
            change_kind: kind.into(),
            source: "test".into(),
            source_event_id: Some(id.into()),
            initiator: None,
            detail: None,
        }
    }

    /// Stores the cost of one complete day, the way the cost collector does.
    async fn costs(&self, scope: &str, amount: f64) {
        let row = crate::cost_collection::CostRow {
            day: crate::cost_collection::newest_complete_day(),
            service: String::from("Storage"),
            resource_arm_id: String::new(),
            currency: String::from("USD"),
            amount,
        };
        self.db.query(&crate::cost_collection::store_sql(scope, &[row])).await;
    }

    async fn send(&self, signal: IncomingSignal) {
        SignalSink::Runtime(self.runtime.clone()).send(&[signal]).await.expect("signal");
    }

    async fn sample(&self, resource: &str, concept: &str, hour: u32, values: &[f64]) {
        let payload = json!({
            "kind": "sample.metric", "resource_ref": resource, "resource_type": "compute.vm",
            "concept": concept, "hour": hour.to_string(), "values": values,
        });
        let key = format!("{resource}|{concept}|{hour}");
        self.publish(NewEvent::new(topic::EVENT, key.clone(), key, payload).ordered_by(resource))
            .await;
    }
}

macro_rules! agent_tests {
    ($($name:ident($lab:ident) $body:block)*) => {$(
        #[tokio::test]
        #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
        async fn $name() {
            with_test_database(|db| async move {
                let $lab = Lab::new(db).await;
                $body
            })
            .await;
        }
    )*};
}

mod closed_loops;
mod deleted_resources;
mod editions;
mod integrity;
mod presence;
mod safeguards;

agent_tests! {
    only_the_owner_publishes_a_topic_and_a_repeated_event_is_ignored(lab) {
        let event = || NewEvent::new(topic::VERDICT, "c", "same-key", json!({"kind": "other"}));
        let refused = lab.runtime.publish(AgentName::Thor, &[event()]).await;
        assert!(refused.is_err(), "Thor does not own verdicts");
        lab.publish(event()).await;
        lab.publish(event()).await;
        assert_eq!(lab.count(topic::VERDICT, "true").await, 1);
        let receivers = lab.db.query("SELECT agent FROM agent_event_delivery JOIN agent_event USING (seq) \
            WHERE topic = 'object.verdict' ORDER BY 1").await;
        assert_eq!(receivers.concat(), ["Bragi", "Odin", "Saga", "Thor"]);
    }

    a_stopped_process_loses_no_event_and_handles_none_twice(lab) {
        lab.publish(NewEvent::new(topic::VERDICT, "c", "k", json!({"kind": "cycle_summary"}))).await;
        // The first process stops while it holds a claimed event.
        let mut client = PgWireClient::connect(&lab.db.cfg).await.expect("connect");
        client.simple_query("BEGIN").await.expect("begin");
        assert!(store::claim(&mut client).await.expect("claim").is_some());
        drop(client);
        lab.settle().await;
        let audited = lab.db.scalar(
            "SELECT count(*) FROM audit_log WHERE entry->>'idempotency_key' = 'k'").await;
        assert_eq!(audited, "1");
    }

    a_failing_event_is_retried_then_set_aside_and_an_operator_can_redrive_it(lab) {
        // Mimir cannot read this candidate, whatever the number of attempts.
        let broken = json!({"kind": "adjust_rule", "candidate_id": "x"});
        lab.publish(NewEvent::new(topic::RULE_CANDIDATE, "c", "k", broken)).await;
        let state = "SELECT state || attempts FROM agent_event_delivery WHERE agent = 'Mimir'";
        for _ in 0..60 {
            lab.db.query("UPDATE agent_event_delivery SET next_attempt_at = now() \
                WHERE state = 'pending'").await;
            if !lab.runtime.run_next().await.expect("run") { break; }
        }
        assert_eq!(lab.db.scalar(state).await, "dead14");
        lab.tick_all().await;
        assert_eq!(lab.count(topic::AGENT_HEALTH,
            "payload->>'agent' = 'Mimir' AND payload->>'state' = 'degraded'").await, 1);
        let mut client = PgWireClient::connect(&lab.db.cfg).await.expect("connect");
        assert_eq!(store::redrive(&mut client, None).await.expect("redrive"), 1);
        assert_eq!(lab.db.scalar(state).await, "pending0");
    }

    events_of_one_resource_stay_in_order_while_others_continue(lab) {
        lab.settle().await;
        let before: i64 = lab.db.scalar("SELECT max(seq) FROM agent_event").await.parse().expect("seq");
        for n in 0..6 {
            let resource = if n % 2 == 0 { "r-even" } else { "r-odd" };
            let event = NewEvent::new(topic::VERDICT, "c", format!("k{n}"), json!({"kind": "x"}));
            lab.publish(event.ordered_by(resource)).await;
        }
        let mut first = PgWireClient::connect(&lab.db.cfg).await.expect("connect");
        let mut second = PgWireClient::connect(&lab.db.cfg).await.expect("connect");
        first.simple_query("BEGIN").await.expect("begin");
        second.simple_query("BEGIN").await.expect("begin");
        let mut keys = BTreeSet::new();
        for client in [&mut first, &mut second] {
            for _ in 0..4 {
                let claimed = store::claim(client).await.expect("claim").expect("event");
                keys.insert((claimed.agent, claimed.event.ordering_key, claimed.event.seq));
                // Hide the claimed row from this transaction's next claim.
                client.simple_query(&format!(
                    "UPDATE agent_event_delivery SET next_attempt_at = 'infinity' \
                     WHERE agent = '{}' AND seq = {}", claimed.agent, claimed.event.seq,
                )).await.expect("hide");
            }
        }
        // Four receivers and two resources: only the first event of each pair was available.
        assert!(keys.iter().all(|(_, _, seq)| *seq <= before + 2), "{keys:?}");
        assert_eq!(keys.len(), 8);
    }

    a_shadow_finding_goes_from_judgment_to_a_closed_case_without_a_change(lab) {
        lab.finding("vm-1", "medium").await;
        lab.settle().await;
        assert_eq!(lab.run_state("vm-1").await, "awaiting_approval");
        assert_eq!(lab.decide_all("approve").await, 1);
        assert_eq!(lab.run_state("vm-1").await, "recorded");
        assert_eq!(lab.executor.called("/execute"), 0);
        let case = lab.db.query(
            "SELECT outcome_label, metadata->>'person_decided', \
             jsonb_array_length(metadata->'steps') > 5 FROM case_history").await;
        assert_eq!(case, [["agreed_in_shadow", "true", "t"]]);
        assert_eq!(lab.db.scalar("SELECT value->>'total' FROM agent_state \
            WHERE agent = 'Norns' AND key LIKE 'experience:%'").await, "1");
    }

    an_approved_change_runs_once_and_heimdall_confirms_its_effect(lab) {
        lab.enforce().await;
        let id = lab.finding("vm-1", "high").await;
        lab.settle().await;
        assert_eq!(lab.executor.called("/execute"), 0, "nothing runs before the approval");
        lab.decide_all("approve").await;
        assert_eq!(lab.run_state("vm-1").await, "executed");
        lab.resolve(&id, "vm-1").await;
        lab.settle().await;
        assert_eq!(lab.run_state("vm-1").await, "succeeded");
        assert_eq!(lab.executor.called("/execute"), 1);
        assert_eq!(lab.executor.called("/verify-effect"), 1);
        assert_eq!(lab.db.scalar("SELECT outcome_label FROM case_history").await, "succeeded");
        // A case goes after its end date, but not while somebody has to keep it.
        lab.db.query("UPDATE case_history SET retention_until = now() - interval '31 days', \
            deletion_due_at = now() - interval '1 day', legal_hold = true, legal_hold_ref = 'x'").await;
        lab.settle().await;
        assert_eq!(lab.db.scalar("SELECT count(*) FROM case_history").await, "1");
        lab.db.query("UPDATE case_history SET legal_hold = false, legal_hold_ref = NULL").await;
        lab.settle().await;
        assert_eq!(lab.db.scalar("SELECT (SELECT count(*) FROM case_history) \
            + (SELECT count(*) FROM case_history_revision)").await, "0");
        assert_eq!(lab.db.scalar("SELECT count(*) FROM agent_state \
            WHERE key LIKE 'lock:%'").await, "0");
        let observed = lab.db.query("SELECT outcome, receipt->>'resource_ref', receipt->>'action_type' \
            FROM independent_effect_observation").await;
        assert_eq!(observed, [["verified", "vm-1", ACTION]]);
        let asked = lab.db.query("SELECT action_kind, actor FROM audit_log \
            WHERE action_kind LIKE 'hil.%' ORDER BY seq").await;
        assert_eq!(asked, [["hil.requested", "Var"], ["hil.approved", "Var"]]);
    }

    the_approved_values_reach_the_executor_unchanged(lab) {
        lab.enforce().await;
        lab.finding("vm-1", "medium").await;
        lab.settle().await;
        let summary = lab.db.scalar("SELECT value->'approval_context'->>'summary' FROM state_kv \
            WHERE key LIKE 'hil_park:%'").await;
        assert!(summary.contains("tag environment from nothing to unassigned"), "{summary}");
        lab.decide_all("approve").await;
        let expected = json!({"tag_name": "environment", "tag_value": "unassigned"});
        let calls = lab.executor.calls.lock().expect("calls").clone();
        let sent: Vec<_> = calls.iter().filter(|(path, _)| path.ends_with("/execute")).collect();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].1["parameters"], expected);
        let approved = lab.db.scalar("SELECT payload->'parameters' FROM agent_event \
            WHERE topic = 'object.approval' AND payload->>'decision' = 'approved'").await;
        assert_eq!(fdai_http_runtime::serde_json::from_str::<Value>(&approved).expect("parameters"), expected);
    }

    a_change_that_is_already_in_place_ends_without_an_effect_check(lab) {
        lab.enforce().await;
        *lab.executor.answer.lock().expect("answer") = Some((200, json!({
            "execution_id": "exec-1", "status": "no_change_needed", "provider_effect_applied": false,
        })));
        lab.finding("vm-1", "medium").await;
        lab.settle().await;
        lab.decide_all("approve").await;
        assert_eq!(lab.run_state("vm-1").await, "superseded");
    }

    a_target_that_the_executor_holds_delays_the_change(lab) {
        lab.enforce().await;
        *lab.executor.answer.lock().expect("answer") =
            Some((409, json!({"error": "logical_target_locked"})));
        lab.finding("vm-1", "medium").await;
        lab.settle().await;
        lab.decide_all("approve").await;
        assert_eq!(lab.run_state("vm-1").await, "executed", "a later try succeeds");
        assert_eq!(lab.count(topic::ACTION_RUN, "payload->>'state' = 'held'").await, 1);
        assert_eq!(lab.executor.called("/execute"), 2);
    }

    a_change_without_effect_is_rolled_back_and_people_are_told(lab) {
        lab.enforce().await;
        lab.finding("vm-1", "high").await;
        lab.settle().await;
        lab.decide_all("approve").await;
        let mut later = Lab { runtime: lab.runtime.clone(), executor: Arc::clone(&lab.executor), apps: Arc::clone(&lab.apps), db: lab.db };
        later.runtime.clock_offset_s = 3600;
        later.observed(-3600).await;
        later.settle().await;
        assert_eq!(later.run_state("vm-1").await, "rolled_back");
        assert_eq!(later.executor.called("/rollback"), 1);
        assert_eq!(later.count(topic::ISSUE, "payload->>'title' LIKE '%rolled back%'").await, 1);
        assert_eq!(later.count(topic::HANDOFF_ESCALATION,
            "payload->>'cause_topic' = 'object.issue'").await, 1);
    }

    a_change_waits_for_the_activation_and_an_old_approval_does_not_count(lab) {
        lab.enforce().await;
        lab.answer(403, json!({"error": "typed_mutation_entitlement_required"}));
        lab.finding("vm-1", "medium").await;
        lab.settle().await;
        lab.decide_all("approve").await;
        lab.settle().await;
        let held = "payload->>'hold_reason' = 'installation_not_activated' AND payload->>'state' = 'held'";
        assert_eq!(lab.count(topic::ACTION_RUN, held).await, 1);
        assert_eq!(lab.count(topic::ACTION_RUN, "payload->>'state' = 'failed'").await, 0);
        assert_eq!(lab.run_state("vm-1").await, "executed", "the next try is allowed");

        let stop = |stopped: bool| json!({"stopped": stopped, "actor": "owner", "reason": "test"});
        lab.runtime.set_kill_switch(&stop(true)).await.expect("stop");
        lab.finding("vm-2", "medium").await;
        lab.settle().await;
        lab.decide_all("approve").await;
        assert_eq!(lab.run_state("vm-2").await, "held");
        lab.db.query("UPDATE agent_state SET value = value || '{\"approved_s\": 1}' \
            WHERE key LIKE 'run:%' AND value->>'resource_ref' = 'vm-2'").await;
        lab.runtime.set_kill_switch(&stop(false)).await.expect("allow");
        lab.settle().await;
        assert_eq!(lab.run_state("vm-2").await, "expired");
        assert_eq!(lab.executor.called("/execute"), 2);
    }

    a_good_change_is_not_undone_when_azure_did_not_show_the_setting(lab) {
        const ACCOUNT: &str = "scope-1/providers/microsoft.storage/storageaccounts/st1";
        let action = "remediate.enable-backup-protection";
        lab.setting(&agents::forseti::mode_key(action), &json!({"mode": "enforce"})).await;
        for (known, outcome) in [(json!({}), "not_measurable"),
            (json!({"blob_soft_delete_enabled": false}), "not_observed")] {
            lab.resource(ACCOUNT).await;
            lab.db.query(&format!("UPDATE ontology_resource SET properties = jsonb_build_object( \
                'type', 'compute.vm', 'properties', jsonb_build_object('properties', \
                jsonb_build_object('fdaiObservedSettings', '{known}'::jsonb))) WHERE id = '{ACCOUNT}'")).await;
            let finding = lab.db.scalar(&format!("INSERT INTO ontology_finding \
                (rule_id, resource_ref, severity, state, detected_at) \
                VALUES ('{RULE}', '{ACCOUNT}', 'high', 'open', now()) RETURNING id::text")).await;
            let run = json!({"run_id": outcome, "resource_ref": ACCOUNT, "action_type": action,
                "finding_id": finding, "correlation_id": outcome,
                "parameters": {"retention_days": 14}, "deadline_s": 0});
            lab.db.query(&format!("INSERT INTO agent_state (agent, key, value) \
                VALUES ('Heimdall', 'effect:{outcome}', '{run}')")).await;
            lab.settle().await;
            let seen = format!("payload->>'run_id' = '{outcome}' AND payload->>'outcome' = '{outcome}'");
            assert_eq!(lab.count(topic::RECOVERY_EFFECT_OBSERVATION, &seen).await, 1, "{outcome}");
        }
    }

    an_executor_outage_delays_a_change_but_does_not_repeat_it(lab) {
        lab.enforce().await;
        lab.finding("vm-1", "medium").await;
        lab.settle().await;
        *lab.executor.outages.lock().expect("outages") = 1;
        lab.db.query("INSERT INTO state_kv (key, value, updated_at) \
            SELECT 'console_v1:operations:hil_decision:' || (value->>'approval_id'), \
              '{\"decision\": \"approve\", \"actor\": \"person-1\"}', now() \
            FROM state_kv WHERE key LIKE 'hil_park:%'").await;
        lab.tick_all().await;
        while lab.runtime.run_next().await.expect("run") {}
        assert_eq!(lab.run_state("vm-1").await, "held");
        lab.settle().await;
        assert_eq!(lab.run_state("vm-1").await, "executed");
        assert_eq!(lab.executor.called("/execute"), 1);
    }

    the_kill_switch_and_a_stopped_agent_hold_every_change(lab) {
        lab.enforce().await;
        let stop = |stopped: bool| json!({"stopped": stopped, "actor": "owner", "reason": "test"});
        lab.runtime.set_kill_switch(&stop(true)).await.expect("stop");
        lab.finding("vm-1", "medium").await;
        lab.settle().await;
        lab.decide_all("approve").await;
        assert_eq!(lab.run_state("vm-1").await, "held");
        assert_eq!(lab.executor.called("/dry-run"), 1, "only the one before the question");
        assert_eq!(lab.executor.called("/execute"), 0);
        lab.runtime.set_kill_switch(&stop(false)).await.expect("allow");
        lab.settle().await;
        assert_eq!(lab.run_state("vm-1").await, "executed");
        assert_eq!(lab.db.scalar("SELECT count(*) FROM audit_log \
            WHERE action_kind LIKE 'governance.changes_%'").await, "2");
    }

    a_change_that_takes_long_is_continued_and_never_starts_over(lab) {
        lab.enforce().await;
        lab.answer(202, json!({"execution_id": "exec-1", "status": "dispatching"}));
        let id = lab.finding("vm-1", "medium").await;
        lab.settle().await;
        lab.decide_all("approve").await;
        // The finding is already gone, but the change still belongs to somebody.
        assert_eq!(lab.count(topic::ACTION_RUN, "payload->>'state' = 'executing'").await, 1);
        assert_eq!(lab.run_state("vm-1").await, "executed");
        let calls = lab.executor.calls.lock().expect("calls").clone();
        let sent: Vec<_> = calls.iter().filter(|(path, _)| path.ends_with("/execute")).collect();
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[0].1, sent[1].1, "the same request asks how far the change is");
        assert_eq!(lab.executor.called("/dry-run"), 2, "before the question and before the change");
        lab.resolve(&id, "vm-1").await;
        lab.settle().await;
        assert_eq!(lab.run_state("vm-1").await, "succeeded");
    }

    without_a_rule_the_inventory_must_show_the_new_value(lab) {
        lab.setting(&agents::forseti::mode_key("ops.start-vm"), &json!({"mode": "enforce"})).await;
        lab.undo_was_seen("ops.start-vm", VM).await;
        lab.metrics(VM, true).await;
        lab.vm(VM, "deallocated", json!({})).await;
        lab.answer(200, json!({"execution_id": "exec-1", "provider_effect_applied": true,
            "value_before": "deallocated", "value_after": "running"}));
        lab.setting("hil_park:ask-1", &json!({
            "approval_id": "ask-1", "status": "pending", "submitter_oid": "person-2",
            "correlation_id": "ask-1", "action_type": "ops.start-vm", "severity": "medium",
            "action": {"target_resource_ref": VM},
            "approval_context": {"origin": "incident-action-launchpad", "reason": "asked"},
        })).await;
        lab.decide_all("approve").await;
        assert_eq!(lab.run_state(VM).await, "awaiting_approval", "the person saw no dry run yet");
        assert_eq!(lab.executor.called("/execute"), 0);
        assert_eq!(lab.decide_all("approve").await, 1);
        assert_eq!(lab.run_state(VM).await, "executed", "the inventory still shows the old state");
        lab.vm(VM, "running", json!({})).await;
        lab.settle().await;
        assert_eq!(lab.run_state(VM).await, "executed", "Heimdall still watches the machine");
        let mut later = lab;
        later.runtime.clock_offset_s = 700;
        later.observed(-700).await;
        later.settle().await;
        assert_eq!(later.run_state(VM).await, "succeeded");
        assert_eq!(later.db.scalar("SELECT outcome FROM independent_effect_observation").await, "verified");
    }

    a_resource_that_gets_worse_after_the_change_is_restored(lab) {
        lab.setting(&agents::forseti::mode_key("ops.deallocate-vm"), &json!({"mode": "enforce"})).await;
        lab.undo_was_seen("ops.deallocate-vm", VM).await;
        lab.metrics(VM, true).await;
        lab.vm(VM, "running", json!({})).await;
        lab.answer(200, json!({"execution_id": "exec-1", "provider_effect_applied": true,
            "value_before": "running", "value_after": "deallocated"}));
        lab.setting("hil_park:ask-1", &json!({
            "approval_id": "ask-1", "status": "pending", "submitter_oid": "person-2",
            "correlation_id": "ask-1", "action_type": "ops.deallocate-vm", "severity": "medium",
            "action": {"target_resource_ref": VM},
            "approval_context": {"origin": "incident-action-launchpad", "reason": "asked"},
        })).await;
        lab.decide_all("approve").await;
        lab.decide_all("approve").await;
        lab.vm(VM, "deallocated", json!({})).await;
        lab.settle().await;
        assert_eq!(lab.run_state(VM).await, "executed");
        // Somebody attacks the machine. Turning it on again would not help.
        for n in 0..3 {
            lab.send(lab.signal(VM, "defender_threat", &format!("s{n}"))).await;
        }
        lab.settle().await;
        assert_eq!(lab.run_state(VM).await, "executed");
        lab.send(lab.signal(VM, "anomaly", "after")).await;
        lab.settle().await;
        lab.settle().await;
        assert_eq!(lab.run_state(VM).await, "rolled_back");
        assert_eq!(lab.executor.called("/rollback"), 1);
        assert_eq!(lab.count(topic::RECOVERY_EFFECT_OBSERVATION, "payload->>'outcome' = 'got_worse'").await, 1);
        assert_eq!(lab.db.scalar("SELECT outcome_label FROM case_history \
            WHERE outcome_label = 'rolled_back'").await, "rolled_back");
    }

    an_approval_ends_when_the_action_type_goes_back_to_shadow_mode(lab) {
        lab.enforce().await;
        lab.finding("vm-1", "medium").await;
        lab.settle().await;
        lab.setting(&agents::forseti::mode_key(ACTION), &json!({"mode": "shadow"})).await;
        lab.decide_all("approve").await;
        assert_eq!(lab.run_state("vm-1").await, "superseded");
        assert_eq!(lab.executor.called("/execute"), 0);
    }

    an_old_inventory_never_undoes_a_change(lab) {
        lab.enforce().await;
        lab.finding("vm-1", "medium").await;
        lab.settle().await;
        lab.decide_all("approve").await;
        let mut later = lab;
        later.runtime.clock_offset_s = 3600;
        later.settle().await;
        assert_eq!(later.run_state("vm-1").await, "unverified");
        assert_eq!(later.executor.called("/rollback"), 0);
    }

    a_drill_restores_the_resource_and_counts_its_problems(lab) {
        const DRILL: &str = "tool.run-chaos-experiment";
        lab.setting(&agents::forseti::mode_key(DRILL), &json!({"mode": "enforce"})).await;
        let row = |count: i64| json!({"tags": {"fdai-drill": "allowed"}, "sku": {"capacity": count}});
        lab.vm(SCALE_SET, "", row(3)).await;
        lab.db.query("UPDATE agent_state SET value = '{\"at_s\": 1}' \
            WHERE agent = 'Loki' AND key = 'drill'").await;
        lab.answer(200, json!({"execution_id": "exec-1", "provider_effect_applied": true,
            "value_before": 3, "value_after": 2}));
        lab.settle().await;
        assert_eq!(lab.run_state(SCALE_SET).await, "awaiting_approval");
        let summary = lab.db.scalar("SELECT value->'approval_context'->>'summary' FROM state_kv \
            WHERE key LIKE 'hil_park:%'").await;
        assert!(summary.contains("restores it afterwards"), "{summary}");
        lab.metrics(SCALE_SET, true).await;
        lab.decide_all("approve").await;
        assert_eq!(lab.run_state(SCALE_SET).await, "executed");
        lab.vm(SCALE_SET, "", row(2)).await;
        lab.send(lab.signal(SCALE_SET, "anomaly", "during")).await;
        lab.settle().await;
        assert_eq!(lab.run_state(SCALE_SET).await, "executed", "the drill still runs");
        let mut later = lab;
        later.runtime.clock_offset_s = 700;
        later.settle().await;
        assert_eq!(later.run_state(SCALE_SET).await, "succeeded");
        assert_eq!(later.executor.called("/rollback"), 1);
        assert_eq!(later.count(topic::ANOMALY, "payload->>'severity' = 'low'").await, 1);
        assert_eq!(later.db.scalar("SELECT value->>'failed' FROM agent_state \
            WHERE agent = 'Loki' AND key LIKE 'resilience:%'").await, "1");
        assert_eq!(later.db.scalar("SELECT count(*) FROM agent_state \
            WHERE agent = 'Forseti' AND key LIKE 'disputed:%'").await, "0");
    }

    a_drill_that_a_person_asked_for_is_restored_too(lab) {
        const DRILL: &str = "tool.run-chaos-experiment";
        lab.setting(&agents::forseti::mode_key(DRILL), &json!({"mode": "enforce"})).await;
        lab.vm(SCALE_SET, "", json!({"sku": {"capacity": 3}})).await;
        lab.answer(200, json!({"execution_id": "exec-1", "provider_effect_applied": true,
            "value_before": 3, "value_after": 2}));
        lab.setting("hil_park:ask-1", &json!({
            "approval_id": "ask-1", "status": "pending", "submitter_oid": "person-2",
            "correlation_id": "ask-1", "action_type": DRILL, "severity": "medium",
            "action": {"target_resource_ref": SCALE_SET},
            "approval_context": {"origin": "incident-action-launchpad", "reason": "asked"},
        })).await;
        lab.decide_all("approve").await;
        assert_eq!(lab.run_state(SCALE_SET).await, "awaiting_approval");
        lab.metrics(SCALE_SET, true).await;
        lab.decide_all("approve").await;
        assert_eq!(lab.run_state(SCALE_SET).await, "executed");
        lab.vm(SCALE_SET, "", json!({"sku": {"capacity": 2}})).await;
        let mut later = lab;
        later.runtime.clock_offset_s = 700;
        later.settle().await;
        assert_eq!(later.run_state(SCALE_SET).await, "succeeded");
        assert_eq!(later.executor.called("/rollback"), 1);
    }

    once_a_month_a_real_undo_is_rehearsed_where_the_owner_allows_it(lab) {
        lab.enforce().await;
        let due = "UPDATE agent_state SET value = '{\"at_s\": 1}' \
            WHERE agent = 'Loki' AND key = 'rehearsal'";
        lab.db.query(due).await;
        lab.settle().await;
        assert_eq!(lab.count(topic::CHAOS_EXPERIMENT, "true").await, 0, "nobody allowed it");
        lab.vm(VM, "running", json!({"tags": {"fdai-drill": "allowed"}})).await;
        lab.answer(200, json!({"execution_id": "exec-1", "provider_effect_applied": true,
            "value_before": null, "value_after": "round-1"}));
        lab.db.query(due).await;
        lab.settle().await;
        lab.decide_all("approve").await;
        assert_eq!(lab.run_state(VM).await, "executed");
        lab.vm(VM, "running", json!({"tags":
            {"fdai-drill": "allowed", "fdai-undo-rehearsal": "round-1"}})).await;
        lab.settle().await;
        assert_eq!(lab.run_state(VM).await, "succeeded");
        assert_eq!(lab.executor.called("/rollback"), 1);
        assert_eq!(lab.count(topic::ROLLBACK, "payload->>'state' = 'requested'").await, 1);
    }

    the_undo_rehearsal_also_covers_a_change_of_size(lab) {
        const SCALE_OUT: &str = "ops.scale-out";
        lab.setting(&agents::forseti::mode_key(SCALE_OUT), &json!({"mode": "enforce"})).await;
        lab.vm(SCALE_SET, "", json!({"tags": {"fdai-drill": "allowed"}, "sku": {"capacity": 2}})).await;
        lab.answer(200, json!({"execution_id": "exec-1", "provider_effect_applied": true,
            "value_before": 2, "value_after": 3}));
        // The change of the size has its turn in every other round.
        let round: i64 = lab.db.scalar("SELECT floor(extract(epoch FROM now()) / 2592000)").await
            .parse().expect("round");
        let mut later = lab;
        later.runtime.clock_offset_s = if round % 2 == 0 { 30 * 24 * 3600 } else { 0 };
        later.settle().await;
        later.db.query("UPDATE agent_state SET value = '{\"at_s\": 1}' \
            WHERE agent = 'Loki' AND key = 'rehearsal'").await;
        later.settle().await;
        assert_eq!(later.count(topic::CHAOS_EXPERIMENT, "payload->>'kind' = 'undo_rehearsal' \
            AND payload->>'action_type' = 'ops.scale-out'").await, 1);
        assert_eq!(later.run_state(SCALE_SET).await, "awaiting_approval");
    }

    the_runtime_policy_of_an_owner_stops_changes_and_sets_the_deadline(lab) {
        lab.enforce().await;
        let policy = |profile: &str| json!({"revision": 2, "changes":
            {"autonomy_profile": profile, "approval_expiry_min": 60}});
        lab.setting("settings:runtime:v1", &policy("strict-readonly")).await;
        lab.finding("vm-1", "medium").await;
        lab.settle().await;
        assert_eq!(lab.db.scalar("SELECT ((value->'approval_context'->>'expires_at')::timestamptz \
            - now()) <= interval '60 minutes' FROM state_kv WHERE key LIKE 'hil_park:%'").await, "t");
        lab.decide_all("approve").await;
        assert_eq!(lab.run_state("vm-1").await, "held", "read-only stops an approved change too");
        lab.setting("settings:runtime:v1", &policy("multi-operator-shadow")).await;
        lab.settle().await;
        assert_ne!(lab.run_state("vm-1").await, "held");
    }

    odin_reviews_the_week_and_people_read_it(lab) {
        lab.finding("vm-1", "medium").await;
        lab.settle().await;
        lab.decide_all("reject").await;
        let due = "UPDATE agent_state SET value = '{\"at_s\": 1}' WHERE agent = 'Odin' AND key = 'review'";
        lab.db.query(due).await;
        lab.settle().await;
        assert_eq!(lab.count(topic::PORTFOLIO_REVIEW, "payload->'proposals' = '1' \
            AND payload->'answers' = '{\"rejected\": 1}' \
            AND payload ? 'median_minutes_to_answer'").await, 1);
        let told = "SELECT value->>'observation' FROM state_kv WHERE key LIKE 'runtime:operational-alert:%'";
        assert!(lab.db.scalar(told).await.contains("The agents proposed 1 changes"));
        lab.db.query(due).await;
        lab.settle().await;
        assert_eq!(lab.count(topic::PORTFOLIO_REVIEW, "true").await, 1, "one review for each week");
    }

    a_new_expensive_service_is_a_cost_peak(lab) {
        let row = |days_ago: u64, service: &str, amount: f64| crate::cost_collection::CostRow {
            day: crate::observation_campaign_collectors::utc_date_days_ago_iso(days_ago)[..10].into(),
            service: service.into(), resource_arm_id: String::new(), currency: "USD".into(), amount,
        };
        let mut rows: Vec<_> = (2..22).map(|day| row(day, "Storage", 10.0)).collect();
        rows.push(row(2, "GPU", 90.0));
        lab.db.query(&crate::cost_collection::store_sql("sub-1", &rows)).await;
        lab.settle().await;
        assert_eq!(lab.count(topic::COST_ANOMALY, "payload->>'service' = 'GPU' \
            AND payload->>'severity' = 'high' AND payload->'expected_amount' = '0.0'").await, 1);
        assert_eq!(lab.count(topic::COST_ANOMALY, "true").await, 1);
    }

    a_budget_is_set_by_an_owner_and_reported_once_when_it_is_used_up(lab) {
        let budget = |monthly: f64| json!({"scope": "sub-1", "currency": "USD", "monthly": monthly,
            "actor": "owner-1", "reason": "test"});
        let refused = lab.runtime.set_budget(&budget(10.0)).await.expect_err("no cost data yet");
        assert_eq!(refused.1, "unknown_cost_scope");
        let spend = json!({"scope": "sub-1", "currency": "USD", "month": "2026-12", "spent": 40.0});
        lab.db.query(&format!("INSERT INTO agent_state (agent, key, value) \
            VALUES ('Njord', 'spend:sub-1|USD', '{spend}')")).await;
        lab.runtime.set_budget(&budget(10.0)).await.expect("stored");
        let shown = lab.runtime.controls().await.expect("controls")["budgets"].clone();
        assert_eq!(shown[0]["monthly"], 10.0, "{shown}");
        assert_eq!(shown[0]["actor"], "owner-1");
        lab.costs("sub-1", 4000.0).await;
        lab.costs("sub-1", 40.0).await;
        lab.costs("sub-1", 40.0).await;
        let stored = "SELECT (SELECT count(*) FROM cost_observation), (SELECT sum(amount)::int FROM \
            cost_observation_current JOIN cost_observation USING (observation_id))";
        assert_eq!(lab.db.query(stored).await, [["2", "40"]], "a corrected amount replaces the first");
        lab.settle().await;
        let first_days = lab.db.scalar("SELECT extract(day FROM now() AT TIME ZONE 'UTC') < 3").await;
        let expected = if first_days == "t" { 0 } else { 1 };
        assert_eq!(lab.count(topic::COST_ANOMALY, "payload->>'state' = 'used_up'").await, expected);
        assert_eq!(lab.count(topic::VERDICT, "payload->>'rule_id' = 'signal.budget'").await, expected);
        lab.db.query("UPDATE agent_state SET value = '{\"at_s\": 0}' WHERE key = 'budget-check'").await;
        lab.settle().await;
        assert_eq!(lab.count(topic::COST_ANOMALY, "true").await, expected, "reported once");
        lab.runtime.set_budget(&budget(0.0)).await.expect("removed");
        let shown = lab.runtime.controls().await.expect("controls")["budgets"].clone();
        assert!(shown[0]["monthly"].is_null(), "{shown}");
    }

    a_resolved_finding_withdraws_its_question(lab) {
        let id = lab.finding("vm-1", "medium").await;
        lab.settle().await;
        lab.resolve(&id, "vm-1").await;
        lab.settle().await;
        assert_eq!(lab.run_state("vm-1").await, "superseded");
        assert_eq!(lab.db.scalar("SELECT value->>'status' FROM state_kv \
            WHERE key LIKE 'hil_park:%'").await, "cancelled");
    }

    an_unanswered_question_expires(lab) {
        lab.finding("vm-1", "medium").await;
        lab.settle().await;
        let mut later = lab;
        later.runtime.clock_offset_s = 73 * 3600;
        later.settle().await;
        assert_eq!(later.run_state("vm-1").await, "expired");
    }

    refusals_teach_the_agents_and_an_activated_rule_changes_the_next_judgment(lab) {
        for n in 0..5 {
            lab.finding(&format!("vm-{n}"), "low").await;
        }
        lab.settle().await;
        assert_eq!(lab.decide_all("reject").await, 5);
        assert_eq!(lab.count(topic::PATTERN, "payload->>'effect' = 'stop_proposing'").await, 1);
        assert_eq!(lab.count(topic::RULE, "true").await, 0, "a person must activate the change");
        assert_eq!(lab.count(topic::POLICY_ACTIVATION_REQUEST,
            "payload->'what_if' @> '{\"verdicts\": 5, \"not_proposed\": 5}'").await, 1);
        assert_eq!(lab.decide_all("approve").await, 1);
        assert_eq!(lab.count(topic::RULE, "payload->>'state' = 'active'").await, 1);
        lab.finding("vm-new", "low").await;
        lab.settle().await;
        let route = lab.db.query("SELECT payload->>'route', payload->'route_reasons'->>0 \
            FROM agent_event WHERE topic = 'object.verdict' \
            AND payload->>'resource_ref' = 'vm-new' ORDER BY seq DESC LIMIT 1").await;
        assert_eq!(route, [["abstain", "learned_people_refuse"]]);

        // An owner can turn the rule off again. Forseti then proposes the change as before.
        let rules = lab.runtime.controls().await.expect("controls")["learned_rules"].clone();
        assert_eq!((rules.as_array().map(Vec::len), &rules[0]["effect"]), (Some(1), &json!("stop_proposing")));
        let off = json!({"id": rules[0]["id"], "actor": "owner", "reason": "a new team"});
        assert_eq!(lab.runtime.withdraw_rule(&json!({"id": "x", "actor": "a", "reason": "b"})).await
            .expect_err("id").1, "invalid_request");
        lab.runtime.withdraw_rule(&off).await.expect("withdrawn");
        assert_eq!(lab.runtime.withdraw_rule(&off).await.expect_err("twice").1, "rule_not_in_use");
        lab.settle().await;
        assert_eq!(lab.run_state("vm-new").await, "awaiting_approval", "judged again");
        assert_eq!(lab.count(topic::POLICY, "payload->>'action_kind' = 'governance.rule_withdrawn' \
            AND payload->>'actor' = 'owner'").await, 1);
        assert_eq!(lab.runtime.controls().await.expect("controls")["learned_rules"], json!([]));
    }

    promotion_needs_shadow_evidence_and_then_judges_open_findings_again(lab) {
        let enforce =
            json!({"action_type": ACTION, "mode": "enforce", "actor": "owner", "reason": "ready"});
        let refused = lab.runtime.set_action_mode(&enforce).await.expect_err("no evidence");
        assert_eq!(refused.1, "not_enough_shadow_evidence");
        lab.finding("vm-1", "medium").await;
        lab.finding("vm-2", "medium").await;
        lab.settle().await;
        lab.decide_all("approve").await;
        let other = json!({"action_type": "remediate.right-size", "mode": "enforce", "actor": "owner",
            "reason": "ready"});
        let refused = lab.runtime.set_action_mode(&other).await.expect_err("nobody can do it");
        assert_eq!(refused.1, "no_executor_for_action");
        let refused = lab.runtime.set_action_mode(&enforce).await.expect_err("too early");
        assert!(refused.2.contains("2 shadow cases in 0 days"), "{}", refused.2);
        lab.db.query("UPDATE case_history SET created_at = created_at - interval '15 days'").await;
        let controls = lab.runtime.controls().await.expect("controls");
        let row = controls["actions"].as_array().and_then(|rows| {
            rows.iter().find(|row| row["action_type"] == ACTION)
        });
        let row = row.expect("the action type is listed");
        assert_eq!((&row["decided"], &row["shadow_days"], &row["ready"]),
            (&json!(2), &json!(15), &json!(true)));
        lab.runtime.set_action_mode(&enforce).await.expect("promoted");
        lab.undo_was_seen(ACTION, "vm-1").await;
        lab.settle().await;
        assert_eq!(lab.run_state("vm-1").await, "awaiting_approval");
        lab.decide_all("approve").await;
        assert_eq!(lab.executor.called("/execute"), 2);
    }

    a_person_cannot_approve_their_own_request(lab) {
        let park = |id: &str, by: &str| (format!("hil_park:{id}"), json!({
            "approval_id": id, "status": "pending", "submitter_oid": by, "correlation_id": id,
            "action_type": ACTION, "severity": "medium",
            "action": {"target_resource_ref": format!("vm-{id}")},
            "approval_context": {"origin": "incident-action-launchpad", "reason": "asked"},
        }));
        for (key, value) in [park("own", "person-1"), park("other", "person-2")] {
            lab.setting(&key, &value).await;
        }
        lab.decide_all("approve").await;
        assert_eq!(lab.run_state("vm-other").await, "recorded");
        assert_eq!(lab.count(topic::ACTION_RUN, "payload->>'resource_ref' = 'vm-own'").await, 0);
        assert_eq!(lab.questions().await, [["own", "vm-own"]], "another person can still approve");
        assert!(lab.db.scalar("SELECT value->'approval_context'->>'summary' FROM state_kv \
            WHERE key = 'hil_park:own'").await.contains("Another person"));
        lab.decide("own", "person-3", "approve").await;
        assert_eq!(lab.run_state("vm-own").await, "recorded");
    }

    a_problem_that_happens_now_does_not_wait_behind_many_small_questions(lab) {
        for number in 0..22 {
            lab.finding(&format!("small-{number}"), "low").await;
        }
        lab.settle().await;
        assert_eq!(lab.questions().await.len(), 20);
        // What the agents learned from such problems is a proposal, and it can wait.
        let learned = json!({"candidate_id": "learned", "rule_id": "signal.forecast.error_count",
            "kind": "forecast_accuracy", "effect": "require_approval", "severity": "medium"});
        lab.publish(NewEvent::new(topic::POLICY_ACTIVATION_REQUEST, "learned", "learned", learned)).await;
        lab.settle().await;
        assert_eq!(lab.questions().await.len(), 20);
        lab.finding("severe", "high").await;
        let payload = json!({"resource_ref": SCALE_SET, "symptom": "metric_stress_critical",
            "severity": "medium"});
        lab.publish(NewEvent::new(topic::ANOMALY, "now", "now", payload).ordered_by(SCALE_SET)).await;
        lab.settle().await;
        let asked: Vec<_> = lab.questions().await.into_iter().map(|row| row[1].clone()).collect();
        assert_eq!(asked.len(), 22, "{asked:?}");
        assert!(["severe", SCALE_SET].iter().all(|name| asked.iter().any(|asked| asked == name)));
    }

    a_change_that_nobody_can_undo_needs_two_different_people(lab) {
        lab.setting("hil_park:ask-1", &json!({
            "approval_id": "ask-1", "status": "pending", "submitter_oid": "person-9",
            "correlation_id": "ask-1", "action_type": "ops.flush-cache", "severity": "medium",
            "action": {"target_resource_ref": "cache-1"},
            "approval_context": {"origin": "incident-action-launchpad", "reason": "asked"},
        })).await;
        for person in ["person-1", "person-1", "person-9"] {
            lab.decide("ask-1", person, "approve").await;
            assert_eq!(lab.count(topic::ACTION_RUN, "true").await, 0, "{person}");
        }
        lab.decide("ask-1", "person-2", "approve").await;
        assert_eq!(lab.run_state("cache-1").await, "recorded");
        assert_eq!(lab.count(topic::APPROVAL, "payload->>'decision' = 'approved' \
            AND payload->'approvers' = '[\"person-1\", \"person-2\"]'").await, 1);
    }

    a_proposal_that_nobody_can_undo_waits_for_the_second_person(lab) {
        lab.enforce().await;
        lab.db.query(&format!("UPDATE state_kv SET value = jsonb_build_object('action_types', \
            (SELECT jsonb_agg(CASE WHEN entry->>'name' = '{ACTION}' \
              THEN entry || '{{\"irreversible\": true}}' ELSE entry END) \
             FROM jsonb_array_elements(value->'action_types') entry)) WHERE key = '{}'",
            crate::catalog_materializer::ACTION_TYPE_LIST_KEY)).await;
        lab.finding("vm-1", "medium").await;
        lab.settle().await;
        let question = lab.questions().await[0][0].clone();
        let park = |field: &'static str| format!(
            "SELECT value->>'{field}' FROM state_kv WHERE key LIKE 'hil_park:%'");
        assert_eq!(lab.db.scalar(&park("effective_quorum_required")).await, "2");
        lab.decide(&question, "person-1", "approve").await;
        assert_eq!(lab.run_state("vm-1").await, "awaiting_approval");
        assert_eq!(lab.executor.called("/execute"), 0);
        lab.decide(&question, "person-2", "approve").await;
        assert_eq!(lab.run_state("vm-1").await, "executed");
    }

    a_decision_after_the_deadline_does_not_count(lab) {
        lab.setting("hil_park:ask-1", &json!({
            "approval_id": "ask-1", "status": "pending", "submitter_oid": "person-9",
            "correlation_id": "ask-1", "action_type": ACTION, "severity": "medium",
            "action": {"target_resource_ref": "vm-1"},
            "approval_context": {"origin": "incident-action-launchpad", "reason": "asked",
                "expires_at": "2026-01-01T00:00:00Z"},
        })).await;
        lab.finding("vm-2", "medium").await;
        lab.settle().await;
        let status = "SELECT value->>'status' FROM state_kv WHERE key = 'hil_park:ask-1'";
        assert_eq!(lab.db.scalar(status).await, "expired", "also without a decision");
        let mut later = lab;
        later.runtime.clock_offset_s = 73 * 3600;
        let late = json!({"decision": "approve", "reason": "checked", "actor": "person-1",
            "observed_unix_ms": 4_102_444_800_000_i64});
        let id = later.questions().await[0][0].clone();
        later.setting(&format!("console_v1:operations:hil_decision:{id}"), &late).await;
        later.settle().await;
        assert_eq!(later.run_state("vm-2").await, "expired");
    }

    opposed_proposals_go_to_odin_and_the_more_important_goal_wins(lab) {
        let verdict_inputs = [("up", "capacity"), ("down", "idle")];
        for (direction, key) in verdict_inputs {
            let payload = json!({"resource_ref": "vm-1", "direction": direction, "severity": "medium"});
            lab.publish(NewEvent::new(topic::CAPACITY_GRADUATION, key, key, payload)
                .ordered_by("vm-1")).await;
            lab.settle().await;
        }
        assert_eq!(lab.count(topic::ARBITRATION_DECISION, "payload->>'winner' = 'first'").await, 1);
        assert_eq!(lab.count(topic::ACTION_RUN, "payload->>'state' = 'planned'").await, 1);
    }

    the_proposal_that_loses_is_withdrawn(lab) {
        let propose = |key: &'static str, direction: &'static str, severity: &'static str| {
            let payload = json!({"resource_ref": SCALE_SET, "direction": direction, "severity": severity});
            NewEvent::new(topic::CAPACITY_GRADUATION, key, key, payload).ordered_by(SCALE_SET)
        };
        lab.publish(propose("idle", "down", "medium")).await;
        lab.settle().await;
        lab.publish(propose("lasting", "up", "medium")).await;
        lab.settle().await;
        assert_eq!(lab.count(topic::ARBITRATION_DECISION, "payload->>'winner' = 'second'").await, 1);
        let runs = "SELECT value->>'action_type', value->>'state' FROM agent_state \
            WHERE agent = 'Thor' AND key LIKE 'run:%' ORDER BY 1";
        assert_eq!(lab.db.query(runs).await,
            [["ops.scale-out", "awaiting_approval"], ["remediate.right-size", "superseded"]]);
        assert_eq!(lab.questions().await.len(), 1);
        // The winner still counts as the open proposal of this resource.
        assert_eq!(lab.db.scalar(&format!("SELECT value->'verdict'->>'action_type' FROM agent_state \
            WHERE agent = 'Forseti' AND key = 'proposal:{SCALE_SET}'")).await, "ops.scale-out");
    }

    a_person_who_approves_one_of_two_opposite_changes_withdraws_the_other(lab) {
        for (key, direction, severity) in [("idle", "down", "critical"), ("lasting", "up", "low")] {
            let payload = json!({"resource_ref": SCALE_SET, "direction": direction, "severity": severity});
            lab.publish(NewEvent::new(topic::CAPACITY_GRADUATION, key, key, payload)
                .ordered_by(SCALE_SET)).await;
            lab.settle().await;
        }
        let open = lab.questions().await;
        assert_eq!(open.len(), 1, "no executor can make the other change, so it is only recommended");
        lab.decide(&open[0][0], "person-1", "approve").await;
        assert!(lab.questions().await.is_empty());
        let runs = lab.db.query("SELECT value->>'state' FROM agent_state \
            WHERE agent = 'Thor' AND key LIKE 'run:%' ORDER BY 1").await;
        assert_eq!(runs.concat(), ["recorded", "superseded"]);
    }

    a_finding_that_cannot_be_judged_does_not_stop_the_others(lab) {
        const BAD: &str = "00000000-0000-0000-0000-000000000bad";
        lab.resource("vm-0").await;
        lab.db.query(&format!("INSERT INTO ontology_finding (id, rule_id, resource_ref, severity, state, \
            detected_at) VALUES ('{BAD}', '{RULE}', 'vm-0', 'low', 'open', now())")).await;
        lab.db.query(&format!("INSERT INTO agent_state (agent, key, value, updated_at) VALUES \
            ('Forseti', 'judge:{BAD}:opened', '{{\"finding_id\": \"{BAD}\", \"rule_id\": \"bad.rule\", \
              \"action_type\": \"broken\", \"resource_ref\": \"vm-0\"}}', now() - interval '1 hour')")).await;
        // The database refuses the statement of this one finding.
        lab.db.query(&format!("CREATE FUNCTION refuse_bad() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN \
            IF NEW.key = 'open:{BAD}' THEN RAISE EXCEPTION 'bad finding'; END IF; RETURN NEW; END $$")).await;
        lab.db.query("CREATE TRIGGER refuse_bad BEFORE INSERT ON agent_state \
            FOR EACH ROW EXECUTE FUNCTION refuse_bad()").await;
        lab.finding("vm-1", "medium").await;
        lab.settle().await;
        lab.settle().await;
        assert_eq!(lab.run_state("vm-1").await, "awaiting_approval");
        assert_eq!(lab.count(topic::VERDICT, "payload->>'kind' = 'finding_not_judged'").await, 1);
        assert_eq!(lab.count(topic::HANDOFF_ESCALATION, "true").await, 1);
        lab.db.query("DROP TRIGGER refuse_bad ON agent_state").await;
        let mut client = PgWireClient::connect(&lab.db.cfg).await.expect("connect");
        assert_eq!(store::redrive(&mut client, None).await.expect("redrive"), 1);
        lab.settle().await;
        assert_eq!(lab.db.scalar(&format!("SELECT count(*) FROM agent_state \
            WHERE key = 'open:{BAD}' OR key LIKE 'unjudge:%'")).await, "1");
    }

    a_rule_that_is_turned_off_does_not_prove_a_change(lab) {
        lab.enforce().await;
        let turned_off = format!("UPDATE ontology_finding SET state = 'resolved', \
            details = jsonb_build_object('resolved_reason', '{}')",
            crate::pantheon_control_loop::RULE_TURNED_OFF);
        for (name, tags) in [("vm-1", json!({})), ("vm-2", json!({"environment": "unassigned"}))] {
            lab.answer(200, json!({"execution_id": name, "provider_effect_applied": true,
                "value_before": null, "value_after": "unassigned"}));
            let id = lab.finding(name, "medium").await;
            lab.settle().await;
            lab.decide_all("approve").await;
            assert_eq!(lab.run_state(name).await, "executed");
            lab.vm(name, "running", json!({"tags": tags})).await;
            lab.db.query(&turned_off).await;
            lab.finding_change(&id, name, "low", "resolved").await;
            lab.settle().await;
        }
        assert_eq!(lab.run_state("vm-1").await, "executed", "the tag is not there");
        assert_eq!(lab.run_state("vm-2").await, "succeeded", "the inventory shows the tag");
    }

    a_newer_value_of_somebody_else_is_not_called_a_rollback(lab) {
        lab.enforce().await;
        *lab.executor.rollback.lock().expect("rollback") =
            Some((200, json!({"status": "replaced_by_another_change"})));
        lab.finding("vm-1", "high").await;
        lab.settle().await;
        lab.decide_all("approve").await;
        let mut later = lab;
        later.runtime.clock_offset_s = 3600;
        later.observed(-3600).await;
        later.settle().await;
        assert_eq!(later.run_state("vm-1").await, "replaced_by_another_change");
        assert_eq!(later.db.scalar("SELECT outcome_label FROM case_history").await, "unverified");
        assert_eq!(later.count(topic::ISSUE, "payload->>'title' LIKE '%not undone%'").await, 1);
    }

    many_waiting_runs_go_on_together_and_a_rollback_goes_first(lab) {
        lab.db.query("INSERT INTO agent_state (agent, key, value, updated_at) \
            SELECT 'Thor', 'waiting:w' || n, jsonb_build_object('run_id', 'w' || n, \
              'restores', n = 30), now() - interval '1 hour' FROM generate_series(1, 30) n").await;
        lab.db.query("INSERT INTO agent_state (agent, key, value) \
            SELECT 'Thor', 'run:w' || n, jsonb_build_object('run_id', 'w' || n, 'state', \
              CASE n WHEN 30 THEN 'rolling_back' ELSE 'held' END, 'execution_id', 'e', \
              'resource_ref', 'r' || n, 'correlation_id', 'w' || n, 'mode', 'shadow', \
              'restores', 'effect_missing') FROM generate_series(1, 30) n").await;
        lab.db.query("UPDATE agent_runtime SET next_tick_at = 'infinity' WHERE agent <> 'Thor'").await;
        lab.db.query("UPDATE agent_runtime SET next_tick_at = now() WHERE agent = 'Thor'").await;
        assert!(lab.runtime.tick_next().await.expect("tick"));
        assert_eq!(lab.executor.called("/rollback"), 1, "the rollback goes first");
        while lab.runtime.tick_next().await.expect("tick") {}
        assert_eq!(lab.db.scalar("SELECT count(*) FROM agent_state WHERE key LIKE 'waiting:%'").await, "0");
    }

    security_events_reach_a_person_and_a_burst_becomes_one_critical_anomaly(lab) {
        for n in 0..5 {
            lab.send(lab.signal("vm-1", "defender_threat", &format!("s{n}"))).await;
        }
        lab.settle().await;
        assert_eq!(lab.count(topic::SECURITY_EVENT, "true").await, 5);
        assert_eq!(lab.count(topic::ANOMALY, "payload->>'severity' = 'critical'").await, 1);
        assert_eq!(lab.count(topic::HANDOFF_ESCALATION, "true").await, 2);
        // Norns asks for a rule once, Mimir drafts it, and Heimdall checks the evidence.
        assert_eq!(lab.count(topic::RULE_CANDIDATE, "payload->>'kind' = 'new_rule'").await, 1);
        assert_eq!(lab.count(topic::RETRIEVAL_VALIDATION, "payload->>'valid' = 'true'").await, 1);
        assert_eq!(lab.count(topic::POLICY, "payload->>'state' = 'draft_needs_author'").await, 1);
    }

    one_change_marks_the_resource_and_many_changes_mean_drift(lab) {
        for n in 0..10 {
            lab.send(lab.signal("vm-1", "delta", &format!("c{n}"))).await;
        }
        lab.send(lab.signal("vm-1", "delta", "c9")).await;
        lab.settle().await;
        assert_eq!(lab.count(topic::CHANGE, "true").await, 10);
        assert_eq!(lab.count(topic::DRIFT, "payload ? 'changes_in_hour'").await, 1);
        let marks = lab.runtime.changed_resources().await.expect("marks");
        assert_eq!(marks.len(), 1);
        lab.send(lab.signal("vm-1", "delta", "during-the-check")).await;
        while lab.runtime.run_next().await.expect("run") {}
        lab.runtime.clear_changed(&marks).await.expect("clear");
        let left = lab.runtime.changed_resources().await.expect("marks");
        assert_eq!(left.len(), 1, "a change during the check needs another check");
        lab.runtime.clear_changed(&left).await.expect("clear");
        assert!(lab.runtime.changed_resources().await.expect("marks").is_empty());
    }

    raw_metrics_reach_the_agents_also_when_they_arrive_late(lab) {
        let point = |resource: &str, concept: &str, hours_ago: i32, value: f64| format!(
            "INSERT INTO azure_telemetry_series (subscription_id, resource_id, resource_type, \
               metric_or_change_concept, valid_at, value) VALUES ('sub-1', '{resource}', \
               'compute.vm', '{concept}', date_trunc('hour', now() - interval '10 minutes') \
               - interval '{hours_ago} hours' + interval '5 minutes', {value})"
        );
        for hours_ago in 1..=30 {
            let (cpu, small) = if hours_ago == 1 { (95.0, 3.0) } else { (20.0, 1.0) };
            lab.db.query(&point("vm-1", "percentage_cpu", hours_ago, cpu)).await;
            lab.db.query(&point("vm-2", "percentage_cpu", hours_ago, small)).await;
            lab.db.query(&point("vm-1", "requests", hours_ago, cpu)).await;
        }
        lab.db.query(&point("vm-1", "activity_restart", 1, 1.0)).await;
        lab.db.query("DELETE FROM agent_state WHERE key = 'metric-cursor'").await;
        lab.settle().await;
        let newest = "payload->>'kind' = 'sample.metric' AND jsonb_array_length(payload->'values') = 30";
        assert_eq!(lab.count(topic::EVENT, newest).await, 3, "each metric comes with its history");
        assert_eq!(lab.count(topic::EVENT, "payload->>'concept' = 'activity_restart'").await, 0);
        assert_eq!(lab.count(topic::ANOMALY, "true").await, 1, "more traffic is not a problem");
        assert_eq!(lab.count(topic::ANOMALY, "payload->>'resource_ref' = 'vm-1' \
            AND payload->>'symptom' = 'percentage_cpu'").await, 1);

        // Two passes later, a point for an older hour arrives.
        lab.db.query(&point("vm-3", "percentage_cpu", 9, 10.0)).await;
        lab.db.query("UPDATE agent_state SET value = value || '{\"until\": \"2020-01-01T00:00:00Z\", \
            \"marks\": [1, 1]}' WHERE key = 'metric-cursor'").await;
        lab.settle().await;
        assert_eq!(lab.count(topic::EVENT, "payload->>'resource_ref' = 'vm-3' \
            AND payload->>'late' = 'true'").await, 1);
        let keys = lab.count(topic::EVENT, "payload->>'kind' = 'sample.metric'").await;
        lab.settle().await;
        assert_eq!(lab.count(topic::EVENT, "payload->>'kind' = 'sample.metric'").await, keys);
    }

    a_signal_without_a_rule_uses_what_worked_for_similar_signals(lab) {
        let case = |id: &str, outcome: &str| format!(
            "INSERT INTO case_history (case_id, kind, correlation_id, purpose, access_scope_digest, \
               latest_revision, latest_manifest_digest, state_revision, outcome_label, \
               retention_until, deletion_due_at, legal_hold, deletion_storage_refs, created_at, \
               updated_at, metadata) VALUES ('{id}', 'action', '{id}', 'agent_learning', '{digest}', \
               1, '{digest}', 1, '{outcome}', now() + interval '400 days', \
               now() + interval '430 days', false, ARRAY[]::text[], now(), now(), \
               '{{\"rule_id\": \"signal.forecast.cpu_percent\", \"action_type\": \"ops.scale-out\", \
                 \"resource_type\": \"compute.vm\"}}')",
            digest = "a".repeat(64)
        );
        lab.db.query(&case("case-1", "succeeded")).await;
        lab.db.query(&case("case-2", "succeeded")).await;
        lab.db.query("INSERT INTO state_kv (key, value) VALUES \
            ('governance:action-type-mode:ops.scale-out', '{\"mode\": \"enforce\"}') ON CONFLICT DO NOTHING").await;
        let mut values = vec![20.0; 30];
        values.push(95.0);
        lab.sample("vm-1", "percentage_cpu", 1, &values).await;
        lab.settle().await;
        assert_eq!(lab.count(topic::VERDICT, "payload->>'tier' = 't1' AND payload->>'route' = 'hil' \
            AND payload->>'action_type' = 'ops.scale-out' \
            AND payload->'similar_cases' @> '[\"case-1\", \"case-2\"]'").await, 1);

        // One failure on another machine ends the trust, and the agents discuss the signal.
        lab.db.query(&case("case-3", "failed")).await;
        lab.sample("vm-2", "percentage_cpu", 1, &values).await;
        lab.settle().await;
        assert_eq!(lab.count(topic::VERDICT, "payload->>'tier' = 't1'").await, 1);
        let state = "SELECT value->>'state' FROM agent_state WHERE key LIKE 'advice:%'";
        assert_eq!(lab.db.scalar(state).await, "wanted");
    }

    the_conclusion_of_a_discussion_becomes_a_dry_run_that_a_person_decides(lab) {
        lab.db.query("INSERT INTO state_kv (key, value) VALUES \
            ('governance:action-type-mode:ops.scale-out', '{\"mode\": \"enforce\"}') ON CONFLICT DO NOTHING").await;
        let mut values = vec![20.0; 30];
        values.push(95.0);
        lab.sample("vm-1", "percentage_cpu", 1, &values).await;
        lab.settle().await;
        let answer = |action: &str| format!("UPDATE agent_state SET value = value || \
            '{{\"state\": \"answered\", \"advice\": {{\"action_type\": {action}, \
               \"session_id\": \"delib-1\"}}}}' WHERE key LIKE 'advice:signal.anomaly.percentage_cpu|%'");
        lab.db.query(&answer("null")).await;
        lab.settle().await;
        assert_eq!(lab.count(topic::VERDICT, "payload->>'tier' = 't2'").await, 0);
        lab.db.query(&answer("\"ops.scale-out\"")).await;
        lab.settle().await;
        assert_eq!(lab.count(topic::VERDICT, "payload->>'tier' = 't2' AND payload->>'route' = 'hil' \
            AND payload->>'mode' = 'shadow' AND payload->'advice'->>'session_id' = 'delib-1'").await, 1);
        assert_eq!(lab.executor.called("/execute"), 0, "nothing changes");
    }

    a_verdict_names_the_change_that_led_to_it(lab) {
        lab.send(lab.signal("vm-1", "delta", "c1")).await;
        lab.settle().await;
        lab.finding("vm-1", "high").await;
        lab.finding("vm-2", "high").await;
        lab.settle().await;
        let named = "payload->'change_signal'->>'correlation_id' = \
            (SELECT correlation_id FROM agent_event WHERE topic = 'object.change')";
        assert_eq!(lab.count(topic::VERDICT, named).await, 1);
        assert_eq!(lab.count(topic::VERDICT, "NOT payload ? 'change_signal'").await, 1);
    }

    freyr_warns_before_a_disk_is_full_and_heimdall_settles_forecasts(lab) {
        let rising: Vec<f64> = (0..24).map(|n| 40.0 + f64::from(n) * 1.5).collect();
        lab.sample("vm-1", "disk_used_percent", 1, &rising).await;
        let errors: Vec<f64> = (0..24).map(|n| 10.0 + f64::from(n)).collect();
        lab.sample("vm-1", "error_count", 1, &errors).await;
        lab.settle().await;
        assert_eq!(lab.count(topic::CAPACITY_FORECAST, "true").await, 1);
        assert_eq!(lab.count(topic::FORECAST, "true").await, 1);
        lab.sample("vm-1", "error_count", 2, &[20.0, 30.0, 60.0]).await;
        lab.settle().await;
        assert_eq!(lab.count(topic::FORECAST_OUTCOME, "payload->>'outcome' = 'correct'").await, 1);
    }

    a_cost_peak_is_found_and_an_idle_resource_is_proposed_for_a_smaller_size(lab) {
        lab.sample("sub-1/vm-1", "cpu_percent", 1, &[1.0; 48]).await;
        let mut amounts = vec![10.0; 20];
        amounts.push(40.0);
        let payload = json!({"kind": "sample.cost", "scope": "sub-1", "resource_ref": "sub-1",
            "service": "compute", "currency": "USD", "day": "2026-12-20", "values": amounts});
        lab.settle().await;
        lab.publish(NewEvent::new(topic::EVENT, "cost", "cost", payload)).await;
        lab.settle().await;
        assert_eq!(lab.count(topic::COST_ANOMALY, "payload->>'severity' = 'high'").await, 1);
        let monthly = [&[100.0][..], &[1.0; 20], &[100.0]].concat();
        for (service, share) in [("small", json!([&[0.1; 20][..], &[0.5]].concat())), ("monthly", json!(monthly))] {
            lab.publish(NewEvent::new(topic::EVENT, service, service, json!({"kind": "sample.cost",
                "scope": "sub-1", "resource_ref": "sub-1", "service": service, "currency": "USD",
                "day": "2026-12-20", "values": share, "scope_amount": 100.0}))).await;
        }
        lab.settle().await;
        assert_eq!(lab.count(topic::COST_ANOMALY, "true").await, 1, "cents and a returning charge");
        for (service, days_gone) in [("removed today", 1), ("removed last week", 7)] {
            let values = [vec![12.0; 20], vec![0.0; days_gone]].concat();
            lab.publish(NewEvent::new(topic::EVENT, service, service, json!({"kind": "sample.cost",
                "scope": "sub-1", "resource_ref": "sub-1", "service": service, "currency": "USD",
                "day": "2026-12-20", "values": values, "scope_amount": 100.0}))).await;
        }
        lab.settle().await;
        assert_eq!(lab.count(topic::COST_ANOMALY, "payload->>'direction' = 'decrease' \
            AND payload->>'severity' = 'low'").await, 1, "only the first day without cost is news");
        assert_eq!(lab.count(topic::CAPACITY_GRADUATION, "payload->>'direction' = 'down'").await, 1);
        assert_eq!(lab.count(topic::ACTION_RUN,
            "payload->>'action_type' = 'remediate.right-size' AND payload->>'state' = 'planned'").await, 1);
    }

    repeated_incidents_lower_the_score_and_loki_proposes_an_approved_experiment(lab) {
        for n in 0..8 {
            lab.send(lab.signal(SCALE_SET, "anomaly", &format!("a{n}"))).await;
        }
        lab.settle().await;
        assert!(lab.count(topic::RESILIENCE_SCORE, "true").await >= 1);
        assert_eq!(lab.count(topic::CHAOS_EXPERIMENT, "true").await, 1);
        assert_eq!(lab.count(topic::ANOMALY, "true").await, 1, "one anomaly for each hour");
        assert_eq!(lab.run_state(SCALE_SET).await, "awaiting_approval");
    }

    a_problem_that_returns_after_a_fix_needs_a_person(lab) {
        lab.enforce().await;
        let id = lab.finding("vm-1", "medium").await;
        lab.settle().await;
        lab.decide_all("approve").await;
        lab.resolve(&id, "vm-1").await;
        lab.settle().await;
        lab.finding("vm-1", "medium").await;
        lab.settle().await;
        assert_eq!(lab.count(topic::EVIDENCE_CONFLICT, "true").await, 1);
        assert_eq!(lab.db.scalar("SELECT count(*) FROM agent_state \
            WHERE agent = 'Forseti' AND key LIKE 'disputed:%'").await, "1");
    }

    without_a_working_resource_check_every_change_needs_a_person_and_people_are_told(lab) {
        lab.resource("vm-1").await;
        lab.resource("vm-2").await;
        lab.settle().await;
        assert_eq!(lab.count(topic::DRIFT, "payload->>'state' = 'ready'").await, 1);
        let learned = json!({"effect": "allow_auto"});
        lab.db.query(&format!("INSERT INTO agent_state (agent, key, value) VALUES \
            ('Forseti', 'learned:{RULE}|{ACTION}', '{learned}')")).await;
        lab.finding("vm-1", "low").await;
        lab.settle().await;
        assert_eq!(lab.run_state("vm-1").await, "recorded", "learned trust needs no person");
        lab.observed(7200).await;
        lab.settle().await;
        assert_eq!(lab.count(topic::DRIFT, "payload->>'state' = 'stale'").await, 1);
        assert_eq!(lab.count(topic::HANDOFF_ESCALATION, "true").await, 1);
        lab.finding("vm-2", "low").await;
        lab.settle().await;
        assert_eq!(lab.run_state("vm-2").await, "awaiting_approval");
        lab.observed(0).await;
        lab.settle().await;
        assert_eq!(lab.count(topic::DRIFT, "payload->>'state' = 'ready'").await, 2);
        assert_eq!(lab.count(topic::RULE_CANDIDATE, "true").await, 0);
    }

    forseti_repeats_its_judgments_and_reports_a_difference(lab) {
        lab.finding("vm-1", "low").await;
        lab.settle().await;
        let again = "DELETE FROM agent_state WHERE agent = 'Forseti' AND key = 'self-test'";
        lab.db.query(again).await;
        lab.settle().await;
        let report = "payload->>'kind' = 'judgment_self_test' AND payload->>'route' =";
        assert_eq!(lab.count(topic::VERDICT, &format!("{report} 'compliant'")).await, 1);
        lab.db.query("UPDATE agent_event SET payload = jsonb_set(payload, '{base_gate_route}', \
            '\"auto\"') WHERE topic = 'object.verdict' AND payload ? 'grounds'").await;
        lab.db.query("DELETE FROM agent_event_delivery WHERE seq IN (SELECT seq FROM agent_event \
            WHERE payload->>'kind' = 'judgment_self_test')").await;
        lab.db.query("DELETE FROM agent_event WHERE payload->>'kind' = 'judgment_self_test'").await;
        lab.db.query(again).await;
        lab.settle().await;
        assert_eq!(lab.count(topic::VERDICT, &format!("{report} 'abstain'")).await, 1);
        assert_eq!(lab.count(topic::HANDOFF_ESCALATION, "true").await, 1);
        // The same code judged differently, so Mimir asks for an investigation.
        assert_eq!(lab.count(topic::RULE_CANDIDATE, "payload->>'cause' = 'not_reproducible'").await, 1);
        assert_eq!(lab.count(topic::POLICY, "payload->>'state' = 'needs_investigation'").await, 1);
    }

    a_handover_is_reviewed_with_the_open_findings_of_its_scope(lab) {
        lab.send(lab.signal("sub-1/app", "fdai.ownership_transfer", "h1")).await;
        lab.settle().await;
        let results = "SELECT payload->>'result' FROM agent_event \
            WHERE payload->>'kind' = 'handover_review' ORDER BY seq";
        assert_eq!(lab.db.query(results).await, [["clear"]]);
        lab.finding("sub-1/app/vm-1", "high").await;
        lab.finding("sub-1/application/vm-2", "low").await;
        lab.send(lab.signal("sub-1/app", "fdai.ownership_transfer", "h2")).await;
        lab.settle().await;
        assert_eq!(lab.db.query(results).await.concat(), ["clear", "blocked"]);
        let told = "SELECT payload->>'title' FROM agent_event WHERE topic = 'object.handoff-escalation' \
            ORDER BY seq";
        assert_eq!(lab.db.query(told).await.concat(),
            ["Handover review: clear", "Handover review: blocked"], "each review is answered");
    }

    a_handover_tag_asks_once_and_the_review_names_wide_rights_and_missing_backups(lab) {
        let row = |id: &str, kind: &str, row: Value| {
            format!("INSERT INTO ontology_resource (id, object_type, properties) VALUES ('{id}', \
                'Resource', {}::jsonb)", store::json_literal(&json!({"type": kind, "properties": row})))
        };
        let seen = |settings: Value| json!({"fdaiObservedSettings": settings});
        let mut grant = seen(json!({"role_name": "Contributor", "role_actions": ["*"]}));
        grant["principalType"] = json!("ServicePrincipal");
        for sql in [
            row("sub-1/app", "resource-group", json!({"tags": {"lifecycle-stage": "handoff"}})),
            row("sub-1/app/disk", "disk",
                json!({"properties": seen(json!({"snapshot_policy_present": false}))})),
            row("sub-1/app/grant", "authorization.role-assignment", json!({"properties": grant})),
        ] {
            lab.db.query(&sql).await;
        }
        lab.settle().await;
        let review = "SELECT payload->>'result', payload->>'gaps' FROM agent_event \
            WHERE payload->>'kind' = 'handover_review'";
        assert_eq!(lab.db.query(review).await, [["blocked",
            "[\"1 workload identities with full control\", \"1 disks without a backup\"]"]]);
    }

    an_approval_shows_the_values_and_the_price_of_a_change(lab) {
        let stored = json!({"type": "compute.vm-scale-set", "location": "koreacentral", "properties":
            {"sku": {"name": "Standard_D2s_v5", "capacity": 3}, "properties": {"provisioningState": "Succeeded"}}});
        lab.db.query(&format!("INSERT INTO ontology_resource (id, object_type, properties) \
            VALUES ('{SCALE_SET}', 'Resource', {}::jsonb)", store::json_literal(&stored))).await;
        lab.settle().await;
        let payload = json!({"resource_ref": SCALE_SET, "direction": "up", "severity": "medium"});
        lab.publish(NewEvent::new(topic::CAPACITY_GRADUATION, "c", "c", payload)
            .ordered_by(SCALE_SET)).await;
        lab.settle().await;
        let summary = lab.db.scalar("SELECT value->'approval_context'->>'summary' FROM state_kv \
            WHERE key LIKE 'hil_park:%'").await;
        assert!(summary.contains("instance count from 3 to 4"), "{summary}");
        assert!(summary.contains("73 USD more each month"), "{summary}");
        assert_eq!(lab.count(topic::VERDICT, "payload->'cost_impact'->>'amount' = '73.0'").await, 1);
    }

    a_resource_that_nobody_measures_or_judges_needs_a_person(lab) {
        let learned = json!({"effect": "allow_auto"});
        lab.db.query(&format!("INSERT INTO agent_state (agent, key, value) VALUES \
            ('Forseti', 'learned:{RULE}|{ACTION}', '{learned}')")).await;
        lab.resource("vm-1").await;
        lab.resource("vm-2").await;
        lab.db.query("UPDATE ontology_resource SET properties = '{\"type\": \"unknown.kind\"}' \
            WHERE id = 'vm-2'").await;
        lab.settle().await;
        assert_eq!(lab.count(topic::DRIFT, "payload->'resources'->'vm-1'->>'readiness' = 'partial' \
            AND payload->'resources'->'vm-2'->>'readiness' = 'blocked'").await, 1);
        lab.finding("vm-1", "low").await;
        lab.finding("vm-2", "low").await;
        lab.settle().await;
        assert_eq!(lab.run_state("vm-1").await, "recorded", "a setting shows in the inventory");
        assert_eq!(lab.run_state("vm-2").await, "awaiting_approval");
    }

    a_schedule_runs_a_stored_task_after_a_person_approves_each_run(lab) {
        lab.vm(VM, "running", json!({})).await;
        let who = json!({"actor": "owner", "reason": "checks the driver every night"});
        let mut request = who.clone();
        request["task"] = json!({"task_id": "gpu.check", "version": "1.0.0", "entrypoint": "main.py",
            "files": {"main.py": "print('hi')"}, "timeout_seconds": 60});
        let stored = lab.runtime.store_python_task(&request).await.expect("stored");
        assert_eq!(lab.runtime.store_python_task(&request).await.expect("same again"), stored);
        request["task"]["files"]["main.py"] = json!("print('other')");
        assert_eq!(lab.runtime.store_python_task(&request).await.expect_err("changed").1,
            "task_version_exists");
        request["task"]["entrypoint"] = json!("../main.py");
        assert_eq!(lab.runtime.store_python_task(&request).await.expect_err("path").1, "invalid_request");

        // This time passed five minutes ago and does not come again while the test runs.
        let passed = lab.db.scalar("SELECT to_char((clock_timestamp() - interval '5 minutes') \
            AT TIME ZONE 'UTC', 'FMMI') || ' * * * *'").await;
        let mut plan = who.clone();
        for (name, value) in [("schedule_id", json!("gpu-check")), ("cron", json!(passed)),
            ("artifact_ref", stored["artifact_ref"].clone()), ("resource_ref", json!("vm-9"))] {
            plan[name] = value;
        }
        assert_eq!(lab.runtime.plan_python_task(&plan).await.expect_err("target").1, "unknown_machine");
        plan["resource_ref"] = json!(VM);
        lab.runtime.plan_python_task(&plan).await.expect("planned");
        lab.settle().await;
        assert_eq!(lab.count(topic::EVENT, "payload->>'kind' = 'signal.schedule'").await, 0,
            "a new schedule does not run at once");
        // Plans the task for a minute that has just passed.
        let db = &lab.db;
        let due = |minutes: u32| {
            let sql = format!("UPDATE scheduled_task SET \
                event_payload = event_payload || jsonb_build_object('since_s', \
                  floor(extract(epoch FROM clock_timestamp() - interval '9 minutes'))), \
                cron_expression = to_char((clock_timestamp() - interval '{minutes} minutes') \
                  AT TIME ZONE 'UTC', 'FMMI') || ' * * * *'");
            async move { db.query(&sql).await }
        };
        due(5).await;
        lab.settle().await;
        assert_eq!(lab.count(topic::EVENT, "payload->>'kind' = 'signal.schedule'").await, 1,
            "missed times count once");
        assert_eq!(lab.run_state(VM).await, "awaiting_approval");
        let summary = lab.db.scalar("SELECT value->'approval_context'->>'summary' FROM state_kv \
            WHERE key LIKE 'hil_park:%'").await;
        assert!(summary.contains("Runs Python task gpu.check@1.0.0 once"), "{summary}");

        // The next time replaces the question that nobody answered.
        lab.setting(&agents::forseti::mode_key("tool.run-python-on-vm"), &json!({"mode": "enforce"})).await;
        due(4).await;
        lab.settle().await;
        let open = "SELECT count(*) FROM state_kv WHERE key LIKE 'hil_park:%' AND value->>'status' = 'pending'";
        assert_eq!(lab.db.scalar(open).await, "1");
        lab.answer(202, json!({"status": "dispatching"}));
        // The person who stored and planned the task cannot approve its run.
        let question = lab.questions().await[0][0].clone();
        lab.decide(&question, "Owner", "approve").await;
        assert_eq!(lab.run_state(VM).await, "awaiting_approval");
        lab.decide_all("approve").await;
        let states = lab.db.query("SELECT DISTINCT payload->>'state' FROM agent_event \
            WHERE topic = 'object.action-run' AND payload->>'mode' = 'enforce' ORDER BY 1").await;
        assert_eq!(states.concat(), ["awaiting_approval", "executed", "executing", "planned", "unverified"],
            "no inventory shows what a program did");
        let listed = lab.runtime.python_tasks().await.expect("list");
        assert_eq!((&listed["tasks"][0]["artifact_ref"], &listed["schedules"][0]["resource_ref"]),
            (&stored["artifact_ref"], &json!(VM)));

        // A stopped schedule stays quiet, and a failed task ends as failed.
        lab.answer(200, json!({"status": "task_failed", "provider_effect_applied": false,
            "report": {"exit_code": 3}}));
        due(2).await;
        lab.settle().await;
        lab.decide_all("approve").await;
        assert_eq!(lab.run_state(VM).await, "failed");
        lab.db.query("DELETE FROM ontology_resource WHERE id LIKE '%virtualmachines%'").await;
        let stop = json!({"schedule_id": "gpu-check", "enabled": false, "actor": "owner", "reason": "over"});
        lab.runtime.plan_python_task(&stop).await.expect("stops without its machine");
        let kept = &lab.runtime.python_tasks().await.expect("list")["schedules"][0];
        assert!(kept["enabled"] == false && !kept["last_run"].is_null());
        assert_eq!(kept["reason"], "checks the driver every night");
        let before = lab.count(topic::EVENT, "payload->>'kind' = 'signal.schedule'").await;
        due(1).await;
        lab.settle().await;
        assert_eq!(lab.count(topic::EVENT, "payload->>'kind' = 'signal.schedule'").await, before);
    }

    security_events_of_one_person_become_one_message_with_a_counter(lab) {
        for n in 0..6 {
            let mut signal = lab.signal(&format!("vm-{n}"), "access_denied", &format!("d{n}"));
            signal.initiator = Some("person-9".into());
            lab.send(signal).await;
            lab.settle().await;
        }
        assert_eq!(lab.count(topic::SECURITY_EVENT, "true").await, 6);
        assert_eq!(lab.count(topic::ANOMALY, "payload->>'severity' = 'critical'").await, 1);
        let alerts = lab.db.query("SELECT value->>'severity', value->>'occurrences' FROM state_kv \
            WHERE key LIKE 'runtime:operational-alert:%' AND value->>'vector' LIKE '%person-9%' \
            ORDER BY 1 DESC").await;
        assert_eq!(alerts, [vec![Some("high"), Some("6")], vec![Some("critical"), None]]
            .map(|row| row.into_iter().map(|v| v.unwrap_or("").to_string()).collect::<Vec<_>>()));
    }

    a_list_full_of_shadow_questions_still_shows_a_real_change(lab) {
        lab.db.query("INSERT INTO agent_state (agent, key, value) SELECT 'Var', 'open:q' || n, \
            '{\"expires_s\": 99999999999}' FROM generate_series(1, 30) n").await;
        let asked = "SELECT COALESCE(string_agg(value->'action'->>'target_resource_ref', ','), '') FROM state_kv \
            WHERE key LIKE 'hil_park:%'";
        lab.finding("vm-1", "high").await;
        lab.settle().await;
        assert_eq!(lab.db.scalar(asked).await, "", "a shadow question waits for room");
        lab.enforce().await;
        lab.finding("vm-2", "low").await;
        lab.settle().await;
        assert_eq!(lab.db.scalar(asked).await, "vm-2");
    }

    a_full_list_of_questions_still_shows_an_urgent_one(lab) {
        lab.db.query("INSERT INTO agent_state (agent, key, value) SELECT 'Var', 'open:q' || n, \
            '{\"expires_s\": 99999999999}' FROM generate_series(1, 20) n").await;
        lab.finding("vm-1", "medium").await;
        lab.finding("vm-2", "critical").await;
        lab.settle().await;
        let asked = "SELECT string_agg(value->'action'->>'target_resource_ref', ',') FROM state_kv \
            WHERE key LIKE 'hil_park:%'";
        assert_eq!(lab.db.scalar(asked).await, "vm-2");
        lab.db.query("DELETE FROM agent_state WHERE key = 'open:q1' OR key = 'open:q2'").await;
        lab.settle().await;
        assert_eq!(lab.db.scalar("SELECT count(*) FROM state_kv WHERE key LIKE 'hil_park:%'").await, "2");
    }

    an_agent_that_gets_slower_than_usual_is_reported(lab) {
        lab.db.query(&format!("INSERT INTO agent_state (agent, key, value) VALUES \
            ('Heimdall', 'kpi:Saga', '{}')", json!({"delay": vec![1.0; 24], "retries": vec![0.0; 24]}))).await;
        for n in 0..25 {
            let key = format!("k{n}");
            lab.publish(NewEvent::new(topic::VERDICT, "c", key, json!({"kind": "other"}))).await;
        }
        lab.settle().await;
        lab.db.query("UPDATE agent_event_delivery SET completed_at = clock_timestamp() + interval '3 minutes'").await;
        lab.db.query("DELETE FROM agent_state WHERE key = 'kpi-hour'").await;
        lab.settle().await;
        assert_eq!(lab.count(topic::AGENT_HEALTH, "payload->>'agent' = 'Saga' \
            AND payload->>'state' = 'slower_than_usual'").await, 1);
    }

    an_owner_gives_a_drafted_rule_its_action_and_the_agents_use_it(lab) {
        for n in 0..5 {
            lab.send(lab.signal("vm-1", "defender_threat", &format!("s{n}"))).await;
        }
        lab.settle().await;
        let controls = lab.runtime.controls().await.expect("controls");
        assert_eq!(controls["kill_switch"]["stopped"], false);
        assert_eq!(controls["actions"].as_array().map(Vec::len), Some(9));
        let draft = &controls["drafts"][0];
        assert_eq!((&draft["rule_id"], &draft["evidence"]),
            (&json!("signal.security.defender_threat"), &json!(5)));
        let replay = json!({"rule_id": draft["rule_id"], "action_type": "ops.stop-access"});
        assert_eq!(lab.runtime.what_if(&replay).await.expect_err("unknown").1, "unknown_action_type");
        let replay = json!({"rule_id": draft["rule_id"], "action_type": ACTION});
        let answer = lab.runtime.what_if(&replay).await.expect("what if");
        assert_eq!((&answer["now"]["not_proposed"], &answer["then"]["with_a_person"]), (&json!(5), &json!(5)));
        let decide = |decision: &str| json!({"candidate_id": draft["candidate_id"],
            "decision": decision, "action_type": ACTION, "reason": "useful", "actor": "owner"});
        lab.runtime.decide_draft(&decide("use")).await.expect("used");
        assert_eq!(lab.runtime.decide_draft(&decide("discard")).await.expect_err("twice").1,
            "draft_already_decided");
        lab.settle().await;
        assert_eq!(lab.db.scalar("SELECT count(*) FROM state_kv WHERE value->>'state' = 'resolved' \
            AND value->>'vector' LIKE '%defender_threat%'").await, "1", "the old message is closed");
        lab.send(lab.signal("vm-2", "defender_threat", "next")).await;
        lab.settle().await;
        assert_eq!(lab.run_state("vm-2").await, "awaiting_approval");
    }

    a_scale_out_during_a_cost_peak_needs_a_person_and_shows_why(lab) {
        let mut amounts = vec![10.0; 20];
        amounts.push(40.0);
        let payload = json!({"kind": "sample.cost", "scope": "sub-1", "resource_ref": "sub-1",
            "service": "compute", "currency": "USD", "day": "2026-12-20", "values": amounts});
        lab.publish(NewEvent::new(topic::EVENT, "cost", "cost", payload)).await;
        lab.settle().await;
        let rising: Vec<f64> = (0..24).map(|n| 40.0 + f64::from(n) * 1.5).collect();
        lab.sample("sub-1/vm-1", "disk_used_percent", 1, &rising).await;
        lab.settle().await;
        assert_eq!(lab.count(topic::VERDICT, "payload->>'action_type' = 'ops.scale-out' \
            AND payload->'cost_impact'->>'cost_already_rising' = 'true' \
            AND payload->'route_reasons' ? 'raises_a_cost_that_is_already_rising'").await, 1);
    }

    loki_proposes_one_drill_a_week_and_a_person_decides(lab) {
        lab.send(lab.signal(SCALE_SET, "anomaly", "a1")).await;
        lab.settle().await;
        assert_eq!(lab.count(topic::CHAOS_EXPERIMENT, "true").await, 0);
        lab.db.query("UPDATE agent_state SET value = '{\"at_s\": 1}' \
            WHERE agent = 'Loki' AND key = 'drill'").await;
        lab.settle().await;
        assert_eq!(lab.count(topic::CHAOS_EXPERIMENT,
            "payload->>'trigger' = 'weekly_drill'").await, 1);
        assert_eq!(lab.run_state(SCALE_SET).await, "awaiting_approval");
    }

    a_shadow_change_rehearses_its_own_rollback(lab) {
        *lab.executor.dry_run.lock().expect("dry run") = Some(json!({
            "passed": true, "simulated": true,
            "expected_change": {"would_change": true, "subject": "tag environment", "value_before": null},
        }));
        lab.finding("vm-1", "low").await;
        lab.settle().await;
        lab.decide_all("approve").await;
        assert_eq!(lab.count(topic::ROLLBACK, "payload->>'state' = 'rehearsed' \
            AND payload->'restores'->>'subject' = 'tag environment'").await, 1);
        assert_eq!(lab.executor.called("/rollback"), 0);
    }

    a_stopped_agent_is_reported_once_and_the_roster_shows_it(lab) {
        lab.settle().await;
        let status = lab.runtime.status().await.expect("status");
        assert_eq!(status["total_active_event_agents"], 15);
        lab.db.query("UPDATE agent_runtime SET last_seen_at = now() - interval '1 hour', \
            next_tick_at = 'infinity' WHERE agent = 'Loki'").await;
        let status = lab.runtime.status().await.expect("status");
        assert_eq!(status["not_running_agents"], json!(["Loki"]));
        for _ in 0..2 {
            lab.db.query("UPDATE agent_runtime SET next_tick_at = now() \
                WHERE agent = 'Heimdall'").await;
            lab.runtime.tick_next().await.expect("tick");
        }
        assert_eq!(lab.count(topic::AGENT_HEALTH, "payload->>'state' = 'stopped'").await, 1);
        while lab.runtime.run_next().await.expect("run") {}
        assert_eq!(lab.count(topic::HANDOFF_ESCALATION, "true").await, 1, "Bragi tells people");
        assert_eq!(lab.db.scalar("SELECT value->'agents'->>'Loki' FROM agent_state \
            WHERE agent = 'Odin' AND key = 'portfolio'").await, "stopped");
    }

    a_changed_audit_entry_becomes_a_critical_issue(lab) {
        lab.finding("vm-1", "medium").await;
        lab.settle().await;
        assert_eq!(lab.count(topic::ISSUE, "true").await, 0, "an untouched chain is valid");
        lab.db.query("ALTER TABLE audit_log DISABLE TRIGGER USER").await;
        lab.db.query("UPDATE audit_log SET entry = jsonb_set(entry, '{severity}', '\"low\"') \
            WHERE seq = (SELECT min(seq) FROM audit_log \
              WHERE entry->>'topic' = 'object.verdict')").await;
        lab.db.query("DELETE FROM agent_state WHERE key = 'chain-checked'").await;
        lab.settle().await;
        assert_eq!(lab.count(topic::ISSUE, "payload->>'severity' = 'critical'").await, 1);
    }

    a_severe_finding_is_announced_once_by_bragi(lab) {
        lab.finding("vm-1", "high").await;
        lab.finding("vm-2", "low").await;
        lab.settle().await;
        let alerts = lab.db.query("SELECT value->>'resource' FROM state_kv \
            WHERE key LIKE 'runtime:operational-alert:%'").await;
        assert_eq!(alerts, [["vm-1"]]);
        assert_eq!(lab.count(topic::HANDOFF_ESCALATION, "true").await, 0);
    }

    an_alert_about_a_finding_ends_with_the_finding(lab) {
        let states = "SELECT string_agg((value->>'resource') || ' ' || (value->>'state'), ',' ORDER BY value->>'resource', value->>'state') \
            FROM state_kv WHERE key LIKE 'runtime:operational-alert:%'";
        let fixed = lab.finding("vm-1", "high").await;
        lab.finding("vm-2", "high").await;
        let deleted = lab.finding("vm-3", "high").await;
        let promoted = lab.finding("vm-4", "high").await;
        lab.settle().await;
        lab.db.query("UPDATE state_kv SET value = value || \
            '{\"state\": \"acknowledged\", \"disposition\": \"promoted\"}' \
            WHERE key LIKE 'runtime:operational-alert:%' AND value->>'resource' = 'vm-4'").await;
        assert_eq!(lab.db.scalar(states).await, "vm-1 open,vm-2 open,vm-3 open,vm-4 acknowledged");
        lab.resolve(&fixed, "vm-1").await;
        lab.resolve(&promoted, "vm-4").await;
        lab.db.query(&format!("DELETE FROM ontology_finding WHERE id = '{deleted}'")).await;
        lab.settle().await;
        // The incident of a promoted alert ends on its own evidence.
        assert_eq!(lab.db.scalar(states).await, "vm-1 resolved,vm-2 open,vm-3 resolved,vm-4 acknowledged");
        // The same problem comes back as a new finding, and people hear of it again.
        lab.finding("vm-1", "high").await;
        lab.settle().await;
        assert_eq!(lab.db.scalar(states).await, "vm-1 open,vm-1 resolved,vm-2 open,vm-3 resolved,vm-4 acknowledged");
    }

    alerts_of_an_older_version_end_only_with_evidence(lab) {
        let fixed = lab.finding("vm-1", "low").await;
        lab.finding("vm-2", "low").await;
        lab.resource("vm-3").await;
        lab.settle().await;
        lab.resolve(&fixed, "vm-1").await;
        for vm in ["vm-1", "vm-2", "vm-3", "vm-gone"] {
            lab.setting(&format!("runtime:operational-alert:{vm}"), &json!({"alert_id": vm, "state": "open",
                "resource": vm, "recommended_guard": RULE, "evidence_digest": "posture:abc"})).await;
        }
        lab.settle().await;
        // Nothing says that the problem of vm-3 is over.
        assert_eq!(lab.db.scalar("SELECT string_agg(value->>'alert_id', ',' ORDER BY key) FROM state_kv \
            WHERE key LIKE 'runtime:operational-alert:vm-%' AND value->>'state' = 'open'").await, "vm-2,vm-3");
    }

    an_alert_about_a_deleted_resource_ends_after_a_day(lab) {
        lab.resource("vm-here").await;
        for (id, resource, age) in [("a1", "vm-here", "2 days"), ("a2", "vm-gone", "2 days"), ("a3", "vm-new", "1 hour")] {
            lab.setting(&format!("runtime:operational-alert:{id}"), &json!({"alert_id": id, "state": "open", "resource": resource,
                "surface": "observation_campaign_collectors", "category": "resource_health_unavailable"})).await;
            lab.db.query(&format!("UPDATE state_kv SET updated_at = now() - interval '{age}' \
                WHERE key = 'runtime:operational-alert:{id}'")).await;
        }
        lab.settle().await;
        assert_eq!(lab.db.scalar("SELECT string_agg(value->>'resource', ',' ORDER BY key) FROM state_kv \
            WHERE key LIKE 'runtime:operational-alert:%' AND value->>'state' = 'open'").await, "vm-here,vm-new");
    }

    an_alert_about_an_agent_ends_when_it_works_again(lab) {
        lab.settle().await;
        let open = "SELECT COALESCE(string_agg(value->>'vector', ','), 'none') FROM state_kv \
            WHERE key LIKE 'runtime:operational-alert:%' AND value->>'state' = 'open'";
        let tick = async |agent: &str| {
            lab.db.query(&format!("UPDATE agent_runtime SET next_tick_at = now() WHERE agent = '{agent}'")).await;
            lab.runtime.tick_next().await.expect("tick");
            while lab.runtime.run_next().await.expect("run") {}
        };
        lab.db.query("UPDATE agent_runtime SET next_tick_at = 'infinity'").await;
        lab.db.query("UPDATE agent_runtime SET last_seen_at = now() - interval '1 hour' WHERE agent = 'Loki'").await;
        tick("Heimdall").await;
        tick("Bragi").await;
        assert_eq!(lab.db.scalar(open).await, "Agent Loki is stopped", "it stays while the agent is stopped");
        lab.db.query("UPDATE agent_runtime SET last_seen_at = now()").await;
        tick("Heimdall").await;
        tick("Bragi").await;
        assert_eq!(lab.db.scalar(open).await, "none");
    }

    a_measured_symptom_keeps_its_name_and_reason_and_is_told_once(lab) {
        let burst = |resource: &str| {
            let mut signal = lab.signal(resource, LOG_ERROR_BURST, resource);
            signal.detail = Some("40 of 100 records in AppTraces are errors".into());
            signal
        };
        // The collector stored its alert for vm-1. For vm-2 it could not.
        lab.setting("runtime:operational-alert:a1", &json!({"alert_id": "a1", "state": "open", "resource": "vm-1",
            "surface": "azure_log_observer", "category": "log_error_burst"})).await;
        lab.send(burst("vm-1")).await;
        lab.send(burst("vm-2")).await;
        lab.settle().await;
        assert_eq!(lab.count(topic::ANOMALY, "payload->>'symptom' = 'log_error_burst' \
            AND payload->>'reason' = '40 of 100 records in AppTraces are errors'").await, 2);
        assert_eq!(lab.count(topic::ACTION_RUN, "payload->>'action_type' = 'ops.scale-out'").await, 0);
        assert_eq!(lab.db.scalar("SELECT string_agg((value->>'resource') || ': ' || (value->>'vector'), ',') FROM state_kv \
            WHERE key LIKE 'runtime:operational-alert:%' AND value->>'surface' = 'agents'").await,
            "vm-2: The agents need help: signal.anomaly.log_error_burst");
    }

    two_replicas_share_the_work_without_doing_it_twice(lab) {
        for n in 0..30 {
            lab.finding(&format!("vm-{n}"), "low").await;
        }
        lab.tick_all().await;
        let workers: Vec<_> = (0..6).map(|_| {
            // Each worker has its own runtime, like a separate process.
            let runtime = AgentRuntime { wake: Arc::new(Notify::new()), ..lab.runtime.clone() };
            tokio::spawn(async move {
                let mut idle = 0;
                while idle < 10 {
                    if runtime.run_next().await.expect("run") { idle = 0; } else {
                        idle += 1;
                        tokio::time::sleep(Duration::from_millis(20)).await;
                    }
                }
            })
        }).collect();
        for worker in workers { worker.await.expect("worker"); }
        lab.settle().await;
        assert_eq!(lab.count(topic::ACTION_RUN, "payload->>'state' = 'planned'").await, 30);
        assert_eq!(lab.db.scalar("SELECT count(*) FROM state_kv \
            WHERE key LIKE 'hil_park:%'").await, "20", "Var asks a limited number of questions");
        assert_eq!(lab.db.scalar("SELECT count(*) - count(DISTINCT event_id) FROM audit_log").await, "0");
    }
}
