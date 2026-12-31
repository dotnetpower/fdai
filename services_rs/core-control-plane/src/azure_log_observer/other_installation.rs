// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Another FDAI that somebody installs in a subscription that this FDAI watches.
//!
//! Its installation gives about thirty roles in a few minutes, and each would be a critical alert. The
//! signed images of FDAI are public, so nothing here can prove that the own organization installs it. The
//! acts therefore share one alert that is as critical as each of them, and it becomes a low alert only when
//! an Owner confirmed this account in this resource group.
//!
//! An act shares the alert only when the Activity Log proves all of this:
//!
//! - One account made the resource group new, not more than three hours ago. So nothing that was there
//!   before can be reached through a role in it.
//! - The same account made the managed identities of the Console, the Operator and Core in this group.
//! - The same account did the act, inside this group: a role from the list of `install_roles` for an
//!   application, or one of the acts of `install_acts` and `install_steps`.
//!
//! Everything else keeps its own critical alert, also after a confirmation: an act outside the group, any
//! other role, any other account, and a role that reads the whole subscription.

use super::activity_window::{now_ms, scope_of};
use super::install_acts::{ACTS, AI_ACCOUNT, AI_MODEL, LOG_KEY, PEERING};
use super::install_roles::{is_object_id, is_place_in, one_request, principal_and_role, Done, InstallRecord, Own, Place, ASSIGNMENT, ROLES, WRITE};
use super::persistence::Left;
use super::{install_steps, scope_group, sha256_hex, ActivityLogEventItem};
use crate::operational_alert_dispatcher::{
    alert_id, record_security_alert, reopen_security_alert, send_security_alert, AlertSeverity, OperationalAlertEvent,
};
use crate::realtime_admin_alert_bridge::{dispatch_beside_webhooks, AdminAlertSignal};
use crate::subscription_shield_collector::parse_iso8601_utc_ms;
use fdai_domain_core::other_installation::{installation_id, is_confirmed, CONFIRMED_KEY_PREFIX, INSTALLATION_KEY_PREFIX};
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};

pub(crate) const ALERT_KIND: &str = "fdai_other_installation";
const LONGEST_MS: i64 = 3 * 60 * 60_000;
/// Every installation of FDAI has an identity for each of these.
const PARTS: &[&str] = &["console", "operator", "core"];
/// Rows are kept a little longer than a confirmation can last.
const KEEP_MS: i64 = 40 * 24 * 60 * 60_000;
const MOST: usize = 200;
/// An installation has about forty. More of them no longer look like one.
const MOST_ACTS: usize = 80;
const MOVE: &str = "microsoft.resources/subscriptions/resourcegroups/moveresources/action";

/// Two readers of the Activity Log add to the same row.
static WRITING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    NewGroup,
    /// The group is being deleted.
    Gone,
    Identity(&'static str),
    /// Something that existed before may have come into a group.
    Moved,
}

/// One record about how an installation begins.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Setup {
    step: Step,
    /// Object ID of the account.
    by: String,
    /// `/subscriptions/<id>/resourcegroups/<name>` in lower case.
    group: String,
    at_ms: i64,
    /// The account as people know it.
    caller: String,
}

impl Setup {
    pub(super) fn read(item: &Value) -> Option<Self> {
        let text = |pointer: &str| item.pointer(pointer).and_then(Value::as_str).unwrap_or("").trim().to_ascii_lowercase();
        let (operation, path) = (text("/operationName/value"), text("/resourceId"));
        let is_new = text("/status/value") == "succeeded" && text("/subStatus/value") == "created";
        let step = match operation.as_str() {
            "microsoft.resources/subscriptions/resourcegroups/write" if is_new => Step::NewGroup,
            "microsoft.resources/subscriptions/resourcegroups/delete" => Step::Gone,
            MOVE => Step::Moved,
            "microsoft.managedidentity/userassignedidentities/write" if is_new => {
                let name = path.rsplit('/').next()?;
                Step::Identity(PARTS.iter().find(|part| name.split('-').any(|word| word == **part))?)
            }
            _ => return None,
        };
        Some(Self {
            step,
            by: text("/claims/http:~1~1schemas.microsoft.com~1identity~1claims~1objectidentifier"),
            group: group_of(&path)?,
            at_ms: item.get("eventTimestamp").and_then(Value::as_str).and_then(parse_iso8601_utc_ms)?,
            caller: text("/caller").chars().filter(|c| c.is_ascii_alphanumeric() || "@._-+#".contains(*c)).take(128).collect(),
        })
    }
}

/// `/subscriptions/<id>/resourcegroups/<name>` of a path in lower case.
fn group_of(path: &str) -> Option<String> {
    let steps: Vec<&str> = path.split('/').take(5).collect();
    matches!(steps.as_slice(), ["", "subscriptions", id, "resourcegroups", name] if is_object_id(id) && !name.is_empty()).then(|| steps.join("/"))
}

/// A new resource group, and what is known about an installation of FDAI in it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Seen {
    by: String,
    caller: String,
    group: String,
    created_ms: i64,
    /// The parts of FDAI that got an identity.
    parts: BTreeSet<String>,
    /// Something was moved, so the group may hold what existed before.
    is_mixed: bool,
    /// Acts in the alert, by the hash of their path: `role:AcrPull` or `act:peering`.
    acts: BTreeMap<String, String>,
}

impl Seen {
    fn id(&self) -> String {
        installation_id(&self.by, &self.group)
    }

    fn is_fdai(&self) -> bool {
        !self.is_mixed && PARTS.iter().all(|part| self.parts.contains(*part))
    }

    fn holds(&self, at_ms: i64) -> bool {
        (self.created_ms..=self.created_ms + LONGEST_MS).contains(&at_ms)
    }

    fn read(row: &Value) -> Option<Self> {
        let text = |key: &str| row[key].as_str().filter(|text| !text.is_empty()).map(str::to_string);
        let seen = Self {
            by: text("by")?,
            caller: row["caller"].as_str()?.to_string(),
            group: text("group")?,
            created_ms: row["created_ms"].as_i64()?,
            parts: row["parts"].as_array()?.iter().filter_map(Value::as_str).map(str::to_string).collect(),
            is_mixed: row["is_mixed"].as_bool()?,
            acts: row["acts"].as_object()?.iter().filter_map(|(key, name)| Some((key.clone(), name.as_str()?.to_string()))).collect(),
        };
        Some(seen)
    }

    fn row(&self) -> Value {
        json!({
            "id": self.id(), "by": self.by, "caller": self.caller, "group": self.group, "created_ms": self.created_ms,
            "parts": self.parts, "is_mixed": self.is_mixed, "acts": self.acts, "is_fdai": self.is_fdai(),
        })
    }

    /// What this installation provably did inside its own new group.
    fn prove(&self, records: &[&InstallRecord]) -> Vec<Done> {
        if !self.is_fdai() || self.acts.len() >= MOST_ACTS {
            return Vec::new();
        }
        let mut roles: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        let mut acts: BTreeMap<(&str, &str, &str), Vec<usize>> = BTreeMap::new();
        for (at, record) in records.iter().enumerate() {
            if record.path.contains(ASSIGNMENT) {
                roles.entry(&record.path).or_default().push(at);
            } else {
                acts.entry((&record.operation, &record.path, &record.correlation)).or_default().push(at);
            }
        }
        let roles = roles.values().filter_map(|of| self.role(records, of));
        let acts = acts.values().flat_map(|of| self.act(records, of).into_iter().chain(self.step(records, of)));
        roles.chain(acts).collect()
    }

    fn role(&self, records: &[&InstallRecord], of: &[usize]) -> Option<Done> {
        let (asked, done, last) = one_request(records, of, &self.by)?;
        let request = asked.request.as_deref()?;
        let (scope, id) = done.path.split_once(ASSIGNMENT)?;
        let (_, role) = principal_and_role(request)?;
        // Azure refuses a request that names the wrong kind of account.
        let is_app = fdai_http_runtime::serde_json::from_str::<Value>(request).ok()?["properties"]["principalType"] == "ServicePrincipal";
        let (_, name, _, _) = ROLES.iter().find(|(known, _, _, place)| *known == role && *place != Place::Watched && is_place_in(&self.group, *place, scope))?;
        (is_app && is_object_id(id) && self.holds(asked.at_ms) && self.holds(done.at_ms)).then(|| Done::new(Own::Role(name), records, of, last))
    }

    /// Resources and app settings need no note. Azure leaves out the start of some of these records, and logs the
    /// end of others twice.
    fn step(&self, records: &[&InstallRecord], of: &[usize]) -> Vec<Done> {
        let one = of.first().map(|at| records[*at]);
        let Some((one, (name, kind))) = one.and_then(|one| Some((one, install_steps::act_of(&one.operation)?))) else { return Vec::new() };
        if !self.is_all_by_it(records, of) || !is_place_in(&self.group, Place::Own(kind, ""), &one.path) {
            return Vec::new();
        }
        of.iter().filter(|at| records[**at].status == "succeeded").map(|end| Done::new(Own::Act(name), records, of, *end)).collect()
    }

    fn is_all_by_it(&self, records: &[&InstallRecord], of: &[usize]) -> bool {
        of.iter().map(|at| records[*at]).all(|record| {
            !record.correlation.is_empty()
                && record.by == self.by
                && self.holds(record.at_ms)
                && matches!(record.status.as_str(), "started" | "accepted" | "succeeded")
        })
    }

    fn act(&self, records: &[&InstallRecord], of: &[usize]) -> Option<Done> {
        let one = records[*of.first()?];
        let place = match one.operation.as_str() {
            AI_ACCOUNT => Place::Own("microsoft.cognitiveservices/accounts", ""),
            AI_MODEL => Place::Own("microsoft.cognitiveservices/accounts", "deployments"),
            LOG_KEY => Place::Own("microsoft.operationalinsights/workspaces", ""),
            // The other end of the connection is outside the group and keeps its alert.
            PEERING => Place::Own("microsoft.network/virtualnetworks", "virtualnetworkpeerings"),
            _ => return None,
        };
        let (name, _) = ACTS.iter().find(|(_, operation)| *operation == one.operation)?;
        // The key and the changes of an account are asked for by the path of the resource itself.
        let is_own = self.is_all_by_it(records, of) && is_place_in(&self.group, place, &one.path);
        let with = |status: &str| -> Vec<usize> { of.iter().copied().filter(|at| records[*at].status == status).collect() };
        let (&[_], &[done]) = (with("started").as_slice(), with("succeeded").as_slice()) else { return None };
        is_own.then(|| Done::new(Own::Act(name), records, of, done))
    }
}

/// Adds what the log says to what was known. Returns the groups that changed; an old row of a group that
/// was made again is replaced.
fn learn(known: &mut BTreeMap<String, Seen>, setups: &mut [&Setup]) -> BTreeSet<String> {
    setups.sort_by_key(|setup| setup.at_ms);
    let mut changed = BTreeSet::new();
    for setup in setups.iter().filter(|setup| is_object_id(&setup.by)) {
        if setup.step == Step::Moved {
            // The record names the group that the resources left, and not the one that got them. Whoever did
            // it, no new group is certain any more.
            for seen in known.values_mut().filter(|seen| !seen.is_mixed && seen.holds(setup.at_ms)) {
                seen.is_mixed = true;
                changed.insert(seen.group.clone());
            }
            continue;
        }
        let before = known.get(&setup.group);
        // A read returns the same records again.
        if before.is_some_and(|seen| setup.at_ms < seen.created_ms || (setup.step == Step::NewGroup && setup.at_ms == seen.created_ms)) {
            continue;
        }
        match setup.step {
            Step::NewGroup => {
                let seen = Seen { by: setup.by.clone(), caller: setup.caller.clone(), group: setup.group.clone(), created_ms: setup.at_ms, ..Seen::default() };
                known.insert(setup.group.clone(), seen);
                changed.insert(setup.group.clone());
            }
            Step::Gone => {
                if let Some(seen) = known.get_mut(&setup.group).filter(|seen| !seen.is_mixed) {
                    seen.is_mixed = true;
                    changed.insert(setup.group.clone());
                }
            }
            Step::Identity(part) => {
                let Some(seen) = known.get_mut(&setup.group).filter(|seen| seen.by == setup.by && seen.holds(setup.at_ms)) else { continue };
                if seen.parts.insert(part.to_string()) {
                    changed.insert(setup.group.clone());
                }
            }
            Step::Moved => {}
        }
    }
    changed
}

fn key_of(group: &str) -> String {
    format!("{INSTALLATION_KEY_PREFIX}{}", &sha256_hex(group.as_bytes())[..24])
}

async fn stored(client: &mut PgWireClient, now_ms: i64) -> Result<BTreeMap<String, Seen>, String> {
    let sql = format!(
        "SELECT value::text FROM state_kv WHERE key LIKE '{INSTALLATION_KEY_PREFIX}%' AND (value->>'created_ms')::bigint > {} \
         ORDER BY (value->>'created_ms')::bigint DESC LIMIT {MOST}",
        now_ms - KEEP_MS
    );
    let rows = client.simple_query(&sql).await?.rows;
    let read = |row: &Vec<Option<String>>| Seen::read(&fdai_http_runtime::serde_json::from_str(row.first()?.as_deref()?).ok()?);
    Ok(rows.iter().filter_map(read).map(|seen| (seen.group.clone(), seen)).collect())
}

async fn save(client: &mut PgWireClient, seen: &Seen) -> Result<(), String> {
    let sql = format!(
        "INSERT INTO state_kv (key, value, updated_at) VALUES ({}, {}::jsonb, NOW()) \
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()",
        pg_quote_literal(&key_of(&seen.group)),
        pg_quote_literal(&seen.row().to_string())
    );
    client.simple_query(&sql).await.map(|_| ())
}

/// Most new groups never become an installation. Nothing is kept about them.
async fn forget(client: &mut PgWireClient, now_ms: i64) -> Result<(), String> {
    let sql = format!(
        "DELETE FROM state_kv WHERE key LIKE '{INSTALLATION_KEY_PREFIX}%' AND ((value->>'created_ms')::bigint < {} \
         OR ((value->>'created_ms')::bigint < {} AND value->'acts' = '{{}}'::jsonb))",
        now_ms - KEEP_MS,
        now_ms - 2 * LONGEST_MS
    );
    client.simple_query(&sql).await.map(|_| ())
}

fn is_own_group(group: &str) -> bool {
    let env = |name: &str| std::env::var(name).unwrap_or_default().trim().to_ascii_lowercase();
    format!("/subscriptions/{}/resourcegroups/{}", env("AZURE_SUBSCRIPTION_ID"), env("AZURE_RESOURCE_GROUP")) == group
}

/// Marks what another installation provably did. Without proof nothing is marked, and all alerts stay.
pub(super) async fn recognize(dsn: &str, events: &mut [ActivityLogEventItem]) {
    let is_any = events.iter().any(|event| event.setup.is_some() || (event.install.is_some() && event.raises_alerts()));
    let Ok(config) = PgConnectionConfig::from_dsn(dsn) else { return };
    if !is_any {
        return;
    }
    let Ok(mut client) = PgWireClient::checkout_pooled(&config).await else { return };
    let known = refresh(&mut client, events).await;
    PgWireClient::checkin_pooled(&config, client).await;
    match known {
        Ok(known) => mark(&known, events),
        Err(err) => eprintln!("[azure-log-observer] other installations of FDAI were not read: {err}"),
    }
}

async fn refresh(client: &mut PgWireClient, events: &[ActivityLogEventItem]) -> Result<Vec<Seen>, String> {
    let _writing = WRITING.lock().await;
    let now = now_ms();
    let mut known = stored(client, now).await?;
    let mut setups: Vec<&Setup> = events.iter().filter_map(|event| event.setup.as_deref()).filter(|setup| !is_own_group(&setup.group)).collect();
    if !setups.is_empty() {
        for group in learn(&mut known, &mut setups) {
            if let Some(seen) = known.get(&group) {
                save(client, seen).await?;
            }
        }
        forget(client, now).await?;
    }
    Ok(known.into_values().collect())
}

fn mark(known: &[Seen], events: &mut [ActivityLogEventItem]) {
    let (places, records): (Vec<usize>, Vec<&InstallRecord>) = events
        .iter()
        .enumerate()
        .filter(|(_, event)| !super::install_roles::is_installed(event))
        .filter_map(|(at, event)| Some((at, event.install.as_deref()?)))
        .unzip();
    let done: Vec<(usize, String, Own)> =
        known.iter().flat_map(|seen| seen.prove(&records).into_iter().map(|done| (places[done.at], seen.group.clone(), done.own))).collect();
    for (at, group, own) in done {
        if let Some(record) = events[at].install.as_mut() {
            record.other = Some((group, own));
        }
    }
}

/// An act of another installation, with the group of that installation, for a reader with an own view of
/// the log.
pub(crate) async fn confirm(config: &PgConnectionConfig, records: &[InstallRecord]) -> Vec<(String, Done)> {
    if records.is_empty() {
        return Vec::new();
    }
    let Ok(mut client) = PgWireClient::checkout_pooled(config).await else { return Vec::new() };
    let known = stored(&mut client, now_ms()).await;
    PgWireClient::checkin_pooled(config, client).await;
    let mut ordered: Vec<&InstallRecord> = records.iter().collect();
    ordered.sort_by_key(|record| record.at_ms);
    known.unwrap_or_default().into_values().flat_map(|seen| seen.prove(&ordered).into_iter().map(move |done| (seen.group.clone(), done))).collect()
}

/// One act for the alert: the operation and path that make it the same act for every reader, and its kind.
pub(crate) struct Told<'a> {
    pub(crate) operation: &'a str,
    pub(crate) path: &'a str,
    pub(crate) own: Own,
}

/// Adds the acts to the one alert about the installation in `group`.
pub(crate) async fn tell(client: &mut PgWireClient, group: &str, acts: &[Told<'_>], observed_at: &str) -> Result<(), String> {
    let _writing = WRITING.lock().await;
    let now = now_ms();
    let Some(mut seen) = stored(client, now).await?.remove(group) else { return Err(String::from("installation_unknown")) };
    let before = seen.acts.len();
    for act in acts {
        let name = match act.own {
            Own::Role(name) => format!("role:{name}"),
            Own::Act(name) => format!("act:{name}"),
        };
        seen.acts.insert(sha256_hex(format!("{}\n{}", act.operation, act.path).as_bytes())[..16].to_string(), name);
    }
    let id = seen.id();
    let confirmation = client
        .simple_query(&format!("SELECT value::text FROM state_kv WHERE key = {}", pg_quote_literal(&format!("{CONFIRMED_KEY_PREFIX}{id}"))))
        .await?;
    let confirmation = confirmation.rows.first().and_then(|row| row.first()?.as_deref().and_then(|text| fdai_http_runtime::serde_json::from_str(text).ok()));
    let is_ours = is_confirmed(&confirmation.unwrap_or(Value::Null), &seen.by, &seen.group, now / 1_000);
    let event = alert(&seen, is_ours, observed_at);
    // The next installation in this group is an alert of its own.
    let part = format!("{id}|{}", seen.created_ms);
    if !is_ours && seen.acts.len() > before {
        // Somebody read it, but no Owner said that the organization installs it.
        reopen_security_alert(client, &event, &part).await.map_err(String::from)?;
    }
    let recorded = record_security_alert(client, &event, &part).await;
    recorded.stored.map_err(String::from)?;
    save(client, &seen).await?;
    if recorded.is_untold && !is_ours {
        send_security_alert(client, &alert_id(&event, &part), &event).await;
        dispatch_beside_webhooks(&[signal(&seen, &event, &part)]);
    }
    Ok(())
}

fn alert(seen: &Seen, is_ours: bool, observed_at: &str) -> OperationalAlertEvent {
    let subscription = seen.group.split('/').nth(2).unwrap_or_default();
    let scope = scope_of(subscription);
    let named = |kind: &'static str| {
        let mut names: BTreeMap<&str, usize> = BTreeMap::new();
        seen.acts.values().filter_map(|act| act.strip_prefix(kind)).for_each(|name| *names.entry(name).or_default() += 1);
        names.iter().map(|(name, n)| format!("{name}:{n}")).collect::<Vec<_>>().join(",")
    };
    OperationalAlertEvent {
        source: String::from(crate::azure_log_observer_telemetry::ALERT_SOURCE),
        alert_kind: String::from(ALERT_KIND),
        severity: if is_ours { AlertSeverity::Low } else { AlertSeverity::Critical },
        subscription_id: scope.clone(),
        resource_id: scope_group(&scope, seen.group.rsplit('/').next().unwrap_or_default()),
        title: String::from("Another FDAI is being installed in this subscription"),
        summary: format!(
            "{} [actor={}; installation={}; confirmed={}; roles={}; acts={}]",
            if is_ours { "An Owner confirmed that the organization installs it" } else { "Nobody confirmed that the organization installs it" },
            seen.caller,
            seen.id(),
            if is_ours { "yes" } else { "no" },
            named("role:"),
            named("act:"),
        ),
        recommended_guard: None,
        evidence_digest: sha256_hex(seen.row().to_string().as_bytes())[..32].to_string(),
        observed_at: observed_at.to_string(),
    }
}

/// The same for the channels that the stored alert does not reach.
fn signal(seen: &Seen, event: &OperationalAlertEvent, part: &str) -> AdminAlertSignal {
    let group = seen.group.rsplit('/').next().unwrap_or_default();
    AdminAlertSignal {
        dedup_key: format!("other-installation:{part}"),
        source: event.source.clone(),
        severity: String::from("critical"),
        scope: event.subscription_id.clone(),
        title: event.title.clone(),
        body: format!("Account: {} | Resource group: {group} | An Owner can confirm it in the Console. If you do not know this, block the account.", seen.caller),
        korean: Some((
            String::from("이 구독에 다른 FDAI가 설치되고 있습니다"),
            format!("설치한 계정: {} | 리소스 그룹: {group} | 우리가 한 설치면 소유자가 콘솔에서 확인하세요. 모르는 설치면 계정 사용을 막으세요", seen.caller),
        )),
        recommended_action: String::from("confirm_other_installation"),
        target: String::new(),
        requires_hil_approval: false,
    }
}

/// Stores what `mark` found in the alert of each installation. What cannot be stored raises its own alert.
pub(super) async fn record(client: &mut PgWireClient, events: &[ActivityLogEventItem], new: &HashMap<String, String>, left: &mut Left) {
    let mut groups: BTreeMap<&str, Vec<(&ActivityLogEventItem, Told<'_>)>> = BTreeMap::new();
    for event in events.iter().filter(|event| new.contains_key(&event.event_id)) {
        let Some(record) = event.install.as_deref() else { continue };
        let Some((group, own)) = &record.other else { continue };
        groups.entry(group).or_default().push((event, Told { operation: operation_of(record), path: &record.path, own: *own }));
    }
    for (group, acts) in groups {
        let last = acts.last().map(|(event, _)| event.timestamp.clone()).unwrap_or_default();
        let (from, told): (Vec<&ActivityLogEventItem>, Vec<Told<'_>>) = acts.into_iter().unzip();
        if let Err(err) = tell(client, group, &told, &last).await {
            eprintln!("[azure-log-observer] the alert about another FDAI was not stored: {err}");
            for event in from {
                left.add(event);
                left.unrecorded.extend(new.get(&event.event_id).cloned());
            }
        }
    }
}

fn operation_of(record: &InstallRecord) -> &str {
    if record.path.contains(ASSIGNMENT) { WRITE } else { &record.operation }
}

#[cfg(test)]
#[path = "other_installation_tests.rs"]
mod tests;
