// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The backups of the database of FDAI itself, and what people recorded about restoring them.
//!
//! Core writes what Azure answered, and the Console judges it. A backup alone proves no recovery, so the
//! records of people say when a restore was really tried.

use serde::{Deserialize, Serialize};

/// What Azure said last about the database server of FDAI.
pub const OWN_BACKUP_KEY: &str = "runtime:own-backup:v1";
/// Restores that people tried and copies that they stored elsewhere.
pub const RESTORE_RECORDS_KEY: &str = "settings:restore-records:v1";
/// The newest records that are kept.
pub const RECORDS_KEPT: usize = 24;
const DAY: u64 = 86_400;
const MAX_MINUTES: u32 = 14 * 24 * 60;

/// All times are seconds of Unix time.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OwnBackup {
    pub read_at: u64,
    /// `false` when no monitored subscription holds the server.
    pub found: bool,
    pub server: String,
    /// The database can go back to any time since then.
    pub earliest: Option<u64>,
    /// The newest complete backup.
    pub last: Option<u64>,
    pub kept_days: u64,
    /// Azure keeps a second copy in the paired region.
    pub other_region: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    /// A backup was restored beside the used database and compared.
    Drill,
    /// A backup was stored outside the installation.
    Copy,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub what: What,
    pub at: u64,
    pub ok: bool,
    /// How long the restore took until the data was usable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minutes: Option<u32>,
    #[serde(default)]
    pub by_name: String,
}

impl Record {
    /// The error names what is wrong with it.
    pub fn check(&self, now: u64) -> Result<(), &'static str> {
        if self.at > now + DAY || self.at + 10 * 366 * DAY < now {
            return Err("invalid_time");
        }
        if self.minutes.is_some_and(|n| n == 0 || n > MAX_MINUTES) {
            return Err("invalid_duration");
        }
        Ok(())
    }
}

/// Adds a record. The newest event comes first, and the oldest ones are dropped.
#[must_use]
pub fn with(mut records: Vec<Record>, new: Record) -> Vec<Record> {
    records.insert(0, new);
    records.sort_by_key(|one| std::cmp::Reverse(one.at));
    records.truncate(RECORDS_KEPT);
    records
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000;

    fn record(at: u64) -> Record {
        Record { what: What::Drill, at, ok: true, minutes: Some(25), by_name: String::new() }
    }

    #[test]
    fn a_record_needs_a_possible_time_and_duration() {
        assert_eq!(record(NOW).check(NOW), Ok(()));
        assert_eq!(record(NOW + 2 * DAY).check(NOW), Err("invalid_time"));
        assert_eq!(record(0).check(NOW), Err("invalid_time"));
        assert_eq!(Record { minutes: Some(0), ..record(NOW) }.check(NOW), Err("invalid_duration"));
    }

    #[test]
    fn the_newest_event_comes_first_also_when_it_was_recorded_late() {
        let records = with(with(Vec::new(), record(NOW)), record(NOW - DAY));
        assert_eq!(records.iter().map(|one| one.at).collect::<Vec<_>>(), [NOW, NOW - DAY]);
        let many = (0..40).fold(Vec::new(), |all, n| with(all, record(NOW - n * DAY)));
        assert_eq!((many.len(), many[0].at), (RECORDS_KEPT, NOW));
    }
}
