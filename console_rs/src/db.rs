// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Bounded Pure-Rust PostgreSQL execution handle (`fdai-adapter-postgres`).
//! Enforces concurrency limits, query timeouts, loopback write guards, and honest
//! `not-measured` envelopes (never fabricates `0` when offline).

use fdai_adapter_postgres::{pg_quote_literal, PgConnectionConfig, PgQueryResult, PgWireClient};
use fdai_http_runtime::incident_interventions::{
    record_intervention, Intervention, InterventionError, InterventionOutcome,
};
use fdai_http_runtime::rule_switch::{save_rule_switch_sql, SwitchedBy};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::Semaphore;

const MAX_CONCURRENT_PG_QUERIES: usize = 12;
const QUERY_TIMEOUT: Duration = Duration::from_secs(8);

/// Rejects multi-statement SQL injections and non-read-only leading statements before
/// dispatching to `BEGIN TRANSACTION READ ONLY`. Allows a single trailing semicolon and
/// ignores semicolons inside single-quoted SQL literals.
pub fn reject_unsafe_readonly_sql(sql: &str) -> Result<&str, String> {
    let trimmed = sql.trim();
    if trimmed.is_empty() {
        return Err(String::from("empty_readonly_sql"));
    }
    let body = trimmed.strip_suffix(';').unwrap_or(trimmed).trim();
    let bytes = body.as_bytes();
    let mut in_single_quote = false;
    let mut i = 0_usize;
    while i < bytes.len() {
        let b = bytes[i];
        if in_single_quote {
            if b == b'\'' {
                if i + 1 < bytes.len() && bytes[i + 1] == b'\'' {
                    i += 2;
                    continue;
                }
                in_single_quote = false;
            }
        } else if b == b'\'' {
            in_single_quote = true;
        } else if b == b';' {
            return Err(String::from("unsafe_multi_statement_readonly_sql"));
        }
        i += 1;
    }
    if in_single_quote {
        return Err(String::from("unterminated_sql_literal"));
    }
    let first_word = body
        .split_whitespace()
        .next()
        .unwrap_or("")
        .trim_start_matches('(')
        .to_ascii_uppercase();
    if !matches!(first_word.as_str(), "SELECT" | "WITH" | "VALUES" | "SHOW") {
        return Err(String::from("unsafe_non_readonly_sql"));
    }
    Ok(body)
}

#[derive(Clone, Debug, Default)]
pub struct DbHealthSnapshot {
    pub configured: bool,
    pub reachable: Option<bool>,
    pub last_observed_epoch_s: Option<u64>,
    pub last_error_code: Option<String>,
}

struct DbHealthAtomic {
    configured: bool,
    // 0 = None, 1 = Some(false), 2 = Some(true)
    reachable: AtomicU8,
    // 0 = None, >0 = Some(epoch_s)
    last_observed_epoch_s: AtomicU64,
    // 0 = None, 1 = pg_query_failed, 2 = pg_query_timeout
    last_error_code: AtomicU8,
}

impl DbHealthAtomic {
    fn new(configured: bool) -> Self {
        Self {
            configured,
            reachable: AtomicU8::new(0),
            last_observed_epoch_s: AtomicU64::new(0),
            last_error_code: AtomicU8::new(0),
        }
    }

    fn record_ok(&self, ts: u64) {
        self.reachable.store(2, Ordering::Relaxed);
        self.last_observed_epoch_s.store(ts, Ordering::Relaxed);
        self.last_error_code.store(0, Ordering::Relaxed);
    }

    fn record_err(&self, ts: u64, is_timeout: bool) {
        self.reachable.store(1, Ordering::Relaxed);
        self.last_observed_epoch_s.store(ts, Ordering::Relaxed);
        self.last_error_code
            .store(if is_timeout { 2 } else { 1 }, Ordering::Relaxed);
    }

    fn snapshot(&self) -> DbHealthSnapshot {
        let reachable = match self.reachable.load(Ordering::Relaxed) {
            1 => Some(false),
            2 => Some(true),
            _ => None,
        };
        let ts = self.last_observed_epoch_s.load(Ordering::Relaxed);
        let last_observed_epoch_s = if ts == 0 { None } else { Some(ts) };
        let last_error_code = match self.last_error_code.load(Ordering::Relaxed) {
            1 => Some(String::from("pg_query_failed")),
            2 => Some(String::from("pg_query_timeout")),
            _ => None,
        };
        DbHealthSnapshot {
            configured: self.configured,
            reachable,
            last_observed_epoch_s,
            last_error_code,
        }
    }
}

/// The saved Azure scope as Core applies it: with `autoInclude`, the subscriptions Core found by
/// itself (`observed_subscriptions.rs`) are appended. Editing in Settings reads the raw record.
pub(crate) const EFFECTIVE_AZURE_SCOPE_SELECT: &str = "SELECT (CASE \
     WHEN s.value->>'autoInclude' = 'true' AND s.value->>'disconnected' IS DISTINCT FROM 'true' \
     THEN jsonb_set(s.value, '{scopes}', COALESCE(s.value->'scopes', '[]'::jsonb) || COALESCE(a.value->'scopes', '[]'::jsonb)) \
     ELSE s.value END)::text, to_char(s.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
     FROM state_kv s LEFT JOIN state_kv a ON a.key = 'runtime:azure-scope:automatic:v1' \
     WHERE s.key = 'settings:onboarding:azure-scope:v1' LIMIT 1";

#[derive(Clone)]
pub struct DbHandle {
    cfg: Option<PgConnectionConfig>,
    allow_mutations: bool,
    allow_settings_writes: bool,
    sem: Arc<Semaphore>,
    health: Arc<DbHealthAtomic>,
    shared_reads: Arc<crate::shared_reads::SharedReads>,
}

fn is_loopback_host(host: &str) -> bool {
    let low = host.trim().to_ascii_lowercase();
    low == "127.0.0.1" || low == "localhost" || low == "::1"
}

/// A second act of a person under the same key replaces the record of the first one, so the first is
/// kept beside it. A repeat within a minute is the same act, and FDAI's own records keep only the newest.
fn keeps_earlier_record_sql(actor: &str, kind: &str) -> String {
    let actor = actor.trim().to_ascii_lowercase();
    // What a person sees or writes in the chat is saved over and over and has its own screens.
    let own_view = kind.starts_with("chat_") || kind == "resources_view_choice";
    if own_view || actor.is_empty() || actor.starts_with("fdai") || actor.starts_with("system") {
        return String::from("false");
    }
    format!("(value->>'recorded_epoch_s')::bigint < {}", now_epoch_s().saturating_sub(60))
}

fn now_epoch_s() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// How an audited key-value write treats a key that already exists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum KvWrite {
    /// Replaces the stored value.
    Replace,
    /// Creates a manual incident, and replays an identical request.
    CreateIncident,
    /// Keeps the first decision, and replays the same decision by the same actor.
    FirstDecision,
}

impl DbHandle {
    #[must_use]
    pub fn from_env() -> Self {
        let dsn = std::env::var("FDAI_DATABASE_URL")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let allow_mutations = crate::env_var_console("FDAI_CONSOLE_V1_ALLOW_DB_WRITES")
            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
        Self::from_dsn_opt(dsn.as_deref(), allow_mutations)
    }

    #[must_use]
    pub fn from_env_or_local_runtime(repo_root: &std::path::Path) -> Self {
        let direct = Self::from_env();
        if direct.is_configured() {
            return direct;
        }
        if crate::env_var_console("FDAI_CONSOLE_V1_DISABLE_DOTENV").as_deref() == Some("1") {
            return direct;
        }
        let allow_mutations = crate::env_var_console("FDAI_CONSOLE_V1_ALLOW_DB_WRITES")
            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
        let env_path = repo_root.join(".fdai/local-runtime.env");
        if let Ok(raw) = std::fs::read_to_string(&env_path) {
            for line in raw.lines() {
                let trimmed = line.trim();
                if trimmed.starts_with('#') {
                    continue;
                }
                let stripped = trimmed.strip_prefix("export ").unwrap_or(trimmed).trim();
                if let Some(val) = stripped.strip_prefix("FDAI_DATABASE_URL=") {
                    let unquoted = val.trim().trim_matches('"').trim_matches('\'');
                    if let Ok(cfg) = PgConnectionConfig::from_dsn(unquoted) {
                        let low = cfg.host.trim().to_ascii_lowercase();
                        if low == "127.0.0.1" || low == "localhost" || low == "::1" {
                            return Self::from_dsn_opt(Some(unquoted), allow_mutations);
                        }
                    }
                }
            }
        }
        direct
    }

    #[must_use]
    pub fn from_dsn_opt(dsn: Option<&str>, allow_mutations: bool) -> Self {
        let cfg = dsn.and_then(|s| PgConnectionConfig::from_dsn(s).ok());
        let configured = cfg.is_some();
        Self {
            cfg,
            allow_mutations,
            allow_settings_writes: allow_mutations,
            sem: Arc::new(Semaphore::new(MAX_CONCURRENT_PG_QUERIES)),
            health: Arc::new(DbHealthAtomic::new(configured)),
            shared_reads: Arc::default(),
        }
    }

    /// Enables audited `settings:*` KV persistence on loopback local PostgreSQL when running the
    /// interactive Console v1 server binary, unless explicitly disabled via
    /// `FDAI_CONSOLE_V1_ALLOW_DB_WRITES=0` / `false`. Never enables writes on non-loopback hosts.
    pub fn enable_loopback_settings_writes(&mut self) {
        let explicitly_disabled = crate::env_var_console("FDAI_CONSOLE_V1_ALLOW_DB_WRITES")
            .is_some_and(|v| v == "0" || v.eq_ignore_ascii_case("false"));
        if explicitly_disabled {
            return;
        }
        if let Some(cfg) = self.cfg.as_ref() {
            if is_loopback_host(&cfg.host) {
                self.allow_settings_writes = true;
            }
        }
    }

    #[must_use]
    pub fn is_configured(&self) -> bool {
        self.cfg.is_some()
    }

    /// Loads the values saved in the settings menu into this process and keeps them fresh.
    pub async fn load_and_watch_saved_settings(&self) {
        if let Some(cfg) = self.cfg.clone() {
            fdai_http_runtime::runtime_settings_store::load_and_watch(cfg).await;
        }
    }

    /// Applies the roles that Owners saved to everybody who signs in, and keeps them fresh.
    pub async fn load_and_watch_saved_roles(&self) {
        if let Some(cfg) = self.cfg.clone() {
            fdai_http_runtime::access_limits::load_and_watch(cfg).await;
        }
    }

    /// Makes a role that was just saved apply in this process now. The other services follow by themselves.
    pub(crate) async fn reload_saved_roles(&self) {
        if let Some(cfg) = self.cfg.as_ref() {
            let _ = fdai_http_runtime::access_limits::refresh(cfg).await;
        }
    }

    /// Starts the operation log of the Console and its tests of the addresses outside. A Console that
    /// may not write, or that is only a build under test, keeps both in memory.
    pub fn start_self_observation(&self, address: std::net::SocketAddr) {
        let service = fdai_contracts::outbound_addresses::CONSOLE;
        let stores = self.settings_mutations_allowed() && fdai_http_runtime::service_log::is_the_service(service, address);
        let database = self.cfg.clone().filter(|_| stores);
        fdai_http_runtime::service_log::start(service, database.clone());
        fdai_http_runtime::outbound_paths::spawn(service, database.clone());
        if let Some(database) = database {
            crate::db_size_history::spawn(database);
        }
    }

    /// Makes a change that was just saved take effect in this process now.
    pub async fn reload_saved_settings(&self) -> Result<(), &'static str> {
        let cfg = self.cfg.as_ref().ok_or("database_not_configured")?;
        fdai_http_runtime::runtime_settings_store::refresh(cfg).await.map(|_| ())
    }

    /// Returns a credential-free `host:port` endpoint string for diagnostics UI.
    #[must_use]
    pub fn redacted_endpoint(&self) -> Option<String> {
        self.cfg
            .as_ref()
            .map(|cfg| format!("{}:{}", cfg.host, cfg.port))
    }

    /// Deterministic non-secret fingerprint of the configured PostgreSQL target
    /// (`host:port/database@user`) so in-process TTL caches never leak across
    /// different DB endpoints (or between live and unreachable test handles).
    #[must_use]
    pub fn cache_scope_key(&self) -> u64 {
        let Some(cfg) = self.cfg.as_ref() else {
            return 0;
        };
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for part in [
            cfg.host.as_bytes(),
            b":",
            cfg.port.to_string().as_bytes(),
            b"/",
            cfg.database.as_bytes(),
            b"@",
            cfg.user.as_bytes(),
        ] {
            for &b in part {
                h ^= u64::from(b);
                h = h.wrapping_mul(0x0100_0000_01b3);
            }
        }
        h
    }

    #[must_use]
    pub fn mutations_allowed(&self) -> bool {
        self.allow_mutations && self.cfg.is_some()
    }

    #[must_use]
    pub fn settings_mutations_allowed(&self) -> bool {
        (self.allow_mutations || self.allow_settings_writes) && self.cfg.is_some()
    }

    /// Whether a code scan result can be saved.
    #[must_use]
    pub fn code_security_writes_allowed(&self) -> bool {
        self.cfg.as_ref().is_some_and(|cfg| {
            self.allow_mutations || (self.allow_settings_writes && is_loopback_host(&cfg.host))
        })
    }

    pub async fn health_snapshot(&self) -> DbHealthSnapshot {
        self.health.snapshot()
    }

    /// Discards the answers that this Console keeps for expensive questions, after something changed.
    pub fn forget_shared_reads(&self) {
        self.shared_reads.forget();
    }

    pub async fn query_readonly(&self, sql: &str) -> Result<PgQueryResult, String> {
        let safe_sql = reject_unsafe_readonly_sql(sql)?;
        let Some(cfg) = self.cfg.as_ref() else {
            return Err(String::from("db_unconfigured"));
        };
        let run = async {
            let guarded = format!("BEGIN TRANSACTION READ ONLY; {safe_sql}; COMMIT;");
            self.run_read(async { PgWireClient::query_once(cfg, &guarded).await.map(|one| vec![one]) }).await
        };
        let mut results = self.shared_reads.ask(safe_sql, Box::pin(run)).await?;
        results.pop().ok_or_else(|| String::from("pg_query_failed"))
    }

    async fn run_read(
        &self,
        query: impl std::future::Future<Output = Result<Vec<PgQueryResult>, String>>,
    ) -> Result<Vec<PgQueryResult>, String> {
        let _permit = self
            .sem
            .acquire()
            .await
            .map_err(|_| String::from("db_semaphore_closed"))?;
        let run = tokio::time::timeout(QUERY_TIMEOUT, query).await;
        let ts = now_epoch_s();
        match run {
            Ok(Ok(results)) => {
                self.health.record_ok(ts);
                Ok(results)
            }
            Ok(Err(_)) => {
                self.health.record_err(ts, false);
                Err(String::from("pg_query_failed"))
            }
            Err(_) => {
                self.health.record_err(ts, true);
                Err(String::from("pg_query_timeout"))
            }
        }
    }

    pub async fn query_single_readonly(&self, sql: &str) -> Result<PgQueryResult, String> {
        self.query_readonly(sql).await
    }

    pub async fn query_many_readonly(&self, sqls: &[&str]) -> Result<Vec<PgQueryResult>, String> {
        if sqls.is_empty() {
            return Ok(Vec::new());
        }
        let safe_sqls: Vec<&str> = sqls
            .iter()
            .map(|sql| reject_unsafe_readonly_sql(sql))
            .collect::<Result<_, _>>()?;
        let Some(cfg) = self.cfg.as_ref() else {
            return Err(String::from("db_unconfigured"));
        };
        let run = self.run_read(PgWireClient::query_many_readonly_pooled(cfg, &safe_sqls));
        self.shared_reads.ask(&safe_sqls.join(";\n"), Box::pin(run)).await
    }

    pub async fn execute_audited_kv_mutation(
        &self,
        key: &str,
        payload_json: &str,
        actor: &str,
        action_kind: &str,
        idempotency_key: &str,
    ) -> Result<Value, String> {
        self.write_audited_kv(
            key,
            payload_json,
            actor,
            action_kind,
            idempotency_key,
            KvWrite::Replace,
        )
        .await
    }

    /// Saves how a rule runs together with who changed it. `true` when that changed the rule.
    pub(crate) async fn save_rule_switch(
        &self,
        rule_id: &str,
        activation: &Value,
        on_by_default: bool,
        by: SwitchedBy<'_>,
    ) -> Result<bool, String> {
        let cfg = self.kv_write_config(false)?;
        let _permit = self.sem.acquire().await.map_err(|_| String::from("db_semaphore_closed"))?;
        let sql = save_rule_switch_sql(rule_id, activation, on_by_default, by);
        let saved = tokio::time::timeout(QUERY_TIMEOUT, PgWireClient::query_once(cfg, &sql))
            .await
            .map_err(|_| String::from("pg_mutation_timeout"))??;
        match saved.rows.last().and_then(|row| row.last()) {
            Some(Some(changed)) => Ok(changed == "true"),
            _ => Err(String::from("rule_switch_not_saved")),
        }
    }

    /// Runs one statement that saves entries with their change records. The answer is how many changed.
    pub(crate) async fn save_counted(&self, sql: &str) -> Result<i64, String> {
        let cfg = self.kv_write_config(false)?;
        let _permit = self.sem.acquire().await.map_err(|_| String::from("db_semaphore_closed"))?;
        let saved = tokio::time::timeout(QUERY_TIMEOUT, PgWireClient::query_once(cfg, sql))
            .await
            .map_err(|_| String::from("pg_mutation_timeout"))??;
        saved.rows.last().and_then(|row| cell_i64(row, 0)).ok_or_else(|| String::from("not_saved"))
    }

    /// Runs one statement that changes a change request or a calendar entry together with the record
    /// of who did it. `true` when it changed something.
    pub(crate) async fn save_change_record(&self, sql: &str) -> Result<bool, String> {
        let cfg = self.kv_write_config(false)?;
        let _permit = self.sem.acquire().await.map_err(|_| String::from("db_semaphore_closed"))?;
        let saved = tokio::time::timeout(QUERY_TIMEOUT, PgWireClient::query_once(cfg, sql))
            .await
            .map_err(|_| String::from("pg_mutation_timeout"))??;
        Ok(saved.rows.last().is_some_and(|row| cell_i64(row, 0) == Some(1)))
    }

    /// Records a decision once. A repeat of the same decision by the same actor replays, and a
    /// different one is refused, so a later request can never replace a recorded approval.
    pub(crate) async fn record_first_audited_decision(
        &self,
        key: &str,
        payload_json: &str,
        actor: &str,
        action_kind: &str,
        idempotency_key: &str,
    ) -> Result<Value, String> {
        self.write_audited_kv(
            key,
            payload_json,
            actor,
            action_kind,
            idempotency_key,
            KvWrite::FirstDecision,
        )
        .await
    }

    pub(crate) async fn create_audited_manual_incident(
        &self,
        key: &str,
        payload_json: &str,
        actor: &str,
        idempotency_key: &str,
    ) -> Result<Value, String> {
        self.write_audited_kv(
            key,
            payload_json,
            actor,
            "operations.incident.create",
            idempotency_key,
            KvWrite::CreateIncident,
        )
        .await
    }

    /// The connection for a `state_kv` write, if this Console may write there.
    fn kv_write_config(&self, is_settings_key: bool) -> Result<&PgConnectionConfig, String> {
        let can_write = if is_settings_key {
            self.allow_mutations || self.allow_settings_writes
        } else {
            self.allow_mutations
        };
        if !can_write {
            return Err(String::from("db_writes_disabled"));
        }
        let Some(cfg) = self.cfg.as_ref() else {
            return Err(String::from("db_unconfigured"));
        };
        let allow_loopback_settings_5432 = is_settings_key
            && self.allow_settings_writes
            && is_loopback_host(&cfg.host)
            && std::env::var("FDAI_ALLOW_RUNTIME_5432_MUTATION")
                .ok()
                .as_deref()
                != Some("0");
        if cfg.port == 5432
            && is_loopback_host(&cfg.host)
            && !allow_loopback_settings_5432
            && std::env::var("FDAI_ALLOW_RUNTIME_5432_MUTATION")
                .ok()
                .as_deref()
                != Some("1")
        {
            return Err(String::from("runtime_5432_write_guard"));
        }
        Ok(cfg)
    }

    /// Stores an operator's request on an incident in the same way as the Core does, so a request
    /// that the Core stored before its answer got lost is replayed and not stored twice.
    pub(crate) async fn record_intervention(
        &self,
        intervention: &Intervention,
    ) -> Result<InterventionOutcome, InterventionError> {
        let cfg = self.kv_write_config(false).map_err(InterventionError::Storage)?;
        let _permit = self
            .sem
            .acquire()
            .await
            .map_err(|_| InterventionError::Storage(String::from("db_semaphore_closed")))?;
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
        record_intervention(cfg, intervention, now_ms).await
    }

    /// Records an act of a person that keeps no state of its own here, such as a request to another
    /// service. The act already happened, so a record that cannot be written is only logged.
    pub(crate) async fn note_person_action(&self, actor: &str, kind: &str, target: &str) {
        static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let once = format!("{nanos}-{}", COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        let target: String = target.chars().filter(|c| !c.is_control()).take(300).collect();
        let record = json!({
            "schema_version": "1.0.0", "actor": actor, "action_kind": kind, "target": target,
            "idempotency_key": once, "recorded_epoch_s": now_epoch_s()
        });
        let written = async {
            let cfg = self.kv_write_config(kind.starts_with("settings."))?;
            let _permit = self.sem.acquire().await.map_err(|_| String::from("db_semaphore_closed"))?;
            let sql = format!(
                "INSERT INTO state_kv (key, value, updated_at) VALUES ({}, {}::jsonb, NOW())",
                pg_quote_literal(&format!("console-audit:{kind}:{once}")),
                pg_quote_literal(&record.to_string())
            );
            tokio::time::timeout(QUERY_TIMEOUT, PgWireClient::query_once(cfg, &sql))
                .await
                .map_err(|_| String::from("pg_mutation_timeout"))?
        };
        if let Err(err) = written.await {
            eprintln!("fdai-console-v1: an act of a person could not be recorded ({kind}): {err}");
        }
    }

    async fn write_audited_kv(
        &self,
        key: &str,
        payload_json: &str,
        actor: &str,
        action_kind: &str,
        idempotency_key: &str,
        write: KvWrite,
    ) -> Result<Value, String> {
        let cfg = self.kv_write_config(key.starts_with("settings:"))?;
        let _permit = self
            .sem
            .acquire()
            .await
            .map_err(|_| String::from("db_semaphore_closed"))?;
        let q_key = pg_quote_literal(key);
        let q_val = pg_quote_literal(payload_json);
        let audit_ref = if write == KvWrite::Replace {
            idempotency_key
        } else {
            key
        };
        let audit_key = format!("console-audit:{action_kind}:{audit_ref}");
        let audit_record = json!({
            "schema_version": "1.0.0",
            "key": key,
            "actor": actor,
            "action_kind": action_kind,
            "idempotency_key": idempotency_key,
            "recorded_epoch_s": now_epoch_s()
        });
        let q_audit_key = pg_quote_literal(&audit_key);
        let q_audit_val = pg_quote_literal(&audit_record.to_string());
        let sql = match write {
            KvWrite::CreateIncident => {
                Self::manual_incident_insert_sql(&q_key, &q_val, &q_audit_key, &q_audit_val)
            }
            KvWrite::FirstDecision => {
                Self::first_decision_insert_sql(&q_key, &q_val, &q_audit_key, &q_audit_val)
            }
            KvWrite::Replace => format!(
                "BEGIN; \
                 INSERT INTO state_kv (key, value, updated_at) \
                 SELECT key || ':at:' || (value->>'recorded_epoch_s'), value, updated_at FROM state_kv \
                 WHERE key = {q_audit_key} AND {} ON CONFLICT (key) DO NOTHING; \
                 INSERT INTO state_kv (key, value, updated_at) VALUES ({q_key}, {q_val}::jsonb, NOW()) \
                 ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW(); \
                 INSERT INTO state_kv (key, value, updated_at) VALUES ({q_audit_key}, {q_audit_val}::jsonb, NOW()) \
                 ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW(); \
                 COMMIT;",
                keeps_earlier_record_sql(actor, action_kind)
            ),
        };
        let result = tokio::time::timeout(QUERY_TIMEOUT, PgWireClient::query_once(cfg, &sql))
            .await
            .map_err(|_| String::from("pg_mutation_timeout"))??;
        if result.rows.is_empty() {
            match write {
                KvWrite::CreateIncident => {
                    return Err(String::from("incident_idempotency_conflict"));
                }
                KvWrite::FirstDecision => return Err(String::from("decision_already_recorded")),
                KvWrite::Replace => {}
            }
        }
        Ok(json!({
            "persisted": true,
            "key": key,
            "actor": actor,
            "action_kind": action_kind,
            "idempotency_key": idempotency_key,
            "audit_persisted": true,
            "audit_enqueued": true,
            "audit_key": audit_key
        }))
    }

    /// The model calls of one chat answer: `(stage, model, input tokens, output tokens)`. The cost is an
    /// estimate from the list prices and stays empty for a model without one.
    pub(crate) async fn insert_chat_llm_usage(
        &self,
        correlation_id: &str,
        tier: &str,
        calls: &[(String, String, u64, u64)],
    ) -> Result<(), String> {
        if calls.is_empty() {
            return Ok(());
        }
        let cfg = self.kv_write_config(false)?;
        let _permit = self.sem.acquire().await.map_err(|_| String::from("db_semaphore_closed"))?;
        let rows: Vec<String> = calls
            .iter()
            .map(|(stage, model, input, output)| {
                let cost = crate::repos::chat::usage::known_cost_usd(model, *input, *output).map_or_else(|| String::from("NULL"), |usd| format!("{usd:.8}"));
                format!(
                    "(now(), {}, {}, {}, {}, 'enforce', {input}, {output}, 'operator_chat', {cost}, 'USD')",
                    pg_quote_literal(correlation_id),
                    pg_quote_literal(stage),
                    pg_quote_literal(model),
                    pg_quote_literal(tier),
                )
            })
            .collect();
        // fdai-ignore: fdai-ql/rust-sql-unquoted-value reason=each row holds quoted literals and two numbers
        let sql = format!(
            "INSERT INTO llm_invocation (occurred_at, correlation_id, capability_id, model_key, tier, mode, \
             prompt_tokens, completion_tokens, usage_scope, cost, currency) VALUES {} ON CONFLICT DO NOTHING",
            rows.join(", ")
        );
        tokio::time::timeout(QUERY_TIMEOUT, PgWireClient::query_once(cfg, &sql))
            .await
            .map_err(|_| String::from("pg_mutation_timeout"))??;
        Ok(())
    }

    fn first_decision_insert_sql(
        q_key: &str,
        q_val: &str,
        q_audit_key: &str,
        q_audit_val: &str,
    ) -> String {
        format!(
            "WITH recorded AS ( \
                 INSERT INTO state_kv (key, value, updated_at) VALUES ({q_key}, {q_val}::jsonb, NOW()) \
                 ON CONFLICT (key) DO UPDATE SET value = state_kv.value \
                 WHERE state_kv.value->>'decision' = EXCLUDED.value->>'decision' \
                   AND state_kv.value->>'actor' = EXCLUDED.value->>'actor' \
                 RETURNING key \
             ), audited AS ( \
                 INSERT INTO state_kv (key, value, updated_at) \
                 SELECT {q_audit_key}, {q_audit_val}::jsonb, NOW() FROM recorded \
                 ON CONFLICT (key) DO NOTHING \
             ) SELECT key FROM recorded"
        )
    }

    fn manual_incident_insert_sql(
        q_key: &str,
        q_val: &str,
        q_audit_key: &str,
        q_audit_val: &str,
    ) -> String {
        // The conflict action obtains the original row even when the first request
        // commits while this statement is waiting for its unique key.
        format!(
            "WITH recorded AS ( \
                 INSERT INTO state_kv (key, value, updated_at) VALUES ({q_key}, {q_val}::jsonb, NOW()) \
                 ON CONFLICT (key) DO UPDATE SET value = state_kv.value \
                 WHERE state_kv.value - 'observed_unix_ms' = EXCLUDED.value - 'observed_unix_ms' \
                 RETURNING key \
             ), audited AS ( \
                 INSERT INTO state_kv (key, value, updated_at) \
                 SELECT {q_audit_key}, {q_audit_val}::jsonb, NOW() FROM recorded \
                 ON CONFLICT (key) DO NOTHING \
             ) SELECT key FROM recorded"
        )
    }

    /// Executes a strictly bounded loopback-only transactional DML batch scoped exclusively to
    /// document ontology projection tables (`ontology_resource`, `ontology_link`,
    /// `ontology_topology_bitemporal`, `knowledge_chunk`). Never allows DDL or remote DBs.
    pub async fn execute_document_ontology_dml(&self, statements: &[String]) -> Result<(), String> {
        if statements.is_empty() {
            return Ok(());
        }
        if statements.len() > 256 {
            return Err(String::from("document_ontology_dml_batch_too_large"));
        }
        for stmt in statements {
            validate_document_ontology_dml_sql(stmt)?;
        }
        if !(self.allow_mutations || self.allow_settings_writes) {
            return Err(String::from("db_writes_disabled"));
        }
        let Some(cfg) = self.cfg.as_ref() else {
            return Err(String::from("db_unconfigured"));
        };
        if !is_loopback_host(&cfg.host) && !self.allow_mutations {
            return Err(String::from("non_loopback_write_forbidden"));
        }
        let _permit = self
            .sem
            .acquire()
            .await
            .map_err(|_| String::from("db_semaphore_closed"))?;
        let mut client = tokio::time::timeout(QUERY_TIMEOUT, PgWireClient::checkout_pooled(cfg))
            .await
            .map_err(|_| String::from("pg_connect_timeout"))??;
        client.simple_query("BEGIN").await?;
        let tx_res: Result<(), String> = async {
            client
                .simple_query("SELECT set_config('fdai.ontology_writer_protocol', '2', true)")
                .await?;
            for stmt in statements {
                if stmt.contains("ontology_topology_bitemporal") {
                    client.simple_query("SAVEPOINT doc_bitemp").await?;
                    if client.simple_query(stmt).await.is_err() {
                        client
                            .simple_query("ROLLBACK TO SAVEPOINT doc_bitemp")
                            .await?;
                    }
                    client.simple_query("RELEASE SAVEPOINT doc_bitemp").await?;
                } else {
                    client.simple_query(stmt).await?;
                }
            }
            Ok(())
        }
        .await;
        match tx_res {
            Ok(()) => {
                if client.simple_query("COMMIT").await.is_ok() {
                    PgWireClient::checkin_pooled(cfg, client).await;
                    Ok(())
                } else {
                    let _ = client.terminate().await;
                    Err(String::from("document_ontology_dml_commit_failed"))
                }
            }
            Err(err) => {
                let rolled_back = client.simple_query("ROLLBACK").await.is_ok();
                if rolled_back {
                    PgWireClient::checkin_pooled(cfg, client).await;
                } else {
                    let _ = client.terminate().await;
                }
                Err(err)
            }
        }
    }

    /// Executes a strictly bounded loopback-only DML query scoped exclusively to
    /// `code_security_*` tables (never allows `DROP`/`TRUNCATE`/`ALTER` or remote DBs).
    pub async fn execute_code_security_dml(&self, sql: &str) -> Result<PgQueryResult, String> {
        validate_code_security_dml_sql(sql)?;
        self.execute_validated_code_security_dml(sql).await
    }

    pub(crate) async fn execute_code_security_finding_dml(
        &self,
        sql: &str,
    ) -> Result<PgQueryResult, String> {
        validate_code_security_dml_sql(sql)?;
        let body = sql
            .strip_prefix("BEGIN;")
            .ok_or_else(|| String::from("finding_transaction_required"))?;
        let guarded = format!("{}{body}", fdai_adapter_postgres::BEGIN_FINDING_WRITE_SQL);
        self.execute_validated_code_security_dml(&guarded).await
    }

    /// Close the open findings that match `gone`, a condition built from quoted literals.
    pub(crate) async fn resolve_code_security_findings(&self, gone: &str) -> Result<(), String> {
        let sql = format!(
            "{} UPDATE ontology_finding SET state = 'resolved', resolved_at = NOW() \
             WHERE state = 'open' AND {gone}; COMMIT;",
            fdai_adapter_postgres::BEGIN_FINDING_WRITE_SQL
        );
        // fdai-ignore: fdai-ql/rust-sqli-format reason=the only caller builds the condition from quoted literals
        self.execute_validated_code_security_dml(&sql).await.map(|_| ())
    }

    async fn execute_validated_code_security_dml(&self, sql: &str) -> Result<PgQueryResult, String> {
        if !(self.allow_mutations || self.allow_settings_writes) {
            return Err(String::from("db_writes_disabled"));
        }
        let Some(cfg) = self.cfg.as_ref() else {
            return Err(String::from("db_unconfigured"));
        };
        if !is_loopback_host(&cfg.host) && !self.allow_mutations {
            return Err(String::from("non_loopback_write_forbidden"));
        }
        let _permit = self
            .sem
            .acquire()
            .await
            .map_err(|_| String::from("db_semaphore_closed"))?;
        tokio::time::timeout(QUERY_TIMEOUT, PgWireClient::query_once(cfg, sql))
            .await
            .map_err(|_| String::from("pg_mutation_timeout"))?
    }

    /// Runs one statement of `repos::chat`, which quotes every value. The shared rows expire
    /// and change nothing that an audit has to explain. `retention` writes its own audit entry.
    pub(crate) async fn change_shared_chat_state(&self, sql: &str) -> Result<PgQueryResult, String> {
        let cfg = self.kv_write_config(false)?;
        let _permit = self.sem.acquire().await.map_err(|_| String::from("db_semaphore_closed"))?;
        tokio::time::timeout(QUERY_TIMEOUT, PgWireClient::query_once(cfg, sql))
            .await
            .map_err(|_| String::from("pg_mutation_timeout"))?
    }

    /// Takes or keeps a job that only one of several Consoles may do, and stores what `state` says about it.
    /// `state` names the holder in `holder`. Another Console gets the job after `held_for_s` without a sign.
    pub(crate) async fn hold_shared_job(&self, key: &str, state: &serde_json::Value, held_for_s: i64) -> Result<bool, String> {
        let sql = format!(
            "INSERT INTO state_kv (key, value, updated_at) VALUES ({}, {}::jsonb, NOW()) ON CONFLICT (key) DO UPDATE \
             SET value = EXCLUDED.value, updated_at = NOW() WHERE state_kv.value->>'holder' = EXCLUDED.value->>'holder' \
             OR state_kv.updated_at < NOW() - make_interval(secs => {held_for_s}) RETURNING key",
            fdai_adapter_postgres::pg_quote_literal(key),
            fdai_adapter_postgres::pg_quote_literal(&state.to_string()),
        );
        Ok(!self.change_shared_job(&sql).await?.rows.is_empty())
    }

    /// Runs one statement on the row of a shared job. The values in `sql` must be quoted.
    pub(crate) async fn change_shared_job(&self, sql: &str) -> Result<PgQueryResult, String> {
        let cfg = self.kv_write_config(true)?;
        let _permit = self.sem.acquire().await.map_err(|_| String::from("db_semaphore_closed"))?;
        tokio::time::timeout(QUERY_TIMEOUT, PgWireClient::query_once(cfg, sql))
            .await
            .map_err(|_| String::from("pg_mutation_timeout"))?
    }

    /// Upserts an air-gapped threat telemetry record strictly inside `state_kv` under
    /// `runtime:threat-event:*` or `runtime:threat-surface-coverage:*` on loopback PostgreSQL.
    pub async fn upsert_threat_telemetry_kv(
        &self,
        key: &str,
        payload_json: &str,
    ) -> Result<Value, String> {
        let valid_prefix = key.starts_with("runtime:threat-event:")
            || key.starts_with("runtime:threat-surface-coverage:")
            || key.starts_with("runtime:entra-log-analysis:")
            || key.starts_with("runtime:evidence:site-login-captures:")
            || key.starts_with("runtime:gpu-observation:driver:")
            || key.starts_with("runtime:gpu-probe-audit:")
            || key == "runtime:regular-job-record:v1";
        if !valid_prefix
            || key.len() > 200
            || key.chars().any(|c| c.is_control() || c.is_whitespace())
        {
            return Err(String::from("invalid_threat_telemetry_key"));
        }
        if !(self.allow_mutations || self.allow_settings_writes) {
            return Err(String::from("db_writes_disabled"));
        }
        let Some(cfg) = self.cfg.as_ref() else {
            return Err(String::from("db_unconfigured"));
        };
        if !is_loopback_host(&cfg.host) && !self.allow_mutations {
            return Err(String::from("non_loopback_write_forbidden"));
        }
        let _permit = self
            .sem
            .acquire()
            .await
            .map_err(|_| String::from("db_semaphore_closed"))?;
        let q_key = pg_quote_literal(key);
        let q_val = pg_quote_literal(payload_json);
        let sql = format!(
            "INSERT INTO state_kv (key, value, updated_at) VALUES ({q_key}, {q_val}::jsonb, NOW()) \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW();"
        );
        tokio::time::timeout(QUERY_TIMEOUT, PgWireClient::query_once(cfg, &sql))
            .await
            .map_err(|_| String::from("pg_mutation_timeout"))??;
        Ok(json!({ "persisted": true, "key": key }))
    }

    #[must_use]
    pub fn not_measured(&self, domain: &str, endpoint: &str, reason: &str) -> Value {
        json!({
            "measurement_status": "not-measured",
            "source": "postgres-direct",
            "db_configured": self.is_configured(),
            "domain": domain,
            "endpoint": endpoint,
            "reason": reason,
            "items": Value::Null,
            "count": Value::Null
        })
    }
}

#[must_use]
pub fn cell_str(row: &[Option<String>], idx: usize) -> String {
    row.get(idx)
        .and_then(|v| v.as_deref())
        .unwrap_or("")
        .to_string()
}

#[must_use]
pub fn cell_i64(row: &[Option<String>], idx: usize) -> Option<i64> {
    row.get(idx)
        .and_then(|v| v.as_deref())
        .and_then(|s| s.parse::<i64>().ok())
}

#[must_use]
pub fn clamp_limit(raw: Option<usize>, default_lim: usize, max_lim: usize) -> usize {
    raw.unwrap_or(default_lim).clamp(1, max_lim)
}

#[must_use]
/// Validate that a single SQL statement is strictly scoped to document ontology projection tables
/// (`ontology_resource`, `ontology_link`, `ontology_topology_bitemporal`, `knowledge_chunk`) with zero DDL.
pub fn validate_document_ontology_dml_sql(sql: &str) -> Result<(), String> {
    let trimmed = sql.trim();
    if trimmed.is_empty() || trimmed.len() > 262_144 {
        return Err(String::from("invalid_document_dml_length"));
    }
    let upper = trimmed.to_ascii_uppercase();
    for forbidden in [
        "DROP ",
        "TRUNCATE ",
        "ALTER ",
        "CREATE ",
        "GRANT ",
        "REVOKE ",
        "COPY ",
        "DO $$",
        "PG_SLEEP",
        "INFORMATION_SCHEMA",
    ] {
        if upper.contains(forbidden) {
            return Err(format!("forbidden_sql_keyword:{forbidden}"));
        }
    }
    let allowed_prefix = [
        "INSERT INTO ONTOLOGY_RESOURCE ",
        "DELETE FROM ONTOLOGY_RESOURCE WHERE ",
        "INSERT INTO ONTOLOGY_LINK ",
        "DELETE FROM ONTOLOGY_LINK WHERE ",
        "INSERT INTO ONTOLOGY_TOPOLOGY_BITEMPORAL ",
        "UPDATE ONTOLOGY_TOPOLOGY_BITEMPORAL SET ",
        "INSERT INTO KNOWLEDGE_CHUNK ",
        "DELETE FROM KNOWLEDGE_CHUNK WHERE ",
    ]
    .iter()
    .any(|p| upper.starts_with(p));
    if !allowed_prefix {
        return Err(String::from("disallowed_document_ontology_dml_target"));
    }
    Ok(())
}

pub fn quote_like_contains(raw: &str) -> String {
    let trimmed = raw.trim();
    let mut escaped = String::with_capacity(trimmed.len() + 2);
    escaped.push('%');
    for ch in trimmed.chars().take(128) {
        if matches!(ch, '%' | '_' | '\\') {
            escaped.push('\\');
        }
        if !ch.is_control() {
            escaped.push(ch);
        }
    }
    escaped.push('%');
    pg_quote_literal(&escaped)
}

/// Validates that EVERY statement in a DML batch only targets `code_security_*` tables
/// (INSERT INTO / UPDATE / DELETE FROM) or `BEGIN`/`COMMIT`, with zero SQL comments,
/// dollar-quoted strings, or DDL keywords outside single-quoted string literals.
pub fn validate_code_security_dml_sql(sql: &str) -> Result<(), String> {
    let trimmed = sql.trim();
    if trimmed.is_empty() {
        return Err(String::from("empty_dml_sql"));
    }
    // Separate unquoted SQL syntax from single-quoted string literals so DDL/comment guards
    // strictly block SQL injection while allowing normal prose inside quoted JSON values.
    let mut stmts: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut unquoted = String::new();
    let bytes = trimmed.as_bytes();
    let mut in_quote = false;
    let mut i = 0_usize;
    while i < bytes.len() {
        let b = bytes[i];
        if in_quote {
            cur.push(b as char);
            if b == b'\'' {
                if i + 1 < bytes.len() && bytes[i + 1] == b'\'' {
                    cur.push('\'');
                    i += 2;
                    continue;
                }
                in_quote = false;
            }
        } else if b == b'\'' {
            in_quote = true;
            cur.push('\'');
            unquoted.push(' ');
        } else if b == b';' {
            let s = cur.trim().to_string();
            if !s.is_empty() {
                stmts.push(s);
            }
            cur.clear();
            unquoted.push(';');
        } else {
            let ch = b as char;
            cur.push(ch);
            unquoted.push(ch);
        }
        i += 1;
    }
    if in_quote {
        return Err(String::from("unterminated_dml_literal"));
    }
    if unquoted.contains("--")
        || unquoted.contains("/*")
        || unquoted.contains("*/")
        || unquoted.contains("$$")
    {
        return Err(String::from("forbidden_sql_comment_or_dollar_quote"));
    }
    let up_unquoted = unquoted.to_ascii_uppercase();
    for forbidden in [
        "DROP ",
        "TRUNCATE ",
        "ALTER ",
        "GRANT ",
        "REVOKE ",
        "CREATE ",
        "COPY ",
    ] {
        if up_unquoted.contains(forbidden) {
            return Err(format!("forbidden_ddl_keyword:{forbidden}"));
        }
    }
    let tail = cur.trim().to_string();
    if !tail.is_empty() {
        stmts.push(tail);
    }
    if stmts.is_empty() {
        return Err(String::from("empty_dml_sql"));
    }
    let mut has_dml = false;
    for stmt in stmts {
        let collapsed: String = stmt
            .split_whitespace()
            .take(3)
            .collect::<Vec<&str>>()
            .join(" ")
            .to_ascii_uppercase();
        if collapsed == "BEGIN" || collapsed == "COMMIT" {
            continue;
        }
        let ok = collapsed.starts_with("INSERT INTO CODE_SECURITY_")
            || collapsed.starts_with("UPDATE CODE_SECURITY_")
            || collapsed.starts_with("DELETE FROM CODE_SECURITY_")
            || collapsed.starts_with("INSERT INTO CAUSAL_EDGE_EVIDENCE")
            || collapsed.starts_with("INSERT INTO ONTOLOGY_FINDING");
        if !ok {
            return Err(String::from("dml_must_target_code_security_tables"));
        }
        has_dml = true;
    }
    if !has_dml {
        return Err(String::from("dml_must_target_code_security_tables"));
    }
    Ok(())
}

#[cfg(test)]
mod db_guard_tests {
    use super::*;

    #[test]
    fn code_security_dml_guard_allows_canonical_ontology_inserts_and_blocks_destructive_ops() {
        assert!(validate_code_security_dml_sql(
            "BEGIN; INSERT INTO causal_edge_evidence (subscription_id, cause_concept) VALUES ('cs', 'CWE-89'); COMMIT;"
        ).is_ok());
        assert!(validate_code_security_dml_sql(
            "INSERT INTO ontology_finding (rule_id, resource_ref) VALUES ('r1', 'res1')"
        )
        .is_ok());
        assert!(
            validate_code_security_dml_sql("DELETE FROM ontology_finding WHERE id = '1'").is_err()
        );
        assert!(
            validate_code_security_dml_sql("UPDATE ontology_finding SET state = 'resolved'")
                .is_err()
        );
        assert!(validate_code_security_dml_sql("DROP TABLE causal_edge_evidence").is_err());
    }

    #[test]
    fn reject_unsafe_readonly_sql_allows_select_and_blocks_mutations() {
        assert!(reject_unsafe_readonly_sql("SELECT count(*) FROM state_kv").is_ok());
        assert!(reject_unsafe_readonly_sql("WITH x AS (SELECT 1) SELECT * FROM x;").is_ok());
        assert!(reject_unsafe_readonly_sql("SELECT ';' FROM state_kv WHERE key = 'a;b'").is_ok());
        assert!(reject_unsafe_readonly_sql("SELECT 1; DROP TABLE state_kv").is_err());
        assert!(reject_unsafe_readonly_sql("DELETE FROM state_kv").is_err());
        assert!(reject_unsafe_readonly_sql("UPDATE state_kv SET value = '{}'").is_err());
        assert!(reject_unsafe_readonly_sql("   ").is_err());
    }

    #[test]
    fn redacted_endpoint_strips_credentials_and_formats_host_port() {
        let h = DbHandle::from_dsn_opt(
            Some("postgresql://fdai:super-secret@ca-fdai-postgres:5432/fdai"),
            true,
        );
        assert_eq!(h.redacted_endpoint().as_deref(), Some("ca-fdai-postgres:5432"));
        assert!(!h
            .redacted_endpoint()
            .unwrap_or_default()
            .contains("super-secret"));
    }
}
