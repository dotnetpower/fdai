// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Whether the data of FDAI could be brought back, and whether anybody tried it.
//!
//! Azure makes backups of its own database servers. A database inside the installation has none, so only a
//! copy that a person stored elsewhere survives the loss of its volume. No restore was ever tried is said
//! openly, but it is no fault by itself.

use super::{at, since, span, text, Check, Facts, Item, Text, HOUR};
use fdai_domain_core::own_backup::{OwnBackup, Record, What};
use serde_json::json;

const ID: &str = "backup";
const DAY: u64 = 24 * HOUR;
/// Azure makes one complete backup a day.
const LATE: u64 = 2 * DAY;
/// Core reads every hour.
const READ_WITHIN: u64 = DAY;
const COPY_EVERY: u64 = 31 * DAY;
/// A trial that ends after a few days needs no copy.
const YOUNG: u64 = 7 * DAY;

#[derive(Default)]
pub(in super::super) struct Backup {
    /// A server of Azure Database for PostgreSQL.
    pub managed: bool,
    pub azure: Option<OwnBackup>,
    /// Since when the database server runs without a break.
    pub up_since: u64,
    /// When the database was made. Only readable inside the installation.
    pub made_at: Option<u64>,
    /// The copy that the last update left on the same volume.
    pub update_copy_at: Option<u64>,
    /// Newest first.
    pub records: Vec<Record>,
}

pub(super) fn backup(facts: &Facts) -> Check {
    let Some(b) = &facts.backup else { return super::no_database(ID, 'B') };
    let check = judged(b, facts);
    let drill = b.records.iter().find(|one| one.what == What::Drill);
    let check = match drill {
        Some(last) => check.fact("마지막 복원 훈련", "Last restore drill", json!({ "day": last.at })),
        None => check.fact("마지막 복원 훈련", "Last restore drill", text("기록 없음", "No record").json()),
    };
    if b.records.is_empty() { check } else { check.list("기록", "Records", b.records.iter().map(item).collect()) }
}

fn judged(b: &Backup, facts: &Facts) -> Check {
    let now = facts.now;
    let drill = b.records.iter().find(|one| one.what == What::Drill);
    if let Some(last) = drill.filter(|one| !one.ok) {
        let Text(ko, en) = since(now, last.at);
        return Check::found(ID, "B12", text(format!("{ko}에 한 복원 훈련이 실패했습니다"), format!("The restore drill {en} failed")))
            .step("원인을 고친 뒤 훈련을 다시 하고 결과를 기록하세요.", "Remove the cause, repeat the drill and record its result.");
    }
    if b.managed { managed(b, drill, now) } else { inside(b, facts) }
}

fn tried(drill: Option<&Record>, now: u64) -> Text {
    drill.map_or_else(
        || text("복원을 시험한 기록은 없습니다", "no restore was tried yet"),
        |last| {
            let Text(ko, en) = since(now, last.at);
            text(format!("{ko} 복원 훈련에 성공했습니다"), format!("a restore drill succeeded {en}"))
        },
    )
}

fn managed(b: &Backup, drill: Option<&Record>, now: u64) -> Check {
    let Some(azure) = b.azure.as_ref().filter(|a| now.saturating_sub(a.read_at) <= READ_WITHIN) else {
        return Check::unknown(ID, 'B', text("Azure에서 백업 상태를 아직 읽지 못했습니다", "The state of the backups was not read from Azure yet"))
            .step("핵심 제어 서비스가 한 시간마다 읽습니다. 하루가 지나도 그대로면 동작 로그를 확인하세요.", "The core control service reads it every hour. When this stays for a day, look at the operation log.");
    };
    if !azure.found {
        return Check::unknown(ID, 'B', text("FDAI의 데이터베이스 서버가 관제 범위의 구독에 없어 백업을 확인하지 못했습니다", "Not checked, because the database server of FDAI is in no monitored subscription"))
            .step("FDAI를 설치한 구독을 관제 범위에 추가하세요.", "Add the subscription where FDAI is installed to the monitoring scope.")
            .link("관제 범위 보기", "Open the monitoring scope", "/settings/scope");
    }
    let facts = |check: Check| {
        let check = check.fact("보관 기간", "Kept for", text(format!("{}일", azure.kept_days), format!("{} days", azure.kept_days)).json());
        let check = azure.earliest.into_iter().fold(check, |c, time| c.fact("되돌릴 수 있는 가장 이른 때", "Earliest time to go back to", at(time)));
        let check = azure.last.into_iter().fold(check, |c, time| c.fact("마지막 전체 백업", "Last complete backup", at(time)));
        let other = if azure.other_region { text("있음", "Yes") } else { text("없음", "No") };
        check.fact("다른 지역의 사본", "Copy in another region", other.json())
    };
    // A server that was stopped makes its next backup within a day after its start.
    let is_late = azure.last.is_none_or(|last| now.saturating_sub(last) > LATE) && now.saturating_sub(b.up_since) > LATE;
    if is_late {
        let reason = azure.last.map_or_else(
            || text("Azure에 데이터베이스의 백업이 없습니다", "Azure has no backup of the database"),
            |last| {
                let Text(ko, en) = since(now, last);
                text(format!("마지막 백업이 {ko}입니다"), format!("The last backup is from {en}"))
            },
        );
        return facts(Check::found(ID, "B11", reason))
            .step("Azure Portal에서 이 데이터베이스 서버의 '백업 및 복원'을 열어 상태를 확인하세요.", "Open 'Backup and restore' of this database server in the Azure portal and look at its state.");
    }
    let Some(earliest) = azure.earliest else {
        return Check::unknown(ID, 'B', text("첫 백업을 기다리고 있습니다", "The first backup is still to come"));
    };
    let (span, tried) = (span(now.saturating_sub(earliest)), tried(drill, now));
    facts(Check::ok(ID, 'B', text(
        format!("최근 {} 안의 어느 때로든 되돌릴 수 있습니다. {}", span.0, tried.0),
        format!("The data can go back to any time in the last {}, and {}", span.1, tried.1),
    )))
}

fn inside(b: &Backup, facts: &Facts) -> Check {
    let now = facts.now;
    let more = |check: Check| match b.update_copy_at {
        Some(time) => check.fact("업데이트 때 남긴 사본 (같은 디스크)", "Copy from the last update (same disk)", at(time)),
        None => check,
    };
    // The installer keeps a record of its database changes. Without it, this is a computer for development.
    if facts.migrations.as_ref().is_some_and(|m| m.no_record) {
        return more(Check::ok(ID, 'B', text("개발용 데이터베이스라 백업을 점검하지 않습니다", "Backups are not checked, because this database is for development")));
    }
    if let Some(copy) = b.records.iter().find(|one| one.ok).filter(|one| now.saturating_sub(one.at) <= COPY_EVERY) {
        let Text(ko, en) = since(now, copy.at);
        return more(Check::ok(ID, 'B', text(format!("마지막으로 기록한 백업: {ko}"), format!("Last recorded backup: {en}"))));
    }
    if b.made_at.is_some_and(|made| now.saturating_sub(made) < YOUNG) {
        return more(Check::ok(ID, 'B', text("설치한 지 일주일이 안 됐습니다. 자동 백업은 없습니다", "Installed less than a week ago. There is no automatic backup")));
    }
    let last = b.records.iter().find(|one| one.ok);
    more(Check::found(ID, "B13", last.map_or_else(
        || text("자동 백업이 없고, 따로 보관한 백업의 기록도 없습니다", "There is no automatic backup, and no backup stored elsewhere is recorded"),
        |one| {
            let Text(ko, en) = since(now, one.at);
            text(format!("자동 백업이 없고, 마지막으로 기록한 백업이 {ko}입니다"), format!("There is no automatic backup, and the last recorded one is from {en}"))
        },
    )))
    .step("설치 안내의 '데이터베이스 백업과 복원'에 있는 명령으로 백업을 만들어 설치 밖에 보관하세요.", "Make a backup with the command under 'Database backup and restore' of the installation guide, and store it outside the installation.")
    .step("보관한 뒤 아래에 기록하세요. 한 달 동안 정상으로 표시됩니다.", "Then record it below. The check stays green for a month.")
}

fn item(one: &Record) -> Item {
    let kind = match one.what {
        What::Drill => text("복원 훈련", "Restore drill"),
        What::Copy => text("백업 보관", "Backup stored"),
    };
    let mut parts = Vec::new();
    if let Some(minutes) = one.minutes {
        let took = span(u64::from(minutes) * 60);
        parts.push(text(format!("{} 걸림", took.0), format!("took {}", took.1)));
    }
    if !one.by_name.is_empty() {
        parts.push(text(&one.by_name, &one.by_name));
    }
    let join = |pick: fn(&Text) -> &str| parts.iter().map(pick).collect::<Vec<_>>().join(" · ");
    Item {
        name: kind,
        sub: text(join(|t| &t.0), join(|t| &t.1)),
        badge: Some(if one.ok { (text("성공", "Succeeded"), "live") } else { (text("실패", "Failed"), "sec") }),
        day: Some(one.at),
        ..Item::default()
    }
}

#[cfg(test)]
#[path = "self_health_backup_tests.rs"]
mod tests;
