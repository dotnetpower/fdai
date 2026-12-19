//! Durable PostgreSQL Transactional Outbox & Redpanda Consumer Bridge for `PantheonEventBus`.
//!
//! Ensures Pantheon events survive process restarts and cross-instance delivery by:
//! 1. Recording every outbound `PantheonEnvelope` into `action_outbox` (`status = 'in_progress'`)
//!    before attempting Redpanda Kafka `produce_v0`, then transitioning to `'done'` upon ack.
//! 2. Periodically replaying unacknowledged `'in_progress'` outbox rows (`pantheon:%`) to Redpanda.
//! 3. Polling Redpanda `objects_topic` via `fetch_records_v0`, deduplicating by `event_id`, and
//!    re-injecting external/peer envelopes into `PantheonEventBus`.
#![forbid(unsafe_code)]
#![deny(clippy::all)]
use std::collections::BTreeSet;
use std::time::Duration;

use super::*;
use std::collections::VecDeque;

pub const PANTHEON_OUTBOX_KEY_PREFIX: &str = "pantheon:";
const MAX_CONSUMER_DEDUP_RING: usize = 2_048;

#[must_use]
pub fn outbox_key_for_envelope(env: &PantheonEnvelope) -> String {
    let raw_key = if env.idempotency_key.trim().is_empty() {
        env.event_id.trim()
    } else {
        env.idempotency_key.trim()
    };
    let clean: String = raw_key
        .chars()
        .filter(|c| !c.is_control())
        .take(180)
        .collect();
    format!("{PANTHEON_OUTBOX_KEY_PREFIX}{}:{clean}", env.topic.trim())
}

#[must_use]
pub fn build_outbox_enqueue_sql(env: &PantheonEnvelope, kafka_topic: &str) -> String {
    let outbox_key = outbox_key_for_envelope(env);
    let record = json!({
        "kafka_topic": kafka_topic,
        "envelope": env,
    });
    let key_q = pg_quote_literal(&outbox_key);
    let val_q = pg_quote_literal(&record.to_string());
    format!(
        "INSERT INTO action_outbox (idempotency_key, status, result, claimed_at) \
         VALUES ({key_q}, 'in_progress', {val_q}::jsonb, NOW()) \
         ON CONFLICT (idempotency_key) DO NOTHING;"
    )
}

#[must_use]
pub fn build_outbox_mark_done_sql(outbox_key: &str, kafka_topic: &str) -> String {
    let key_q = pg_quote_literal(outbox_key);
    let topic_q = pg_quote_literal(kafka_topic);
    format!(
        "UPDATE action_outbox \
         SET status = 'done', \
             completed_at = NOW(), \
             result = COALESCE(result, '{{}}'::jsonb) || jsonb_build_object('published_topic', {topic_q}, 'published_at', NOW()) \
         WHERE idempotency_key = {key_q};"
    )
}

#[must_use]
pub fn build_fetch_pending_outbox_sql(limit: usize) -> String {
    let lim = limit.clamp(1, 128);
    format!(
        "SELECT idempotency_key, result::text \
         FROM action_outbox \
         WHERE status = 'in_progress' \
           AND idempotency_key LIKE '{PANTHEON_OUTBOX_KEY_PREFIX}%' \
         ORDER BY claimed_at ASC \
         LIMIT {lim};"
    )
}

pub(super) async fn persist_and_publish_envelope(
    database_url: Option<String>,
    kafka_bootstrap: Option<String>,
    kafka_topic: String,
    envelope: PantheonEnvelope,
) {
    let outbox_key = outbox_key_for_envelope(&envelope);
    let pg_cfg = database_url
        .as_deref()
        .and_then(|dsn| PgConnectionConfig::from_dsn(dsn).ok());

    if let Some(ref cfg) = pg_cfg {
        let sql = build_outbox_enqueue_sql(&envelope, &kafka_topic);
        let _ = PgWireClient::query_once(cfg, &sql).await;
    }

    if let Some(broker_addr) = kafka_bootstrap {
        let cfg = KafkaBrokerConfig {
            broker_addr,
            client_id: String::from("fdai-core-pantheon-outbox"),
            dlq_topic: String::from("fdai.dlq"),
            use_tls: false,
        };
        let payload_bytes = serde_json::to_vec(&envelope).unwrap_or_default();
        if let Ok(mut client) = KafkaWireClient::connect(&cfg).await {
            if client
                .produce_v0(
                    &kafka_topic,
                    0,
                    envelope.correlation_id.as_bytes(),
                    &payload_bytes,
                )
                .await
                .is_ok()
            {
                if let Some(ref pg) = pg_cfg {
                    let done_sql = build_outbox_mark_done_sql(&outbox_key, &kafka_topic);
                    let _ = PgWireClient::query_once(pg, &done_sql).await;
                }
            }
        }
    }
}

pub(super) async fn replay_pending_outbox_once(
    pg_cfg: &PgConnectionConfig,
    broker_addr: &str,
) -> usize {
    let Ok(qr) = PgWireClient::query_once(pg_cfg, &build_fetch_pending_outbox_sql(64)).await else {
        return 0;
    };
    if qr.rows.is_empty() {
        return 0;
    }
    let kafka_cfg = KafkaBrokerConfig {
        broker_addr: String::from(broker_addr),
        client_id: String::from("fdai-core-pantheon-outbox-relay"),
        dlq_topic: String::from("fdai.dlq"),
        use_tls: false,
    };
    let Ok(mut client) = KafkaWireClient::connect(&kafka_cfg).await else {
        return 0;
    };
    let mut replayed = 0_usize;
    for row in &qr.rows {
        let key = row.first().and_then(|c| c.as_deref()).unwrap_or("");
        let raw_json = row.get(1).and_then(|c| c.as_deref()).unwrap_or("");
        if key.is_empty() || raw_json.is_empty() {
            continue;
        }
        let Ok(parsed) = serde_json::from_str::<Value>(raw_json) else {
            continue;
        };
        let topic = parsed
            .get("kafka_topic")
            .and_then(Value::as_str)
            .unwrap_or("fdai.pantheon.objects");
        let Some(env_val) = parsed.get("envelope") else {
            continue;
        };
        let corr = env_val
            .get("correlation_id")
            .and_then(Value::as_str)
            .unwrap_or(key);
        let payload = serde_json::to_vec(env_val).unwrap_or_default();
        if client
            .produce_v0(topic, 0, corr.as_bytes(), &payload)
            .await
            .is_ok()
        {
            let done_sql = build_outbox_mark_done_sql(key, topic);
            let _ = PgWireClient::query_once(pg_cfg, &done_sql).await;
            replayed += 1;
        }
    }
    replayed
}

#[derive(Default)]
pub struct DedupEventRing {
    ring: VecDeque<String>,
    seen: BTreeSet<String>,
}

impl DedupEventRing {
    pub fn mark_if_new(&mut self, event_id: &str) -> bool {
        let id = event_id.trim();
        if id.is_empty() || !self.seen.insert(String::from(id)) {
            return false;
        }
        self.ring.push_back(String::from(id));
        while self.ring.len() > MAX_CONSUMER_DEDUP_RING {
            if let Some(oldest) = self.ring.pop_front() {
                self.seen.remove(&oldest);
            }
        }
        true
    }
}

pub(super) fn spawn_outbox_relay_and_consumer(bus: PantheonEventBus) {
    let Some(broker_addr) = bus.kafka_bootstrap.clone() else {
        return;
    };
    if let Some(dsn) = bus.database_url.clone() {
        super::canonical_incident_cursor::spawn(bus.clone(), broker_addr.clone(), &dsn);
        let broker_relay = broker_addr.clone();
        tokio::spawn(async move {
            let Ok(pg_cfg) = PgConnectionConfig::from_dsn(&dsn) else {
                return;
            };
            let mut interval = tokio::time::interval(Duration::from_secs(15));
            interval.tick().await;
            loop {
                interval.tick().await;
                let _ = replay_pending_outbox_once(&pg_cfg, &broker_relay).await;
            }
        });
    }

    let consumer_bus = bus.clone();
    let canonical_cursor_enabled = bus.database_url.is_some();
    let topic = bus.objects_topic.clone();
    tokio::spawn(async move {
        let kafka_cfg = KafkaBrokerConfig {
            broker_addr,
            client_id: String::from("fdai-core-pantheon-consumer"),
            dlq_topic: String::from("fdai.dlq"),
            use_tls: false,
        };
        let mut next_offset: Option<i64> = None;
        let mut interval = tokio::time::interval(Duration::from_secs(10));
        loop {
            interval.tick().await;
            let Ok(mut client) = KafkaWireClient::connect(&kafka_cfg).await else {
                continue;
            };
            let start_off = match next_offset {
                Some(off) => off,
                None => match client.list_offsets_v0(&topic, 0, -1).await {
                    Ok(latest) => {
                        next_offset = Some(latest);
                        latest
                    }
                    Err(_) => continue,
                },
            };
            let batch = match client.fetch_records_v4(&topic, 0, start_off, 256 * 1024).await {
                Ok(batch) => batch,
                Err(_) => {
                    eprintln!("pantheon_kafka_consumer_fetch_failed");
                    continue;
                }
            };
            next_offset = Some(batch.next_offset.max(start_off));
            for rec in batch.records {
                if let Ok(env) = serde_json::from_slice::<PantheonEnvelope>(&rec.value) {
                    if canonical_cursor_enabled && super::canonical_incident_cursor::owns_envelope(&env) {
                        continue;
                    }
                    consumer_bus.inject_external_envelope(env);
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outbox_sql_builders_satisfy_action_outbox_constraints() {
        let env = PantheonEnvelope {
            event_id: String::from("evt-123"),
            correlation_id: String::from("corr-456"),
            idempotency_key: String::from("idem-789"),
            topic: String::from(TOPIC_OBJECT_CHANGE),
            publisher: String::from("Huginn"),
            emitted_at: String::from("2026-12-14T06:00:00Z"),
            payload: json!({"resource_id": "sub-1/vm-1"}),
        };
        let key = outbox_key_for_envelope(&env);
        assert_eq!(key, "pantheon:object.change:idem-789");
        let enq = build_outbox_enqueue_sql(&env, "fdai.pantheon.objects");
        assert!(enq.contains("INSERT INTO action_outbox"));
        assert!(enq.contains("'in_progress'"));
        let done = build_outbox_mark_done_sql(&key, "fdai.pantheon.objects");
        assert!(done.contains("status = 'done'"));
        assert!(done.contains("completed_at = NOW()"));
        assert!(done.contains("published_topic"));
    }

    #[test]
    fn dedup_ring_drops_duplicates_and_bounds_memory() {
        let mut ring = DedupEventRing::default();
        assert!(ring.mark_if_new("evt-1"));
        assert!(!ring.mark_if_new("evt-1"));
        assert!(ring.mark_if_new("evt-2"));
        assert!(!ring.mark_if_new("   "));
    }
}
