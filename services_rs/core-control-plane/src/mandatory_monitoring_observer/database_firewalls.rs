// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Which databases let the internet through their firewall.
//!
//! Azure Resource Graph does not list the firewall rules of databases, so every server that public
//! addresses may reach is asked for its own rules. A server that did not answer keeps what was known
//! about it: it must not look closed now and newly opened with the next answer.
use std::collections::{BTreeMap, BTreeSet};

use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{
    is_internet_open_sql_fw, periodic_and_extended_rules::InfraDriftKind, InfraDriftDelta,
};
use fdai_http_runtime::serde_json::Value;
use futures_util::stream::{self, StreamExt as _};

use super::arg_and_kudu::ArgSecuritySnapshot;
use super::collectors::{s, subscription_from_resource_id};
use super::lanes::{bounded, sanitize_error, LaneRun, ABSTAIN_COLLECTION_LIMIT, ARM_CONCURRENCY};
use super::telemetry_source::MandatoryTelemetrySource;

/// The source name of the servers and of their rules in the lane status.
pub(crate) const SERVERS: &str = "arg_database_servers";
pub(crate) const FIREWALLS: &str = "arm_database_firewalls";
/// Raised whenever more kinds of databases are read, because what the old reading left out was not
/// opened just now.
pub(crate) const GENERATION: u32 = 1;

const REDIS: &str = "microsoft.cache/redis";
/// The kinds of servers and the API version that lists their firewall rules.
const KINDS: [(&str, &str); 4] = [
    ("microsoft.sql/servers", "2021-11-01"),
    ("microsoft.dbforpostgresql/flexibleservers", "2022-12-01"),
    ("microsoft.dbformysql/flexibleservers", "2021-05-01"),
    (REDIS, "2023-08-01"),
];

/// ARG: the database servers that public addresses may reach. A cache in a virtual network has no
/// public address, whatever its rules say.
pub const ARG_DATABASE_SERVERS_KQL: &str = "\
Resources \
| where type in~ ( \
    'microsoft.sql/servers', \
    'microsoft.dbforpostgresql/flexibleservers', \
    'microsoft.dbformysql/flexibleservers', \
    'microsoft.cache/redis' \
  ) \
| extend access = tolower(coalesce(tostring(properties.publicNetworkAccess), tostring(properties.network.publicNetworkAccess))) \
| where access !in ('disabled', 'securedbyperimeter') \
| where not(type =~ 'microsoft.cache/redis' and isnotempty(tostring(properties.subnetId))) \
| project id, type";

fn key(id: &str) -> String {
    id.trim().trim_end_matches('/').to_ascii_lowercase()
}

/// The server that a rule belongs to, in lower case. An open cache without any rule stands for itself.
fn server_of(rule_id: &str) -> String {
    let id = key(rule_id);
    id.split_once("/firewallrules/").map_or_else(|| id.clone(), |(server, _)| server.to_string())
}

/// What the firewalls of all database servers let in.
#[derive(Clone, Debug, Default)]
pub struct FirewallRead {
    /// Rule id, start and end address.
    open: Vec<(String, String, String)>,
    /// Servers that did not answer, in lower case.
    unread: BTreeSet<String>,
}

impl FirewallRead {
    /// Takes the answer of one server.
    pub(crate) fn add(&mut self, server: &str, answer: &Value) {
        let Some(rules) = answer.get("value").and_then(Value::as_array) else {
            self.unread.insert(key(server));
            return;
        };
        // A cache lets every address in until it has a rule. The databases let nobody in.
        if rules.is_empty() && key(server).contains(&format!("/providers/{REDIS}/")) {
            self.open.push((server.to_string(), String::from("0.0.0.0"), String::from("255.255.255.255")));
        }
        for rule in rules {
            let fields = rule.get("properties").unwrap_or(rule);
            let either = |one: &str, other: &str| Some(s(fields, one)).filter(|v| !v.is_empty()).unwrap_or_else(|| s(fields, other));
            let (start, end) = (either("startIpAddress", "startIP"), either("endIpAddress", "endIP"));
            let id = s(rule, "id");
            if !id.is_empty() && is_internet_open_sql_fw(&start, &end) {
                self.open.push((id, start, end));
            }
        }
    }

    pub(crate) fn add_to(&self, snapshots: &mut BTreeMap<String, ArgSecuritySnapshot>) {
        for (id, start, end) in &self.open {
            if let Some(snapshot) = snapshots.get_mut(&subscription_from_resource_id(id).to_ascii_lowercase()) {
                snapshot.sql_open_firewall_rules.insert(id.clone(), (start.clone(), end.clone()));
            }
        }
        for server in &self.unread {
            if let Some(snapshot) = snapshots.get_mut(&subscription_from_resource_id(server).to_ascii_lowercase()) {
                snapshot.unread_firewalls.insert(server.clone());
            }
        }
    }
}

/// Reads the firewall of every database server. `None` when the servers themselves are not known.
pub(crate) async fn read(
    src: &dyn MandatoryTelemetrySource,
    run: &mut LaneRun,
    subscriptions: &[String],
    limit: usize,
) -> Option<FirewallRead> {
    let rows = run.call(SERVERS, src.query_resource_graph(subscriptions, ARG_DATABASE_SERVERS_KQL)).await?;
    let mut servers: Vec<(String, &str)> = rows
        .iter()
        .filter_map(|row| {
            let kind = s(row, "type");
            let version = KINDS.iter().find(|(name, _)| kind.eq_ignore_ascii_case(name))?.1;
            Some((s(row, "id"), version)).filter(|(id, _)| !id.is_empty())
        })
        .collect();
    // Always the same servers, otherwise their rules would look new or gone.
    servers.sort();
    let mut found = FirewallRead::default();
    if servers.len() > limit {
        run.incomplete.insert(String::from(FIREWALLS), ABSTAIN_COLLECTION_LIMIT);
        found.unread.extend(servers.split_off(limit).iter().map(|(id, _)| key(id)));
    }
    let per_call = run.per_call;
    let requests: Vec<(String, String)> = servers
        .into_iter()
        .map(|(id, version)| {
            let path = format!("{}/firewallRules?api-version={version}", id.trim_end_matches('/'));
            (id, path)
        })
        .collect();
    let answers: Vec<(String, Result<Value, String>)> = stream::iter(requests)
        .map(|(id, path)| async move {
            let answer = bounded(per_call, src.arm_get(&path)).await;
            (id, answer)
        })
        .buffer_unordered(ARM_CONCURRENCY)
        .collect()
        .await;
    for (id, answer) in answers {
        match answer {
            Ok(rules) => found.add(&id, &rules),
            // Deleted after the list was made.
            Err(e) if e.starts_with("http 404") || e.starts_with("http_404") => {}
            Err(e) => {
                run.errors.insert(String::from(FIREWALLS), sanitize_error(&e));
                found.unread.insert(key(&id));
            }
        }
    }
    if !run.errors.contains_key(FIREWALLS) {
        run.ok.insert(String::from(FIREWALLS));
    }
    Some(found)
}

/// Whether the firewall that a rule belongs to was read before, so that a rule missing there is new.
pub(crate) fn was_known(before: &ArgSecuritySnapshot, rule_id: &str) -> bool {
    before.firewall_query == GENERATION && !before.unread_firewalls.contains(&server_of(rule_id))
}

/// Keeps what was known about the servers that did not answer this time.
pub(crate) fn keep_known(before: &ArgSecuritySnapshot, now: &mut ArgSecuritySnapshot) {
    if before.firewall_query != GENERATION {
        return;
    }
    now.unread_firewalls.retain(|server| {
        for (id, range) in before.sql_open_firewall_rules.iter().filter(|(id, _)| server_of(id) == *server) {
            now.sql_open_firewall_rules.insert(id.clone(), range.clone());
        }
        before.unread_firewalls.contains(server)
    });
}

/// The databases that everybody can reach when their firewall is read for the first time. They were
/// open before FDAI looked, and nothing else would ever tell. Access for the services of Azure alone
/// (`0.0.0.0` to `0.0.0.0`) is told only when somebody adds it.
pub(crate) fn already_open(before: Option<&ArgSecuritySnapshot>, now: &ArgSecuritySnapshot, now_ms: i64) -> Vec<InfraDriftDelta> {
    now.sql_open_firewall_rules
        .iter()
        .filter(|(id, _)| before.is_none_or(|before| !was_known(before, id)))
        .filter(|(_, (start, end))| start != end)
        .map(|(id, (start_ip, end_ip))| InfraDriftDelta {
            resource_id: id.clone(),
            subscription_id: now.subscription_id.clone(),
            timestamp_ms: now_ms,
            caller: String::from("unknown-caller"),
            caller_ip: String::new(),
            kind: InfraDriftKind::DatabaseAlreadyOpen { start_ip: start_ip.clone(), end_ip: end_ip.clone() },
        })
        .collect()
}

#[cfg(test)]
#[path = "database_firewalls_tests.rs"]
mod tests;
