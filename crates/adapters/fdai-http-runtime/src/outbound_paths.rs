// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Tests whether this process still reaches the addresses outside that it needs.
//!
//! Every service of an installation leaves through the same firewall, but each one tests only the
//! addresses that it calls itself. A test opens the connection the way a real call does: name, TCP,
//! TLS. It sends no credentials, so an expired sign-in never looks like a blocked path, and an error
//! answer proves that the path is open.

use std::collections::BTreeMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use fdai_adapter_postgres::{pg_quote_literal, tls_client_config, PgConnectionConfig, PgWireClient};
use fdai_contracts::outbound_addresses::{OutboundAddress, OUTBOUND_ADDRESSES};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::{client::TlsStream, TlsConnector};

use crate::service_log::{self, Level};

pub const STATE_KEY_PREFIX: &str = "runtime:outbound-paths:v1:";

const CHECK_EVERY: Duration = Duration::from_secs(120);
const RECHECK_EVERY: Duration = Duration::from_secs(30);
const LOOKUP_TIMEOUT: Duration = Duration::from_secs(8);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const TLS_TIMEOUT: Duration = Duration::from_secs(8);
const ANSWER_TIMEOUT: Duration = Duration::from_secs(5);
const SAVE_TIMEOUT: Duration = Duration::from_secs(6);
const ADDRESSES_TRIED: usize = 3;

/// A path counts as blocked after this many failures in a row over at least this time.
const BLOCKED_AFTER_FAILURES: u32 = 4;
const BLOCKED_AFTER_SECS: u64 = 180;
const OPEN_AFTER_SUCCESSES: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cause {
    /// The name has no address.
    NameNotFound,
    /// Nothing answers the connection. A firewall that drops traffic looks like this.
    NoAnswer,
    Refused,
    /// The connection opens and ends as soon as the host name is sent.
    CutOff,
    /// Something in between answers with a certificate of its own.
    ForeignCertificate,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// `problem` is what the other side answered when it does not work itself.
    Reached { problem: Option<String> },
    Failed(Cause),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PathState {
    pub id: String,
    pub host: String,
    pub port: u16,
    pub blocked: bool,
    /// Set from the first failure on, also before the path counts as blocked.
    pub cause: Option<Cause>,
    pub failing_since: Option<u64>,
    pub last_reached_at: Option<u64>,
    pub checked_at: u64,
    /// The name resolves to an address inside a private network.
    pub private_address: bool,
    pub remote_problem: Option<String>,
    #[serde(default)]
    pub failures: u32,
    #[serde(default)]
    pub successes: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Blocked,
    Open,
}

impl PathState {
    fn observe(&mut self, outcome: &Outcome, now: u64) -> Option<Change> {
        self.checked_at = now;
        match outcome {
            Outcome::Reached { problem } => {
                self.last_reached_at = Some(now);
                self.remote_problem.clone_from(problem);
                self.failures = 0;
                self.successes = self.successes.saturating_add(1);
                if self.blocked && self.successes < OPEN_AFTER_SUCCESSES {
                    return None;
                }
                self.cause = None;
                self.failing_since = None;
                std::mem::take(&mut self.blocked).then_some(Change::Open)
            }
            Outcome::Failed(cause) => {
                self.cause = Some(*cause);
                self.remote_problem = None;
                self.successes = 0;
                self.failures = self.failures.saturating_add(1);
                let since = *self.failing_since.get_or_insert(now);
                let lasting = self.failures >= BLOCKED_AFTER_FAILURES
                    && now.saturating_sub(since) >= BLOCKED_AFTER_SECS;
                if self.blocked || !lasting {
                    return None;
                }
                self.blocked = true;
                Some(Change::Blocked)
            }
        }
    }
}

fn is_private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_private() || v4.is_loopback() || v4.is_link_local(),
        IpAddr::V6(v6) => v6.is_loopback() || (v6.segments()[0] & 0xfe00) == 0xfc00,
    }
}

async fn probe(host: &str, port: u16, tls: &TlsConnector) -> (Outcome, bool) {
    let found = tokio::time::timeout(LOOKUP_TIMEOUT, tokio::net::lookup_host((host, port))).await;
    let mut addresses: Vec<SocketAddr> = match found {
        Ok(Ok(found)) => found.collect(),
        _ => Vec::new(),
    };
    if addresses.is_empty() {
        return (Outcome::Failed(Cause::NameNotFound), false);
    }
    // An installation usually has no IPv6 way out, and that is not a blocked path.
    addresses.sort_by_key(SocketAddr::is_ipv6);
    let private = is_private(addresses[0].ip());
    let mut cause = Cause::NoAnswer;
    for (tried, address) in addresses.into_iter().take(ADDRESSES_TRIED).enumerate() {
        match reach(host, address, tls).await {
            Ok(problem) => return (Outcome::Reached { problem }, private),
            Err(failed) if tried == 0 => cause = failed,
            Err(_) => {}
        }
    }
    (Outcome::Failed(cause), private)
}

pub(crate) async fn open(host: &str, address: SocketAddr, tls: &TlsConnector) -> Result<TlsStream<TcpStream>, Cause> {
    let tcp = tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect(address))
        .await
        .map_err(|_| Cause::NoAnswer)?
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::ConnectionRefused => Cause::Refused,
            _ => Cause::NoAnswer,
        })?;
    let name = rustls::pki_types::ServerName::try_from(host.to_string()).map_err(|_| Cause::NameNotFound)?;
    tokio::time::timeout(TLS_TIMEOUT, tls.connect(name, tcp))
        .await
        .map_err(|_| Cause::CutOff)?
        .map_err(|e| {
            let bad_certificate = e
                .get_ref()
                .and_then(|inner| inner.downcast_ref::<rustls::Error>())
                .is_some_and(|inner| matches!(inner, rustls::Error::InvalidCertificate(_)));
            if bad_certificate { Cause::ForeignCertificate } else { Cause::CutOff }
        })
}

pub(crate) fn tls_connector() -> Option<TlsConnector> {
    Some(TlsConnector::from(Arc::new(tls_client_config(None, true).ok()?)))
}

/// Whether a connection to `host` opens, up to its certificate. Nothing is sent over it.
pub(crate) async fn connects(host: &str, port: u16, tls: &TlsConnector) -> Result<(), Cause> {
    let mut addresses: Vec<SocketAddr> =
        tokio::net::lookup_host((host, port)).await.map_err(|_| Cause::NameNotFound)?.collect();
    addresses.sort_by_key(SocketAddr::is_ipv6);
    let address = addresses.first().ok_or(Cause::NameNotFound)?;
    open(host, *address, tls).await.map(drop)
}

async fn reach(host: &str, address: SocketAddr, tls: &TlsConnector) -> Result<Option<String>, Cause> {
    let mut stream = open(host, address, tls).await?;
    let ask = format!("HEAD / HTTP/1.1\r\nHost: {host}\r\nUser-Agent: fdai-path-check\r\nConnection: close\r\n\r\n");
    let mut answer = [0_u8; 12];
    let exchange = async {
        stream.write_all(ask.as_bytes()).await?;
        stream.read_exact(&mut answer).await
    };
    let answered = matches!(tokio::time::timeout(ANSWER_TIMEOUT, exchange).await, Ok(Ok(_)));
    let status = std::str::from_utf8(&answer[9..]).ok().and_then(|s| s.parse::<u16>().ok());
    Ok(match status {
        Some(status) if answered && status < 500 => None,
        Some(status) if answered => Some(format!("HTTP {status}")),
        _ => Some(String::from("no_http_answer")),
    })
}

/// Tests `host` once, on request of a person. Nothing is sent over the connection.
///
/// # Errors
/// The step at which the connection stopped.
pub async fn check_once(host: &str, port: u16) -> Result<(), Cause> {
    let tls = tls_connector().ok_or(Cause::CutOff)?;
    let limit = LOOKUP_TIMEOUT + CONNECT_TIMEOUT + TLS_TIMEOUT;
    tokio::time::timeout(limit, connects(host, port, &tls)).await.unwrap_or(Err(Cause::NoAnswer))
}

type States = BTreeMap<String, PathState>;

fn states() -> &'static Mutex<States> {
    static STATES: OnceLock<Mutex<States>> = OnceLock::new();
    STATES.get_or_init(Mutex::default)
}

/// What this process found so far.
#[must_use]
pub fn snapshot() -> Vec<PathState> {
    states().lock().unwrap_or_else(PoisonError::into_inner).values().cloned().collect()
}

/// Starts the tests of a service. Without a database the result lives in this process only.
pub fn spawn(service: &str, database: Option<PgConnectionConfig>) {
    static STARTED: OnceLock<()> = OnceLock::new();
    let used: Vec<&'static OutboundAddress> =
        OUTBOUND_ADDRESSES.iter().filter(|a| a.service == service).collect();
    if used.is_empty() || STARTED.set(()).is_err() {
        return;
    }
    let Some(tls) = tls_connector() else { return };
    let key = format!("{STATE_KEY_PREFIX}{service}");
    tokio::spawn(async move {
        // A restart must not reset since when a path is blocked.
        let mut known = match &database {
            Some(database) => load(database, &key).await,
            None => States::new(),
        };
        loop {
            known = round(&used, known, &tls).await;
            states().lock().unwrap_or_else(PoisonError::into_inner).clone_from(&known);
            if let Some(database) = &database {
                save(database, &key, &known).await;
            }
            let failing = known.values().any(|state| state.failing_since.is_some());
            tokio::time::sleep(if failing { RECHECK_EVERY } else { CHECK_EVERY }).await;
        }
    });
}

async fn round(used: &[&'static OutboundAddress], mut known: States, tls: &TlsConnector) -> States {
    let probes = used.iter().filter_map(|address| Some((*address, address.target()?))).map(
        |(address, (host, port))| {
            let tls = tls.clone();
            async move {
                let (outcome, private) = probe(&host, port, &tls).await;
                (address, host, port, outcome, private)
            }
        },
    );
    let mut next = States::new();
    for (address, host, port, outcome, private) in futures_util::future::join_all(probes).await {
        // A changed setting names another host, and its history does not belong to the new one.
        let mut state = known
            .remove(address.id)
            .filter(|state| state.host == host && state.port == port)
            .unwrap_or_else(|| PathState { id: address.id.to_string(), host, port, ..PathState::default() });
        state.private_address = private;
        let change = state.observe(&outcome, now_secs());
        if let Some(change) = change {
            let (level, what) = match change {
                Change::Blocked => (Level::Error, "blocked"),
                Change::Open => (Level::Info, "open"),
            };
            let cause = state.cause.map_or("none", Cause::code);
            service_log::record(
                level,
                "outbound-path",
                &format!("{what} id={} address={}:{} cause={cause}", state.id, state.host, state.port),
            );
        }
        next.insert(state.id.clone(), state);
    }
    next
}

impl Cause {
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::NameNotFound => "name_not_found",
            Self::NoAnswer => "no_answer",
            Self::Refused => "refused",
            Self::CutOff => "cut_off",
            Self::ForeignCertificate => "foreign_certificate",
        }
    }
}

async fn load(database: &PgConnectionConfig, key: &str) -> States {
    let sql = format!("SELECT value::text FROM state_kv WHERE key = {}", pg_quote_literal(key));
    let read = tokio::time::timeout(SAVE_TIMEOUT, PgWireClient::query_once(database, &sql)).await;
    let Ok(Ok(result)) = read else { return States::new() };
    let raw = result.rows.into_iter().next().and_then(|row| row.into_iter().next().flatten());
    raw.map(|raw| parse_saved(&raw)).unwrap_or_default().into_iter().map(|s| (s.id.clone(), s)).collect()
}

/// Reads what [`save`] wrote.
#[must_use]
pub fn parse_saved(raw: &str) -> Vec<PathState> {
    serde_json::from_str::<serde_json::Value>(raw)
        .ok()
        .and_then(|value| serde_json::from_value(value.get("paths")?.clone()).ok())
        .unwrap_or_default()
}

async fn save(database: &PgConnectionConfig, key: &str, known: &States) {
    let paths: Vec<&PathState> = known.values().collect();
    let value = serde_json::json!({ "paths": paths }).to_string();
    let sql = format!(
        "INSERT INTO state_kv (key, value, updated_at) VALUES ({}, {}::jsonb, NOW()) \
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()",
        pg_quote_literal(key),
        pg_quote_literal(&value)
    );
    // The next round saves again.
    let _ = tokio::time::timeout(SAVE_TIMEOUT, PgWireClient::query_once(database, &sql)).await;
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    fn tls() -> TlsConnector {
        TlsConnector::from(Arc::new(tls_client_config(None, true).expect("tls")))
    }

    const FAILED: Outcome = Outcome::Failed(Cause::NoAnswer);
    const REACHED: Outcome = Outcome::Reached { problem: None };

    #[test]
    fn a_short_failure_is_not_a_blocked_path() {
        let mut path = PathState::default();
        assert_eq!(path.observe(&REACHED, 0), None);
        for at in [100, 130, 160] {
            assert_eq!(path.observe(&FAILED, at), None);
        }
        assert_eq!(path.observe(&REACHED, 190), None);
        assert_eq!((path.failing_since, path.cause, path.blocked), (None, None, false));
        // Many failures in a short time are not enough either.
        for at in 200..220 {
            assert_eq!(path.observe(&FAILED, at), None);
        }
    }

    #[test]
    fn a_lasting_failure_is_reported_once_and_ends_by_itself() {
        let mut path = PathState::default();
        let changes: Vec<_> = (0..12).filter_map(|n| path.observe(&FAILED, 1_000 + n * 30)).collect();
        assert_eq!(changes, [Change::Blocked]);
        assert_eq!(path.failing_since, Some(1_000));
        assert_eq!(path.observe(&REACHED, 2_000), None, "one answer does not end it");
        assert!(path.blocked);
        assert_eq!(path.observe(&FAILED, 2_030), None);
        assert_eq!(path.failing_since, Some(1_000));
        assert_eq!(path.observe(&REACHED, 2_060), None);
        assert_eq!(path.observe(&REACHED, 2_090), Some(Change::Open));
        assert_eq!((path.failing_since, path.blocked, path.last_reached_at), (None, false, Some(2_090)));
    }

    #[test]
    fn a_saved_state_keeps_its_history() {
        let mut path = PathState { id: "x".into(), host: "h".into(), port: 443, ..PathState::default() };
        path.observe(&FAILED, 10);
        let raw = serde_json::json!({ "paths": [path] }).to_string();
        assert_eq!(parse_saved(&raw), [path]);
        assert!(parse_saved("{}").is_empty() && parse_saved("no json").is_empty());
    }

    #[tokio::test]
    async fn a_name_without_an_address_and_a_closed_port_are_told_apart() {
        assert_eq!(probe("fdai-path-check.invalid", 443, &tls()).await.0, Outcome::Failed(Cause::NameNotFound));
        let port = {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
            listener.local_addr().expect("address").port()
        };
        assert_eq!(probe("127.0.0.1", port, &tls()).await, (Outcome::Failed(Cause::Refused), true));
    }

    #[tokio::test]
    async fn a_connection_that_ends_after_the_host_name_is_cut_off() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let port = listener.local_addr().expect("address").port();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let _ = stream.read(&mut [0_u8; 16]).await;
            }
        });
        assert_eq!(probe("127.0.0.1", port, &tls()).await.0, Outcome::Failed(Cause::CutOff));
    }
}
