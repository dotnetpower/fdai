// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What people are told about a finding or an agent, and when the message ends.

use super::*;

agent_tests! {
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
}
