// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Resources that still allow TLS below 1.2, parted into those that can be raised and those whose clients still
//! use an old version. The setting alone does not say that: only the record of the service does, or the day from
//! which Azure itself refuses the old versions.

use super::backends::Part;
use super::*;

/// Resources whose records are read in one look.
const LOOKED_AT: usize = 12;
const DATABASES: usize = 30;
const SQL: &str = "/microsoft.sql/servers/";
/// A storage account has one log for each of these. One that is not sent leaves its clients unseen.
const STORAGE_LOGS: [&str; 4] = ["StorageBlobLogs", "StorageFileLogs", "StorageQueueLogs", "StorageTableLogs"];

/// `end` is the day from which Azure itself takes TLS 1.2 or newer only. It leads to the advice to raise, so it stands here only
/// when a page of Microsoft names it and it holds for existing resources with a lower setting too. Otherwise it is empty.
struct Service {
    part: &'static str,
    name: &'static str,
    end: &'static str,
}

const SERVICES: [Service; 8] = [
    // "for both existing and new storage accounts in all clouds"
    // https://techcommunity.microsoft.com/blog/azurestorageblog/tls-1-0-and-1-1-support-will-be-removed-for-new--existing-azure-storage-accounts/4026181
    Service { part: "/microsoft.storage/storageaccounts/", name: "storage account", end: "2026-02-03" },
    // Microsoft names 2026-07-31 for servers set to None only, and says nothing of those set to 1.0 or 1.1.
    // https://techcommunity.microsoft.com/t5/azure-sql-blog/azure-sql-is-retiring-the-no-minimum-tls-mintls-none/ba-p/4508933
    Service { part: SQL, name: "Azure SQL server", end: "" },
    // "Azure Cache for Redis instances reject connections using TLS 1.0 or 1.1 at this point"
    // https://learn.microsoft.com/en-us/azure/azure-cache-for-redis/cache-remove-tls-10-11
    Service { part: "/microsoft.cache/redis/", name: "Redis cache", end: "2025-04-01" },
    // The page names no day.
    // https://learn.microsoft.com/azure/service-bus-messaging/transport-layer-security-configure-minimum-version
    Service { part: "/microsoft.servicebus/namespaces/", name: "Service Bus", end: "" },
    // "Support for TLS 1.0 and 1.1 ended on October 20, 2025"
    // https://learn.microsoft.com/en-us/azure/event-hubs/transport-layer-security-enforce-minimum-version
    Service { part: "/microsoft.eventhub/namespaces/", name: "Event Hubs", end: "2025-10-20" },
    // "Starting August 31, 2025, all Cosmos DB database accounts must use Transport Layer Security (TLS) 1.2 or higher"
    // https://learn.microsoft.com/en-us/azure/cosmos-db/self-serve-minimum-tls-enforcement
    Service { part: "/microsoft.documentdb/databaseaccounts/", name: "Cosmos DB", end: "2025-08-31" },
    // Azure does not change a gateway whose TLS policy was chosen by its owner, so its day proves nothing here.
    // https://learn.microsoft.com/en-us/azure/application-gateway/application-gateway-tls-version-retirement
    Service { part: "/microsoft.network/applicationgateways/", name: "Application Gateway", end: "" },
    // "regardless of the minTlsVersion and scmMinTlsVersion values configured on the app"
    // https://learn.microsoft.com/azure/app-service/tls-minimum-version
    Service { part: "/microsoft.web/sites/", name: "web or function app", end: "2027-05-31" },
];

const WITH_SETTING: &str = "resources | where type in~ ('microsoft.storage/storageaccounts', 'microsoft.sql/servers', 'microsoft.cache/redis', 'microsoft.servicebus/namespaces', 'microsoft.eventhub/namespaces', 'microsoft.documentdb/databaseaccounts', 'microsoft.network/applicationgateways') \
     | extend least = tostring(coalesce(properties.minimumTlsVersion, properties.minimalTlsVersion, properties.sslPolicy.minProtocolVersion, properties.sslPolicy.policyName)) | where isnotempty(least) | project id, least";
const APPS: &str = "appserviceresources | where type =~ 'microsoft.web/sites/config' | extend least = tostring(properties.MinTlsVersion) | where isnotempty(least) | project id, least";

/// Whether a setting lets versions below 1.2 in. Each service writes it in its own way.
fn is_low(least: &str) -> bool {
    matches!(
        least.to_ascii_lowercase().as_str(),
        "1.0" | "1.1" | "none" | "tls1_0" | "tls1_1" | "tls" | "tls11" | "tlsv1_0" | "tlsv1_1" | "appgwsslpolicy20150501" | "appgwsslpolicy20170401"
    )
}

/// `TLS 1.1`, `TLSv1.0`, `1.0` and `TLS1.1` are old. Anything that names no version is not known to be old.
fn is_old(version: &str) -> bool {
    let digits: String = version.chars().filter(|c| c.is_ascii_digit() || *c == '.').collect();
    matches!(digits.as_str(), "1" | "1.0" | "1.1") || version.to_ascii_lowercase().starts_with("ssl")
}

/// Only a version that is named and new speaks for a raise. `None`, an unencrypted connection, is cut off by it as well.
fn is_new(version: &str) -> bool {
    let digits: String = version.chars().filter(|c| c.is_ascii_digit() || *c == '.').collect();
    matches!(digits.as_str(), "1.2" | "1.3")
}

fn service_of(id: &str) -> Option<&'static Service> {
    let low = id.to_ascii_lowercase();
    SERVICES.iter().find(|one| low.contains(one.part))
}

/// What the record of a service shows about the versions in use.
#[derive(Debug, PartialEq)]
enum Use {
    /// The clients with an old version, one line each.
    Old(Vec<String>),
    /// So many connections were recorded, all with a new version.
    New(f64),
    /// Nothing is recorded, and why.
    Unknown(String),
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or("")
}

const NO_RECORD: &str = "the service keeps no record of the version";
const NO_LOG: &str = "no request is in the logs of this period, or its logs are not sent to Log Analytics";
const NO_COUNT: &str = "no connection was counted in this period";

/// Rows of `Version`, `Times`, `Client`, `Last`, `Log`. `logs` are all logs the service has.
fn use_in_logs(rows: &[Value], logs: &[&str]) -> Use {
    let times = |row: &Value| row["Times"].as_f64().or_else(|| row["Times"].as_str()?.parse().ok()).unwrap_or(0.0);
    let named: Vec<&Value> = rows.iter().filter(|row| !text(row, "Version").is_empty()).collect();
    let old: Vec<String> = named.iter().filter(|row| is_old(text(row, "Version"))).map(|row| {
        format!("{} requests with {} from {}, last on {} UTC", round(times(row)), text(row, "Version"), if text(row, "Client").trim().is_empty() { "an unknown client" } else { text(row, "Client") }, text(row, "Last").chars().take(16).collect::<String>())
    }).collect();
    if !old.is_empty() {
        return Use::Old(old);
    }
    if named.is_empty() {
        return Use::Unknown(NO_LOG.to_string());
    }
    let unclear: f64 = named.iter().filter(|row| !is_new(text(row, "Version"))).map(|row| times(row)).sum();
    if unclear > 0.0 {
        return Use::Unknown(format!("{} requests name no version that is known", round(unclear)));
    }
    let silent: Vec<&str> = logs.iter().filter(|log| !named.iter().any(|row| text(row, "Log") == **log)).copied().collect();
    if !silent.is_empty() {
        return Use::Unknown(format!("nothing is in {}, which means no request or a log that is not sent to Log Analytics", silent.join(", ")));
    }
    Use::New(named.iter().map(|row| times(row)).sum())
}

/// Successful connections of the databases of a server, by version. `None` for a database that was not read, and
/// `left_out` for those not asked at all: one of them can hold the client that a raise would cut off.
fn use_in_counts(databases: &[(String, Option<Vec<Part>>)], left_out: usize) -> Use {
    let (mut old, mut new, mut unclear) = (Vec::new(), 0.0, 0.0);
    let unread = left_out + databases.iter().filter(|one| one.1.is_none()).count();
    for (name, part) in databases.iter().flat_map(|(name, parts)| parts.iter().flatten().map(move |part| (name, part))) {
        let n: f64 = part.points.iter().map(|point| point.1).sum();
        let version = part.of.get("sslprotocol").map_or("", String::as_str);
        if n > 0.0 && is_old(version) {
            let last = part.points.iter().rfind(|point| point.1 > 0.0).map(|point| in_korea(&point.0)).unwrap_or_default();
            old.push(format!("{} connections to the database {name} with {version}, last at {last} (Korean time)", round(n)));
        } else if is_new(version) {
            new += n;
        } else {
            unclear += n;
        }
    }
    let missing = format!("{unread} of {} databases were not read", databases.len() + left_out);
    if !old.is_empty() {
        if unread > 0 {
            old.push(format!("{missing}, so there can be more"));
        }
        return Use::Old(old);
    }
    if unread > 0 {
        return Use::Unknown(format!("{missing}, and one of them can have a client with an old version"));
    }
    if unclear > 0.0 {
        return Use::Unknown(format!("{} connections name no TLS version, so they may be unencrypted, and a raise cuts those off too", round(unclear)));
    }
    if new > 0.0 { Use::New(new) } else { Use::Unknown(NO_COUNT.to_string()) }
}

/// The lines of one resource, and its place in the order: still used, not known, can be raised.
fn verdict(id: &str, least: &str, used: &Use, today: &str, days: i64) -> (u8, Vec<String>) {
    let Some(service) = service_of(id) else { return (1, Vec::new()) };
    let what = format!("{} ({}, allows {least} and newer)", last_part(id), service.name);
    let is_over = !service.end.is_empty() && service.end <= today;
    match used {
        Use::Old(clients) => {
            let mut lines = vec![format!("STILL USED: {what}. Raising it to 1.2 cuts these clients off until they are updated")];
            lines.extend(clients.iter().map(|client| format!("  {client}")));
            (0, lines)
        }
        Use::New(n) => (2, vec![format!("CAN BE RAISED: {what}. All {} recorded in the last {days} days used 1.2 or newer", round(*n))]),
        Use::Unknown(_) if is_over => (2, vec![format!("CAN BE RAISED: {what}. Azure itself refuses older versions for this service since {}, so nobody can use one", service.end)]),
        Use::Unknown(why) => {
            let end = if service.end.is_empty() { String::new() } else { format!(". Azure stops older versions for this service on {}, so it has to be raised before", service.end) };
            (1, vec![format!("NOT KNOWN: {what}: {why}{end}")])
        }
    }
}

/// Requests by version and client. `App` is what the client calls itself.
fn log_query(id: &str) -> Option<String> {
    let low = id.to_ascii_lowercase();
    let rows = if low.contains("/storageaccounts/") {
        "union isfuzzy=true withsource=Log StorageBlobLogs, StorageFileLogs, StorageQueueLogs, StorageTableLogs | extend Version=TlsVersion, Address=tostring(split(CallerIpAddress, ':')[0]), App=UserAgentHeader"
    } else if low.contains("/applicationgateways/") {
        "union isfuzzy=true (AGWAccessLogs | project TimeGenerated, Version=SslProtocol, Address=ClientIp, App=UserAgent), \
         (AzureDiagnostics | where Category == 'ApplicationGatewayAccessLog' | project TimeGenerated, Version=column_ifexists('sslProtocol_s', ''), Address=column_ifexists('clientIP_s', ''), App=column_ifexists('userAgent_s', '')) | extend Log=''"
    } else {
        return None;
    };
    // Clients with a new version are one row for each version, so that those with an old one always fit.
    Some(format!(
        "{rows} | where isnotempty(Version) | extend Old=Version matches regex @'(?i)^(ssl|tls ?v?1(\\.[01])?$|1(\\.[01])?$)' | extend Client=iff(Old, strcat(Address, ' ', substring(App, 0, 60)), '') \
         | summarize Times=count(), Last=tostring(max(TimeGenerated)) by Version, Client, Old, Log | order by Old desc, Times desc | take 20"
    ))
}

impl Reader<'_> {
    pub(super) async fn tls(&self, read: &Value) -> Result<Found, String> {
        let target = read["target"].as_str().unwrap_or("");
        let only = if target.is_empty() {
            None
        } else {
            Some(self.one_target(read, &SERVICES.map(|one| one.part), "a storage account, an Azure SQL server, a Redis cache, a Service Bus or Event Hubs namespace, a Cosmos DB account, an Application Gateway, a web or function app").await?)
        };
        let days = read["hours"].as_i64().unwrap_or(168) / 24;
        let (rest, apps) = tokio::join!(self.fixed(WITH_SETTING), self.fixed(APPS));
        let mut found = Found::default();
        if let Err(why) = &apps {
            found.notes.push(format!("the settings of web and function apps were not read: {}", plain_error(why, "").chars().take(160).collect::<String>()));
        }
        let all = [rest?, apps.unwrap_or_default()].concat();
        if all.iter().any(|row| !row["left_out"].is_null()) {
            found.notes.push(String::from("there are more resources than one read gives, so this is a part of them"));
        }
        // The settings of an application stand in a resource below it. A slot has its own.
        let read_rows: Vec<(String, String)> = all.iter().filter(|row| row["id"].is_string()).map(|row| {
            let id = text(row, "id");
            (id.to_ascii_lowercase().find("/config/").map_or(id, |at| &id[..at]).to_string(), text(row, "least").to_string())
        }).filter(|(id, _)| only.as_ref().is_none_or(|one| one.eq_ignore_ascii_case(id))).collect();
        let low: Vec<&(String, String)> = read_rows.iter().filter(|(_, least)| is_low(least)).collect();
        if low.is_empty() {
            found.lines.push(match (&only, read_rows.first()) {
                (Some(id), Some((_, least))) => format!("{} already asks for {least}, so no version below 1.2 is allowed", last_part(id)),
                (Some(id), None) => format!("{} says nothing about its lowest version, so the default of its service holds", last_part(id)),
                _ => format!("{} resources name their lowest TLS version, and none of them allows one below 1.2", read_rows.len()),
            });
            found.total = found.lines.len();
            return Ok(found);
        }
        // Those with a record come first: for the others the answer stands already.
        let (with_record, without): (Vec<_>, Vec<_>) = low.into_iter().partition(|(id, _)| log_query(id).is_some() || id.to_ascii_lowercase().contains(SQL));
        let skipped = with_record.len().saturating_sub(LOOKED_AT);
        let looks = futures_util::future::join_all(with_record.iter().take(LOOKED_AT).map(|(id, _)| self.tls_use(id, days))).await;
        let today: String = period(1).1.chars().take(10).collect();
        let mut said: Vec<(u8, Vec<String>)> = with_record.iter().zip(&looks).map(|((id, least), used)| verdict(id, least, used, &today, days)).collect();
        said.extend(without.iter().map(|(id, least)| verdict(id, least, &Use::Unknown(NO_RECORD.to_string()), &today, days)));
        said.sort_by_key(|one| one.0);
        let count = |place: u8| said.iter().filter(|one| one.0 == place).count();
        found.lines.push(format!("{} resources allow TLS below 1.2: {} still used with an old version, {} not known, {} can be raised", said.len() + skipped, count(0), count(1), count(2)));
        found.lines.extend(said.into_iter().flat_map(|one| one.1));
        if looks.iter().any(|used| matches!(used, Use::New(_))) {
            found.notes.push(format!("a client that did not connect in these {days} days does not show. Ask for a longer period before a raise when something runs once a month"));
        }
        if skipped > 0 {
            found.notes.push(format!("the records of {skipped} more resources were not read. Ask for one of them by its name"));
        }
        found.total = found.lines.len();
        Ok(found)
    }

    async fn tls_use(&self, id: &str, days: i64) -> Use {
        if let Some(query) = log_query(id) {
            let (from, to) = period(days * 24);
            return match crate::azure_log_observer::lines::query_one(id, &query, &from, &to).await {
                // Azure answers with a part of the rows and an error beside them when it did not get through.
                Ok(answer) if answer["error"].is_null() => use_in_logs(&free_query::rows_of(&answer), if id.to_ascii_lowercase().contains("/storageaccounts/") { &STORAGE_LOGS } else { &[] }),
                _ => Use::Unknown(String::from("its logs could not be read completely")),
            };
        }
        let Ok(databases) = self.pages(&format!("{id}/databases?api-version=2021-11-01")).await else { return Use::Unknown(String::from("its databases could not be read")) };
        let (from, to) = period(days * 24);
        // `master` counts as well: a client that names no database connects to it.
        let names: Vec<&str> = databases.iter().map(|one| text(one, "name")).take(DATABASES).collect();
        let mut counted = Vec::new();
        for some in names.chunks(10) {
            counted.extend(futures_util::future::join_all(some.iter().map(|name| {
                let place = format!("{id}/databases/{name}");
                let (from, to) = (&from, &to);
                async move { (name.to_string(), self.split(&place, "connection_successful", "Total", "PT1H", (from, to), "SslProtocol eq '*'").await.ok()) }
            })).await);
        }
        use_in_counts(&counted, databases.len() - names.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STORE: &str = "/subscriptions/s/resourceGroups/g/providers/Microsoft.Storage/storageAccounts/stshop";
    const APP: &str = "/subscriptions/s/resourceGroups/g/providers/Microsoft.Web/sites/web-shop";

    #[test]
    fn each_service_writes_an_old_version_in_its_own_way() {
        for low in ["TLS1_0", "TLS1_1", "1.0", "1.1", "None", "Tls", "Tls11", "TLSv1_1", "AppGwSslPolicy20170401"] {
            assert!(is_low(low), "{low}");
        }
        for fine in ["TLS1_2", "1.2", "1.3", "Tls12", "TLSv1_2", "AppGwSslPolicy20170401S", "AppGwSslPolicy20220101", ""] {
            assert!(!is_low(fine), "{fine}");
        }
        assert!(["TLS 1.0", "TLSv1.1", "1.1", "TLSv1", "SSLv3"].iter().all(|one| is_old(one)));
        assert!(["TLS 1.2", "TLSv1.3", "1.2", "", "unknown"].iter().all(|one| !is_old(one)));
    }

    #[test]
    fn a_client_with_an_old_version_is_named_and_stops_the_raise() {
        let used = use_in_logs(&[json!({"Version": "TLS 1.0", "Times": 12, "Client": "192.0.2.4 old-agent", "Last": "2026-12-30T01:02:03Z"}), json!({"Version": "TLS 1.2", "Times": 900, "Client": "", "Last": "x"})], &[]);
        let (place, lines) = verdict(STORE, "TLS1_0", &used, "2025-06-01", 7);
        assert!(place == 0 && lines[0].starts_with("STILL USED: stshop") && lines[1].contains("12 requests with TLS 1.0 from 192.0.2.4 old-agent, last on 2026-12-30T01:02"), "{lines:?}");
        assert_eq!(use_in_logs(&[json!({"Version": "TLS 1.3", "Times": 5, "Client": ""})], &[]), Use::New(5.0));
        assert_eq!(use_in_logs(&[], &[]), Use::Unknown(NO_LOG.to_string()));
        assert!(matches!(use_in_logs(&[json!({"Version": "other", "Times": 5})], &[]), Use::Unknown(_)));
    }

    #[test]
    fn a_log_that_is_silent_leaves_a_storage_account_open() {
        let row = |log: &str| json!({"Version": "TLS 1.2", "Times": 5, "Log": log});
        assert!(matches!(use_in_logs(&[row("StorageBlobLogs")], &STORAGE_LOGS), Use::Unknown(why) if why.contains("StorageFileLogs, StorageQueueLogs, StorageTableLogs")));
        assert_eq!(use_in_logs(&STORAGE_LOGS.map(row), &STORAGE_LOGS), Use::New(20.0));
    }

    #[test]
    fn without_a_record_only_the_day_of_azure_decides() {
        let none = Use::Unknown(NO_RECORD.to_string());
        assert_eq!(verdict(STORE, "TLS1_0", &none, "2026-01-01", 7).0, 1, "before that day it is open");
        assert!(verdict(STORE, "TLS1_0", &none, "2027-01-02", 7).1[0].contains("since 2026-02-03"));
        let app = verdict(APP, "1.0", &none, "2027-01-02", 7);
        assert!(app.0 == 1 && app.1[0].ends_with("on 2027-05-31, so it has to be raised before"), "{app:?}");
        for open in ["Microsoft.Sql/servers/sql", "Microsoft.ServiceBus/namespaces/bus", "Microsoft.Network/applicationGateways/gate"] {
            assert_eq!(verdict(&format!("/subscriptions/s/resourceGroups/g/providers/{open}"), "1.0", &none, "2030-01-01", 7).0, 1, "{open} has no confirmed day");
        }
    }

    #[test]
    fn counts_of_a_database_are_read_by_version() {
        let part = |version: &str, n: f64| Part { of: BTreeMap::from([(String::from("sslprotocol"), version.to_string())]), points: vec![(String::from("2026-12-28T01:00"), n), (String::from("2026-12-28T02:00"), 0.0)] };
        let of = |parts| use_in_counts(&[(String::from("orders"), Some(parts))], 0);
        assert_eq!(of(vec![part("1.2", 4.0), part("1.1", 0.0)]), Use::New(4.0));
        assert!(matches!(of(vec![part("1.2", 4.0), part("1.1", 2.0)]), Use::Old(lines) if lines[0].contains("2 connections to the database orders with 1.1, last at 12-28 10:00")));
        assert_eq!(of(Vec::new()), Use::Unknown(NO_COUNT.to_string()));
        assert!(matches!(of(vec![part("1.2", 4.0), part("None", 1.0)]), Use::Unknown(why) if why.contains("unencrypted")));
    }

    #[test]
    fn a_database_that_was_not_read_stops_the_advice_to_raise() {
        let part = |version: &str| Part { of: BTreeMap::from([(String::from("sslprotocol"), version.to_string())]), points: vec![(String::from("2026-12-28T01:00"), 4.0)] };
        let (read, failed) = (|version: &str| (String::from("orders"), Some(vec![part(version)])), || (String::from("old"), None));
        assert!(matches!(use_in_counts(&[read("1.2"), failed()], 0), Use::Unknown(why) if why.starts_with("1 of 2 databases")));
        assert!(matches!(use_in_counts(&[read("1.2")], 3), Use::Unknown(why) if why.starts_with("3 of 4 databases")));
        assert!(matches!(use_in_counts(&[read("1.0"), failed()], 0), Use::Old(lines) if lines.len() == 2 && lines[1].contains("there can be more")));
    }
}
