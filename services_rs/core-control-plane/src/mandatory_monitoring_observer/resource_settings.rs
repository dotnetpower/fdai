// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What a write left behind. Azure records many writes without their request, so the resource itself
//! is read then. The settings of each resource are remembered, because automation writes the same
//! settings again and again, and only a change is news.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{
    activity_took_effect, is_settings_write, is_whole_request_write, needs_request_body_marker, MandatoryArmEvent,
    REQ_ALLOW_BLOB_PUBLIC_ACCESS, REQ_BODY_PRESENT, REQ_READ_FROM_RESOURCE, REQ_SETTINGS_DIGEST,
    REQ_SETTINGS_UNCHANGED,
};
use fdai_http_runtime::serde::{Deserialize, Serialize};
use fdai_http_runtime::serde_json::{Map, Value};
use futures_util::stream::{self, StreamExt as _};
use fdai_http_runtime::ring::digest::{digest, SHA256};

use super::activity_log_direct::{encode, text};
use super::activity_log_lane::has_request_details;
use super::arg_and_kudu::ArgSecuritySnapshot;
use super::collectors::{map_activity_rows_to_arm_events, ACTIVITY_REQUEST_COLUMNS};
use super::lanes::{bounded, LaneRun, ARM_CONCURRENCY};
use super::telemetry_source::MandatoryTelemetrySource;
use super::{arm_event_hash, MandatoryMonitoringObserverState};
use crate::subscription_shield_collector::parse_iso8601_utc_ms;

/// Row column that carries [`settings_digest`].
pub(crate) const DIGEST_COLUMN: &str = "SettingsDigest";
/// Resources read per cycle; what is left stays unjudged and is retried while the event is recent.
const MAX_SETTING_READS: usize = 60;
const MAX_KNOWN_RESOURCES: usize = 20_000;

/// `(operation, API version)` of the settings writes that can be read back.
const READABLE_WRITES: &[(&str, &str)] = &[
    ("microsoft.authorization/roleassignments/write", "2022-04-01"),
    ("microsoft.authorization/policyassignments/write", "2022-06-01"),
    ("microsoft.cache/redis/firewallrules/write", "2023-08-01"),
    ("microsoft.cognitiveservices/accounts/write", "2023-05-01"),
    ("microsoft.cognitiveservices/accounts/deployments/write", "2023-05-01"),
    ("microsoft.compute/virtualmachines/write", "2023-09-01"),
    ("microsoft.compute/virtualmachinescalesets/write", "2023-09-01"),
    ("microsoft.containerregistry/registries/write", "2023-07-01"),
    ("microsoft.containerservice/managedclusters/agentpools/write", "2023-10-01"),
    ("microsoft.dataprotection/backupvaults/write", "2023-05-01"),
    ("microsoft.dbformysql/flexibleservers/firewallrules/write", "2021-05-01"),
    ("microsoft.dbformysql/flexibleservers/write", "2021-05-01"),
    ("microsoft.dbforpostgresql/flexibleservers/firewallrules/write", "2022-12-01"),
    ("microsoft.dbforpostgresql/flexibleservers/write", "2022-12-01"),
    ("microsoft.documentdb/databaseaccounts/write", "2023-04-15"),
    ("microsoft.eventhub/namespaces/write", "2021-11-01"),
    ("microsoft.insights/actiongroups/write", "2023-01-01"),
    ("microsoft.insights/activitylogalerts/write", "2020-10-01"),
    ("microsoft.insights/diagnosticsettings/write", "2021-05-01-preview"),
    ("microsoft.insights/metricalerts/write", "2018-03-01"),
    ("microsoft.insights/scheduledqueryrules/write", "2021-08-01"),
    ("microsoft.keyvault/vaults/write", "2023-07-01"),
    ("microsoft.network/applicationgatewaywebapplicationfirewallpolicies/write", "2023-09-01"),
    ("microsoft.network/firewallpolicies/write", "2023-09-01"),
    ("microsoft.network/frontdoorwebapplicationfirewallpolicies/write", "2022-05-01"),
    ("microsoft.network/networksecuritygroups/securityrules/write", "2023-09-01"),
    ("microsoft.network/networksecuritygroups/write", "2023-09-01"),
    ("microsoft.network/publicipaddresses/write", "2023-09-01"),
    ("microsoft.operationalinsights/workspaces/tables/write", "2022-10-01"),
    ("microsoft.operationalinsights/workspaces/write", "2022-10-01"),
    ("microsoft.recoveryservices/vaults/backupconfig/write", "2023-04-01"),
    ("microsoft.recoveryservices/vaults/write", "2023-04-01"),
    ("microsoft.security/pricings/write", "2024-01-01"),
    ("microsoft.servicebus/namespaces/write", "2021-11-01"),
    ("microsoft.sql/servers/firewallrules/write", "2021-11-01"),
    ("microsoft.sql/servers/write", "2021-11-01"),
    ("microsoft.storage/storageaccounts/write", "2023-01-01"),
    ("microsoft.web/sites/basicpublishingcredentialspolicies/write", "2022-09-01"),
    ("microsoft.web/sites/slots/basicpublishingcredentialspolicies/write", "2022-09-01"),
];

fn api_version(operation: &str) -> Option<&'static str> {
    let op = operation.trim();
    READABLE_WRITES.iter().find(|(name, _)| op.eq_ignore_ascii_case(name)).map(|(_, version)| *version)
}

fn resource_key(ev: &MandatoryArmEvent) -> String {
    ev.resource_id.trim().trim_end_matches('/').to_ascii_lowercase()
}

/// Values that change without anybody changing a setting.
fn without_noise(value: &Value) -> Value {
    const NOISE: [&str; 5] = ["etag", "provisioningstate", "metadata", "systemdata", "resourceguid"];
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .filter(|(key, _)| !NOISE.contains(&key.to_ascii_lowercase().as_str()))
                .map(|(key, v)| (key.clone(), without_noise(v)))
                .collect::<Map<_, _>>(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(without_noise).collect()),
        other => other.clone(),
    }
}

/// Digest of the settings in a request or a resource, for writes judged as a whole.
pub(crate) fn digest_column(operation: &str, body: &Value) -> Option<(&'static str, String)> {
    let settings = body.get("properties").filter(|_| is_whole_request_write(operation))?;
    let hash = digest(&SHA256, without_noise(settings).to_string().as_bytes());
    Some((DIGEST_COLUMN, hash.as_ref().iter().take(16).map(|b| format!("{b:02x}")).collect()))
}

fn needs_resource(ev: &MandatoryArmEvent) -> bool {
    activity_took_effect(&ev.status) && !has_request_details(ev) && api_version(&ev.operation).is_some()
}

/// Fills in the request values from the resource. Who, when, and whether it is new stay as recorded.
fn apply_resource(ev: &mut MandatoryArmEvent, resource: &Value) {
    let columns = ACTIVITY_REQUEST_COLUMNS
        .iter()
        .map(|(column, pointer)| (*column, text(resource, pointer)))
        .chain(digest_column(&ev.operation, resource))
        .filter(|(_, value)| !value.is_empty());
    let mut row: Map<String, Value> = Map::new();
    for (column, value) in columns {
        row.entry(column.to_string()).or_insert(Value::String(value));
    }
    row.insert(String::from("OperationNameValue"), Value::String(ev.operation.clone()));
    let Some(read) = map_activity_rows_to_arm_events(&[Value::Object(row)], ev.timestamp_ms).pop() else {
        return;
    };
    if !has_request_details(&read) {
        return;
    }
    let recorded = ev.clone();
    *ev = MandatoryArmEvent {
        timestamp_ms: recorded.timestamp_ms,
        subscription_id: recorded.subscription_id,
        caller: recorded.caller,
        caller_object_id: recorded.caller_object_id,
        caller_ip: recorded.caller_ip,
        operation: recorded.operation,
        resource_id: recorded.resource_id,
        status: recorded.status,
        site_state_before: recorded.site_state_before,
        is_new_resource: recorded.is_new_resource,
        ..read
    };
    let op = ev.operation.trim().to_ascii_lowercase();
    let is_network_rule = op.contains("/networksecuritygroups/") || op.ends_with("/firewallrules/write");
    // Azure leaves the value out when public access was never restricted.
    if needs_request_body_marker(&op)
        && !is_network_rule
        && ev.public_network_access.is_empty()
        && !ev.network_acl_default_action.eq_ignore_ascii_case("deny")
    {
        ev.public_network_access = String::from("Enabled");
    }
    ev.request_scalars.insert(String::from(REQ_READ_FROM_RESOURCE), String::from("true"));
}

/// The settings of one write that a rule judges; empty when they are not known.
fn settings_of(ev: &MandatoryArmEvent) -> BTreeMap<String, String> {
    if is_whole_request_write(&ev.operation) {
        let whole = ev.request_scalars.get(REQ_SETTINGS_DIGEST);
        return whole.map(|v| (String::from(REQ_SETTINGS_DIGEST), v.clone())).into_iter().collect();
    }
    let flag = |v: Option<bool>| v.map(|v| v.to_string()).unwrap_or_default();
    let single = [
        ("location", ev.location.clone()),
        ("pricing_tier", ev.pricing_tier.clone()),
        ("allow_basic_auth", flag(ev.allow_basic_auth)),
        ("deployment_model", ev.deployment_model.clone()),
        ("deployment_capacity", ev.deployment_capacity.map(|v| v.to_string()).unwrap_or_default()),
        ("deployment_sku", ev.deployment_sku.clone()),
        ("nsg_source_prefix", ev.nsg_source_prefix.clone()),
        ("nsg_source_prefixes", ev.nsg_source_prefixes.join(",")),
        ("nsg_access", ev.nsg_access.clone()),
        ("nsg_direction", ev.nsg_direction.clone()),
        ("sql_fw_start_ip", ev.sql_fw_start_ip.clone()),
        ("sql_fw_end_ip", ev.sql_fw_end_ip.clone()),
        ("public_network_access", ev.public_network_access.clone()),
        ("network_acl_default_action", ev.network_acl_default_action.clone()),
        ("allow_shared_key_access", flag(ev.allow_shared_key_access)),
    ];
    let marks = [REQ_BODY_PRESENT, REQ_READ_FROM_RESOURCE, REQ_SETTINGS_UNCHANGED];
    single
        .into_iter()
        .map(|(key, value)| (key.to_string(), value))
        .chain(
            ev.request_scalars
                .iter()
                .filter(|(key, _)| !marks.contains(&key.as_str()))
                .map(|(key, value)| (key.clone(), value.clone())),
        )
        .map(|(key, value)| (key, value.trim().to_ascii_lowercase()))
        .filter(|(_, value)| !value.is_empty())
        .collect()
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(crate = "fdai_http_runtime::serde", default)]
struct Known {
    at_ms: i64,
    settings: BTreeMap<String, String>,
}

/// `resource|operation -> settings` after the latest judged write.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(crate = "fdai_http_runtime::serde", default)]
pub(crate) struct KnownSettings {
    by_write: BTreeMap<String, Known>,
}

impl KnownSettings {
    pub(crate) fn hydrate(&mut self, saved: Self) {
        for (key, known) in saved.by_write {
            self.by_write.entry(key).or_insert(known);
        }
    }

    /// Marks the writes that left everything as it was. The first write to a resource is judged,
    /// unless the previous snapshot already had the resource open; the snapshot comparison (`pq-02`)
    /// reports the opening itself.
    pub(crate) fn mark_repeats(
        &mut self,
        events: &mut [MandatoryArmEvent],
        snapshots: &BTreeMap<String, ArgSecuritySnapshot>,
    ) {
        let mut order: Vec<usize> = (0..events.len()).collect();
        order.sort_by_key(|&i| events[i].timestamp_ms);
        for i in order {
            let ev = &mut events[i];
            if !activity_took_effect(&ev.status) || !is_settings_write(&ev.operation) {
                continue;
            }
            let settings = settings_of(ev);
            if settings.is_empty() {
                continue;
            }
            let resource = resource_key(ev);
            let key = format!("{resource}|{}", ev.operation.trim().to_ascii_lowercase());
            let known = self.by_write.get(&key);
            // A record that arrives late says nothing about what came after it.
            if known.is_some_and(|k| k.at_ms > ev.timestamp_ms) {
                continue;
            }
            let repeated = match known {
                Some(k) => settings.iter().all(|(name, value)| k.settings.get(name) == Some(value)),
                None => was_open_before(ev, &resource, snapshots),
            };
            let entry = self.by_write.entry(key).or_default();
            if ev.is_new_resource {
                entry.settings.clear();
            }
            entry.at_ms = ev.timestamp_ms;
            entry.settings.extend(settings);
            if repeated && !ev.is_new_resource {
                ev.request_scalars.insert(String::from(REQ_SETTINGS_UNCHANGED), String::from("true"));
            }
        }
        if self.by_write.len() > MAX_KNOWN_RESOURCES {
            let mut times: Vec<i64> = self.by_write.values().map(|k| k.at_ms).collect();
            times.sort_unstable();
            let keep_from = times[times.len() - MAX_KNOWN_RESOURCES];
            self.by_write.retain(|_, k| k.at_ms >= keep_from);
        }
    }
}

/// `(write, resource type)` of the resources whose record says `OK`, not `Created`, when they are new.
const UNMARKED_CREATIONS: &[(&str, &str)] = &[
    ("microsoft.web/sites/write", "Microsoft.Web/sites"),
    ("microsoft.web/sites/slots/write", "Microsoft.Web/sites/slots"),
];
/// Longest time from the request to the record that says the app is ready.
const CREATION_MS: i64 = 10 * 60_000;
/// Set once the creation time is known, so that the event counts as judged.
const CREATED_TIME_READ: &str = "created_time_read";

/// Whether the creation time of the written resource must be read to tell a new one from an update.
fn needs_created_time(ev: &MandatoryArmEvent) -> bool {
    activity_took_effect(&ev.status) && !ev.is_new_resource && !has_request_details(ev) && created_time_path(ev).is_some()
}

/// Resource Manager returns the creation time only in a list, so the list is narrowed to one name.
fn created_time_path(ev: &MandatoryArmEvent) -> Option<String> {
    let op = ev.operation.trim();
    let (_, kind) = UNMARKED_CREATIONS.iter().find(|(name, _)| op.eq_ignore_ascii_case(name))?;
    let id = resource_key(ev);
    let parts: Vec<&str> = id.split('/').collect();
    let name = match parts.as_slice() {
        ["", "subscriptions", _, "resourcegroups", _, "providers", _, "sites", app] => (*app).to_string(),
        ["", "subscriptions", _, "resourcegroups", _, "providers", _, "sites", app, "slots", slot] => format!("{app}/{slot}"),
        _ => return None,
    };
    let filter = encode(&format!("name eq '{}' and resourceType eq '{kind}'", name.replace('\'', "''")));
    Some(format!("/subscriptions/{}/resources?api-version=2021-04-01&$expand=createdTime&$filter={filter}", encode(parts[2])))
}

/// Marks the first write after the creation time as the one that created the resource.
fn mark_creations(events: &mut [MandatoryArmEvent], created: &BTreeMap<String, i64>) {
    let mut first: BTreeMap<&str, i64> = BTreeMap::new();
    let ids: Vec<String> = events.iter().map(resource_key).collect();
    for (ev, id) in events.iter().zip(&ids) {
        let Some(&at) = created.get(id).filter(|_| activity_took_effect(&ev.status) && created_time_path(ev).is_some()) else {
            continue;
        };
        if (at..=at + CREATION_MS).contains(&ev.timestamp_ms) {
            let t = first.entry(id).or_insert(ev.timestamp_ms);
            *t = ev.timestamp_ms.min(*t);
        }
    }
    for (ev, id) in events.iter_mut().zip(&ids) {
        if created.contains_key(id) && needs_created_time(ev) {
            ev.is_new_resource = first.get(id.as_str()) == Some(&ev.timestamp_ms);
            ev.request_scalars.insert(String::from(CREATED_TIME_READ), String::from("true"));
        }
    }
}

fn was_open_before(ev: &MandatoryArmEvent, resource: &str, snapshots: &BTreeMap<String, ArgSecuritySnapshot>) -> bool {
    let blob_public = ev.request_scalars.get(REQ_ALLOW_BLOB_PUBLIC_ACCESS).is_some_and(|v| v.eq_ignore_ascii_case("true"));
    // The account write is also judged by its region, which the snapshot does not know.
    ev.request_scalars.contains_key(REQ_READ_FROM_RESOURCE)
        && !blob_public
        && !ev.operation.to_ascii_lowercase().contains("microsoft.cognitiveservices/")
        && snapshots.get(&ev.subscription_id.trim().to_ascii_lowercase()).is_some_and(|snapshot| {
            snapshot
                .paas_public_access_resources
                .keys()
                .any(|id| id.trim().trim_end_matches('/').eq_ignore_ascii_case(resource))
        })
}

impl MandatoryMonitoringObserverState {
    /// Reads the settings of resources whose write was recorded without a request. A failed read
    /// leaves the event unchanged, so its rule abstains.
    pub(crate) async fn read_missing_settings(
        &self,
        src: &dyn MandatoryTelemetrySource,
        run: &LaneRun,
        events: &mut [MandatoryArmEvent],
    ) {
        if !events.iter().any(needs_resource) {
            return;
        }
        let paths: BTreeSet<String> = {
            let seen = self.seen_events.read().await;
            let judged = |ev: &MandatoryArmEvent| seen.get(&arm_event_hash(ev)).is_some_and(|(_, detailed)| *detailed);
            // The newest first: their resources are the least likely to have changed since.
            let mut waiting: Vec<&MandatoryArmEvent> =
                events.iter().filter(|ev| needs_resource(ev) && !judged(ev)).collect();
            waiting.sort_by_key(|ev| std::cmp::Reverse(ev.timestamp_ms));
            let mut paths = BTreeSet::new();
            for path in waiting.into_iter().filter_map(resource_path) {
                if paths.len() >= MAX_SETTING_READS {
                    break;
                }
                paths.insert(path);
            }
            paths
        };
        let per_call = run.per_call;
        let read: BTreeMap<String, Value> = stream::iter(paths)
            .map(|path| async move {
                let answer = bounded(per_call, src.arm_get(&path)).await;
                answer.ok().map(|resource| (path, resource))
            })
            .buffer_unordered(ARM_CONCURRENCY)
            .filter_map(|r| async move { r })
            .collect()
            .await;
        for ev in events.iter_mut().filter(|ev| needs_resource(ev)) {
            if let Some(resource) = resource_path(ev).and_then(|path| read.get(&path)) {
                apply_resource(ev, resource);
            }
        }
    }
}

impl MandatoryMonitoringObserverState {
    /// Finds the web apps and slots that were created, not updated. A failed read is retried while the
    /// event is recent.
    pub(crate) async fn read_creation_times(
        &self,
        src: &dyn MandatoryTelemetrySource,
        run: &LaneRun,
        events: &mut [MandatoryArmEvent],
    ) {
        let paths: BTreeSet<String> = {
            let seen = self.seen_events.read().await;
            let judged = |ev: &MandatoryArmEvent| seen.get(&arm_event_hash(ev)).is_some_and(|(_, detailed)| *detailed);
            let mut waiting: Vec<&MandatoryArmEvent> =
                events.iter().filter(|ev| needs_created_time(ev) && !judged(ev)).collect();
            waiting.sort_by_key(|ev| std::cmp::Reverse(ev.timestamp_ms));
            let mut paths = BTreeSet::new();
            for path in waiting.into_iter().filter_map(created_time_path) {
                if paths.len() >= MAX_SETTING_READS {
                    break;
                }
                paths.insert(path);
            }
            paths
        };
        let per_call = run.per_call;
        let answers: Vec<Value> = stream::iter(paths)
            .map(|path| async move { bounded(per_call, src.arm_get(&path)).await.ok() })
            .buffer_unordered(ARM_CONCURRENCY)
            .filter_map(|r| async move { r })
            .collect()
            .await;
        // Apps in different groups can share a name in the list, so the ID decides.
        let created: BTreeMap<String, i64> = answers
            .iter()
            .filter_map(|answer| answer.get("value")?.as_array())
            .flatten()
            .filter_map(|r| {
                let id = text(r, "/id").trim_end_matches('/').to_ascii_lowercase();
                Some((id, parse_iso8601_utc_ms(&text(r, "/createdTime"))?))
            })
            .collect();
        mark_creations(events, &created);
    }
}

fn resource_path(ev: &MandatoryArmEvent) -> Option<String> {
    let id = resource_key(ev);
    let version = api_version(&ev.operation)?;
    // Names can contain spaces, such as `Application Insights Smart Detection`.
    let path: Vec<String> = id.split('/').map(encode).collect();
    (id.starts_with("/subscriptions/") && !id.contains("..")).then(|| format!("{}?api-version={version}", path.join("/")))
}

/// Applies recorded resources to recorded events and marks the repeats; returns the paths without one.
#[cfg(test)]
pub(crate) fn replay(events: &mut [MandatoryArmEvent], resources: &BTreeMap<String, Value>) -> Vec<String> {
    let mut missing = BTreeSet::new();
    for ev in events.iter_mut().filter(|ev| needs_resource(ev)) {
        let Some(path) = resource_path(ev) else { continue };
        match resources.get(&path) {
            Some(resource) => apply_resource(ev, resource),
            None => {
                missing.insert(path);
            }
        }
    }
    KnownSettings::default().mark_repeats(events, &BTreeMap::new());
    missing.into_iter().collect()
}

#[cfg(test)]
#[path = "resource_settings_tests.rs"]
mod tests;
