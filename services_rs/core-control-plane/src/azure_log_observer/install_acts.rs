// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What an installation of FDAI does besides giving roles: it creates an AI account and a model, connects
//! its network with the hub, and reads the key of its own workspace once.
//!
//! Azure does not record the requests of these operations, so what was asked for cannot be read. The
//! installer therefore writes down each act when it did it: which resource, and from which second to which.
//! An act counts as its own only when the Activity Log shows, for exactly this resource and these seconds,
//! one request of the account that installed, with one success, and nothing else.
//!
//! Somebody who holds the account of the installer cannot hide behind this. A second act on the same
//! resource at that time makes both of them critical, and an act at any other time or on any other resource
//! is judged as always. The settings of the resources are checked by the other rules, whoever made them.

use super::install_roles::{Done, InstallRecord, Installation, Own, Place};
use crate::operational_alert_dispatcher::{AlertSeverity, OperationalAlertEvent};

pub(crate) const ACTS_ALERT_KIND: &str = "fdai_installation_acts";
/// `<act>@<first second>-<last second>@<resource ID>,...`, written by the installer.
pub(super) const ACTS_ENV: &str = "FDAI_INSTALLATION_ACTS";
/// The clock of the installer can differ this much from the clock of Azure.
const CLOCK_MS: i64 = 15_000;
/// The creation of an AI account takes a minute or two.
const LONGEST_ACT_MS: i64 = 10 * 60_000;
const MOST: usize = 20;

const AI_ACCOUNT: &str = "microsoft.cognitiveservices/accounts/write";
const AI_MODEL: &str = "microsoft.cognitiveservices/accounts/deployments/write";
const LOG_KEY: &str = "microsoft.operationalinsights/workspaces/sharedkeys/action";
const PEERING: &str = "microsoft.network/virtualnetworks/virtualnetworkpeerings/write";
pub(super) const ACT_OPERATIONS: &[&str] = &[AI_ACCOUNT, AI_MODEL, LOG_KEY, PEERING];
const ACTS: &[(&str, &str)] = &[("ai-account", AI_ACCOUNT), ("ai-model", AI_MODEL), ("log-key", LOG_KEY), ("peering", PEERING)];

/// One act that the installer wrote down.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Declared {
    act: &'static str,
    operation: &'static str,
    path: String,
    from_ms: i64,
    to_ms: i64,
}

impl Declared {
    /// What cannot be read is left out, so its alerts stay.
    pub(super) fn read(text: &str) -> Vec<Self> {
        text.split(',').take(MOST).filter_map(Self::one).collect()
    }

    fn one(text: &str) -> Option<Self> {
        let mut parts = text.trim().splitn(3, '@');
        let (name, span, path) = (parts.next()?, parts.next()?, parts.next()?);
        let (act, operation) = ACTS.iter().find(|(act, _)| *act == name)?;
        let (from, to) = span.split_once('-')?;
        let ms = |seconds: &str| seconds.parse::<i64>().ok().filter(|s| *s > 0).and_then(|s| s.checked_mul(1_000));
        let (from_ms, to_ms) = (ms(from)?, ms(to)?);
        let is_short = (0..=LONGEST_ACT_MS).contains(&(to_ms - from_ms));
        is_short.then(|| Self { act, operation, path: path.trim_end_matches('/').to_ascii_lowercase(), from_ms, to_ms })
    }

    fn holds(&self, at_ms: i64) -> bool {
        (self.from_ms - CLOCK_MS..=self.to_ms + CLOCK_MS).contains(&at_ms)
    }
}

fn is_peering(path: &str) -> bool {
    let steps: Vec<&str> = path.split('/').collect();
    matches!(steps.as_slice(), ["", "subscriptions", _, "resourcegroups", _, "providers", "microsoft.network", "virtualnetworks", net, "virtualnetworkpeerings", name]
        if !net.is_empty() && !name.is_empty())
}

impl Installation {
    /// `of` holds all records of one operation on one resource.
    pub(super) fn act_done(&self, records: &[&InstallRecord], of: &[usize]) -> Option<Done> {
        let one = records[*of.first()?];
        let mut declared = self.declared.iter().filter(|act| act.operation == one.operation && act.path == one.path);
        let declared = declared.next().filter(|_| declared.next().is_none())?;
        let is_own_place = match declared.operation {
            AI_ACCOUNT => self.is_place(Place::Own("microsoft.cognitiveservices/accounts", ""), &one.path),
            AI_MODEL => self.is_place(Place::Own("microsoft.cognitiveservices/accounts", "deployments"), &one.path),
            LOG_KEY => self.is_place(Place::Own("microsoft.operationalinsights/workspaces", ""), &one.path),
            // The hub can be in another subscription.
            _ => is_peering(&one.path),
        };
        let during: Vec<usize> = of.iter().copied().filter(|at| declared.holds(records[*at].at_ms)).collect();
        let with = |status: &str| -> Vec<usize> { during.iter().copied().filter(|at| records[*at].status == status).collect() };
        let (asked, done) = (with("started"), with("succeeded"));
        let (&[asked], &[done]) = (asked.as_slice(), done.as_slice()) else { return None };
        let is_one_request = !records[asked].correlation.is_empty()
            && records[asked].at_ms <= records[done].at_ms
            && during.iter().all(|at| {
                let record = records[*at];
                record.correlation == records[asked].correlation
                    && record.by == self.installer
                    && matches!(record.status.as_str(), "started" | "accepted" | "succeeded")
            });
        let is_in_time = self.span_ms().contains(&records[asked].at_ms) && self.span_ms().contains(&records[done].at_ms);
        (is_own_place && is_one_request && is_in_time).then(|| Done::new(Own::Act(declared.act), records, &during, done))
    }
}

/// One low alert about acts of the installation. It sends no message.
pub(crate) fn acts_alert(
    source: &str,
    (subscription, group): (&str, String),
    (count, names): (usize, &str),
    evidence_digest: String,
    observed_at: String,
) -> OperationalAlertEvent {
    OperationalAlertEvent {
        source: source.to_string(),
        alert_kind: String::from(ACTS_ALERT_KIND),
        severity: AlertSeverity::Low,
        subscription_id: subscription.to_string(),
        resource_id: group,
        title: String::from("The installation of FDAI set up its own resources"),
        summary: format!("Each act was checked against the Activity Log and what the installer wrote down [acts_done={count}; acts={names}]"),
        recommended_guard: None,
        evidence_digest,
        observed_at,
    }
}

#[cfg(test)]
#[path = "install_acts_tests.rs"]
mod tests;
