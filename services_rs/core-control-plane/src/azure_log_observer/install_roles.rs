// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The roles that the installation of FDAI gave to the accounts of FDAI.
//!
//! An installation assigns about thirty roles in a few minutes, and each of them would be a critical
//! alert. They become one low alert, but only when the Activity Log itself proves all of this:
//!
//! - The account that ran the installation asked for it, while FDAI was being installed.
//! - The request, as Azure recorded it, gives one account of FDAI a role from the fixed list below, at
//!   a place where FDAI needs that role. Nobody else gains anything from such a role.
//! - Azure recorded this assignment ID once: one request, one success right after it, and no deletion.
//!
//! The installer names the accounts in a setting of the Core container. Whatever is missing, unreadable
//! or different keeps its critical alert, and every assignment stays in the operations history.

use super::persistence::Left;
use super::{scope_group, sha256_hex, ActivityLogEventItem};
use crate::operational_alert_dispatcher::{record_security_alert, AlertSeverity, OperationalAlertEvent};
use crate::subscription_shield_collector::parse_iso8601_utc_ms;
use fdai_http_runtime::pg_adapter::{PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde_json::{self, Map, Value};
use std::collections::{BTreeMap, HashMap};

pub(super) const ALERT_KIND: &str = "fdai_installation_roles";
/// `installer=<object ID>,console=<object ID>,...`, written by the installer.
const ACCOUNTS_ENV: &str = "FDAI_INSTALLATION_ACCOUNTS";
const ASSIGNMENT: &str = "/providers/microsoft.authorization/roleassignments/";
const DEFINITION: &str = "/providers/microsoft.authorization/roledefinitions/";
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
enum Place {
    /// The resource group of FDAI itself.
    OwnGroup,
    /// A resource of this type in the resource group of FDAI, or a part of this kind below it.
    Own(&'static str, &'static str),
    /// A subscription or resource group that FDAI watches. Only for roles that read.
    Watched,
}

/// Role ID, its name, who gets it, and where. A role that can give roles must never be in this list.
const ROLES: &[(&str, &str, &[&str], Place)] = &[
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

/// What one record of the Activity Log says about a role assignment. IDs are in lower case.
#[derive(Clone, Debug, Default)]
pub(super) struct RoleWrite {
    /// Path of the assignment, as Azure writes it.
    path: String,
    /// Object ID of the account that asked, from its token.
    by: String,
    correlation: String,
    /// The request. Only the record of the start has it.
    request: Option<String>,
    /// The name of the role, when the installation of FDAI provably gave it.
    installed: Option<&'static str>,
}

impl RoleWrite {
    /// `None` for a record about anything but a role assignment.
    pub(super) fn read(item: &Value, operation: &str) -> Option<Box<Self>> {
        if !operation.to_ascii_lowercase().starts_with("microsoft.authorization/roleassignments/") {
            return None;
        }
        let text = |pointer: &str| item.pointer(pointer).and_then(Value::as_str).unwrap_or("").trim().to_ascii_lowercase();
        Some(Box::new(Self {
            path: text("/resourceId"),
            by: text("/claims/http:~1~1schemas.microsoft.com~1identity~1claims~1objectidentifier"),
            correlation: text("/correlationId"),
            request: item.pointer("/properties/requestbody").and_then(Value::as_str).map(str::to_string),
            installed: None,
        }))
    }
}

/// Who installed FDAI, and what belongs to it.
#[derive(Clone, Debug)]
struct Installation {
    installer: String,
    /// The part of FDAI by the object ID of its account.
    accounts: HashMap<String, String>,
    /// `/subscriptions/<id>/resourcegroups/<name>`
    group: String,
    database_since_ms: i64,
}

fn is_object_id(id: &str) -> bool {
    id.len() == 36 && id.bytes().enumerate().all(|(i, b)| if [8, 13, 18, 23].contains(&i) { b == b'-' } else { b.is_ascii_hexdigit() })
}

impl Installation {
    /// `None` when anything is missing or not as the installer writes it.
    fn read(accounts: &str, subscription: &str, group: &str, database_since_ms: i64) -> Option<Self> {
        let mut found = HashMap::new();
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
        })
    }

    async fn load(dsn: &str) -> Option<Self> {
        let env = |name: &str| std::env::var(name).unwrap_or_default();
        let accounts = env(ACCOUNTS_ENV);
        if accounts.trim().is_empty() {
            return None;
        }
        let config = PgConnectionConfig::from_dsn(dsn).ok()?;
        let mut client = PgWireClient::checkout_pooled(&config).await.ok()?;
        let since = database_since(&mut client).await;
        PgWireClient::checkin_pooled(&config, client).await;
        let since = since?;
        Self::read(&accounts, &env("AZURE_SUBSCRIPTION_ID"), &env("AZURE_RESOURCE_GROUP"), since)
    }

    fn is_place(&self, place: Place, scope: &str) -> bool {
        let below = scope.strip_prefix(&self.group);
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

    /// Marks the successful records that this installation provably caused.
    fn mark(&self, events: &mut [ActivityLogEventItem]) {
        let mut by_path: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (at, event) in events.iter().enumerate() {
            if let Some(role) = &event.role {
                by_path.entry(role.path.clone()).or_default().push(at);
            }
        }
        for (path, records) in by_path {
            // Any third record means that somebody touched this assignment again, so nothing is certain.
            let [first, last] = records.as_slice() else { continue };
            let (start, end) = (&events[*first], &events[*last]);
            let (Some(asked), Some(done)) = (&start.role, &end.role) else { continue };
            let is_write = |event: &ActivityLogEventItem| event.operation.eq_ignore_ascii_case("microsoft.authorization/roleassignments/write");
            let (Some(from), Some(to)) = (parse_iso8601_utc_ms(&start.timestamp), parse_iso8601_utc_ms(&end.timestamp)) else { continue };
            let is_one_request = is_write(start)
                && is_write(end)
                && start.operation_status.eq_ignore_ascii_case("started")
                && end.operation_status.eq_ignore_ascii_case("succeeded")
                && !asked.correlation.is_empty()
                && asked.correlation == done.correlation
                && (from..=from + LONGEST_REQUEST_MS).contains(&to);
            let is_installer = asked.by == self.installer && done.by == self.installer;
            let is_in_time = (self.database_since_ms - BEFORE_DATABASE_MS..=self.database_since_ms + AFTER_DATABASE_MS).contains(&to);
            if !(is_one_request && is_installer && is_in_time) {
                continue;
            }
            let role = asked.request.as_deref().and_then(|request| self.role_of(&path, request));
            if let Some(done) = events[*last].role.as_mut() {
                done.installed = role;
            }
        }
    }
}

/// The first step of the first installation. An update adds later ones and does not change it.
async fn database_since(client: &mut PgWireClient) -> Option<i64> {
    let sql = "SELECT (extract(epoch FROM min(applied_at)) * 1000)::bigint FROM public.fdai_schema_migrations";
    client.simple_query(sql).await.ok()?.rows.first()?.first()?.as_deref()?.parse().ok()
}

/// Reads a request in the one form that the Azure CLI writes. A key that is there twice, in another
/// spelling or escaped could be read in another way by Azure, so such a request proves nothing.
fn principal_and_role(request: &str) -> Option<(String, String)> {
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
    if !events.iter().any(|event| event.role.is_some() && event.raises_alerts()) {
        return;
    }
    if let Some(installation) = Installation::load(dsn).await {
        installation.mark(events);
    }
}

/// The key under which such a record is remembered. It belongs to this one record, so it never covers
/// another act, also not one with the same correlation and assignment ID.
pub(super) fn key_of(event: &ActivityLogEventItem) -> Option<String> {
    event.role.as_ref().map(|_| sha256_hex(format!("{}\ninstallation-role\n{}", event.scope_ref, event.event_id).as_bytes())[..24].to_string())
}

pub(super) fn is_installed(event: &ActivityLogEventItem) -> bool {
    event.role.as_ref().is_some_and(|role| role.installed.is_some())
}

/// Stores one low alert about all of them. It sends no message.
pub(super) async fn record(client: &mut PgWireClient, events: &[ActivityLogEventItem], new: &HashMap<String, String>, left: &mut Left) {
    let given: Vec<&ActivityLogEventItem> = events.iter().filter(|event| new.contains_key(&event.event_id)).collect();
    let (Some(first), Some(last)) = (given.first(), given.last()) else { return };
    let mut names: BTreeMap<&str, usize> = BTreeMap::new();
    for name in given.iter().filter_map(|event| event.role.as_ref()?.installed) {
        *names.entry(name).or_default() += 1;
    }
    let roles: Vec<String> = names.iter().map(|(name, n)| format!("{name}:{n}")).collect();
    let group = std::env::var("AZURE_RESOURCE_GROUP").unwrap_or_default();
    let event = OperationalAlertEvent {
        source: String::from(crate::azure_log_observer_telemetry::ALERT_SOURCE),
        alert_kind: String::from(ALERT_KIND),
        severity: AlertSeverity::Low,
        subscription_id: first.scope_ref.clone(),
        resource_id: scope_group(&first.scope_ref, &group),
        title: format!("The installation of FDAI gave its own accounts {} roles", given.len()),
        summary: format!(
            "Each role was checked against the request in the Activity Log and the list of roles that FDAI needs [roles_given={}; roles={}]",
            given.len(),
            roles.join(",")
        ),
        recommended_guard: None,
        evidence_digest: new.get(&first.event_id).cloned().unwrap_or_default(),
        observed_at: last.timestamp.clone(),
    };
    let recorded = record_security_alert(client, &event, &event.evidence_digest).await;
    if recorded.stored.is_err() {
        for event in given {
            left.add(event);
            left.unrecorded.extend(new.get(&event.event_id).cloned());
        }
    }
}

#[cfg(test)]
#[path = "install_roles_tests.rs"]
mod tests;
