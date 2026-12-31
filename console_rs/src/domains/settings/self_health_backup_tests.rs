// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::super::{Migrations, State};
use super::*;

const NOW: u64 = 1_800_000_000;

fn facts(backup: Backup) -> Facts {
    Facts { now: NOW, backup: Some(backup), migrations: Some(Migrations::default()), ..Facts::default() }
}

fn azure() -> OwnBackup {
    OwnBackup { read_at: NOW - HOUR, found: true, server: "s".into(), earliest: Some(NOW - 7 * DAY), last: Some(NOW - 5 * HOUR), kept_days: 7, other_region: false }
}

fn managed_with(azure: Option<OwnBackup>, records: Vec<Record>) -> Check {
    backup(&facts(Backup { managed: true, azure, up_since: NOW - 30 * DAY, records, ..Backup::default() }))
}

fn record(what: What, days: u64, ok: bool) -> Record {
    Record { what, at: NOW - days * DAY, ok, minutes: Some(90), by_name: "Lee".into() }
}

#[test]
fn azure_backups_are_fine_but_an_untried_restore_is_said() {
    let check = managed_with(Some(azure()), Vec::new());
    assert_eq!(check.state, State::Ok);
    assert_eq!(check.reason.0, "최근 7일 안의 어느 때로든 되돌릴 수 있습니다. 복원을 시험한 기록은 없습니다");
    let check = managed_with(Some(azure()), vec![record(What::Copy, 1, true), record(What::Drill, 40, true)]);
    assert_eq!((check.state, check.items.len()), (State::Ok, 2));
    assert!(check.reason.1.ends_with("a restore drill succeeded 40 days ago"), "{}", check.reason.1);
}

#[test]
fn a_missing_daily_backup_is_told_unless_the_server_was_stopped() {
    let old = OwnBackup { last: Some(NOW - 3 * DAY), ..azure() };
    assert_eq!(managed_with(Some(old.clone()), Vec::new()).cause, Some("B11"));
    assert_eq!(managed_with(Some(OwnBackup { last: None, ..azure() }), Vec::new()).cause, Some("B11"));
    let started = facts(Backup { managed: true, azure: Some(old), up_since: NOW - 5 * HOUR, ..Backup::default() });
    assert_eq!(backup(&started).state, State::Ok);
}

#[test]
fn what_azure_did_not_answer_is_unknown() {
    for azure in [None, Some(OwnBackup { read_at: NOW - 2 * DAY, ..azure() }), Some(OwnBackup { read_at: NOW, ..OwnBackup::default() })] {
        assert_eq!(managed_with(azure, Vec::new()).state, State::Unknown);
    }
}

#[test]
fn a_failed_drill_stays_until_a_later_one_succeeds() {
    let failed = record(What::Drill, 9, false);
    assert_eq!(managed_with(Some(azure()), vec![failed.clone()]).cause, Some("B12"));
    assert_eq!(managed_with(None, vec![failed.clone()]).cause, Some("B12"));
    assert_eq!(managed_with(Some(azure()), vec![record(What::Drill, 2, true), failed]).state, State::Ok);
}

#[test]
fn a_database_inside_the_installation_needs_a_copy_every_month() {
    let inside = |records: Vec<Record>, age: u64| {
        backup(&facts(Backup { made_at: Some(NOW - age * DAY), update_copy_at: Some(NOW - DAY), records, ..Backup::default() }))
    };
    assert_eq!(inside(Vec::new(), 3).state, State::Ok, "a trial of a few days");
    assert_eq!(inside(Vec::new(), 60).cause, Some("B13"), "the copy on the same volume is lost with it");
    assert_eq!(inside(vec![record(What::Copy, 40, true)], 60).cause, Some("B13"));
    assert_eq!(inside(vec![record(What::Copy, 20, true)], 60).state, State::Ok);
    assert_eq!(inside(vec![record(What::Copy, 1, false), record(What::Copy, 20, true)], 60).state, State::Ok);
    let mut own = facts(Backup { made_at: Some(1), ..Backup::default() });
    own.migrations = Some(Migrations { no_record: true, ..Migrations::default() });
    assert_eq!(backup(&own).state, State::Ok, "a computer for development");
    own.backup = None;
    assert_eq!(backup(&own).state, State::Unknown);
}
