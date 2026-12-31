// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use fdai_domain_core::own_backup::{Record, What};
use std::collections::HashSet;

const NOW: u64 = 1_800_000_000;

fn copy_from(at: u64) -> Record {
    Record { what: What::Copy, at, ok: true, minutes: None, by_name: String::new() }
}

fn healthy() -> Facts {
    let service = |id: &str| Service { id: id.into(), name: text("이름", id), expected: true, answers: true, latency_ms: Some(4), starts: 0 };
    Facts {
        now: NOW,
        version: "0.7.5".into(),
        services: vec![service("fdai-core-control-plane"), service("fdai-operator-service")],
        database: Some(Database { answer_ms: 3, size: 2 * GB, connections: 20, max_connections: 200, ..Database::default() }),
        scopes: Some((0..60).map(|n| Scope { name: format!("sub {n}"), read_at: Some(NOW - 60) }).collect()),
        scope_interval: 300,
        jobs: Some(vec![Job { id: "metrics".into(), interval: 300, last_run: Some(NOW - 100), failed: false }]),
        permissions: Some((Vec::new(), false)),
        monitoring: Some(Monitoring { total: 60, ..Monitoring::default() }),
        ai: Some(AiUse { configured: true, last_use: Some(NOW - 60), calls: 5, failures: 0 }),
        alerts: Some(Alerts::default()),
        outside: Some((Vec::new(), 12)),
        migrations: Some(Migrations { expected: 172, ..Migrations::default() }),
        work: Some(Work::default()),
        errors: Some(Vec::new()),
        backup: Some(Backup { records: vec![copy_from(NOW - 86_400)], ..Backup::default() }),
    }
}

fn check(facts: &Facts, id: &str) -> Check {
    assess(facts).into_iter().find(|c| c.id == id).expect("a known check")
}

fn cause(facts: &Facts, id: &str) -> &'static str {
    check(facts, id).cause.unwrap_or("none")
}

#[test]
fn a_healthy_installation_has_the_code_ok() {
    let facts = healthy();
    let checks = assess(&facts);
    assert_eq!(checks.len(), 13);
    for c in &checks {
        assert_eq!(c.state, State::Ok, "{}: {}", c.id, c.reason.1);
    }
    assert!(code_of(&facts, &checks).text().starts_with("H1-0.7.5-0-OK-"));
    assert_eq!(report(&facts)["state"], "ok");
}

#[test]
fn without_the_database_only_that_is_a_problem_and_nothing_counts_as_healthy_by_mistake() {
    let facts = Facts {
        database: None, scopes: None, jobs: None, permissions: None, monitoring: None, ai: None, alerts: None,
        migrations: None, work: None, errors: None, backup: None, ..healthy()
    };
    let checks = assess(&facts);
    assert_eq!(checks[0].cause, Some("D21"));
    assert_eq!(checks.iter().filter(|c| c.state == State::Unknown).count(), 10);
    let answer = report(&facts);
    assert_eq!(answer["state"], "problem");
    assert!(answer["code"]["text"].as_str().is_some_and(|t| t.contains("-2-D21") && t.contains("U10")), "{}", answer["code"]["text"]);
}

#[test]
fn unread_facts_alone_are_not_shown_as_healthy() {
    assert_eq!(report(&Facts { monitoring: None, ..healthy() })["state"], "unknown");
}

#[test]
fn services_tell_silent_restarting_and_slow_apart() {
    let mut facts = healthy();
    facts.services[1].latency_ms = Some(3_000);
    assert_eq!(cause(&facts, "services"), "S12");
    facts.services[1].starts = 3;
    assert_eq!(cause(&facts, "services"), "S11");
    facts.services[1].answers = false;
    assert_eq!(cause(&facts, "services"), "S22");
    facts.services[1].expected = false;
    facts.services[1].starts = 0;
    assert_eq!(cause(&facts, "services"), "none", "a service that is not installed is no problem");
    facts.services[0].answers = false;
    assert_eq!(cause(&facts, "services"), "S21");
}

#[test]
fn the_largest_data_is_named_in_words() {
    let mut facts = healthy();
    facts.database.as_mut().expect("set above").tables = vec![("azure_telemetry_series".into(), GB), ("new_table".into(), GB)];
    let checks = report(&facts)["checks"].clone();
    let database = checks.as_array().expect("a list").iter().find(|c| c["id"] == "database").expect("always checked").clone();
    assert_eq!(database["items"][0]["name"]["ko"], "Azure 지표");
    assert_eq!(database["items"][1]["name"]["en"], "Other data (new_table)");
}

#[test]
fn the_database_tells_what_is_wrong() {
    let with = |change: fn(&mut Database)| {
        let mut facts = healthy();
        change(facts.database.as_mut().expect("set above"));
        cause(&facts, "database")
    };
    assert_eq!(with(|db| db.answer_ms = 1_500), "D11");
    assert_eq!(with(|db| db.connections = 150), "D12");
    assert_eq!(with(|db| db.connections = 180), "D22");
    assert_eq!(with(|db| db.waiting_for_lock = 1), "D14");
    assert_eq!(with(|db| db.longest_query_secs = 400), "D14");
    assert_eq!(with(|db| db.read_only = true), "D23");
    assert_eq!(with(|db| db.sizes = vec![(NOW - 86_400, GB / 2), (NOW, 2 * GB)]), "D13");
    assert_eq!(with(|db| db.sizes = vec![(NOW - 86_400, 2 * GB - MB), (NOW, 2 * GB)]), "none");
}

#[test]
fn collection_names_the_late_subscriptions() {
    let mut facts = healthy();
    let scopes = facts.scopes.as_mut().expect("set above");
    scopes[0].read_at = None;
    assert_eq!(cause(&facts, "collection"), "C12");
    facts.scopes.as_mut().expect("set above")[1].read_at = Some(NOW - 7_200);
    let found = check(&facts, "collection");
    assert_eq!(found.cause, Some("C11"));
    assert_eq!(found.items.iter().map(|i| i.name.1.as_str()).collect::<Vec<_>>(), ["sub 0", "sub 1"]);
    for scope in facts.scopes.as_mut().expect("set above") {
        scope.read_at = None;
    }
    assert_eq!(cause(&facts, "collection"), "C21");
    facts.scopes = Some(Vec::new());
    for id in ["collection", "permissions"] {
        assert_eq!(check(&facts, id).state, State::Unknown, "{id}: nothing was read yet");
    }
}

#[test]
fn the_other_checks_find_their_cause() {
    let mut facts = healthy();
    facts.jobs = Some(vec![
        Job { id: "metrics".into(), interval: 300, last_run: Some(NOW - 9_000), failed: false },
        Job { id: "cost".into(), interval: 86_400, last_run: Some(NOW - 9_000), failed: false },
    ]);
    facts.permissions = Some((vec![text("지표", "Metrics")], false));
    facts.monitoring = Some(Monitoring { total: 60, without_data: 10, causes: Vec::new() });
    facts.ai = Some(AiUse { configured: true, failures: 2, ..AiUse::default() });
    facts.alerts = Some(Alerts { channels: vec![Channel { kind: "teams".into(), stopped: true, since: Some(NOW), reason: "404".into() }], sent: 0, failed: 1 });
    facts.outside = Some((vec![(text("가", "a"), "h".into(), text("나", "b"))], 12));
    facts.migrations = Some(Migrations { expected: 172, missing: vec!["0172".into()], ..Migrations::default() });
    facts.work = Some(Work { waiting: 0, set_aside: 1 });
    facts.errors = Some(vec![ErrorKind { times: 3, last: NOW, ..ErrorKind::default() }]);
    for (id, expected) in [
        ("jobs", "J11"), ("permissions", "P11"), ("monitoring", "M11"), ("ai", "A11"), ("alerts", "N21"),
        ("outside", "X11"), ("version", "V11"), ("events", "E12"), ("errors", "R11"),
    ] {
        assert_eq!(cause(&facts, id), expected, "{id}");
    }
    let code = code_of(&facts, &assess(&facts)).text();
    assert_eq!(HealthCode::parse(&code).map(|c| (c.level, c.more)), Some((2, 3)), "{code}");
}

#[test]
fn only_errors_that_still_come_ask_for_action() {
    use super::Course::{Ongoing, OnlyAroundRestart, Over};
    let kind = |ago: u64, hours, around_restart, started_ago: u64| ErrorKind {
        times: 10, last: NOW - ago, hours, around_restart, started: NOW - started_ago, ..ErrorKind::default()
    };
    for (what, found, expected) in [
        ("minutes ago", kind(300, 1, 0, 90_000), Ongoing),
        ("comes back every few hours", kind(4 * 3_600, 4, 0, 90_000), Ongoing),
        ("one bad moment", kind(4 * 3_600, 1, 0, 90_000), Over),
        ("gone with the new build", kind(1_800, 9, 0, 1_200), Over),
        ("the new build is too young to tell", kind(400, 9, 0, 300), Ongoing),
        ("a swap", kind(300, 1, 10, 300), OnlyAroundRestart),
    ] {
        assert_eq!(found.course(NOW), expected, "{what}");
        let facts = Facts { errors: Some(vec![found]), ..healthy() };
        let answer = check(&facts, "errors");
        assert_eq!(answer.cause, (expected == Ongoing).then_some("R11"), "{what}");
        assert_eq!(answer.items.len(), 1, "{what}: what is over stays visible");
    }
    let crash = ErrorKind { crash: true, ..kind(80_000, 1, 10, 90_000) };
    assert_eq!(cause(&Facts { errors: Some(vec![crash]), ..healthy() }, "errors"), "R12");
}

#[test]
fn a_database_without_a_record_of_changes_says_why() {
    let facts = Facts { migrations: Some(Migrations { no_record: true, ..Migrations::default() }), ..healthy() };
    let found = check(&facts, "version");
    assert_eq!((found.state, found.cause), (State::Unknown, None));
    assert!(found.reason.0.contains("변경 기록이 없습니다"), "{}", found.reason.0);
}

#[test]
fn every_check_belongs_to_an_area_with_a_name() {
    let ids: HashSet<&str> = assess(&healthy()).iter().map(|c| c.id).collect();
    assert_eq!(ids.len(), 13);
    for c in report(&healthy())["checks"].as_array().expect("a list") {
        assert!(c["name"]["ko"].as_str().is_some_and(|n| !n.is_empty()), "{c}");
    }
}

#[test]
fn a_build_without_a_version_is_not_shown_as_a_version() {
    use super::super::part14_self_health::stated_version;
    for raw in ["", " ", "0.0.0", "0.0.0-ci", "v0.0.0+dev"] {
        assert_eq!(stated_version(raw), "", "{raw}");
        assert!(code_of(&Facts { version: stated_version(raw), ..healthy() }, &[]).text().starts_with("H1-0-"), "{raw}");
    }
    assert_eq!(stated_version("v0.7.13"), "0.7.13");
}

/// The updater finds the code in the log of the container by this text and these characters.
#[test]
fn the_updater_can_read_the_logged_code() {
    let updater = include_str!("../../../../scripts/deployment/azure/lib/az-common.sh");
    assert!(updater.contains("grep -oE 'FDAI_STATUS_CODE=H1-[0-9A-Z.+-]{5,110}'"));
    let mut facts = healthy();
    facts.monitoring = None;
    let code = code_of(&facts, &assess(&facts)).text();
    assert!(code.contains("U1"), "a check without a signed-in person is unchecked, not failed: {code}");
    for code in [code, HealthCode::new("10.20.300", &["N21"; 40], 12).text(), HealthCode::new("", &[], 0).text()] {
        let rest = code.strip_prefix("H1-").expect("format");
        assert!((5..=110).contains(&rest.len()), "{code}");
        assert!(rest.bytes().all(|b| b.is_ascii_digit() || b.is_ascii_uppercase() || b".+-".contains(&b)), "{code}");
    }
}
