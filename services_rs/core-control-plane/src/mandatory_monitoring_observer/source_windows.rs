// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Read positions of the telemetry sources, so that nothing between two reads is skipped.
//!
//! Every source remembers, per workspace, subscription, or resource, up to which moment it was read
//! completely. The next read starts there, minus an overlap for records that arrive late. A failed
//! read keeps the old position, and the positions survive a restart. What was seen twice because of
//! the overlap is recognised by the caller.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;

use fdai_http_runtime::serde::{Deserialize, Serialize};

use super::collectors::format_iso_utc;

const MINUTE_MS: i64 = 60 * 1_000;
const HOUR_MS: i64 = 60 * MINUTE_MS;
/// History read when a source is read for the very first time.
pub const FIRST_READ_MS: i64 = HOUR_MS;
/// Longest gap that is read again. The Activity Log keeps 90 days and workspaces at least 30, but
/// a week of catching up is what one lane can work off without starving the current events.
pub const MAX_CATCH_UP_MS: i64 = 7 * 24 * HOUR_MS;
/// `ingestion_time()` is approximate, and rows become visible in no exact order.
pub const INGESTION_OVERLAP_MS: i64 = 20 * MINUTE_MS;
/// Sign-in rules look at up to 30 minutes of one user, so that much is always read together.
pub const SIGNIN_OVERLAP_MS: i64 = 35 * MINUTE_MS;
/// A row may describe an event this much older than its arrival.
const LATE_ROWS_MS: i64 = 24 * HOUR_MS;
/// The same for sources that are counted in windows, which have to be read again as a whole.
const LATE_BINS_MS: i64 = 6 * HOUR_MS;
/// Clock difference allowed between this machine and Azure.
const CLOCK_SKEW_MS: i64 = 10 * MINUTE_MS;

/// Arrival window `(since, until]` of one Log Analytics query.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IngestionWindow {
    pub since_ms: i64,
    pub until_ms: i64,
}

impl IngestionWindow {
    #[must_use]
    pub fn open_ended(since_ms: i64, now_ms: i64) -> Self {
        Self { since_ms, until_ms: now_ms.saturating_add(CLOCK_SKEW_MS) }
    }

    /// Fills the window into a query template.
    #[must_use]
    pub fn render(&self, template: &str) -> String {
        let at = |ms: i64| format!("datetime({})", format_iso_utc(ms));
        template
            .replace("__FROM__", &at(self.since_ms.saturating_sub(LATE_ROWS_MS)))
            .replace("__BINS__", &at((self.since_ms - LATE_BINS_MS).div_euclid(15 * MINUTE_MS) * 15 * MINUTE_MS))
            .replace("__SINCE__", &at(self.since_ms))
            .replace("__UNTIL__", &at(self.until_ms))
    }

    /// Time range of the request itself; it must include the late rows.
    #[must_use]
    pub fn timespan(&self) -> String {
        format!("{}/{}", format_iso_utc(self.since_ms.saturating_sub(LATE_ROWS_MS)), format_iso_utc(self.until_ms))
    }

    /// Two halves, for a result that did not fit. `None` when the window is as small as it gets.
    #[must_use]
    pub fn halves(&self) -> Option<(Self, Self)> {
        let span = self.until_ms.saturating_sub(self.since_ms);
        // Whole seconds, because that is what the rendered times carry.
        let middle = (self.since_ms + span / 2).div_euclid(1_000) * 1_000;
        (span >= 2 * MINUTE_MS).then_some((
            Self { since_ms: self.since_ms, until_ms: middle },
            Self { since_ms: middle, until_ms: self.until_ms },
        ))
    }
}

/// Start of a read, and whether older data was given up because the gap is too long.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReadStart {
    pub since_ms: i64,
    pub gap_too_long: bool,
}

/// `source -> workspace, subscription, or resource -> read completely up to`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(crate = "fdai_http_runtime::serde", default)]
pub struct SourcePositions {
    by_source: BTreeMap<String, BTreeMap<String, i64>>,
}

/// Entries that were not read for this long belong to something that no longer exists.
const FORGET_AFTER_MS: i64 = 30 * 24 * HOUR_MS;

fn norm(key: &str) -> String {
    key.trim().trim_end_matches('/').to_ascii_lowercase()
}

impl SourcePositions {
    #[must_use]
    pub fn read_through(&self, source: &str, key: &str) -> Option<i64> {
        self.by_source.get(source)?.get(&norm(key)).copied()
    }

    #[must_use]
    pub fn start(&self, source: &str, key: &str, now_ms: i64, overlap_ms: i64) -> ReadStart {
        let earliest = now_ms.saturating_sub(MAX_CATCH_UP_MS);
        match self.read_through(source, key) {
            Some(at) => {
                let since = at.min(now_ms).saturating_sub(overlap_ms);
                ReadStart { since_ms: since.max(earliest), gap_too_long: since < earliest }
            }
            None => ReadStart { since_ms: now_ms.saturating_sub(FIRST_READ_MS), gap_too_long: false },
        }
    }

    /// Moves a position forward, never back.
    pub fn advance(&mut self, source: &str, key: &str, read_through_ms: i64) {
        let entry = self.by_source.entry(source.to_string()).or_default().entry(norm(key)).or_insert(read_through_ms);
        *entry = (*entry).max(read_through_ms);
    }

    /// Oldest position of `sources`, for deciding how long already judged events must be remembered.
    #[must_use]
    pub fn oldest(&self, sources: &[&str]) -> Option<i64> {
        sources.iter().filter_map(|s| self.by_source.get(*s)).flat_map(|m| m.values()).copied().min()
    }

    pub fn forget_unused(&mut self, now_ms: i64) {
        let cutoff = now_ms.saturating_sub(FORGET_AFTER_MS);
        for positions in self.by_source.values_mut() {
            positions.retain(|_, at| *at >= cutoff);
        }
    }

    /// Takes over saved positions that this process has not set itself.
    pub fn hydrate(&mut self, saved: Self) {
        for (source, positions) in saved.by_source {
            let own = self.by_source.entry(source).or_default();
            for (key, at) in positions {
                own.entry(key).or_insert(at);
            }
        }
    }
}

/// A rendered query back to its template, for tests that answer by query.
#[cfg(test)]
pub(crate) fn same_query(template: &str, rendered: &str) -> bool {
    let plain = |text: &str| {
        let mut out = text.to_string();
        for name in ["__FROM__", "__BINS__", "__SINCE__", "__UNTIL__"] {
            out = out.replace(name, "@");
        }
        while let Some(start) = out.find("datetime(20") {
            let end = out[start..].find(')').map_or(out.len(), |n| start + n + 1);
            out.replace_range(start..end, "@");
        }
        out
    };
    plain(template) == plain(rendered)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_780_272_000_000;

    #[test]
    fn a_read_starts_where_the_last_complete_one_ended() {
        let mut p = SourcePositions::default();
        assert_eq!(p.start("s", "W", NOW, MINUTE_MS).since_ms, NOW - FIRST_READ_MS);
        p.advance("s", "W", NOW - 5 * HOUR_MS);
        assert_eq!(
            p.start("s", "w/", NOW, MINUTE_MS),
            ReadStart { since_ms: NOW - 5 * HOUR_MS - MINUTE_MS, gap_too_long: false }
        );
        p.advance("s", "w", NOW - 6 * HOUR_MS);
        assert_eq!(p.read_through("s", "w"), Some(NOW - 5 * HOUR_MS), "never moves back");
        p.advance("s", "old", NOW - 8 * 24 * HOUR_MS);
        assert_eq!(p.start("s", "old", NOW, 0), ReadStart { since_ms: NOW - MAX_CATCH_UP_MS, gap_too_long: true });
        assert_eq!(p.oldest(&["s", "other"]), Some(NOW - 8 * 24 * HOUR_MS));
    }

    #[test]
    fn saved_positions_do_not_replace_newer_ones() {
        let mut saved = SourcePositions::default();
        saved.advance("s", "a", 10);
        saved.advance("s", "b", 20);
        let mut p = SourcePositions::default();
        p.advance("s", "a", 30);
        p.hydrate(saved);
        assert_eq!((p.read_through("s", "a"), p.read_through("s", "b")), (Some(30), Some(20)));
    }

    #[test]
    fn a_window_splits_without_a_hole_until_it_is_small() {
        let mut w = IngestionWindow { since_ms: NOW - HOUR_MS, until_ms: NOW };
        let (a, b) = w.halves().expect("halves");
        assert_eq!((a.since_ms, b.until_ms), (w.since_ms, w.until_ms));
        assert_eq!(a.until_ms, b.since_ms);
        while let Some((half, _)) = w.halves() {
            w = half;
        }
        assert!(w.until_ms - w.since_ms < 2 * MINUTE_MS);
        let text = IngestionWindow { since_ms: NOW, until_ms: NOW }.render("__SINCE__ __UNTIL__ __FROM__ __BINS__");
        assert!(!text.contains("__"), "{text}");
    }
}
