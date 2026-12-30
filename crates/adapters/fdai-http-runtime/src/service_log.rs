// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The operation log of a service, readable in the Console.
//!
//! A service keeps its latest lines in memory and writes them to the `service_log` table every few
//! seconds. The lines still go to stderr, so the log of the platform stays complete. Credentials,
//! mail addresses and full identifiers are removed before a line is kept.

use std::collections::VecDeque;
use std::net::SocketAddr;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use axum::extract::Request;
use axum::http::{Method, StatusCode};
use axum::middleware::Next;
use axum::response::Response;
use fdai_adapter_postgres::{pg_quote_literal, PgConnectionConfig, PgWireClient};

pub const RETENTION_DAYS: u32 = 7;
const MAX_STORED_LINES: u32 = 50_000;

const KEPT_IN_MEMORY: usize = 1_000;
const MAX_WAITING: usize = 500;
const MAX_MESSAGE_CHARS: usize = 600;
const FLUSH_EVERY: Duration = Duration::from_secs(5);
const RETRY_EVERY: Duration = Duration::from_secs(60);
const CLEAN_EVERY: Duration = Duration::from_secs(3_600);
const WRITE_TIMEOUT: Duration = Duration::from_secs(6);
const SLOW_REQUEST: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Info,
    Warning,
    Error,
}

impl Level {
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Warning => "warning",
            Self::Error => "error",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub at_ms: u64,
    pub level: Level,
    /// The part of the service that wrote the line.
    pub area: String,
    pub message: String,
    /// How often the same line came within one write to the database.
    pub times: u32,
}

#[derive(Default)]
struct Buffer {
    recent: VecDeque<Line>,
    waiting: Vec<Line>,
    stored: bool,
}

fn buffer() -> &'static Mutex<Buffer> {
    static BUFFER: OnceLock<Mutex<Buffer>> = OnceLock::new();
    BUFFER.get_or_init(Mutex::default)
}

fn with_buffer<T>(work: impl FnOnce(&mut Buffer) -> T) -> T {
    work(&mut buffer().lock().unwrap_or_else(PoisonError::into_inner))
}

/// Prints a line to stderr and keeps it for the Console. The services use it in place of the
/// standard `eprintln!`; see `eprintln` at the top of their crate roots.
#[macro_export]
macro_rules! log_line {
    ($($arg:tt)*) => {{
        let line = ::std::format!($($arg)*);
        ::std::eprintln!("{line}");
        $crate::service_log::capture(&line);
    }};
}

pub fn record(level: Level, area: &str, message: &str) {
    let line = Line { at_ms: now_ms(), level, area: area.to_string(), message: redact(message), times: 1 };
    with_buffer(|buffer| buffer.push(line));
}

impl Buffer {
    fn push(&mut self, line: Line) {
        let same = |other: &&mut Line| {
            other.level == line.level && other.area == line.area && other.message == line.message
        };
        if let Some(earlier) = self.waiting.iter_mut().rev().take(50).find(same) {
            earlier.times = earlier.times.saturating_add(1);
        } else if self.waiting.len() < MAX_WAITING {
            self.waiting.push(line.clone());
        }
        if self.recent.len() == KEPT_IN_MEMORY {
            self.recent.pop_front();
        }
        self.recent.push_back(line);
    }
}

/// Keeps a line that the service printed.
pub fn capture(line: &str) {
    let (area, message) = split_area(line.trim());
    if !message.is_empty() {
        let level = if area.ends_with("_WARN") { Level::Warning } else { level_of(message) };
        record(level, area, message);
    }
}

/// `[area] message`, `area: message`, or a message alone.
fn split_area(line: &str) -> (&str, &str) {
    if let Some((area, message)) = line.strip_prefix('[').and_then(|rest| rest.split_once("] ")) {
        return (area, message.trim());
    }
    match line.split_once(": ") {
        Some((area, message))
            if area.len() <= 40 && !area.contains(['=', '{', '"']) && area.split(' ').count() <= 3 =>
        {
            (area, message.trim())
        }
        _ => ("", line),
    }
}

/// The services print no level, so the words of the line decide. A time limit that was reached is a
/// warning, because every reader here tries again.
fn level_of(message: &str) -> Level {
    let text = message
        .to_ascii_lowercase()
        .replace("err=none", "")
        .replace("error=none", "")
        .replace("errs=", "")
        .replace("\"failures\":[]", "");
    let has = |words: &[&str]| words.iter().any(|word| text.contains(word));
    if has(&["panicked", "fatal"]) {
        Level::Error
    } else if has(&["timeout", "timed out", "partial", "degraded", "_slow", "warn", "skipped", "deferred", "again later", "not loaded yet"]) {
        Level::Warning
    } else if has(&["failed", "error", "unavailable", "unreachable", "not stored", "could not", "err=some", "failure"]) {
        Level::Error
    } else if has(&["invalid", "not ", "rejected", "refused", "ignored", "missing"]) {
        Level::Warning
    } else {
        Level::Info
    }
}

/// Removes what must not be kept: credentials, connection strings, query strings, mail addresses
/// and user names. Identifiers keep their first part, which is enough to match two lines.
#[must_use]
pub fn redact(raw: &str) -> String {
    let mut out = shorten_ids(&hide_secrets(raw));
    if out.chars().count() > MAX_MESSAGE_CHARS {
        out = out.chars().take(MAX_MESSAGE_CHARS).chain(std::iter::once('…')).collect();
    }
    out.chars().filter(|c| !c.is_control()).collect()
}

/// The text without credentials, connection strings, query strings, mail addresses and user names.
#[must_use]
pub fn hide_secrets(raw: &str) -> String {
    const HIDDEN: &str = "[hidden]";
    if raw.contains("PRIVATE KEY") {
        return String::from(HIDDEN);
    }
    let mut out = String::with_capacity(raw.len());
    let mut hide_next = false;
    for (index, word) in raw.split_whitespace().enumerate() {
        if index > 0 {
            out.push(' ');
        }
        let low = word.to_ascii_lowercase();
        let introduces = matches!(
            low.trim_matches(|c: char| !c.is_ascii_alphanumeric()),
            "bearer" | "basic" | "password" | "secret" | "token"
        ) && low.ends_with([':', '=', 'r', 'c']);
        if std::mem::replace(&mut hide_next, introduces) || is_secret(word, &low) {
            out.push_str(HIDDEN);
        } else {
            out.push_str(word.split_once('?').map_or(word, |(path, _)| path));
        }
    }
    out
}

fn is_secret(word: &str, low: &str) -> bool {
    const NAMES: [&str; 14] = [
        "password", "passwd", "pwd=", "secret=", "secret\"", "token=", "token\"", "apikey", "api_key", "api-key",
        "accountkey", "sharedaccess", "sig=", "authorization",
    ];
    const STARTS: [&str; 10] =
        ["eyj", "ghp_", "gho_", "ghs_", "github_pat_", "sk-", "xoxb-", "xoxp-", "xapp-", "akia"];
    let bare = low.trim_start_matches(|c: char| !c.is_ascii_alphanumeric());
    let value = low.rsplit(['=', '"', '\'', ':']).next().unwrap_or(low);
    let mail = word.split_once('@').is_some_and(|(name, host)| !name.is_empty() && host.contains('.'));
    let credentials_in_url = low.split_once("://").is_some_and(|(_, rest)| rest.contains('@'));
    let long_random = word.split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '+' | '_' | '-'))).any(|part| {
        part.len() >= 40
            && part.bytes().any(|b| b.is_ascii_uppercase())
            && part.bytes().any(|b| b.is_ascii_lowercase())
            && part.bytes().any(|b| b.is_ascii_digit())
    });
    (NAMES.iter().any(|name| low.contains(name)) && low.contains(['=', ':']))
        || STARTS.iter().any(|start| bare.starts_with(start) || value.starts_with(start))
        || low.contains("postgres://")
        || low.contains("postgresql://")
        || mail
        || credentials_in_url
        || long_random
}

/// `01234567-89ab-…` instead of a whole identifier.
fn shorten_ids(word: &str) -> String {
    const ID_LEN: usize = 36;
    let bytes = word.as_bytes();
    let is_id = |at: usize| {
        bytes.get(at..at + ID_LEN).is_some_and(|part| {
            part.iter().enumerate().all(|(n, b)| {
                if matches!(n, 8 | 13 | 18 | 23) { *b == b'-' } else { b.is_ascii_hexdigit() }
            })
        })
    };
    let mut out = String::with_capacity(word.len());
    let mut at = 0;
    while let Some(c) = word.get(at..).and_then(|rest| rest.chars().next()) {
        if is_id(at) {
            out.push_str(&word[at..at + 8]);
            out.push('…');
            at += ID_LEN;
        } else {
            out.push(c);
            at += c.len_utf8();
        }
    }
    out
}

/// Records requests that a service could not answer, that took long, and those that change something.
pub async fn log_requests(request: Request, next: Next) -> Response {
    let method = request.method().clone();
    let path = request.uri().path().to_string();
    let started = Instant::now();
    let response = next.run(request).await;
    let took = started.elapsed();
    let status = response.status();
    let reads = matches!(method, Method::GET | Method::HEAD | Method::OPTIONS);
    // 501 is the answer for what this version does not have. Nothing is broken then.
    let level = if status.is_server_error() && status != StatusCode::NOT_IMPLEMENTED {
        Level::Error
    } else if took >= SLOW_REQUEST {
        Level::Warning
    } else if reads || status.is_client_error() {
        return response;
    } else {
        Level::Info
    };
    record(level, "request", &format!("{method} {path} status={} ms={}", status.as_u16(), took.as_millis()));
    response
}

/// The lines in memory, oldest first, and whether the last write to the database worked.
#[must_use]
pub fn recent() -> (Vec<Line>, bool) {
    with_buffer(|buffer| (buffer.recent.iter().cloned().collect(), buffer.stored))
}

/// The ports of the services on a computer of a developer.
const LOCAL_PORTS: [(&str, u16); 3] = [
    (fdai_contracts::outbound_addresses::CONSOLE, 5290),
    (fdai_contracts::outbound_addresses::CORE, 8014),
    ("operator-service", 8010),
];

/// Whether this process is the service of this installation. On one computer a build under test runs
/// on another port and shares the database, and its errors must not count as those of the service.
#[must_use]
pub fn is_the_service(service: &str, address: SocketAddr) -> bool {
    !address.ip().is_loopback()
        || LOCAL_PORTS.iter().find(|(name, _)| *name == service).is_none_or(|(_, port)| *port == address.port())
}

static TARGET: OnceLock<(String, Option<PgConnectionConfig>)> = OnceLock::new();

/// Starts to store the lines of a service. Without a database they stay in memory.
pub fn start(service: &str, database: Option<PgConnectionConfig>) {
    if TARGET.set((service.to_string(), database.clone())).is_err() {
        return;
    }
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        default_hook(info);
        let at = info.location().map_or_else(String::new, |l| format!("{}:{} ", l.file(), l.line()));
        record(Level::Error, "service", &format!("panicked at {at}{}", panic_text(info.payload())));
    }));
    record(Level::Info, "service", "started");
    let Some(database) = database else { return };
    let service = service.to_string();
    tokio::spawn(async move {
        let mut cleaned: Option<Instant> = None;
        loop {
            let stored = flush(&database, &service).await;
            if stored && cleaned.is_none_or(|at| at.elapsed() >= CLEAN_EVERY) {
                cleaned = Some(Instant::now());
                run(&database, &clean_sql(&service)).await;
            }
            tokio::time::sleep(if stored { FLUSH_EVERY } else { RETRY_EVERY }).await;
        }
    });
}

fn panic_text(payload: &(dyn std::any::Any + Send)) -> &str {
    payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .unwrap_or_default()
}

/// Stores the last lines before the process ends.
pub async fn finish() {
    record(Level::Info, "service", "stopped");
    if let Some((service, Some(database))) = TARGET.get() {
        flush(database, service).await;
    }
}

async fn flush(database: &PgConnectionConfig, service: &str) -> bool {
    let lines = with_buffer(|buffer| std::mem::take(&mut buffer.waiting));
    let stored = lines.is_empty() || run(database, &insert_sql(service, &lines)).await;
    with_buffer(|buffer| {
        if !lines.is_empty() {
            buffer.stored = stored;
        }
        if !stored {
            // Keep the order, and drop the newest ones when the database stays away for long.
            let newer = std::mem::replace(&mut buffer.waiting, lines);
            let room = MAX_WAITING.saturating_sub(buffer.waiting.len());
            buffer.waiting.extend(newer.into_iter().take(room));
        }
    });
    stored
}

fn insert_sql(service: &str, lines: &[Line]) -> String {
    let rows: Vec<String> = lines
        .iter()
        .map(|line| {
            format!(
                "(to_timestamp({}.{:03}), {}, '{}', {}, {}, {})",
                line.at_ms / 1_000,
                line.at_ms % 1_000,
                pg_quote_literal(service),
                line.level.code(),
                pg_quote_literal(&line.area),
                pg_quote_literal(&line.message),
                line.times
            )
        })
        .collect();
    format!("INSERT INTO service_log (logged_at, service, level, area, message, times) VALUES {}", rows.join(", "))
}

fn clean_sql(service: &str) -> String {
    let service = pg_quote_literal(service);
    format!(
        "DELETE FROM service_log WHERE service = {service} AND (\
         logged_at < NOW() - INTERVAL '{RETENTION_DAYS} days' OR id <= COALESCE((\
         SELECT id FROM service_log WHERE service = {service} ORDER BY id DESC \
         OFFSET {MAX_STORED_LINES} LIMIT 1), 0))"
    )
}

async fn run(database: &PgConnectionConfig, sql: &str) -> bool {
    matches!(tokio::time::timeout(WRITE_TIMEOUT, PgWireClient::query_once(database, sql)).await, Ok(Ok(_)))
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX))
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn a_build_under_test_is_not_the_service() {
        let at = |address: &str| address.parse::<SocketAddr>().expect("an address");
        assert!(is_the_service("console-web", at("127.0.0.1:5290")));
        assert!(!is_the_service("console-web", at("127.0.0.1:5392")));
        assert!(!is_the_service("core-control-plane", at("127.0.0.1:5290")));
        assert!(is_the_service("console-web", at("0.0.0.0:8080")), "a container");
        assert!(is_the_service("another-service", at("127.0.0.1:9000")));
    }

    #[test]
    fn a_line_is_split_into_its_area_and_its_message() {
        assert_eq!(split_area("[azure-log-observer] cycle=1"), ("azure-log-observer", "cycle=1"));
        assert_eq!(split_area("service bridge: http://core is unreachable"), ("service bridge", "http://core is unreachable"));
        assert_eq!(split_area("defender_cve_list_correction_failed"), ("", "defender_cve_list_correction_failed"));
        assert_eq!(split_area(r#"{"event": "x"}"#), ("", r#"{"event": "x"}"#));
    }

    #[test]
    fn the_words_of_a_line_give_its_level() {
        for (line, level) in [
            ("cycle=3 logs=ok (rows=5, errs=2, 80ms) activity=ok", Level::Info),
            ("pairs=1 evidence=2 error=none", Level::Info),
            ("T0 OPA/Rego cycle ok: resources=4 open=1", Level::Info),
            ("cycle=3 logs=partial (rows=5, errs=0, err=Some(\"http request timed out\"))", Level::Warning),
            ("arg-deep error: resource_graph_timeout", Level::Warning),
            ("cycle=3 logs=healthy (err=None) metrics=x (err=Some(\"http 403\"))", Level::Error),
            ("CATALOG_BOOTSTRAP_OK {\"keys_written\":10,\"failures\":[]}", Level::Info),
            ("CATALOG_BOOTSTRAP_OK {\"keys_written\":9,\"failures\":[\"rules\"]}", Level::Error),
            ("azure_posture_finding_insert_failed", Level::Error),
            ("code_security_source_unavailable reason=source_revision_invalid", Level::Error),
            ("the database address is not valid, so no observer can be enrolled", Level::Warning),
        ] {
            assert_eq!(level_of(line), level, "{line}");
        }
    }

    #[test]
    fn credentials_and_personal_data_are_not_kept() {
        for secret in [
            "connect postgres://fdai:pw@db:5432/x now",
            "Authorization: Bearer abc.def",
            "header Bearer abc.def",
            "password=hunter2",
            r#"{"access_token":"abc.def"}"#,
            "eyJ0eXAiOiJKV1QiLCJhbGciOi.abc.def",
            "mail to first.last@example.com failed hunter2 abc.def".split(" hunter2").next().expect("text"),
            "https://user:hunter2@example.com/x",
            "https://prod.logic.azure.com/workflows/a?sig=hunter2",
            "key 4fT9kQ2mZx7Lp0Vb8Nc3Rj6Ws1Yh5Gd4fT9kQ2mZx7Lp0Vb",
        ] {
            let kept = redact(secret);
            for part in ["hunter2", "abc.def", "first.last", "pw@", "eyJ0", "4fT9"] {
                assert!(!kept.contains(part), "{secret} -> {kept}");
            }
        }
        assert_eq!(
            redact("subscription 00000000-0000-0000-0000-000000000001 not read"),
            "subscription 00000000… not read"
        );
        let plain = "[x] cycle=3 token bucket is empty, 한글도 그대로";
        assert_eq!(redact(plain), plain);
        assert!(redact(&"가".repeat(5_000)).chars().count() <= MAX_MESSAGE_CHARS + 1);
    }

    #[test]
    fn a_repeated_line_is_stored_once_with_its_count() {
        let mut buffer = Buffer::default();
        let line = |message: &str| Line {
            at_ms: 1_700_000_000_123,
            level: Level::Error,
            area: "a'b".into(),
            message: message.into(),
            times: 1,
        };
        for message in ["x", "y", "x"] {
            buffer.push(line(message));
        }
        assert_eq!(buffer.recent.len(), 3);
        assert_eq!(buffer.waiting.iter().map(|l| (l.message.as_str(), l.times)).collect::<Vec<_>>(), [("x", 2), ("y", 1)]);
        let sql = insert_sql("core", &buffer.waiting);
        assert!(sql.contains("(to_timestamp(1700000000.123), 'core', 'error', 'a''b', 'x', 2), ("));
        for n in 0..2_000 {
            buffer.push(line(&n.to_string()));
        }
        assert_eq!((buffer.recent.len(), buffer.waiting.len()), (KEPT_IN_MEMORY, MAX_WAITING));
    }
}
