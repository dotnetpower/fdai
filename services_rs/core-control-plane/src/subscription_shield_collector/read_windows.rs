// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! How far the detection rules of the shield have read each log, so that a pause, a failed read, or a
//! record that arrives late leaves no hole.
//!
//! The rules count bursts inside one window, so a gap is not read in one piece: it is worked off in
//! windows of the usual length, oldest first, beside the current one.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::sync::{Mutex, MutexGuard, PoisonError};

use fdai_http_runtime::hyper::Method;
use fdai_http_runtime::serde_json::{self, json, Value};

use super::agentic_multi_surface::{normalize_telemetry_rows, MAX_TELEMETRY_ROWS};
use crate::mandatory_monitoring_observer::source_windows::{IngestionWindow, SourcePositions, INGESTION_OVERLAP_MS};
use crate::mandatory_monitoring_observer::MandatoryObserverPersistence;

pub(super) const MINUTE_MS: i64 = 60 * 1_000;
/// Longest pause that is read again.
pub(super) const MAX_CATCH_UP_MS: i64 = 24 * 60 * MINUTE_MS;
/// Missed windows read in one round, besides the current one.
const MISSED_PER_ROUND: usize = 4;
/// Queries for one window. A window with more rows than an answer holds is read in halves.
const MAX_QUERIES_PER_WINDOW: usize = 7;
const BLOB_KEY: &str = "shield_read_positions";

static SHARED: Mutex<Option<SourcePositions>> = Mutex::new(None);

fn lock() -> MutexGuard<'static, Option<SourcePositions>> {
    SHARED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Positions of this process, or of one test.
#[derive(Default)]
pub(super) struct ReadPositions {
    own: Option<SourcePositions>,
}

impl ReadPositions {
    /// Tests against a local service must not share what this process remembers.
    pub(super) fn of_test(positions: SourcePositions) -> Self {
        Self { own: Some(positions) }
    }

    /// The shared positions; the saved ones are taken over at the first use after a start.
    pub(super) async fn shared(now_ms: i64) -> Self {
        if lock().is_none() {
            // While the database does not answer, the next round tries again.
            if let Ok(saved) = MandatoryObserverPersistence::from_env().load_state_blobs(BLOB_KEY, false, now_ms).await {
                let saved = saved.into_iter().find_map(|(_, blob)| serde_json::from_value(blob).ok()).unwrap_or_default();
                lock().get_or_insert_with(SourcePositions::default).hydrate(saved);
            }
        }
        Self { own: None }
    }

    pub(super) fn with<T>(&mut self, f: impl FnOnce(&mut SourcePositions) -> T) -> T {
        match &mut self.own {
            Some(own) => f(own),
            None => match lock().as_mut() {
                Some(shared) => f(shared),
                None => f(&mut SourcePositions::default()),
            },
        }
    }

    pub(super) async fn save(&mut self, now_ms: i64) {
        if self.own.is_some() {
            return;
        }
        let Ok(blob) = self.with(|p| {
            p.forget_unused(now_ms);
            serde_json::to_value(&*p)
        }) else {
            return;
        };
        if lock().is_some() {
            let _ = MandatoryObserverPersistence::from_env().persist_state_blob(BLOB_KEY, &blob, now_ms, None).await;
        }
    }
}

/// Windows of one round, oldest first. The last one is the current window.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Plan {
    pub windows: Vec<IngestionWindow>,
    /// Up to when the log is complete after each of `windows` was read.
    pub complete_through: Vec<Option<i64>>,
    /// The pause was longer than what is read again.
    pub gave_up: bool,
}

pub(super) fn plan(positions: &SourcePositions, source: &str, key: &str, now_ms: i64, length_ms: i64) -> Plan {
    let current_from = now_ms - length_ms;
    let mut plan = Plan { windows: Vec::new(), complete_through: Vec::new(), gave_up: false };
    let mut from = current_from;
    if let Some(at) = positions.read_through(source, key) {
        let earliest = now_ms - MAX_CATCH_UP_MS;
        let since = at.min(now_ms) - INGESTION_OVERLAP_MS;
        plan.gave_up = since < earliest;
        from = since.max(earliest);
    }
    while from < current_from && plan.windows.len() < MISSED_PER_ROUND {
        let to = (from + length_ms).min(current_from);
        plan.windows.push(IngestionWindow { since_ms: from, until_ms: to });
        plan.complete_through.push(Some(to));
        from = to;
    }
    plan.windows.push(IngestionWindow::open_ended(current_from, now_ms));
    plan.complete_through.push((from >= current_from).then_some(now_ms));
    plan
}

/// Whether an answer was cut, judged by its rows.
pub(super) type WasCut = fn(&[Value]) -> bool;

/// `take <cap>` cut the answer, unless only ordinary rows (`Unusual` 0) were left out.
pub(super) fn cut_at(rows: &[Value], cap: usize) -> bool {
    rows.len() >= cap && rows.last().and_then(|r| r.get("Unusual")).and_then(Value::as_i64) != Some(0)
}

pub(super) struct WindowRows {
    pub rows: Vec<Value>,
    /// Rows are missing even after the window was split.
    pub truncated: bool,
}

/// The answer names every table that the workspace lacks as well, which loses nothing.
pub(crate) fn is_partial(error: &Value) -> bool {
    if error.is_null() {
        return false;
    }
    let details = error.get("details").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    details.is_empty()
        || !details.iter().all(|d| {
            d.pointer("/innererror/message").and_then(Value::as_str).is_some_and(|m| m.contains("Failed to resolve"))
        })
}

/// Reads one window of one query, in halves where an answer is too large.
pub(super) async fn read_window(
    query_url: &str,
    token: &str,
    template: &str,
    window: IngestionWindow,
    was_cut: WasCut,
) -> Result<WindowRows, String> {
    let mut out = WindowRows { rows: Vec::new(), truncated: false };
    let mut open = vec![window];
    let mut queries = 0;
    while let Some(part) = open.pop() {
        queries += 1;
        let body = json!({ "query": part.render(template), "timespan": part.timespan() });
        let answer = super::send_arm_json(Method::POST, query_url, token, Some(body)).await;
        let (rows, cut) = match answer {
            Ok(val) => {
                let rows = normalize_telemetry_rows(&val);
                // Log Analytics answers with what fits and an `error` when the limit of a result is reached.
                let cut = val.get("error").is_some_and(is_partial) || was_cut(&rows);
                (rows, cut)
            }
            Err(e) if e.contains("size limit") => (Vec::new(), true),
            Err(e) => return Err(e),
        };
        if cut {
            if let Some((older, newer)) = part.halves().filter(|_| queries + open.len() + 2 <= MAX_QUERIES_PER_WINDOW) {
                open.push(older);
                open.push(newer);
                continue;
            }
            out.truncated = true;
        }
        out.rows.extend(rows);
    }
    out.truncated |= out.rows.len() > MAX_TELEMETRY_ROWS;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_780_272_000_000;
    const HALF_HOUR: i64 = 30 * MINUTE_MS;

    fn at(minutes_ago: i64) -> SourcePositions {
        let mut p = SourcePositions::default();
        p.advance("s", "w", NOW - minutes_ago * MINUTE_MS);
        p
    }

    #[test]
    fn a_table_that_the_workspace_lacks_is_no_cut_answer() {
        let detail = |message: &str| json!({ "code": "EngineError", "innererror": { "message": message } });
        let missing = detail("'union' operator: Failed to resolve table expression named 'SecurityAlert'");
        let limit = detail("Query result set has exceeded the internal record count limit");
        assert!(!is_partial(&json!({ "code": "PartialError", "details": [missing.clone()] })));
        assert!(is_partial(&json!({ "code": "PartialError", "details": [missing, limit] })));
        assert!(is_partial(&json!({ "code": "PartialError" })));
        assert!(!is_partial(&Value::Null));
    }

    #[test]
    fn a_short_pause_needs_only_the_current_window() {
        for p in [SourcePositions::default(), at(2), at(10)] {
            let plan = plan(&p, "s", "w", NOW, HALF_HOUR);
            assert_eq!(plan.windows, vec![IngestionWindow::open_ended(NOW - HALF_HOUR, NOW)]);
            assert_eq!(plan.complete_through, vec![Some(NOW)]);
        }
    }

    #[test]
    fn a_long_pause_is_worked_off_without_a_hole() {
        let mut p = at(10 * 60);
        let mut read_to = NOW - 10 * 60 * MINUTE_MS;
        for round in 0..20 {
            let now = NOW + round * 2 * MINUTE_MS;
            let plan = plan(&p, "s", "w", now, HALF_HOUR);
            assert!(plan.windows.len() <= MISSED_PER_ROUND + 1 && !plan.gave_up);
            for (w, through) in plan.windows.iter().zip(&plan.complete_through) {
                if let Some(through) = through {
                    assert!(w.since_ms <= read_to, "hole between {read_to} and {}", w.since_ms);
                    read_to = read_to.max(*through);
                    p.advance("s", "w", *through);
                }
            }
            if read_to == now {
                return;
            }
        }
        panic!("never caught up");
    }

    #[test]
    fn a_pause_beyond_a_day_is_reported() {
        assert!(plan(&at(25 * 60), "s", "w", NOW, HALF_HOUR).gave_up);
    }

    #[test]
    fn only_missing_unusual_rows_count_as_cut() {
        let rows = |last: i64| vec![json!({"Unusual": 1}), json!({"Unusual": last})];
        assert!(cut_at(&rows(1), 2));
        assert!(!cut_at(&rows(0), 2));
        assert!(!cut_at(&rows(1), 3));
        assert!(cut_at(&[json!({}), json!({})], 2));
    }
}
