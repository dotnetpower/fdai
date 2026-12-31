// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! `fdai.mon.ex-12`: one caller deletes many different resources in a short time.
//!
//! Deleting a resource group makes Azure services delete the parts that belong to it, such as the
//! network interface and the DNS record of a private endpoint. Azure records those under the account of
//! the service, but with the operation ID of the person's deletion. They count as deletions of that
//! person, and the finding names the service in `also_by`, so nothing leaves the count.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use super::activity_log_rules::{is_failed_status, is_non_terminal_status, push_violation, resolve_sub};
use super::extended_control_rules::{abstained_finding, is_canceled_status, is_success_status, join_samples, resource_key};
use super::{
    MandatoryArmEvent, MandatoryControlFinding, MandatoryMonitoringPolicy, MandatoryPriority,
    DEFAULT_MASS_DELETE_THRESHOLD_10M, TEN_MINUTES_MS,
};

const CONTROL_ID: &str = "fdai.mon.ex-12";
/// Without a deletion for this long, the operation is over and the next deletion starts another one.
pub const DELETION_PAUSE_MS: i64 = 30 * 60 * 1_000;
/// Resource groups and subscriptions that one finding names.
const MAX_NAMED: usize = 50;

struct Deletion<'a> {
    event: &'a MandatoryArmEvent,
    resource: String,
    /// Lowercase account that is answerable for the deletion.
    caller: String,
}

fn account(event: &MandatoryArmEvent) -> String {
    event.caller.trim().to_ascii_lowercase()
}

/// Lowercase resource group, with its subscription. Empty outside a resource group.
fn group_of(resource: &str) -> &str {
    let Some(at) = resource.find("/resourcegroups/") else {
        return "";
    };
    let name = at + "/resourcegroups/".len();
    resource[name..].find('/').map_or(resource, |end| &resource[..name + end])
}

/// Accounts of services whose deletions a finding counts for its actor, lowercase.
pub(super) fn deleted_for(finding: &MandatoryControlFinding) -> Vec<&str> {
    finding.evidence.iter().filter_map(|e| e.strip_prefix("also_by=")).flat_map(|list| list.split(',')).collect()
}

/// Gives the deletions of a service to the account whose operation it completed.
///
/// A service counts for another account in one resource group and ten minutes, and only when Azure
/// recorded a deletion there under the operation ID of that account. Two persons never count as one.
fn attribute_to_operation(deletions: &mut [Deletion<'_>]) {
    let mut by_operation: BTreeMap<String, BTreeMap<&str, usize>> = BTreeMap::new();
    for d in deletions.iter() {
        let id = d.event.correlation_id.trim().to_ascii_lowercase();
        if !id.is_empty() {
            *by_operation.entry(id).or_default().entry(d.caller.as_str()).or_insert(0) += 1;
        }
    }
    let is_person = |caller: &str| caller.contains('@');
    let mut leaders: BTreeMap<String, String> = BTreeMap::new();
    for (id, callers) in by_operation.into_iter().filter(|(_, callers)| callers.len() > 1) {
        let weight = |caller: &str| (is_person(caller), callers[caller]);
        let Some(first) = callers.keys().copied().max_by_key(|c| weight(c)) else {
            continue;
        };
        // Between two services that did the same amount, nothing tells who asked for it.
        if callers.keys().filter(|c| weight(c) == weight(first)).count() == 1 {
            leaders.insert(id, first.to_string());
        }
    }
    // `(service, resource group) -> times and leaders of the deletions that name the operation`.
    let mut linked: BTreeMap<(String, String), Vec<(i64, String)>> = BTreeMap::new();
    for d in deletions.iter().filter(|d| !is_person(&d.caller)) {
        let leader = leaders.get(&d.event.correlation_id.trim().to_ascii_lowercase());
        if let Some(leader) = leader.filter(|leader| **leader != d.caller) {
            let key = (d.caller.clone(), group_of(&d.resource).to_string());
            linked.entry(key).or_default().push((d.event.timestamp_ms, leader.clone()));
        }
    }
    for d in deletions.iter_mut() {
        let key = (d.caller.clone(), group_of(&d.resource).to_string());
        let at = d.event.timestamp_ms;
        let near = linked.get(&key).and_then(|links| links.iter().min_by_key(|(t, _)| t.abs_diff(at)));
        if let Some((_, leader)) = near.filter(|(t, _)| t.abs_diff(at) <= TEN_MINUTES_MS.unsigned_abs()) {
            d.caller.clone_from(leader);
        }
    }
}

/// `ex-12`: one caller deletes at least `mass_delete_threshold_10m` distinct resources within any
/// rolling 10 minutes (both edges inclusive). Only terminal success counts. Every run of deletions
/// without a pause is one finding, because the past can be read after the present. It describes the most
/// recent qualifying window of its run, so an ongoing burst keeps its newest event as `event_time_ms`,
/// and says since when and how much the same caller deletes.
pub(super) fn evaluate_mass_deletion(
    events: &[MandatoryArmEvent],
    policy: &MandatoryMonitoringPolicy,
    out: &mut Vec<MandatoryControlFinding>,
) {
    let threshold = match policy.mass_delete_threshold_10m {
        0 => DEFAULT_MASS_DELETE_THRESHOLD_10M,
        n => n,
    };
    let mut attributed: Vec<Deletion<'_>> = Vec::new();
    // Deletes without a caller, a resource, or a clear outcome cannot be attributed or counted.
    let mut unusable: Vec<Deletion<'_>> = Vec::new();
    for (idx, event) in events.iter().enumerate() {
        if !event.operation.trim().to_ascii_lowercase().ends_with("/delete")
            || is_non_terminal_status(&event.status)
            || is_failed_status(&event.status)
            || is_canceled_status(&event.status)
        {
            continue;
        }
        let (caller, resource) = (account(event), resource_key(&event.resource_id));
        if caller.is_empty() || resource.is_empty() || !is_success_status(&event.status) {
            let resource = if resource.is_empty() { format!("unknown-{idx}") } else { resource };
            unusable.push(Deletion { event, resource, caller });
        } else {
            attributed.push(Deletion { event, resource, caller });
        }
    }
    attribute_to_operation(&mut attributed);
    let mut by_caller: BTreeMap<String, Vec<Deletion<'_>>> = BTreeMap::new();
    for deletion in attributed {
        by_caller.entry(deletion.caller.clone()).or_default().push(deletion);
    }

    for (caller, deletes) in &mut by_caller {
        for run in runs_of(deletes) {
            if let Some(burst) = latest_burst(run, threshold) {
                push_burst(caller, run, &burst, threshold, out);
            }
        }
    }

    if let Some(burst) = latest_burst(&mut unusable, threshold) {
        let count = burst.resources.len();
        out.push(abstained_finding(
            CONTROL_ID,
            unusable[burst.end].event,
            format!("{count} deletions within 10 minutes lack a caller, resource, or final status and cannot be attributed"),
            format!("10분 안에 발생한 삭제 {count}건에 호출자·리소스·최종 상태 정보가 없어 판단을 보류합니다."),
            vec![String::from("abstain_reason=delete_attribution_missing"), format!("unattributed_deletes_10m={count}")],
        ));
    }
}

fn push_burst(
    caller: &str,
    // One run without a pause.
    deletes: &[Deletion<'_>],
    burst: &DeleteBurst,
    threshold: usize,
    out: &mut Vec<MandatoryControlFinding>,
) {
    let run = &deletes[..=burst.end];
    let own = |d: &&Deletion<'_>| account(d.event) == caller;
    let last = deletes[burst.end].event;
    // The alert names the account that asked for the deletion, with the newest address it came from.
    let mut shown = run.iter().rev().find(own).map_or(last, |d| d.event).clone();
    shown.timestamp_ms = last.timestamp_ms;
    let address = run.iter().rev().filter(own).map(|d| d.event.caller_ip.trim()).find(|ip| !ip.is_empty());
    shown.caller_ip = address.unwrap_or_default().to_string();
    if account(&shown) != caller {
        shown.caller = caller.to_string();
        shown.caller_object_id.clear();
    }

    let count = burst.resources.len();
    let in_run: BTreeSet<&str> = run.iter().map(|d| d.resource.as_str()).collect();
    let mut evidence = vec![
        format!("caller={}", shown.caller),
        format!("distinct_deletes_10m={count}"),
        format!("mass_delete_threshold_10m={threshold}"),
        format!("window_start_ms={}", deletes[burst.start].event.timestamp_ms),
        format!("run_start_ms={}", run[0].event.timestamp_ms),
        format!("run_deletes={}", in_run.len()),
    ];
    let listed = |key: &str, names: BTreeSet<String>| {
        let names: Vec<String> = names.into_iter().filter(|n| !n.is_empty()).take(MAX_NAMED).collect();
        (!names.is_empty()).then(|| format!("{key}={}", names.join(",")))
    };
    let groups = run.iter().map(|d| group_of(&d.resource).rsplit('/').next().unwrap_or("").to_string()).collect();
    evidence.extend(listed("resource_groups", groups));
    let subscriptions: BTreeSet<String> = run.iter().map(|d| resolve_sub(d.event).to_ascii_lowercase()).collect();
    if subscriptions.len() > 1 {
        evidence.extend(listed("subscriptions", subscriptions));
    }
    evidence.extend(listed("also_by", run.iter().map(|d| account(d.event)).filter(|a| a != caller).collect()));
    evidence.push(format!("sample_resources={}", join_samples(&burst.resources)));
    push_violation(
        out,
        CONTROL_ID,
        MandatoryPriority::High,
        false,
        &shown,
        format!("One caller deleted {count} distinct resources within 10 minutes"),
        format!("한 호출자가 10분 안에 서로 다른 리소스 {count}개를 삭제했습니다."),
        evidence,
    );
}

/// Positions in the sorted deletions.
struct DeleteBurst {
    start: usize,
    end: usize,
    resources: BTreeSet<String>,
}

/// Sorts the deletions by time and splits them at every pause.
fn runs_of<'d, 'a>(deletes: &'d mut [Deletion<'a>]) -> impl Iterator<Item = &'d mut [Deletion<'a>]> {
    deletes.sort_by_key(|d| d.event.timestamp_ms);
    deletes.chunk_by_mut(|a, b| b.event.timestamp_ms.saturating_sub(a.event.timestamp_ms) <= DELETION_PAUSE_MS)
}

/// Newest rolling 10-minute window holding at least `threshold` distinct resources. Sorts by time.
fn latest_burst(deletes: &mut [Deletion<'_>], threshold: usize) -> Option<DeleteBurst> {
    deletes.sort_by(|a, b| (a.event.timestamp_ms, &a.resource).cmp(&(b.event.timestamp_ms, &b.resource)));
    let mut in_window: BTreeMap<&str, usize> = BTreeMap::new();
    let mut start = 0_usize;
    let mut best: Option<(usize, usize)> = None;
    for end in 0..deletes.len() {
        *in_window.entry(deletes[end].resource.as_str()).or_insert(0) += 1;
        while deletes[end].event.timestamp_ms.saturating_sub(deletes[start].event.timestamp_ms) > TEN_MINUTES_MS {
            let key = deletes[start].resource.as_str();
            if let Some(n) = in_window.get_mut(key) {
                *n -= 1;
                if *n == 0 {
                    in_window.remove(key);
                }
            }
            start += 1;
        }
        if in_window.len() >= threshold {
            best = Some((start, end));
        }
    }
    let (start, end) = best?;
    let resources = deletes[start..=end].iter().map(|d| d.resource.clone()).collect();
    Some(DeleteBurst { start, end, resources })
}
