// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Tells an outage of a virtual machine from a power change that somebody asked for.
//!
//! Azure Resource Health can report a machine as unavailable without a customer action for a short
//! time after a requested stop, before it learns the reason. Such a report must not open an incident.
//! The records that Core keeps of the machine decide: who asked Azure to stop or start it, and the
//! power state that Azure showed.
//!
//! A missing record leads to an incident and never to silence, so only a recorded request explains an
//! outage. A Spot eviction is an act of Azure. A machine that switched itself off is explained only
//! when a stop request confirms it soon after.

use super::incident_promotion::{text_cell, EvidenceAlert, RESOURCE_OUTAGE_KIND};
use super::*;
use fdai_domain_core::anti_hallucination::parse_rfc3339_epoch_secs;

const VIRTUAL_MACHINE: &str = "/microsoft.compute/virtualmachines/";
/// A report can carry an earlier time than the request that caused it: it has the start of the
/// collection, and one collection takes up to about a minute.
const REPORT_TOLERANCE_S: i64 = 90;
/// The time that a machine gets to become available after a requested start.
const START_LIMIT_S: i64 = 600;
/// A machine that nobody reads again after a start does not wait longer than this.
const UNSEEN_START_LIMIT_S: i64 = 1_800;
/// A stop request this soon after the outage confirms a machine that switched itself off.
const CONFIRM_LIMIT_S: i64 = 300;
/// Azure delivers activity log records up to four and a half minutes late.
const RECORD_DELAY_S: i64 = 270;
/// An observed power state can be this old when it was read right after a stop request.
const STALE_STATE_S: i64 = 300;
/// An outage that ended while this check waited still counts when it began within this time.
const ENDED_OUTAGE_LIMIT_S: i64 = 1_800;
/// Machines that one pass checks. The outages of the others count at once.
const MAX_CHECKED: usize = 200;
const MAX_RECORDS_PER_MACHINE: usize = 300;

/// What the power records of a machine say about its outage.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OutageCause {
    /// Not checked: the alert counts as it is.
    #[default]
    Unchecked,
    /// A requested power change explains the outage, or its records can still arrive.
    NotAnOutage,
    /// No request explains the outage. It counts even when it is already over.
    Outage,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Power {
    StopRequested,
    StopFailed,
    StartRequested,
    Evicted,
    SeenRunning,
    SeenStopped,
}

/// The times of an outage alert, in seconds.
#[derive(Clone, Copy, Debug)]
struct Outage {
    began: i64,
    last_seen: i64,
    is_over: bool,
}

/// Sets the cause of each outage alert of a virtual machine.
pub(super) async fn check_outages(
    client: &mut PgWireClient,
    alerts: &mut [EvidenceAlert],
    now_iso: &str,
) {
    let Some(now) = parse_rfc3339_epoch_secs(now_iso) else { return };
    let outages: Vec<(usize, Outage)> = alerts
        .iter()
        .enumerate()
        .filter_map(|(index, alert)| Some((index, outage_to_check(alert, now)?)))
        .take(MAX_CHECKED)
        .collect();
    if outages.is_empty() {
        return;
    }
    let machines: BTreeSet<&str> =
        outages.iter().map(|(index, _)| alerts[*index].resource_ref.as_str()).collect();
    let records = read_power_records(client, &machines).await.unwrap_or_else(|error| {
        eprintln!("[pantheon:Forseti] outages are judged without power records: {error}");
        BTreeMap::new()
    });
    for (index, outage) in outages {
        let events = records.get(&alerts[index].resource_ref).map_or(&[][..], Vec::as_slice);
        alerts[index].outage_cause = cause_of(outage, events, now);
    }
}

fn outage_to_check(alert: &EvidenceAlert, now: i64) -> Option<Outage> {
    let is_machine = alert.resource_ref.to_ascii_lowercase().contains(VIRTUAL_MACHINE);
    if alert.kind != RESOURCE_OUTAGE_KIND || !is_machine {
        return None;
    }
    let last_seen = parse_rfc3339_epoch_secs(&alert.detected_at)?;
    let began = parse_rfc3339_epoch_secs(&alert.first_detected_at).unwrap_or(last_seen);
    let is_over = match alert.state.as_str() {
        "open" => false,
        "resolved" if now - began <= ENDED_OUTAGE_LIMIT_S => true,
        _ => return None,
    };
    Some(Outage { began, last_seen, is_over })
}

/// `events` are in the order of time.
fn cause_of(outage: Outage, events: &[(i64, Power)], now: i64) -> OutageCause {
    let Some(stop) = explaining_stop(outage.began, events) else {
        let switched_off = events.iter().any(|(at, power)| {
            *power == Power::SeenStopped && *at >= outage.began - START_LIMIT_S
        });
        let request_window = if switched_off { CONFIRM_LIMIT_S } else { REPORT_TOLERANCE_S };
        return if now >= outage.began + request_window + RECORD_DELAY_S {
            OutageCause::Outage
        } else {
            OutageCause::NotAnOutage
        };
    };
    // Off as asked, or it came back after the start.
    let Some(start) = last_start(stop, events).filter(|_| !outage.is_over) else {
        return OutageCause::NotAnOutage;
    };
    if outage.last_seen >= start + START_LIMIT_S || now >= start + UNSEEN_START_LIMIT_S {
        OutageCause::Outage
    } else {
        OutageCause::NotAnOutage
    }
}

/// The stop request that explains an outage that began at `began`.
fn explaining_stop(began: i64, events: &[(i64, Power)]) -> Option<i64> {
    let near = began - START_LIMIT_S..=began + REPORT_TOLERANCE_S;
    if events.iter().any(|(at, power)| *power == Power::Evicted && near.contains(at)) {
        return None;
    }
    let stops = || events.iter().filter(|(_, power)| *power == Power::StopRequested).map(|(at, _)| *at);
    let requested = stops().filter(|at| *at <= began + REPORT_TOLERANCE_S).max().filter(|stop| {
        // The machine was up for a while after that stop, so something else took it down.
        first_start(*stop, events).is_none_or(|start| start >= began - START_LIMIT_S)
    });
    requested.or_else(|| {
        stops().find(|stop| {
            (began + REPORT_TOLERANCE_S..=began + CONFIRM_LIMIT_S).contains(stop)
                && events.iter().any(|(at, power)| {
                    *power == Power::SeenStopped && (began - START_LIMIT_S..=*stop).contains(at)
                })
        })
    })
}

fn first_start(stop: i64, events: &[(i64, Power)]) -> Option<i64> {
    events
        .iter()
        .find(|(at, power)| match power {
            Power::StartRequested => *at >= stop,
            Power::SeenRunning => *at >= stop + STALE_STATE_S,
            _ => false,
        })
        .map(|(at, _)| *at)
}

/// The start that must bring the machine back, or `None` when it stays off as asked. A stop request
/// soon after a start takes the machine down again.
fn last_start(mut stop: i64, events: &[(i64, Power)]) -> Option<i64> {
    loop {
        let start = first_start(stop, events)?;
        let next_stop = events.iter().find(|(at, power)| {
            *power == Power::StopRequested && *at > start && *at <= start + START_LIMIT_S
        });
        match next_stop {
            Some((at, _)) => stop = *at,
            None => return Some(start),
        }
    }
}

/// Azure names an operation after its resource type, in changing letter case.
fn power_events(operation: &str, status: &str, has_caller: bool, state: &str) -> &'static [Power] {
    let has_failed = status.eq_ignore_ascii_case("failed");
    let operation = operation.to_ascii_lowercase();
    match operation.rsplit('/').nth(1).unwrap_or("") {
        "deallocate" | "poweroff" if has_failed => &[Power::StopFailed],
        "deallocate" | "poweroff" if has_caller => &[Power::StopRequested],
        "restart" if has_failed => &[Power::StopFailed],
        "restart" if has_caller => &[Power::StopRequested, Power::StartRequested],
        // A start that failed was still asked for, and the machine must still come back.
        "start" => &[Power::StartRequested],
        "evictspotvm" => &[Power::Evicted],
        _ => match state {
            "PowerState/running" => &[Power::SeenRunning],
            "PowerState/stopped" => &[Power::SeenStopped],
            _ => &[],
        },
    }
}

/// A stop request that Azure refused took nothing down.
fn without_failed_stops(events: &[(i64, Power)]) -> Vec<(i64, Power)> {
    let has_failed = |stop: i64| {
        events
            .iter()
            .any(|(at, power)| *power == Power::StopFailed && (stop..=stop + START_LIMIT_S).contains(at))
    };
    events
        .iter()
        .filter(|(at, power)| *power != Power::StopRequested || !has_failed(*at))
        .copied()
        .collect()
}

async fn read_power_records(
    client: &mut PgWireClient,
    machines: &BTreeSet<&str>,
) -> Result<BTreeMap<String, Vec<(i64, Power)>>, String> {
    let refs = machines.iter().map(|id| pg_quote_literal(id)).collect::<Vec<_>>().join(", ");
    let sql = format!(
        "SELECT machine, r.at, r.operation, r.status, r.has_caller, r.power \
         FROM unnest(ARRAY[{refs}]::text[]) machine \
         CROSS JOIN LATERAL ( \
           SELECT floor(extract(epoch FROM j.effective_at))::bigint AS at, j.operation, \
                  j.operation_status AS status, \
                  COALESCE(j.properties->>'caller', '') <> '' AS has_caller, \
                  j.properties #>> '{{properties,properties,extended,instanceView,powerState,code}}' \
                    AS power \
           FROM inventory_observation_journal j \
           WHERE j.subject_kind = 'object' AND j.subject_ref = machine \
             AND (j.operation = 'azure.resource_graph.observe' \
                  OR j.operation ILIKE 'microsoft.compute/virtualmachines/%/action') \
           ORDER BY j.effective_at DESC LIMIT {MAX_RECORDS_PER_MACHINE}) r \
         ORDER BY machine, r.at"
    );
    let result = client.simple_query(&sql).await.map_err(|error| error.to_string())?;
    let mut records: BTreeMap<String, Vec<(i64, Power)>> = BTreeMap::new();
    for row in &result.rows {
        let Ok(at) = text_cell(row, 1).parse::<i64>() else { continue };
        let events = power_events(
            &text_cell(row, 2), &text_cell(row, 3), text_cell(row, 4) == "t", &text_cell(row, 5),
        );
        records.entry(text_cell(row, 0)).or_default().extend(events.iter().map(|event| (at, *event)));
    }
    for events in records.values_mut() {
        *events = without_failed_stops(events);
    }
    Ok(records)
}

#[cfg(test)]
mod tests {
    use super::OutageCause::{NotAnOutage, Outage as RealOutage};
    use super::Power::*;
    use super::*;

    /// The outage begins at this time. The times of the events are relative to it.
    const BEGAN: i64 = 1_000_000;
    const DAY: i64 = 86_400;

    fn check(events: &[(i64, Power)], last_seen: i64, is_over: bool, now: i64) -> OutageCause {
        let events: Vec<_> = events.iter().map(|(at, power)| (BEGAN + at, *power)).collect();
        let outage = Outage { began: BEGAN, last_seen: BEGAN + last_seen, is_over };
        cause_of(outage, &without_failed_stops(&events), BEGAN + now)
    }

    #[test]
    fn a_requested_stop_is_not_an_outage_however_long_it_lasts() {
        for stop in [-20 * DAY, -55, 52] {
            let events = [(-30 * DAY, StartRequested), (stop, StopRequested)];
            for now in [60, 600, DAY] {
                assert_eq!(check(&events, now, false, now), NotAnOutage, "stop {stop}, now {now}");
            }
        }
    }

    #[test]
    fn a_stop_and_a_start_that_works_is_not_an_outage() {
        let events = [(-55, StopRequested), (-26, StartRequested), (19, StartRequested)];
        assert_eq!(check(&events, 0, false, 120), NotAnOutage);
        assert_eq!(check(&events, 0, true, 1_200), NotAnOutage);
    }

    #[test]
    fn a_machine_that_does_not_come_back_after_a_start_is_an_outage() {
        let events = [(-55, StopRequested), (-26, StartRequested)];
        assert_eq!(check(&events, 500, false, 560), NotAnOutage);
        assert_eq!(check(&events, 600, false, 660), RealOutage);
        // Nobody read the machine again.
        assert_eq!(check(&events, 0, false, 1_700), NotAnOutage);
        assert_eq!(check(&events, 0, false, 1_800), RealOutage);
        // A stop after that start explains it again.
        let stopped_again = [events[0], events[1], (300, StopRequested)];
        assert_eq!(check(&stopped_again, 900, false, 960), NotAnOutage);
    }

    #[test]
    fn an_outage_without_a_request_counts_once_the_records_are_in() {
        let earlier = [(-DAY, StopRequested), (-DAY + 60, StartRequested), (-DAY + 90, SeenRunning)];
        for events in [&[][..], &earlier[..]] {
            assert_eq!(check(events, 0, false, 300), NotAnOutage, "a stop request can still arrive");
            assert_eq!(check(events, 300, false, 360), RealOutage);
            assert_eq!(check(events, 0, true, 360), RealOutage, "a short outage must not be lost");
        }
        // The record of the start is missing, but the machine was seen running.
        let without_start = [(-DAY, StopRequested), (-DAY / 2, SeenRunning)];
        assert_eq!(check(&without_start, 360, false, 360), RealOutage);
    }

    #[test]
    fn a_reaction_to_an_outage_does_not_hide_it() {
        let events = [(-DAY, SeenRunning), (180, StopRequested), (240, StartRequested)];
        assert_eq!(check(&events, 0, true, 600), RealOutage);
    }

    #[test]
    fn a_machine_that_switched_itself_off_needs_a_stop_request() {
        let confirmed = [(-DAY, SeenRunning), (70, SeenStopped), (229, StopRequested)];
        assert_eq!(check(&confirmed[..2], 0, false, 540), NotAnOutage, "a request can still arrive");
        assert_eq!(check(&confirmed, 0, true, 600), NotAnOutage);
        assert_eq!(check(&confirmed[..2], 540, false, 570), RealOutage);
    }

    #[test]
    fn a_spot_eviction_is_an_outage() {
        let start = (-5, StartRequested);
        let before = [(-DAY, StopRequested), (-DAY + 60, StartRequested)];
        // The record of the eviction comes later than the one of the start.
        assert_eq!(check(&[before[0], before[1], start], 0, true, 360), RealOutage);
        let evicted = [before[0], before[1], (-49, Evicted), (-20, StopRequested), start];
        assert_eq!(check(&evicted, 0, true, 360), RealOutage);
    }

    #[test]
    fn a_refused_stop_explains_nothing() {
        let events = [(-55, StopRequested), (-50, StopFailed)];
        assert_eq!(check(&events, 360, false, 360), RealOutage);
    }

    #[test]
    fn only_a_request_with_a_caller_is_a_request() {
        let of = |operation: &str, status: &str, has_caller: bool| {
            let operation = format!("Microsoft.Compute/virtualMachines/{operation}/action");
            power_events(&operation, status, has_caller, "")
        };
        assert_eq!(of("deallocate", "Started", true), [StopRequested]);
        assert_eq!(of("powerOff", "Succeeded", true), [StopRequested]);
        assert_eq!(of("restart", "Started", true), [StopRequested, StartRequested]);
        assert_eq!(of("deallocate", "Failed", true), [StopFailed]);
        assert_eq!(of("evictSpotVM", "Succeeded", false), [Evicted]);
        assert!(of("deallocate", "Started", false).is_empty());
        assert!(of("runCommand", "Started", true).is_empty());
        assert_eq!(
            power_events("azure.resource_graph.observe", "", false, "PowerState/stopped"),
            [SeenStopped]
        );
    }

    #[test]
    fn only_recent_outages_of_virtual_machines_are_checked() {
        let machine = EvidenceAlert {
            kind: String::from(RESOURCE_OUTAGE_KIND),
            state: String::from("open"),
            resource_ref: String::from("scope-a/providers/Microsoft.Compute/virtualMachines/vm-1"),
            detected_at: String::from("2026-12-20T11:00:00Z"),
            ..EvidenceAlert::default()
        };
        let now = parse_rfc3339_epoch_secs("2026-12-20T12:00:00Z").expect("time");
        assert!(outage_to_check(&machine, now).is_some());
        let with = |change: fn(&mut EvidenceAlert)| {
            let mut alert = machine.clone();
            change(&mut alert);
            outage_to_check(&alert, now)
        };
        assert!(with(|a| a.state = String::from("resolved")).is_none(), "over for too long");
        assert!(with(|a| a.state = String::from("acknowledged")).is_none());
        assert!(with(|a| a.kind = String::from("service_health_outage")).is_none());
        assert!(with(|a| {
            a.resource_ref = String::from("scope-a/providers/microsoft.compute/virtualmachinescalesets/s");
        })
        .is_none());
    }
}
