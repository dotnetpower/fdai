// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The PostgreSQL event log that agents exchange events through.
//!
//! An event and one delivery row for each receiving agent are written together. A worker locks a
//! delivery row, lets the agent handle it, and commits the agent's own events, memory, and the
//! finished delivery at once. If the process stops, PostgreSQL drops the lock and the event is
//! delivered again.

use fdai_agents::{spec::subscribers_of, AgentEvent, AgentName, NewEvent, SPECS};
use super::Ports;
use fdai_http_runtime::event_seal;
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgWireClient};
use fdai_http_runtime::serde_json::{self, Value};
use std::sync::Arc;

/// A chain of events this long means that agents keep triggering each other.
const MAX_HOPS: i64 = 40;
/// About half an hour, so that a restart of another service needs no person.
const MAX_ATTEMPTS: i64 = 14;
/// After about two minutes of failed attempts, people should know.
pub(crate) const TELL_AFTER_ATTEMPTS: i64 = 8;

/// One claimed delivery. The transaction that claimed it still holds its lock.
pub(crate) struct Claimed {
    pub(crate) agent: AgentName,
    pub(crate) event: AgentEvent,
    pub(crate) hop: i64,
}

/// The transaction of one agent while it handles an event or a tick.
pub(crate) struct AgentTx<'a> {
    pub(crate) client: &'a mut PgWireClient,
    pub(crate) agent: AgentName,
    /// Seconds since 1970, from the database clock.
    pub(crate) now_s: i64,
    pub(crate) ports: Arc<Ports>,
    /// The event that caused this work, and how long its chain is.
    cause: Option<(i64, i64)>,
}

pub(crate) type Rows = Vec<Vec<Option<String>>>;

pub(crate) fn cell(row: &[Option<String>], index: usize) -> &str {
    row.get(index).and_then(Option::as_deref).unwrap_or("")
}

impl<'a> AgentTx<'a> {
    pub(crate) fn new(client: &'a mut PgWireClient, agent: AgentName, now_s: i64, ports: Arc<Ports>) -> Self {
        Self { client, agent, now_s, ports, cause: None }
    }

    pub(crate) fn caused_by(mut self, claimed: &Claimed) -> Self {
        self.cause = Some((claimed.event.seq, claimed.hop));
        self
    }

    pub(crate) async fn sql(&mut self, sql: &str) -> Result<Rows, String> {
        Ok(self.client.simple_query(sql).await?.rows)
    }

    /// Publishes an event as this agent. Returns `None` when it was already published.
    pub(crate) async fn publish(&mut self, event: NewEvent) -> Result<Option<i64>, String> {
        let (cause, hop) = self.cause.map_or((None, 0), |(seq, hop)| (Some(seq), hop + 1));
        if hop > MAX_HOPS {
            return Err(String::from("event_chain_too_long"));
        }
        publish(self.client, self.agent, &event, cause, hop).await
    }

    /// Reads and locks one entry until the transaction ends.
    pub(crate) async fn state(&mut self, key: &str) -> Result<Option<Value>, String> {
        let read = format!(
            "SELECT value::text FROM agent_state WHERE agent = '{}' AND key = {} FOR UPDATE",
            self.agent,
            pg_quote_literal(key)
        );
        let mut rows = self.sql(&read).await?;
        if rows.is_empty() {
            // A missing row has no lock, so two first writers would overwrite each other.
            let name = pg_quote_literal(&format!("agent-state:{}:{key}", self.agent));
            self.sql(&format!("SELECT pg_advisory_xact_lock(hashtextextended({name}, 0))")).await?;
            rows = self.sql(&read).await?;
        }
        rows.first().map(|row| parse_json(cell(row, 0))).transpose()
    }

    /// The entries whose key starts with `prefix`, oldest first.
    pub(crate) async fn states(
        &mut self,
        prefix: &str,
        limit: usize,
    ) -> Result<Vec<(String, Value)>, String> {
        let rows = self
            .sql(&format!(
                "SELECT key, value::text FROM agent_state WHERE agent = '{}' \
                 AND starts_with(key, {}) ORDER BY updated_at, key LIMIT {limit}",
                self.agent,
                pg_quote_literal(prefix)
            ))
            .await?;
        rows.iter().map(|row| Ok((cell(row, 0).to_string(), parse_json(cell(row, 1))?))).collect()
    }

    pub(crate) async fn set_state(&mut self, key: &str, value: &Value) -> Result<(), String> {
        self.sql(&format!(
            "INSERT INTO agent_state (agent, key, value) VALUES ('{}', {}, {}::jsonb) \
             ON CONFLICT (agent, key) DO UPDATE \
             SET value = EXCLUDED.value, updated_at = clock_timestamp()",
            self.agent,
            pg_quote_literal(key),
            json_literal(value)
        ))
        .await
        .map(|_| ())
    }

    /// Starts a part of the work that may fail without the rest. [`Self::end_part`] ends it.
    pub(crate) async fn begin_part(&mut self) -> Result<(), String> {
        self.sql("SAVEPOINT part").await.map(|_| ())
    }

    /// Undoes a failed part and returns its error. An outer error means that the database failed.
    pub(crate) async fn end_part<T>(
        &mut self,
        result: Result<T, String>,
    ) -> Result<Option<String>, String> {
        let end = if result.is_ok() { "" } else { "ROLLBACK TO SAVEPOINT part; " };
        self.sql(&format!("{end}RELEASE SAVEPOINT part")).await?;
        Ok(result.err())
    }

    pub(crate) async fn delete_state(&mut self, key: &str) -> Result<(), String> {
        self.sql(&format!(
            "DELETE FROM agent_state WHERE agent = '{}' AND key = {}",
            self.agent,
            pg_quote_literal(key)
        ))
        .await
        .map(|_| ())
    }
}

pub(crate) fn parse_json(raw: &str) -> Result<Value, String> {
    serde_json::from_str(raw).map_err(|_| String::from("stored_json_invalid"))
}

/// PostgreSQL refuses the null character inside `jsonb`.
fn storable(value: &Value) -> String {
    value.to_string().replace("\\u0000", "")
}

/// A quoted JSON literal.
pub(crate) fn json_literal(value: &Value) -> String {
    pg_quote_literal(&storable(value))
}

/// The seal of an event that the isolated executor relies on, as SQL. It covers the payload as the
/// database keeps it. Without the token of the executor there is nothing to seal for.
fn seal_of(publisher: AgentName, event: &NewEvent) -> Result<String, String> {
    if !event_seal::SEALED_TOPICS.contains(&event.topic.as_str()) {
        return Ok(String::from("NULL"));
    }
    let stored = parse_json(&storable(&event.payload))?;
    let seal = event_seal::seal(&event.topic, &publisher.to_string(), &stored);
    Ok(seal.map_or_else(|| String::from("NULL"), |seal| pg_quote_literal(&seal)))
}

/// Writes an event and its deliveries in the caller's transaction.
pub(crate) async fn publish(
    client: &mut PgWireClient,
    publisher: AgentName,
    event: &NewEvent,
    cause: Option<i64>,
    hop: i64,
) -> Result<Option<i64>, String> {
    event.validate(publisher).map_err(|reason| format!("{reason}:{publisher}:{}", event.topic))?;
    let receivers: Vec<String> =
        subscribers_of(&event.topic).map(|agent| format!("'{agent}'")).collect();
    let ordering = pg_quote_literal(&event.ordering_key);
    let payload = json_literal(&event.payload);
    let seal = seal_of(publisher, event)?;
    let rows = client
        .simple_query(&format!(
            "WITH added AS ( \
               INSERT INTO agent_event (topic, publisher, correlation_id, causation_seq, hop, \
                 idempotency_key, ordering_key, payload, seal) \
               VALUES ({}, '{publisher}', {}, {}, {hop}, {}, {ordering}, {payload}::jsonb, {seal}) \
               ON CONFLICT (topic, idempotency_key) DO NOTHING RETURNING seq), \
             sent AS ( \
               INSERT INTO agent_event_delivery (agent, seq, ordering_key) \
               SELECT receiver, added.seq, {ordering} \
               FROM added, unnest(ARRAY[{}]::text[]) AS receiver) \
             SELECT seq FROM added",
            pg_quote_literal(&event.topic),
            pg_quote_literal(&event.correlation_id),
            cause.map_or_else(|| String::from("NULL"), |seq| seq.to_string()),
            pg_quote_literal(&event.idempotency_key),
            receivers.join(", "),
        ))
        .await?
        .rows;
    Ok(rows.first().and_then(|row| cell(row, 0).parse().ok()))
}

/// Locks the next event that is ready, inside the caller's transaction.
pub(crate) async fn claim(client: &mut PgWireClient) -> Result<Option<Claimed>, String> {
    let blocking: Vec<String> = SPECS
        .iter()
        .filter(|spec| spec.stops_on_failure)
        .map(|spec| format!("'{}'", spec.name))
        .collect();
    let rows = client
        .simple_query(&format!(
            "SELECT d.agent, e.seq, e.event_id, e.topic, e.publisher, e.correlation_id, \
               e.idempotency_key, e.ordering_key, \
               to_char(e.emitted_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
               floor(extract(epoch FROM e.emitted_at))::bigint, e.payload::text, e.hop \
             FROM agent_event_delivery d JOIN agent_event e ON e.seq = d.seq \
             WHERE d.state = 'pending' AND d.next_attempt_at <= statement_timestamp() \
               AND NOT EXISTS (SELECT 1 FROM agent_event_delivery earlier \
                 WHERE earlier.agent = d.agent AND earlier.ordering_key = d.ordering_key \
                   AND earlier.seq < d.seq AND earlier.state <> 'done' \
                   AND (earlier.state = 'pending' OR earlier.agent IN ({}))) \
             ORDER BY d.seq LIMIT 1 FOR UPDATE OF d SKIP LOCKED",
            blocking.join(", ")
        ))
        .await?
        .rows;
    let Some(row) = rows.first() else {
        return Ok(None);
    };
    let agent = |index| {
        AgentName::parse(cell(row, index)).ok_or_else(|| String::from("unknown_agent_in_event_log"))
    };
    Ok(Some(Claimed {
        agent: agent(0)?,
        hop: cell(row, 11).parse().unwrap_or(0),
        event: AgentEvent {
            seq: cell(row, 1).parse().map_err(|_| String::from("event_sequence_invalid"))?,
            event_id: cell(row, 2).to_string(),
            topic: cell(row, 3).to_string(),
            publisher: agent(4)?,
            correlation_id: cell(row, 5).to_string(),
            idempotency_key: cell(row, 6).to_string(),
            ordering_key: cell(row, 7).to_string(),
            emitted_at: cell(row, 8).to_string(),
            emitted_at_s: cell(row, 9).parse().unwrap_or(0),
            payload: parse_json(cell(row, 10))?,
        },
    }))
}

/// Marks the claimed delivery as handled, in the same transaction as the agent's work.
pub(crate) async fn complete(
    client: &mut PgWireClient,
    agent: AgentName,
    seq: i64,
) -> Result<(), String> {
    client
        .simple_query(&format!(
            "UPDATE agent_event_delivery SET state = 'done', completed_at = clock_timestamp(), \
               attempts = attempts + 1, last_error = NULL WHERE agent = '{agent}' AND seq = {seq}; \
             UPDATE agent_runtime SET events_handled = events_handled + 1, \
               last_event_at = clock_timestamp(), last_seen_at = clock_timestamp() \
             WHERE agent = '{agent}'"
        ))
        .await
        .map(|_| ())
}

/// Schedules another attempt with a growing delay, and sets the event aside after the last one.
pub(crate) async fn record_failure(
    client: &mut PgWireClient,
    agent: AgentName,
    seq: i64,
    error: &str,
) -> Result<(), String> {
    let error: String = error.chars().take(400).collect();
    let error = pg_quote_literal(&error);
    client
        .simple_query(&format!(
            "UPDATE agent_event_delivery SET attempts = attempts + 1, last_error = {error}, \
               state = CASE WHEN attempts + 1 >= {MAX_ATTEMPTS} THEN 'dead' ELSE 'pending' END, \
               next_attempt_at = clock_timestamp() \
                 + make_interval(secs => LEAST(300, power(2, attempts))) \
             WHERE agent = '{agent}' AND seq = {seq} AND state = 'pending'; \
             UPDATE agent_runtime SET last_error = {error}, last_error_at = clock_timestamp() \
             WHERE agent = '{agent}'"
        ))
        .await
        .map(|_| ())
}

/// Returns events that were set aside to the queue. Returns how many there were.
pub(crate) async fn redrive(
    client: &mut PgWireClient,
    agent: Option<AgentName>,
) -> Result<usize, String> {
    let only = agent.map(|name| format!(" AND agent = '{name}'")).unwrap_or_default();
    let findings = client
        .simple_query(&format!(
            "WITH again AS (DELETE FROM agent_state WHERE agent = 'Forseti' \
               AND starts_with(key, 'unjudge:'){only} RETURNING agent, key, value) \
             INSERT INTO agent_state (agent, key, value) \
             SELECT agent, substr(key, 3), value - 'attempts' FROM again \
             ON CONFLICT DO NOTHING RETURNING key"
        ))
        .await?
        .rows
        .len();
    Ok(findings + client
        .simple_query(&format!(
            "UPDATE agent_event_delivery SET state = 'pending', attempts = 0, \
               next_attempt_at = clock_timestamp() WHERE state = 'dead'{only} RETURNING seq"
        ))
        .await?
        .rows
        .len())
}

const EXPIRED_BATCH: usize = 2_000;
const EXPIRED_BATCHES: usize = 5;

/// Deletes old events that every receiver has handled. Samples are kept for a shorter time. What
/// Heimdall saw of an undo is kept longer, because the executor uses it as evidence for 90 days.
pub(crate) async fn delete_expired(client: &mut PgWireClient) -> Result<(), String> {
    // Records from before the first run of this rule keep the 30 days that were promised for them.
    client
        .simple_query(
            "INSERT INTO agent_state (agent, key, value) \
             VALUES ('Muninn', 'short_copies_since', to_jsonb(statement_timestamp())) ON CONFLICT DO NOTHING",
        )
        .await?;
    // Each kind has its own index and limit: looking through every event for the few old ones took
    // seconds in a large installation, and one limit for all let the samples pile up.
    for due in [
        "e.payload->>'kind' LIKE 'sample.%' AND e.emitted_at < statement_timestamp() - interval '2 days'",
        // The audit log keeps every receipt, and the ontology keeps every change of the inventory.
        "(e.topic = 'object.audit-entry' OR e.payload->>'kind' = 'change.delta') \
          AND e.emitted_at < statement_timestamp() - interval '7 days' \
          AND e.emitted_at >= (SELECT (value #>> '{}')::timestamptz FROM agent_state \
            WHERE agent = 'Muninn' AND key = 'short_copies_since')",
        "NOT e.payload ? 'undo_kind' AND e.emitted_at < statement_timestamp() - interval '30 days'",
        "e.emitted_at < statement_timestamp() - interval '100 days'",
    ] {
        for _ in 0..EXPIRED_BATCHES {
            let deleted = client
                .simple_query(&format!(
                    "DELETE FROM agent_event WHERE seq IN ( \
                       SELECT e.seq FROM agent_event e WHERE {due} \
                         AND NOT EXISTS (SELECT 1 FROM agent_event_delivery d \
                           WHERE d.seq = e.seq AND d.state <> 'done') \
                       ORDER BY e.emitted_at LIMIT {EXPIRED_BATCH})"
                ))
                .await?;
            if deleted.command_tag != format!("DELETE {EXPIRED_BATCH}") {
                break;
            }
        }
    }
    // Notes that only matter for a while. Nothing else removes them.
    client
        .simple_query(
            "DELETE FROM agent_state WHERE \
               (starts_with(key, 'changed:') AND updated_at < statement_timestamp() - interval '1 day') \
               OR ((starts_with(key, 'disputed:') OR starts_with(key, 'bad:')) \
                 AND updated_at < statement_timestamp() - interval '3 days') \
               OR (starts_with(key, 'conversation:') \
                 AND updated_at < statement_timestamp() - interval '30 days')",
        )
        .await?;
    // Closed cases after their end date, unless somebody has to keep them.
    client
        .simple_query(
            "WITH due AS (SELECT case_id FROM case_history WHERE purpose = 'agent_learning' \
                 AND deletion_due_at < statement_timestamp() AND legal_hold = FALSE \
                 AND deleted_at IS NULL ORDER BY deletion_due_at, case_id LIMIT 1000), \
               chunks AS (DELETE FROM case_history_chunk WHERE case_id IN (SELECT case_id FROM due)), \
               revisions AS (DELETE FROM case_history_revision \
                 WHERE case_id IN (SELECT case_id FROM due)) \
             DELETE FROM case_history WHERE case_id IN (SELECT case_id FROM due)",
        )
        .await
        .map(|_| ())
}
