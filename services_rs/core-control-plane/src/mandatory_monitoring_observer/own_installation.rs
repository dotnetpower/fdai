// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Controls that found an act of the installation of FDAI itself.
//!
//! The finding stays in the report like any other. Only its alert changes: acts that the Activity Log
//! proves to be the installation become one low alert instead of a critical one each. `install_roles` and
//! `install_acts` hold the proof. Without it, or without a stored low alert, the critical alert is sent.

use std::collections::BTreeSet;

use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{MandatoryControlFinding, MandatoryEvaluationStatus};

use super::dispatch_log::DispatchLog;
use super::joined_alerts::{control, target};
use super::{finding_dispatch_digest, MandatoryMonitoringObserverState};
use crate::azure_log_observer::install_acts::acts_alert;
use crate::azure_log_observer::install_roles::{confirm, count, Done, InstallRecord, Own};
use crate::mandatory_monitoring_observer::collectors::format_iso_utc;
use crate::operational_alert_dispatcher::record_security_alert;

const MOST_ACTS: usize = 200;

/// The operation that a control reports. Any other control names a danger that nobody declared.
fn operation_of(control: &str) -> &'static str {
    match control {
        "al-06" => "microsoft.authorization/roleassignments/write",
        "al-08" => "microsoft.cognitiveservices/accounts/write",
        "al-20" => "microsoft.cognitiveservices/accounts/deployments/write",
        "ex-03" => "microsoft.operationalinsights/workspaces/sharedkeys/action",
        _ => "",
    }
}

/// The act of the installation that this finding is about.
fn own_act<'a>(f: &MandatoryControlFinding, done: &'a [Done]) -> Option<&'a Done> {
    if f.status != MandatoryEvaluationStatus::Violated {
        return None;
    }
    let (operation, target) = (operation_of(control(f)), target(f));
    done.iter().find(|act| act.operation == operation && act.path == target && act.times.contains(&f.event_time_ms))
}

/// Belongs to this one finding, so it never covers another act.
fn identity(f: &MandatoryControlFinding) -> String {
    format!("installation\n{}", finding_dispatch_digest(f))
}

/// Roles that a control reports as strong are named by their kind only, because the other alert lists them.
fn name_of(act: &Done) -> Own {
    match act.own {
        Own::Role(_) => Own::Act("strong-role"),
        own => own,
    }
}

impl MandatoryMonitoringObserverState {
    pub(super) async fn recognize_installation(&self, records: &[InstallRecord]) {
        let Some(config) = self.persistence.pg_config() else { return };
        let new = confirm(config, records).await;
        // The same act can reach a control later, through a workspace.
        let mut known = self.installation.write().await;
        for act in new {
            if !known.contains(&act) && known.len() < MOST_ACTS {
                known.push(act);
            }
        }
    }

    /// Stores one low alert about the findings that the installation caused, and returns the places of all
    /// findings that such an alert tells about.
    pub(super) async fn record_own_installation(&self, log: &mut DispatchLog, findings: &[MandatoryControlFinding]) -> BTreeSet<usize> {
        // A later read may no longer have the start of the act.
        let mut told: BTreeSet<usize> = findings.iter().enumerate().filter(|(_, f)| log.knows(&identity(f))).map(|(at, _)| at).collect();
        let done = self.installation.read().await.clone();
        let own: Vec<(usize, &MandatoryControlFinding, &Done)> = findings
            .iter()
            .enumerate()
            .filter(|(at, f)| !told.contains(at) && !log.knows(&finding_dispatch_digest(f)))
            .filter_map(|(at, f)| Some((at, f, own_act(f, &done)?)))
            .collect();
        let Some((_, first, _)) = own.first() else { return told };
        let Some(mut client) = self.persistence.checkout_client().await else { return told };
        let group = first_group(&own);
        let last = own.iter().map(|(_, f, _)| f.event_time_ms).max().unwrap_or_default();
        let mut parts: Vec<String> = own.iter().map(|(_, f, _)| format!("{}|{}|{}", control(f), target(f), f.event_time_ms)).collect();
        parts.sort();
        let digest = format!("sha256:{}", fdai_contracts::digest::sha256_hex_raw(parts.join("\n").as_bytes()));
        let names = count(own.iter().map(|(_, _, act)| name_of(act)));
        let alert = acts_alert("mandatory_monitoring_observer", (&first.subscription_id, group), (own.len(), &names), digest, format_iso_utc(last));
        let recorded = record_security_alert(&mut client, &alert, &alert.evidence_digest).await;
        if recorded.stored.is_ok() {
            for (at, f, _) in &own {
                log.first_time(&identity(f));
                told.insert(*at);
            }
        }
        told
    }
}

/// The resource group of FDAI, from the path of one of its resources.
fn first_group(own: &[(usize, &MandatoryControlFinding, &Done)]) -> String {
    let group_of = |path: &str| path.split_once("/providers/").map(|(group, _)| group.to_string()).filter(|group| group.contains("/resourcegroups/"));
    own.iter().find_map(|(_, _, act)| group_of(&act.path)).unwrap_or_else(|| own.first().map(|(_, f, _)| target(f)).unwrap_or_default())
}

#[cfg(test)]
#[path = "own_installation_tests.rs"]
mod tests;
