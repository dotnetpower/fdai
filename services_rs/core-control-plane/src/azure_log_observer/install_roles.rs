// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What the installation of FDAI did itself.
//!
//! An installation assigns about thirty roles in a few minutes, and each of them would be a critical
//! alert. They become one low alert, but only when the Activity Log itself proves all of this:
//!
//! - The account that ran the installation asked for it, while FDAI was being installed.
//! - The request, as Azure recorded it, gives one account of FDAI a role from the fixed list below, at
//!   a place where FDAI needs that role. Nobody else gains anything from such a role.
//! - Azure recorded this assignment ID once: one request, one success right after it, and no deletion.
//!
//! It also creates an AI account with a model, connects its network, and reads the key of its workspace.
//! `install_acts` tells how those are proven, because Azure does not record their requests. `install_steps`
//! does the same for what the installer writes no note about.
//!
//! The installer names the accounts in a setting of the Core container. Whatever is missing, unreadable
//! or different keeps its critical alert, and every act stays in the operations history.

use super::install_acts::{store_acts, Declared, ACT_OPERATIONS};
use super::install_state_roles::Proofs;
use super::persistence::Left;
use super::{install_steps, scope_group, sha256_hex, ActivityLogEventItem};
use crate::operational_alert_dispatcher::{record_security_alert, AlertSeverity, OperationalAlertEvent};
use crate::subscription_shield_collector::parse_iso8601_utc_ms;
use fdai_http_runtime::pg_adapter::{PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde_json::{self, Map, Value};
use std::collections::{BTreeMap, HashMap};

pub(super) const ALERT_KIND: &str = "fdai_installation_roles";
/// `installer=<object ID>,console=<object ID>,...`, written by the installer.
const ACCOUNTS_ENV: &str = "FDAI_INSTALLATION_ACCOUNTS";
pub(super) const WRITE: &str = "microsoft.authorization/roleassignments/write";
pub(super) const ASSIGNMENT: &str = "/providers/microsoft.authorization/roleassignments/";
pub(super) const DEFINITION: &str = "/providers/microsoft.authorization/roledefinitions/";
const MINUTE_MS: i64 = 60_000;
/// The roles come before the database is set up, and a few follow with the last containers.
const BEFORE_DATABASE_MS: i64 = 120 * MINUTE_MS;
const AFTER_DATABASE_MS: i64 = 60 * MINUTE_MS;
/// Azure answers a request for a role within seconds.
const LONGEST_REQUEST_MS: i64 = MINUTE_MS;

const ALL: &[&str] = &["console", "operator", "core", "agent", "kubelet"];
const APPS: &[&str] = &["console", "operator", "core"];
const CORE: &[&str] = &["core"];
const AGENT: &[&str] = &["agent"];

/// Where a role may be given.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    /// The resource group of FDAI itself.
    OwnGroup,
    /// A resource of this type in the resource group of FDAI, or a part of this kind below it.
    Own(&'static str, &'static str),
    /// A subscription or resource group that FDAI watches. Only for roles that read.
    Watched,
}

/// Role ID, its name, who gets it, and where. A role that can give roles must never be in this list.
pub(super) const ROLES: &[(&str, &str, &[&str], Place)] = &[
    ("7f951dda-4ed3-4680-a7ca-43fe172d538d", "AcrPull", ALL, Place::Own("microsoft.containerregistry/registries", "")),
    ("4633458b-17de-408a-b874-0445c86b69e6", "Key Vault Secrets User", APPS, Place::Own("microsoft.keyvault/vaults", "secrets")),
    ("b86a8fe4-44ce-4948-aee5-eccb2c155cd7", "Key Vault Secrets Officer", &["console", "operator"], Place::Own("microsoft.keyvault/vaults", "secrets")),
    ("5e0bd9bd-7b93-4f28-af87-19fc36ad61bd", "Cognitive Services OpenAI User", APPS, Place::Own("microsoft.cognitiveservices/accounts", "")),
    ("a001fd3d-188f-4b5d-821b-7da978bf7442", "Cognitive Services OpenAI Contributor", &["console"], Place::Own("microsoft.cognitiveservices/accounts", "")),
    ("87a39d53-fc1b-424a-814c-f7e04687dc9e", "Logic App Contributor", &["console"], Place::Own("microsoft.web/connections", "")),
    ("acdd72a7-3385-48ef-bd42-f606fba81ae7", "Reader", CORE, Place::Watched),
    ("72fafb9e-0641-4937-9268-a91bfd8191a3", "Cost Management Reader", CORE, Place::Watched),
    ("43d0d8ad-25c7-4714-9337-8ba259a9fe05", "Monitoring Reader", CORE, Place::Watched),
    ("39bc4728-0917-49c7-9d2c-d95423bc2eb4", "Security Reader", CORE, Place::Watched),
    ("73c42c96-874c-492b-b04d-ab87d138a893", "Log Analytics Reader", &["core", "console"], Place::Watched),
    ("358470bc-b998-42bd-ab17-a7e34c199c0f", "Container Apps Contributor", AGENT, Place::OwnGroup),
    ("4e3d2b60-56ae-4dc6-a233-09c8e5a82e68", "Container Apps Jobs Contributor", AGENT, Place::OwnGroup),
    ("f1a07417-d97a-45cb-824c-7a7467783830", "Managed Identity Operator", AGENT, Place::Own("microsoft.managedidentity/userassignedidentities", "")),
    ("577a9874-89fd-4f24-9dbd-b5034d0ad23a", "Container Registry Data Importer and Data Reader", AGENT, Place::Own("microsoft.containerregistry/registries", "")),
    ("a235d3ee-5935-4cfb-8cc5-a3303ad5995e", "Storage File Data SMB MI Admin", &["console", "agent"], Place::Own("microsoft.storage/storageaccounts", "")),
];

/// What the installation provably did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Own {
    /// It gave this role to an account of FDAI.
    Role(&'static str),
    /// One of the acts in `install_acts`.
    Act(&'static str),
}

/// One record of the Activity Log about something that an installation does. IDs are in lower case.
#[derive(Clone, Debug, Default)]
pub(crate) struct InstallRecord {
    pub(crate) operation: String,
    pub(crate) status: String,
    pub(crate) at_ms: i64,
    /// Path of the assignment or the resource, as Azure writes it.
    pub(crate) path: String,
    /// Object ID of the account that asked, from its token.
    pub(crate) by: String,
    /// Address of the request. Azure leaves it out of some records.
    pub(super) ip: String,
    /// Azure said that the resource did not exist before.
    pub(super) is_new: bool,
    pub(crate) correlation: String,
    /// The request. Only the record of the start has it, and only for some operations.
    pub(crate) request: Option<String>,
    /// Set for the success of an act that the installation of FDAI provably did.
    own: Option<Own>,
    /// Set instead when another installation of FDAI provably did it: the ID in `other_installation`.
    pub(super) other: Option<(String, Own)>,
}

impl InstallRecord {
    /// `None` for a record about anything that an installation does not do, or without a time.
    pub(crate) fn read(item: &Value) -> Option<Box<Self>> {
        let text = |pointer: &str| item.pointer(pointer).and_then(Value::as_str).unwrap_or("").trim().to_ascii_lowercase();
        let operation = text("/operationName/value");
        if !operation.starts_with("microsoft.authorization/roleassignments/") && !ACT_OPERATIONS.contains(&operation.as_str()) && !install_steps::is_known(&operation) {
            return None;
        }
        Some(Box::new(Self {
            operation,
            status: text("/status/value"),
            at_ms: item.get("eventTimestamp").and_then(Value::as_str).and_then(parse_iso8601_utc_ms)?,
            path: text("/resourceId"),
            by: text("/claims/http:~1~1schemas.microsoft.com~1identity~1claims~1objectidentifier"),
            ip: text("/httpRequest/clientIpAddress"),
            is_new: text("/subStatus/value") == "created",
            correlation: text("/correlationId"),
            request: item.pointer("/properties/requestbody").and_then(Value::as_str).map(str::to_string),
            own: None,
            other: None,
        }))
    }

    /// `false` for a record that only helps to prove another act.
    pub(crate) fn is_act(&self) -> bool {
        !install_steps::is_around(&self.operation)
    }
}

/// An act that the installation provably did, from its request to its success.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Done {
    pub(crate) own: Own,
    pub(crate) operation: String,
    pub(crate) path: String,
    /// When it was asked for, accepted and done. A control can name any of them.
    pub(crate) times: Vec<i64>,
    /// The correlation of the first job of the update that did it. `None` for the installation.
    pub(crate) update: Option<String>,
    /// Place of the success in the records that were read.
    pub(super) at: usize,
}

/// Who installed FDAI, and what belongs to it.
#[derive(Clone, Debug)]
pub(super) struct Installation {
    pub(super) installer: String,
    /// The part of FDAI by the object ID of its account.
    accounts: BTreeMap<String, String>,
    /// `/subscriptions/<id>/resourcegroups/<name>`
    pub(super) group: String,
    pub(super) database_since_ms: i64,
    pub(super) declared: Vec<Declared>,
    /// Name of the container app that runs Core. `None` on AKS.
    pub(super) core_app: Option<String>,
    /// When Core accepted the license that the issuer signed for this installation.
    pub(super) license_accepted_ms: Option<i64>,
}

pub(super) fn is_object_id(id: &str) -> bool {
    id.len() == 36 && id.bytes().enumerate().all(|(i, b)| if [8, 13, 18, 23].contains(&i) { b == b'-' } else { b.is_ascii_hexdigit() })
}

/// The accounts of FDAI that the installer named, with the part that uses each. Without the installer.
pub(crate) fn own_accounts() -> BTreeMap<String, String> {
    let named = std::env::var(ACCOUNTS_ENV).unwrap_or_default();
    let parts = [("core", "Core"), ("console", "Console"), ("operator", "Operator"), ("agent", "Update"), ("kubelet", "AKS")];
    named
        .split(',')
        .filter_map(|pair| {
            let (part, id) = pair.split_once('=')?;
            let (_, name) = parts.iter().find(|(known, _)| part.trim().eq_ignore_ascii_case(known))?;
            let id = id.trim().to_ascii_lowercase();
            is_object_id(&id).then(|| (id, name.to_string()))
        })
        .collect()
}

impl Installation {
    /// `None` when anything is missing or not as the installer writes it.
    fn read(accounts: &str, subscription: &str, group: &str, database_since_ms: i64) -> Option<Self> {
        let mut found = BTreeMap::new();
        let mut installer = String::new();
        for pair in accounts.split(',').filter(|pair| !pair.trim().is_empty()) {
            let (part, id) = pair.split_once('=')?;
            let (part, id) = (part.trim().to_ascii_lowercase(), id.trim().to_ascii_lowercase());
            if !is_object_id(&id) {
                return None;
            }
            if part == "installer" {
                installer = id;
            } else if !ALL.contains(&part.as_str()) || found.insert(id, part).is_some() {
                return None;
            }
        }
        let (subscription, group) = (subscription.trim().to_ascii_lowercase(), group.trim().to_ascii_lowercase());
        let is_known = !installer.is_empty() && !found.is_empty() && !found.contains_key(&installer) && is_object_id(&subscription) && !group.is_empty();
        (is_known && !group.contains('/')).then(|| Self {
            installer,
            accounts: found,
            group: format!("/subscriptions/{subscription}/resourcegroups/{group}"),
            database_since_ms,
            declared: Vec::new(),
            core_app: None,
            license_accepted_ms: None,
        })
    }

    pub(super) async fn load(config: &PgConnectionConfig) -> Option<Self> {
        let env = |name: &str| std::env::var(name).unwrap_or_default();
        let accounts = env(ACCOUNTS_ENV);
        if accounts.trim().is_empty() {
            return None;
        }
        let mut client = PgWireClient::checkout_pooled(config).await.ok()?;
        let since = database_since(&mut client).await;
        let license_accepted_ms = license_accepted(&mut client).await;
        PgWireClient::checkin_pooled(config, client).await;
        let since = since?;
        let mut installation = Self::read(&accounts, &env("AZURE_SUBSCRIPTION_ID"), &env("AZURE_RESOURCE_GROUP"), since)?;
        installation.declared = Declared::read(&env(super::install_acts::ACTS_ENV));
        installation.license_accepted_ms = license_accepted_ms;
        // Azure sets this name in every container app.
        installation.core_app = Some(env("CONTAINER_APP_NAME").trim().to_ascii_lowercase()).filter(|name| !name.is_empty());
        Some(installation)
    }

    /// While FDAI was being installed.
    pub(super) fn span_ms(&self) -> std::ops::RangeInclusive<i64> {
        self.database_since_ms - BEFORE_DATABASE_MS..=self.database_since_ms + AFTER_DATABASE_MS
    }

    pub(super) fn is_place(&self, place: Place, scope: &str) -> bool {
        is_place_in(&self.group, place, scope)
    }

    /// Object ID of the account of the update agent, as the installer noted it.
    pub(super) fn update_agent(&self) -> Option<&str> {
        self.accounts.iter().find(|(_, part)| *part == "agent").map(|(id, _)| id.as_str())
    }

    /// The name of the role when `request` gives an account of FDAI what FDAI needs.
    fn role_of(&self, path: &str, request: &str) -> Option<&'static str> {
        let (scope, id) = path.split_once(ASSIGNMENT)?;
        if !is_object_id(id) {
            return None;
        }
        let (account, role) = principal_and_role(request)?;
        let part = self.accounts.get(&account)?;
        let (_, name, _, _) = ROLES
            .iter()
            .find(|(known, _, parts, place)| *known == role && parts.contains(&part.as_str()) && self.is_place(*place, scope))?;
        Some(name)
    }

    /// What this installation provably did, by the records of one read.
    pub(super) fn confirm(&self, records: &[&InstallRecord]) -> Vec<Done> {
        let mut by_path: BTreeMap<(&str, &str), Vec<usize>> = BTreeMap::new();
        for (at, record) in records.iter().enumerate() {
            // A deletion belongs to the assignment as well.
            let kind = if record.path.contains(ASSIGNMENT) { WRITE } else { record.operation.as_str() };
            by_path.entry((kind, record.path.as_str())).or_default().push(at);
        }
        by_path
            .into_iter()
            .flat_map(|((kind, _), of)| match kind {
                WRITE => self.role_done(records, &of).into_iter().collect(),
                kind if ACT_OPERATIONS.contains(&kind) => self.act_done(records, &of).into_iter().collect(),
                install_steps::APP_SECRETS => self.secrets_read(records, &of, i64::MAX).0,
                _ => self.setup_done(records, &of),
            })
            .collect()
    }

    /// Readings of the settings of an app that an update can still explain.
    pub(super) fn waiting(&self, records: &[&InstallRecord], now_ms: i64) -> Vec<Done> {
        let mut by_path: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        for (at, record) in records.iter().enumerate().filter(|(_, record)| record.operation == install_steps::APP_SECRETS) {
            by_path.entry(&record.path).or_default().push(at);
        }
        by_path.values().flat_map(|of| self.secrets_read(records, of, now_ms).1).collect()
    }

    fn role_done(&self, records: &[&InstallRecord], of: &[usize]) -> Option<Done> {
        let (asked, done, last) = one_request(records, of, &self.installer)?;
        if !self.span_ms().contains(&done.at_ms) {
            return None;
        }
        let role = self.role_of(&done.path, asked.request.as_deref()?)?;
        Some(Done::new(Own::Role(role), records, of, last))
    }

    /// Marks the successful records that this installation provably caused.
    fn mark(&self, events: &mut [ActivityLogEventItem]) {
        mark(events, |records| self.confirm(records));
    }
}

fn mark(events: &mut [ActivityLogEventItem], prove: impl Fn(&[&InstallRecord]) -> Vec<Done>) {
    let (places, records): (Vec<usize>, Vec<&InstallRecord>) =
        events.iter().enumerate().filter_map(|(at, event)| Some((at, event.install.as_deref()?))).unzip();
    for done in prove(&records) {
        if let Some(record) = events[places[done.at]].install.as_mut() {
            record.own = Some(done.own);
        }
    }
}

/// Whether `scope` is such a place for the FDAI in `group`.
pub(super) fn is_place_in(group: &str, place: Place, scope: &str) -> bool {
    let below = scope.strip_prefix(group);
    match place {
        Place::OwnGroup => below == Some(""),
        Place::Own(kind, part) => {
            let Some(rest) = below.and_then(|rest| rest.strip_prefix("/providers/")).and_then(|rest| rest.strip_prefix(kind)) else {
                return false;
            };
            let steps: Vec<&str> = rest.split('/').collect();
            match steps.as_slice() {
                ["", name] => !name.is_empty() && part.is_empty(),
                ["", name, of, one] => !name.is_empty() && !part.is_empty() && *of == part && !one.is_empty(),
                _ => false,
            }
        }
        Place::Watched => {
            let steps: Vec<&str> = scope.split('/').collect();
            match steps.as_slice() {
                ["", "subscriptions", id] => is_object_id(id),
                ["", "subscriptions", id, "resourcegroups", group] => is_object_id(id) && !group.is_empty(),
                _ => false,
            }
        }
    }
}

/// The one request behind all records of an assignment, and its success. Any third record means that
/// somebody touched this assignment again, so nothing is certain.
pub(super) fn one_request<'a>(records: &[&'a InstallRecord], of: &[usize], by: &str) -> Option<(&'a InstallRecord, &'a InstallRecord, usize)> {
    let [first, last] = of else { return None };
    let (asked, done) = (records[*first], records[*last]);
    let is_one = asked.operation == WRITE
        && done.operation == WRITE
        && asked.status == "started"
        && done.status == "succeeded"
        && !asked.correlation.is_empty()
        && asked.correlation == done.correlation
        && (asked.at_ms..=asked.at_ms + LONGEST_REQUEST_MS).contains(&done.at_ms);
    (is_one && asked.by == by && done.by == by).then_some((asked, done, *last))
}

impl Done {
    /// `of` are the places of all its records, and `at` is the place of its success.
    pub(super) fn new(own: Own, records: &[&InstallRecord], of: &[usize], at: usize) -> Self {
        let times = of.iter().map(|one| records[*one].at_ms).collect();
        Self { own, operation: records[at].operation.clone(), path: records[at].path.clone(), times, update: None, at }
    }

    pub(super) fn done_ms(&self) -> i64 {
        self.times.iter().copied().max().unwrap_or_default()
    }
}

#[cfg(test)]
impl Done {
    pub(crate) fn for_test(own: Own, operation: &str, path: &str, times: &[i64]) -> Self {
        Self { own, operation: operation.into(), path: path.into(), times: times.to_vec(), update: None, at: 0 }
    }
}

/// The first step of the first installation. An update adds later ones and does not change it.
pub(crate) async fn database_since(client: &mut PgWireClient) -> Option<i64> {
    let sql = "SELECT (extract(epoch FROM min(applied_at)) * 1000)::bigint FROM public.fdai_schema_migrations";
    client.simple_query(sql).await.ok()?.rows.first()?.first()?.as_deref()?.parse().ok()
}

/// Core writes this record only after it checked the signature of the license, and never changes it.
pub(super) async fn license_accepted(client: &mut PgWireClient) -> Option<i64> {
    let sql = "SELECT (extract(epoch FROM max(accepted_at)) * 1000)::bigint FROM licensing_accepted_carrier";
    client.simple_query(sql).await.ok()?.rows.first()?.first()?.as_deref()?.parse().ok()
}

/// Reads a request in the one form that the Azure CLI writes. A key that is there twice, in another
/// spelling or escaped could be read in another way by Azure, so such a request proves nothing.
pub(super) fn principal_and_role(request: &str) -> Option<(String, String)> {
    let once = |key: &str| request.to_ascii_lowercase().matches(key).count() == 1;
    if request.contains('\\') || !["\"properties\"", "\"principalid\"", "\"roledefinitionid\""].iter().all(|key| once(key)) {
        return None;
    }
    let body: Map<String, Value> = serde_json::from_str(request).ok()?;
    let properties = body.get("properties")?.as_object()?;
    let is_plain = body.len() == 1 && properties.keys().all(|key| ["principalId", "principalType", "roleDefinitionId"].contains(&key.as_str()));
    let text = |key: &str| properties.get(key).and_then(Value::as_str).map(str::to_ascii_lowercase);
    let (account, definition) = (text("principalId")?, text("roleDefinitionId")?);
    let (above, role) = definition.split_once(DEFINITION)?;
    let is_above = above.is_empty() || above.strip_prefix("/subscriptions/").is_some_and(is_object_id);
    (is_plain && is_above).then(|| (account, role.to_string()))
}

/// Marks what the installation of FDAI did. Without proof nothing is marked, and all alerts stay.
pub(super) async fn recognize(dsn: &str, events: &mut [ActivityLogEventItem]) {
    if !events.iter().any(|event| event.install.as_ref().is_some_and(|record| record.is_act()) && event.raises_alerts()) {
        return;
    }
    let proofs = Proofs::load();
    mark(events, |records| proofs.confirm(records));
    let Ok(config) = PgConnectionConfig::from_dsn(dsn) else { return };
    if let Some(installation) = Installation::load(&config).await {
        installation.mark(events);
    }
}

/// What the installation of FDAI did, for a reader with an own view of the log, and what can still turn out
/// to be a part of an update.
pub(crate) async fn confirm(config: &PgConnectionConfig, records: &[InstallRecord], now_ms: i64) -> (Vec<Done>, Vec<Done>) {
    if records.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let mut ordered: Vec<&InstallRecord> = records.iter().collect();
    ordered.sort_by_key(|record| record.at_ms);
    let from_state = Proofs::load().confirm(&ordered);
    let Some(installation) = Installation::load(config).await else { return (from_state, Vec::new()) };
    let mut done = installation.confirm(&ordered);
    let is_new = |one: &Done| !done.contains(one);
    let more: Vec<Done> = from_state.into_iter().filter(is_new).collect();
    done.extend(more);
    (done, installation.waiting(&ordered, now_ms))
}

/// Who installed FDAI, where and when, for a reader that judges something else.
#[derive(Clone, Debug)]
pub(crate) struct Installed {
    /// Object ID of the account.
    pub(crate) by: String,
    /// `/subscriptions/<id>/resourcegroups/<name>`
    pub(crate) group: String,
    pub(crate) span_ms: std::ops::RangeInclusive<i64>,
    /// The first step of the database.
    pub(crate) database_since_ms: i64,
}

pub(crate) async fn installed(config: &PgConnectionConfig) -> Option<Installed> {
    let installation = Installation::load(config).await?;
    Some(Installed { span_ms: installation.span_ms(), database_since_ms: installation.database_since_ms, by: installation.installer, group: installation.group })
}

/// The key under which such a record is remembered. It belongs to this one record, so it never covers
/// another act, also not one with the same correlation and assignment ID.
pub(super) fn key_of(event: &ActivityLogEventItem) -> Option<String> {
    event.install.as_ref().map(|_| sha256_hex(format!("{}\ninstallation-role\n{}", event.scope_ref, event.event_id).as_bytes())[..24].to_string())
}

pub(super) fn is_installed(event: &ActivityLogEventItem) -> bool {
    event.install.as_ref().is_some_and(|record| record.own.is_some() || record.other.is_some())
}

/// Stores one low alert about the roles and one about the rest. They send no message.
pub(super) async fn record(client: &mut PgWireClient, events: &[ActivityLogEventItem], new: &HashMap<String, String>, left: &mut Left) {
    let own = |event: &ActivityLogEventItem| event.install.as_ref().and_then(|record| record.own);
    super::other_installation::record(client, events, new, left).await;
    let (roles, acts): (Vec<&ActivityLogEventItem>, Vec<&ActivityLogEventItem>) =
        events.iter().filter(|event| new.contains_key(&event.event_id) && own(event).is_some()).partition(|event| matches!(own(event), Some(Own::Role(_))));
    let group = std::env::var("AZURE_RESOURCE_GROUP").unwrap_or_default();
    for given in [roles, acts] {
        let (Some(first), Some(last)) = (given.first(), given.last()) else { continue };
        // Azure can log the end of one request twice.
        let requests: BTreeMap<_, Own> = given.iter().filter_map(|event| Some(((&event.correlation_id, &event.operation, &event.resource_id), own(event)?))).collect();
        let names = count(requests.into_values());
        let is_stored = if matches!(own(first), Some(Own::Role(_))) {
            let event = OperationalAlertEvent {
                source: String::from(crate::azure_log_observer_telemetry::ALERT_SOURCE),
                alert_kind: String::from(ALERT_KIND),
                severity: AlertSeverity::Low,
                subscription_id: first.scope_ref.clone(),
                resource_id: scope_group(&first.scope_ref, &group),
                title: format!("The installation of FDAI gave its own accounts {} roles", given.len()),
                summary: format!(
                    "Each role was checked against the request in the Activity Log and the list of roles that FDAI needs [roles_given={}; roles={names}]",
                    given.len()
                ),
                recommended_guard: None,
                evidence_digest: new.get(&first.event_id).cloned().unwrap_or_default(),
                observed_at: last.timestamp.clone(),
            };
            record_security_alert(client, &event, &event.evidence_digest).await.stored.is_ok()
        } else {
            let place = (first.scope_ref.as_str(), scope_group(&first.scope_ref, &group));
            store_acts(client, crate::azure_log_observer_telemetry::ALERT_SOURCE, place, names, "acts:installation", last.timestamp.clone()).await
        };
        if !is_stored {
            for event in given {
                left.add(event);
                left.unrecorded.extend(new.get(&event.event_id).cloned());
            }
        }
    }
}

/// `AcrPull:5,Reader:1`
pub(crate) fn count(all: impl Iterator<Item = Own>) -> String {
    let mut names: BTreeMap<&str, usize> = BTreeMap::new();
    for own in all {
        let (Own::Role(name) | Own::Act(name)) = own;
        *names.entry(name).or_default() += 1;
    }
    names.iter().map(|(name, n)| format!("{name}:{n}")).collect::<Vec<_>>().join(",")
}

#[cfg(test)]
#[path = "install_roles_tests.rs"]
pub(super) mod tests;
