// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! When an agent counts as seen, and when it counts as stopped.

use super::*;

agent_tests! {
    a_restart_does_not_make_agents_look_stopped(lab) {
        lab.settle().await;
        lab.db.query("UPDATE agent_runtime SET last_seen_at = now() - interval '1 hour', next_tick_at = 'infinity'").await;
        let look = async || {
            lab.db.query("UPDATE agent_runtime SET next_tick_at = now() WHERE agent = 'Heimdall'").await;
            lab.runtime.tick_next().await.expect("tick");
            lab.count(topic::AGENT_HEALTH, "payload->>'state' = 'stopped'").await
        };
        assert_eq!(look().await, 0, "the others get time to run");
        assert_eq!(look().await, 0);
        lab.db.query("UPDATE agent_state SET value = jsonb_set(value, '{at_s}', '0') WHERE key = 'watch-back'").await;
        assert_eq!(look().await, 14, "an agent that stays away is reported");
    }

    a_stop_names_an_error_only_when_it_is_the_last_thing_that_happened(lab) {
        lab.settle().await;
        lab.db.query("UPDATE agent_runtime SET last_error = 'lock timeout', next_tick_at = 'infinity', \
            last_seen_at = now() - interval '1 hour', last_error_at = now() - interval '2 hours' \
            WHERE agent IN ('Loki', 'Njord')").await;
        lab.db.query("UPDATE agent_runtime SET last_error_at = now() - interval '50 minutes' WHERE agent = 'Njord'").await;
        lab.db.query("UPDATE agent_runtime SET next_tick_at = now() WHERE agent = 'Heimdall'").await;
        while lab.runtime.tick_next().await.expect("tick") {}
        let reasons = lab.db.query("SELECT payload->>'agent', payload->>'reason' FROM agent_event \
            WHERE topic = 'object.agent-health' AND payload->>'state' = 'stopped' ORDER BY 1").await;
        assert_eq!(reasons, [["Loki", ""], ["Njord", "lock timeout"]]);
    }

    a_busy_agent_stays_seen_and_a_hanging_one_does_not(lab) {
        lab.settle().await;
        let beat = Duration::from_millis(40);
        let seen = async || lab.db.scalar("SELECT (last_seen_at > now() - interval '1 minute')::text \
            FROM agent_runtime WHERE agent = 'Loki'").await;
        let forget = async || {
            lab.db.query("UPDATE agent_runtime SET last_seen_at = now() - interval '1 hour' WHERE agent = 'Loki'").await;
        };
        forget().await;
        let loki = AgentName::parse("Loki").expect("name");
        lab.runtime.while_seen(loki, beat, tokio::time::sleep(beat * 4)).await;
        assert_eq!(seen().await, "true");
        let hangs = async {
            tokio::time::sleep(Duration::from_secs(4)).await;
            forget().await;
            tokio::time::sleep(beat * 10).await;
        };
        lab.runtime.while_seen(loki, beat, hangs).await;
        assert_eq!(seen().await, "false", "no sign of life after too many beats");
    }

    each_stop_of_an_agent_is_one_alert(lab) {
        lab.settle().await;
        lab.db.query("UPDATE agent_runtime SET next_tick_at = 'infinity'").await;
        // Only the health check runs, so nothing else ends an alert.
        let look = async |agent: &str, away: &str| {
            lab.db.query(&format!("UPDATE agent_runtime SET last_seen_at = now() - interval '{away}' WHERE agent = '{agent}'")).await;
            lab.db.query("UPDATE agent_runtime SET next_tick_at = now() WHERE agent = 'Heimdall'").await;
            lab.runtime.tick_next().await.expect("tick");
            while lab.runtime.run_next().await.expect("run") {}
            let rows = lab.db.query("SELECT value->>'vector', value->>'state' FROM state_kv \
                WHERE key LIKE 'runtime:operational-alert:%' ORDER BY value->>'state', value->>'vector'").await;
            rows.iter().map(|row| row.join(": ")).collect::<Vec<_>>().join(", ")
        };
        for _ in 0..3 {
            assert_eq!(look("Loki", "1 hour").await, "Agent Loki is stopped: open", "a lasting state is one alert");
        }
        assert_eq!(look("Njord", "1 hour").await, "Agent Loki is stopped: open, Agent Njord is stopped: open");
        assert_eq!(look("Loki", "0 s").await, "Agent Njord is stopped: open, Agent Loki is stopped: resolved");
        assert_eq!(look("Loki", "1 hour").await,
            "Agent Loki is stopped: open, Agent Njord is stopped: open, Agent Loki is stopped: resolved",
            "a stop that returns is a new alert");
    }
}
