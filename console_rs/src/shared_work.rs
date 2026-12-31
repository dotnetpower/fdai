// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Repeating work that only one of several Consoles does.
//!
//! A platform can run more than one Console on the same database. Without this, each of them would send the
//! same report by mail and read the same repository. The Console that works keeps a row in the database, and
//! another one takes over when that row gets no sign for a while.

use crate::db::DbHandle;
use fdai_contracts::digest::{now_unix_secs, sha256_hex_raw};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub(crate) const SIGN_EVERY: Duration = Duration::from_secs(15);
/// Another Console takes over after this time without a sign.
pub(crate) const HELD_FOR_S: i64 = 120;
/// This Console stops a little earlier than another one starts.
const SURE_FOR_S: u64 = 90;

/// One kind of work with its row in the database.
pub(crate) struct Lease {
    pub(crate) key: &'static str,
    started: AtomicBool,
    sure_until_s: AtomicU64,
}

impl Lease {
    pub(crate) const fn new(key: &'static str) -> Self {
        Self { key, started: AtomicBool::new(false), sure_until_s: AtomicU64::new(0) }
    }

    /// From now on this Console works only while it holds the row.
    pub(crate) fn start(&self) {
        self.started.store(true, Ordering::Relaxed);
    }

    /// Whether this Console does the work. One that shares nothing does its own.
    pub(crate) fn works_here(&self) -> bool {
        !self.started.load(Ordering::Relaxed) || now_unix_secs() < self.sure_until_s.load(Ordering::Relaxed)
    }

    /// Keeps or takes the work. `state` is what every Console may read about it.
    pub(crate) async fn sign(&self, db: &DbHandle, mut state: Value) {
        state["holder"] = json!(own_name());
        match db.hold_shared_job(self.key, &state, HELD_FOR_S).await {
            Ok(true) => self.sure_until_s.store(now_unix_secs() + SURE_FOR_S, Ordering::Relaxed),
            Ok(false) => self.sure_until_s.store(0, Ordering::Relaxed),
            // The time runs out by itself when the database stays away.
            Err(reason) => eprintln!("{}: the working Console is not known: {reason}", self.key),
        }
    }
}

pub(crate) fn own_name() -> &'static str {
    static NAME: OnceLock<String> = OnceLock::new();
    NAME.get_or_init(|| {
        let started = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let host = std::env::var("HOSTNAME").unwrap_or_default();
        sha256_hex_raw(format!("{host}\n{}\n{started}", std::process::id()).as_bytes())[..24].to_owned()
    })
}

static REGULAR_JOBS: Lease = Lease::new("runtime:console:worker:v1");

/// Whether this Console does the regular jobs: reports by mail, repositories, sign-in logs, and the like.
pub(crate) fn is_mine() -> bool {
    REGULAR_JOBS.works_here()
}

/// Call this before the regular jobs start. A Console that may not write shares nothing.
pub fn spawn(db: DbHandle) {
    if !db.settings_mutations_allowed() {
        return;
    }
    REGULAR_JOBS.start();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(SIGN_EVERY);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            interval.tick().await;
            REGULAR_JOBS.sign(&db, json!({})).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repos::test_graph::TestGraph;

    #[test]
    fn a_console_that_shares_nothing_does_its_own_work() {
        let lease = Lease::new("runtime:test");
        assert!(lease.works_here());
        lease.start();
        assert!(!lease.works_here(), "not before it holds the row");
        assert!(is_mine(), "tests start no lease");
    }

    /// Run it with `scripts/automation/with-local-test-database.sh`.
    #[tokio::test]
    #[ignore = "needs a disposable PostgreSQL server"]
    async fn work_moves_to_another_console_and_not_back() {
        let graph = TestGraph::create("shared_work", &[], &[]).await;
        graph.run("CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb NOT NULL, updated_at timestamptz NOT NULL DEFAULT now())").await;
        let db = graph.writable();
        let lease = Lease::new("runtime:test");
        lease.start();
        lease.sign(&db, json!({})).await;
        let mine = lease.works_here();
        graph.run("UPDATE state_kv SET value = '{\"holder\": \"another\"}'").await;
        lease.sign(&db, json!({})).await;
        let lost = !lease.works_here();
        graph.run("UPDATE state_kv SET updated_at = now() - interval '121 seconds'").await;
        lease.sign(&db, json!({})).await;
        let back = lease.works_here();
        graph.remove().await;
        assert_eq!((mine, lost, back), (true, true, true));
    }
}
