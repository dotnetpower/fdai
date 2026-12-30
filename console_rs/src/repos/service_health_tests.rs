// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;

const NOW: &str = "2026-12-25T04:00:00Z";
const RECENT: &str = "2026-12-25T03:50:00Z";

fn now() -> i64 {
    parse_utc_iso_epoch_secs(NOW).unwrap()
}

fn row(key: &str, value: &Value) -> Vec<Option<String>> {
    vec![Some(key.to_string()), Some(value.to_string())]
}

fn record(event_type: &str, status: &str) -> Value {
    json!({ "event_type": event_type, "status": status, "last_seen_at": RECENT })
}

fn state_row(events: Value, read_at: Option<&str>, gap: bool) -> Vec<Option<String>> {
    row(
        "observation-campaign:service-health:scope-aaaa",
        &json!({
            "events": events,
            "last_complete_read_at": read_at,
            "source_gap": gap.then(|| json!({ "reason": "read_failed" })),
        }),
    )
}

fn derive(states: &[Vec<Option<String>>]) -> ServiceHealthSnapshot {
    derive_service_health(states, &[], &[], &[], now())
}

#[test]
fn only_a_recent_complete_read_reports_no_active_events() {
    let measured = derive(&[state_row(json!({}), Some(RECENT), false)]);
    assert_eq!(measured.state, ServiceHealthReadState::Measured);
    assert!(measured.message(true).starts_with("No active"));

    let stale = derive(&[state_row(json!({}), Some("2026-12-25T03:00:00Z"), false)]);
    let gap = derive(&[state_row(json!({}), Some(RECENT), true)]);
    let absent = derive(&[]);
    let never_complete = derive(&[state_row(json!({}), None, false)]);
    let unreadable = derive(&[vec![Some(String::from("k")), Some(String::from("{"))]]);
    let source = derive_service_health(
        &[state_row(json!({}), Some(RECENT), false)],
        &[row(SOURCE_KEY, &json!({ "status": "partial_degraded" }))],
        &[],
        &[],
        now(),
    );
    for (snapshot, expected) in [
        (&stale, ServiceHealthReadState::Stale),
        (&gap, ServiceHealthReadState::Degraded),
        (&absent, ServiceHealthReadState::NotMeasured),
        (&never_complete, ServiceHealthReadState::NotMeasured),
        (&unreadable, ServiceHealthReadState::Degraded),
        (&source, ServiceHealthReadState::Degraded),
    ] {
        assert_eq!(snapshot.state, expected, "{}", snapshot.reason);
        for english in [true, false] {
            let section = snapshot.chat_section(english);
            assert!(!section.contains("No active"), "{section}");
            assert!(!section.contains("이벤트가 없습니다"), "{section}");
        }
    }
}

#[test]
fn a_second_scope_with_an_old_read_makes_the_whole_view_stale() {
    let snapshot = derive(&[
        state_row(json!({}), Some(RECENT), false),
        state_row(json!({}), Some("2026-12-25T01:00:00Z"), false),
    ]);
    assert_eq!(snapshot.state, ServiceHealthReadState::Stale);
    assert_eq!(snapshot.last_complete_read_at.as_deref(), Some("2026-12-25T01:00:00Z"));
}

#[test]
fn a_scope_that_core_stopped_reading_does_not_hold_the_view_back() {
    let old = state_row(
        json!({ "OLD-1": record("ServiceIssue", "active") }),
        Some("2026-12-20T00:00:00Z"),
        false,
    );
    let snapshot = derive(&[state_row(json!({}), Some(RECENT), false), old.clone()]);
    assert_eq!(snapshot.state, ServiceHealthReadState::Measured);
    assert_eq!(snapshot.active_count, 0);

    // With no newer scope the same row is simply out of date.
    let alone = derive(&[old]);
    assert_eq!(alone.state, ServiceHealthReadState::Stale);
    assert_eq!(alone.active_count, 1);
}

#[test]
fn active_events_are_listed_once_with_security_and_service_issues_first() {
    let events = json!({
        "BILL-1": record("Billing", "active"),
        "MAINT-1": record("PlannedMaintenance", "active"),
        "SEC-1": record("securityadvisory", "active"),
        "ISSUE-1": record("ServiceIssue", "active"),
        "DONE-1": record("ServiceIssue", "resolved"),
    });
    let ontology = [row(
        "service-health:scope-aaaa:0123",
        &json!({
            "event_id": "SEC-1",
            "name": "Sample advisory",
            "last_update_time": "2026-12-25T03:59:00Z",
            "status": "Resolved",
        }),
    )];
    let scope = state_row(events, Some(RECENT), false);
    let snapshot = derive_service_health(&[scope.clone(), scope], &[], &ontology, &[], now());
    let ids: Vec<&str> = snapshot.events.iter().map(|e| e.event_id.as_str()).collect();
    assert_eq!(ids, ["SEC-1", "ISSUE-1", "MAINT-1", "BILL-1"]);
    assert_eq!(snapshot.active_count, 4);
    assert_eq!(snapshot.events[0].title, "Sample advisory");
    assert_eq!(snapshot.events[1].title, "");
    let listed = serde_json::to_string(&snapshot.events).unwrap();
    assert!(!listed.contains("service-health:"), "{listed}");
}

#[test]
fn an_event_names_every_subscription_and_the_resources_of_its_alert() {
    let state = |scope: &str| {
        row(
            &format!("observation-campaign:service-health:{scope}"),
            &json!({ "events": { "ISSUE-1": record("ServiceIssue", "active"), "ISSUE-2": record("ServiceIssue", "active") },
                     "last_complete_read_at": RECENT }),
        )
    };
    let alert = row(
        "runtime:operational-alert:a1",
        &json!({
            "vector": "Azure Service Health ServiceIssue: Example",
            "observation": "Active event\nSubscriptions: Example production, Example test\nResources: Azure named none",
            "affected": { "event_id": "ISSUE-1", "resource_state": "none" },
        }),
    );
    let snapshot = derive_service_health(&[state("scope-aaaa"), state("scope-bbbb")], &[], &[], &[alert], now());
    let event = &snapshot.events[0];
    assert_eq!(event.subscriptions.iter().collect::<Vec<_>>(), ["scope-aaaa", "scope-bbbb"]);
    assert_eq!(event.affected["resource_state"], "none");
    let ko = snapshot.chat_section(false);
    for expected in [
        "  - 영향받는 구독: Example production, Example test",
        "  - 영향받는 리소스: Azure가 리소스를 알려 주지 않았습니다",
        "  - 영향받는 구독: 2개",
    ] {
        assert!(ko.contains(expected), "{expected} in {ko}");
    }
    assert!(snapshot.chat_section(true).contains("  - Affected resources: Azure named none"));
}

#[test]
fn provider_event_types_have_labels_regardless_of_case() {
    for (raw, en, ko) in [
        ("ServiceIssue", "Service issue", "서비스 문제"),
        ("PLANNEDMAINTENANCE", "Planned maintenance", "계획된 유지 관리"),
        ("healthAdvisory", "Health advisory", "상태 공지"),
        ("SecurityAdvisory", "Security advisory", "보안 공지"),
        ("billing", "Billing", "청구"),
        ("SomethingNew", "Unclassified", "미분류"),
    ] {
        assert_eq!(service_health_type_label(raw), (en, ko));
    }
}

#[test]
fn a_hostile_title_cannot_open_markup_or_a_new_evidence_line() {
    let ontology = [row(
        "service-health:scope-aaaa:0123",
        &json!({
            "event_id": "SEC-1",
            "name": "<img src=x onerror=alert(1)>\n### [click](javascript:alert(1)) `x` | y",
        }),
    )];
    let states = [state_row(
        json!({ "SEC-1": record("SecurityAdvisory", "active") }),
        Some(RECENT),
        false,
    )];
    let snapshot = derive_service_health(&states, &[], &ontology, &[], now());
    let section = snapshot.chat_section(true);
    let line = section.lines().find(|l| l.contains("ID SEC-1")).unwrap();
    assert!(line.starts_with("- Security advisory: img src=x"), "{line}");
    assert!(!line.contains(['<', '>', '[', ']', '`', '|', '#']), "{line}");
    assert_eq!(section.matches("###").count(), 1);
}
