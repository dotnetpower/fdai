// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Limits how many PostgreSQL connections one process opens to one database.
//!
//! The smallest Azure server accepts about 35 connections for all FDAI services together. Without a
//! limit, a slow database makes every waiting request open another connection, until no service can
//! connect any more. With the limit a request waits for a free place, and fails alone when none comes.

use crate::{PgConnectionConfig, PgWireClient};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

pub const MAX_CONNECTIONS_ENV: &str = "FDAI_PG_MAX_CONNECTIONS";
const DEFAULT_MAX_CONNECTIONS: usize = 12;
/// Work that already holds a connection and needs a second one could wait for itself. After the first
/// wait it may take one of these extra places.
const EXTRA_CONNECTIONS: usize = 4;
const WAIT: Duration = Duration::from_secs(5);

struct Places {
    normal: Arc<Semaphore>,
    extra: Arc<Semaphore>,
}

pub(crate) struct Place {
    key: String,
    _permit: OwnedSemaphorePermit,
}

impl Place {
    pub(crate) fn key(&self) -> &str {
        &self.key
    }
}

pub(crate) fn key(cfg: &PgConnectionConfig) -> String {
    format!("{}:{}:{}", cfg.host, cfg.port, cfg.database)
}

fn max_connections() -> usize {
    static MAX: OnceLock<usize> = OnceLock::new();
    *MAX.get_or_init(|| parse_max(std::env::var(MAX_CONNECTIONS_ENV).ok().as_deref()))
}

fn parse_max(value: Option<&str>) -> usize {
    value
        .and_then(|v| v.trim().parse::<usize>().ok())
        .map_or(DEFAULT_MAX_CONNECTIONS, |v| v.clamp(4, 200))
}

fn places(key: &str) -> (Arc<Semaphore>, Arc<Semaphore>) {
    static ALL: OnceLock<Mutex<HashMap<String, Places>>> = OnceLock::new();
    let mut all = ALL
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let entry = all.entry(key.to_string()).or_insert_with(|| Places {
        normal: Arc::new(Semaphore::new(max_connections())),
        extra: Arc::new(Semaphore::new(EXTRA_CONNECTIONS)),
    });
    (Arc::clone(&entry.normal), Arc::clone(&entry.extra))
}

pub(crate) async fn take(cfg: &PgConnectionConfig) -> Result<Place, String> {
    take_within(cfg, WAIT).await
}

async fn take_within(cfg: &PgConnectionConfig, wait: Duration) -> Result<Place, String> {
    let key = key(cfg);
    let (normal, extra) = places(&key);
    let place = |permit| Place { key: key.clone(), _permit: permit };
    if let Ok(permit) = Arc::clone(&normal).try_acquire_owned() {
        return Ok(place(permit));
    }
    // Idle connections hold places too: one with other session options is worth less than a new request.
    if PgWireClient::close_one_idle(cfg).await {
        if let Ok(permit) = Arc::clone(&normal).try_acquire_owned() {
            return Ok(place(permit));
        }
    }
    if let Ok(Ok(permit)) = tokio::time::timeout(wait, normal.acquire_owned()).await {
        return Ok(place(permit));
    }
    if let Ok(Ok(permit)) = tokio::time::timeout(wait, extra.acquire_owned()).await {
        return Ok(place(permit));
    }
    Err(format!(
        "postgres connection limit reached: this process already uses {} connections",
        max_connections() + EXTRA_CONNECTIONS
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHORT: Duration = Duration::from_millis(20);

    fn cfg(database: &str) -> PgConnectionConfig {
        PgConnectionConfig::from_dsn(&format!("postgresql://user@127.0.0.1:1/{database}?sslmode=disable"))
            .expect("dsn")
    }

    #[test]
    fn the_limit_can_be_set_within_safe_bounds() {
        assert_eq!(parse_max(None), DEFAULT_MAX_CONNECTIONS);
        assert_eq!(parse_max(Some("x")), DEFAULT_MAX_CONNECTIONS);
        assert_eq!(parse_max(Some("0")), 4);
        assert_eq!(parse_max(Some(" 40 ")), 40);
    }

    #[tokio::test]
    async fn a_full_process_fails_one_request_and_recovers() {
        let cfg = cfg("limit_test");
        let mut held = Vec::new();
        for _ in 0..max_connections() + EXTRA_CONNECTIONS {
            held.push(take_within(&cfg, SHORT).await.expect("place"));
        }
        let refused = take_within(&cfg, SHORT).await.err().expect("no place left");
        assert!(refused.starts_with("postgres connection limit reached"), "{refused}");
        // Another database is not affected, and a freed place is usable at once.
        take_within(&super::tests::cfg("limit_test_other"), SHORT).await.expect("other database");
        held.remove(0);
        take_within(&cfg, SHORT).await.expect("freed place");
    }
}
