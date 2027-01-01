// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What an update of FDAI, or a check for one, changes in Azure. `own_setup` does the same for an installation.
//!
//! An update creates two jobs that run for some minutes, deletes them, and gives the three apps new images. These
//! changes become one low alert. Everything below has to be true, or the change is told as always:
//!
//! - **The place.** The resource is a job or an app in the resource group of FDAI.
//! - **The account.** The Activity Log names the account that installed FDAI as the only one that touched the
//!   resource since the update began. It is known by its object ID, not by its name.
//! - **The time.** An update begins when that account creates one of its two jobs. A deleted job was new when
//!   that same account created it, so nothing older is lost. An app changed at most three hours after it.
//! - **The content.** An app got nothing but new images from the same repository, and each of them has the
//!   signature of an FDAI release. An older app may also learn the name of the database that Core uses already.
//!   A return to a tag, any other setting or an unsigned image is no update.
//! - **The version.** Each new image states a higher version than the one before. The signature covers it.
//!
//! When the same account puts an older signed version back, that is told as one high alert with both versions,
//! whether an update ran or not. When a version is unknown, the change is told as always.
//!
//! An update needs an FDAI that runs already. So the jobs of an older FDAI in the same resource group say
//! nothing about an installation after them.
//!
//! The updater leaves no note for this. A note that this account writes would prove no more than the log
//! does. The log shows an act some minutes late, so a change that fits is held for up to ten minutes.
//!
//! The log is read for the changed resources and not for the whole group, so a crowd of other acts in the
//! same group does not matter. A change whose log cannot be read is held for up to fifteen minutes, and then
//! it is told as always.

use super::delta_changes::{deterministic_arg_change_node_id, parse_arg_delta_change_rows_bounded};
use super::own_setup::{self, INSTALLATION};
use super::*;
use crate::azure_log_observer::defender_protection::{prove, ProtectionWrite};
use crate::azure_log_observer::install_roles::{installed, Installed};
use crate::azure_log_observer::install_steps::{LONGEST_UPDATE_MS, UPDATE_JOBS};
use crate::mandatory_monitoring_observer::activity_log_direct::{read_resource_events, ReadPage};
use crate::mandatory_monitoring_observer::collectors::format_iso_utc;
use crate::mandatory_monitoring_observer::telemetry_source::SourceFuture;
use crate::operational_alert_dispatcher::{alert_id, record_security_alert, send_security_alert, AlertSeverity, OperationalAlertEvent};
use crate::subscription_shield_collector::parse_iso8601_utc_ms;
use fdai_http_runtime::image_signature::{expected_signer, release_version, signed_version, SignatureError};
use fdai_http_runtime::registry_image::{is_digest, parse_reference, pull_token};
use std::sync::{Mutex, PoisonError};

pub(super) const ALERT_KIND: &str = "fdai_installation_update";
pub(super) const RETURN_KIND: &str = "fdai_installation_downgrade";
const PULL_JOB: &str = UPDATE_JOBS[0];
const MIGRATION_JOB: &str = UPDATE_JOBS[1];
const JOB_WRITE: &str = "microsoft.app/jobs/write";
const JOB_DELETE: &str = "microsoft.app/jobs/delete";
const APP_WRITE: &str = "microsoft.app/containerapps/write";
const SETTING: &str = "properties.template.containers[0].env[";
const DATABASE_SETTING: &str = "FDAI_DATABASE_HOST";
/// The apps that go back to an older version within this time share one alert.
const LONGEST_RETURN_MS: i64 = 30 * 60_000;
/// The log is late. This must stay shorter than the overlap of two reads of the changes.
pub(super) const LOG_IS_LATE_MS: i64 = 10 * 60_000;
/// So long a change waits for a log that cannot be read. A part of the installation is judged after
/// `LOG_IS_LATE_MS`, so it gets a few more tries. It must stay shorter than that overlap, too.
const LOG_IS_UNREAD_MS: i64 = 15 * 60_000;
/// So many resources are read at once.
const READS_AT_ONCE: usize = 4;
/// The two sources can date the same act a little differently.
pub(super) const CLOCK_MS: i64 = 60_000;
const READ_LIMIT: Duration = Duration::from_secs(25);
const CALL_LIMIT: Duration = Duration::from_secs(10);
const MOST_REMEMBERED: usize = 4_096;
/// An alert lists at most this many changes. The history has all of them.
const MOST_LISTED: usize = 200;
/// What Azure and its policies do on their own to a resource that somebody creates or connects.
const BY_AZURE: &[&str] = &[
    "/privateendpointconnectionproxies/",
    "/serviceassociationlinks/",
    "microsoft.managedidentity/identitychanges/",
    "microsoft.insights/diagnosticsettings/",
    "microsoft.authorization/policies/",
];

/// Registry, repository, and digest or tag.
type Image = (String, String, String);
type Version = [u64; 3];

/// What the registry proves about an image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Proof {
    /// An FDAI release of this version.
    Release(Version),
    /// No signature of an FDAI release, or no version.
    Nothing,
    /// The registry could not be read now.
    Unknown,
}

/// The image of an app before and after a change.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Swap {
    before: Image,
    after: Image,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Direction {
    Up,
    Down { from: Version, to: Version },
    Unproven,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum What {
    JobDeleted,
    AppChanged { swaps: Vec<Swap> },
}

/// What a change belongs to. Each one has an alert of its own.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Work {
    Installation,
    /// The correlation of the first job.
    Update(String),
    /// `since` is the correlation of the first app that changed.
    Return { from: Version, to: Version, since: String },
}

impl Work {
    /// The key of the alert.
    fn key(&self) -> String {
        match self {
            Self::Installation => String::from(INSTALLATION),
            Self::Update(first) => first.clone(),
            Self::Return { from, to, since } => format!("return:{}:{}:{since}", written(*from), written(*to)),
        }
    }
}

/// A change that looks like a part of an update or of the installation. Nothing is proven yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Candidate {
    /// The ID under which the change is stored.
    id: String,
    pub(super) path: String,
    pub(super) at_ms: i64,
    /// `create`, `update` or `delete`
    pub(super) kind: String,
    pub(super) correlation: String,
    /// Set when it looks like a part of an update.
    what: Option<What>,
    /// It looks like a part of the installation.
    is_setup: bool,
}

/// One record of the Activity Log. All texts are in lower case.
#[derive(Clone, Debug, Default)]
pub(super) struct Act {
    pub(super) operation: String,
    pub(super) status: String,
    detail: String,
    pub(super) at_ms: i64,
    pub(super) path: String,
    pub(super) by: String,
    pub(super) correlation: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Verdict {
    Own(Work),
    /// Everything that is known fits, but the log does not show all of it yet.
    Wait,
    Other,
}

/// The stored changes that belong to an update of FDAI.
#[derive(Clone, Debug, Default)]
pub(super) struct OwnUpdates {
    own: BTreeSet<String>,
    held: BTreeSet<String>,
}

impl OwnUpdates {
    pub(super) fn has(&self, change: &str) -> bool {
        self.own.contains(change)
    }

    /// The change is neither told nor stored in this round.
    pub(super) fn waits(&self, change: &str) -> bool {
        self.held.contains(change)
    }

    /// Nothing is decided without the log that a change needs. Such a change waits, and is told when the log
    /// stays unread for too long.
    fn is_readable(&mut self, change: &Candidate, unread: &BTreeMap<String, String>, group: &str, now_ms: i64) -> bool {
        let needs_jobs = change.what.is_some();
        let is_unread = unread.contains_key(&change.path) || (needs_jobs && UPDATE_JOBS.iter().any(|name| unread.contains_key(&job_path(group, name))));
        if is_unread && now_ms - change.at_ms < LOG_IS_UNREAD_MS {
            self.held.insert(change.id.clone());
        }
        !is_unread
    }
}

fn is_in(path: &str, kind: &str, group: &str) -> bool {
    let below = path.strip_prefix(group).and_then(|rest| rest.strip_prefix("/providers/microsoft.app/"));
    below.and_then(|rest| rest.strip_prefix(kind)).is_some_and(|name| !name.is_empty() && !name.contains('/'))
}

fn job_path(group: &str, name: &str) -> String {
    format!("{group}/providers/microsoft.app/jobs/{name}")
}

fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or_default()
}

fn written([major, minor, patch]: Version) -> String {
    format!("{major}.{minor}.{patch}")
}

/// An image with its digest, or with its tag when it has no digest.
fn image_of(text: &str) -> Option<Image> {
    if text.contains('@') {
        return parse_reference(text);
    }
    let (host, rest) = text.trim().split_once('/')?;
    let (repository, tag) = rest.split_once(':')?;
    let is_plain = |part: &str, more: &[u8]| !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b) || more.contains(&b));
    let valid = is_plain(host, b":") && is_plain(repository, b"/") && is_plain(tag, b"");
    valid.then(|| (host.to_string(), repository.to_string(), tag.to_string()))
}

/// Whether the images went to a higher or a lower version. One that went down decides.
fn direction(swaps: &[Swap], proof: &dyn Fn(&Image) -> Proof) -> Direction {
    let mut pairs = Vec::new();
    let mut is_unknown = false;
    for Swap { before, after } in swaps {
        // Every change to a tag is told, so the tag that was there says what an installation began with.
        let old = if is_digest(&before.2) { proof(before) } else { release_version(&before.2).map_or(Proof::Nothing, Proof::Release) };
        match (old, proof(after)) {
            (Proof::Nothing, _) | (_, Proof::Nothing) => return Direction::Unproven,
            (Proof::Release(old), Proof::Release(new)) => pairs.push((old, new, is_digest(&after.2))),
            _ => is_unknown = true,
        }
    }
    if is_unknown {
        return Direction::Unknown;
    }
    let down = pairs.iter().filter(|(old, new, _)| new < old);
    if let (Some(from), Some(to)) = (down.clone().map(|pair| pair.0).max(), down.map(|pair| pair.1).min()) {
        return Direction::Down { from, to };
    }
    if pairs.iter().all(|(old, new, is_fixed)| new > old && *is_fixed) { Direction::Up } else { Direction::Unproven }
}

/// `a[<number>]b`
fn is_item(key: &str, before: &str, after: &str) -> bool {
    let number = key.strip_prefix(before).and_then(|rest| rest.strip_suffix(after));
    number.is_some_and(|number| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
}

/// The new images of an app when nothing else changed. `database` is the host that this Core uses.
fn only_images(changes: &Value, count: Option<usize>, database: &str) -> Option<Vec<Swap>> {
    const FOLLOWS: &[&str] = &[
        "properties.latestReadyRevisionName",
        "properties.latestRevisionFqdn",
        "properties.latestRevisionName",
        "properties.provisioningState",
    ];
    let changes = changes.as_object().filter(|changes| !changes.is_empty() && Some(changes.len()) == count)?;
    let mut swaps = Vec::new();
    for (key, change) in changes {
        if FOLLOWS.contains(&key.as_str()) || key.starts_with("tags.fdai:baseline") {
            continue;
        }
        let text = |side: &str| change.get(side).and_then(Value::as_str);
        let setting = key.strip_prefix(SETTING).and_then(|rest| rest.split_once("]."));
        // An update tells an older app the name of the database. It must be the one that Core uses already.
        let names_database = setting.is_some_and(|(at, _)| {
            let new = |part: &str| {
                let one = changes.get(&format!("{SETTING}{at}].{part}"));
                one.filter(|one| one.get("previousValue").is_none_or(Value::is_null)).and_then(|one| one.get("newValue")).and_then(Value::as_str)
            };
            new("name") == Some(DATABASE_SETTING) && !database.is_empty() && new("value") == Some(database)
        });
        if names_database && setting.is_some_and(|(_, part)| matches!(part, "name" | "value")) {
            continue;
        }
        // The Console keeps the image of the Core in a setting.
        let is_setting = is_item(key, SETTING, "].value");
        if !is_setting && !is_item(key, "properties.template.containers[", "].image") {
            return None;
        }
        let (before, after) = (image_of(text("previousValue")?)?, image_of(text("newValue")?)?);
        let is_azure = after.0.ends_with(".azurecr.io") || (cfg!(test) && after.0.starts_with("127.0.0.1:"));
        if !is_azure || (&before.0, &before.1) != (&after.0, &after.1) {
            return None;
        }
        swaps.push(Swap { before, after });
    }
    Some(swaps)
}

/// The changes in `rows` that look like a part of an update or of the installation.
fn candidates(rows: &[Value], installed: &Installed, database: &str) -> Vec<Candidate> {
    let group = installed.group.as_str();
    let mut found: BTreeMap<String, Option<Candidate>> = BTreeMap::new();
    for row in rows {
        let text = |key: &str| row.get(key).and_then(Value::as_str).unwrap_or_default().trim().to_ascii_lowercase();
        let path = text("targetResourceId").trim_end_matches('/').to_string();
        if !path.strip_prefix(group).is_some_and(|rest| rest.starts_with('/')) {
            continue;
        }
        let Some(parsed) = parse_arg_delta_change_rows_bounded(std::slice::from_ref(row), "", 1).0.pop() else { continue };
        let id = deterministic_arg_change_node_id(&parsed);
        let count = row.get("changesCount").and_then(Value::as_u64).and_then(|n| usize::try_from(n).ok());
        let (kind, correlation) = (text("changeType"), text("correlationId"));
        let what = match kind.as_str() {
            "delete" if is_in(&path, "jobs/", group) && UPDATE_JOBS.contains(&name_of(&path)) && !correlation.is_empty() => Some(What::JobDeleted),
            "update" if is_in(&path, "containerapps/", group) && parsed.lowers_protection != Some(true) => {
                only_images(&row["changes"], count, database).map(|swaps| What::AppChanged { swaps })
            }
            _ => None,
        };
        let candidate = parse_iso8601_utc_ms(&parsed.change_time_iso).and_then(|at_ms| {
            let is_setup = own_setup::fits(installed, &parsed, (&path, at_ms), (&row["changes"], count));
            (what.is_some() || is_setup).then(|| Candidate { id: id.clone(), path, at_ms, kind, correlation, what, is_setup })
        });
        // Two changes with one ID are stored as one, so both have to fit.
        found.entry(id).and_modify(|known| *known = known.take().filter(|known| Some(known) == candidate.as_ref())).or_insert(candidate);
    }
    found.into_values().flatten().collect()
}

impl Act {
    /// Reads change nothing, and what Azure does itself follows from another act. Both are left out.
    pub(super) fn read(item: &Value) -> Option<Self> {
        let text = |pointer: &str| item.pointer(pointer).and_then(Value::as_str).unwrap_or_default().trim().to_ascii_lowercase();
        let operation = text("/operationName/value");
        let is_read = ["/read", "/listsecrets/action", "/getauthtoken/action", "/listkeys/action", "/sharedkeys/action"].iter().any(|end| operation.ends_with(end));
        if operation.is_empty() || is_read || BY_AZURE.iter().any(|part| operation.contains(part)) {
            return None;
        }
        Some(Self {
            operation,
            status: text("/status/value"),
            detail: text("/subStatus/value"),
            at_ms: item.get("eventTimestamp").and_then(Value::as_str).and_then(parse_iso8601_utc_ms)?,
            path: text("/resourceId"),
            by: text("/claims/http:~1~1schemas.microsoft.com~1identity~1claims~1objectidentifier"),
            correlation: text("/correlationId"),
        })
    }

    pub(super) fn is_on(&self, path: &str) -> bool {
        self.path.strip_prefix(path).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    }
}

pub(super) struct Log<'a> {
    pub(super) acts: &'a [Act],
    pub(super) installed: &'a Installed,
}

impl Log<'_> {
    pub(super) fn is_accepted(&self, act: &Act) -> bool {
        !act.correlation.is_empty()
            && self.acts.iter().any(|one| {
                one.correlation == act.correlation && one.operation == act.operation && matches!(one.status.as_str(), "accepted" | "succeeded")
            })
    }

    /// Azure said that the resource did not exist before.
    pub(super) fn made_new(&self, act: &Act) -> bool {
        let is_new = |one: &&Act| one.correlation == act.correlation && one.operation == act.operation && one.detail == "created";
        self.is_accepted(act) && self.acts.iter().any(|one| is_new(&one))
    }

    /// The last start of `operation` on `path` between two times.
    pub(super) fn last_start(&self, operation: &str, path: &str, (from, to): (i64, i64)) -> Option<&Act> {
        let fits = |act: &&Act| act.operation == operation && act.status == "started" && act.path == path && (from..=to).contains(&act.at_ms);
        self.acts.iter().filter(fits).max_by_key(|act| act.at_ms)
    }

    pub(super) fn others_touched(&self, path: &str, (from, to): (i64, i64)) -> bool {
        self.acts.iter().any(|act| act.is_on(path) && (from..=to).contains(&act.at_ms) && act.by != self.installed.by)
    }

    /// The last creation of one of the two jobs of an update at most three hours before.
    fn update_start(&self, names: &[&str], at_ms: i64) -> Option<&Act> {
        let start = |name: &&str| self.last_start(JOB_WRITE, &job_path(&self.installed.group, name), ((at_ms - LONGEST_UPDATE_MS).max(self.installed.database_since_ms + 1), at_ms + CLOCK_MS));
        names.iter().filter_map(start).filter(|act| act.by == self.installed.by && self.made_new(act)).max_by_key(|act| act.at_ms)
    }

    /// The pull check comes first, so its job names the update.
    fn first_job<'b>(&'b self, job: &'b Act) -> &'b Act {
        self.update_start(&[PULL_JOB], job.at_ms).unwrap_or(job)
    }

    fn judge(&self, change: &Candidate, now_ms: i64, proof: &dyn Fn(&Image) -> Proof) -> Verdict {
        let update = change.what.as_ref().map(|what| self.judge_update(change, what, now_ms, proof));
        if let Some(Verdict::Own(work)) = update {
            return Verdict::Own(work);
        }
        let setup = if change.is_setup { self.judge_setup(change, now_ms) } else { Verdict::Other };
        if setup == Verdict::Other { update.unwrap_or(Verdict::Other) } else { setup }
    }

    fn judge_update(&self, change: &Candidate, what: &What, now_ms: i64, proof: &dyn Fn(&Image) -> Proof) -> Verdict {
        let not_yet = if now_ms - change.at_ms < LOG_IS_LATE_MS { Verdict::Wait } else { Verdict::Other };
        match what {
            What::JobDeleted => self.judge_job(change, not_yet, now_ms),
            What::AppChanged { swaps } => {
                match direction(swaps, proof) {
                    Direction::Up => {}
                    Direction::Down { from, to } => return self.judge_return(change, (from, to), not_yet),
                    Direction::Unproven => return Verdict::Other,
                    Direction::Unknown => return not_yet,
                }
                let Some(start) = self.update_start(&[PULL_JOB, MIGRATION_JOB], change.at_ms) else {
                    let since = (change.at_ms - LOG_IS_LATE_MS, i64::MAX);
                    return if self.others_touched(&change.path, since) { Verdict::Other } else { not_yet };
                };
                let start = self.first_job(start);
                if self.others_touched(&change.path, (start.at_ms, i64::MAX)) {
                    return Verdict::Other;
                }
                match self.last_start(APP_WRITE, &change.path, (start.at_ms, change.at_ms + CLOCK_MS)) {
                    Some(write) if self.is_accepted(write) => Verdict::Own(Work::Update(start.correlation.clone())),
                    _ => not_yet,
                }
            }
        }
    }

    /// An older version came back. Nobody but the installer may have touched the app since.
    fn judge_return(&self, change: &Candidate, (from, to): (Version, Version), not_yet: Verdict) -> Verdict {
        let Some(write) = self.last_start(APP_WRITE, &change.path, (change.at_ms - LONGEST_RETURN_MS, change.at_ms + CLOCK_MS)) else {
            let since = (change.at_ms - LOG_IS_LATE_MS, i64::MAX);
            return if self.others_touched(&change.path, since) { Verdict::Other } else { not_yet };
        };
        if self.others_touched(&change.path, (write.at_ms, i64::MAX)) {
            return Verdict::Other;
        }
        if !self.is_accepted(write) {
            return not_yet;
        }
        let is_near = |act: &&Act| {
            act.operation == APP_WRITE
                && act.status == "started"
                && act.by == self.installed.by
                && is_in(&act.path, "containerapps/", &self.installed.group)
                && (write.at_ms - LONGEST_RETURN_MS..=write.at_ms).contains(&act.at_ms)
        };
        let first = self.acts.iter().filter(is_near).min_by_key(|act| act.at_ms).unwrap_or(write);
        Verdict::Own(Work::Return { from, to, since: first.correlation.clone() })
    }

    fn judge_job(&self, change: &Candidate, not_yet: Verdict, now_ms: i64) -> Verdict {
        let deleted = |act: &&Act| act.operation == JOB_DELETE && act.status == "started" && act.path == change.path && act.correlation == change.correlation;
        let Some(deleted) = self.acts.iter().find(deleted) else {
            let since = (change.at_ms - LONGEST_UPDATE_MS, now_ms.max(change.at_ms));
            return if self.others_touched(&change.path, since) { Verdict::Other } else { not_yet };
        };
        let before = ((deleted.at_ms - LONGEST_UPDATE_MS).max(self.installed.database_since_ms + 1), deleted.at_ms);
        let Some(made) = self.last_start(JOB_WRITE, &change.path, before) else {
            return if self.others_touched(&change.path, before) { Verdict::Other } else { not_yet };
        };
        if self.others_touched(&change.path, (made.at_ms, deleted.at_ms)) {
            return Verdict::Other;
        }
        if self.made_new(made) && self.is_accepted(deleted) { Verdict::Own(Work::Update(self.first_job(made).correlation.clone())) } else { not_yet }
    }
}

/// What was decided about a change. A read of the changes returns each of them for twenty minutes.
fn remembered() -> std::sync::MutexGuard<'static, BTreeMap<String, bool>> {
    static KNOWN: Mutex<BTreeMap<String, bool>> = Mutex::new(BTreeMap::new());
    KNOWN.lock().unwrap_or_else(PoisonError::into_inner)
}

fn remember(id: &str, is_own: bool) {
    let mut known = remembered();
    if known.len() >= MOST_REMEMBERED {
        known.clear();
    }
    known.insert(id.to_string(), is_own);
}

/// One low alert for each update, and one for the installation. They send no message. A return to an older
/// version is a high alert with a message.
fn alert(installed: &Installed, work: &Work, at_ms: i64, items: &BTreeSet<String>) -> OperationalAlertEvent {
    const BY_INSTALLER: &str = "The account that installed FDAI made these changes. Each one was checked against the Activity Log";
    let (kind, severity, title, text) = match work {
        Work::Installation => {
            (own_setup::ALERT_KIND, AlertSeverity::Low, "The installation of FDAI created its resources", String::from(BY_INSTALLER))
        }
        Work::Update(_) => (
            ALERT_KIND,
            AlertSeverity::Low,
            "FDAI was updated or checked for an update",
            format!("{BY_INSTALLER}, and each new image has the signature of a newer FDAI release"),
        ),
        Work::Return { from, to, .. } => (
            RETURN_KIND,
            AlertSeverity::High,
            "FDAI was returned to an older version",
            // The Console and the messages read the two versions from this sentence.
            format!("FDAI went back from version {} to {}. {BY_INSTALLER}, and each image has the signature of an FDAI release", written(*from), written(*to)),
        ),
    };
    let listed: Vec<&str> = items.iter().take(MOST_LISTED).map(String::as_str).collect();
    OperationalAlertEvent {
        source: String::from("azure_inventory_observer"),
        alert_kind: String::from(kind),
        severity,
        subscription_id: installed.group.split('/').nth(2).unwrap_or_default().to_string(),
        resource_id: installed.group.clone(),
        title: String::from(title),
        summary: format!("{text} [items={}]", listed.join(",")),
        recommended_guard: None,
        evidence_digest: format!("sha256:{}", sha256_hex(work.key().as_bytes())),
        observed_at: format_iso_utc(at_ms),
    }
}

/// `update:microsoft.app/containerapps/<name>`
fn item_of(change: &Candidate, group: &str) -> String {
    let name = change.path.strip_prefix(group).unwrap_or_default().trim_start_matches("/providers/");
    format!("{}:{name}", change.kind)
}

/// The changes that the stored alert lists already. They came with an earlier read.
async fn changes_in_alert(client: &mut PgWireClient, event: &OperationalAlertEvent, key: &str) -> Option<BTreeSet<String>> {
    // fdai-ignore: fdai-ql/rust-sqli-format reason=the id of an alert is 16 characters of a hash
    let sql = format!("SELECT value->>'observation' FROM state_kv WHERE key = 'runtime:operational-alert:{}'", alert_id(event, key));
    let found = client.simple_query(&sql).await.ok()?;
    let text = found.rows.first().and_then(|row| row.first().cloned().flatten()).unwrap_or_default();
    let items = text.split_once("[items=").and_then(|(_, rest)| rest.split_once(']')).map_or("", |(items, _)| items);
    Some(items.split(',').filter(|item| !item.is_empty()).map(str::to_string).collect())
}

/// The resources whose log says who made these changes. A creation of one of the two jobs dates an update,
/// and the apps of FDAI that changed at the same time belong to the same return to an older version.
fn resources_to_read(open: &[Candidate], rows: &[Value], group: &str) -> BTreeSet<String> {
    let mut paths: BTreeSet<String> = open.iter().map(|change| change.path.clone()).collect();
    if open.iter().any(|change| change.what.is_some()) {
        paths.extend(UPDATE_JOBS.iter().map(|name| job_path(group, name)));
    }
    if open.iter().any(|change| matches!(change.what, Some(What::AppChanged { .. }))) {
        let changed = rows.iter().filter_map(|row| row["targetResourceId"].as_str()).map(|id| id.trim().trim_end_matches('/').to_ascii_lowercase());
        paths.extend(changed.filter(|path| is_in(path, "containerapps/", group)));
    }
    paths
}

/// The log of some resources, and those of them whose log could not be read as a whole.
async fn read_log(get: &ReadPage<'_>, paths: &BTreeSet<String>, window: (i64, i64)) -> (Vec<Act>, BTreeMap<String, String>) {
    use futures_util::StreamExt as _;
    let deadline = tokio::time::Instant::now() + READ_LIMIT;
    let read_one = |path: String| async move {
        let mut items: Vec<Value> = Vec::new();
        let read = read_resource_events(get, &path, window, CALL_LIMIT, deadline, &mut |item| items.push(item.clone())).await;
        (path, items, read)
    };
    let reads: Vec<_> = futures_util::stream::iter(paths.iter().cloned().map(read_one)).buffer_unordered(READS_AT_ONCE).collect().await;
    let (mut acts, mut writes, mut unread) = (Vec::new(), Vec::new(), BTreeMap::new());
    for (path, items, read) in reads {
        for item in &items {
            let write = ProtectionWrite::read(item);
            // Azure may add a resource whose name only begins the same way. It has its own read if it matters.
            acts.extend(Act::read(item).filter(|act| act.is_on(&path)).map(|act| (act, write.clone())));
            writes.extend(write);
        }
        if let Err(err) = read {
            unread.insert(path, err);
        }
    }
    // Microsoft Defender for Cloud protects a new AI account by itself. That is no touch of somebody else.
    prove(get, &writes).await;
    let acts = acts.into_iter().filter(|(_, write)| !write.as_ref().is_some_and(ProtectionWrite::is_proven)).map(|(act, _)| act).collect();
    (acts, unread)
}

async fn check_image(identity: &str, (host, repository, image): &Image) -> Proof {
    let check = async {
        let Ok(token) = pull_token(host, repository, identity).await else { return Proof::Unknown };
        match signed_version((host, repository, image), &token, &expected_signer()).await {
            Ok(version) => version.map_or(Proof::Nothing, Proof::Release),
            Err(SignatureError::Unreachable(..)) => Proof::Unknown,
            Err(_) => Proof::Nothing,
        }
    };
    tokio::time::timeout(READ_LIMIT, check).await.unwrap_or(Proof::Unknown)
}

impl AzureInventoryObserverState {
    /// Which of the changes in `rows` belong to an update of FDAI or to its installation. Azure is asked only when one looks like it.
    pub(super) async fn own_updates(&self, pg_cfg: &PgConnectionConfig, arm_base: &str, rows: &[Value]) -> OwnUpdates {
        if rows.is_empty() {
            return OwnUpdates::default();
        }
        let Some(installed) = installed(pg_cfg).await else { return OwnUpdates::default() };
        let mut updates = OwnUpdates::default();
        let mut open = candidates(rows, &installed, &pg_cfg.host);
        open.retain(|change| match remembered().get(&change.id) {
            Some(true) => {
                updates.own.insert(change.id.clone());
                false
            }
            Some(false) => false,
            None => true,
        });
        let Some(first) = open.iter().map(|change| change.at_ms).min() else { return updates };
        let Ok(token) = self.acquire_cached_arm_token(false).await else { return updates };
        let now_ms = current_unix_ms();
        // The first job can be three hours older than an app, and the change is dated after the act.
        let from_ms = first - 2 * LONGEST_UPDATE_MS;
        let get = |path: String| -> SourceFuture<'_, Value> {
            let (url, token) = (format!("{arm_base}{path}"), &token);
            Box::pin(async move { send_arm_json(Method::GET, &url, token, None).await })
        };
        let paths = resources_to_read(&open, rows, &installed.group);
        let (acts, unread) = read_log(&get, &paths, (from_ms, now_ms)).await;
        if let Some(err) = unread.values().next() {
            eprintln!("[azure-inventory-observer] who changed {} of {} resources of FDAI is not known yet: {err}", unread.len(), paths.len());
        }
        open.retain(|change| updates.is_readable(change, &unread, &installed.group, now_ms));
        let swaps = open.iter().flat_map(|change| if let Some(What::AppChanged { swaps }) = &change.what { swaps.as_slice() } else { &[] });
        let images: BTreeSet<&Image> = swaps.flat_map(|swap| [Some(&swap.after), Some(&swap.before).filter(|old| is_digest(&old.2))]).flatten().collect();
        let checked = futures_util::future::join_all(images.iter().map(|image| check_image(&token, image))).await;
        let proofs: BTreeMap<&Image, Proof> = images.into_iter().zip(checked).collect();
        let log = Log { acts: &acts, installed: &installed };
        let mut own: BTreeMap<Work, Vec<&Candidate>> = BTreeMap::new();
        for change in &open {
            match log.judge(change, now_ms, &|image| proofs.get(image).copied().unwrap_or(Proof::Unknown)) {
                Verdict::Own(work) => own.entry(work).or_default().push(change),
                Verdict::Wait => {
                    updates.held.insert(change.id.clone());
                }
                Verdict::Other => remember(&change.id, false),
            }
        }
        updates.own.extend(record(pg_cfg, &installed, &own).await);
        updates
    }
}

/// Stores the alerts, and returns the changes that they tell about. What could not be stored is told as always.
async fn record(pg_cfg: &PgConnectionConfig, installed: &Installed, own: &BTreeMap<Work, Vec<&Candidate>>) -> Vec<String> {
    let mut told = Vec::new();
    if own.is_empty() {
        return told;
    }
    let Ok(mut client) = PgWireClient::checkout_pooled(pg_cfg).await else { return told };
    for (work, changes) in own {
        let key = &work.key();
        let last = changes.iter().map(|change| change.at_ms).max().unwrap_or_default();
        let mut items: BTreeSet<String> = changes.iter().map(|change| item_of(change, &installed.group)).collect();
        // Without the list the alert would lose what it showed before, so these are told as always.
        let Some(before) = changes_in_alert(&mut client, &alert(installed, work, last, &items), key).await else { continue };
        items.extend(before);
        let event = alert(installed, work, last, &items);
        let recorded = record_security_alert(&mut client, &event, key).await;
        if recorded.stored.is_ok() {
            if recorded.is_untold && matches!(work, Work::Return { .. }) {
                send_security_alert(&mut client, &alert_id(&event, key), &event).await;
            }
            for change in changes {
                remember(&change.id, true);
                told.push(change.id.clone());
            }
        }
    }
    PgWireClient::checkin_pooled(pg_cfg, client).await;
    told
}

#[cfg(test)]
#[path = "own_update_tests.rs"]
mod tests;
