// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Alerts before quotas, subnet addresses and outbound ports run out.
//!
//! Quotas of a region and addresses of a subnet are read every hour. A full one stops nothing that runs,
//! but nothing new starts, so adding instances, updates and a switch to another region fail. Outbound
//! (SNAT) ports and the limits of AI models are read every 15 minutes, because connections and requests fail
//! while they are used up.
//!
//! An alert begins at 85 percent and ends below 75 percent, so a value that moves around a limit does not
//! begin it again and again. Many quotas are requested exactly as large as needed, so a full quota is
//! never more than a medium alert.
//!
//! Not covered: subnets that Azure services manage without counting addresses, such as those of
//! Container Apps and gateways, and App Service apps below the Standard tier.

mod apps;
mod models;

use crate::observation_campaign_collectors::{arm_get_paginated_values_bounded, arm_request_json, ARM_BASE_URL, CAMPAIGN_PROBE_CONCURRENCY};
use crate::observation_campaign_expiry::{graph, in_scope, scope_of, short_digest, text};
use crate::operational_alert_dispatcher::{alert_id, AlertSeverity, OperationalAlertEvent};
use crate::standing_alerts::{keep_standing_alerts, Sent, Standing};
use fdai_http_runtime::hyper::Method;
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgWireClient};
use fdai_http_runtime::serde_json::Value;
use futures_util::{stream, StreamExt};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicI64, Ordering};

pub(crate) const ALERT_KIND: &str = "capacity_running_out";
const ALERT_SOURCE: &str = "observation_campaign_capacity";
const QUOTAS_EVERY: i64 = 3600;
const PORTS_EVERY: i64 = 900;
/// Percent at which an alert begins, and below which it ends.
const BEGIN: f64 = 85.0;
const END: f64 = 75.0;
/// Percent at which it gets more severe, and below which it is less severe again.
const URGENT: f64 = 95.0;
const URGENT_END: f64 = 90.0;
/// Failed outbound connections in an hour. A few fail on every busy network.
const FAILED_BEGIN: f64 = 50.0;
const FAILED_END: f64 = 10.0;
/// Refused requests to a model in an hour, and their percent of all. Clients repeat a few of them.
const REFUSED_BEGIN: (f64, f64) = (20.0, 1.0);
const REFUSED_END: (f64, f64) = (5.0, 0.5);
/// Percent of refused requests at which the work of an app stops, not only waits.
const REFUSED_URGENT: f64 = 10.0;
const REFUSED_URGENT_END: f64 = 5.0;
/// Some quotas allow one or two of something, and using them is normal.
const SMALLEST_QUOTA: f64 = 5.0;
/// A smaller subnet is made for a fixed number of things.
const SMALLEST_SUBNET: f64 = 8.0;
/// With this many free addresses a subnet is not close to its end, whatever the share.
const PLENTY_FREE: f64 = 256.0;
const MAX_REGIONS: usize = 20;

const PLACES_QUERY: &str = "resources \
    | where type startswith 'microsoft.compute/' or type startswith 'microsoft.network/' or type =~ 'microsoft.storage/storageaccounts' \
    | where location !in~ ('global', '') | summarize by location = tolower(location) | order by location asc";
const NETWORKS_QUERY: &str =
    "resources | where type =~ 'microsoft.network/virtualnetworks' | project id, type, resourceGroup";
const OUTBOUND_QUERY: &str = "resources \
    | where type in~ ('microsoft.network/natgateways', 'microsoft.network/azurefirewalls') \
        or (type =~ 'microsoft.network/loadbalancers' and sku.name =~ 'Standard') \
    | project id, type, resourceGroup";
/// The provider and the API version of the lists of quotas.
const QUOTAS: [(&str, &str); 3] =
    [("Microsoft.Compute", "2024-07-01"), ("Microsoft.Network", "2024-05-01"), ("Microsoft.Storage", "2023-05-01")];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Measure {
    Share { used: f64, limit: f64 },
    Percent(f64),
    /// Outbound connections that failed in the last hour.
    Failed(f64),
    /// The most tokens or requests in a minute.
    Rate { used: f64, limit: f64, unit: &'static str },
    /// Requests to a model that were refused in the last hour, of all requests.
    Refused { count: f64, of: f64 },
}

/// One thing that can run out.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Use {
    /// The list that it was read from, which is also the resource of the alert.
    pub holder: String,
    pub what: &'static str,
    pub name: String,
    /// The region of a quota, the network of a subnet, the account of a model, or a resource group.
    pub place: String,
    pub measure: Measure,
}

/// What one subscription answered.
#[derive(Clone, Debug, Default)]
pub(crate) struct CapacityRead {
    pub subscription_id: String,
    pub uses: Vec<Use>,
    /// Lists that exist, and lists that were read. One that does not exist any more ends its alerts.
    pub known: BTreeSet<String>,
    pub read: BTreeSet<String>,
    /// The groups of lists whose names were read completely.
    pub complete: BTreeSet<&'static str>,
}

const QUOTA: &str = "quota";
const SUBNET: &str = "subnet";
const PORTS: &str = "ports";
const APPS: &str = "apps";
const APP: &str = "App Service";
const MODELS: &str = "models";
const MODEL: &str = "AI model";
/// The chat and the judgement of FDAI stop when this one refuses.
const OWN_MODEL: &str = "AI model of FDAI";

fn group_of(what: &str) -> &'static str {
    match what {
        QUOTA => QUOTA,
        SUBNET => SUBNET,
        APP => APPS,
        MODEL | OWN_MODEL => MODELS,
        _ => PORTS,
    }
}

fn evidence(scope: &str, group: &str, holder: &str) -> String {
    format!("{ALERT_KIND}:{scope}:{group}:{}", short_digest(&holder.to_ascii_lowercase()))
}

fn last_part(id: &str) -> &str {
    id.trim_end_matches('/').rsplit('/').next().unwrap_or_default()
}

fn after<'a>(id: &'a str, segment: &str) -> &'a str {
    let mut parts = id.split('/');
    parts.by_ref().find(|part| part.eq_ignore_ascii_case(segment));
    parts.next().unwrap_or_default()
}

/// The quotas or subnets of a list of usages. Azure answers `-1` for a subnet that it does not count.
fn usages(rows: &[Value], holder: &str, group: &'static str) -> Vec<Use> {
    let is_subnet = group == SUBNET;
    let number = |row: &Value, key: &str| row[key].as_f64().or_else(|| row[key].as_str()?.parse().ok());
    rows.iter().filter_map(|row| {
        let (used, limit) = (number(row, "currentValue")?, number(row, "limit")?);
        let smallest = if is_subnet { SMALLEST_SUBNET } else { SMALLEST_QUOTA };
        if used < 0.0 || limit < smallest || (is_subnet && limit - used >= PLENTY_FREE) {
            return None;
        }
        let (name, place) = if is_subnet {
            let id = row["id"].as_str()?;
            // Azure fills these itself.
            if last_part(id).to_ascii_lowercase().starts_with("azure") || last_part(id).eq_ignore_ascii_case("GatewaySubnet") {
                return None;
            }
            (last_part(id).to_string(), last_part(holder).to_string())
        } else {
            let name = row["name"]["localizedValue"].as_str().or_else(|| row["name"]["value"].as_str())?;
            (name.to_string(), last_part(holder).to_string())
        };
        Some(Use { holder: holder.to_string(), what: group, name, place, measure: Measure::Share { used, limit } })
    }).collect()
}

/// The values of one metric, by the dimensions of its series and the time.
fn points(answer: &Value, metric: &str, value: &str) -> BTreeMap<(String, String), f64> {
    let mut found = BTreeMap::new();
    let metrics = answer["value"].as_array().into_iter().flatten();
    for series in metrics.filter(|one| text(&one["name"], "value").eq_ignore_ascii_case(metric)).flat_map(|one| one["timeseries"].as_array().into_iter().flatten()) {
        let mut names: Vec<String> =
            series["metadatavalues"].as_array().into_iter().flatten().map(|one| format!("{}={}", text(&one["name"], "value").to_ascii_lowercase(), text(one, "value"))).collect();
        names.sort();
        for point in series["data"].as_array().into_iter().flatten() {
            if let Some(number) = point[value].as_f64() {
                found.insert((names.join(","), text(point, "timeStamp")), number);
            }
        }
    }
    found
}

/// The highest share of the ports that one instance used at a time.
fn port_share(answer: &Value) -> Option<Measure> {
    let allocated = points(answer, "AllocatedSnatPorts", "average");
    let shares = points(answer, "UsedSnatPorts", "average").into_iter().filter_map(|(at, used)| {
        let limit = *allocated.get(&at)?;
        (limit > 0.0).then_some((used, limit))
    });
    let (used, limit) = shares.max_by(|a, b| (a.0 / a.1).total_cmp(&(b.0 / b.1)))?;
    Some(Measure::Share { used, limit })
}

/// How severe it is. `before` is the severity of the alert that is still open.
fn severity(one: &Use, before: Option<&str>) -> Option<AlertSeverity> {
    let (percent, can_be_urgent) = match one.measure {
        Measure::Failed(count) => {
            let begin = if before.is_some() { FAILED_END } else { FAILED_BEGIN };
            return (count >= begin).then_some(AlertSeverity::High);
        }
        Measure::Refused { count, of } => {
            let percent = if of > 0.0 { count * 100.0 / of } else { 0.0 };
            let (least, share) = if before.is_some() { REFUSED_END } else { REFUSED_BEGIN };
            let urgent = if before == Some("high") { REFUSED_URGENT_END } else { REFUSED_URGENT };
            let is_urgent = one.what == OWN_MODEL || percent >= urgent;
            return (count >= least && percent >= share).then_some(if is_urgent { AlertSeverity::High } else { AlertSeverity::Medium });
        }
        // Near its limit a model still answers. Refused requests are told on their own.
        Measure::Rate { used, limit, .. } => (used * 100.0 / limit, one.what == OWN_MODEL),
        Measure::Percent(percent) => (percent, true),
        Measure::Share { used, limit } => (used * 100.0 / limit, one.what != QUOTA),
    };
    let urgent = if before == Some("high") { URGENT_END } else { URGENT };
    match percent {
        _ if can_be_urgent && percent >= urgent => Some(AlertSeverity::High),
        _ if percent >= if before.is_some() { END } else { BEGIN } => Some(AlertSeverity::Medium),
        _ => None,
    }
}

fn measured(measure: Measure) -> String {
    match measure {
        // Rounded down, so that 99.6 percent does not read as full.
        Measure::Share { used, limit } => format!("{} of {} used ({}%)", used.ceil(), limit.floor(), (used * 100.0 / limit).floor()),
        Measure::Percent(percent) => format!("{}% used", percent.floor()),
        Measure::Failed(count) => format!("{count} failed in an hour"),
        Measure::Rate { used, limit, unit } => format!("{} of {} {unit} a minute used ({}%)", used.ceil(), limit.floor(), (used * 100.0 / limit).floor()),
        Measure::Refused { count, of } => format!("{count} of {of} refused in an hour"),
    }
}

fn standing_of(scope: &str, one: &Use, severity: AlertSeverity, now_iso: &str) -> Standing {
    let Use { holder, what, name, place, .. } = one;
    let line = format!("{name} ({place}): {what}, {}", measured(one.measure));
    let (title, part) = match one.measure {
        Measure::Failed(_) => ("Outbound connections fail", "failed"),
        Measure::Refused { .. } => ("Requests are refused", "refused"),
        _ => ("Almost used up", "used"),
    };
    Standing {
        event: OperationalAlertEvent {
            source: String::from(ALERT_SOURCE),
            alert_kind: String::from(ALERT_KIND),
            severity,
            subscription_id: scope.to_string(),
            resource_id: crate::azure_inventory_observer::to_neutral_id(holder),
            title: format!("{title}: {name}"),
            summary: format!("{line}."),
            recommended_guard: Some(String::from("raise_the_limit_or_free_some")),
            evidence_digest: evidence(scope, group_of(what), holder),
            observed_at: now_iso.to_string(),
        },
        part: format!("{what}|{part}|{}", name.to_ascii_lowercase()),
        occurrence: None,
        reach: Vec::new(),
        group_title: "Quotas, addresses and outbound ports that run out",
        line,
    }
}

/// Whether an open alert is over when nothing reports it any more. What was not read proves nothing.
fn is_over(reads: &[CapacityRead], evidence_digest: &str) -> bool {
    let known = evidence_digest.split(['#', '@']).next().unwrap_or(evidence_digest);
    reads.iter().any(|read| {
        let scope = scope_of(&read.subscription_id);
        read.read.contains(known)
            || (!read.known.contains(known)
                && read.complete.iter().any(|group| known.starts_with(&format!("{ALERT_KIND}:{scope}:{group}:"))))
    })
}

/// The last hour of some metrics. `filter` splits or narrows them.
async fn metric(id: &str, names: &str, aggregation: &str, filter: &str, token: &str) -> Result<Value, String> {
    let filter = if filter.is_empty() { String::new() } else { format!("&top=200&$filter={}", filter.replace(' ', "%20").replace('\'', "%27")) };
    let url = format!(
        "{ARM_BASE_URL}{id}/providers/microsoft.insights/metrics?api-version=2023-10-01&timespan=PT1H&interval=PT5M&metricnames={names}&aggregation={aggregation}{filter}"
    );
    arm_request_json(Method::GET, &url, token, None).await
}

/// What leaves through one gateway, load balancer or firewall. Without traffic there are no values.
async fn outbound(id: &str, kind: &str, token: &str) -> Result<Vec<Use>, String> {
    let of = |what: &'static str, measure: Measure| Use {
        holder: id.to_string(),
        what,
        name: last_part(id).to_string(),
        place: after(id, "resourceGroups").to_string(),
        measure,
    };
    let failed = |answer: &Value, name: &str| Measure::Failed(points(answer, name, "total").into_values().fold(0.0, |all, one| all + one));
    match kind {
        "microsoft.network/natgateways" => {
            let answer = metric(id, "SNATConnectionCount", "Total", "ConnectionState eq 'Failed'", token).await?;
            Ok(vec![of("NAT gateway", failed(&answer, "SNATConnectionCount"))])
        }
        "microsoft.network/loadbalancers" => {
            let (connections, ports) = tokio::join!(
                metric(id, "SnatConnectionCount", "Total", "ConnectionState eq 'Failed'", token),
                metric(id, "UsedSnatPorts,AllocatedSnatPorts", "Average", "BackendIPAddress eq '*' and ProtocolType eq '*'", token),
            );
            let mut found = vec![of("load balancer", failed(&connections?, "SnatConnectionCount"))];
            found.extend(port_share(&ports?).map(|share| of("load balancer", share)));
            Ok(found)
        }
        _ => {
            let answer = metric(id, "SNATPortUtilization", "Average", "", token).await?;
            let highest = points(&answer, "SNATPortUtilization", "average").into_values().max_by(f64::total_cmp);
            Ok(highest.map(|percent| of("firewall", Measure::Percent(percent))).into_iter().collect())
        }
    }
}

/// One list of usages, or the outbound metrics of one resource.
struct Source {
    group: &'static str,
    holder: String,
    kind: String,
    url: String,
}

/// The accounts of AI models. The one that FDAI uses counts in every group, because FDAI stops without it.
fn accounts(rows: Vec<Value>, groups: &[String], own: Option<&str>) -> Vec<(Value, bool)> {
    let is_own = |row: &Value| own.is_some_and(|host| text(row, "host") == host);
    let (own, others): (Vec<Value>, Vec<Value>) = rows.into_iter().partition(is_own);
    own.into_iter().map(|row| (row, true)).chain(in_scope(others, groups).into_iter().map(|row| (row, false))).collect()
}

async fn read_subscription(subscription_id: &str, groups: &[String], what: &[&'static str], token: &str) -> Result<CapacityRead, String> {
    let (rows, _) = graph(subscription_id, "resources | project id | limit 1", token).await?;
    // Without permission Resource Graph answers with no rows and no error.
    if rows.is_empty() {
        return Err(String::from("nothing in this subscription can be read"));
    }
    let mut read = CapacityRead { subscription_id: subscription_id.to_string(), ..CapacityRead::default() };
    let mut sources = Vec::new();
    if what.contains(&QUOTA) {
        let (regions, is_complete) = graph(subscription_id, PLACES_QUERY, token).await?;
        if is_complete && regions.len() <= MAX_REGIONS {
            read.complete.insert(QUOTA);
        }
        for region in regions.iter().take(MAX_REGIONS).map(|row| text(row, "location")) {
            for (provider, version) in QUOTAS {
                let holder = format!("/subscriptions/{subscription_id}/providers/{provider}/locations/{region}");
                let url = format!("{ARM_BASE_URL}{holder}/usages?api-version={version}");
                sources.push(Source { group: QUOTA, holder, kind: String::new(), url });
            }
        }
    }
    for (group, query) in [(SUBNET, NETWORKS_QUERY), (PORTS, OUTBOUND_QUERY), (APPS, apps::QUERY)] {
        if !what.contains(&group) {
            continue;
        }
        let (rows, is_complete) = graph(subscription_id, query, token).await?;
        if is_complete {
            read.complete.insert(group);
        }
        for row in in_scope(rows, groups) {
            let holder = text(&row, "id");
            if holder.starts_with("/subscriptions/") {
                let url = format!("{ARM_BASE_URL}{holder}/usages?api-version=2024-05-01");
                sources.push(Source { group, holder, kind: text(&row, "type").to_ascii_lowercase(), url });
            }
        }
    }
    if what.contains(&MODELS) {
        let (rows, is_complete) = graph(subscription_id, models::QUERY, token).await?;
        if is_complete {
            read.complete.insert(MODELS);
        }
        for (row, is_own) in accounts(rows, groups, models::own_host().as_deref()) {
            let kind = String::from(if is_own { OWN_MODEL } else { MODEL });
            sources.push(Source { group: MODELS, holder: text(&row, "id"), kind, url: String::new() });
        }
    }
    let scope = scope_of(subscription_id);
    let mut waiting = Vec::new();
    for source in sources {
        read.known.insert(evidence(&scope, source.group, &source.holder));
        waiting.push(async move {
            let found = if source.group == PORTS {
                outbound(&source.holder, &source.kind, token).await
            } else if source.group == APPS {
                apps::read(&source.holder, token).await
            } else if source.group == MODELS {
                models::read(&source.holder, source.kind == OWN_MODEL, token).await
            } else {
                match arm_get_paginated_values_bounded(&source.url, token).await {
                    Ok((rows, false)) => Ok(usages(&rows, &source.holder, source.group)),
                    Ok((_, true)) => Err(String::from("the list was cut")),
                    Err(reason) => Err(reason),
                }
            };
            (source, found)
        });
    }
    let mut answers = stream::iter(waiting).buffer_unordered(CAMPAIGN_PROBE_CONCURRENCY);
    let mut unread = Vec::new();
    while let Some((source, found)) = answers.next().await {
        match found {
            Ok(found) => {
                read.read.insert(evidence(&scope, source.group, &source.holder));
                read.uses.extend(found);
            }
            Err(reason) => unread.push(reason),
        }
    }
    drop(answers);
    if let Some(reason) = unread.first() {
        eprintln!("[observation-campaign] source=capacity {} lists not read, the first because {reason}", unread.len());
    }
    Ok(read)
}

static NEXT_QUOTAS: AtomicI64 = AtomicI64::new(0);
static NEXT_PORTS: AtomicI64 = AtomicI64::new(0);

/// Reads what is due of the chosen subscriptions.
pub(crate) async fn read_when_due(
    subscriptions: &[String],
    groups: &BTreeMap<String, Vec<String>>,
    token: Option<&str>,
    now: i64,
) -> Vec<CapacityRead> {
    let Some(token) = token else { return Vec::new() };
    let mut due: Vec<&'static str> = Vec::new();
    for (next, every, lists) in [(&NEXT_QUOTAS, QUOTAS_EVERY, &[QUOTA, SUBNET][..]), (&NEXT_PORTS, PORTS_EVERY, &[PORTS, APPS, MODELS][..])] {
        if now >= next.load(Ordering::Relaxed) {
            next.store(now + every, Ordering::Relaxed);
            due.extend(lists);
        }
    }
    if due.is_empty() {
        return Vec::new();
    }
    let mut waiting = Vec::new();
    for id in subscriptions {
        let groups = groups.get(&id.to_ascii_lowercase()).map(Vec::as_slice).unwrap_or_default();
        waiting.push(read_subscription(id, groups, &due, token));
    }
    let answers: Vec<Result<CapacityRead, String>> = stream::iter(waiting).buffer_unordered(4).collect().await;
    answers.into_iter().filter_map(|answer| {
        answer.map_err(|reason| eprintln!("[observation-campaign] source=capacity subscription not read: {reason}")).ok()
    }).collect()
}

/// Lets the next cycle read again, because what was read could not be stored.
pub(crate) fn read_again() {
    NEXT_QUOTAS.store(0, Ordering::Relaxed);
    NEXT_PORTS.store(0, Ordering::Relaxed);
}

/// The severity of each alert that is open now.
async fn open_alerts(client: &mut PgWireClient) -> Result<BTreeMap<String, String>, String> {
    let sql = format!(
        "SELECT value->>'alert_id', value->>'severity' FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' \
           AND value->>'surface' = {} AND value->>'category' = '{ALERT_KIND}' AND COALESCE(value->>'state', 'open') <> 'resolved'",
        pg_quote_literal(ALERT_SOURCE)
    );
    let rows = client.simple_query(&sql).await?.rows;
    Ok(rows.into_iter().filter_map(|row| {
        let mut cells = row.into_iter();
        Some((cells.next()??, cells.next()??))
    }).collect())
}

/// Raises and ends the alerts, and returns those that people get now.
pub(crate) async fn apply_capacity(client: &mut PgWireClient, reads: &[CapacityRead], now_iso: &str) -> Result<Vec<Sent>, String> {
    if reads.is_empty() {
        return Ok(Vec::new());
    }
    let open = open_alerts(client).await?;
    let mut standing = Vec::new();
    for read in reads {
        let scope = scope_of(&read.subscription_id);
        for one in &read.uses {
            let item = standing_of(&scope, one, AlertSeverity::Medium, now_iso);
            let before = open.get(&alert_id(&item.event, &item.part)).map(String::as_str);
            if let Some(severity) = severity(one, before) {
                standing.push(standing_of(&scope, one, severity, now_iso));
            }
        }
    }
    keep_standing_alerts(client, ALERT_SOURCE, &[ALERT_KIND], standing, |_, evidence| is_over(reads, evidence)).await
}

#[cfg(test)]
#[path = "observation_campaign_capacity_tests.rs"]
mod tests;
