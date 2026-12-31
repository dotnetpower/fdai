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

use std::collections::{btree_map::Entry, BTreeMap};

use fdai_http_runtime::serde::{Deserialize, Serialize};

use super::collectors::format_iso_utc;

const MINUTE_MS: i64 = 60 * 1_000;
const HOUR_MS: i64 = 60 * MINUTE_MS;
/// History read when a source is read for the very first time.
pub const FIRST_READ_MS: i64 = HOUR_MS;
/// Longest gap that is read again. The Activity Log keeps 90 days and workspaces at least 30, but
/// a week of catching up is what one lane can work off next to the current events.
pub const MAX_CATCH_UP_MS: i64 = 7 * 24 * HOUR_MS;
/// After a longer stop the newest part of this length is read and judged first.
pub const NEWEST_FIRST_MS: i64 = HOUR_MS;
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

/// A part that was skipped after a stop and still has to be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Unread {
    /// Where the part begins. Earlier than `since_ms` when its oldest data was given up.
    pub from_ms: i64,
    /// First moment to read, without the overlap.
    pub since_ms: i64,
    pub until_ms: i64,
}

/// What to read next: the newest part first, then what is missing before it, oldest first.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ReadPlan {
    /// Start of the newest part, with the overlap.
    pub since_ms: i64,
    /// Start of the newest part, without the overlap.
    pub from_ms: i64,
    pub unread: Vec<Unread>,
    pub gap_too_long: bool,
}

type Positions<T> = BTreeMap<String, BTreeMap<String, T>>;

/// `source -> workspace, subscription, or resource -> read completely up to`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(crate = "fdai_http_runtime::serde", default)]
pub struct SourcePositions {
    by_source: Positions<i64>,
    /// Parts after that position that were read already, in time order. An earlier version does not know
    /// them and reads everything since the position again, which costs time and loses nothing.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    ahead: Positions<Vec<(i64, i64)>>,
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

    /// `subscription, workspace, or resource -> read completely up to` of one source.
    #[must_use]
    pub fn read_through_all(&self, source: &str) -> BTreeMap<String, i64> {
        self.by_source.get(source).cloned().unwrap_or_default()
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

    fn ahead_of(&self, source: &str, key: &str) -> &[(i64, i64)] {
        self.ahead.get(source).and_then(|keys| keys.get(&norm(key))).map_or(&[], Vec::as_slice)
    }

    /// The newest moment that was read, also when something before it is missing.
    #[must_use]
    pub fn newest(&self, source: &str, key: &str) -> Option<i64> {
        self.ahead_of(source, key).last().map(|(_, to)| *to).or_else(|| self.read_through(source, key))
    }

    #[must_use]
    pub fn plan(&self, source: &str, key: &str, now_ms: i64, overlap_ms: i64) -> ReadPlan {
        let start = self.start(source, key, now_ms, overlap_ms);
        let (Some(at), Some(newest)) = (self.read_through(source, key), self.newest(source, key)) else {
            return ReadPlan { since_ms: start.since_ms, from_ms: start.since_ms, unread: Vec::new(), gap_too_long: false };
        };
        let (at, newest) = (at.min(now_ms), newest.min(now_ms));
        let is_long = now_ms - newest > 2 * NEWEST_FIRST_MS;
        let from_ms = if is_long { now_ms - NEWEST_FIRST_MS } else { newest };
        let earliest = now_ms.saturating_sub(MAX_CATCH_UP_MS);
        let mut unread = Vec::new();
        let mut begin = at;
        let parts = self.ahead_of(source, key).iter().copied().chain(is_long.then_some((from_ms, now_ms)));
        for (from, to) in parts {
            if begin < from {
                unread.push(Unread { from_ms: begin, since_ms: begin.max(earliest).min(from), until_ms: from });
            }
            begin = begin.max(to);
        }
        let since_ms = from_ms.saturating_sub(overlap_ms).max(earliest);
        ReadPlan { since_ms, from_ms, unread, gap_too_long: start.gap_too_long }
    }

    /// Notes that everything between two moments was read.
    pub fn cover(&mut self, source: &str, key: &str, from_ms: i64, to_ms: i64) {
        let key = norm(key);
        let at = self.by_source.entry(source.to_string()).or_default().entry(key.clone()).or_insert(from_ms);
        let mut parts = self.ahead.get_mut(source).and_then(|keys| keys.remove(&key)).unwrap_or_default();
        if to_ms > from_ms {
            parts.push((from_ms, to_ms));
        }
        parts.sort_unstable();
        let mut left: Vec<(i64, i64)> = Vec::new();
        for (from, to) in parts {
            if from <= *at {
                *at = (*at).max(to);
            } else if let Some(last) = left.last_mut().filter(|last| from <= last.1) {
                last.1 = last.1.max(to);
            } else {
                left.push((from, to));
            }
        }
        if !left.is_empty() {
            self.ahead.entry(source.to_string()).or_default().insert(key, left);
        }
        self.ahead.retain(|_, keys| !keys.is_empty());
    }

    /// Ends of the parts of `sources` that were read. What happened around them still belongs together
    /// with what is read next to them. Empty while nothing is missing.
    #[must_use]
    pub fn borders(&self, sources: &[&str]) -> Vec<i64> {
        if sources.iter().all(|source| !self.ahead.contains_key(*source)) {
            return Vec::new();
        }
        self.edges(sources)
    }

    /// The same, also when nothing is missing.
    #[must_use]
    pub fn edges(&self, sources: &[&str]) -> Vec<i64> {
        let read = sources.iter().filter_map(|s| self.by_source.get(*s)).flat_map(|keys| keys.values().copied());
        let ahead = sources.iter().filter_map(|s| self.ahead.get(*s)).flat_map(|keys| keys.values().flatten());
        let mut out: Vec<i64> = read.chain(ahead.flat_map(|(from, to)| [*from, *to])).collect();
        out.sort_unstable();
        out.dedup();
        out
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
        for (source, keys) in &mut self.ahead {
            keys.retain(|key, _| self.by_source.get(source).is_some_and(|positions| positions.contains_key(key)));
        }
        self.ahead.retain(|_, keys| !keys.is_empty());
    }

    /// Takes over saved positions that this process has not set itself.
    pub fn hydrate(&mut self, mut saved: Self) {
        for (source, positions) in saved.by_source {
            let own = self.by_source.entry(source.clone()).or_default();
            for (key, at) in positions {
                let Entry::Vacant(place) = own.entry(key) else { continue };
                if let Some(parts) = saved.ahead.get_mut(&source).and_then(|keys| keys.remove(place.key())) {
                    self.ahead.entry(source.clone()).or_default().insert(place.key().clone(), parts);
                }
                place.insert(at);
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
    fn after_a_long_stop_the_newest_part_comes_first_and_the_rest_is_worked_off() {
        const OVERLAP: i64 = 40 * MINUTE_MS;
        let part = |from: i64, until: i64| Unread { from_ms: from, since_ms: from, until_ms: until };
        let mut p = SourcePositions::default();
        assert_eq!(p.plan("s", "a", NOW, OVERLAP).unread, [], "the first read has nothing to catch up with");
        let stopped = NOW - 3 * 24 * HOUR_MS;
        p.advance("s", "a", stopped);
        let plan = p.plan("s", "A/", NOW, OVERLAP);
        assert_eq!((plan.since_ms, plan.from_ms), (NOW - HOUR_MS - OVERLAP, NOW - HOUR_MS));
        assert_eq!(plan.unread, [part(stopped, NOW - HOUR_MS)]);

        // The newest part is done; a restart and an earlier version both know where to go on.
        p.cover("s", "a", plan.from_ms, NOW);
        assert_eq!((p.read_through("s", "a"), p.newest("s", "a")), (Some(stopped), Some(NOW)));
        assert_eq!(p.oldest(&["s"]), Some(stopped));
        assert_eq!(p.borders(&["s"]), [stopped, NOW - HOUR_MS, NOW]);
        let saved = fdai_http_runtime::serde_json::to_value(&p).expect("json");
        let mut p = SourcePositions::default();
        p.hydrate(fdai_http_runtime::serde_json::from_value(saved).expect("positions"));

        // A second stop before the first gap is closed leaves two gaps.
        let later = NOW + 10 * HOUR_MS;
        let plan = p.plan("s", "a", later, OVERLAP);
        assert_eq!(plan.unread, [part(stopped, NOW - HOUR_MS), part(NOW, later - HOUR_MS)]);
        p.cover("s", "a", plan.from_ms, later);
        p.cover("s", "a", stopped, stopped + HOUR_MS);
        assert_eq!(p.plan("s", "a", later, OVERLAP).unread[0], part(stopped + HOUR_MS, NOW - HOUR_MS));
        p.cover("s", "a", stopped + HOUR_MS, NOW - HOUR_MS);
        assert_eq!(p.read_through("s", "a"), Some(NOW));
        p.cover("s", "a", NOW, later - HOUR_MS);
        assert_eq!((p.read_through("s", "a"), p.borders(&["s"])), (Some(later), Vec::new()));
        let plan = p.plan("s", "a", later + 5 * MINUTE_MS, OVERLAP);
        assert_eq!((plan.since_ms, plan.unread.len()), (later - OVERLAP, 0));
    }

    #[test]
    fn a_gap_that_is_too_long_ends_with_its_first_part() {
        let mut p = SourcePositions::default();
        p.advance("s", "a", NOW - 9 * 24 * HOUR_MS);
        let plan = p.plan("s", "a", NOW, 0);
        assert!(plan.gap_too_long);
        let first = plan.unread[0];
        assert_eq!((first.from_ms, first.since_ms), (NOW - 9 * 24 * HOUR_MS, NOW - MAX_CATCH_UP_MS));
        p.cover("s", "a", plan.from_ms, NOW);
        p.cover("s", "a", first.from_ms, first.since_ms + HOUR_MS);
        assert!(!p.plan("s", "a", NOW, 0).gap_too_long);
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
