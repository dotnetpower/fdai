use super::{
    canonical_incident_projection::AUTO_INCIDENT_CORRELATION_PREFIX, deterministic_uuid_v4, json,
    pg_quote_literal, sha256_hex, KafkaBrokerConfig, KafkaWireClient, PantheonAgent,
    PantheonEnvelope, PantheonEventBus, PgConnectionConfig, PgWireClient, Value,
    TOPIC_OBJECT_VERDICT,
};
use fdai_http_runtime::serde_json;
use std::time::Duration;

const PARTITION: i32 = 0;
const MAX_RECORDS_PER_TICK: usize = 64;

pub(super) fn owns_envelope(env: &PantheonEnvelope) -> bool {
    env.correlation_id
        .starts_with(AUTO_INCIDENT_CORRELATION_PREFIX)
        && matches!(
            env.payload.get("kind").and_then(Value::as_str),
            Some("incident.open" | "incident.transition")
        )
}

fn canonical_action(env: &PantheonEnvelope) -> Option<&'static str> {
    if !owns_envelope(env)
        || env.topic != TOPIC_OBJECT_VERDICT
        || env.publisher != PantheonAgent::Forseti.as_str()
        || env.payload["producer_principal"] != PantheonAgent::Forseti.as_str()
        || env.payload["mode"] != "shadow"
        || env.payload["execution_authority"] != false
    {
        return None;
    }
    let (action, label, key_label) = match env.payload["kind"].as_str()? {
        "incident.open" if env.payload["state"] == "open" => {
            ("incident.open", "incident-open", "open")
        }
        "incident.transition" if env.payload["to_state"] == "resolved" => {
            ("incident.transition", "incident-resolve", "resolve")
        }
        _ => return None,
    };
    let incident_id = env.payload["incident_id"].as_str()?;
    if incident_id.is_empty()
        || env.payload["action_kind"] != action
        || env.event_id
            != deterministic_uuid_v4(&format!(
                "{label}:{}:{}",
                env.correlation_id, env.emitted_at
            ))
        || env.idempotency_key != format!("incident:{key_label}:{incident_id}:{}", env.emitted_at)
    {
        return None;
    }
    Some(action)
}

fn checkpoint_key(cfg: &KafkaBrokerConfig, topic: &str) -> String {
    let stream = sha256_hex(
        json!([cfg.broker_addr, topic, PARTITION])
            .to_string()
            .as_bytes(),
    );
    format!("runtime:canonical-incident-cursor:v1:{stream}")
}

async fn load_checkpoint(pg: &mut PgWireClient, key: &str) -> Result<Option<i64>, &'static str> {
    let key = pg_quote_literal(key);
    let result = pg
        .simple_query(&format!(
            "SELECT value->>'next_offset' FROM state_kv WHERE key = {key}"
        ))
        .await
        .map_err(|_| "incident_cursor_read_failed")?;
    match result.rows.as_slice() {
        [] => Ok(None),
        [row] => match row.as_slice() {
            [Some(value)] => value
                .parse::<i64>()
                .ok()
                .filter(|offset| *offset >= 0)
                .map(Some)
                .ok_or("incident_cursor_invalid"),
            _ => Err("incident_cursor_invalid"),
        },
        _ => Err("incident_cursor_invalid"),
    }
}

async fn initialize_checkpoint(
    pg: &mut PgWireClient,
    key: &str,
    offset: i64,
) -> Result<i64, &'static str> {
    let quoted = pg_quote_literal(key);
    pg.simple_query(&format!(
        "INSERT INTO state_kv (key, value, updated_at) \
         VALUES ({quoted}, jsonb_build_object('next_offset', {offset}::bigint), now()) \
         ON CONFLICT (key) DO NOTHING"
    ))
    .await
    .map_err(|_| "incident_cursor_initialize_failed")?;
    load_checkpoint(pg, key)
        .await?
        .ok_or("incident_cursor_missing_after_initialize")
}

async fn advance_checkpoint(
    pg: &mut PgWireClient,
    key: &str,
    from: i64,
    to: i64,
) -> Result<(), &'static str> {
    if to <= from {
        return Ok(());
    }
    let key = pg_quote_literal(key);
    pg.simple_query(&format!(
        "UPDATE state_kv SET value = jsonb_build_object('next_offset', {to}::bigint), \
         updated_at = now() WHERE key = {key} AND value->>'next_offset' = '{from}'"
    ))
    .await
    .map(|_| ())
    .map_err(|_| "incident_cursor_write_failed")
}

pub(super) fn covered_open_sql(env: &PantheonEnvelope) -> Option<String> {
    let incident = pg_quote_literal(env.payload["incident_id"].as_str()?);
    let correlation = pg_quote_literal(&env.correlation_id);
    let emitted = pg_quote_literal(&env.emitted_at);
    Some(format!(
        "SELECT 1 FROM operator_incident_projection \
         WHERE correlation_id = {correlation} AND canonical_incident_id = {incident} \
           AND valid_to_seq IS NULL AND has_canonical_incident AND (\
             projected_state NOT IN ('closed', 'resolved') OR EXISTS (SELECT 1 FROM audit_log \
               WHERE correlation_id = {correlation} AND action_kind = 'incident.transition' \
                 AND entry->>'incident_id' = {incident} \
                 AND entry->>'to_state' IN ('closed', 'resolved') \
                 AND (entry->>'recorded_at')::timestamptz >= {emitted}::timestamptz))"
    ))
}

async fn saga_acknowledged(
    pg: &mut PgWireClient,
    env: &PantheonEnvelope,
    action: &str,
) -> Result<bool, &'static str> {
    let event = pg_quote_literal(&env.event_id);
    let correlation = pg_quote_literal(&env.correlation_id);
    let key = pg_quote_literal(&env.idempotency_key);
    let payload = pg_quote_literal(&env.payload.to_string());
    let action_lit = pg_quote_literal(action);
    let existing_open = if action == "incident.open" {
        let query = covered_open_sql(env).ok_or("incident_id_invalid")?;
        format!("EXISTS ({query})")
    } else {
        String::from("false")
    };
    let result = pg
        .simple_query(&format!(
            "SELECT CASE WHEN EXISTS (SELECT 1 FROM audit_log \
              WHERE event_id = {event}::uuid AND correlation_id = {correlation} \
                AND action_kind = {action_lit} AND entry->>'idempotency_key' = {key} \
                AND entry @> {payload}::jsonb) THEN 'recorded' \
             WHEN EXISTS (SELECT 1 FROM audit_log WHERE event_id = {event}::uuid) THEN 'conflict' \
             WHEN {existing_open} THEN 'recorded' ELSE 'pending' END"
        ))
        .await
        .map_err(|_| "incident_cursor_audit_read_failed")?;
    match result
        .rows
        .first()
        .and_then(|row| row.first())
        .and_then(Option::as_deref)
    {
        Some("recorded") => Ok(true),
        Some("pending") => Ok(false),
        Some("conflict") => Err("incident_cursor_audit_conflict"),
        _ => Err("incident_cursor_audit_invalid"),
    }
}

async fn run_tick(
    bus: &PantheonEventBus,
    pg_cfg: &PgConnectionConfig,
    cfg: &KafkaBrokerConfig,
) -> Result<(), &'static str> {
    let topic = &bus.objects_topic;
    let key = checkpoint_key(cfg, topic);
    let mut pg = PgWireClient::connect(pg_cfg)
        .await
        .map_err(|_| "incident_cursor_database_unavailable")?;
    let mut broker = KafkaWireClient::connect(cfg)
        .await
        .map_err(|_| "incident_cursor_broker_unavailable")?;
    let latest = broker
        .list_offsets_v0(topic, PARTITION, -1)
        .await
        .map_err(|_| "incident_cursor_latest_unavailable")?;
    let earliest = broker
        .list_offsets_v0(topic, PARTITION, -2)
        .await
        .map_err(|_| "incident_cursor_earliest_unavailable")?;
    if earliest < 0 || earliest > latest {
        return Err("incident_cursor_broker_bounds_invalid");
    }
    let start = match load_checkpoint(&mut pg, &key).await? {
        Some(offset) => offset,
        None => initialize_checkpoint(&mut pg, &key, latest).await?,
    };
    if start < earliest || start > latest {
        return Err("incident_cursor_outside_retention");
    }
    let batch = broker
        .fetch_records_v4(topic, PARTITION, start, 256 * 1024)
        .await
        .map_err(|_| "incident_cursor_fetch_failed")?;
    let mut next = start;
    for record in batch.records.into_iter().take(MAX_RECORDS_PER_TICK) {
        if record.offset < next {
            continue;
        }
        match serde_json::from_slice::<PantheonEnvelope>(&record.value) {
            Ok(env) if owns_envelope(&env) => {
                if let Some(action) = canonical_action(&env) {
                    if !saga_acknowledged(&mut pg, &env, action).await? {
                        // The volatile publish dedup ring is not a storage acknowledgement.
                        bus.verdict_tx
                            .send(env)
                            .map_err(|_| "incident_cursor_saga_unavailable")?;
                        break;
                    }
                } else {
                    eprintln!(
                        "incident_cursor_rejected_invalid_envelope offset={}",
                        record.offset
                    );
                }
            }
            Ok(_) => {}
            Err(_) => eprintln!(
                "incident_cursor_rejected_invalid_json offset={}",
                record.offset
            ),
        }
        next = record
            .offset
            .checked_add(1)
            .ok_or("incident_cursor_offset_overflow")?;
    }
    advance_checkpoint(&mut pg, &key, start, next).await
}

pub(super) fn spawn(bus: PantheonEventBus, broker_addr: String, dsn: &str) {
    let Ok(pg_cfg) = PgConnectionConfig::from_dsn(dsn) else {
        eprintln!("incident_cursor_database_config_invalid");
        return;
    };
    let cfg = KafkaBrokerConfig {
        broker_addr,
        client_id: "fdai-core-incident-cursor".into(),
        dlq_topic: "fdai.dlq".into(),
        use_tls: false,
    };
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(10));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            interval.tick().await;
            if let Err(code) = run_tick(&bus, &pg_cfg, &cfg).await {
                eprintln!("{code}");
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_cursor_rejects_rebound_or_authority_bearing_incidents() {
        let correlation = "inc-corr-fixture";
        let emitted_at = "2026-01-01T00:00:00Z";
        let mut env = PantheonEnvelope {
            event_id: deterministic_uuid_v4(&format!("incident-open:{correlation}:{emitted_at}")),
            correlation_id: correlation.into(),
            idempotency_key: format!("incident:open:fixture-id:{emitted_at}"),
            topic: TOPIC_OBJECT_VERDICT.into(),
            publisher: PantheonAgent::Forseti.as_str().into(),
            emitted_at: emitted_at.into(),
            payload: json!({
                "kind": "incident.open", "action_kind": "incident.open",
                "producer_principal": PantheonAgent::Forseti.as_str(),
                "mode": "shadow", "execution_authority": false,
                "incident_id": "fixture-id", "state": "open",
            }),
        };
        assert_eq!(canonical_action(&env), Some("incident.open"));
        env.payload["execution_authority"] = json!(true);
        assert_eq!(canonical_action(&env), None);
        env.payload["execution_authority"] = json!(false);
        env.payload["incident_id"] = json!("different-id");
        assert_eq!(canonical_action(&env), None);
        assert!(owns_envelope(&env));
    }
}
