// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;

const SUB: &str = "00000000-0000-0000-0000-00000000000a";
const OTHER_SUB: &str = "00000000-0000-0000-0000-00000000000b";
const NOW: &str = "2026-12-25T10:00:00Z";

fn event(tracking_id: &str, event_type: &str, level: Option<&str>) -> ObservedServiceHealthEvent {
    ObservedServiceHealthEvent {
        tracking_id: tracking_id.to_string(),
        event_type: event_type.to_string(),
        status: EventStatus::Active,
        title: String::from("Example   provider title"),
        event_level: level.map(str::to_string),
        impact_start_time: Some(String::from("2026-12-25T09:00:00.1234567Z")),
        last_update_time: None,
        services: Vec::new(),
        regions: Vec::new(),
        region_count: 0,
    }
}

fn read(events: Vec<ObservedServiceHealthEvent>, gap: Option<&'static str>) -> ServiceHealthRead {
    ServiceHealthRead {
        subscription_id: String::from(SUB),
        events,
        gap,
        unparsed_events: 0,
    }
}

fn signals(read: &ServiceHealthRead) -> Vec<ReportSignal> {
    service_health_report_signals(read, NOW)
}

fn only(mut found: Vec<ReportSignal>) -> ReportSignal {
    assert_eq!(found.len(), 1, "{found:?}");
    found.remove(0)
}

#[test]
fn only_the_exact_value_one_opts_in() {
    assert!(signals_enabled(Some("1")));
    assert!(signals_enabled(Some(" 1 ")));
    for off in [None, Some(""), Some("0"), Some("true"), Some("on")] {
        assert!(!signals_enabled(off), "{off:?}");
    }
}

#[test]
fn each_reviewed_type_maps_to_its_category_and_rule() {
    for (provider, kind, category) in [
        ("ServiceIssue", "service_issue", ReportCategory::Workload),
        ("PlannedMaintenance", "planned_maintenance", ReportCategory::Workload),
        ("HealthAdvisory", "health_advisory", ReportCategory::Workload),
        ("SecurityAdvisory", "security_advisory", ReportCategory::Security),
    ] {
        let signal = only(signals(&read(vec![event("AAAA-111", provider, None)], None)));
        assert_eq!(signal.kind, SignalKind::ServiceHealth);
        assert_eq!(signal.category, category, "{provider}");
        assert_eq!(signal.metadata["rule_id"], format!("service-health.{kind}"));
        assert!(signal.signal_id.starts_with(&format!("service-health:{kind}:")));
        assert_eq!(
            signal.title,
            format!("[Azure Service Health] {kind}: Example provider title")
        );
        assert!(!signal.detail.contains("provider"));
        assert_eq!(signal.metadata["execution_authority"], "false");
        assert_eq!(signal.metadata["collection_complete"], "true");
    }
}

#[test]
fn severity_follows_the_level_with_defaults_and_floors() {
    for (provider, level, expected) in [
        ("ServiceIssue", Some("Critical"), "critical"),
        ("ServiceIssue", Some("Informational"), "medium"),
        ("ServiceIssue", None, "high"),
        ("SecurityAdvisory", Some("Informational"), "medium"),
        ("SecurityAdvisory", Some("unheard-of"), "high"),
        ("HealthAdvisory", None, "medium"),
        ("HealthAdvisory", Some("Error"), "high"),
        ("PlannedMaintenance", None, "low"),
        ("PlannedMaintenance", Some("Warning"), "medium"),
    ] {
        let signal = only(signals(&read(vec![event("AAAA-111", provider, level)], None)));
        assert_eq!(signal.severity, expected, "{provider} {level:?}");
    }
}

#[test]
fn an_active_event_is_reaffirmed_once_per_utc_day() {
    let found = read(vec![event("AAAA-111", "ServiceIssue", None)], None);
    let id = |at: &str| only(service_health_report_signals(&found, at)).signal_id;
    assert_eq!(id("2026-12-25T10:00:00Z"), id("2026-12-25T23:59:59Z"));
    assert_ne!(id("2026-12-25T23:59:59Z"), id("2026-12-26T00:00:00Z"));
}

#[test]
fn two_scopes_never_share_a_signal_id() {
    for found in [
        read(vec![event("AAAA-111", "ServiceIssue", None)], None),
        read(Vec::new(), Some("read_failed")),
    ] {
        let mut other = found.clone();
        other.subscription_id = String::from(OTHER_SUB);
        let (first, second) = (only(signals(&found)), only(signals(&other)));
        assert_ne!(first.signal_id, second.signal_id);
        assert_ne!(first.resource_ref, second.resource_ref);
        assert!(first.resource_ref.starts_with("scope-"));
    }
}

#[test]
fn resolved_and_not_yet_started_events_are_not_active() {
    let mut resolved = event("AAAA-111", "ServiceIssue", None);
    resolved.status = EventStatus::Resolved;
    let mut scheduled = event("BBBB-222", "PlannedMaintenance", None);
    scheduled.impact_start_time = Some(String::from("2026-12-28T00:00:00Z"));
    assert!(signals(&read(vec![resolved.clone(), scheduled], None)).is_empty());

    let gap = only(signals(&read(vec![resolved], Some("read_truncated"))));
    assert_eq!(gap.metadata["rule_id"], "service-health.source_gap");
}

#[test]
fn a_gap_without_events_is_one_signal_per_reason_and_day() {
    let found = read(Vec::new(), Some("read_failed"));
    let gap = only(signals(&found));
    assert!(gap.signal_id.starts_with("service-health:source_gap:"));
    assert_eq!(gap.severity, "medium");
    assert_eq!(gap.metadata["collection_complete"], "false");
    assert_eq!(gap.metadata["collection_limitation"], "read_failed");
    let later = only(service_health_report_signals(&found, "2026-12-25T11:00:00Z"));
    assert_eq!(gap.signal_id, later.signal_id);
    let tomorrow = only(service_health_report_signals(&found, "2026-12-26T00:00:00Z"));
    assert_ne!(gap.signal_id, tomorrow.signal_id);
    let other_reason = only(signals(&read(Vec::new(), Some("read_truncated"))));
    assert_ne!(gap.signal_id, other_reason.signal_id);
}

#[test]
fn a_gap_with_events_marks_the_events_incomplete() {
    let signal = only(signals(&read(
        vec![event("AAAA-111", "ServiceIssue", None)],
        Some("read_truncated"),
    )));
    assert_eq!(signal.metadata["rule_id"], "service-health.service_issue");
    assert_eq!(signal.metadata["collection_complete"], "false");
    assert_eq!(signal.metadata["collection_limitation"], "read_truncated");
}

#[test]
fn an_unreviewed_type_is_a_gap_and_never_an_event_signal() {
    let billing = event("AAAA-111", "Billing", None);
    let unknown = event("BBBB-222", "Unknown", None);
    let gap = only(signals(&read(vec![billing.clone(), unknown], None)));
    assert_eq!(gap.metadata["rule_id"], "service-health.source_gap");
    assert_eq!(gap.metadata["collection_limitation"], "unreviewed_event_type");
    assert_eq!(gap.metadata["unreviewed_event_count"], "2");
    assert!(!gap.metadata.contains_key("event_type"));

    let reviewed = only(signals(&read(
        vec![billing, event("CCCC-333", "ServiceIssue", None)],
        None,
    )));
    assert_eq!(reviewed.metadata["event_id"], "CCCC-333");
    assert_eq!(reviewed.metadata["collection_complete"], "false");
    assert_eq!(reviewed.metadata["unreviewed_event_count"], "1");
}

#[test]
fn unparsed_provider_items_never_read_as_clear() {
    let mut found = read(Vec::new(), None);
    found.unparsed_events = 1;
    let gap = only(signals(&found));
    assert_eq!(gap.metadata["collection_limitation"], "unparseable_events");
}

#[test]
fn no_field_carries_the_subscription_id() {
    let mut leaking = event("AAAA-111", "SecurityAdvisory", Some(SUB));
    leaking.title = format!("Advisory for {} and {SUB}", SUB.to_uppercase());
    let mut all = signals(&read(vec![leaking], None));
    all.extend(signals(&read(Vec::new(), Some("read_failed"))));
    assert_eq!(all.len(), 2);
    let rendered = format!("{all:?} {}", insert_statement(&all)).to_ascii_lowercase();
    assert!(!rendered.contains(SUB), "{rendered}");
}
