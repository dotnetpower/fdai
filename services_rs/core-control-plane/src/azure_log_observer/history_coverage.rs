// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Which time of the Activity Log is known for each subscription, and how it got known.
//!
//! The reader of the running service and the fill of the past each own one record, so neither writes
//! over the other. What neither of them covers is a gap that the Console shows.

use super::LOG_OBSERVER_SOURCE_IDENTITY;
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgWireClient};
use fdai_http_runtime::serde::{Deserialize, Serialize};
use fdai_http_runtime::serde_json;
use std::collections::BTreeMap;

/// What the running service read.
pub(super) const READ_KEY: &str = "runtime:change-history:read:v1";
/// What the fill of the past read.
pub(super) const FILLED_KEY: &str = "runtime:change-history:filled:v1";
const HOUR_MS: i64 = 3_600_000;
/// A row that came this much later than its event was read after a stop.
const LATE_ROW_HOURS: i64 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(crate = "fdai_http_runtime::serde", rename_all = "lowercase")]
pub(super) enum How {
    /// Read while it happened.
    Live,
    /// Read by itself after a stop or a failed read.
    Late,
    /// Filled because somebody asked for it.
    Filled,
}

/// From, to, and how. Times are milliseconds since 1970.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(crate = "fdai_http_runtime::serde")]
pub(super) struct Span(pub(super) i64, pub(super) i64, pub(super) How);

pub(super) type Spans = BTreeMap<String, Vec<Span>>;

/// Adds a time that follows the others. The part that is known already keeps its kind.
fn append(spans: &mut Vec<Span>, new: Span) {
    match spans.last_mut() {
        Some(last) if new.1 <= last.1 => {}
        Some(last) if new.0 <= last.1 && last.2 == new.2 => last.1 = new.1,
        Some(last) if new.0 <= last.1 => {
            let from = last.1;
            spans.push(Span(from, new.1, new.2));
        }
        _ => spans.push(new),
    }
}

/// Adds a time anywhere and joins what touches.
pub(super) fn insert(spans: &mut Vec<Span>, new: Span) {
    spans.push(new);
    spans.sort_by_key(|span| span.0);
    let mut joined: Vec<Span> = Vec::with_capacity(spans.len());
    for span in spans.drain(..) {
        match joined.last_mut() {
            Some(last) if span.0 <= last.1 && last.2 == span.2 => last.1 = last.1.max(span.1),
            _ => joined.push(span),
        }
    }
    *spans = joined;
}

/// The parts of `from..to` that no span covers, oldest first.
pub(super) fn gaps(spans: &[Span], (from, to): (i64, i64)) -> Vec<(i64, i64)> {
    let mut sorted: Vec<&Span> = spans.iter().filter(|span| span.1 > from && span.0 < to).collect();
    sorted.sort_by_key(|span| span.0);
    let mut gaps = Vec::new();
    let mut known_to = from;
    for span in sorted {
        if span.0 > known_to {
            gaps.push((known_to, span.0));
        }
        known_to = known_to.max(span.1);
    }
    if known_to < to {
        gaps.push((known_to, to));
    }
    gaps
}

pub(super) async fn load(client: &mut PgWireClient, key: &str) -> Result<Option<Spans>, String> {
    let sql = format!("SELECT value::text FROM state_kv WHERE key = {}", pg_quote_literal(key));
    let rows = client.simple_query(&sql).await?.rows;
    let raw = rows.first().and_then(|row| row.first()).and_then(Option::as_deref);
    raw.map(|raw| serde_json::from_str(raw).map_err(|err| format!("unreadable coverage: {err}"))).transpose()
}

pub(super) async fn save(client: &mut PgWireClient, key: &str, spans: &mut Spans, now_ms: i64) -> Result<(), String> {
    let oldest = now_ms - super::activity_window::AZURE_KEEPS_MS - 2 * 24 * HOUR_MS;
    for of in spans.values_mut() {
        of.retain(|span| span.1 > oldest);
    }
    let value = serde_json::to_string(spans).map_err(|err| err.to_string())?;
    let sql = format!(
        "INSERT INTO state_kv (key, value, updated_at) VALUES ({}, {}::jsonb, NOW()) \
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()",
        pg_quote_literal(key),
        pg_quote_literal(&value)
    );
    client.simple_query(&sql).await.map(|_| ())
}

/// Adds what one cycle of the running service read.
pub(super) async fn add_read(client: &mut PgWireClient, covered: &BTreeMap<String, Vec<Span>>, now_ms: i64) -> Result<(), String> {
    if covered.values().all(Vec::is_empty) {
        return Ok(());
    }
    let mut spans = match load(client, READ_KEY).await? {
        Some(spans) => spans,
        None => {
            // The current hour is not over yet.
            let mut older = from_older_rows(client).await?;
            older.values_mut().flatten().for_each(|span| span.1 = span.1.min(now_ms));
            older
        }
    };
    for (scope, covered) in covered {
        let of = spans.entry(scope.clone()).or_default();
        for span in covered {
            // The older time of a stop follows after its newest part.
            match of.last() {
                Some(last) if span.0 < last.0 => gaps(of, (span.0, span.1)).into_iter().for_each(|(from, to)| insert(of, Span(from, to, span.2))),
                _ => append(of, *span),
            }
        }
    }
    save(client, READ_KEY, &mut spans, now_ms).await
}

/// An installation that was updated has rows and no record of what it read. Every cycle with a complete
/// read wrote at least one row an hour, so an hour with rows was read.
async fn from_older_rows(client: &mut PgWireClient) -> Result<Spans, String> {
    let sql = format!(
        "SELECT scope_ref, (extract(epoch FROM date_trunc('hour', recorded_at)) * 1000)::bigint AS hour, \
           (extract(epoch FROM min(effective_at) FILTER (WHERE recorded_at - effective_at > interval '{LATE_ROW_HOURS} hours')) * 1000)::bigint \
         FROM inventory_observation_journal \
         WHERE source_identity = {} AND recorded_at > NOW() - interval '90 days' AND scope_ref LIKE 'scope-%' AND scope_ref NOT LIKE 'scope-log-%' \
         GROUP BY scope_ref, hour ORDER BY scope_ref, hour",
        pg_quote_literal(LOG_OBSERVER_SOURCE_IDENTITY)
    );
    let mut rows = Vec::new();
    for row in client.simple_query(&sql).await?.rows {
        let number = |at: usize| row.get(at).and_then(Option::as_deref).and_then(|raw| raw.parse::<i64>().ok());
        if let (Some(scope), Some(hour)) = (row.first().cloned().flatten(), number(1)) {
            rows.push((scope, hour, number(2)));
        }
    }
    Ok(spans_of_hours(&rows))
}

/// `rows` are a scope, an hour with rows, and the oldest event that came late in it.
fn spans_of_hours(rows: &[(String, i64, Option<i64>)]) -> Spans {
    let mut spans = Spans::new();
    for (scope, hour, oldest_late) in rows {
        let of = spans.entry(scope.clone()).or_default();
        let last = of.last().map(|span| span.1);
        if let (Some(late), Some(last)) = (oldest_late, last) {
            // The service was off since the last hour with rows and read that time afterwards.
            if *hour > last + HOUR_MS && *late < *hour - HOUR_MS {
                append(of, Span(last.max(late - HOUR_MS), *hour, How::Late));
            }
        }
        // One quiet hour in between is no gap: its row can stand in the hour before or after.
        let from = last.filter(|last| *hour - last <= HOUR_MS).unwrap_or(*hour);
        append(of, Span(from, hour + HOUR_MS, How::Live));
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;
    use How::{Filled, Late, Live};

    #[test]
    fn a_read_goes_on_and_keeps_what_is_known() {
        let mut spans = Vec::new();
        append(&mut spans, Span(0, 10, Live));
        append(&mut spans, Span(5, 20, Live));
        append(&mut spans, Span(20, 50, Late));
        append(&mut spans, Span(30, 60, Live));
        append(&mut spans, Span(40, 55, Live));
        append(&mut spans, Span(80, 90, Live));
        assert_eq!(spans, [Span(0, 20, Live), Span(20, 50, Late), Span(50, 60, Live), Span(80, 90, Live)]);
    }

    #[test]
    fn a_gap_is_what_nobody_read() {
        let mut spans = vec![Span(40, 50, Filled), Span(10, 20, Live)];
        assert_eq!(gaps(&spans, (0, 100)), [(0, 10), (20, 40), (50, 100)]);
        assert_eq!(gaps(&spans, (12, 45)), [(20, 40)]);
        assert_eq!(gaps(&[], (0, 5)), [(0, 5)]);
        insert(&mut spans, Span(20, 40, Filled));
        assert_eq!(spans, [Span(10, 20, Live), Span(20, 50, Filled)]);
        assert_eq!(gaps(&spans, (10, 50)), []);
    }

    #[test]
    fn rows_of_an_older_version_show_when_it_was_running() {
        let row = |hour: i64, late: Option<i64>| (String::from("scope-a"), hour * HOUR_MS, late.map(|at| at * HOUR_MS));
        let rows = [row(0, None), row(1, None), row(3, None), row(10, None), row(20, Some(12)), row(21, None)];
        let hours: Vec<_> = spans_of_hours(&rows)["scope-a"].iter().map(|span| (span.0 / HOUR_MS, span.1 / HOUR_MS, span.2)).collect();
        assert_eq!(hours, [(0, 4, Live), (10, 11, Live), (11, 20, Late), (20, 22, Live)]);
    }
}
