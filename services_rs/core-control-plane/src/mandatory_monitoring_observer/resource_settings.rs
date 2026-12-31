// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What a write left behind. Azure records many writes without their request, so the resource itself
//! is read then. The settings of each resource are remembered, because automation writes the same
//! settings again and again, and only a change is news.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{
    activity_took_effect, is_replacing_write, is_settings_write, is_whole_request_write, needs_request_body_marker, MandatoryArmEvent,
    REQ_ALLOW_BLOB_PUBLIC_ACCESS, REQ_ALSO_CHANGED_BY, REQ_BODY_PRESENT, REQ_INSTALLER_APP_ID, REQ_INSTALLER_RESOURCE,
    REQ_READ_FROM_RESOURCE, REQ_REPLACED_BEFORE_READ, REQ_SETTINGS_DIGEST, REQ_SETTINGS_UNCHANGED,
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

const STORAGE_DEFENDER_API: &str = "2022-12-01-preview";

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
    ("microsoft.dbformysql/flexibleservers/advancedthreatprotectionsettings/write", "2023-12-30"),
    ("microsoft.dbformysql/flexibleservers/firewallrules/write", "2021-05-01"),
    ("microsoft.dbformysql/flexibleservers/write", "2021-05-01"),
    ("microsoft.dbforpostgresql/flexibleservers/advancedthreatprotectionsettings/write", "2024-08-01"),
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
    ("microsoft.security/advancedthreatprotectionsettings/write", "2019-01-01"),
    ("microsoft.security/defenderforstoragesettings/write", STORAGE_DEFENDER_API),
    ("microsoft.security/pricings/write", "2024-01-01"),
    ("microsoft.servicebus/namespaces/write", "2021-11-01"),
    ("microsoft.sql/managedinstances/advancedthreatprotectionsettings/write", "2021-11-01"),
    ("microsoft.sql/managedinstances/securityalertpolicies/write", "2021-11-01"),
    ("microsoft.sql/managedinstances/databases/advancedthreatprotectionsettings/write", "2021-11-01"),
    ("microsoft.sql/managedinstances/databases/securityalertpolicies/write", "2021-11-01"),
    ("microsoft.sql/servers/advancedthreatprotectionsettings/write", "2021-11-01"),
    ("microsoft.sql/servers/securityalertpolicies/write", "2021-11-01"),
    ("microsoft.sql/servers/databases/advancedthreatprotectionsettings/write", "2021-11-01"),
    ("microsoft.sql/servers/databases/securityalertpolicies/write", "2021-11-01"),
    ("microsoft.sql/servers/firewallrules/write", "2021-11-01"),
    ("microsoft.sql/servers/write", "2021-11-01"),
    ("microsoft.storage/storageaccounts/write", "2023-01-01"),
    ("microsoft.synapse/workspaces/securityalertpolicies/write", "2021-06-01"),
    ("microsoft.synapse/workspaces/sqlpools/securityalertpolicies/write", "2021-06-01"),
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

fn same_caller(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

fn write_key(ev: &MandatoryArmEvent) -> String {
    format!("{}|{}", resource_key(ev), ev.operation.trim().to_ascii_lowercase())
}

/// The resource shows only the last of several writes. When somebody else wrote the same settings
/// afterwards, nobody can tell what the earlier write had set, so it is not judged by their values.
fn mark_replaced(events: &mut [MandatoryArmEvent], known: &KnownSettings) {
    let mut last: BTreeMap<String, (i64, String)> = BTreeMap::new();
    for ev in events.iter().filter(|ev| is_replacing_write(&ev.operation) && activity_took_effect(&ev.status)) {
        let entry = last.entry(write_key(ev)).or_insert((ev.timestamp_ms, ev.caller.clone()));
        if ev.timestamp_ms > entry.0 {
            *entry = (ev.timestamp_ms, ev.caller.clone());
        }
    }
    for ev in events.iter_mut().filter(|ev| needs_resource(ev) && is_replacing_write(&ev.operation)) {
        let key = write_key(ev);
        let in_batch = last.get(&key).map(|(at, by)| (*at, by.as_str()));
        let earlier_read = known.by_write.get(&key).filter(|k| !k.by.is_empty()).map(|k| (k.at_ms, k.by.as_str()));
        if in_batch.into_iter().chain(earlier_read).any(|(at, by)| at > ev.timestamp_ms && !same_caller(by, &ev.caller)) {
            ev.request_scalars.insert(String::from(REQ_REPLACED_BEFORE_READ), String::from("true"));
        }
    }
}

fn needs_resource(ev: &MandatoryArmEvent) -> bool {
    !ev.request_scalars.contains_key(REQ_REPLACED_BEFORE_READ)
        && activity_took_effect(&ev.status)
        && !has_request_details(ev) && api_version(&ev.operation).is_some()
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
    ev.request_scalars.extend(recorded.request_scalars);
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
    let marks = [
        REQ_ALSO_CHANGED_BY,
        REQ_BODY_PRESENT,
        REQ_INSTALLER_APP_ID,
        REQ_INSTALLER_RESOURCE,
        REQ_READ_FROM_RESOURCE,
        REQ_SETTINGS_UNCHANGED,
    ];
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
    /// Empty when somebody else replaced them before they were read.
    settings: BTreeMap<String, String>,
    by: String,
    /// When the resource was read for them; 0 when the request itself was recorded.
    read_at_ms: i64,
    /// Last write that changed something.
    changed_ms: i64,
    /// The latest write since then, while it counts as a repetition. It is judged after all when a write
    /// that came in between arrives late.
    unchanged: Option<Box<MandatoryArmEvent>>,
    /// What was set before, in time order, while a part of the past is still to be read.
    past: Vec<Before>,
}

/// Settings that a later write replaced.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(crate = "fdai_http_runtime::serde", default)]
struct Before {
    since_ms: i64,
    settings: BTreeMap<String, String>,
}

/// More changes of one resource than this are not remembered while the past is read.
const MAX_PAST: usize = 50;

impl Known {
    /// What was set at `at_ms`, or `None` when that is not known.
    fn settings_at(&self, at_ms: i64) -> Option<&BTreeMap<String, String>> {
        if at_ms > self.changed_ms {
            return Some(&self.settings);
        }
        self.past.iter().rev().find(|before| before.since_ms <= at_ms).map(|before| &before.settings)
    }

    /// Takes `later`, the newest write, back as a repetition when the write before it set the same.
    fn repeats_after_all(&mut self, later: &MandatoryArmEvent) -> bool {
        let settings = settings_of(later);
        let is_repeated = self.at_ms == later.timestamp_ms
            && self.changed_ms == self.at_ms
            && self.past.last().is_some_and(|before| !before.settings.is_empty() && leaves_as_is(&before.settings, &settings));
        if let Some(before) = self.past.pop_if(|_| is_repeated) {
            let mut later = later.clone();
            later.request_scalars.remove(REQ_ALSO_CHANGED_BY);
            later.request_scalars.insert(String::from(REQ_SETTINGS_UNCHANGED), String::from("true"));
            self.changed_ms = before.since_ms;
            self.unchanged = Some(Box::new(later));
        }
        is_repeated
    }

    fn remember(&mut self, since_ms: i64, settings: BTreeMap<String, String>) {
        let at = self.past.partition_point(|before| before.since_ms <= since_ms);
        self.past.insert(at, Before { since_ms, settings });
        if self.past.len() > MAX_PAST {
            self.past.remove(0);
        }
    }
}

/// Whether a write with `settings` left everything as it was.
fn leaves_as_is(before: &BTreeMap<String, String>, settings: &BTreeMap<String, String>) -> bool {
    settings.iter().all(|(name, value)| before.get(name) == Some(value))
}

/// Whether both writes set the same thing to something else.
fn contradicts(later: &BTreeMap<String, String>, settings: &BTreeMap<String, String>) -> bool {
    settings.iter().any(|(name, value)| later.get(name).is_some_and(|other| other != value))
}

/// Azure can record a write hours after a later one.
const LATE_RECORD_MS: i64 = 24 * 60 * 60_000;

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
    ///
    /// Returns earlier writes that counted as repetitions until a late record showed that they were none.
    /// They were never alerted, so judging them now repeats nothing.
    ///
    /// While a part of the past is missing, up to the read that brings the last of it, a late write is compared with what was set at its own
    /// time, so what later writes replaced is kept.
    #[must_use]
    pub(crate) fn mark_repeats(
        &mut self,
        events: &mut [MandatoryArmEvent],
        snapshots: &BTreeMap<String, ArgSecuritySnapshot>,
        is_past_missing: bool,
    ) -> Vec<MandatoryArmEvent> {
        let mut judge_again = Vec::new();
        let mut order: Vec<usize> = (0..events.len()).collect();
        order.sort_by_key(|&i| events[i].timestamp_ms);
        for i in order {
            let ev = &mut events[i];
            if !activity_took_effect(&ev.status) || !is_settings_write(&ev.operation) {
                continue;
            }
            let is_replaced = ev.request_scalars.contains_key(REQ_REPLACED_BEFORE_READ);
            let settings = if is_replaced { BTreeMap::new() } else { settings_of(ev) };
            if settings.is_empty() && !is_replaced {
                continue;
            }
            let resource = resource_key(ev);
            let key = write_key(ev);
            let known = self.by_write.get(&key);
            // A record that arrives late says nothing about what came after it.
            if known.is_some_and(|k| k.at_ms > ev.timestamp_ms) {
                let Some(k) = self.by_write.get_mut(&key) else { continue };
                let before = k.settings_at(ev.timestamp_ms).cloned();
                if !is_replaced && !ev.is_new_resource && before.as_ref().is_some_and(|b| !b.is_empty() && leaves_as_is(b, &settings)) {
                    ev.request_scalars.insert(String::from(REQ_SETTINGS_UNCHANGED), String::from("true"));
                    continue;
                }
                // But when the later write set the same as before this one, it has changed it back.
                let is_between = ev.timestamp_ms > k.changed_ms
                    && if is_replacing_write(&ev.operation) {
                        is_replaced || !leaves_as_is(&k.settings, &settings)
                    } else {
                        k.unchanged.as_deref().is_some_and(|later| contradicts(&settings_of(later), &settings))
                    };
                if let Some(mut later) = k.unchanged.take_if(|_| is_between) {
                    if is_past_missing {
                        k.remember(k.changed_ms, k.settings.clone());
                    }
                    k.changed_ms = k.at_ms;
                    later.request_scalars.remove(REQ_SETTINGS_UNCHANGED);
                    if !same_caller(&later.caller, &ev.caller) {
                        later.request_scalars.insert(String::from(REQ_ALSO_CHANGED_BY), ev.caller.clone());
                    }
                    judge_again.push(*later);
                }
                if is_past_missing && !is_replaced && ev.timestamp_ms < k.changed_ms {
                    let mut now = before.filter(|_| !ev.is_new_resource).unwrap_or_default();
                    now.extend(settings);
                    k.remember(ev.timestamp_ms, now);
                }
                continue;
            }
            if is_replaced {
                let past = self.by_write.remove(&key).map(|k| k.past).unwrap_or_default();
                let unread = Known { at_ms: ev.timestamp_ms, changed_ms: ev.timestamp_ms, by: ev.caller.clone(), past, ..Known::default() };
                self.by_write.insert(key, unread);
                continue;
            }
            // What was known came from this write already, or was never read.
            let shared_with = known
                .filter(|k| is_replacing_write(&ev.operation) && !k.by.is_empty() && !same_caller(&k.by, &ev.caller))
                .filter(|k| k.settings.is_empty() || k.read_at_ms >= ev.timestamp_ms)
                .map(|k| k.by.clone());
            let repeated = match known {
                _ if shared_with.is_some() => false,
                Some(k) => leaves_as_is(&k.settings, &settings),
                None => was_open_before(ev, &resource, snapshots),
            };
            let entry = self.by_write.entry(key).or_default();
            if is_past_missing && !entry.settings.is_empty() && !(repeated && !ev.is_new_resource) {
                entry.remember(entry.changed_ms, entry.settings.clone());
            }
            if ev.is_new_resource {
                entry.settings.clear();
            }
            entry.at_ms = ev.timestamp_ms;
            entry.by.clone_from(&ev.caller);
            entry.read_at_ms = ev.request_scalars.get(REQ_READ_FROM_RESOURCE).and_then(|at| at.parse().ok()).unwrap_or(0);
            entry.settings.extend(settings);
            if let Some(other) = shared_with {
                ev.request_scalars.insert(String::from(REQ_ALSO_CHANGED_BY), other);
            }
            if repeated && !ev.is_new_resource {
                ev.request_scalars.insert(String::from(REQ_SETTINGS_UNCHANGED), String::from("true"));
                // A read of the past can bring any write that came in between, not only a late record.
                entry.unchanged = (is_past_missing || is_replacing_write(&ev.operation)).then(|| Box::new(ev.clone()));
            } else {
                entry.changed_ms = ev.timestamp_ms;
                entry.unchanged = None;
            }
        }
        // A further late record can have set the same once more, so the later write changed nothing after all.
        judge_again.retain(|later| !self.by_write.get_mut(&write_key(later)).is_some_and(|k| k.repeats_after_all(later)));
        let newest = events.iter().map(|ev| ev.timestamp_ms).max().unwrap_or(0);
        for known in self.by_write.values_mut() {
            let is_over = |ev: &MandatoryArmEvent| newest.saturating_sub(ev.timestamp_ms) > LATE_RECORD_MS;
            if !is_past_missing {
                known.past.clear();
                if known.unchanged.as_deref().is_some_and(|ev| is_over(ev) || !is_replacing_write(&ev.operation)) {
                    known.unchanged = None;
                }
            }
        }
        if self.by_write.len() > MAX_KNOWN_RESOURCES {
            let mut times: Vec<i64> = self.by_write.values().map(|k| k.at_ms).collect();
            times.sort_unstable();
            let keep_from = times[times.len() - MAX_KNOWN_RESOURCES];
            self.by_write.retain(|_, k| k.at_ms >= keep_from);
        }
        judge_again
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
        mark_replaced(events, &*self.known_settings.read().await);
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
        // A write that comes while the resources are read may already show in the answer.
        let read_at_ms = super::current_unix_ms();
        for ev in events.iter_mut().filter(|ev| needs_resource(ev)) {
            if let Some(resource) = resource_path(ev).and_then(|path| read.get(&path)) {
                apply_resource(ev, resource);
                if let Some(mark) = ev.request_scalars.get_mut(REQ_READ_FROM_RESOURCE) {
                    *mark = read_at_ms.to_string();
                }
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
    let mut id = resource_key(ev);
    let mut version = api_version(&ev.operation)?;
    // The older setting of a storage account always reads as off, even while the account is protected.
    if let Some(account) = id.strip_suffix("/advancedthreatprotectionsettings/current") {
        if account.contains("/microsoft.storage/storageaccounts/") {
            (id, version) = (format!("{account}/defenderforstoragesettings/current"), STORAGE_DEFENDER_API);
        }
    }
    // Names can contain spaces, such as `Application Insights Smart Detection`.
    let path: Vec<String> = id.split('/').map(encode).collect();
    (id.starts_with("/subscriptions/") && !id.contains("..")).then(|| format!("{}?api-version={version}", path.join("/")))
}

/// Applies recorded resources to recorded events and marks the repeats; returns the paths without one.
#[cfg(test)]
pub(crate) fn replay(events: &mut [MandatoryArmEvent], resources: &BTreeMap<String, Value>) -> Vec<String> {
    let mut missing = BTreeSet::new();
    mark_replaced(events, &KnownSettings::default());
    for ev in events.iter_mut().filter(|ev| needs_resource(ev)) {
        let Some(path) = resource_path(ev) else { continue };
        match resources.get(&path) {
            Some(resource) => apply_resource(ev, resource),
            None => {
                missing.insert(path);
            }
        }
    }
    let _ = KnownSettings::default().mark_repeats(events, &BTreeMap::new(), false);
    missing.into_iter().collect()
}

#[cfg(test)]
#[path = "resource_settings_tests.rs"]
mod tests;
