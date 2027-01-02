// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What an installation or an update of FDAI does without a note of the installer.
//!
//! - **Creating its key vault, storage, database and network rules.** The account that installed FDAI writes
//!   them in the resource group of FDAI, while FDAI is being installed, and nobody else writes them in that
//!   time. What the write sets is judged elsewhere: a setting that lowers protection, or a rule that opens a
//!   port, has an alert of its own whoever made it.
//! - **Reading the settings of its own apps.** The Azure CLI lists the secrets of an app each time it changes
//!   the app. Such a reading counts only when the same account wrote the same app from the same address up to
//!   ten minutes before, during the installation, or when an update runs from that address.
//!
//! An update begins when the account of the installer creates one of the two jobs of an update as a new job,
//! and ends with its last step. The reading comes some minutes before the job, so it waits a quarter of an
//! hour for the job before it is told. After an installation or an update, every reading is told as always.
//!
//! The update agent does the same with its own account. The installer named the object ID of that account, so
//! another account with such a name proves nothing. The agent creates only the job for the database, and reads
//! the settings right before it.
//!
//! When the agent brings a license, it reads the settings of Core and writes Core seconds later. Any use of
//! its account could do that. The proof is that Core then accepted a license that the issuer signed, which
//! Core keeps with the time, and only once.

use super::install_roles::{Done, InstallRecord, Installation, Own, Place};
use std::collections::BTreeMap;

const VAULT: &str = "microsoft.keyvault/vaults/write";
const STORAGE: &str = "microsoft.storage/storageaccounts/write";
const RULES: &str = "microsoft.network/networksecuritygroups/write";
const DATABASE: &str = "microsoft.dbforpostgresql/flexibleservers/write";
pub(crate) const APP_SECRETS: &str = "microsoft.app/containerapps/listsecrets/action";
const APP_WRITE: &str = "microsoft.app/containerapps/write";
const JOB_WRITE: &str = "microsoft.app/jobs/write";
const JOB_DELETE: &str = "microsoft.app/jobs/delete";

const SETUP: &[(&str, &str, &str)] = &[
    (VAULT, "microsoft.keyvault/vaults", "key-vault"),
    (STORAGE, "microsoft.storage/storageaccounts", "storage"),
    (RULES, "microsoft.network/networksecuritygroups", "network-rules"),
    (DATABASE, "microsoft.dbforpostgresql/flexibleservers", "database"),
];
/// They prove other acts and are none themselves.
const AROUND: &[&str] = &[APP_WRITE, JOB_WRITE, JOB_DELETE];
/// Names in `update-console-azure.sh` and `lib/pull-check.sh`.
pub(crate) const UPDATE_JOBS: [&str; 2] = ["caj-fdai-update-pull", "caj-fdai-update-migrate"];

const MINUTE_MS: i64 = 60_000;
/// The apps come within some minutes after the database, and checks of the installer follow them.
pub(crate) const AFTER_DATABASE_MS: i64 = 30 * MINUTE_MS;
pub(crate) const LONGEST_UPDATE_MS: i64 = 180 * MINUTE_MS;
/// An update copies the images between its first reading and its first job.
const BEFORE_JOB_MS: i64 = 10 * MINUTE_MS;
/// The agent copies nothing between its reading and its job.
const AGENT_BEFORE_JOB_MS: i64 = MINUTE_MS;
/// The agent reads the settings of Core and writes Core with its next request.
const LICENSE_WRITE_MS: i64 = 15_000;
/// Core starts again with the license and accepts it.
const LICENSE_ACCEPTED_MS: i64 = 10 * MINUTE_MS;
/// Two steps of an update follow each other this closely.
const NEXT_STEP_MS: i64 = 5 * MINUTE_MS;
const CLOCK_MS: i64 = 15_000;
/// The time for the job, and the delay of the log.
pub(crate) const WAIT_MS: i64 = 15 * MINUTE_MS;

/// The name and the kind of resource of an act that needs no note.
pub(super) fn act_of(operation: &str) -> Option<(&'static str, &'static str)> {
    if operation == APP_SECRETS {
        return Some(("app-secrets", "microsoft.app/containerapps"));
    }
    SETUP.iter().find(|(known, ..)| *known == operation).map(|(_, kind, name)| (*name, *kind))
}

pub(super) fn is_known(operation: &str) -> bool {
    operation == APP_SECRETS || is_around(operation) || SETUP.iter().any(|(known, ..)| *known == operation)
}

pub(super) fn is_around(operation: &str) -> bool {
    AROUND.contains(&operation)
}

/// One update of FDAI: by which account, from which address, and between which times.
struct Update<'a> {
    first: &'a str,
    by: &'a str,
    ip: &'a str,
    span_ms: std::ops::RangeInclusive<i64>,
}

impl Installation {
    fn setup_ms(&self) -> std::ops::RangeInclusive<i64> {
        *self.span_ms().start()..=self.database_since_ms + AFTER_DATABASE_MS
    }

    /// `of` holds all records of one operation on one resource.
    pub(super) fn setup_done(&self, records: &[&InstallRecord], of: &[usize]) -> Vec<Done> {
        let Some(one) = of.first().map(|at| records[*at]) else { return Vec::new() };
        let Some((_, kind, name)) = SETUP.iter().find(|(operation, ..)| *operation == one.operation) else { return Vec::new() };
        let span = self.setup_ms();
        let is_touched = of.iter().any(|at| span.contains(&records[*at].at_ms) && records[*at].by != self.installer);
        if is_touched || !self.is_place(Place::Own(kind, ""), &one.path) {
            return Vec::new();
        }
        // Azure can log the end of one request twice, with ten minutes between.
        let ends = requests(records, of).into_iter().flat_map(|all| {
            let ends: Vec<usize> = all.iter().copied().filter(|at| records[*at].status == "succeeded" && span.contains(&records[*at].at_ms)).collect();
            ends.into_iter().map(move |end| (all.clone(), end))
        });
        ends.map(|(all, end)| Done::new(Own::Act(name), records, &all, end)).collect()
    }

    /// The readings that belong to the installation or an update, and those that an update can still explain.
    pub(super) fn secrets_read(&self, records: &[&InstallRecord], of: &[usize], now_ms: i64) -> (Vec<Done>, Vec<Done>) {
        let (mut own, mut open) = (Vec::new(), Vec::new());
        let Some(one) = of.first().map(|at| records[*at]) else { return (own, open) };
        if !self.is_place(Place::Own("microsoft.app/containerapps", ""), &one.path) {
            return (own, open);
        }
        let mut updates = self.updates(records, &self.installer, &UPDATE_JOBS, BEFORE_JOB_MS);
        let agent = self.update_agent();
        if let Some(agent) = agent {
            updates.extend(self.updates(records, agent, &UPDATE_JOBS[1..], AGENT_BEFORE_JOB_MS));
        }
        for all in requests(records, of) {
            let of_status = |status: &str| all.iter().copied().find(|at| records[*at].status == status);
            let (Some(asked), Some(end)) = (of_status("started").map(|at| records[at]), of_status("succeeded")) else { continue };
            let is_ours = asked.by == self.installer || Some(asked.by.as_str()) == agent;
            if asked.ip.is_empty() || !is_ours || !all.iter().all(|at| records[*at].by == asked.by && records[*at].ip == asked.ip) {
                continue;
            }
            let mut act = Done::new(Own::Act("app-secrets"), records, &all, end);
            if let Some(update) = updates.iter().find(|update| update.by == asked.by && update.ip == asked.ip && update.span_ms.contains(&asked.at_ms)) {
                act.update = Some(update.first.to_string());
                own.push(act);
            } else if let Some(write) = self.brought_license(records, asked) {
                act.update = Some(write.correlation.clone());
                own.push(act);
            } else if self.setup_ms().contains(&asked.at_ms) && self.just_wrote(records, asked) {
                own.push(act);
            } else if now_ms - asked.at_ms < WAIT_MS {
                open.push(act);
            }
        }
        (own, open)
    }

    /// The write of Core with which the agent brought the license that Core then accepted.
    fn brought_license<'a>(&self, records: &[&'a InstallRecord], reading: &InstallRecord) -> Option<&'a InstallRecord> {
        let (core, accepted_ms) = (self.core_app.as_deref()?, self.license_accepted_ms?);
        let is_core = reading.path == format!("{}/providers/microsoft.app/containerapps/{core}", self.group);
        if !is_core || Some(reading.by.as_str()) != self.update_agent() {
            return None;
        }
        records.iter().copied().find(|record| {
            record.operation == APP_WRITE
                && record.status == "started"
                && !record.correlation.is_empty()
                && record.path == reading.path
                && record.by == reading.by
                && record.ip == reading.ip
                && (reading.at_ms..=reading.at_ms + LICENSE_WRITE_MS).contains(&record.at_ms)
                && (record.at_ms..=record.at_ms + LICENSE_ACCEPTED_MS).contains(&accepted_ms)
        })
    }

    fn just_wrote(&self, records: &[&InstallRecord], reading: &InstallRecord) -> bool {
        records.iter().any(|record| {
            record.operation == APP_WRITE
                && record.status == "started"
                && record.path == reading.path
                && record.by == self.installer
                && record.ip == reading.ip
                && (reading.at_ms - BEFORE_JOB_MS..=reading.at_ms).contains(&record.at_ms)
        })
    }

    /// The updates that the account `by` did with one of `jobs`, each from `before_ms` ahead of its first job.
    fn updates<'a>(&self, records: &[&'a InstallRecord], by: &str, jobs: &[&str], before_ms: i64) -> Vec<Update<'a>> {
        let is_job = |path: &str| jobs.iter().any(|name| path == format!("{}/providers/microsoft.app/jobs/{name}", self.group));
        let is_app = |path: &str| self.is_place(Place::Own("microsoft.app/containerapps", ""), path);
        let mut steps: Vec<&InstallRecord> = records
            .iter()
            .copied()
            .filter(|record| record.status == "started" && record.by == by && !record.ip.is_empty())
            // An update needs an FDAI that runs already.
            .filter(|record| record.at_ms > self.database_since_ms)
            .filter(|record| if record.operation == APP_WRITE { is_app(&record.path) } else { is_around(&record.operation) && is_job(&record.path) })
            .collect();
        steps.sort_by_key(|record| record.at_ms);
        let is_new = |job: &InstallRecord| {
            job.operation == JOB_WRITE
                && !job.correlation.is_empty()
                && records.iter().any(|one| one.correlation == job.correlation && one.operation == JOB_WRITE && one.status == "accepted" && one.is_new)
        };
        let mut found: Vec<Update<'a>> = Vec::new();
        for (at, first) in steps.iter().enumerate().filter(|(_, step)| is_new(step)) {
            if found.iter().any(|update| update.ip == first.ip && update.span_ms.contains(&first.at_ms)) {
                continue;
            }
            let mut end = first.at_ms;
            for step in steps[at..].iter().filter(|step| step.ip == first.ip) {
                if step.at_ms - end <= NEXT_STEP_MS && step.at_ms - first.at_ms <= LONGEST_UPDATE_MS {
                    end = step.at_ms;
                }
            }
            found.push(Update { first: &first.correlation, by: &first.by, ip: &first.ip, span_ms: first.at_ms - before_ms..=end + CLOCK_MS });
        }
        found
    }
}

/// The records of each request that ended well. A failure proves nothing.
fn requests(records: &[&InstallRecord], of: &[usize]) -> Vec<Vec<usize>> {
    let mut by_request: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for at in of.iter().copied().filter(|at| !records[*at].correlation.is_empty()) {
        by_request.entry(&records[at].correlation).or_default().push(at);
    }
    let is = |at: &usize, known: &[&str]| known.contains(&records[*at].status.as_str());
    by_request.into_values().filter(|all| all.iter().all(|at| is(at, &["started", "accepted", "succeeded"])) && all.iter().any(|at| is(at, &["succeeded"]))).collect()
}

#[cfg(test)]
#[path = "install_steps_tests.rs"]
mod tests;
