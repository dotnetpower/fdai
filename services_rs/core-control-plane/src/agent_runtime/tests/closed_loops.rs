// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What agents did and foresaw comes back to them: a change that worked ends its incident, and a
//! settled forecast changes how much its kind is trusted.

use super::*;
use crate::pantheon_control_loop::canonical_incident_projection::build_incident_envelopes_from_db;

const RESOLVED: &str = "payload->>'kind' = 'incident.transition' AND payload->>'to_state' = 'resolved'";

impl Lab {
    /// One pass of the policy check over the incidents. Saga has not seen its events yet.
    async fn incident_pass(&self) -> usize {
        let now = self.db.scalar("SELECT to_char(now() AT TIME ZONE 'UTC', \
            'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')").await;
        let envelopes = build_incident_envelopes_from_db(&self.db.dsn, &now).await.expect("pass");
        let count = envelopes.len();
        for made in envelopes {
            let event = NewEvent::new(&made.topic, made.correlation_id, made.idempotency_key, made.payload);
            self.publish(event).await;
        }
        count
    }

    /// A person promotes the only alert to an incident, as the Console stores it.
    async fn promote(&self) -> String {
        self.db.query("UPDATE state_kv SET value = value || jsonb_build_object( \
              'state', 'acknowledged', 'acknowledged_at', to_char(now() AT TIME ZONE 'UTC', \
              'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), 'disposition', 'promoted', \
              'disposition_class', 'service', 'disposition_reason', 'users see it') \
            WHERE key LIKE 'runtime:operational-alert:%'").await;
        assert_eq!(self.incident_pass().await, 1);
        self.settle().await;
        // Times are compared in whole seconds, and an observation must come after the incident.
        tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
        self.db.scalar("SELECT correlation_id FROM operator_incident_projection \
            WHERE valid_to_seq IS NULL AND has_canonical_incident").await
    }

    async fn incident_state(&self) -> String {
        self.db.scalar(&format!("SELECT {} FROM operator_incident_projection \
            WHERE valid_to_seq IS NULL AND has_canonical_incident",
            fdai_http_runtime::incident_state_sql!())).await
    }

    /// Closing audit entries of the incident.
    async fn closes(&self) -> String {
        self.db.scalar("SELECT count(*) FROM audit_log WHERE action_kind = 'incident.transition'").await
    }

    /// What the Console stores when a person sets the state of the incident.
    async fn triage(&self, incident: &str, status: &str) {
        self.setting(&format!("console_v1:operations:intervention:request:{status}"),
            &json!({"correlation_id": incident, "target_status": status})).await;
    }

    /// An open incident about a slow machine, and an approved start of it that runs now.
    async fn asked_on_an_incident(&self, target: &str) -> String {
        self.setting(&agents::forseti::mode_key("ops.start-vm"), &json!({"mode": "enforce"})).await;
        self.undo_was_seen("ops.start-vm", target).await;
        self.metrics(target, true).await;
        self.vm(VM, "deallocated", json!({})).await;
        self.vm(target, "deallocated", json!({})).await;
        self.db.query(&crate::operational_alert_dispatcher::build_operational_alert_persist_sql("a1",
            &crate::operational_alert_dispatcher::OperationalAlertEvent {
                source: String::from("test"), alert_kind: String::from("latency"),
                severity: crate::operational_alert_dispatcher::AlertSeverity::High,
                subscription_id: String::from("scope-1"), resource_id: String::from(VM),
                title: String::from("slow"), summary: String::from("slow"), recommended_guard: None,
                evidence_digest: String::from("metric"),
                observed_at: String::from("2026-01-01T00:00:00Z"),
            })).await;
        let incident = self.promote().await;
        self.answer(200, json!({"execution_id": "exec-1", "provider_effect_applied": true,
            "value_before": "deallocated", "value_after": "running"}));
        self.setting("hil_park:ask-1", &json!({
            "approval_id": "ask-1", "status": "pending", "submitter_oid": "person-2",
            "correlation_id": incident, "action_type": "ops.start-vm", "severity": "medium",
            "action": {"target_resource_ref": target},
            "approval_context": {"origin": "incident-action-launchpad", "reason": "asked"},
        })).await;
        self.decide_all("approve").await;
        self.decide_all("approve").await;
        assert_eq!(self.run_state(target).await, "executed");
        assert_eq!(self.incident_pass().await, 0, "Azure accepted the change, and nobody saw it yet");
        incident
    }

    /// Heimdall looks after its usual watch.
    async fn watched(mut self) -> Self {
        self.runtime.clock_offset_s = 700;
        self.observed(-700).await;
        self.settle().await;
        self
    }

    /// Settles one forecast of growing errors for a new resource.
    async fn forecast(&self, resource: &str, comes_true: bool) {
        let errors: Vec<f64> = (0..24).map(|n| 10.0 + f64::from(n)).collect();
        self.sample(resource, "error_count", 1, &errors).await;
        self.settle().await;
        self.settle_forecast(resource, comes_true).await;
    }

    async fn settle_forecast(&self, resource: &str, comes_true: bool) {
        self.db.query("UPDATE agent_state SET value = value || '{\"due_s\": 1}' \
            WHERE agent = 'Heimdall' AND key LIKE 'forecast:%'").await;
        let after = if comes_true { [20.0, 30.0, 60.0] } else { [30.0, 20.0, 20.0] };
        self.sample(resource, "error_count", 2, &after).await;
        self.settle().await;
    }
}

agent_tests! {
    a_verified_fix_of_a_promoted_finding_ends_its_incident_once(lab) {
        lab.enforce().await;
        let finding = lab.finding("vm-1", "high").await;
        lab.settle().await;
        lab.promote().await;
        lab.decide_all("approve").await;
        assert_eq!(lab.run_state("vm-1").await, "executed");
        assert_eq!(lab.incident_pass().await, 0, "nobody saw the effect yet");
        lab.resolve(&finding, "vm-1").await;
        lab.settle().await;
        assert_eq!(lab.run_state("vm-1").await, "succeeded");
        // The process stops here. Another one finds the observation in the event log, and two passes
        // before Saga writes, with another audit entry in between, are still one close.
        assert_eq!(lab.incident_pass().await, 1);
        lab.db.query("UPDATE operator_incident_projection SET last_seq = last_seq + 1 \
            WHERE valid_to_seq IS NULL").await;
        assert_eq!(lab.incident_pass().await, 1);
        assert_eq!(lab.count(topic::VERDICT, RESOLVED).await, 1);
        lab.settle().await;
        assert_eq!(lab.incident_state().await, "resolved");
        assert_eq!(lab.incident_pass().await, 0);
        assert_eq!(lab.closes().await, "1");
        let evidence = lab.db.query("SELECT entry->>'audit_writer', entry->>'resolved_by', \
              entry->'evidence'->>'observer', entry->'evidence'->>'resource_ref', \
              (entry->'evidence'->>'run_id') = (SELECT payload->>'run_id' FROM agent_event \
                WHERE topic = 'object.action-run' LIMIT 1), \
              (entry->'evidence'->>'observation_event_id') = (SELECT event_id::text FROM agent_event \
                WHERE topic = 'object.recovery-effect-observation' AND idempotency_key LIKE 'effect:%'), \
              entry->'evidence'->>'observed_at' <> '' \
            FROM audit_log WHERE action_kind = 'incident.transition'").await;
        assert_eq!(evidence, [["Saga", "verified_change", "inventory_policy_check", "vm-1", "t", "t", "t"]]);
    }

    a_verified_change_that_a_person_asked_for_on_an_incident_ends_it(lab) {
        let incident = lab.asked_on_an_incident(VM).await;
        lab.vm(VM, "running", json!({})).await;
        // An owner and a note are no state, so they do not stop the close.
        lab.setting("console_v1:operations:intervention:request:note",
            &json!({"correlation_id": incident, "action": "guidance", "reason": "looking"})).await;
        let lab = lab.watched().await;
        assert_eq!(lab.run_state(VM).await, "succeeded");
        assert_eq!(lab.incident_pass().await, 1);
        lab.settle().await;
        assert_eq!(lab.incident_state().await, "resolved");
        // A person opens it again. The old observation must not end it a second time.
        tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
        lab.triage(&incident, "investigating").await;
        assert_eq!(lab.incident_state().await, "investigating");
        assert_eq!(lab.incident_pass().await, 0);
        assert_eq!(lab.closes().await, "1");
    }

    a_change_that_a_person_already_judged_does_not_end_the_incident_again(lab) {
        let incident = lab.asked_on_an_incident(VM).await;
        lab.vm(VM, "running", json!({})).await;
        let lab = lab.watched().await;
        assert_eq!(lab.incident_pass().await, 1);
        // The person decides before Saga writes the close.
        lab.triage(&incident, "resolved").await;
        lab.settle().await;
        assert_eq!(lab.closes().await, "0", "the decision of the person stays");
        assert_eq!(lab.incident_pass().await, 0);
    }

    a_change_that_did_not_help_leaves_the_incident_open(lab) {
        lab.asked_on_an_incident(VM).await;
        // The inventory still shows the old state after the deadline, so the change is undone.
        let mut later = lab;
        later.runtime.clock_offset_s = 3600;
        later.observed(-3600).await;
        later.settle().await;
        assert_eq!(later.run_state(VM).await, "rolled_back");
        assert_eq!(later.incident_pass().await, 0);
        assert_eq!(later.incident_state().await, "open");
    }

    a_verified_change_of_another_resource_or_beside_an_open_request_ends_nothing(lab) {
        let other = VM.replace("vm-1", "vm-2");
        let incident = lab.asked_on_an_incident(&other).await;
        lab.vm(&other, "running", json!({})).await;
        let lab = lab.watched().await;
        assert_eq!(lab.run_state(&other).await, "succeeded");
        assert_eq!(lab.incident_pass().await, 0, "the slow machine itself was not repaired");
        lab.db.query(&format!("UPDATE state_kv SET value = value || '{{\"resource_ref\": \"{other}\"}}' \
            WHERE key = 'runtime:operational-alert:a1'")).await;
        lab.setting("hil_park:ask-2", &json!({"approval_id": "ask-2", "status": "pending",
            "correlation_id": incident})).await;
        assert_eq!(lab.incident_pass().await, 0, "a second change was asked for");
        lab.db.query("DELETE FROM state_kv WHERE key = 'hil_park:ask-2'").await;
        lab.db.query("UPDATE state_kv SET value = value || '{\"disposition_class\": \"security\"}' \
            WHERE key = 'runtime:operational-alert:a1'").await;
        assert_eq!(lab.incident_pass().await, 0, "only a person ends a security incident");
        lab.db.query("UPDATE state_kv SET value = value || '{\"disposition_class\": \"service\"}' \
            WHERE key = 'runtime:operational-alert:a1'").await;
        assert_eq!(lab.incident_pass().await, 1);
    }

    wrong_forecasts_lead_to_a_proposal_that_only_a_person_activates(lab) {
        for n in 0..4 {
            lab.forecast(&format!("vm-{n}"), n < 2).await;
        }
        assert_eq!(lab.count(topic::FORECAST_OUTCOME, "true").await, 4);
        assert_eq!(lab.count(topic::RULE_CANDIDATE, "true").await, 0, "four forecasts are too few");
        let few = "SELECT value->>'too_few' FROM agent_state \
            WHERE agent = 'Norns' AND key = 'experience:signal.forecast.error_count|'";
        assert_eq!(lab.db.scalar(few).await, "true");
        // FDAI changed this resource, so nobody knows whether the forecast was wrong.
        let errors: Vec<f64> = (0..24).map(|n| 10.0 + f64::from(n)).collect();
        lab.sample("vm-4", "error_count", 1, &errors).await;
        lab.settle().await;
        lab.publish(NewEvent::new(topic::ACTION_RUN, "c", "run:x:1", json!({"run_id": "x",
            "state": "executed", "resource_ref": "vm-4", "action_type": "ops.none"}))).await;
        lab.settle_forecast("vm-4", false).await;
        assert_eq!(lab.count(topic::FORECAST_OUTCOME, "payload->>'outcome' = 'wrong'").await, 2);
        assert_eq!(lab.count(topic::FORECAST_OUTCOME, "payload->>'resource_ref' = 'vm-4' \
            AND payload->>'outcome' = 'prevented'").await, 1);
        assert_eq!(lab.db.scalar(few).await, "true");
        lab.forecast("vm-5", true).await;
        assert_eq!(lab.db.scalar(few).await, "false");
        let proposed = "payload->>'kind' = 'forecast_accuracy' \
            AND payload->>'effect' = 'require_approval' \
            AND payload->>'reason' = '2 of 5 forecasts of error_count were wrong'";
        assert_eq!(lab.count(topic::RULE_CANDIDATE, proposed).await, 1);
        assert_eq!(lab.count(topic::RULE, "true").await, 0, "nothing changes without a person");

        // A person chose an action for this forecast, and it needed nobody in shadow mode so far.
        let rule = "signal.forecast.error_count";
        lab.db.query(&format!("INSERT INTO agent_state (agent, key, value) VALUES \
            ('Forseti', 'action-for:{rule}', '{{\"action_type\": \"ops.scale-out\"}}'), \
            ('Forseti', 'learned:{rule}|ops.scale-out', '{{\"effect\": \"allow_auto\"}}')")).await;
        let trusted = "payload->>'rule_id' = 'signal.forecast.error_count' \
            AND payload->'route_reasons' ? 'learned_people_always_agree'";
        lab.sample("vm-6", "error_count", 1, &errors).await;
        lab.settle().await;
        assert_eq!(lab.count(topic::VERDICT, trusted).await, 1);
        let question = lab.db.scalar("SELECT value->>'approval_id' FROM state_kv \
            WHERE key LIKE 'hil_park:%' AND value->'approval_context'->>'summary' \
              LIKE '%settled forecasts: a person decides%'").await;
        lab.decide(&question, "person-1", "approve").await;
        assert_eq!(lab.count(topic::RULE, "payload->>'state' = 'active'").await, 1);
        lab.sample("vm-7", "error_count", 1, &errors).await;
        lab.settle().await;
        assert_eq!(lab.count(topic::VERDICT, trusted).await, 1);
        assert_eq!(lab.count(topic::VERDICT, "payload->>'resource_ref' = 'vm-7' \
            AND payload->>'route' = 'hil' \
            AND payload->'route_reasons' ? 'learned_needs_a_person'").await, 1);
        assert_eq!(lab.executor.called("/execute"), 0);
    }

    a_refused_proposal_about_forecasts_waits_for_twice_as_many(lab) {
        // The same signals without an action also lead to a draft of a rule, as before.
        let accuracy = "payload->>'kind' = 'forecast_accuracy'";
        for n in 0..5 {
            lab.forecast(&format!("vm-{n}"), false).await;
        }
        assert_eq!(lab.count(topic::RULE_CANDIDATE, accuracy).await, 1);
        assert_eq!(lab.decide_all("reject").await, 1);
        lab.forecast("vm-5", false).await;
        assert_eq!(lab.count(topic::RULE_CANDIDATE, accuracy).await, 1);
        assert_eq!(lab.db.scalar("SELECT value->>'quiet_until_total' FROM agent_state \
            WHERE key = 'experience:signal.forecast.error_count|'").await, "10");
        assert_eq!(lab.count(topic::RULE, "true").await, 0);
    }

    measured_causes_reach_the_discussion_and_the_person_who_approves(lab) {
        let hypothesis = |id: &str, cause: &str, status: &str, effect: &str, days: u32| format!(
            "INSERT INTO ontology_resource (id, object_type, properties, updated_at) VALUES \
               ('hyp:causal:{id}', 'CausalHypothesis', jsonb_build_object('status', '{status}', \
                 'cause_ref', '{cause}', 'effect_ref', '{effect}', 'confidence', 0.4, \
                 'mechanism', 'traffic_load_surge -> cpu_saturation'), \
                now() - interval '{days} days')");
        lab.db.query("INSERT INTO ontology_object_type (name, version, key_field, properties) \
            VALUES ('CausalHypothesis', '1.0.0', 'id', '{}'::jsonb) ON CONFLICT DO NOTHING").await;
        lab.db.query(&hypothesis("1", "/s/gateway-1", "supported", &SCALE_SET.to_uppercase(), 0)).await;
        lab.db.query(&hypothesis("2", "/s/refuted", "refuted", SCALE_SET, 0)).await;
        lab.db.query(&hypothesis("3", "/s/old", "supported", SCALE_SET, 2)).await;
        lab.db.query(&hypothesis("4", "/s/other", "supported", "vm-9", 0)).await;
        let mut values = vec![20.0; 30];
        values.push(95.0);
        lab.sample(SCALE_SET, "percentage_cpu", 1, &values).await;
        lab.sample("vm-2", "percentage_cpu", 1, &values).await;
        lab.settle().await;
        let known = format!("SELECT value->'problem'->'likely_causes' FROM agent_state \
            WHERE key LIKE 'advice:%' AND value->'problem'->>'resource_ref' = '{SCALE_SET}'");
        let known: Value = serde_json::from_str(&lab.db.scalar(&known).await).expect("json");
        assert_eq!(known, json!([{"resource_ref": "/s/gateway-1", "concept": "traffic_load_surge",
            "strength": 0.4, "evidence": "hyp:causal:1"}]));
        assert_eq!(lab.count(topic::VERDICT, "payload->>'resource_ref' = 'vm-2' \
            AND NOT payload ? 'likely_causes'").await, 1);

        lab.db.query(&format!("UPDATE agent_state SET value = value || '{{\"state\": \"answered\", \
            \"advice\": {{\"action_type\": \"ops.scale-out\", \"session_id\": \"delib-1\"}}}}' \
            WHERE key LIKE 'advice:%' AND value->'problem'->>'resource_ref' = '{SCALE_SET}'")).await;
        lab.settle().await;
        let summary = lab.db.scalar("SELECT value->'approval_context'->>'summary' FROM state_kv \
            WHERE key LIKE 'hil_park:%'").await;
        assert!(summary.contains("came before the problem: traffic load surge on gateway-1"), "{summary}");
    }

    a_service_that_uses_its_error_budget_too_fast_is_reported_once_a_day(lab) {
        // 200 requests in each five minutes. `bad` of them fail in the last hour.
        let requests = |resource: &str, bad: u32| format!(
            "INSERT INTO azure_telemetry_series (subscription_id, resource_id, resource_type, \
               metric_or_change_concept, valid_at, value) \
             SELECT 'sub-1', '{resource}', 'compute.web-app', metric, now() - n * interval '5 minutes', \
               CASE metric WHEN 'requests' THEN 200 ELSE CASE WHEN n < 12 THEN {bad} ELSE 0 END END \
             FROM generate_series(1, 280) n, unnest(ARRAY['requests', 'http5xx']) metric");
        lab.db.query(&requests("web-1", 20)).await;
        lab.db.query(&requests("web-2", 0)).await;
        lab.metrics("vm-1", true).await;
        let objective = |target: f64| json!({"resource_ref": "web-1", "target": target,
            "actor": "owner-1", "reason": "test"});
        let refused = lab.runtime.set_objective(&objective(99.9)).await.expect_err("not measured yet");
        assert_eq!(refused.1, "unknown_objective_resource");
        let check = "UPDATE agent_state SET value = '{\"at_s\": 0}' WHERE key = 'slo-check'";
        lab.db.query(check).await;
        lab.settle().await;
        let shown = lab.runtime.controls().await.expect("controls")["objectives"].clone();
        assert_eq!(shown.as_array().map(Vec::len), Some(2), "a machine has no such measure: {shown}");
        assert!(shown[0]["target"].is_null() && shown[0]["good_percent"].as_f64() < Some(100.0), "{shown}");
        let any = "payload->>'symptom' LIKE '%slo%'";
        assert_eq!(lab.count(topic::ANOMALY, any).await, 0, "nobody set an objective");
        assert_eq!(lab.runtime.set_objective(&objective(100.0)).await.expect_err("no budget").1, "invalid_request");

        // Before the last days, only the hourly table knows the requests.
        lab.db.query("INSERT INTO azure_telemetry_rollup_hourly (subscription_id, resource_id, \
              resource_type, metric_or_change_concept, bucket_hour, avg_val, min_val, max_val, p95_val, \
              sample_count) SELECT 'sub-1', 'web-1', 'compute.web-app', metric, \
              date_trunc('hour', now()) - interval '10 days', CASE metric WHEN 'requests' THEN 100000 ELSE 0 END, \
              0, 0, 0, 12 FROM unnest(ARRAY['requests', 'http5xx']) metric").await;
        lab.runtime.set_objective(&objective(99.9)).await.expect("stored");
        lab.settle().await;
        lab.db.query(check).await;
        lab.settle().await;
        let fast = "payload->>'symptom' = 'http5xx_slo_burn' AND payload->>'severity' = 'high' \
            AND payload->>'resource_ref' = 'web-1'";
        assert_eq!(lab.count(topic::ANOMALY, fast).await, 1);
        assert_eq!(lab.count(topic::ANOMALY, any).await, 1);
        assert_eq!(lab.count(topic::VERDICT, "payload->>'rule_id' = 'signal.anomaly.http5xx_slo_burn'").await, 1);
        let shown = lab.runtime.controls().await.expect("controls")["objectives"][0].clone();
        assert_eq!((&shown["resource_ref"], &shown["state"], &shown["actor"]),
            (&json!("web-1"), &json!("burns_fast"), &json!("owner-1")));
        let left = shown["left_percent"].as_f64().expect("left");
        assert!((70.0..90.0).contains(&left), "220 of about 1256 allowed errors: {shown}");

        // Nothing measured is not the same as nothing wrong.
        lab.db.query("DELETE FROM azure_telemetry_series").await;
        lab.db.query("DELETE FROM azure_telemetry_rollup_hourly").await;
        lab.db.query(check).await;
        lab.settle().await;
        let shown = lab.runtime.controls().await.expect("controls")["objectives"].clone();
        let row = shown.as_array().and_then(|rows| rows.iter().find(|row| row["measure"].is_null())).expect("row");
        assert_eq!(row["state"], "not_measured", "{shown}");
        lab.runtime.set_objective(&objective(0.0)).await.expect("removed");
        lab.settle().await;
        assert_eq!(lab.runtime.controls().await.expect("controls")["objectives"], json!([]));
    }

    a_backup_that_is_older_than_the_owner_accepts_is_reported_once(lab) {
        let list = |hours: i64| format!(
            "INSERT INTO state_kv (key, value, updated_at) SELECT 'azure_inventory:recovery_points', \
               jsonb_build_object('read_ms', ms, 'points', \
                 jsonb_build_object('vm-1', ms - {hours} * 3600000, 'vm-2', NULL)), now() \
             FROM (SELECT (extract(epoch FROM clock_timestamp()) * 1000)::bigint AS ms) \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value");
        let check = "UPDATE agent_state SET value = '{\"at_s\": 0}' WHERE key = 'slo-check'";
        let objective = |resource: &str, hours: f64| json!({"resource_ref": resource, "target": hours,
            "measure": "recovery_point", "actor": "owner-1", "reason": "test"});
        let shown = async || {
            lab.db.query(check).await;
            lab.settle().await;
            let all = lab.runtime.controls().await.expect("controls")["objectives"].clone();
            let state = |resource: &str| all.as_array().and_then(|rows| {
                rows.iter().find(|row| row["resource_ref"] == resource)?["state"].as_str().map(String::from)
            });
            (state("vm-1"), state("vm-2"))
        };
        let some = |state: &str| Some(String::from(state));
        lab.db.query(&list(30)).await;
        assert_eq!(shown().await, (some("not_measured"), some("not_measured")), "nobody set an objective");
        assert!(lab.runtime.set_objective(&objective("vm-1", 0.5)).await.is_err());
        assert!(lab.runtime.set_objective(&objective("vm-3", 24.0)).await.is_err(), "not protected");
        lab.runtime.set_objective(&objective("vm-1", 48.0)).await.expect("stored");
        assert_eq!(shown().await.0, some("kept"));
        lab.runtime.set_objective(&objective("vm-1", 24.0)).await.expect("stored");
        lab.runtime.set_objective(&objective("vm-2", 24.0)).await.expect("stored");
        assert_eq!(shown().await, (some("too_old"), some("too_old")), "no recovery point is too old as well");
        let late = "payload->>'symptom' = 'recovery_point_too_old' AND payload->>'severity' = 'medium'";
        assert_eq!(lab.count(topic::ANOMALY, late).await, 2);
        let told = lab.db.query("SELECT 1 FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' \
            AND value->>'vector' = 'The newest backup is older than the objective'").await.len();
        assert_eq!(told, 2, "the owner asked to be told, also when it is no emergency");
        let audited = "payload->>'state' = 'objective_set' AND payload->>'measure' = 'recovery_point'";
        assert_eq!(lab.count(topic::POLICY, audited).await, 3);

        // A list from long ago says nothing, and the same backup is no new problem afterwards.
        let read_at = |ms: &str| format!("UPDATE state_kv SET value = jsonb_set(value, '{{read_ms}}', \
            to_jsonb(({ms})::bigint)) WHERE key = 'azure_inventory:recovery_points'");
        lab.db.query(&read_at("0")).await;
        assert_eq!(shown().await, (some("not_measured"), some("not_measured")));
        lab.db.query(&read_at("extract(epoch FROM clock_timestamp()) * 1000")).await;
        assert_eq!(shown().await.0, some("too_old"));
        assert_eq!(lab.count(topic::ANOMALY, late).await, 2);
        lab.db.query(&list(1)).await;
        assert_eq!(shown().await.0, some("kept"));
    }

    objectives_are_checked_more_often_while_a_change_is_watched(lab) {
        let ago = |seconds: u32| format!("UPDATE agent_state SET value = \
            jsonb_build_object('at_s', extract(epoch FROM now())::bigint - {seconds}) WHERE key = 'slo-check'");
        let checked_now = "SELECT ((value->>'at_s')::bigint > extract(epoch FROM now()) - 60)::text \
            FROM agent_state WHERE key = 'slo-check'";
        lab.settle().await;
        lab.db.query(&ago(300)).await;
        lab.settle().await;
        assert_eq!(lab.db.scalar(checked_now).await, "false", "no change is watched");
        lab.db.query("INSERT INTO agent_state (agent, key, value) SELECT 'Heimdall', 'effect:run-1', \
            jsonb_build_object('run_id', 'run-1', 'action_type', 'ops.scale-in', 'resource_ref', 's/web-1', \
              'executed_s', extract(epoch FROM now())::bigint, 'deadline_s', extract(epoch FROM now())::bigint + 900)").await;
        lab.settle().await;
        assert_eq!(lab.db.scalar(checked_now).await, "true");
    }

    an_incident_that_lasts_longer_than_the_owner_accepts_is_reported_until_it_ends(lab) {
        // The step that ended an incident is stored as a later step of its history.
        // The number is one that no audit entry has, because an entry sets the opening time of its incident.
        let incident = |id: &str, resource: &str, state: &str, hours: u32, took: u32| format!(
            "DELETE FROM operator_incident_projection WHERE correlation_id = '{id}'; \
             INSERT INTO operator_incident_projection (correlation_id, valid_from_seq, last_seq, \
               projected_state, projected_vertical, projected_severity, search_document, \
               group_history_count, has_incident_activity, has_canonical_incident, \
               canonical_incident_id, canonical_opened_at, history) \
             SELECT '{id}', 900001, 900001, '{state}', 'sre', 'high', '', 1, true, true, 'id-{id}', \
               to_char(at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
               jsonb_build_array(jsonb_build_object('action_kind', 'incident.opened', 'created_at', at, \
                 'entry', jsonb_build_object('resource_ref', '{resource}'))) \
               || CASE WHEN '{state}' = 'open' THEN '[]'::jsonb ELSE jsonb_build_array(jsonb_build_object( \
                 'action_kind', 'incident.transition', 'created_at', at + interval '{took} hours', \
                 'entry', jsonb_build_object('to_state', '{state}'))) END \
             FROM (SELECT now() - interval '{hours} hours' AS at) one");
        let check = "UPDATE agent_state SET value = '{\"at_s\": 0}' WHERE key = 'slo-check'";
        let objective = |resource: &str, hours: f64| json!({"resource_ref": resource, "target": hours,
            "measure": "recovery_time", "actor": "owner-1", "reason": "test"});
        let shown = async |resource: &str| {
            lab.db.query(check).await;
            lab.settle().await;
            lab.runtime.controls().await.expect("controls")["objectives"].as_array()
                .and_then(|rows| rows.iter().find(|row| row["resource_ref"] == resource)).cloned().unwrap_or_default()
        };
        let told = async |state: &str| lab.db.query(&format!(
            "SELECT 1 FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' AND value->>'state' = '{state}' \
               AND value->>'vector' = 'An incident lasts longer than its objective'")).await.len();
        lab.db.query(&incident("i-1", "s/vm-1", "open", 5, 0)).await;
        lab.db.query(&incident("i-2", "s/vm-2", "resolved", 50, 3)).await;
        lab.db.query(&incident("i-3", "s/vm-3", "closed", 50, 3)).await;
        let before = shown("s/vm-1").await;
        assert_eq!((&before["measure"], &before["state"]), (&json!("recovery_time"), &json!("not_measured")), "{before}");
        assert!(before["open_hours"].as_f64().is_some_and(|hours| (4.9..5.1).contains(&hours)), "{before}");
        assert!(lab.runtime.set_objective(&objective("s/vm-1", 0.1)).await.is_err());
        assert!(lab.runtime.set_objective(&objective("s/vm-9", 4.0)).await.is_err(), "never seen");
        for resource in ["s/vm-1", "s/vm-2", "s/vm-3"] {
            lab.runtime.set_objective(&objective(resource, 8.0)).await.expect("stored");
        }
        assert_eq!(shown("s/vm-1").await["state"], "kept");
        for resource in ["s/vm-1", "s/vm-2", "s/vm-3"] {
            lab.runtime.set_objective(&objective(resource, 2.0)).await.expect("stored");
        }
        assert_eq!(shown("s/vm-1").await["state"], "too_long");
        let ended = shown("s/vm-2").await;
        assert_eq!((&ended["state"], &ended["recovered"]), (&json!("kept"), &json!(1)), "it is over: {ended}");
        assert!(ended["longest_hours"].as_f64().is_some_and(|hours| (2.9..3.1).contains(&hours)), "{ended}");
        assert_eq!(shown("s/vm-3").await["recovered"], 0, "closed without a recovery");
        assert_eq!(lab.count(topic::ANOMALY, "payload->>'symptom' = 'recovery_takes_too_long'").await, 1);
        assert_eq!((told("open").await, told("resolved").await), (1, 0));
        lab.db.query(&incident("i-1", "s/vm-1", "resolved", 5, 5)).await;
        assert_eq!(shown("s/vm-1").await["state"], "kept");
        lab.settle().await;
        assert_eq!((told("open").await, told("resolved").await), (0, 1), "the alert ends with the incident");
    }

    a_service_that_stays_too_slow_is_reported_once_a_day(lab) {
        // One value a minute. The last `slow` minutes take two seconds, and web-9 has almost no visitor.
        let times = |slow: u32| format!(
            "DELETE FROM azure_telemetry_series; \
             INSERT INTO azure_telemetry_series (subscription_id, resource_id, resource_type, \
               metric_or_change_concept, valid_at, value) \
             SELECT 'sub-1', resource, 'compute.web-app', 'averageresponsetime', now() - n * interval '1 minute', \
               CASE WHEN resource = 'web-9' AND n > 3 THEN 0 WHEN n <= {slow} THEN 2000 ELSE 200 END \
             FROM generate_series(1, 1200) n, unnest(ARRAY['web-1', 'web-9']) resource");
        let check = "UPDATE agent_state SET value = '{\"at_s\": 0}' WHERE key = 'slo-check'";
        let objective = |resource: &str, ms: f64| json!({"resource_ref": resource, "target": ms,
            "measure": "response_time", "actor": "owner-1", "reason": "test"});
        let shown = async |slow: u32| {
            lab.db.query(&times(slow)).await;
            lab.db.query(check).await;
            lab.settle().await;
            let all = lab.runtime.controls().await.expect("controls")["objectives"].clone();
            let row = |resource: &str| all.as_array()
                .and_then(|rows| rows.iter().find(|row| row["resource_ref"] == resource)).cloned().unwrap_or_default();
            (row("web-1"), row("web-9"))
        };
        let before = shown(5).await.0;
        assert_eq!((&before["measure"], &before["state"]), (&json!("response_time"), &json!("not_measured")), "{before}");
        assert!(before["average_ms"].as_f64().is_some_and(|ms| (200.0..220.0).contains(&ms)), "{before}");
        assert!(lab.runtime.set_objective(&objective("web-1", 5.0)).await.is_err());
        lab.runtime.set_objective(&objective("web-1", 1000.0)).await.expect("stored");
        lab.runtime.set_objective(&objective("web-9", 1000.0)).await.expect("stored");
        let (one, quiet) = shown(5).await;
        assert_eq!((&one["state"], &quiet["state"]), (&json!("kept"), &json!("not_measured")), "{one} {quiet}");
        let any = "payload->>'symptom' LIKE 'averageresponsetime_slo%'";
        assert_eq!(lab.count(topic::ANOMALY, any).await, 0, "five slow minutes are no problem");
        let late = shown(55).await.0;
        assert_eq!(late["state"], "burns_fast", "{late}");
        shown(56).await;
        assert_eq!(lab.count(topic::ANOMALY, any).await, 1);
        assert_eq!(lab.count(topic::ANOMALY, "payload->>'severity' = 'high' AND payload->>'resource_ref' = 'web-1'").await, 1);
        // People get one alert. It ends when the service is fast again.
        let told = async |state: &str| lab.db.query(&format!(
            "SELECT 1 FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' AND value->>'resource' = 'web-1' \
               AND value->>'vector' = 'A service answers slower than its objective' AND value->>'state' = '{state}'"
        )).await.len();
        assert_eq!((told("open").await, told("resolved").await), (1, 0));
        shown(0).await;
        lab.settle().await;
        assert_eq!((told("open").await, told("resolved").await), (0, 1));
        lab.runtime.set_objective(&objective("web-1", 0.0)).await.expect("removed");
        assert!(shown(56).await.0["target"].is_null());
    }

    a_rehearsal_and_a_missing_role_teach_nothing_about_a_rule(lab) {
        let refused = "dry_run_refused:azure_403:AuthorizationFailed:microsoft.storage/storageaccounts/write:Contributor";
        for (rule, reason) in [("signal.undo-rehearsal", "azure_work_failed"), ("rule-a", refused), ("rule-b", "azure_work_failed")] {
            for n in 0..3 {
                let id = format!("case:{rule}:{n}");
                let case = json!({"case_id": id, "outcome": "failed", "rule_id": rule,
                    "action_type": "remediate.tag-add", "severity": "low", "reason": reason});
                lab.publish(NewEvent::new(topic::CONTEXT_INDEX, id.clone(), id, case)).await;
            }
        }
        lab.settle().await;
        assert_eq!(lab.count(topic::RULE_CANDIDATE, "payload->>'rule_id' = 'rule-b'").await, 1);
        assert_eq!(lab.count(topic::RULE_CANDIDATE, "true").await, 1, "the other two are no fault of a rule");
    }

    a_person_reads_that_a_fixed_problem_came_back(lab) {
        let case = |id: &str, resource: &str, mode: &str, outcome: &str| format!(
            "INSERT INTO case_history (case_id, kind, correlation_id, purpose, access_scope_digest, \
               latest_revision, latest_manifest_digest, state_revision, outcome_label, \
               retention_until, deletion_due_at, legal_hold, deletion_storage_refs, created_at, \
               updated_at, metadata) VALUES ('{id}', 'action', '{id}', 'agent_learning', '{digest}', \
               1, '{digest}', 1, '{outcome}', now() + interval '400 days', \
               now() + interval '430 days', false, ARRAY[]::text[], '2026-12-20T10:00:00Z', now(), \
               '{{\"rule_id\": \"{RULE}\", \"resource_ref\": \"{resource}\", \"mode\": \"{mode}\"}}')",
            digest = "a".repeat(64)
        );
        lab.db.query(&case("case-1", "vm-1", "enforce", "succeeded")).await;
        // A dry run and a failed change fixed nothing.
        lab.db.query(&case("case-2", "vm-2", "shadow", "succeeded")).await;
        lab.db.query(&case("case-3", "vm-2", "enforce", "failed")).await;
        lab.finding("vm-1", "high").await;
        lab.finding("vm-2", "high").await;
        lab.settle().await;
        assert_eq!(lab.count(topic::VERDICT, "payload ? 'fixed_before'").await, 1);
        let told = "SELECT string_agg(value->'action'->>'target_resource_ref', ',') FROM state_kv \
            WHERE key LIKE 'hil_park:%' AND value->'approval_context'->>'summary' \
              LIKE '%FDAI fixed this on 2026-12-20, and it came back.%'";
        assert_eq!(lab.db.scalar(told).await, "vm-1");
    }

    a_signal_that_no_agent_handles_ends_with_its_proof_and_is_told_once(lab) {
        let open = "SELECT COALESCE(string_agg(value->>'resource', ',' ORDER BY value->>'resource'), 'none') FROM state_kv \
            WHERE key LIKE 'runtime:operational-alert:%' AND value->>'category' = 'agent_verdict' AND value->>'state' = 'open'";
        let round = async || {
            lab.db.query("UPDATE agent_runtime SET next_tick_at = now() WHERE agent = 'Bragi'").await;
            lab.settle().await;
        };
        for vm in ["s/busy", "s/calm", "s/gone", "s/unknown"] {
            lab.send(lab.signal(vm, "anomaly", vm)).await;
        }
        let row = |service: &str, days_ago: u64, amount: f64| crate::cost_collection::CostRow {
            day: crate::observation_campaign_collectors::utc_date_days_ago_iso(days_ago)[..10].into(),
            service: service.into(), resource_arm_id: String::new(), currency: "USD".into(), amount,
        };
        let mut rows: Vec<_> = (2..22).map(|day| row("Storage", day, 10.0)).collect();
        rows.push(row("GPU", 2, 90.0));
        lab.db.query(&crate::cost_collection::store_sql("sub-1", &rows)).await;
        lab.settle().await;
        assert_eq!(lab.db.scalar(open).await, "s/busy,s/calm,s/gone,sub-1,s/unknown");

        // Hours later the same problem goes on. People still have the alert about it.
        lab.db.query("UPDATE agent_state SET value = value || '{\"at_s\": 1}' WHERE key LIKE 'told:%'").await;
        lab.db.query("DELETE FROM agent_state WHERE key LIKE 'symptom:%'").await;
        lab.send(lab.signal("s/busy", "anomaly", "again")).await;
        round().await;
        assert_eq!(lab.db.scalar(open).await, "s/busy,s/calm,s/gone,sub-1,s/unknown", "one alert for each");

        let measured = async |id: &str, vm: &str, state: &str, ended: &str| {
            lab.setting(&format!("runtime:operational-alert:{id}"), &json!({"alert_id": id, "state": state, "resource": vm,
                "surface": "azure_log_observer", "category": "metric_stress_critical", "resolved_at": ended})).await;
        };
        measured("m1", "s/calm", "resolved", "2999-01-01T00:00:00Z").await;
        measured("m2", "s/busy", "resolved", "2999-01-01T00:00:00Z").await;
        measured("m3", "s/busy", "acknowledged", "").await;
        measured("m4", "s/unknown", "resolved", "2020-01-01T00:00:00Z").await;
        lab.db.query("INSERT INTO ontology_object_type (name, version, key_field, properties) \
            VALUES ('Change', '1', 'id', '{}') ON CONFLICT DO NOTHING").await;
        lab.db.query("INSERT INTO ontology_resource (id, object_type, properties) VALUES ('change-1', 'Change', \
            '{\"type\": \"arm.resourcechange.delete\", \"target_ref\": \"s/Gone\", \"effective_at\": \"2999-01-01T00:00:00Z\"}')").await;
        round().await;
        assert_eq!(lab.db.scalar(open).await, "s/busy,sub-1,s/unknown", "what nothing proves stays open");
        assert_eq!(lab.db.scalar("SELECT string_agg(value->>'resolved_reason', ',' ORDER BY value->>'resource') FROM state_kv \
            WHERE key LIKE 'runtime:operational-alert:%' AND value->>'category' = 'agent_verdict' AND value->>'state' = 'resolved'").await,
            "the_measurement_is_normal_again,the_resource_was_deleted");

        // The peak was a day earlier, and the next complete day costs little.
        lab.db.query("ALTER TABLE agent_event DISABLE TRIGGER USER").await;
        lab.db.query("UPDATE agent_event SET payload = payload || '{\"day\": \"2020-01-01\"}' WHERE topic = 'object.cost-anomaly'").await;
        round().await;
        assert_eq!(lab.db.scalar(open).await, "s/busy,sub-1,s/unknown", "it costs as much on the next day");
        lab.db.query(&crate::cost_collection::store_sql("sub-1", &[row("GPU", 2, 3.0)])).await;
        round().await;
        assert_eq!(lab.db.scalar(open).await, "s/busy,s/unknown");
    }
}
