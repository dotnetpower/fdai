// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What the installation of FDAI creates in Azure.
//!
//! An installation creates about twenty resources, changes them until they work together, and deletes a probe
//! and a job of its own. These changes become one low alert that lists them. All of this has to be true, or
//! the change is told as always:
//!
//! - **The place.** The resource is in the resource group of FDAI and of a kind that an installation creates.
//!   A role, a lock, a policy, a public address or a virtual machine never counts.
//! - **The time.** FDAI was being installed. The first step of its database says when that was.
//! - **The account.** In the Activity Log, only the account that installed FDAI touched the resource in that
//!   time, and at least one of its requests was accepted. What Azure does itself does not count as a touch.
//! - **The content.** The change lowers no protection, connects no private endpoint of somebody else and
//!   changes no image. A deleted resource was new when the same account created it in the same installation.
//!
//! The log is waited for ten minutes before a change counts, because the act of somebody else can show later
//! than the one of the installation. The state of the resources is judged by the other rules, whoever made it.

use super::delta_changes::{build_admin_alerts_from_arg_deltas, ParsedArmDeltaChange};
use super::own_update::{Candidate, Log, Verdict, Work, CLOCK_MS, LOG_IS_LATE_MS};
use super::*;
use crate::azure_log_observer::install_roles::Installed;

pub(super) const ALERT_KIND: &str = "fdai_installation_changes";
/// The key of the one alert.
pub(super) const INSTALLATION: &str = "installation";
/// The apps come within some minutes after the database, and checks of the installer follow them.
const AFTER_DATABASE_MS: i64 = 30 * 60_000;

const KINDS: &[&str] = &[
    "microsoft.app/containerapps",
    "microsoft.app/jobs",
    "microsoft.app/managedenvironments",
    "microsoft.cognitiveservices/accounts",
    "microsoft.containerinstance/containergroups",
    "microsoft.containerregistry/registries",
    "microsoft.containerservice/managedclusters",
    "microsoft.dbforpostgresql/flexibleservers",
    "microsoft.keyvault/vaults",
    "microsoft.logic/workflows",
    "microsoft.managedidentity/userassignedidentities",
    "microsoft.network/networksecuritygroups",
    "microsoft.network/privatednszones",
    "microsoft.network/privateendpoints",
    "microsoft.network/virtualnetworks",
    "microsoft.operationalinsights/workspaces",
    "microsoft.storage/storageaccounts",
    "microsoft.web/connections",
];

/// `/providers/<kind>/<name>` below the group, and no part of such a resource.
fn is_of_known_kind(path: &str, group: &str) -> bool {
    let below = path.strip_prefix(group).and_then(|rest| rest.strip_prefix("/providers/"));
    below.and_then(|rest| rest.rsplit_once('/')).is_some_and(|(kind, name)| !name.is_empty() && KINDS.contains(&kind))
}

/// Nothing in the change speaks against the installation. `count` is the number of changes that Azure knows.
fn is_harmless(changes: &Value, count: Option<usize>, group: &str) -> bool {
    let changes = changes.as_object();
    let is_whole = count.is_some_and(|count| count == changes.map_or(0, serde_json::Map::len));
    is_whole
        && changes.into_iter().flatten().all(|(key, change)| {
            let key = key.to_ascii_lowercase();
            let new = change.get("newValue").and_then(Value::as_str).unwrap_or_default().to_ascii_lowercase();
            let is_foreign = key.ends_with("privateendpoint.id") && !new.is_empty() && !new.strip_prefix(group).is_some_and(|rest| rest.starts_with('/'));
            !is_foreign && !key.ends_with(".image")
        })
}

pub(super) fn fits(installed: &Installed, change: &ParsedArmDeltaChange, (path, at_ms): (&str, i64), (changes, count): (&Value, Option<usize>)) -> bool {
    let span = *installed.span_ms.start()..=installed.database_since_ms + AFTER_DATABASE_MS;
    span.contains(&at_ms)
        && change.lowers_protection != Some(true)
        && is_of_known_kind(path, &installed.group)
        && is_harmless(changes, count, &installed.group)
        // The other changes raise no alert, so there is nothing to prove.
        && !build_admin_alerts_from_arg_deltas(std::slice::from_ref(change), |_| true, &Default::default()).is_empty()
}

impl Log<'_> {
    pub(super) fn judge_setup(&self, change: &Candidate, now_ms: i64) -> Verdict {
        let since = *self.installed.span_ms.start();
        if self.others_touched(&change.path, (since, i64::MAX)) {
            return Verdict::Other;
        }
        if now_ms - change.at_ms < LOG_IS_LATE_MS {
            return Verdict::Wait;
        }
        let until = change.at_ms + CLOCK_MS;
        let mut asked = self.acts.iter().filter(|act| act.is_on(&change.path) && act.status == "started" && (since..=until).contains(&act.at_ms));
        let is_proven = if change.kind == "delete" {
            let deleted = asked.clone().find(|act| act.path == change.path && act.operation.ends_with("/delete") && act.correlation == change.correlation);
            deleted.is_some_and(|deleted| {
                let write = deleted.operation.replace("/delete", "/write");
                self.is_accepted(deleted) && self.last_start(&write, &change.path, (since, deleted.at_ms)).is_some_and(|made| self.made_new(made))
            })
        } else {
            asked.any(|act| self.is_accepted(act))
        };
        if is_proven { Verdict::Own(Work::Installation) } else { Verdict::Other }
    }
}
