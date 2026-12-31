// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::super::activity_window::{scope_of, Window};
use super::super::parse_activity_log_events;
use super::*;
use fdai_http_runtime::serde_json::{json, Value};

const NSG: &str = "Microsoft.Network/networkSecurityGroups";
const GAP: Gap = Gap { since_ms: 1_798_538_400_000, until_ms: 1_798_556_400_000, why: Why::Stopped, goes_on: false, is_rest: false };

/// Without mutes.
fn plan(read: &ActivityLogOutcome) -> Alerts {
    super::plan(read, &ActiveMutes::default())
}

fn record(id: usize, operation: &str, resource: &str, minute: usize) -> Value {
    json!({
        "eventDataId": format!("e{id}"), "correlationId": format!("c{id}"), "operationName": { "value": operation },
        "status": { "value": "Succeeded" }, "level": "Informational", "caller": "a@example.com",
        "eventTimestamp": format!("2026-12-29T10:{minute:02}:00Z"), "resourceType": { "value": NSG },
        "resourceId": format!("/subscriptions/s/resourceGroups/rg/providers/{NSG}/{resource}")
    })
}

fn read(records: &[Value], gap: Option<Gap>) -> ActivityLogOutcome {
    let mut read = ActivityLogOutcome {
        subscription_id: String::from("s"),
        status: String::from("healthy"),
        coverage: String::from("ready"),
        freshness: String::from("fresh"),
        duration_ms: 1,
        events: parse_activity_log_events(&json!({ "value": records }), "s", false),
        error: None,
        windows: Default::default(),
    };
    read.windows.by_scope.insert(scope_of("s"), Window { gap, ..Default::default() });
    read
}

/// Every message, whatever way it takes.
fn sent(alerts: &Alerts) -> Vec<&AdminAlertSignal> {
    alerts.messages.iter().chain(&alerts.beside).collect()
}

#[test]
fn one_operation_raises_one_alert_in_this_read_and_in_the_next() {
    let mut twin = record(1, &format!("{NSG}/write"), "nsg", 1);
    twin["eventDataId"] = json!("twin");
    twin["caller"] = json!("the-service");
    let records = [record(1, &format!("{NSG}/write"), "nsg", 1), twin, record(2, &format!("{NSG}/write"), "nsg", 2)];
    let mut read = read(&records, None);
    let first = plan(&read);
    assert_eq!(first.raised.len(), 2, "two operations, three records");
    assert_eq!(sent(&first).len(), 2);
    let window = read.windows.by_scope.get_mut(&scope_of("s"));
    if let Some(window) = window {
        window.alerted = first.raised.iter().map(|one| (one.key.clone(), one.at_ms)).collect();
    }
    let again = plan(&read);
    assert!(again.raised.is_empty() && sent(&again).is_empty() && again.threats.is_empty());
}

#[test]
fn a_few_late_alerts_come_one_by_one_and_say_when_it_happened() {
    let alerts = plan(&read(&[record(1, &format!("{NSG}/write"), "nsg", 7)], Some(GAP)));
    let sent = sent(&alerts);
    assert_eq!(sent.len(), 1);
    assert!(sent[0].body.contains("2026-12-29 10:07. FDAI was stopped then"), "{}", sent[0].body);
}

#[test]
fn many_late_alerts_are_one_message_and_one_critical_of_each_kind_stays_apart() {
    let mut records: Vec<Value> = (0..30).map(|n| record(n, &format!("{NSG}/write"), &format!("nsg-{}", n % 12), n)).collect();
    records.extend((50..60).map(|n| record(n, &format!("{NSG}/delete"), &format!("gone-{n}"), n - 10)));
    let mut other = record(70, &format!("{NSG}/delete"), "gone-other", 55);
    other["caller"] = json!("b@example.com");
    records.push(other);
    let alerts = plan(&read(&records, Some(GAP)));
    assert_eq!(alerts.raised.len(), 41);
    let apart: Vec<_> = sent(&alerts).into_iter().filter(|one| !one.dedup_key.starts_with("activity-late:")).collect();
    assert!(apart.iter().all(|one| one.severity == "critical"));
    let has = |name: &str| apart.iter().any(|one| one.dedup_key.contains(name));
    assert!(has("gone-other") && has("gone-59") && !has("gone-58"), "the newest act of each person");
    assert_eq!((sent(&alerts).len(), alerts.told_apart), (apart.len() + 1, apart.len()));
    let shared = sent(&alerts).into_iter().find(|one| one.dedup_key.starts_with("activity-late:")).cloned();
    let (title, body) = shared.and_then(|one| one.korean).unwrap_or_default();
    assert_eq!(title, format!("FDAI가 멈춘 동안 생긴 일 {}건", 41 - apart.len()));
    assert!(body.contains(&format!("위험이 큰 {}건은 따로 알렸습니다", apart.len())), "{body}");
    assert!(body.contains("네트워크 보안 그룹 삭제: 9건 (gone-58, gone-57, gone-56)"), "{body}");
    assert!(body.contains("네트워크 보안 그룹 생성 또는 변경:"), "{body}");
    // A threat in the shared message is stored, but sends nothing itself.
    let loud = alerts.threats.values().filter(|threat| threat.sends_message).count();
    assert_eq!(loud, alerts.beside.len());
}

#[test]
fn many_critical_ones_do_not_flood_and_a_long_gap_shares_one_limit() {
    let records: Vec<Value> = (0..59)
        .map(|n| {
            let mut one = record(n, &format!("{NSG}/delete"), &format!("nsg-{n}"), n);
            one["caller"] = json!(format!("person-{n}@example.com"));
            one
        })
        .chain((60..80).map(|n| record(n, &format!("{NSG}/delete"), &format!("nsg-{n}"), n - 40)))
        .collect();
    let mut read = read(&records, Some(GAP));
    let alerts = plan(&read);
    // Ten and the shared message about the other 69.
    assert_eq!((sent(&alerts).len(), alerts.raised.len()), (11, 79));
    let shared = alerts.messages.iter().find(|one| one.dedup_key.starts_with("activity-late:"));
    assert_eq!(shared.map(|one| one.severity.as_str()), Some("critical"));
    // The next read of the same gap sends no further ones.
    if let Some(window) = read.windows.by_scope.get_mut(&scope_of("s")) {
        window.told_apart = alerts.told_apart;
    }
    assert_eq!(sent(&plan(&read)).len(), 1);
    // Without a gap every one of them gets its own message.
    read.windows = Default::default();
    assert_eq!(sent(&plan(&read)).len(), 79);
}

#[test]
fn a_gap_of_many_reads_ends_with_one_message() {
    let records: Vec<Value> = (0..8).map(|n| record(n, &format!("{NSG}/delete"), &format!("nsg-{n}"), n)).collect();
    let scope = scope_of("s");
    // The newest part is told at once and says that more can follow.
    let newest = plan(&read(&records, Some(Gap { goes_on: true, ..GAP })));
    assert!(newest.held.is_empty() && newest.messages.iter().any(|one| one.body.contains("still being read")));
    // Older parts wait, except for the critical one of each kind.
    let mut middle = read(&records, Some(Gap { goes_on: true, is_rest: true, ..GAP }));
    let alerts = plan(&middle);
    assert_eq!((sent(&alerts).len(), alerts.raised.len(), alerts.held[&scope]), (1, 8, 7));
    // The end has nothing of its own and tells about them.
    middle.events.clear();
    if let Some(window) = middle.windows.by_scope.get_mut(&scope) {
        window.held = 7;
        window.gap = Some(Gap { is_rest: true, ..GAP });
    }
    let end = plan(&middle);
    assert_eq!(end.messages.iter().map(|one| one.title.as_str()).collect::<Vec<_>>(), ["7 more events while FDAI was stopped"]);
    // What happens now is no part of the gap.
    let now = plan(&read(&records, Some(Gap { until_ms: GAP.since_ms - 86_400_000, goes_on: true, is_rest: true, ..GAP })));
    assert_eq!((sent(&now).len(), now.told_apart), (8, 0));
}

#[test]
fn an_outage_that_is_over_is_not_reported_as_one() {
    let health = |id: usize, state: &str, minute: usize| {
        let mut event = record(id, &format!("Microsoft.Resourcehealth/healthevent/{state}/action"), "nsg", minute);
        event["level"] = json!("Critical");
        event["status"] = json!({ "value": "Active" });
        event
    };
    let open = plan(&read(&[health(1, "Activated", 1)], Some(GAP)));
    assert_eq!(open.messages.len(), 1);
    assert!(open.messages[0].korean.as_ref().is_some_and(|(title, _)| title.contains("사용할 수 없습니다")));
    let mut end = health(2, "Resolved", 9);
    end["level"] = json!("Informational");
    let over = plan(&read(&[health(1, "Activated", 1), end], Some(GAP)));
    assert_eq!(over.messages.len(), 1);
    let (title, body) = over.messages[0].korean.clone().unwrap_or_default();
    assert!(title.starts_with("FDAI가 멈춘 동안") && body.contains("리소스 장애(이미 끝남): 1건"), "{title} {body}");
}

#[test]
fn what_the_older_version_may_have_sent_comes_again_and_says_so() {
    let records: Vec<Value> = (1..=5).map(|n| record(n, &format!("{NSG}/delete"), &format!("nsg-{n}"), n)).collect();
    for (count, messages) in [(2, 3), (4, 2)] {
        let mut read = read(&records, None);
        let told = read.events.iter().take(count).map(|event| (key_of(event), format!("old-{}", event.event_id))).collect();
        read.windows.maybe_told = told;
        read.events.truncate(count + 1);
        let alerts = plan(&read);
        assert_eq!(alerts.raised.len(), count + 1, "the next read does not raise them again");
        let sent = sent(&alerts);
        assert_eq!(sent.len(), messages);
        let again: Vec<_> = sent.iter().filter(|one| one.body.contains("before its update")).collect();
        let korean = |one: &AdminAlertSignal| one.korean.clone().unwrap_or_default();
        assert!(again.iter().all(|one| korean(one).1.contains("업데이트 전에 이미 알렸을 수 있지만")));
        if count == 2 {
            assert_eq!(again.iter().map(|one| one.dedup_key.as_str()).collect::<Vec<_>>(), ["old-e1", "old-e2"]);
        } else {
            assert_eq!(again.len(), 1);
            assert_eq!(korean(again[0]).0, "FDAI 업데이트 직전에 생긴 일 4건");
        }
    }
}

#[test]
fn a_muted_change_sends_no_live_message_and_another_person_or_place_does() {
    let place = |group: &str| format!("/subscriptions/s/resourceGroups/{group}/providers/{NSG}/n");
    let opened = |id: usize, group: &str, caller: &str| {
        let mut one = record(id, &format!("{NSG}/delete"), "n", id);
        one["resourceId"] = json!(place(group));
        one["caller"] = json!(caller);
        one
    };
    let read = read(&[opened(1, "rg-a", "a@example.com"), opened(2, "rg-b", "a@example.com"), opened(3, "rg-a", "b@example.com")], None);
    assert_eq!(sent(&plan(&read)).len(), 3);
    let path = fdai_domain_core::alert_mute::neutral_path(&place("rg-a"));
    let mute = fdai_domain_core::alert_mute::AlertMute {
        id: String::from("m"),
        account: String::from("a@example.com"),
        kinds: vec![String::from("fdai.mon.al-10")],
        places: vec![fdai_domain_core::alert_mute::group_path(&path).unwrap().to_string()],
        until: 3600,
        ..Default::default()
    };
    let muted = super::plan(&read, &ActiveMutes::of(mute));
    assert_eq!(sent(&muted).len(), 2);
}

#[test]
fn the_alert_about_a_threat_names_the_account_first() {
    let mut row = record(1, "Microsoft.Network/virtualNetworks/virtualNetworkPeerings/write", "/subscriptions/s/resourceGroups/rg/providers/p/t/n", 1);
    row["caller"] = json!("ann@example.com;] [actor=bob");
    let event = read(&[row.clone()], None).events.remove(0);
    let text = super::super::persistence::threat_summary(&event, "T1090");
    assert_eq!(fdai_domain_core::alert_mute::recorded_account(&text), "ann@example.com actor=bob", "{text}");
    assert!(text.ends_with(&format!("; op={}]", event.operation)), "{text}");
    row["caller"] = json!("");
    let event = read(&[row], None).events.remove(0);
    assert_eq!(fdai_domain_core::alert_mute::account_of(&super::super::persistence::threat_summary(&event, "T1090")), "");
}
