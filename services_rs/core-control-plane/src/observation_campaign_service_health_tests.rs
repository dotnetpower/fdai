// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;

const SCOPE: &str = "scope-0000000000000000";
const DAY_ONE: &str = "2026-12-24T10:00:00Z";
const DAY_ONE_LATER: &str = "2026-12-24T23:55:00Z";
const DAY_TWO: &str = "2026-12-25T00:05:00Z";

fn event(id: &str, event_type: &str, status: EventStatus) -> ObservedServiceHealthEvent {
    ObservedServiceHealthEvent {
        tracking_id: id.to_string(),
        event_type: event_type.to_string(),
        status,
        title: String::from("Example event"),
        event_level: None,
        impact_start_time: None,
        last_update_time: None,
        services: Vec::new(),
        regions: Vec::new(),
        region_count: 0,
    }
}

fn advance(
    previous: &ServiceHealthState,
    observed: &[ObservedServiceHealthEvent],
    now: &str,
) -> ServiceHealthTransition {
    advance_service_health_state(previous, SCOPE, observed, None, now)
}

fn opened_outage() -> ServiceHealthState {
    let observed = [event("AAA-1", "ServiceIssue", EventStatus::Active)];
    advance(&ServiceHealthState::default(), &observed, DAY_ONE).state
}

#[test]
fn an_event_opens_once_and_keeps_its_start() {
    let observed = [event("AAA-1", "ServiceIssue", EventStatus::Active)];
    let first = advance(&ServiceHealthState::default(), &observed, DAY_ONE);
    assert_eq!(first.opened, ["AAA-1"]);
    let next_day = advance(&first.state, &observed, DAY_TWO);
    assert!(next_day.opened.is_empty() && next_day.reopened.is_empty());
    assert_eq!(next_day.updated, ["AAA-1"]);
    let record = &next_day.state.events["AAA-1"];
    assert_eq!((record.first_seen_at.as_str(), record.last_seen_at.as_str()), (DAY_ONE, DAY_TWO));
}

#[test]
fn explicit_resolved_status_resolves_and_reactivation_reopens() {
    let previous = opened_outage();
    let observed = [event("AAA-1", "ServiceIssue", EventStatus::Resolved)];
    let resolved = advance(&previous, &observed, DAY_ONE_LATER);
    assert_eq!(resolved.resolved, ["AAA-1"]);
    assert_eq!(resolved.state.events["AAA-1"].resolved_at.as_deref(), Some(DAY_ONE_LATER));
    let again = advance(&resolved.state, &observed, DAY_TWO);
    assert!(again.resolved.is_empty());

    let active = [event("AAA-1", "ServiceIssue", EventStatus::Active)];
    let reopened = advance(&resolved.state, &active, DAY_TWO);
    assert_eq!(reopened.reopened, ["AAA-1"]);
    assert_eq!(reopened.state.events["AAA-1"].resolved_at, None);
}

#[test]
fn absence_never_resolves() {
    let previous = opened_outage();
    let next = advance(&previous, &[], DAY_TWO);
    assert!(next.resolved.is_empty());
    assert_eq!(next.state.events, previous.events);
}

#[test]
fn failed_or_truncated_read_only_records_a_source_gap() {
    let previous = opened_outage();
    let observed = [
        event("AAA-1", "ServiceIssue", EventStatus::Resolved),
        event("BBB-2", "ServiceIssue", EventStatus::Active),
    ];
    for reason in ["read_failed", "read_truncated"] {
        let next =
            advance_service_health_state(&previous, SCOPE, &observed, Some(reason), DAY_TWO);
        assert_eq!(next.state.events, previous.events);
        assert_eq!(next.state.last_complete_read_at, previous.last_complete_read_at);
        assert!(next.opened.is_empty() && next.resolved.is_empty() && next.updated.is_empty());
        assert_eq!(next.state.source_gap.as_ref().map(|g| g.reason.as_str()), Some(reason));
        assert!(advance(&next.state, &[], DAY_TWO).state.source_gap.is_none());
    }
}

#[test]
fn state_round_trips_through_json_and_resolves_after_restart() -> Result<(), serde_json::Error> {
    let previous = opened_outage();
    let restored: ServiceHealthState =
        serde_json::from_str(&serde_json::to_string(&previous)?)?;
    assert_eq!(restored, previous);
    let observed = [event("AAA-1", "ServiceIssue", EventStatus::Resolved)];
    assert_eq!(advance(&restored, &observed, DAY_TWO).resolved, ["AAA-1"]);
    Ok(())
}

#[test]
fn event_type_selects_alert_kind_and_severity() {
    let profile = |t| service_health_alert_profile(t);
    assert_eq!(profile("ServiceIssue"), ("service_health_outage", AlertSeverity::Critical));
    assert_eq!(
        profile("SecurityAdvisory"),
        ("service_health_security_advisory", AlertSeverity::High)
    );
    for (event_type, kind) in [
        ("PlannedMaintenance", "service_health_planned_maintenance"),
        ("HealthAdvisory", "service_health_advisory"),
        ("Billing", "service_health_billing_notice"),
        ("EmergingIssues", "service_health_unclassified"),
        ("", "service_health_unclassified"),
    ] {
        assert_eq!(profile(event_type), (kind, AlertSeverity::Low));
    }
}

#[test]
fn oversized_input_is_bounded_and_body_is_ignored() -> Result<(), &'static str> {
    let item = json!({"name": "AAA-1", "properties": {
        "status": "Active",
        "eventType": "x".repeat(500),
        "title": "가".repeat(5_000),
        "eventLevel": "y".repeat(500),
        "lastUpdateTime": "z".repeat(500),
        "description": "free text body",
    }});
    let parsed = parse_service_health_event(&item).ok_or("parse")?;
    assert_eq!(parsed.title.chars().count(), MAX_TITLE_CHARS);
    assert_eq!(parsed.event_type.len(), MAX_LABEL_CHARS);
    assert!(!format!("{parsed:?}").contains("free text body"));
    let long_id = json!({"name": "i".repeat(129), "properties": {"status": "Active"}});
    assert!(parse_service_health_event(&long_id).is_none());
    let unknown = json!({"name": "AAA-1", "properties": {"status": "Mitigating"}});
    assert!(parse_service_health_event(&unknown).is_none());
    Ok(())
}

#[test]
fn capacity_drops_oldest_resolved_first_and_never_churns_active_events() {
    let many = |status| -> Vec<_> {
        (0..MAX_TRACKED_EVENTS)
            .map(|i| event(&format!("E{i:04}"), "ServiceIssue", status))
            .collect()
    };
    let full = advance(&ServiceHealthState::default(), &many(EventStatus::Active), DAY_ONE);
    let mut observed = many(EventStatus::Active);
    observed.push(event("NEW-1", "ServiceIssue", EventStatus::Active));
    let over = advance(&full.state, &observed, DAY_ONE_LATER);
    assert_eq!(over.state.events.len(), MAX_TRACKED_EVENTS);
    assert!(over.opened.is_empty());
    assert_eq!(over.untracked_over_capacity, 1);

    observed[0].status = EventStatus::Resolved;
    let evicted = advance(&full.state, &observed, DAY_ONE_LATER);
    assert_eq!(evicted.opened, ["NEW-1"]);
    assert_eq!(evicted.resolved, ["E0000"]);
    assert!(!evicted.state.events.contains_key("E0000"));
}

#[test]
fn services_and_regions_that_are_still_affected_are_read() -> Result<(), &'static str> {
    let regions: Vec<_> = (0..12)
        .map(|i| json!({"impactedRegion": format!("Region {i:02}"), "status": if i == 0 { "Resolved" } else { "Active" }}))
        .collect();
    let item = json!({"name": "AAA-1", "properties": {"status": "Active", "impact": [
        {"impactedService": "Virtual Machines", "impactedRegions": regions},
        {"impactedService": "Storage", "impactedRegions": [{"impactedRegion": "Region 01"}]},
    ]}});
    let parsed = parse_service_health_event(&item).ok_or("parse")?;
    assert_eq!(parsed.services, ["Storage", "Virtual Machines"]);
    assert_eq!((parsed.regions.len(), parsed.region_count), (MAX_REGIONS, 11));
    assert_eq!(parsed.regions[0], "Region 01", "the resolved region is not affected any more");
    Ok(())
}
