// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! One inventory cycle at a time across every process that shares the database.
//!
//! The lock belongs to its own session for the whole cycle. It is released explicitly, and
//! PostgreSQL releases it when that session ends for any other reason.

use fdai_http_runtime::pg_adapter::{PgConnectionConfig, PgWireClient};
use fdai_http_runtime::format_utc_rfc3339_now;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

use super::outcome::STATE_STORE_ERROR_PREFIX;
use super::{AzureInventoryObserverState, InventoryObserverSnapshot, TelemetrySeed};

pub(super) const CYCLE_LOCK_LOST_REASON: &str = "inventory cycle lock lost";

pub(super) const CYCLE_LOCK: &str = "fdai.inventory.cycle.v1";
/// The lane that reads only states runs beside a cycle, so it has a lock of its own.
pub(super) const STATE_LOCK: &str = "fdai.inventory.state.v1";
// A replica that vanishes without closing its connection would otherwise keep the lock until the
// server's own keepalive gives up, which can take hours. These free it after about a minute.
const KEEPALIVE_OPTIONS: &str =
    "-c tcp_keepalives_idle=30 -c tcp_keepalives_interval=10 -c tcp_keepalives_count=3";
// The lock session takes no other advisory lock, so any granted one is its lock.
const HELD_SQL: &str = "SELECT EXISTS (SELECT 1 FROM pg_locks \
     WHERE locktype = 'advisory' AND pid = pg_backend_pid() AND granted)";

/// What a requested cycle did. A failed cycle is the `Err` of the surrounding result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CycleOutcome {
    Completed(InventoryObserverSnapshot),
    /// Another cycle was in flight, so nothing was read from Azure or written.
    Skipped(InventoryObserverSnapshot),
}

impl CycleOutcome {
    #[must_use]
    pub const fn is_skipped(&self) -> bool {
        matches!(self, Self::Skipped(_))
    }

    #[must_use]
    pub fn into_snapshot(self) -> InventoryObserverSnapshot {
        match self {
            Self::Completed(snapshot) | Self::Skipped(snapshot) => snapshot,
        }
    }
}

impl AzureInventoryObserverState {
    /// Run a deep cycle, retrying for at most `wait` while another process holds the cycle lock.
    pub async fn run_sync_once_waiting(
        &self,
        wait: Duration,
        poll: Duration,
    ) -> Result<CycleOutcome, String> {
        let deadline = Instant::now() + wait;
        loop {
            let outcome = self.run_sync_once().await?;
            if !outcome.is_skipped() || Instant::now() + poll > deadline {
                return Ok(outcome);
            }
            tokio::time::sleep(poll).await;
        }
    }

    /// `None` means another process holds the lock. `Some(Ok(None))` means no database is
    /// configured, so there is nothing to share.
    pub(super) async fn admit_cycle(&self) -> Option<Result<Option<CycleLock>, String>> {
        let Some(dsn) = self.config.database_url.as_deref() else {
            return Some(Ok(None));
        };
        match CycleLock::try_acquire(dsn, CYCLE_LOCK).await {
            Ok(None) => None,
            held => Some(held.map_err(|err| format!("{STATE_STORE_ERROR_PREFIX}{err}"))),
        }
    }

    pub(super) async fn record_skip(&self) -> InventoryObserverSnapshot {
        let mut snapshot = self.snapshot.write().await;
        snapshot.skipped_cycles = snapshot.skipped_cycles.saturating_add(1);
        snapshot.last_skipped_at = Some(format_utc_rfc3339_now());
        snapshot.clone()
    }
}

impl TelemetrySeed {
    pub(super) async fn ensure_cycle_lock(&self) -> Result<(), String> {
        match &self.cycle_lock {
            Some(lock) => lock.ensure_held().await,
            None => Ok(()),
        }
    }
}

/// A skipped deep cycle scanned nothing, so the next tick must try again.
pub(super) fn restarts_deep_interval(deep: &Result<CycleOutcome, String>) -> bool {
    !matches!(deep, Ok(CycleOutcome::Skipped(_)))
}

pub(super) struct CycleLock {
    session: Mutex<PgWireClient>,
    name: &'static str,
}

impl std::fmt::Debug for CycleLock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CycleLock").finish_non_exhaustive()
    }
}

impl CycleLock {
    /// `None` means another session holds the lock.
    pub(super) async fn try_acquire(dsn: &str, name: &'static str) -> Result<Option<Self>, String> {
        let mut config = PgConnectionConfig::from_dsn(dsn)?;
        let given = config.options.take().unwrap_or_default();
        config.options = Some(format!("{given} {KEEPALIVE_OPTIONS}").trim().to_string());
        let mut session = PgWireClient::connect(&config).await?;
        if query_bool(&mut session, &format!("SELECT pg_try_advisory_lock(hashtext('{name}'))")).await? {
            return Ok(Some(Self {
                session: Mutex::new(session),
                name,
            }));
        }
        let _ = session.terminate().await;
        Ok(None)
    }

    /// Fence before a write: a session that died no longer excludes other processes.
    pub(super) async fn ensure_held(&self) -> Result<(), String> {
        match query_bool(&mut *self.session.lock().await, HELD_SQL).await {
            Ok(true) => Ok(()),
            _ => Err(String::from(CYCLE_LOCK_LOST_REASON)),
        }
    }

    pub(super) async fn release(self) {
        let unlock = format!("SELECT pg_advisory_unlock(hashtext('{}'))", self.name);
        let mut session = self.session.into_inner();
        let _ = session.simple_query(&unlock).await;
        let _ = session.terminate().await;
    }
}

async fn query_bool(session: &mut PgWireClient, sql: &str) -> Result<bool, String> {
    let result = session.simple_query(sql).await?;
    match result
        .rows
        .first()
        .and_then(|row| row.first())
        .and_then(Option::as_deref)
    {
        Some("t") => Ok(true),
        Some("f") => Ok(false),
        _ => Err(String::from("inventory cycle lock query returned no verdict")),
    }
}

#[cfg(test)]
#[path = "cycle_lock_pg_tests.rs"]
pub(super) mod pg_tests;
