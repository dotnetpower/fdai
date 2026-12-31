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
use super::sha256_hex;
use crate::operational_alert_dispatcher::{alert_id, record_security_alert, AlertSeverity, OperationalAlertEvent};
use fdai_http_runtime::pg_adapter::PgWireClient;
use std::collections::BTreeMap;

pub(crate) const ACTS_ALERT_KIND: &str = "fdai_installation_acts";
/// `<act>@<first second>-<last second>@<resource ID>,...`, written by the installer.
pub(super) const ACTS_ENV: &str = "FDAI_INSTALLATION_ACTS";
/// The clock of the installer can differ this much from the clock of Azure.
const CLOCK_MS: i64 = 15_000;
/// The creation of an AI account takes a minute or two.
const LONGEST_ACT_MS: i64 = 10 * 60_000;
const MOST: usize = 20;

pub(super) const AI_ACCOUNT: &str = "microsoft.cognitiveservices/accounts/write";
pub(super) const AI_MODEL: &str = "microsoft.cognitiveservices/accounts/deployments/write";
pub(super) const LOG_KEY: &str = "microsoft.operationalinsights/workspaces/sharedkeys/action";
pub(super) const PEERING: &str = "microsoft.network/virtualnetworks/virtualnetworkpeerings/write";
pub(super) const ACT_OPERATIONS: &[&str] = &[AI_ACCOUNT, AI_MODEL, LOG_KEY, PEERING];
pub(super) const ACTS: &[(&str, &str)] = &[("ai-account", AI_ACCOUNT), ("ai-model", AI_MODEL), ("log-key", LOG_KEY), ("peering", PEERING)];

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

/// One low alert about acts of the installation, or of one update, that sends no message. `work` stays the same
/// for all reads that show a part of it, so a later part adds to the same alert. `false` when it is not stored.
pub(crate) async fn store_acts(client: &mut PgWireClient, source: &str, place: (&str, String), new: String, work: &str, observed_at: String) -> bool {
    let mut event = acts_alert(source, place, &numbers(&new), work, observed_at);
    // Without the numbers that it showed before, the alert would say too little, so the acts are told as always.
    let Some(mut acts) = acts_in_alert(client, &event, work).await else { return false };
    for (name, n) in numbers(&new) {
        *acts.entry(name).or_default() += n;
    }
    event = acts_alert(source, (&event.subscription_id, event.resource_id.clone()), &acts, work, event.observed_at.clone());
    record_security_alert(client, &event, work).await.stored.is_ok()
}

/// Reads `ai-account:1,peering:2`.
fn numbers(text: &str) -> BTreeMap<String, usize> {
    text.split(',').filter_map(|one| one.rsplit_once(':')).filter_map(|(name, n)| Some((name.to_string(), n.parse().ok()?))).collect()
}

/// How many acts of each kind the stored alert names already.
async fn acts_in_alert(client: &mut PgWireClient, event: &OperationalAlertEvent, work: &str) -> Option<BTreeMap<String, usize>> {
    // fdai-ignore: fdai-ql/rust-sqli-format reason=the id of an alert is 16 characters of a hash
    let sql = format!("SELECT value->>'observation' FROM state_kv WHERE key = 'runtime:operational-alert:{}'", alert_id(event, work));
    let found = client.simple_query(&sql).await.ok()?;
    let text = found.rows.first().and_then(|row| row.first().cloned().flatten()).unwrap_or_default();
    Some(numbers(text.split_once("; acts=").and_then(|(_, rest)| rest.split_once(']')).map_or("", |(acts, _)| acts)))
}

fn acts_alert(source: &str, (subscription, group): (&str, String), acts: &BTreeMap<String, usize>, work: &str, observed_at: String) -> OperationalAlertEvent {
    let is_reading = acts.keys().all(|name| name == "app-secrets");
    let names = acts.iter().map(|(name, n)| format!("{name}:{n}")).collect::<Vec<_>>().join(",");
    OperationalAlertEvent {
        source: source.to_string(),
        alert_kind: String::from(ACTS_ALERT_KIND),
        severity: AlertSeverity::Low,
        subscription_id: subscription.to_string(),
        resource_id: group,
        title: String::from(if is_reading {
            "FDAI read the settings of its own apps during an installation or update"
        } else {
            "The installation of FDAI set up its own resources"
        }),
        summary: format!("Each act was checked against the Activity Log [acts_done={}; acts={names}]", acts.values().sum::<usize>()),
        recommended_guard: None,
        evidence_digest: format!("sha256:{}", sha256_hex(format!("{work}|{names}").as_bytes())),
        observed_at,
    }
}

#[cfg(test)]
#[path = "install_acts_tests.rs"]
mod tests;
