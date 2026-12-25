use super::*;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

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
fn open_repeat_and_daily_reaffirmation() {
    let observed = [event("AAA-1", "ServiceIssue", EventStatus::Active)];
    let first = advance(&ServiceHealthState::default(), &observed, DAY_ONE);
    assert_eq!(first.opened, ["AAA-1"]);
    assert_eq!(
        plan_service_health_alerts(&ServiceHealthState::default(), &first, &observed),
        [ServiceHealthAlertOp::Raise {
            tracking_id: String::from("AAA-1"),
            alert_kind: "service_health_outage",
            severity: AlertSeverity::Critical,
        }]
    );

    let repeat = advance(&first.state, &observed, DAY_ONE_LATER);
    assert_eq!(repeat.updated, ["AAA-1"]);
    assert!(repeat.reaffirmed.is_empty());
    assert!(plan_service_health_alerts(&first.state, &repeat, &observed).is_empty());

    let next_day = advance(&repeat.state, &observed, DAY_TWO);
    assert_eq!(next_day.reaffirmed, ["AAA-1"]);
    assert_eq!(plan_service_health_alerts(&repeat.state, &next_day, &observed).len(), 1);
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
    assert_eq!(
        plan_service_health_alerts(&previous, &resolved, &observed),
        [ServiceHealthAlertOp::Resolve {
            tracking_id: String::from("AAA-1"),
            alert_kind: "service_health_outage",
        }]
    );
    let again = advance(&resolved.state, &observed, DAY_TWO);
    assert!(again.resolved.is_empty());

    let active = [event("AAA-1", "ServiceIssue", EventStatus::Active)];
    let reopened = advance(&resolved.state, &active, DAY_TWO);
    assert_eq!(reopened.reopened, ["AAA-1"]);
    assert_eq!(reopened.state.events["AAA-1"].resolved_at, None);
    assert_eq!(plan_service_health_alerts(&resolved.state, &reopened, &active).len(), 1);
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
        assert!(plan_service_health_alerts(&previous, &next, &observed).is_empty());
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
fn first_complete_read_closes_alerts_raised_before_tracking() {
    let observed = [
        event("AAA-1", "ServiceIssue", EventStatus::Active),
        event("BBB-2", "PlannedMaintenance", EventStatus::Active),
        event("CCC-3", "ServiceIssue", EventStatus::Resolved),
    ];
    let empty = ServiceHealthState::default();
    let first = advance(&empty, &observed, DAY_ONE);
    let closed: Vec<_> = plan_service_health_alerts(&empty, &first, &observed)
        .into_iter()
        .filter_map(|op| match op {
            ServiceHealthAlertOp::Resolve { tracking_id, .. } => Some(tracking_id),
            ServiceHealthAlertOp::Raise { .. } => None,
        })
        .collect();
    assert_eq!(closed, ["BBB-2", "CCC-3"]);
    assert!(!first.state.events.contains_key("CCC-3"));
}

#[test]
fn changed_event_type_resolves_the_old_alert_kind() {
    let previous = opened_outage();
    let observed = [event("AAA-1", "HealthAdvisory", EventStatus::Active)];
    let next = advance(&previous, &observed, DAY_ONE_LATER);
    let ops = plan_service_health_alerts(&previous, &next, &observed);
    assert_eq!(ops.len(), 2);
    assert!(matches!(
        ops[0],
        ServiceHealthAlertOp::Resolve { alert_kind: "service_health_outage", .. }
    ));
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

async fn reply(socket: &mut TcpStream, tag: u8, payload: &[u8]) -> std::io::Result<()> {
    socket.write_u8(tag).await?;
    socket.write_u32((payload.len() + 4) as u32).await?;
    socket.write_all(payload).await
}

/// One scripted query: required SQL fragment, optional single-cell row, optional SQLSTATE.
type Step<'a> = (&'a str, Option<String>, Option<&'a str>);

async fn script(listener: TcpListener, steps: Vec<Step<'_>>) -> std::io::Result<Vec<String>> {
    let (mut socket, _) = listener.accept().await?;
    let len = socket.read_u32().await? as usize;
    socket.read_exact(&mut vec![0; len - 4]).await?;
    reply(&mut socket, b'R', &0_i32.to_be_bytes()).await?;
    reply(&mut socket, b'Z', b"I").await?;
    let mut seen = Vec::new();
    for (fragment, row, sqlstate) in steps {
        assert_eq!(socket.read_u8().await?, b'Q');
        let len = socket.read_u32().await? as usize;
        let mut sql = vec![0; len - 4];
        socket.read_exact(&mut sql).await?;
        let sql = String::from_utf8_lossy(&sql).into_owned();
        assert!(sql.contains(fragment), "expected {fragment} in {sql}");
        seen.push(sql);
        if let Some(code) = sqlstate {
            let error = format!("SERROR\0C{code}\0Msecret-value rejected\0\0");
            reply(&mut socket, b'E', error.as_bytes()).await?;
        } else {
            if let Some(cell) = row {
                let mut data = 1_u16.to_be_bytes().to_vec();
                data.extend_from_slice(&(cell.len() as u32).to_be_bytes());
                data.extend_from_slice(cell.as_bytes());
                reply(&mut socket, b'D', &data).await?;
            }
            reply(&mut socket, b'C', b"SELECT 0\0").await?;
        }
        reply(&mut socket, b'Z', b"I").await?;
    }
    Ok(seen)
}

async fn apply_against(
    steps: Vec<Step<'_>>,
    events: Vec<ObservedServiceHealthEvent>,
) -> Result<(Result<(), String>, Vec<String>), Box<dyn std::error::Error>> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let dsn = format!("postgres://test@{}/test?sslmode=disable", listener.local_addr()?);
    let read = ServiceHealthRead {
        subscription_id: String::from("example-subscription"),
        events,
        gap: None,
        unparsed_events: 0,
    };
    let client = async {
        let config = fdai_http_runtime::pg_adapter::PgConnectionConfig::from_dsn(&dsn)?;
        let mut client = PgWireClient::connect(&config).await?;
        Ok::<_, String>(apply_service_health_read(&mut client, &read, DAY_TWO).await)
    };
    let (result, seen) = tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(client, script(listener, steps))
    })
    .await?;
    Ok((result?, seen?))
}

fn stored_state() -> Result<String, serde_json::Error> {
    serde_json::to_string(&opened_outage())
}

#[tokio::test]
async fn restarted_process_resolves_from_database_state_and_reports_write_failure(
) -> Result<(), Box<dyn std::error::Error>> {
    let steps = vec![
        ("SELECT value::text FROM state_kv", Some(stored_state()?), None),
        ("'ServiceHealthEvent'", None, Some("23503")),
        ("\"resolved\"", None, None),
        ("observation-campaign:service-health:", None, None),
    ];
    let observed = vec![event("AAA-1", "ServiceIssue", EventStatus::Resolved)];
    let (result, seen) = apply_against(steps, observed).await?;
    assert_eq!(result, Err(String::from("ontology_write_failed:sqlstate_23503")));
    assert!(seen[3].contains("\"status\":\"resolved\""));
    Ok(())
}

#[tokio::test]
async fn failed_alert_resolution_keeps_the_event_active_for_retry(
) -> Result<(), Box<dyn std::error::Error>> {
    let steps = vec![
        ("SELECT value::text FROM state_kv", Some(stored_state()?), None),
        ("'ServiceHealthEvent'", None, None),
        ("\"resolved\"", None, Some("57014")),
        ("observation-campaign:service-health:", None, None),
    ];
    let observed = vec![event("AAA-1", "ServiceIssue", EventStatus::Resolved)];
    let (result, seen) = apply_against(steps, observed).await?;
    assert_eq!(result, Err(String::from("alert_resolve_failed:sqlstate_57014")));
    assert!(seen[3].contains("\"status\":\"active\""));
    Ok(())
}

#[tokio::test]
async fn unreadable_state_is_never_overwritten() -> Result<(), Box<dyn std::error::Error>> {
    let steps = vec![("SELECT value::text", Some(String::from("[]")), None)];
    let (result, _) = apply_against(steps, Vec::new()).await?;
    assert_eq!(result, Err(String::from("state_unreadable")));
    Ok(())
}
