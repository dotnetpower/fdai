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
}
