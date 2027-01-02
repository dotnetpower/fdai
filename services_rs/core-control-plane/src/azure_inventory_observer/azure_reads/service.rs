// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What a managed service refuses, leaves undone or runs differently: throttled requests of Cosmos DB, messages that
//! nobody finishes in Service Bus and Event Hubs, which side of API Management fails, failing functions, and how
//! the slots of a web app differ. `cache` holds why a Redis cache is slow, and `links` the tunnels and circuits to another site. A value of an application setting is never read out, only its name.

use super::backends::Part;
use super::*;

const KINDS: [&str; 7] = ["/databaseaccounts/", "/microsoft.servicebus/namespaces/", "/microsoft.eventhub/namespaces/", "/microsoft.apimanagement/service/", "/microsoft.web/sites/", "/microsoft.storage/storageaccounts/", "/microsoft.keyvault/vaults/"];
const SHOWN: usize = 25;
const MOST_TOPICS: usize = 12;
const MOST_SLOTS: usize = 3;
/// A partition at this share of its limit is about to refuse requests.
const FULL: f64 = 90.0;

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or("")
}

fn dim(part: &Part, key: &str) -> String {
    part.of.get(key).cloned().unwrap_or_default()
}

fn sum(part: &Part) -> f64 {
    part.points.iter().map(|p| p.1).sum()
}

fn highest(part: &Part) -> f64 {
    part.points.iter().map(|p| p.1).fold(0.0, f64::max)
}

/// The sum for each value of some dimensions. Azure writes a name sometimes in lower case.
fn sums(parts: &[Part], key: impl Fn(&Part) -> String) -> BTreeMap<String, f64> {
    let mut all = BTreeMap::new();
    for part in parts {
        *all.entry(key(part)).or_insert(0.0) += sum(part);
    }
    all
}

/// Since when a count grows: the first value after it was lowest. Nothing when it does not stand above that.
fn growing_since(points: &[(String, f64)]) -> Option<(f64, String)> {
    let last = points.last()?.1;
    let low = points.iter().map(|p| p.1).fold(f64::MAX, f64::min);
    let at = points.iter().rposition(|p| p.1 <= low)?;
    (last > low + 0.5).then(|| (low, in_korea(&points[at + 1].0)))
}

fn first_at(part: &Part) -> Option<String> {
    part.points.iter().find(|p| p.1 > 0.0).map(|p| in_korea(&p.0))
}

fn share(part: f64, all: f64) -> String {
    if all > 0.0 { format!("{:.1} %", part / all * 100.0) } else { String::from("?") }
}

/// One collection of Cosmos DB with what it refused, and whether one partition or all of them are at the limit.
fn collection_lines(all: &[Part], refused: &[Part], used: &[Part], limits: &[Part]) -> Vec<String> {
    let name = |part: &Part| format!("{}/{}", dim(part, "databasename"), dim(part, "collectionname")).to_ascii_lowercase();
    let (total, bad) = (sums(all, name), sums(refused, name));
    let mut names: Vec<&String> = total.keys().filter(|name| !name.contains("<empty>") && !name.contains("__empty")).collect();
    let of = |sums: &BTreeMap<String, f64>, name: &String| sums.get(name).copied().unwrap_or(0.0);
    names.sort_by(|a, b| of(&bad, b).total_cmp(&of(&bad, a)).then(of(&total, b).total_cmp(&of(&total, a))));
    names.into_iter().take(SHOWN).map(|one| {
        let (n, no) = (of(&total, one), of(&bad, one));
        let since = refused.iter().filter(|part| name(part) == *one).filter_map(first_at).min();
        let limit = limits.iter().filter(|part| name(part) == *one).map(highest).fold(0.0, f64::max);
        let mut parts: Vec<(String, f64)> = used.iter().filter(|part| name(part) == *one).map(|part| (dim(part, "partitionkeyrangeid"), highest(part))).collect();
        parts.sort_by(|a, b| b.1.total_cmp(&a.1));
        let why = match parts.as_slice() {
            [] => String::from("how full its partitions were is not known"),
            [(_, only)] if *only >= FULL => format!("its only partition reached {} % of its throughput, so the throughput of the whole collection is used up", round(*only)),
            [(id, most), rest @ ..] if *most >= FULL && !rest.is_empty() => {
                let middle = rest[rest.len() / 2].1;
                if middle <= most / 2.0 {
                    format!("ONE PARTITION CARRIES THE LOAD: range {id} reached {} %, the usual one of the other {} only {} %. More throughput is shared by all of them, so a partition key that spreads the load helps more", round(*most), rest.len(), round(middle))
                } else {
                    format!("all {} partitions are busy, the fullest at {} %, so the throughput of the whole collection is used up", parts.len(), round(*most))
                }
            }
            [(_, most), ..] => format!("the fullest of its {} partitions reached {} %", parts.len(), round(*most)),
        };
        let limit = if limit > 0.0 { format!("{} RU/s", round(limit)) } else { String::from("shared with its database or serverless") };
        let when = since.map(|at| format!(", first at {at} (Korean time)")).unwrap_or_default();
        format!("collection {one}: {} of {} requests refused with 429 ({}){when}; throughput {limit}; {why}", round(no), round(n), share(no, n))
    }).collect()
}

/// What the present state of a queue or subscription says by itself.
fn counts(own: &Value) -> String {
    let n = |key: &str| own["countDetails"][key].as_i64().unwrap_or(0);
    let state = match text(own, "status") { "" | "Active" => String::new(), other => format!(", STATE {other}") };
    format!(
        "{} failed messages (dead-letter) and {} waiting now{}{state}; a message fails after {} deliveries, one delivery may take {}{}",
        n("deadLetterMessageCount"), n("activeMessageCount"),
        if n("scheduledMessageCount") > 0 { format!(", {} scheduled", n("scheduledMessageCount")) } else { String::new() },
        own["maxDeliveryCount"], plain_time(text(own, "lockDuration")),
        if own["deadLetteringOnMessageExpiration"] == true { format!(", and when it is older than {}", plain_time(text(own, "defaultMessageTimeToLive"))) } else { String::new() },
    )
}

/// `PT1M30S` in words, and no end for the largest value.
fn plain_time(iso: &str) -> String {
    if iso.is_empty() || iso.starts_with("P10675199D") {
        return String::from("any time");
    }
    let (mut out, mut number) = (Vec::new(), String::new());
    let mut in_time = false;
    for c in iso.trim_start_matches('P').chars() {
        match c {
            'T' => in_time = true,
            '0'..='9' | '.' => number.push(c),
            _ => {
                let unit = match (c, in_time) { ('D', _) => "days", ('H', _) => "hours", ('M', true) => "minutes", ('S', _) => "seconds", _ => "months" };
                out.push(format!("{} {unit}", std::mem::take(&mut number)));
            }
        }
    }
    out.join(" ")
}

/// The one line of an entity over time, from the metrics with its name.
fn entity_line(name: &str, dead: &[Part], waiting: &[Part], came: &[Part], done: &[Part]) -> String {
    let of = |parts: &[Part]| parts.iter().position(|part| dim(part, "entityname").eq_ignore_ascii_case(name));
    let total = |parts: &[Part]| of(parts).map_or(0.0, |at| sum(&parts[at]));
    let grown = |parts: &[Part], what: &str| of(parts).and_then(|at| growing_since(&parts[at].points)).map(|(low, at)| format!("{what} grow since {at} (Korean time), from {}", round(low)));
    let mut said = vec![format!("came in {}, finished {}", round(total(came)), round(total(done)))];
    said.extend(grown(dead, "failed messages"));
    said.extend(grown(waiting, "waiting messages"));
    said.join("; ")
}

/// Which side a failed request of API Management failed on. The gateway names a reason only for its own errors.
fn side_of(reason: &str, backend: &str) -> &'static str {
    let low = reason.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|word| low.contains(word));
    let none = low.is_empty() || low == "none" || low.contains("empty");
    if has(&["client"]) {
        "THE CALLER went away"
    } else if has(&["backend", "timeout"]) {
        "BACKEND NOT REACHED by the gateway"
    } else if has(&["subscription", "token", "ratelimit", "quota", "authoriz", "certificate", "ipaddress", "callerip", "header", "expression", "policy", "validat"]) {
        "A POLICY of the gateway refused it"
    } else if !none {
        "THE GATEWAY itself"
    } else if backend.starts_with(['4', '5']) {
        "THE BACKEND answered with the error"
    } else {
        "THE GATEWAY or a policy, without a reason"
    }
}

const NO_API: &str = "(none at this address)";

/// The API of a request. A request to an address that no API has belongs to none.
fn api_of(part: &Part) -> String {
    Some(dim(part, "apiid")).filter(|api| !api.is_empty() && !api.eq_ignore_ascii_case("__empty")).unwrap_or_else(|| String::from(NO_API))
}

fn api_lines(parts: &[Part]) -> Vec<String> {
    let mut all: BTreeMap<String, (f64, f64)> = BTreeMap::new();
    let mut failed: BTreeMap<(String, String), (f64, Option<String>)> = BTreeMap::new();
    for part in parts.iter().filter(|part| sum(part) > 0.0) {
        let (api, code, back, reason) = (api_of(part), dim(part, "gatewayresponsecode"), dim(part, "backendresponsecode"), dim(part, "lasterrorreason"));
        let is_bad = code.starts_with(['4', '5']);
        let one = all.entry(api.clone()).or_default();
        one.0 += sum(part);
        if is_bad {
            one.1 += sum(part);
            let side = if api == NO_API { "THE ADDRESS belongs to no API" } else { side_of(&reason, &back) };
            let why = if reason.is_empty() || reason.eq_ignore_ascii_case("none") { String::new() } else { format!(", reason {reason}") };
            let back = if back.is_empty() || back == "0" { String::from("no answer of the backend") } else { format!("backend {back}") };
            let group = failed.entry((api, format!("{side}: answered {code}, {back}{why}"))).or_default();
            group.0 += sum(part);
            group.1 = [group.1.take(), first_at(part)].into_iter().flatten().min();
        }
    }
    let mut apis: Vec<(String, (f64, f64))> = all.into_iter().collect();
    apis.sort_by(|a, b| b.1.1.total_cmp(&a.1.1));
    let mut lines: Vec<String> = apis.iter().take(SHOWN).map(|(api, (n, bad))| format!("API {}: {} of {} requests failed ({})", api, round(*bad), round(*n), share(*bad, *n))).collect();
    let mut failed: Vec<_> = failed.into_iter().collect();
    failed.sort_by(|a, b| b.1.0.total_cmp(&a.1.0));
    lines.extend(failed.into_iter().take(SHOWN).map(|((api, what), (n, since))| format!("API {}, {} times{}: {what}", api, round(n), since.map(|at| format!(" since {at} (Korean time)")).unwrap_or_default())));
    lines
}

/// Settings of two slots side by side. Only plain values are shown, and a start command only by its name.
fn setting_lines(slot: &str, live: &Value, other: &Value) -> Vec<String> {
    // A list that only repeats another setting, and what belongs to one slot by its nature.
    let skipped = |key: &str| matches!(key, "publishingUsername" | "scmType" | "metadata" | "appSettings" | "connectionStrings" | "azureStorageAccounts" | "machineKey" | "virtualApplications") || key.ends_with("Id");
    // What Azure leaves out has its default, which nobody can compare.
    let is_set = |value: &Value| !(value.is_null() || value == "");
    let (Some(live), Some(other)) = (live.as_object(), other.as_object()) else { return Vec::new() };
    live.iter().filter_map(|(key, here)| {
        let there = other.get(key).filter(|there| *there != here && is_set(there))?;
        if skipped(key) || !is_set(here) {
            return None;
        }
        let plain = |value: &Value| value.as_str().map_or_else(|| value.to_string(), |text| text.chars().take(80).collect());
        Some(if key == "appCommandLine" || here.is_array() || here.is_object() {
            format!("setting {key}: production and {slot} differ")
        } else {
            format!("setting {key}: production {}, {slot} {}", plain(here), plain(there))
        })
    }).collect()
}

/// The application settings that differ, by name. The values in the answer of Azure are dropped here.
fn difference_lines(slot: &str, rows: &[Value]) -> Vec<String> {
    let mut by_kind: BTreeMap<String, BTreeSet<&str>> = BTreeMap::new();
    for row in rows {
        let own = &row["properties"];
        if matches!(text(own, "settingType"), "AppSetting" | "ConnectionString") {
            // Azure writes an absent one in words.
            let absent = |key: &str| matches!(text(own, key), "" | "Not set");
            let how = match (absent("valueInCurrentSlot"), absent("valueInTargetSlot")) {
                (false, true) => String::from("only in production"),
                (true, false) => format!("only in {slot}"),
                _ => String::from("another value on each side"),
            };
            by_kind.entry(how).or_default().insert(text(own, "settingName"));
        }
    }
    by_kind.into_iter().map(|(how, names)| format!("application settings and connection strings, {how}: {}", names.into_iter().collect::<Vec<_>>().join(", "))).collect()
}

impl Reader<'_> {
    pub(super) async fn service(&self, read: &Value) -> Result<Found, String> {
        let kinds: Vec<&str> = KINDS.into_iter().chain(super::cache::KINDS).chain(super::links::KINDS).collect();
        let id = self.one_target(read, &kinds, "a VPN or ExpressRoute gateway, a connection of one, an ExpressRoute circuit, a Redis cache, a Cosmos DB account, a Service Bus or Event Hubs namespace, an API Management service, a web app, a function app, a storage account, a key vault").await?;
        let hours = read["hours"].as_i64().unwrap_or(24);
        let (from, to) = period(hours);
        let span = (from.as_str(), to.as_str());
        let step = if hours <= 24 { "PT5M" } else { "PT1H" };
        let low = id.to_ascii_lowercase();
        let mut found = if low.contains(KINDS[0]) {
            self.cosmos(&id, step, span).await?
        } else if low.contains(KINDS[1]) {
            self.queues(&id, step, span).await?
        } else if low.contains(KINDS[2]) {
            self.hubs(&id, step, span).await?
        } else if low.contains(KINDS[3]) {
            self.gateway_of_apis(&id, step, span).await?
        } else if low.contains(KINDS[4]) {
            self.site(&id, hours).await?
        } else if super::cache::KINDS.iter().any(|kind| low.contains(kind)) {
            self.cache(&id, step, span).await?
        } else if super::links::KINDS.iter().any(|kind| low.contains(kind)) {
            self.link(&id, step, span).await?
        } else {
            self.refused_by(&id, hours, step, span).await?
        };
        found.lines.insert(0, format!("{} over the last {hours} hours", last_part(&id)));
        found.total = found.lines.len();
        Ok(found)
    }

    async fn cosmos(&self, id: &str, step: &str, span: (&str, &str)) -> Result<Found, String> {
        let each = "DatabaseName eq '*' and CollectionName eq '*'";
        let (refused, parts) = (format!("{each} and StatusCode eq '429'"), format!("{each} and PartitionKeyRangeId eq '*'"));
        let (all, refused, used, limits) = tokio::join!(
            self.split(id, "TotalRequests", "Count", step, span, each),
            self.split(id, "TotalRequests", "Count", step, span, &refused),
            self.split(id, "NormalizedRUConsumption", "Maximum", step, span, &parts),
            self.split(id, "ProvisionedThroughput", "Maximum", step, span, each)
        );
        let mut found = Found { lines: collection_lines(&all?, &refused?, &used.unwrap_or_default(), &limits.unwrap_or_default()), ..Found::default() };
        if found.lines.is_empty() {
            found.notes.push(String::from("no collection was asked anything in this period"));
        } else {
            found.notes.push(String::from("the client libraries repeat a request that was refused with 429, so a small share of them slows an application without an error. Which request costs most is only in the diagnostic logs of the account"));
        }
        Ok(found)
    }

    async fn queues(&self, id: &str, step: &str, span: (&str, &str)) -> Result<Found, String> {
        let each = "EntityName eq '*'";
        let (queues, topics) = (format!("{id}/queues?api-version=2021-11-01"), format!("{id}/topics?api-version=2021-11-01"));
        let ((queues, topics), (dead, waiting, came, done, slowed)) = tokio::join!(
            async { tokio::join!(self.pages(&queues), self.pages(&topics)) },
            async {
                tokio::join!(
                    self.split(id, "DeadletteredMessages", "Average", step, span, each),
                    self.split(id, "ActiveMessages", "Average", step, span, each),
                    self.split(id, "IncomingMessages", "Total", step, span, each),
                    self.split(id, "CompleteMessage", "Total", step, span, each),
                    self.split(id, "ThrottledRequests", "Total", step, span, each)
                )
            }
        );
        let (queues, topics, mut found) = (queues?, topics.unwrap_or_default(), Found::default());
        if [&dead, &waiting, &came, &done].iter().any(|one| one.is_err()) {
            found.notes.push(String::from("not every metric could be read, so a time without a word is not known"));
        }
        let (dead, waiting, came, done) = (dead.unwrap_or_default(), waiting.unwrap_or_default(), came.unwrap_or_default(), done.unwrap_or_default());
        let failed = |own: &Value| (own["countDetails"]["deadLetterMessageCount"].as_i64().unwrap_or(0), own["countDetails"]["activeMessageCount"].as_i64().unwrap_or(0));
        let mut lines: Vec<((i64, i64), String)> = queues.iter().map(|one| {
            let (name, own) = (text(one, "name"), &one["properties"]);
            (failed(own), format!("queue {name}: {}; {}", counts(own), entity_line(name, &dead, &waiting, &came, &done)))
        }).collect();
        let lists = futures_util::future::join_all(topics.iter().take(MOST_TOPICS).map(|topic| {
            let path = format!("{id}/topics/{}/subscriptions?api-version=2021-11-01", text(topic, "name"));
            async move { self.pages(&path).await }
        })).await;
        for (topic, list) in topics.iter().zip(lists) {
            let name = text(topic, "name");
            match list {
                Ok(list) if list.is_empty() => lines.push(((1, 0), format!("topic {name}: NO SUBSCRIPTION, so every message that is sent to it is lost"))),
                Ok(list) => {
                    let line = entity_line(name, &dead, &waiting, &came, &done);
                    lines.extend(list.iter().map(|one| (failed(&one["properties"]), format!("topic {name}, subscription {}: {}; whole topic: {line}", text(one, "name"), counts(&one["properties"])))));
                }
                Err(why) => found.notes.push(format!("the subscriptions of topic {name} were not read: {}", plain_error(&why, "").chars().take(120).collect::<String>())),
            }
        }
        if topics.len() > MOST_TOPICS {
            found.notes.push(format!("only {MOST_TOPICS} of {} topics were read", topics.len()));
        }
        lines.sort_by_key(|(n, _)| std::cmp::Reverse(*n));
        if lines.len() > SHOWN {
            found.notes.push(format!("{} more queues and subscriptions with fewer failed messages are not shown", lines.len() - SHOWN));
        }
        found.lines.extend(lines.into_iter().take(SHOWN).map(|(_, line)| line));
        found.lines.extend(slowed.unwrap_or_default().iter().filter(|part| sum(part) > 0.0).map(|part| format!("slowed down (throttled) requests of {}: {}", dim(part, "entityname"), round(sum(part)))));
        if found.lines.is_empty() {
            found.notes.push(String::from("this namespace has no queue and no topic"));
        } else {
            found.notes.push(String::from("the reason of a failed message stands in the message itself, in DeadLetterReason, which FDAI does not read"));
        }
        Ok(found)
    }

    async fn hubs(&self, id: &str, step: &str, span: (&str, &str)) -> Result<Found, String> {
        let each = "EntityName eq '*'";
        let list = format!("{id}/eventhubs?api-version=2024-01-01");
        let (list, came, read, slowed, full, capture) = tokio::join!(
            self.pages(&list),
            self.split(id, "IncomingMessages", "Total", step, span, each),
            self.split(id, "OutgoingMessages", "Total", step, span, each),
            self.split(id, "ThrottledRequests", "Total", step, span, each),
            self.split(id, "QuotaExceededErrors", "Total", step, span, each),
            self.split(id, "CaptureBacklog", "Average", step, span, each)
        );
        let (list, came, read, mut found) = (list?, came?, read?, Found::default());
        let groups = futures_util::future::join_all(list.iter().take(MOST_TOPICS).map(|hub| {
            let path = format!("{id}/eventhubs/{}/consumergroups?api-version=2024-01-01", text(hub, "name"));
            async move { self.pages(&path).await.map(|rows| rows.iter().map(|row| text(row, "name").to_string()).collect::<Vec<_>>()).unwrap_or_default() }
        })).await;
        let of = |parts: &[Part], name: &str| parts.iter().position(|part| dim(part, "entityname").eq_ignore_ascii_case(name));
        for (at, hub) in list.iter().enumerate().take(SHOWN) {
            let (name, own) = (text(hub, "name"), &hub["properties"]);
            let total = |parts: &[Part]| of(parts, name).map_or(0.0, |at| sum(&parts[at]));
            let (n, out) = (total(&came), total(&read));
            let last = |parts: &[Part]| of(parts, name).and_then(|at| parts[at].points.iter().rev().find(|p| p.1 > 0.0)).map_or_else(|| String::from("never in this period"), |p| format!("at {}", in_korea(&p.0)));
            let verdict = if n > 0.0 && out < n { "FEWER READ THAN CAME IN, so at least one reader falls behind or stopped" } else if n > 0.0 { "as many or more were read than came in" } else { "nothing came in" };
            let known = groups.get(at).filter(|names| !names.is_empty()).map_or_else(|| String::from("?"), |names| names.join(", "));
            found.lines.push(format!("event hub {name}: came in {}, read {}: {verdict}; last one came {}, last read {} (Korean time); {} partitions, kept for {} hours, consumer groups: {known}",
                round(n), round(out), last(&came), last(&read), own["partitionCount"], own["retentionDescription"]["retentionTimeInHours"].as_i64().or_else(|| own["messageRetentionInDays"].as_i64().map(|days| days * 24)).unwrap_or(0)));
        }
        for (parts, what) in [(slowed, "slowed down (throttled) requests"), (full, "requests refused because a quota was reached"), (capture, "events that wait for the capture")] {
            found.lines.extend(parts.unwrap_or_default().iter().filter(|part| sum(part) > 0.0).map(|part| format!("{what} of {}: {}, first at {} (Korean time)", dim(part, "entityname"), round(if what.contains("wait") { highest(part) } else { sum(part) }), first_at(part).unwrap_or_default())));
        }
        found.notes.push(String::from("Azure does not measure how far each consumer group is behind. Every group reads all events, so with several groups even more reads than events can hide one that stopped"));
        Ok(found)
    }

    async fn gateway_of_apis(&self, id: &str, step: &str, span: (&str, &str)) -> Result<Found, String> {
        let sides = "ApiId eq '*' and GatewayResponseCode eq '*' and BackendResponseCode eq '*' and LastErrorReason eq '*'";
        let (parts, whole, back) = tokio::join!(
            self.split(id, "Requests", "Total", step, span, sides),
            self.split(id, "Duration", "Average", step, span, "ApiId eq '*'"),
            self.split(id, "BackendDuration", "Average", step, span, "ApiId eq '*'")
        );
        let (parts, back) = (parts?, back.unwrap_or_default());
        let mut found = Found { lines: api_lines(&parts), ..Found::default() };
        // An interval without a request counts as zero, which would hide a slow one.
        let mean = |part: &Part| match part.points.iter().filter(|p| p.1 > 0.0).count() { 0 => 0.0, n => sum(part) / n as f64 };
        for part in whole.unwrap_or_default().iter().filter(|part| sum(part) > 0.0).take(SHOWN) {
            let behind = back.iter().find(|one| api_of(one) == api_of(part)).map_or(0.0, mean);
            found.lines.push(format!("API {} took {} ms in the mean interval, {} ms of it in the backend", api_of(part), round(mean(part)), round(behind)));
        }
        if found.lines.is_empty() {
            found.notes.push(String::from("no request in this period"));
        }
        Ok(found)
    }

    async fn site(&self, id: &str, hours: i64) -> Result<Found, String> {
        let own = self.rows_by_id(&[id.to_string()], "what = tolower(kind), tags, state = tostring(properties.state)").await?;
        let Some(own) = own.first() else { return Err(String::from("this application was not found")) };
        let mut found = Found { lines: vec![format!("state: {}", text(own, "state"))], ..Found::default() };
        let (runs, slots) = tokio::join!(
            async { if text(own, "what").contains("functionapp") { Some(self.functions(id, own, hours).await) } else { None } },
            self.slots(id)
        );
        for part in [runs, Some(slots)].into_iter().flatten() {
            found.lines.extend(part.lines);
            found.notes.extend(part.notes);
        }
        Ok(found)
    }

    /// Runs and failures for each function. Azure counts them only together, so they come from its telemetry.
    async fn functions(&self, id: &str, own: &Value, hours: i64) -> Found {
        let mut found = Found::default();
        let tags = own["tags"].as_object();
        let component = tags.into_iter().flatten().find(|(key, _)| key.eq_ignore_ascii_case("hidden-link: /app-insights-resource-id")).and_then(|(_, id)| id.as_str()).map(String::from);
        let component = match component {
            Some(id) => Some(id),
            None => self.fixed(&format!("resources | where type =~ 'microsoft.insights/components' and name =~ '{}' | project id", last_part(id).replace('\'', ""))).await.ok().and_then(|rows| Some(rows.first()?["id"].as_str()?.to_string())),
        };
        let list = format!("{id}/functions?api-version=2023-12-01");
        let ask = |query: &str| json!({"target": component.clone().unwrap_or_default(), "query": query, "hours": hours});
        let role = last_part(id).replace('\'', "").to_ascii_lowercase();
        let (runs, errors) = (
            ask(&format!("requests | where tolower(cloud_RoleName) == '{role}' | summarize Runs=sum(itemCount), Failed=sumif(itemCount, success == false), FirstFailure=minif(timestamp, success == false), LastFailure=maxif(timestamp, success == false), LastRun=max(timestamp) by Function=operation_Name | order by Failed desc")),
            ask(&format!("exceptions | where tolower(cloud_RoleName) == '{role}' | summarize Times=sum(itemCount), Since=min(timestamp), Until=max(timestamp), Message=take_any(substring(iff(isempty(innermostMessage), outerMessage, innermostMessage), 0, 300)) by Function=operation_Name, Error=type, Place=tostring(substring(innermostMessage, 0, 60)) | project-away Place | order by Times desc")),
        );
        let (list, answers) = tokio::join!(self.pages(&list), async {
            if component.is_none() { None } else { Some(tokio::join!(self.free_query(&runs), self.free_query(&errors))) }
        });
        match list {
            Ok(list) => found.lines.extend(list.iter().take(SHOWN).map(|one| {
                let own = &one["properties"];
                let trigger = own["config"]["bindings"].as_array().into_iter().flatten().filter_map(|one| one["type"].as_str()).find(|kind| kind.to_ascii_lowercase().ends_with("trigger")).unwrap_or("unknown trigger");
                format!("function {}: {trigger}{}", last_part(text(one, "name")), if own["isDisabled"] == true { ", SWITCHED OFF" } else { "" })
            })),
            Err(why) => found.notes.push(format!("the list of functions was not read: {}", plain_error(&why, "").chars().take(160).collect::<String>())),
        }
        match answers {
            None => found.notes.push(String::from("no Application Insights with this name or link was found, so which function failed is not known")),
            Some((runs, errors)) => for (what, answer) in [("runs and failures by function", runs), ("errors by function", errors)] {
                match answer {
                    Ok(answer) => {
                        let rows: Vec<String> = answer.lines.into_iter().skip(1).collect();
                        found.lines.push(format!("{what}{}", if rows.is_empty() { ": none in this period" } else { " (times are UTC):" }));
                        found.lines.extend(rows);
                        found.notes.extend(answer.notes);
                    }
                    Err(why) => found.notes.push(format!("{what} were not read: {}", plain_error(&why, "").chars().take(160).collect::<String>())),
                }
            },
        }
        found
    }

    async fn slots(&self, id: &str) -> Found {
        let mut found = Found::default();
        let list = match self.pages(&format!("{id}/slots?api-version=2023-12-01")).await {
            Ok(list) => list,
            Err(why) => {
                found.notes.push(format!("the slots were not read: {}", plain_error(&why, "").chars().take(160).collect::<String>()));
                return found;
            }
        };
        if list.is_empty() {
            return found;
        }
        let (live, kept) = (format!("{id}/config/web?api-version=2023-12-01"), format!("{id}/config/slotConfigNames?api-version=2023-12-01"));
        let (live, kept) = tokio::join!(self.get(&live), self.get(&kept));
        for slot in list.iter().take(MOST_SLOTS) {
            let name = last_part(text(slot, "name")).to_string();
            let (path, action) = (format!("{id}/slots/{name}/config/web?api-version=2023-12-01"), format!("{}{id}/slotsdiffs?api-version=2023-12-01", self.base));
            let (other, settings) = tokio::join!(
                self.get(&path),
                send_arm_json(Method::POST, &action, self.token, Some(json!({"targetSlot": name, "preserveVnet": true})))
            );
            found.lines.push(format!("slot {name}: {}, compared with production", text(&slot["properties"], "state")));
            match (&live, other) {
                (Ok(live), Ok(other)) => {
                    let lines = setting_lines(&name, &live["properties"], &other["properties"]);
                    found.lines.extend(if lines.is_empty() { vec![String::from("the settings of the platform are the same")] } else { lines });
                }
                _ => found.notes.push(format!("the settings of slot {name} were not read")),
            }
            match settings {
                Ok(answer) => {
                    let lines = difference_lines(&name, answer["value"].as_array().map_or(&[][..], Vec::as_slice));
                    found.lines.extend(if lines.is_empty() { vec![String::from("the application settings are the same")] } else { lines });
                }
                Err(why) if why.contains("AuthorizationFailed") => found.notes.push(String::from("which application settings differ needs the role Website Contributor, which FDAI does not hold because it could also change the application and read its secrets")),
                Err(why) => found.notes.push(format!("which application settings differ was not read: {}", plain_error(&why, "").chars().take(160).collect::<String>())),
            }
        }
        if let Ok(kept) = kept {
            let names = [strings(&kept["properties"], "appSettingNames"), strings(&kept["properties"], "connectionStringNames")].concat();
            found.lines.push(format!("settings that stay in their slot after a swap: {}", if names.is_empty() { String::from("none") } else { names.join(", ") }));
        }
        if list.len() > MOST_SLOTS {
            found.notes.push(format!("only {MOST_SLOTS} of {} slots were compared", list.len()));
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(of: &[(&str, &str)], points: &[f64]) -> Part {
        Part {
            of: of.iter().map(|(key, value)| ((*key).to_string(), (*value).to_string())).collect(),
            points: points.iter().enumerate().map(|(at, value)| (format!("2026-12-28T01:{:02}", at * 5), *value)).collect(),
        }
    }

    #[test]
    fn one_busy_partition_is_told_from_a_full_collection() {
        let of = [("databasename", "shop"), ("collectionname", "orders")];
        let range = |id: &'static str, most: f64| part(&[of[0], of[1], ("partitionkeyrangeid", id)], &[1.0, most]);
        let (all, refused, limit) = ([part(&of, &[100.0, 100.0])], [part(&of, &[0.0, 50.0])], [part(&of, &[400.0])]);
        let hot = collection_lines(&all, &refused, &[range("0", 100.0), range("1", 12.0), range("2", 9.0)], &limit);
        assert!(hot[0].starts_with("collection shop/orders: 50 of 200 requests refused with 429 (25.0 %), first at 12-28 10:05") && hot[0].contains("400 RU/s; ONE PARTITION CARRIES THE LOAD: range 0 reached 100 %"), "{hot:?}");
        let full = collection_lines(&all, &refused, &[range("0", 100.0), range("1", 96.0)], &limit);
        assert!(full[0].contains("all 2 partitions are busy"), "{full:?}");
        assert!(collection_lines(&all, &refused, &[range("0", 100.0)], &[])[0].contains("its only partition reached 100 %"));
        assert!(collection_lines(&all, &[], &[], &[])[0].contains("0 of 200 requests refused with 429 (0.0 %); throughput shared"));
    }

    #[test]
    fn a_growing_count_says_since_when() {
        let points = part(&[], &[2.0, 0.0, 0.0, 3.0, 9.0]).points;
        assert_eq!(growing_since(&points), Some((0.0, String::from("12-28 10:15"))));
        assert_eq!(growing_since(&part(&[], &[4.0, 4.0]).points), None, "a count that stands still does not grow");
        assert_eq!(growing_since(&[]), None);
    }

    #[test]
    fn a_queue_says_what_failed_and_when_it_gives_up() {
        let own = json!({"countDetails": {"deadLetterMessageCount": 7, "activeMessageCount": 2}, "maxDeliveryCount": 10, "lockDuration": "PT1M30S", "status": "ReceiveDisabled", "defaultMessageTimeToLive": "P14D", "deadLetteringOnMessageExpiration": true});
        assert_eq!(counts(&own), "7 failed messages (dead-letter) and 2 waiting now, STATE ReceiveDisabled; a message fails after 10 deliveries, one delivery may take 1 minutes 30 seconds, and when it is older than 14 days");
        assert_eq!(plain_time("P10675199DT2H48M5.4775807S"), "any time");
        let named = [("entityname", "orders")];
        let line = entity_line("Orders", &[part(&named, &[0.0, 7.0])], &[], &[part(&named, &[5.0, 5.0])], &[]);
        assert_eq!(line, "came in 10, finished 0; failed messages grow since 12-28 10:05 (Korean time), from 0");
    }

    #[test]
    fn the_side_that_failed_is_named() {
        assert_eq!(side_of("None", "503"), "THE BACKEND answered with the error");
        assert_eq!(side_of("BackendConnectionFailure", ""), "BACKEND NOT REACHED by the gateway");
        assert_eq!(side_of("SubscriptionKeyNotFound", ""), "A POLICY of the gateway refused it");
        assert_eq!(side_of("ClientConnectionFailure", "200"), "THE CALLER went away");
        let request = |code: &str, back: &str, reason: &str| part(&[("apiid", "shop"), ("gatewayresponsecode", code), ("backendresponsecode", back), ("lasterrorreason", reason)], &[0.0, 4.0]);
        let lines = api_lines(&[request("200", "200", "None"), request("503", "503", "None"), request("500", "", "BackendConnectionFailure")]);
        assert_eq!(lines[0], "API shop: 8 of 12 requests failed (66.7 %)");
        assert!(lines.iter().any(|line| line.contains("4 times since 12-28 10:05 (Korean time): THE BACKEND answered with the error: answered 503, backend 503")), "{lines:?}");
    }

    #[test]
    fn the_value_of_an_application_setting_is_never_told() {
        let row = |name: &str, here: &str, there: &str| json!({"properties": {"settingType": "AppSetting", "settingName": name, "valueInCurrentSlot": here, "valueInTargetSlot": there}});
        let lines = difference_lines("staging", &[row("MODE", "value-a", "value-b"), row("KEY", "value-c", "Not set")]);
        assert_eq!(lines, ["application settings and connection strings, another value on each side: MODE", "application settings and connection strings, only in production: KEY"]);
        let lines = setting_lines("staging", &json!({"alwaysOn": true, "appCommandLine": "run --key x", "http20Enabled": false, "appSettings": null}), &json!({"alwaysOn": false, "appCommandLine": "run", "http20Enabled": false}));
        assert_eq!(lines, ["setting alwaysOn: production true, staging false", "setting appCommandLine: production and staging differ"]);
    }
}
