// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Controls that found an act of the installation of FDAI itself.
//!
//! The finding stays in the report like any other. Only its alert changes: acts that the Activity Log
//! proves to be the installation become one low alert instead of a critical one each. `install_roles` and
//! `install_acts` hold the proof. Without it, or without a stored low alert, the critical alert is sent.
//! Acts of another FDAI in a watched subscription join its one alert in the same way (`other_installation`).

use std::collections::{BTreeMap, BTreeSet};

use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{MandatoryControlFinding, MandatoryEvaluationStatus};

use super::dispatch_log::DispatchLog;
use super::joined_alerts::{control, target};
use super::{finding_dispatch_digest, MandatoryMonitoringObserverState};
use crate::azure_log_observer::install_acts::store_acts;
use crate::azure_log_observer::install_roles::{confirm, count, Done, InstallRecord, Own};
use crate::azure_log_observer::install_steps::{APP_SECRETS, WAIT_MS};
use crate::azure_log_observer::other_installation::{self, Told};
use crate::mandatory_monitoring_observer::collectors::format_iso_utc;
use fdai_http_runtime::pg_adapter::{PgConnectionConfig, PgWireClient};

const MOST_ACTS: usize = 200;

/// The operation that a control reports. Any other control names a danger that nobody declared.
fn operations_of(control: &str) -> &'static [&'static str] {
    match control {
        "al-06" => &["microsoft.authorization/roleassignments/write"],
        "al-08" => &["microsoft.cognitiveservices/accounts/write"],
        "al-20" => &["microsoft.cognitiveservices/accounts/deployments/write"],
        "ex-03" => &["microsoft.operationalinsights/workspaces/sharedkeys/action", APP_SECRETS],
        _ => &[],
    }
}

/// The act of the installation that this finding is about.
fn own_act<'a>(f: &MandatoryControlFinding, done: &'a [Done]) -> Option<&'a Done> {
    if f.status != MandatoryEvaluationStatus::Violated {
        return None;
    }
    let (operations, target) = (operations_of(control(f)), target(f));
    done.iter().find(|act| operations.contains(&act.operation.as_str()) && act.path == target && act.times.contains(&f.event_time_ms))
}

/// Places of the findings that the records prove to be the installation or an update of FDAI. Nothing is
/// kept or told, for a look at the past.
pub(super) async fn own_acts(
    config: Option<&PgConnectionConfig>,
    records: &[InstallRecord],
    findings: &[MandatoryControlFinding],
    now_ms: i64,
) -> BTreeSet<usize> {
    let Some(config) = config else { return BTreeSet::new() };
    let (done, _) = confirm(config, records, now_ms).await;
    findings.iter().enumerate().filter(|(_, f)| own_act(f, &done).is_some()).map(|(at, _)| at).collect()
}

/// Belongs to this one finding, so it never covers another act.
fn identity(f: &MandatoryControlFinding) -> String {
    format!("installation\n{}", finding_dispatch_digest(f))
}

/// Whether an alert told this finding: its own, or the one about an installation that it belongs to.
pub(super) fn is_told(log: &DispatchLog, f: &MandatoryControlFinding) -> bool {
    log.knows(&finding_dispatch_digest(f)) || log.knows(&identity(f))
}

/// Roles that a control reports as strong are named by their kind only, because the other alert lists them.
fn name_of(act: &Done) -> Own {
    match act.own {
        Own::Role(_) => Own::Act("strong-role"),
        own => own,
    }
}

impl MandatoryMonitoringObserverState {
    pub(super) async fn recognize_installation(&self, records: &[InstallRecord], now_ms: i64) {
        let Some(config) = self.persistence.pg_config() else { return };
        let (new, waiting) = confirm(config, records, now_ms).await;
        *self.may_be_update.write().await = waiting;
        // The same act can reach a control later, through a workspace.
        let mut known = self.installation.write().await;
        for act in new {
            if !known.contains(&act) && known.len() < MOST_ACTS {
                known.push(act);
            }
        }
        drop(known);
        let new = other_installation::confirm(config, records).await;
        let mut known = self.other_installations.write().await;
        for act in new {
            if !known.contains(&act) {
                known.push(act);
            }
        }
        let too_many = known.len().saturating_sub(MOST_ACTS);
        known.drain(..too_many);
    }

    /// Adds the findings that another installation caused to its alert, and returns their places.
    async fn record_other_installations(&self, log: &mut DispatchLog, findings: &[MandatoryControlFinding], told: &mut BTreeSet<usize>) {
        let done = self.other_installations.read().await.clone();
        for (group, act) in &done {
            let of: Vec<(usize, &MandatoryControlFinding)> = findings
                .iter()
                .enumerate()
                .filter(|(at, f)| !told.contains(at) && !log.knows(&finding_dispatch_digest(f)) && own_act(f, std::slice::from_ref(act)).is_some())
                .collect();
            let Some((_, first)) = of.first() else { continue };
            let Some(mut client) = self.persistence.checkout_client().await else { return };
            let acts = [Told { operation: &act.operation, path: &act.path, own: act.own }];
            if let Err(err) = other_installation::tell(&mut client, group, &acts, &format_iso_utc(first.event_time_ms)).await {
                eprintln!("[mandatory-monitoring-observer] the alert about another FDAI was not stored: {err}");
                continue;
            }
            for (at, f) in of {
                log.first_time(&identity(f));
                told.insert(at);
            }
        }
    }

    /// The findings that waited, and the new ones without those that have to wait now.
    pub(super) async fn with_held(&self, log: &mut DispatchLog, new: &[MandatoryControlFinding], now_ms: i64) -> Vec<MandatoryControlFinding> {
        let mut all = std::mem::take(&mut log.held);
        let had = all.len();
        let known: BTreeSet<String> = all.iter().map(finding_dispatch_digest).collect();
        all.extend(new.iter().filter(|f| !known.contains(&finding_dispatch_digest(f))).cloned());
        let (done, open) = (self.installation.read().await, self.may_be_update.read().await);
        let waits = |f: &MandatoryControlFinding| {
            (0..WAIT_MS).contains(&(now_ms - f.event_time_ms)) && own_act(f, &open).is_some() && own_act(f, &done).is_none()
        };
        // Without a database there is no low alert, so nothing can be gained by waiting.
        let (held, now) = all.into_iter().partition(|f| self.persistence.is_pg_configured() && !log.knows(&finding_dispatch_digest(f)) && waits(f));
        log.held = held;
        log.unsaved |= had + log.held.len() > 0;
        now
    }

    /// Stores one low alert about the findings that the installation or an update caused, and returns the
    /// places of all findings that such an alert tells about.
    pub(super) async fn record_own_installation(&self, log: &mut DispatchLog, findings: &[MandatoryControlFinding]) -> BTreeSet<usize> {
        // A later read may no longer have the start of the act.
        let mut told: BTreeSet<usize> = findings.iter().enumerate().filter(|(_, f)| log.knows(&identity(f))).map(|(at, _)| at).collect();
        self.record_other_installations(log, findings, &mut told).await;
        let done = self.installation.read().await.clone();
        let own: Vec<(usize, &MandatoryControlFinding, &Done)> = findings
            .iter()
            .enumerate()
            .filter(|(at, f)| !told.contains(at) && !log.knows(&finding_dispatch_digest(f)))
            .filter_map(|(at, f)| Some((at, f, own_act(f, &done)?)))
            .collect();
        if own.is_empty() {
            return told;
        }
        let Some(mut client) = self.persistence.checkout_client().await else { return told };
        let mut by_work: BTreeMap<String, Vec<(usize, &MandatoryControlFinding, &Done)>> = BTreeMap::new();
        for one in own {
            by_work.entry(work_of(one.2)).or_default().push(one);
        }
        for (work, own) in by_work {
            if record(&mut client, &work, &own).await {
                for (at, f, _) in &own {
                    log.first_time(&identity(f));
                    told.insert(*at);
                }
            }
        }
        told
    }
}

/// Settings of apps have an alert of their own for each update. The rest belongs to the installation.
fn work_of(act: &Done) -> String {
    let what = if act.operation == APP_SECRETS { "app-secrets" } else { "acts" };
    format!("{what}:{}", act.update.as_deref().unwrap_or("installation"))
}

async fn record(client: &mut PgWireClient, work: &str, own: &[(usize, &MandatoryControlFinding, &Done)]) -> bool {
    let Some((_, first, _)) = own.first() else { return false };
    let last = own.iter().map(|(_, f, _)| f.event_time_ms).max().unwrap_or_default();
    let place = (first.subscription_id.as_str(), first_group(own));
    store_acts(client, "mandatory_monitoring_observer", place, count(own.iter().map(|(_, _, act)| name_of(act))), work, format_iso_utc(last)).await
}

/// The resource group of FDAI, from the path of one of its resources.
fn first_group(own: &[(usize, &MandatoryControlFinding, &Done)]) -> String {
    let group_of = |path: &str| path.split_once("/providers/").map(|(group, _)| group.to_string()).filter(|group| group.contains("/resourcegroups/"));
    own.iter().find_map(|(_, _, act)| group_of(&act.path)).unwrap_or_else(|| own.first().map(|(_, f, _)| target(f)).unwrap_or_default())
}

#[cfg(test)]
#[path = "own_installation_tests.rs"]
mod tests;
