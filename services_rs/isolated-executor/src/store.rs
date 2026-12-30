// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Keeps dry runs, executions, and target locks in PostgreSQL.
//!
//! An execution is reserved before the provider is called and every later step is one more audit
//! revision. After a restart, the same request finds its execution again and never repeats it.

use fdai_agents::promotion::{
    stopped, ACTION_TYPES_KEY, KILL_SWITCH_KEY, MODE_KEY_PREFIX, RUNTIME_POLICY_KEY,
};
use fdai_agents::python_task::PythonTask;
use fdai_agents::safeguard::UNDO_VERIFIED;
use fdai_agents::workload::home;
use fdai_contracts::digest::{now_unix_secs_i64, sha256_hex_raw, sha256_prefixed_hex};
use fdai_http_runtime::event_seal;
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde_json::{self, Value};

/// The executor's role may write only keys with this start.
const PREFIX: &str = "isolated-executor";
/// Thor starts the clock a moment after Var published the approval.
const CLOCK_MARGIN_S: i64 = 600;
/// One change has one approval. More rows than this with the same content are not from Core.
const MAX_MATCHES: usize = 20;

pub(crate) enum Store {
    Database(PgConnectionConfig),
    /// The database address is missing or not valid, so nothing can be recorded or changed.
    Unavailable,
    #[cfg(test)]
    Memory(std::sync::Mutex<Memory>),
}

#[cfg(test)]
#[derive(Default)]
pub(crate) struct Memory {
    pub(crate) values: std::collections::BTreeMap<String, Value>,
}

pub(crate) enum Reserved {
    New,
    /// The same request was reserved before.
    Known(Value),
    Locked,
}

fn literal(value: &Value) -> String {
    // PostgreSQL cannot store the NUL character in a JSON document.
    pg_quote_literal(&value.to_string().replace("\\u0000", ""))
}

fn dry_run_key(id: &str) -> String {
    format!("{PREFIX}:dry-run:{id}")
}

fn execution_key(id: &str) -> String {
    format!("{PREFIX}:exec:{id}")
}

fn lock_key(target: &str) -> String {
    format!("{PREFIX}:lock:{}", sha256_prefixed_hex(target.as_bytes()))
}

fn put(key: &str, value: &Value) -> String {
    format!(
        "INSERT INTO state_kv (key, value, updated_at) VALUES ({}, {}::jsonb, now()) \
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = now(); ",
        pg_quote_literal(key),
        literal(value)
    )
}

/// The audit record of one step. Two writers of the same step conflict, so only one succeeds.
fn closure(record: &Value) -> String {
    let id = record["execution_id"].as_str().unwrap_or("");
    let revision = record["revision"].as_i64().unwrap_or(1);
    let key = sha256_prefixed_hex(format!("thor-closure:{id}").as_bytes());
    let digest = sha256_prefixed_hex(record.to_string().as_bytes());
    let chained = sha256_prefixed_hex(format!("{key}:{revision}:{digest}").as_bytes());
    format!(
        "INSERT INTO executor_audit_closure \
           (closure_key, closure_revision, audit_closure_digest, record_digest, record) \
         VALUES ('{key}', {revision}, '{chained}', '{digest}', {}::jsonb); ",
        literal(record)
    )
}

/// Whether Core sealed this row (payload, seal) in the last `max_age_s`. The time is part of the
/// seal, so an old event does not become new when somebody writes it again.
fn sealed_within(row: &[Option<String>], topic: &str, publisher: &str, max_age_s: i64) -> bool {
    let cell = |index: usize| row.get(index).and_then(Option::as_deref);
    let Some(payload) = cell(0).and_then(|raw| serde_json::from_str(raw).ok()) else {
        return false;
    };
    cell(1)
        .and_then(|seal| event_seal::sealed_at(seal, topic, publisher, &payload))
        .is_some_and(|at| now_unix_secs_i64().saturating_sub(at) <= max_age_s + CLOCK_MARGIN_S)
}

fn parse(raw: Option<&str>) -> Result<Option<Value>, String> {
    raw.map(|raw| serde_json::from_str(raw).map_err(|_| String::from("stored_record_invalid")))
        .transpose()
}

impl Store {
    pub(crate) fn from_env() -> Self {
        ["FDAI_DATABASE_URL", "FDAI_STATE_STORE_DSN"]
            .iter()
            .find_map(|name| std::env::var(name).ok().filter(|dsn| !dsn.trim().is_empty()))
            .and_then(|dsn| PgConnectionConfig::from_dsn(dsn.trim()).ok())
            .map_or(Self::Unavailable, Self::Database)
    }

    pub(crate) fn database(&self) -> Option<&PgConnectionConfig> {
        match self {
            Self::Database(cfg) => Some(cfg),
            _ => None,
        }
    }

    async fn rows(&self, sql: &str) -> Result<Vec<Vec<Option<String>>>, String> {
        let cfg = self.database().ok_or_else(|| String::from("execution_store_unavailable"))?;
        PgWireClient::query_once(cfg, sql).await.map(|result| result.rows)
    }

    async fn transaction(&self, sql: &str) -> Result<(), String> {
        self.rows(&format!("BEGIN; {sql} COMMIT;")).await.map(|_| ())
    }

    async fn value(&self, key: &str) -> Result<Option<Value>, String> {
        #[cfg(test)]
        if let Self::Memory(memory) = self {
            return Ok(memory.lock().unwrap_or_else(|e| e.into_inner()).values.get(key).cloned());
        }
        let sql = format!("SELECT value::text FROM state_kv WHERE key = {}", pg_quote_literal(key));
        let rows = self.rows(&sql).await?;
        parse(rows.first().and_then(|row| row.first()).and_then(Option::as_deref))
    }

    pub(crate) async fn save_dry_run(&self, id: &str, record: &Value) -> Result<(), String> {
        #[cfg(test)]
        if let Self::Memory(memory) = self {
            let mut memory = memory.lock().unwrap_or_else(|e| e.into_inner());
            memory.values.insert(dry_run_key(id), record.clone());
            return Ok(());
        }
        self.transaction(&format!(
            "{} DELETE FROM state_kv WHERE starts_with(key, '{PREFIX}:dry-run:') \
             AND updated_at < now() - interval '1 day';",
            put(&dry_run_key(id), record)
        ))
        .await
    }

    pub(crate) async fn dry_run(&self, id: &str) -> Result<Option<Value>, String> {
        self.value(&dry_run_key(id)).await
    }

    pub(crate) async fn execution(&self, id: &str) -> Result<Option<Value>, String> {
        self.value(&execution_key(id)).await
    }

    /// Reserves the request and locks its target in one step.
    pub(crate) async fn reserve(&self, record: &Value) -> Result<Reserved, String> {
        let field = |name: &str| record[name].as_str().unwrap_or("");
        let (id, target) = (field("execution_id"), field("logical_target"));
        #[cfg(test)]
        if let Self::Memory(memory) = self {
            let mut memory = memory.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(known) = memory.values.get(&execution_key(id)) {
                return Ok(Reserved::Known(known.clone()));
            }
            if memory.values.contains_key(&lock_key(target)) {
                return Ok(Reserved::Locked);
            }
            memory.values.insert(execution_key(id), record.clone());
            memory.values.insert(lock_key(target), serde_json::json!({"execution_id": id}));
            return Ok(Reserved::New);
        }
        let cfg = self.database().ok_or_else(|| String::from("execution_store_unavailable"))?;
        let mut client = PgWireClient::connect(cfg).await?;
        let outcome = async {
            // One reservation at a time. Nothing here waits for the network.
            client
                .simple_query("BEGIN; SELECT pg_advisory_xact_lock(hashtext('isolated-executor'))")
                .await?;
            let found = client
                .simple_query(&format!(
                    "SELECT (SELECT value::text FROM state_kv WHERE key = {}), \
                       (SELECT value->>'execution_id' FROM state_kv WHERE key = {})",
                    pg_quote_literal(&execution_key(id)),
                    pg_quote_literal(&lock_key(target))
                ))
                .await?
                .rows;
            let cell = |index: usize| {
                found.first().and_then(|row| row.get(index)).and_then(Option::as_deref)
            };
            if let Some(known) = parse(cell(0))? {
                return Ok(Reserved::Known(known));
            }
            if cell(1).is_some() {
                return Ok(Reserved::Locked);
            }
            let intent_key = sha256_prefixed_hex(format!("thor-intent:{id}").as_bytes());
            let intent_digest = sha256_prefixed_hex(record.to_string().as_bytes());
            client
                .simple_query(&format!(
                    "INSERT INTO executor_audit_intent (intent_key, intent_digest, record) \
                     VALUES ('{intent_key}', '{intent_digest}', {record_sql}::jsonb); \
                     INSERT INTO executor_idempotency_reservation (idempotency_key, result) \
                     VALUES ({}, jsonb_build_object('execution_id', {}::text)) \
                     ON CONFLICT (idempotency_key) DO UPDATE SET result = EXCLUDED.result; \
                     {}{}COMMIT;",
                    pg_quote_literal(field("idempotency_key")),
                    pg_quote_literal(id),
                    put(&lock_key(target), &serde_json::json!({"execution_id": id})),
                    put(&execution_key(id), record),
                    record_sql = literal(record),
                ))
                .await?;
            Ok(Reserved::New)
        }
        .await;
        // Closing the connection also ends a transaction that is still open.
        let _ = client.terminate().await;
        outcome
    }

    /// Stores the next step of an execution, and frees the target when `release` is set.
    pub(crate) async fn save(&self, record: &mut Value, release: bool) -> Result<(), String> {
        record["revision"] = Value::from(record["revision"].as_i64().unwrap_or(0) + 1);
        let id = record["execution_id"].as_str().unwrap_or("").to_string();
        let lock = lock_key(record["logical_target"].as_str().unwrap_or(""));
        #[cfg(test)]
        if let Self::Memory(memory) = self {
            let mut memory = memory.lock().unwrap_or_else(|e| e.into_inner());
            memory.values.insert(execution_key(&id), record.clone());
            if release {
                memory.values.remove(&lock);
            }
            return Ok(());
        }
        let unlock = if release {
            format!(
                "DELETE FROM state_kv WHERE key = {} AND value->>'execution_id' = {}; ",
                pg_quote_literal(&lock),
                pg_quote_literal(&id)
            )
        } else {
            String::new()
        };
        self.transaction(&format!("{}{}{unlock}", closure(record), put(&execution_key(&id), record)))
            .await
    }

    /// Whether an agent really published this decision. The caller's own words are not enough.
    ///
    /// A decision that allows a change has a `max_age_s` and needs the seal of Core, because other
    /// services can write to the event log too. An order to undo a change never gets too old, and
    /// it needs no seal: it can only bring back the value that this service recorded, and a new
    /// token must not make an undo impossible.
    pub(crate) async fn agent_published(
        &self,
        publisher: &str,
        topic: &str,
        facts: &Value,
        max_age_s: Option<i64>,
    ) -> Result<bool, String> {
        #[cfg(test)]
        if let Self::Memory(memory) = self {
            let memory = memory.lock().unwrap_or_else(|e| e.into_inner());
            let events = memory.values.get(&format!("event:{publisher}:{topic}"));
            return Ok(events.and_then(Value::as_array).into_iter().flatten().any(|event| {
                facts
                    .as_object()
                    .is_some_and(|facts| facts.iter().all(|(name, value)| &event[name] == value))
            }));
        }
        let recent = max_age_s.map_or_else(String::new, |age| {
            format!("AND emitted_at > now() - interval '{} seconds' ", age + CLOCK_MARGIN_S)
        });
        let rows = self
            .rows(&format!(
                "SELECT payload::text, seal FROM agent_event WHERE publisher = {} AND topic = {} \
                 {recent}AND payload @> {}::jsonb ORDER BY seq DESC LIMIT {MAX_MATCHES}",
                pg_quote_literal(publisher),
                pg_quote_literal(topic),
                literal(facts)
            ))
            .await?;
        let Some(age) = max_age_s else {
            return Ok(!rows.is_empty());
        };
        let sealed = rows.iter().any(|row| sealed_within(row, topic, publisher, age));
        if !sealed && !rows.is_empty() {
            eprintln!("executor ignored a {topic} event of {publisher}: it has no valid seal of Core");
        }
        Ok(sealed)
    }

    /// Whether the last thing that Heimdall saw of this kind of undo is that it worked. A later
    /// failure overrides an earlier success.
    pub(crate) async fn undo_was_seen(&self, kind: &str, max_age_s: i64) -> Result<bool, String> {
        const TOPIC: &str = "object.recovery-effect-observation";
        #[cfg(test)]
        if let Self::Memory(memory) = self {
            let memory = memory.lock().unwrap_or_else(|e| e.into_inner());
            let events = memory.values.get(&format!("event:Heimdall:{TOPIC}"));
            let mut newest_first = events.and_then(Value::as_array).into_iter().flatten().rev();
            let last = newest_first.find(|event| event["undo_kind"] == kind);
            return Ok(last.is_some_and(|event| event["outcome"] == UNDO_VERIFIED));
        }
        let rows = self
            .rows(&format!(
                "SELECT payload::text, seal, payload->>'outcome' FROM agent_event \
                 WHERE publisher = 'Heimdall' AND topic = '{TOPIC}' \
                   AND emitted_at > now() - interval '{} seconds' \
                   AND payload @> {}::jsonb ORDER BY seq DESC LIMIT 1",
                max_age_s + CLOCK_MARGIN_S,
                literal(&Value::from_iter([("undo_kind", kind)]))
            ))
            .await?;
        Ok(rows.first().is_some_and(|row| {
            row.get(2).and_then(Option::as_deref) == Some(UNDO_VERIFIED)
                && sealed_within(row, TOPIC, "Heimdall", max_age_s)
        }))
    }

    /// Why this action type may not change anything now, or `None` when it may. Thor checks the same
    /// before it asks, but this service holds the rights in Azure, so it does not rely on that.
    pub(crate) async fn withheld(&self, action: &str) -> Result<Option<&'static str>, String> {
        let switch = self.value(KILL_SWITCH_KEY).await?;
        let policy = self.value(RUNTIME_POLICY_KEY).await?;
        if let Some(reason) = stopped(switch.as_ref(), policy.as_ref()) {
            return Ok(Some(reason));
        }
        let mode = self.value(&format!("{MODE_KEY_PREFIX}{action}")).await?;
        let enforced = mode.is_some_and(|value| value["mode"] == "enforce");
        Ok(if enforced { None } else { Some("action_type_is_in_shadow_mode") })
    }

    /// What the catalog declares for an action type. Core stores the catalog, and this service reads
    /// the limits of a change there, not from the caller.
    pub(crate) async fn action_type(&self, name: &str) -> Result<Option<Value>, String> {
        #[cfg(test)]
        if let Self::Memory(memory) = self {
            let memory = memory.lock().unwrap_or_else(|e| e.into_inner());
            return Ok(memory.values.get(&format!("action-type:{name}")).cloned());
        }
        let rows = self
            .rows(&format!(
                "SELECT entry::text FROM state_kv, \
                 jsonb_array_elements(value->'action_types') AS entry \
                 WHERE key = {} AND entry->>'name' = {} LIMIT 1",
                pg_quote_literal(ACTION_TYPES_KEY),
                pg_quote_literal(name)
            ))
            .await?;
        parse(rows.first().and_then(|row| row.first()).and_then(Option::as_deref))
    }

    /// Records a request that this service refused. The same refusal is recorded once a day, so a
    /// caller that asks again every few seconds does not fill the audit.
    pub(crate) async fn save_refusal(&self, record: &Value, day: u64) -> Result<(), String> {
        let content = sha256_prefixed_hex(record.to_string().as_bytes());
        let key = sha256_prefixed_hex(format!("thor-refusal:{day}:{content}").as_bytes());
        #[cfg(test)]
        if let Self::Memory(memory) = self {
            let mut memory = memory.lock().unwrap_or_else(|e| e.into_inner());
            memory.values.insert(format!("refusal:{key}"), record.clone());
            return Ok(());
        }
        let chained = sha256_prefixed_hex(format!("{key}:1:{content}").as_bytes());
        self.transaction(&format!(
            "INSERT INTO executor_audit_closure \
               (closure_key, closure_revision, audit_closure_digest, record_digest, record) \
             VALUES ('{key}', 1, '{chained}', '{content}', {}::jsonb) ON CONFLICT DO NOTHING;",
            literal(record)
        ))
        .await
    }

    /// The stored Python task, only when its content still has the hash in its reference.
    pub(crate) async fn python_task(&self, reference: &str) -> Result<Option<PythonTask>, String> {
        let manifest = match self {
            #[cfg(test)]
            Self::Memory(memory) => {
                let memory = memory.lock().unwrap_or_else(|e| e.into_inner());
                memory.values.get(&format!("task:{reference}")).map(Value::to_string)
            }
            _ => self
                .rows(&format!(
                    "SELECT manifest::text FROM python_task_artifact WHERE artifact_ref = {}",
                    pg_quote_literal(reference)
                ))
                .await?
                .into_iter()
                .next()
                .and_then(|row| row.into_iter().next())
                .flatten(),
        };
        let task = manifest.and_then(|text| serde_json::from_str::<PythonTask>(&text).ok());
        Ok(task.filter(|task| {
            let hash = sha256_hex_raw(task.canonical().as_bytes());
            task.check().is_ok() && task.reference(&hash) == reference
        }))
    }

    /// The subscription of a resource in the current inventory. An app has the one of its cluster.
    pub(crate) async fn subscription_of(&self, target: &str) -> Result<Option<String>, String> {
        let target = home(target);
        #[cfg(test)]
        if let Self::Memory(memory) = self {
            let memory = memory.lock().unwrap_or_else(|e| e.into_inner());
            return Ok(memory
                .values
                .get(&format!("subscription:{target}"))
                .and_then(Value::as_str)
                .map(String::from));
        }
        let rows = self
            .rows(&format!(
                "SELECT properties->'properties'->>'subscriptionId' FROM ontology_resource \
                 WHERE id = {} AND object_type = 'Resource'",
                pg_quote_literal(target)
            ))
            .await?;
        Ok(rows.into_iter().next().and_then(|row| row.into_iter().next()).flatten())
    }
}
