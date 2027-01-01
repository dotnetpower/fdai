// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Looks into the live Azure for one question of an operator: `POST /internal/azure/read`.
//!
//! The model proposes the reads. Core checks each one again (`checked_read`), adds the observed scope and
//! reads with its own reader identity. Sums, averages, ranks and overlaps are computed here, never by the
//! model. Nothing here changes a resource. What was not read is said in a note.

use super::metric_series::{charts, seconds_of, Series};
use super::*;
use crate::denied_reads;
use fdai_domain_core::conversation_grounding::azure_reads::{checked_read, row_lines, ReadScope, MAX_READS};
use fdai_http_runtime::axum::{extract::State, http::HeaderMap, http::StatusCode, response::Response, Json};
use fdai_http_runtime::{format_utc_rfc3339, json_no_store};

mod actors;
mod app_checks;
mod backends;
mod boot;
pub(super) mod cluster;
mod free_query;
mod moments;
mod path;
mod refused;
mod service;

const DEADLINE: Duration = Duration::from_secs(22);
/// Characters of one result.
const MAX_CHARS: usize = 12_000;
const MAX_ROWS: usize = 300;
const MAX_ACTIVITY_PAGES: usize = 8;
const MAX_SERIES: usize = 8;
/// Resources of one type that one read of metrics takes, how many at a time, and how many it shows.
const MAX_OF_TYPE: usize = 240;
const METRICS_AT_ONCE: usize = 24;
const SHOWN_OF_TYPE: usize = 20;

#[derive(Debug, Default, Deserialize)]
#[serde(default, crate = "fdai_http_runtime::serde")]
pub(super) struct Asked {
    reads: Vec<Value>,
    /// Acts of the stored activity log whose person is asked for.
    who: Vec<actors::Act>,
    /// The only subscriptions and resource groups that these reads may use, when the operator chose them.
    subscriptions: Vec<String>,
    groups: Vec<String>,
}

/// The observed scope, cut to what the operator chose. A choice never adds a place.
fn within_choice(scope: Vec<ReadScope>, subscriptions: &[String], groups: &[String]) -> Vec<ReadScope> {
    let holds = |list: &[String], one: &str| list.iter().any(|own| own.eq_ignore_ascii_case(one));
    scope
        .into_iter()
        .filter(|place| subscriptions.is_empty() || holds(subscriptions, &place.subscription))
        .filter_map(|mut place| {
            if !groups.is_empty() {
                // An empty list of the scope stands for every group.
                let kept: Vec<String> = groups.iter().filter(|group| place.groups.is_empty() || holds(&place.groups, group)).cloned().collect();
                if kept.is_empty() {
                    return None;
                }
                place.groups = kept;
            }
            Some(place)
        })
        .collect()
}

/// The lines of one read, and what they leave out.
#[derive(Debug, Default)]
struct Found {
    lines: Vec<String>,
    total: usize,
    notes: Vec<String>,
    /// Measured values over time, and the steps of a connection, which only the drawing under the answer needs.
    series: Vec<Value>,
    way: Value,
    /// The same values as in the lines, for a program that compares them by itself.
    values: Vec<Value>,
}

impl Found {
    fn of_rows(rows: &[Value], total: usize) -> Self {
        let (lines, shown) = row_lines(rows, MAX_CHARS);
        let notes = if shown < total { vec![format!("only {shown} of {total} rows are shown, so narrow or count in the query")] } else { Vec::new() };
        Self { lines, total, notes, ..Self::default() }
    }
}

struct Reader<'a> {
    base: &'a str,
    token: &'a str,
    scope: &'a [ReadScope],
}

fn strings<'a>(read: &'a Value, key: &str) -> Vec<&'a str> {
    read[key].as_array().into_iter().flatten().filter_map(Value::as_str).collect()
}

/// `2026-12-28T01:00` as `12-28 10:00`. Every time that an operator sees is Korean time.
pub(super) fn in_korea(at: &str) -> String {
    let secs = fdai_domain_core::anti_hallucination::parse_rfc3339_epoch_secs(&format!("{at}:00Z"));
    let secs = secs.and_then(|secs| u64::try_from(secs + 9 * 3600).ok());
    secs.map_or_else(|| at.to_string(), |secs| format_utc_rfc3339(secs)[5..16].replace('T', " "))
}

/// Between two instants, both to the second.
fn period(hours: i64) -> (String, String) {
    let now = fdai_contracts::digest::now_unix_secs_i64().max(0).unsigned_abs();
    (format_utc_rfc3339(now.saturating_sub(hours.unsigned_abs() * 3600)), format_utc_rfc3339(now))
}

/// The first and the last second of the month before this instant.
fn last_month(now: u64) -> (String, String) {
    let start = |at: u64| {
        let day: u64 = format_utc_rfc3339(at).get(8..10).and_then(|day| day.parse().ok()).unwrap_or(1);
        at - at % 86_400 - (day - 1) * 86_400
    };
    let end = start(now) - 1;
    (format_utc_rfc3339(start(end)), format_utc_rfc3339(end))
}

/// A list of quotas in few lines, so that none is missing: what is in use one by one, the rest by its limit.
fn quota_lines(rows: &[Value]) -> Option<Vec<String>> {
    let mut used = Vec::new();
    let mut free: BTreeMap<i64, Vec<&str>> = BTreeMap::new();
    for row in rows {
        let (now, limit) = (row["currentValue"].as_i64()?, row["limit"].as_i64()?);
        let name = row["name"]["localizedValue"].as_str().or_else(|| row["name"]["value"].as_str())?;
        if now > 0 {
            used.push((now, format!("{name}: {now} of {limit} used, {} left", limit - now)));
        } else {
            free.entry(limit).or_default().push(name);
        }
    }
    used.sort_by_key(|(now, _)| std::cmp::Reverse(*now));
    let rest = free.into_iter().rev().map(|(limit, names)| {
        let left = if limit > 0 { format!("nothing used, all {limit} left") } else { "limit 0, none can be created".into() };
        format!("{left}: {}", names.join(", "))
    });
    Some(used.into_iter().map(|(_, line)| line).chain(rest).collect())
}

/// The versions of Kubernetes that a region offers, one line each, without the long lists of upgrades.
fn version_lines(answer: &Value) -> Option<Vec<String>> {
    let number = |text: &str| text.split('.').map(|part| part.parse().unwrap_or(0)).collect::<Vec<u32>>();
    let mut rows: Vec<(&str, String)> = Vec::new();
    for row in answer["values"].as_array()? {
        let version = row["version"].as_str()?;
        let mut patches: Vec<&String> = row["patchVersions"].as_object()?.keys().collect();
        patches.sort_by_key(|patch| std::cmp::Reverse(number(patch)));
        let plans: Vec<&str> = row["capabilities"]["supportPlan"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let kind = if row["isPreview"] == true { ", preview" } else if row["isDefault"] == true { ", default for new clusters" } else { "" };
        rows.push((version, format!("{version} | support plans {}{kind} | patches, newest first: {}", plans.join(" and "), patches.into_iter().map(String::as_str).collect::<Vec<_>>().join(", "))));
    }
    rows.sort_by_key(|(version, _)| std::cmp::Reverse(number(version)));
    (!rows.is_empty()).then(|| rows.into_iter().map(|(_, line)| line).collect())
}

fn in_url(raw: &str) -> String {
    raw.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.~/:(),$".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

pub(super) fn round(value: f64) -> f64 {
    let digits = if value.abs() >= 100.0 { 10.0 } else { 1000.0 };
    (value * digits).round() / digits
}

fn last_part(id: &str) -> &str {
    id.trim_end_matches('/').rsplit('/').next().unwrap_or("")
}

impl Reader<'_> {
    async fn get(&self, path: &str) -> Result<Value, String> {
        let answer = send_arm_json(Method::GET, &format!("{}{path}", self.base), self.token, None).await?;
        Ok(super::hidden_values::without_secrets(&answer))
    }

    async fn graph(&self, query: &str) -> Result<(Vec<Value>, usize), String> {
        let subscriptions: Vec<&str> = self.scope.iter().map(|s| s.subscription.as_str()).collect();
        let body = json!({
            "subscriptions": subscriptions, "query": query,
            "options": {"resultFormat": "objectArray", "$top": MAX_ROWS},
        });
        let url = format!("{}/providers/Microsoft.ResourceGraph/resources?api-version=2022-10-01", self.base);
        let answer = send_arm_json(Method::POST, &url, self.token, Some(body)).await?;
        let rows = answer["data"].as_array().ok_or("the answer has no rows")?;
        let rows: Vec<Value> = rows.iter().map(super::hidden_values::without_secrets).collect();
        let total = answer["totalRecords"].as_u64().and_then(|n| usize::try_from(n).ok()).unwrap_or(rows.len());
        Ok((rows, total))
    }

    async fn arm(&self, path: &str) -> Result<Found, String> {
        let answer = self.get(path).await?;
        let Some(rows) = answer["value"].as_array() else {
            if let Some(lines) = version_lines(&answer) {
                let note = "all versions of this region are listed. A version that is missing is no longer offered. One that has only AKSLongTermSupport is out of the standard support. Azure gives no end date here";
                return Ok(Found { total: lines.len(), lines, notes: vec![String::from(note)], ..Found::default() });
            }
            return Ok(Found::of_rows(std::slice::from_ref(&answer), 1));
        };
        if let Some(lines) = quota_lines(rows).filter(|lines| !lines.is_empty()) {
            return Ok(Found { lines, total: rows.len(), notes: vec![String::from("all quotas of this region are listed")], ..Found::default() });
        }
        // `value` of a certificate or a secret is no list, so a list is always a list of rows.
        let mut found = Found::of_rows(&newest_first(rows), rows.len());
        if answer["nextLink"].as_str().is_some_and(|next| !next.is_empty()) {
            found.notes.push(String::from("there are more pages that were not read"));
        }
        Ok(found)
    }

    /// Where the resources of these names are.
    async fn places(&self, names: &[&str]) -> Vec<String> {
        let plain = |name: &&&str| !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || "-_.()".contains(c));
        let names: Vec<String> = names.iter().filter(plain).map(|name| format!("'{name}'")).collect();
        if names.is_empty() {
            return Vec::new();
        }
        let rows = self.fixed(&format!("resources | where name in~ ({}) | project id | order by id asc", names.join(", "))).await.unwrap_or_default();
        rows.iter().filter_map(|row| row["id"].as_str()).map(String::from).collect()
    }

    /// The ids that exist. A model knows a name from the question and guesses the rest of an id.
    async fn real_ids(&self, asked: &[&str]) -> Vec<String> {
        let known = self.places(&asked.iter().map(|id| last_part(id)).collect::<Vec<_>>()).await;
        let mut ids = Vec::new();
        for id in asked {
            let same: Vec<&String> = known.iter().filter(|k| last_part(k).eq_ignore_ascii_case(last_part(id))).collect();
            if same.iter().any(|k| k.eq_ignore_ascii_case(id)) || (same.is_empty() && id.starts_with('/')) {
                ids.push(id.to_string());
            } else {
                ids.extend(same.into_iter().cloned());
            }
        }
        ids.dedup();
        ids
    }

    /// A failure in words that help to correct the read.
    async fn helped(&self, read: &Value, why: String) -> String {
        let asked = read["query"].as_str().unwrap_or("");
        let mut said = plain_error(&why, asked);
        let path = [&read["path"], &read["resource"], &read["target"]].into_iter().find_map(Value::as_str).unwrap_or("");
        if why.contains("NotFound") && !path.is_empty() {
            let parts: Vec<&str> = path.split('?').next().unwrap_or("").split('/').collect();
            let name = parts.iter().rposition(|part| part.eq_ignore_ascii_case("providers")).and_then(|at| parts.get(at + 3)).unwrap_or(&"");
            match self.places(&[name]).await.as_slice() {
                [] => said.push_str(". No observed resource has this name"),
                real => said.push_str(&format!(". This name is at {}", real.iter().take(3).cloned().collect::<Vec<_>>().join(" and "))),
            }
        }
        said
    }

    async fn metrics(&self, read: &Value) -> Result<Found, String> {
        let (from, to) = period(read["hours"].as_i64().unwrap_or(24));
        let kind = read["aggregation"].as_str().unwrap_or("Average");
        let step = read["interval"].as_str().unwrap_or("PT1H");
        let query = format!(
            "api-version=2023-10-01&metricnames={}&aggregation={kind}&interval={}&timespan={}/{}",
            in_url(&strings(read, "metrics").join(",")),
            step,
            in_url(&from),
            in_url(&to)
        );
        let every = read["type"].as_str().unwrap_or("");
        let mut resources = if every.is_empty() {
            self.real_ids(&strings(read, "resources")).await
        } else {
            let rows = self.fixed(&format!("resources | where type =~ '{every}' | project id | order by id asc")).await?;
            rows.iter().filter_map(|row| row["id"].as_str().map(String::from)).collect()
        };
        let mut found = Found::default();
        if !every.is_empty() {
            if resources.is_empty() {
                return Err(format!("no observed resource has the type {every}"));
            }
            if resources.len() > MAX_OF_TYPE {
                found.notes.push(format!("only {MAX_OF_TYPE} of {} resources of this type were read", resources.len()));
                resources.truncate(MAX_OF_TYPE);
            }
        }
        // Two applications can have the same name.
        let label = |id: &str| {
            let same = resources.iter().filter(|other| last_part(other).eq_ignore_ascii_case(last_part(id))).count();
            if same > 1 { format!("{} (group {})", last_part(id), extract_resource_group_from_arm_id(id)) } else { last_part(id).to_string() }
        };
        let mut answers: Vec<Result<Value, String>> = Vec::with_capacity(resources.len());
        for some in resources.chunks(METRICS_AT_ONCE) {
            let asked = some.iter().map(|id| {
                let path = format!("{id}/providers/Microsoft.Insights/metrics?{query}");
                async move { self.get(&path).await }
            });
            answers.extend(futures_util::future::join_all(asked).await);
        }
        let (mut series, mut unread) = (Vec::new(), Vec::new());
        for (id, answer) in resources.iter().zip(answers) {
            match answer {
                Ok(answer) => series.extend(answer["value"].as_array().into_iter().flatten().map(|metric| Series::of(&label(id), metric, kind, step))),
                Err(why) => unread.push(format!("{} was not read: {why}", label(id))),
            }
        }
        if unread.len() > 3 {
            let more = unread.len() - 3;
            unread.truncate(3);
            unread.push(format!("{more} more were not read"));
        }
        found.notes.extend(unread);
        if series.is_empty() && !found.notes.is_empty() {
            return Err(found.notes.join("; "));
        }
        // The highest first, and one metric after the other.
        series.sort_by(|a, b| a.metric.cmp(&b.metric).then(b.rank(kind).total_cmp(&a.rank(kind))));
        found.total = series.len();
        found.series = charts(&series, kind);
        if matches!(kind, "Maximum" | "Minimum") && step != "PT1M" {
            let exact = futures_util::future::join_all(series.iter().take(MAX_SERIES).map(|one| self.minute_of(one, kind))).await;
            series.iter_mut().zip(exact).for_each(|(one, at)| one.minute = at);
        }
        found.lines.push(format!("period {from} to {to}, {kind} of each {step}. A time is the START of its interval unless it says to the minute"));
        if !every.is_empty() {
            found.lines.extend(ranks_of_type(&series, kind, every, resources.len()));
            return Ok(found);
        }
        found.lines.extend(series.iter().enumerate().map(|(at, one)| one.line(kind, at < MAX_SERIES)));
        Ok(found)
    }

    /// The minute of the peak. A value per hour only says in which hour it was.
    async fn minute_of(&self, one: &Series, kind: &str) -> Option<String> {
        let (start, value) = one.peak(kind)?;
        let from = fdai_domain_core::anti_hallucination::parse_rfc3339_epoch_secs(&format!("{start}:00Z")).and_then(|at| u64::try_from(at).ok())?;
        let path = format!(
            "{}/providers/Microsoft.Insights/metrics?api-version=2023-10-01&metricnames={}&aggregation={kind}&interval=PT1M&timespan={}/{}",
            one.id, in_url(&one.metric), in_url(&format_utc_rfc3339(from)), in_url(&format_utc_rfc3339(from + seconds_of(&one.step)))
        );
        // Some metrics have no value per minute. Then the hour is all that is known.
        let near = Series::of("", &self.get(&path).await.ok()?["value"][0], kind, "PT1M");
        near.peak(kind).filter(|(_, found)| (found - value).abs() <= value.abs() * 0.001).map(|(at, _)| at.clone())
    }

    /// Who did what. The steps of one operation count as one, with its last result.
    async fn activity(&self, read: &Value) -> Result<Found, String> {
        let (from, to) = period(read["hours"].as_i64().unwrap_or(24));
        let text = |key: &str| read[key].as_str().unwrap_or("");
        let named = text("resource");
        let resource = if named.is_empty() || named.starts_with('/') { named.to_string() } else { the_one(named, self.real_ids(&[named]).await)? };
        let subscription = if resource.is_empty() { text("subscription").to_string() } else { extract_subscription_from_arm_id(&resource) };
        let mut filter = format!("eventTimestamp ge '{from}' and eventTimestamp le '{to}'");
        if !resource.is_empty() {
            filter.push_str(&format!(" and resourceUri eq '{}'", resource.replace('\'', "''")));
        } else if !text("group").is_empty() {
            filter.push_str(&format!(" and resourceGroupName eq '{}'", text("group")));
        }
        let places = self.scope.iter().filter(|s| subscription.is_empty() || s.subscription.eq_ignore_ascii_case(&subscription));
        let answers = futures_util::future::join_all(places.map(|place| self.events(place, &filter))).await;
        let (mut found, mut events) = (Found::default(), Vec::new());
        for answer in answers {
            let (read, note) = answer?;
            events.extend(read);
            found.notes.extend(note);
        }
        if events.is_empty() && !text("group").is_empty() {
            // A wrong name would look like a group in which nothing happened.
            let known = self.fixed(&format!("resourcecontainers | where type =~ 'microsoft.resources/subscriptions/resourcegroups' and name =~ '{}' | project name", text("group"))).await?;
            if known.is_empty() {
                return Err(format!("no observed resource group has the name {} now. Leave group out to read everything", text("group")));
            }
        }
        let groups = operations(&events, read["failed_only"] == true);
        if read["by"] == "caller" {
            let callers = callers(&groups);
            found.total = callers.len();
            found.lines = vec![format!("period {from} to {to}, {} callers. A caller who is not listed did nothing in the part that was read", callers.len())];
            found.lines.extend(callers);
            return Ok(found);
        }
        found.total = groups.len();
        found.lines = vec![format!("period {from} to {to}, {} kinds of operations", groups.len())];
        let off = still_off(&groups);
        if !off.is_empty() {
            // How much hangs on a machine decides which stop matters, and the log does not say it.
            let networks = self.networks(&[]).await.map(|found| found.lines).unwrap_or_default();
            found.lines.extend(needed_lines(&off, &networks));
        }
        found.lines.extend(activity_lines(&groups));
        Ok(found)
    }

    async fn events(&self, place: &ReadScope, filter: &str) -> Result<(Vec<Value>, Option<String>), String> {
        self.events_with(place, filter, "caller,operationName,status,subStatus,eventTimestamp,resourceId,resourceGroupName,correlationId,category,properties").await
    }

    async fn events_with(&self, place: &ReadScope, filter: &str, fields: &str) -> Result<(Vec<Value>, Option<String>), String> {
        let first = format!(
            "{}/subscriptions/{}/providers/Microsoft.Insights/eventtypes/management/values?api-version=2015-04-01&$filter={}&$select={fields}",
            self.base, place.subscription, in_url(filter)
        );
        let (mut events, mut url) = (Vec::new(), first);
        for _ in 0..MAX_ACTIVITY_PAGES {
            let answer = send_arm_json(Method::GET, &url, self.token, None).await?;
            let page = answer["value"].as_array().cloned().unwrap_or_default();
            let observed = |event: &Value| {
                let group = event["resourceGroupName"].as_str().unwrap_or("");
                place.groups.is_empty() || place.groups.iter().any(|g| g.eq_ignore_ascii_case(group))
            };
            events.extend(page.into_iter().filter(observed));
            match answer["nextLink"].as_str().filter(|next| !next.is_empty()) {
                None => return Ok((events, None)),
                Some(next) => url = validate_arm_next_link(next, false)?,
            }
        }
        // The newest come first, so what is missing is older than the last one.
        let oldest = events.last().and_then(|e| e["eventTimestamp"].as_str()).unwrap_or("").chars().take(19).collect::<String>();
        Ok((events, Some(format!("too many events in subscription {}: nothing before {oldest}Z was read", place.name))))
    }

    /// The last days beside as many days before them, or this month beside the same days of last month.
    /// The largest increase comes first.
    async fn cost_change(&self, read: &Value, by: &str) -> Result<Found, String> {
        let now = fdai_contracts::digest::now_unix_secs_i64().max(0).unsigned_abs();
        let days = read["days"].as_i64().unwrap_or(0).max(0).unsigned_abs();
        if days > 0 {
            return self.cost_change_of_days(read, by, days_and_before(now, days), days).await;
        }
        let [this, before, whole] = months(now);
        let frame = |(from, to): &(String, String)| json!({"timeframe": "Custom", "timePeriod": {"from": from, "to": to}});
        let (this_sums, before_sums, whole_sums) = tokio::join!(
            self.cost_sums(read, by, frame(&this)),
            self.cost_sums(read, by, frame(&before)),
            self.cost_sums(read, by, frame(&whole))
        );
        let (this_sums, before_sums, whole_sums) = (this_sums?, before_sums?, whole_sums?);
        comparable(&[&this_sums.1, &before_sums.1, &whole_sums.1])?;
        let lines = change_lines(&this_sums.0, &before_sums.0, Some(&whole_sums.0), ("this month", "same days of last month"));
        let head = format!("this month is {} to {}, compared with the same days {} to {}", this.0, this.1, before.0, before.1);
        Ok(Found {
            total: lines.len(),
            lines: std::iter::once(head).chain(lines).collect(),
            notes: vec![String::from("the newest one or two days of this month are not complete, so its sums are a little too low")],
            ..Found::default()
        })
    }

    async fn cost_change_of_days(&self, read: &Value, by: &str, [this, before]: [(String, String); 2], days: u64) -> Result<Found, String> {
        let frame = |(from, to): &(String, String)| json!({"timeframe": "Custom", "timePeriod": {"from": from, "to": to}});
        let (this_sums, before_sums) = tokio::join!(self.cost_sums(read, by, frame(&this)), self.cost_sums(read, by, frame(&before)));
        let (this_sums, before_sums) = (this_sums?, before_sums?);
        comparable(&[&this_sums.1, &before_sums.1])?;
        let lines = change_lines(&this_sums.0, &before_sums.0, None, ("these days", "the days before"));
        let head = format!("these {days} days are {} to {}, compared with the {days} days before, {} to {}", this.0, this.1, before.0, before.1);
        Ok(Found {
            total: lines.len(),
            lines: std::iter::once(head).chain(lines).collect(),
            notes: vec![String::from("today and yesterday are left out, because their costs are not complete yet")],
            ..Found::default()
        })
    }

    async fn cost(&self, read: &Value) -> Result<Found, String> {
        let by = read["by"].as_str().unwrap_or("ServiceName");
        if read["period"] == "change" {
            return self.cost_change(read, by).await;
        }
        let now = fdai_contracts::digest::now_unix_secs_i64().max(0).unsigned_abs();
        let days = read["days"].as_i64().unwrap_or(30);
        let asked = read["period"].as_str().unwrap_or("days");
        let ((from, to), head) = cost_period(asked, days, now);
        let frame = match asked {
            "this_month" => json!({"timeframe": "MonthToDate"}),
            // Azure refuses "TheLastMonth" for a subscription, so the days are given.
            _ => json!({"timeframe": "Custom", "timePeriod": {"from": from, "to": to}}),
        };
        let (sums, mut notes) = self.cost_sums(read, by, frame).await?;
        if asked != "last_month" {
            notes.push(String::from("the newest one or two days are not complete"));
        }
        Ok(Found { total: sums.len(), lines: std::iter::once(head).chain(cost_lines(&sums, by)).collect(), notes, ..Found::default() })
    }

    /// One answer of Cost Management. It refuses more than a few questions in a minute and its amounts
    /// change only every few hours, so a subscription is asked one question at a time and an answer is kept.
    async fn cost_answer(&self, url: String, body: Value) -> Result<Value, String> {
        if crate::denied_reads::person().is_some() {
            // Others must not see from the cache what only this person may read.
            return send_arm_json(Method::POST, &url, self.token, Some(body)).await;
        }
        static KEPT: std::sync::OnceLock<std::sync::Mutex<BTreeMap<String, CostAnswers>>> = std::sync::OnceLock::new();
        let of_url = KEPT.get_or_init(Default::default).lock().unwrap_or_else(std::sync::PoisonError::into_inner).entry(url.clone()).or_default().clone();
        let mut kept = of_url.lock().await;
        kept.retain(|_, (at, _)| at.elapsed() < COSTS_KEPT_FOR);
        let key = cost_key(&body);
        if let Some((_, answer)) = kept.get(&key) {
            return Ok(answer.clone());
        }
        let answer = send_arm_json(Method::POST, &url, self.token, Some(body)).await?;
        kept.insert(key, (std::time::Instant::now(), answer.clone()));
        Ok(answer)
    }

    /// The sums by currency and name over all observed subscriptions, and what was not read.
    async fn cost_sums(&self, read: &Value, by: &str, frame: Value) -> Result<(CostSums, Vec<String>), String> {
        let mut body = json!({
            "type": "ActualCost",
            "dataset": {"granularity": if by == "Day" { "Daily" } else { "None" }, "aggregation": {"totalCost": {"name": "Cost", "function": "Sum"}}},
        });
        if by != "Day" {
            let names = cost_groupings(by);
            body["dataset"]["grouping"] = names.iter().map(|name| json!({"type": "Dimension", "name": name})).collect();
        }
        body["timeframe"] = frame["timeframe"].clone();
        if !frame["timePeriod"].is_null() {
            body["timePeriod"] = frame["timePeriod"].clone();
        }
        let answers = futures_util::future::join_all(self.scope.iter().map(|place| {
            let mut body = body.clone();
            let asked = strings(read, "groups");
            let observed = |g: &&str| place.groups.is_empty() || place.groups.iter().any(|p| p.eq_ignore_ascii_case(g));
            let groups: Vec<&str> = if asked.is_empty() { place.groups.iter().map(String::as_str).collect() } else { asked.into_iter().filter(observed).collect() };
            if !groups.is_empty() {
                body["dataset"]["filter"] = json!({"dimensions": {"name": "ResourceGroupName", "operator": "In", "values": groups}});
            }
            let url = format!("{}/subscriptions/{}/providers/Microsoft.CostManagement/query?api-version=2023-11-01", self.base, place.subscription);
            async move { (place, self.cost_answer(url, body).await) }
        }))
        .await;
        let (mut notes, mut sums) = (Vec::new(), CostSums::new());
        for (place, answer) in answers {
            match answer {
                Ok(answer) => {
                    for (name, currency, amount) in cost_rows(&answer, by) {
                        *sums.entry((currency, name)).or_default() += amount;
                    }
                    if answer["properties"]["nextLink"].as_str().is_some_and(|next| !next.is_empty()) {
                        notes.push(format!("the costs of subscription {} have more pages that were not read", place.name));
                    }
                }
                Err(why) => notes.push(format!("the costs of subscription {} were not read: {why}", place.name)),
            }
        }
        if sums.is_empty() && !notes.is_empty() {
            return Err(notes.join("; "));
        }
        Ok((sums, notes))
    }

    async fn logs(&self, read: &Value) -> Result<Found, String> {
        let hours = read["hours"].as_i64().unwrap_or(24);
        let (from, to) = period(hours);
        let what = read["what"].as_str().unwrap_or("errors");
        let names = strings(read, "names").into_iter().map(String::from).collect();
        let reading = crate::azure_log_observer::lines::read_for_question(what, names, from.clone(), to.clone());
        let workspaces = async {
            if !matches!(what, "volume" | "sources") {
                return Vec::new();
            }
            self.graph("resources | where type =~ 'microsoft.operationalinsights/workspaces' | project name, resourceGroup, customer = tostring(properties.customerId)").await.map(|found| found.0).unwrap_or_default()
        };
        let (answer, workspaces) = tokio::join!(reading, workspaces);
        let answer = answer?;
        if answer["workspaces_read"] == 0 && answer["workspaces_unread"] != 0 {
            return Err(String::from("no log workspace answered in time, so nothing is known about the lines. Ask for the same read again"));
        }
        let mut rows = answer["groups"].as_array().cloned().unwrap_or_default();
        for row in &mut rows {
            let known = workspaces.iter().find(|w| w["customer"] == row["workspace"] && !row["workspace"].is_null());
            if let Some(known) = known {
                row["workspace"] = known["name"].clone();
                row["resource_group"] = known["resourceGroup"].clone();
            }
            match what {
                "volume" => row["megabytes"] = row["count"].take(),
                "sources" => row["kilobytes"] = row["count"].take(),
                _ => {}
            }
        }
        let mut found = Found::of_rows(&rows, rows.len());
        let unit = match what {
            "volume" => "MB",
            "sources" => "KB",
            _ => "lines",
        };
        found.lines.insert(0, format!(
            "period {from} to {to}, {} workspaces read, {} {unit} in total, one line for each group", answer["workspaces_read"], answer["total"]
        ));
        if matches!(what, "errors" | "events") {
            // Whoever writes a query or an alert rule needs the real columns.
            found.notes.push(String::from(
                "columns in Log Analytics: ContainerAppSystemLogs_CL has TimeGenerated, ContainerAppName_s, RevisionName_s, ReplicaName_s, EnvironmentName_s, Type_s, Reason_s, Log_s, Count_d; \
                 ContainerAppConsoleLogs_CL has TimeGenerated, ContainerAppName_s, RevisionName_s, ContainerGroupName_s, Stream_s, Log_s",
            ));
        }
        // The lines of one application are in one workspace, so when they were found, the others do not matter.
        if answer["workspaces_unread"] != 0 && (rows.is_empty() || strings(read, "names").is_empty()) {
            found.notes.push(format!("{} workspaces did not answer, so more can exist", answer["workspaces_unread"]));
        }
        Ok(found)
    }

    /// A fixed query. The groups of the scope are added in the same place as for a query of the model.
    async fn fixed(&self, query: &str) -> Result<Vec<Value>, String> {
        let query = checked_read(&json!({"kind": "graph", "query": query}), self.scope)?;
        let (mut rows, total) = self.graph(query["query"].as_str().unwrap_or("")).await?;
        if rows.len() < total {
            // The caller must not read a part as the whole.
            rows.push(json!({"left_out": total - rows.len()}));
        }
        Ok(rows)
    }

    /// All pages of a list of Azure Resource Manager, at most ten.
    async fn pages(&self, path: &str) -> Result<Vec<Value>, String> {
        let (mut rows, mut url) = (Vec::new(), format!("{}{path}", self.base));
        for _ in 0..10 {
            let answer = send_arm_json(Method::GET, &url, self.token, None).await?;
            rows.extend(answer["value"].as_array().cloned().unwrap_or_default());
            match answer["nextLink"].as_str().filter(|next| !next.is_empty()) {
                None => return Ok(rows),
                Some(next) => url = validate_arm_next_link(next, false)?,
            }
        }
        Err(String::from("the list is longer than ten pages"))
    }

    /// Who holds which role. Resource Graph leaves out what is assigned above a subscription.
    async fn access(&self, asked: &[&str]) -> Result<Found, String> {
        let lists = futures_util::future::join_all(self.scope.iter().map(|place| async move {
            let path = format!("/subscriptions/{}/providers/Microsoft.Authorization/roleAssignments?api-version=2022-04-01", place.subscription);
            (place, self.pages(&path).await)
        }));
        let roles = self.graph("authorizationresources | where type =~ 'microsoft.authorization/roledefinitions' | extend role = tostring(properties.roleName) \
             | where role in~ ('Owner', 'Contributor', 'Reader') or role has_any ('Administrator', 'Admin', 'Contributor', 'Operator', 'User', 'Officer', 'Owner', 'Reader', 'Pull', 'Push') \
             | summarize any(role) by key = tolower(name) | project key, role = any_role | order by role asc");
        let mine = self.graph("resources | extend principal = tolower(coalesce(tostring(properties.principalId), tostring(identity.principalId))) | where isnotempty(principal) and (type =~ 'microsoft.managedidentity/userassignedidentities' or isnotempty(tostring(identity.principalId))) | project principal, name, type, resourceGroup");
        let (lists, roles, mine) = tokio::join!(lists, roles, mine);
        let (mut found, mut assignments) = (Found::default(), Vec::new());
        for (place, list) in lists {
            match list {
                Ok(rows) => assignments.extend(rows.into_iter().filter(|row| {
                    let scope = row["properties"]["scope"].as_str().unwrap_or("");
                    let group = extract_resource_group_from_arm_id(scope);
                    place.groups.is_empty() || group.is_empty() || place.groups.iter().any(|g| g.eq_ignore_ascii_case(&group))
                })),
                Err(why) => found.notes.push(format!("the rights of subscription {} were not read: {why}", place.name)),
            }
        }
        if assignments.is_empty() && !found.notes.is_empty() {
            return Err(found.notes.join("; "));
        }
        let text = |row: &Value, key: &str| row[key].as_str().unwrap_or("").to_string();
        let mut names: BTreeMap<String, String> = roles.map(|r| r.0).unwrap_or_default().iter().map(|row| (text(row, "key"), text(row, "role"))).collect();
        // The graph gives at most one page, so the roles that are in use are read by their id.
        let used: BTreeSet<String> = assignments.iter().filter_map(|a| a["properties"]["roleDefinitionId"].as_str()).filter(|id| !names.contains_key(&last_part(id).to_ascii_lowercase())).map(|id| last_part(id).to_ascii_lowercase()).collect();
        if let Some(place) = self.scope.first() {
            let more = futures_util::future::join_all(used.into_iter().take(60).map(|id| async move {
                let path = format!("/subscriptions/{}/providers/Microsoft.Authorization/roleDefinitions/{id}?api-version=2022-04-01", place.subscription);
                (id, self.get(&path).await)
            }))
            .await;
            names.extend(more.into_iter().filter_map(|(id, role)| Some((id, role.ok()?["properties"]["roleName"].as_str()?.to_string()))));
        }
        let holders: BTreeMap<String, String> = mine
            .map(|found| found.0)
            .unwrap_or_default()
            .iter()
            .map(|row| (text(row, "principal"), format!("{} of {} ({})", last_part(&text(row, "type")), text(row, "name"), text(row, "resourceGroup"))))
            .collect();
        let all = access_lines(&assignments, &names, &holders, asked);
        found.total = all.len() - 2;
        let mut room = MAX_CHARS;
        found.lines = all.iter().take_while(|line| { room = room.saturating_sub(line.chars().count()); room > 0 }).cloned().collect();
        if found.lines.len() < all.len() {
            found.notes.push(format!("{} narrower rights are not listed, so ask with roles", all.len() - found.lines.len()));
        }
        found.notes.push(String::from("names of people, groups and applications are only in Microsoft Entra ID, which was not read"));
        Ok(found)
    }

    /// The health that Azure reports now. The copy in Resource Graph was seen to be hours behind, so it
    /// only says where to look: everything that it does not call available, and every VM, is asked itself.
    async fn health(&self) -> Result<Found, String> {
        let copy = self.fixed("healthresources | where type =~ 'microsoft.resourcehealth/availabilitystatuses' | extend id = tolower(tostring(properties.targetResourceId)), state = tostring(properties.availabilityState) \
             | summarize state = take_any(state) by id | extend resourceGroup = tostring(split(id, '/')[4]) | order by state desc");
        let machines = self.fixed("resources | where type =~ 'microsoft.compute/virtualmachines' | project id = tolower(id), name, resourceGroup, power = tostring(properties.extended.instanceView.powerState.code)");
        let (copy, machines) = tokio::join!(copy, machines);
        let (copy, machines) = (copy.unwrap_or_default(), machines?);
        let text = |row: &Value, key: &str| row[key].as_str().unwrap_or("").to_string();
        let mut ids: BTreeSet<String> = copy.iter().filter(|row| text(row, "state") != "Available").map(|row| text(row, "id")).collect();
        ids.extend(machines.iter().map(|row| text(row, "id")));
        ids.retain(|id| id.starts_with("/subscriptions/"));
        let (all, power) = (ids.len(), machines.iter().map(|row| (text(row, "id"), text(row, "power"))).collect::<BTreeMap<_, _>>());
        let slots = tokio::sync::Semaphore::new(12);
        let asked = futures_util::future::join_all(ids.into_iter().take(80).map(|id| {
            let slots = &slots;
            async move {
                let _slot = slots.acquire().await.ok();
                let answer = self.get(&format!("{id}/providers/Microsoft.ResourceHealth/availabilityStatuses/current?api-version=2023-10-01-preview")).await;
                (id, answer)
            }
        }))
        .await;
        let (mut counts, mut rows, mut unread) = (BTreeMap::<String, usize>::new(), Vec::new(), 0);
        for (id, answer) in asked {
            let Ok(answer) = answer else {
                unread += 1;
                continue;
            };
            let of = |key: &str| text(&answer["properties"], key);
            *counts.entry(of("availabilityState")).or_default() += 1;
            let off = power.get(&id).is_some_and(|power| power.ends_with("deallocated") || power.ends_with("stopped"));
            if of("availabilityState") != "Available" {
                rows.push(json!({"name": last_part(&id), "resourceGroup": extract_resource_group_from_arm_id(&id), "state": of("availabilityState"), "reason": of("reasonType"),
                    "power": power.get(&id), "since": if off { String::new() } else { of("occuredTime").chars().take(19).collect() },
                    "summary": of("summary").chars().take(if off { 60 } else { 200 }).collect::<String>()}));
            }
        }
        let states: Vec<String> = counts.iter().map(|(state, n)| format!("{state} {n}")).collect();
        let (lines, shown) = row_lines(&rows, MAX_CHARS);
        let mut found = Found { total: rows.len(), ..Found::default() };
        found.lines = vec![format!(
            "asked Resource Health now about all {} VMs and all others that could have a problem: {}. Below is each one that is not Available. A VM that is deallocated was switched off and is no fault",
            machines.len(), states.join(", ")
        )];
        found.lines.extend(lines);
        if shown < rows.len() || unread > 0 || all > 80 {
            found.notes.push(format!("{} were not listed or did not answer", rows.len() - shown + unread + all.saturating_sub(80)));
        }
        Ok(found)
    }

    /// Names and end dates only. Azure Resource Manager never gives the value of a secret.
    async fn expiry(&self) -> Result<Found, String> {
        let certificates = self.fixed("resources | where type in~ ('microsoft.web/certificates', 'microsoft.app/managedenvironments/certificates', 'microsoft.app/managedenvironments/managedcertificates', 'microsoft.certificateregistration/certificateorders') \
             | project id, name, type, resourceGroup, ends = tostring(properties.expirationDate), subject = tostring(properties.subjectName)");
        let vaults = self.fixed("resources | where type =~ 'microsoft.keyvault/vaults' | project id, name, resourceGroup");
        let (certificates, vaults) = tokio::join!(certificates, vaults);
        let (mut found, mut dated, mut undated) = (Found::default(), Vec::new(), BTreeMap::<String, Vec<String>>::new());
        let text = |row: &Value, key: &str| row[key].as_str().unwrap_or("").to_string();
        let day = |secs: i64| format_utc_rfc3339(secs.max(0).unsigned_abs())[..10].to_string();
        for row in certificates? {
            let managed = text(&row, "type").to_ascii_lowercase().ends_with("managedcertificates");
            let what = format!("{} {} for {} ({})", last_part(&text(&row, "type")), last_part(&text(&row, "id")), text(&row, "subject"), text(&row, "resourceGroup"));
            match text(&row, "ends") {
                end if !end.is_empty() => dated.push((end.chars().take(10).collect(), what)),
                _ if managed => undated.entry(String::from("managed certificates, which Azure renews itself")).or_default().push(what),
                _ if row["left_out"].is_null() => undated.entry(String::from("certificates")).or_default().push(what),
                _ => found.notes.push(String::from("not all certificates were read")),
            }
        }
        let lists = vaults?.into_iter().filter(|v| v["left_out"].is_null()).flat_map(|vault| ["secrets", "keys"].map(|kind| (vault.clone(), kind)));
        let lists = futures_util::future::join_all(lists.map(|(vault, kind)| async move {
            let list = self.pages(&format!("{}/{kind}?api-version=2023-07-01", vault["id"].as_str().unwrap_or(""))).await;
            (vault, kind, list)
        }))
        .await;
        for (vault, kind, list) in lists {
            let place = format!("{kind} of vault {} ({})", text(&vault, "name"), text(&vault, "resourceGroup"));
            match list {
                Ok(rows) => {
                    for row in rows {
                        match row["properties"]["attributes"]["exp"].as_i64() {
                            Some(end) => dated.push((day(end), format!("{} in {place}", text(&row, "name")))),
                            None => undated.entry(place.clone()).or_default().push(text(&row, "name")),
                        }
                    }
                }
                Err(why) => found.notes.push(format!("{place} were not read: {}", why.chars().take(120).collect::<String>())),
            }
        }
        found.total = dated.len() + undated.values().map(Vec::len).sum::<usize>();
        found.lines = expiry_lines(dated, &undated, &day(fdai_contracts::digest::now_unix_secs_i64()));
        found.notes.push(String::from("secrets of applications in Microsoft Entra ID and certificates inside a VM or a container are not part of this"));
        Ok(found)
    }

    /// What nothing uses. The disk or the interface of a VM that is off is in use.
    async fn unused(&self) -> Result<Found, String> {
        let query = "resources | where type in~ ('microsoft.compute/disks', 'microsoft.network/publicipaddresses', 'microsoft.network/networkinterfaces', 'microsoft.network/networksecuritygroups', 'microsoft.network/privateendpoints', 'microsoft.network/routetables', 'microsoft.network/natgateways', 'microsoft.web/serverfarms', 'microsoft.compute/snapshots') \
             | extend p = properties, class = tolower(type) \
             | extend link = tostring(coalesce(p.privateLinkServiceConnections[0].properties.privateLinkServiceConnectionState.status, p.manualPrivateLinkServiceConnections[0].properties.privateLinkServiceConnectionState.status)) \
             | extend free = case(class endswith '/disks', tostring(p.diskState) =~ 'Unattached', \
                 class endswith '/publicipaddresses', isnull(p.ipConfiguration) and isnull(p.natGateway), \
                 class endswith '/networkinterfaces', isnull(p.virtualMachine) and isnull(p.privateEndpoint) and isnull(p.privateLinkService), \
                 class endswith '/networksecuritygroups', isnull(p.subnets) and isnull(p.networkInterfaces), \
                 class endswith '/routetables', isnull(p.subnets), class endswith '/natgateways', isnull(p.subnets), \
                 class endswith '/serverfarms', toint(p.numberOfSites) == 0, \
                 class endswith '/privateendpoints', tostring(p.provisioningState) =~ 'Failed' or link in~ ('Disconnected', 'Rejected'), false)";
        let counts = format!("{query} | summarize total = count(), unused = countif(free) by class | order by unused desc");
        let rows = format!(
            "{query} | where free | project name, resourceGroup, class, state = strcat(tostring(p.provisioningState), ' ', link), size = tostring(p.diskSizeGB), address = tostring(p.ipAddress), created = tostring(p.timeCreated), tags = tostring(tags), location"
        );
        let (counts, rows) = tokio::join!(self.fixed(&counts), self.fixed(&rows));
        let (counts, rows) = (counts?, rows?);
        let (mut lines, shown) = row_lines(&rows, MAX_CHARS);
        let all: Vec<String> = counts
            .iter()
            .map(|row| format!("{} {} of {}", last_part(row["class"].as_str().unwrap_or("")), row["unused"].as_u64().unwrap_or(0), row["total"]))
            .collect();
        lines.insert(0, format!("without any use, of all that exist: {}. Snapshots are only counted", all.join(", ")));
        let mut found = Found { lines, total: rows.len(), notes: Vec::new(), ..Found::default() };
        if shown < rows.len() || rows.iter().any(|row| !row["left_out"].is_null()) {
            found.notes.push(String::from("not all of them are listed"));
        }
        Ok(found)
    }

    /// What decides whether something new can be put into a resource group, in one read.
    async fn group(&self, name: &str) -> Result<Found, String> {
        let places = self
            .fixed(&format!(
                "resourcecontainers | where type =~ 'microsoft.resources/subscriptions/resourcegroups' and name =~ '{name}' \
                 | project id, name, resourceGroup, location, subscriptionId, tags = tostring(tags)"
            ))
            .await?;
        let mut found = Found { total: places.len(), ..Found::default() };
        if places.is_empty() {
            found.lines.push(format!("no observed resource group has the name {name}"));
        }
        for place in places.iter().take(3) {
            let id = place["id"].as_str().unwrap_or("");
            let list = format!(
                "resources | where resourceGroup =~ '{name}' and subscriptionId =~ '{}' | project name, resourceGroup, type, location | order by type asc, name asc",
                place["subscriptionId"].as_str().unwrap_or("")
            );
            let (locks, policies) = (
                format!("{id}/providers/Microsoft.Authorization/locks?api-version=2020-05-01"),
                format!("{id}/providers/Microsoft.Authorization/policyAssignments?api-version=2023-04-01"),
            );
            let (resources, locks, policies) = tokio::join!(self.fixed(&list), self.pages(&locks), self.pages(&policies));
            found.lines.extend(group_lines(place, &resources, &locks, &policies));
        }
        Ok(found)
    }

    async fn networks(&self, names: &[&str]) -> Result<Found, String> {
        let query = "resources | where type =~ 'microsoft.network/virtualnetworks' | project id = tolower(id), name, resourceGroup, location, \
                     spaces = properties.addressSpace.addressPrefixes, subnets = properties.subnets, peerings = properties.virtualNetworkPeerings | order by name asc";
        // The groups of the scope are added in the same place as for a query of the model.
        let query = checked_read(&json!({"kind": "graph", "query": query}), self.scope)?;
        let (networks, routes, holders, machines) = futures_util::future::join4(
            self.graph(query["query"].as_str().unwrap_or("")),
            self.fixed(
                "resources | where type =~ 'microsoft.network/routetables' | mv-expand route = properties.routes \
                 | where route.properties.nextHopType =~ 'VirtualAppliance' \
                 | project id = tolower(id), name, prefix = tostring(route.properties.addressPrefix), hop = tostring(route.properties.nextHopIpAddress)",
            ),
            self.fixed(
                "resources | where type in~ ('microsoft.network/networkinterfaces', 'microsoft.network/loadbalancers', 'microsoft.network/azurefirewalls') \
                 | mv-expand part = iff(type =~ 'microsoft.network/loadbalancers', properties.frontendIPConfigurations, properties.ipConfigurations) \
                 | project id = tolower(id), name, resourceGroup, type = tolower(type), address = tostring(part.properties.privateIPAddress), \
                   machine = tolower(tostring(properties.virtualMachine.id)), pools = tolower(tostring(properties.backendAddressPools))",
            ),
            self.fixed(
                "resources | where type =~ 'microsoft.compute/virtualmachines' \
                 | project id = tolower(id), name, resourceGroup, power = tostring(properties.extended.instanceView.powerState.code)",
            ),
        )
        .await;
        let (rows, total) = networks?;
        let mut found = Found { lines: network_lines(&rows, names), total: rows.len(), notes: Vec::new(), ..Found::default() };
        match (routes, holders, machines) {
            (Ok(routes), Ok(holders), Ok(machines)) => {
                let ways = way_out_lines(&rows, names, &routes, &holders, &machines);
                found.lines.splice(1..1, ways);
            }
            _ => found.notes.push(String::from("the way out over a firewall or an appliance could not be read")),
        }
        if rows.len() < total {
            found.notes.push(format!("only {} of {total} networks were read", rows.len()));
        }
        Ok(found)
    }

    /// The read, and what Azure refused on the way. A person who lends their sign-in makes a refused read once
    /// more. What the reader identity may read itself never uses it.
    async fn run_for(&self, read: &Value, person: Option<&str>) -> Value {
        let (mut found, denied) = denied_reads::collect(None, self.run(read)).await;
        if denied.is_empty() {
            return found;
        }
        if let Some(token) = person.filter(|_| denied.iter().any(denied_reads::Denied::lendable)) {
            let (again, still) = denied_reads::collect(Some(token), Reader { token, ..*self }.run(read)).await;
            if again["ok"] == true && still.is_empty() {
                return json!({"as_person": true, "title": again["title"], "kind": again["kind"], "ok": true, "lines": again["lines"], "total": again["total"], "note": again["note"], "series": again["series"], "way": again["way"], "ms": again["ms"]});
            }
            found["person_lacks"] = json!(still.iter().any(denied_reads::Denied::lendable));
        }
        found["denied"] = denied.iter().map(denied_reads::Denied::to_json).collect();
        found
    }

    async fn run(&self, read: &Value) -> Value {
        let started = Instant::now();
        let work = async {
            match read["kind"].as_str().unwrap_or("") {
                "graph" => self.graph(read["query"].as_str().unwrap_or("")).await.map(|(rows, total)| Found::of_rows(&rows, total)),
                "get" => self.arm(read["path"].as_str().unwrap_or("")).await,
                "metrics" => self.metrics(read).await,
                "activity" => self.activity(read).await,
                "cost" => self.cost(read).await,
                "logs" => self.logs(read).await,
                "query" => self.free_query(read).await,
                "diagnose" => self.diagnose(read).await,
                "cluster" => self.cluster(read).await,
                "path" => self.path(read).await,
                "backends" => self.backends(read).await,
                "releases" => self.releases(read).await,
                "before_after" => self.before_after(read).await,
                "boot" => self.boot(read).await,
                "service" => self.service(read).await,
                "access" => self.access(&strings(read, "roles")).await,
                "health" => self.health().await,
                "expiry" => self.expiry().await,
                "unused" => self.unused().await,
                "group" => self.group(read["group"].as_str().unwrap_or("")).await,
                _ => self.networks(&strings(read, "names")).await,
            }
        };
        let found = tokio::time::timeout(DEADLINE, work).await.unwrap_or_else(|_| Err(String::from("no answer in time")));
        let ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(0);
        match found {
            Ok(found) => json!({
                "title": read["title"], "kind": read["kind"], "ok": true, "lines": found.lines, "total": found.total,
                "note": found.notes.join("; "), "series": found.series, "way": found.way, "values": found.values, "ms": ms,
            }),
            Err(why) => {
                let why = tokio::time::timeout(Duration::from_secs(4), self.helped(read, why.clone())).await.unwrap_or(why);
                json!({"title": read["title"], "kind": read["kind"], "ok": false, "error": why.chars().take(500).collect::<String>(), "ms": ms})
            }
        }
    }
}

/// The part of an error of Azure that says what to correct. Resource Graph puts it behind a long text,
/// with the place in the query.
fn plain_error(why: &str, query: &str) -> String {
    let Some(error) = why.find('{').and_then(|at| serde_json::from_str::<Value>(&why[at..]).ok()) else { return why.to_string() };
    let error = if error["error"].is_object() { &error["error"] } else { &error };
    let mut said: Vec<String> = Vec::new();
    for detail in error["details"].as_array().into_iter().flatten() {
        let (code, message, more) = (detail["code"].as_str().unwrap_or(""), detail["message"].as_str().unwrap_or(""), &detail["additionalProperties"]);
        if code == "InvalidQuery" {
            continue;
        }
        let line = query.lines().nth(more["line"].as_u64().and_then(|n| usize::try_from(n).ok()).unwrap_or(1).saturating_sub(1)).unwrap_or("");
        let place = more["characterPositionInLine"].as_u64().and_then(|n| usize::try_from(n).ok());
        let near: String = place.map(|at| line.chars().skip(at.saturating_sub(30)).take(60).collect()).unwrap_or_default();
        let mut text = if code == message { code.to_string() } else { format!("{code}: {message}") };
        if !near.is_empty() {
            text.push_str(&format!(" at '{}' near: {near}", more["token"].as_str().unwrap_or("")));
        }
        if !said.contains(&text) && said.len() < 3 {
            said.push(text);
        }
    }
    if said.is_empty() {
        let of = |key: &str| error[key].as_str().unwrap_or("");
        return if of("message").is_empty() { why.to_string() } else { format!("{}: {}", of("code"), of("message").chars().take(300).collect::<String>()) };
    }
    let mut out = format!("the query is not valid. {}", said.join("; "));
    // Azure names the column, but neither the side nor why it is missing there.
    if out.contains("join") && out.contains("Failed to resolve") {
        out.push_str(". A column behind on must exist on its own side of the join: the left one in everything before it, the right one inside its brackets. project and summarize drop every column that they do not name");
    }
    out
}

/// Azure lists the revisions of an application from the oldest on, so the previous one was cut off.
/// A list that does not fit keeps every row and leaves out the settings inside.
fn newest_first(rows: &[Value]) -> Vec<Value> {
    let created = |row: &Value| row["properties"]["createdTime"].as_str().unwrap_or("").to_string();
    let mut rows = rows.to_vec();
    rows.sort_by_key(|row| std::cmp::Reverse(created(row)));
    if row_lines(&rows, MAX_CHARS).1 == rows.len() && rows.len() < 5 {
        return rows;
    }
    for row in &mut rows {
        if let Some(settings) = row["properties"].as_object_mut().filter(|fields| fields.contains_key("createdTime")) {
            settings.retain(|_, value| !value.is_object() && !value.is_array());
            settings.insert(String::from("note"), json!("the settings of one revision are read by its own path"));
        }
    }
    rows
}

/// What was switched off and not started again since then is what an operator has to know first.
fn mark_still_off(rows: &mut [Value]) {
    let name = |row: &Value| row["operation"].as_str().unwrap_or("").to_ascii_lowercase();
    let target = |row: &Value| row["target"].as_str().unwrap_or("").to_ascii_lowercase();
    let last = |row: &Value| row["last"].as_str().unwrap_or("").to_string();
    let starts: Vec<(String, String)> =
        rows.iter().filter(|r| ["/start", "/restart"].iter().any(|w| name(r).contains(w)) && r["result"] != "Failed").map(|r| (target(r), last(r))).collect();
    for row in rows {
        let off = ["deallocate", "poweroff", "/stop"].iter().any(|word| name(row).contains(word)) && row["result"] != "Failed";
        if off && !starts.iter().any(|(what, at)| *what == target(row) && *at > last(row)) {
            row["now"] = json!(STILL_OFF);
        }
    }
}

/// The machines that were switched off and did not come back.
fn still_off(rows: &[Value]) -> BTreeSet<String> {
    let of_machine = |row: &&Value| row["now"] == STILL_OFF && row["operation"].as_str().unwrap_or("").to_ascii_lowercase().contains("/virtualmachines/");
    rows.iter().filter(of_machine).map(|row| last_part(row["target"].as_str().unwrap_or("")).to_ascii_lowercase()).filter(|name| !name.is_empty()).collect()
}

/// Which of these machines the way out of networks depends on, from the lines about the networks.
fn needed_lines(off: &BTreeSet<String>, networks: &[String]) -> Vec<String> {
    let broken: Vec<&String> = networks
        .iter()
        .filter(|line| line.contains("way out:") && off.iter().any(|name| line.to_ascii_lowercase().contains(&format!("vm {name} "))))
        .collect();
    if broken.is_empty() {
        return Vec::new();
    }
    let mut lines = vec![String::from("Of the machines that are still off, others depend on these. This weighs more than every other stop in the list:")];
    lines.extend(broken.into_iter().cloned());
    lines
}

const STILL_OFF: &str = "STILL OFF, no start came after it, so it can be the cause of what does not work now";

/// How much an operation tells about a change: 4 takes something out of service, 3 starts or removes
/// something or gives a right, 2 failed or changes a resource, 1 is a side effect of another change, 0 only reads.
fn weight_of(operation: &str, result: &str) -> u8 {
    let name = operation.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|word| name.contains(word));
    if has(&["listsecrets", "getauthtoken", "listkeys", "/read", "validate", "whatif", "importimage"]) {
        0
    } else if has(&["proxies", "/tags/", "containerinstance/", "authconfigs", "diagnosticsettings", "deployments", "policies", "metadata", "smartdetect", "smart detection", "microsoft.security/", "privatednszones", "locks/read"]) {
        1
    } else if has(&["deallocate", "poweroff", "/stop", "restart", "evict", "failover", "redeploy", "routetables", "securityrules"]) {
        4
    } else if has(&["/start", "delete", "roleassignments"]) {
        3
    } else {
        2 - u8::from(result != "Failed" && !name.contains("write") && !name.contains("action"))
    }
}

/// The operations in the order of their weight. What has no room of its own is counted for each group
/// and person, so nothing is left out in silence.
fn activity_lines(rows: &[Value]) -> Vec<String> {
    let (all, shown) = row_lines(rows, MAX_CHARS);
    if shown == rows.len() {
        return all;
    }
    let text = |row: &Value, key: &str| row[key].as_str().unwrap_or("").to_string();
    // The same work on many resources of one group is one line.
    let mut same: BTreeMap<(String, String, String, String, String), Vec<&Value>> = BTreeMap::new();
    for row in rows {
        let target = text(row, "target");
        let place = target.split_once('/').map_or("", |parts| parts.0).to_string();
        same.entry((text(row, "operation"), place, text(row, "by"), text(row, "result"), text(row, "now"))).or_default().push(row);
    }
    let mut merged: Vec<(u8, String, String, String, Value)> = same
        .into_iter()
        .map(|((operation, place, by, result, now), rows)| {
            let first = rows.iter().map(|row| text(row, "first")).min().unwrap_or_default();
            let last = rows.iter().map(|row| text(row, "last")).max().unwrap_or_default();
            let times: u64 = rows.iter().filter_map(|row| row["times"].as_u64()).sum();
            let mut targets: Vec<String> = rows.iter().take(3).map(|row| text(row, "target")).collect();
            if rows.len() > 3 {
                targets.push(format!("and {} more", rows.len() - 3));
            }
            let why: String = rows.iter().map(|row| text(row, "why")).find(|why| !why.is_empty() && result == "Failed").unwrap_or_default().chars().take(200).collect();
            let mut line = json!({"operation": operation.trim_start_matches("Microsoft."), "targets": targets.join(", "), "result": result, "by": by, "times": times, "first": first, "last": last, "why": why, "now": now});
            if first == last {
                line["first"] = Value::Null;
            }
            (if now.is_empty() { weight_of(&operation, &result) } else { 5 }, last, place, by, line)
        })
        .collect();
    merged.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    // Removing many things must not hide what changed, so each weight has its own room.
    let (mut lines, mut rest) = (vec![String::from("one line for the same operation in one group, what matters most comes first")], Vec::new());
    for (weight, room) in [(5, MAX_CHARS / 5), (4, MAX_CHARS * 3 / 10), (3, MAX_CHARS / 5), (2, MAX_CHARS * 3 / 10)] {
        let part: Vec<&(u8, String, String, String, Value)> = merged.iter().filter(|m| m.0 == weight).collect();
        let (shown_lines, shown) = row_lines(&part.iter().map(|m| m.4.clone()).collect::<Vec<_>>(), room);
        lines.extend(shown_lines);
        rest.extend(part.into_iter().skip(shown));
    }
    rest.extend(merged.iter().filter(|m| m.0 < 2));
    let mut others: BTreeMap<(&str, &str), (u64, String, String, BTreeSet<String>)> = BTreeMap::new();
    for (_, last, place, by, line) in rest {
        let first = if line["first"].is_null() { last.clone() } else { text(line, "first") };
        let sum = others.entry((place, by)).or_insert_with(|| (0, first.clone(), last.clone(), BTreeSet::new()));
        sum.0 += line["times"].as_u64().unwrap_or(0);
        sum.1 = sum.1.clone().min(first);
        sum.2 = sum.2.clone().max(last.clone());
        sum.3.insert(text(line, "operation"));
    }
    let mut others: Vec<_> = others.into_iter().collect();
    others.sort_by(|a, b| b.1 .2.cmp(&a.1 .2));
    let every: u64 = others.iter().map(|o| o.1 .0).sum();
    lines.push(format!("all other {every} operations, counted by group and person:"));
    for ((place, by), (times, first, last, names)) in others.iter().take(40) {
        let some: Vec<&str> = names.iter().take(3).map(String::as_str).collect();
        let more = if names.len() > 3 { format!(" and {} other kinds", names.len() - 3) } else { String::new() };
        let (place, by) = (if place.is_empty() { "(no group)" } else { place }, if by.is_empty() { "Azure itself" } else { by });
        lines.push(format!("{place} | by {by} | {times} times | {first} to {last} | {}{more}", some.join(", ")));
    }
    if others.len() > 40 {
        let left: u64 = others[40..].iter().map(|o| o.1 .0).sum();
        lines.push(format!("{left} more operations in {} other pairs of group and person", others.len() - 40));
    }
    lines
}

/// Where a role holds, from its scope.
fn level_of(scope: &str) -> (u8, String) {
    let parts: Vec<&str> = scope.trim_matches('/').split('/').collect();
    match parts.as_slice() {
        [""] => (0, String::from("the whole tenant")),
        ["providers", _, _, group] => (1, format!("management group {group}")),
        ["subscriptions", id] => (2, format!("subscription {id}")),
        ["subscriptions", _, _, group] => (3, format!("resource group {group}")),
        _ => (4, format!("resource {}", last_part(scope))),
    }
}

/// One line for each holder of a role, the widest right first.
fn access_lines(assignments: &[Value], roles: &BTreeMap<String, String>, holders: &BTreeMap<String, String>, asked: &[&str]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut held: BTreeMap<(String, String), (u8, String, BTreeSet<(u8, String)>, String)> = BTreeMap::new();
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for assignment in assignments {
        // The same assignment of a management group comes back for each subscription below it.
        if !seen.insert(assignment["id"].as_str().unwrap_or("").to_ascii_lowercase()) {
            continue;
        }
        let of = |key: &str| assignment["properties"][key].as_str().unwrap_or("");
        let role = roles.get(&last_part(of("roleDefinitionId")).to_ascii_lowercase()).cloned().unwrap_or_else(|| format!("role {}", last_part(of("roleDefinitionId"))));
        *counts.entry(role.clone()).or_default() += 1;
        if !asked.is_empty() && !asked.iter().any(|a| a.eq_ignore_ascii_case(&role)) {
            continue;
        }
        let level = level_of(of("scope"));
        let entry = held.entry((role, of("principalId").to_ascii_lowercase())).or_insert_with(|| (9, of("principalType").to_string(), BTreeSet::new(), String::new()));
        entry.0 = entry.0.min(level.0);
        entry.2.insert(level);
        entry.3 = entry.3.clone().max(of("createdOn").chars().take(10).collect());
    }
    let mut rows: Vec<_> = held.into_iter().collect();
    let strength = |role: &str| ["Owner", "User Access Administrator", "Role Based Access Control Administrator", "Contributor"].iter().position(|r| *r == role).unwrap_or(9);
    rows.sort_by(|a, b| a.1 .0.cmp(&b.1 .0).then_with(|| strength(&a.0 .0).cmp(&strength(&b.0 .0))).then_with(|| a.0.cmp(&b.0)));
    let by_role: Vec<String> = counts.iter().map(|(role, n)| format!("{role} {n}")).collect();
    let mut lines = vec![format!("{} role assignments at, above and below the observed subscriptions: {}", seen.len(), by_role.join(", "))];
    // Counted here: an answer that counted these lines itself said 7 for 9.
    let mut widest: Vec<(u8, &str, usize)> = Vec::new();
    for ((role, _), (level, ..)) in &rows {
        match widest.iter_mut().find(|w| (w.0, w.1) == (*level, role.as_str())) {
            Some(known) => known.2 += 1,
            None => widest.push((*level, role.as_str(), 1)),
        }
    }
    let places = widest.iter().map(|(level, role, n)| format!("{role} {n} on a {}", ["tenant", "management group", "subscription", "resource group", "resource"][usize::from(*level).min(4)]));
    lines.push(format!("holders below, each counted once where its right is widest: {}. A right on a management group or the tenant holds for every subscription below it too, so who has it there has it on the subscriptions", places.collect::<Vec<_>>().join(", ")));
    for ((role, principal), (_, kind, scopes, created)) in &rows {
        let name = holders.get(principal).map_or_else(|| String::from("name only in Microsoft Entra ID"), Clone::clone);
        let some: Vec<&str> = scopes.iter().take(4).map(|s| s.1.as_str()).collect();
        let more = if scopes.len() > 4 { format!(" and {} more", scopes.len() - 4) } else { String::new() };
        lines.push(format!("{role} | {kind} {principal} | {name} | on {}{more} | newest from {created}", some.join(", ")));
    }
    lines
}

/// What ends at a date, the nearest first, and what has no date at all.
fn expiry_lines(mut dated: Vec<(String, String)>, undated: &BTreeMap<String, Vec<String>>, today: &str) -> Vec<String> {
    dated.sort();
    let over = dated.iter().filter(|(end, _)| end.as_str() < today).count();
    let without: usize = undated.values().map(Vec::len).sum();
    let mut lines = vec![format!("{} with an end date, of which {over} already ended; {without} without an end date", dated.len())];
    lines.extend(dated.iter().take(80).map(|(end, what)| format!("ends {end} | {what}")));
    lines.extend(undated.iter().map(|(place, names)| {
        let more = if names.len() > 12 { format!(" and {} more", names.len() - 12) } else { String::new() };
        format!("no end date | {place} | {} | {}{more}", names.len(), names.iter().take(12).cloned().collect::<Vec<_>>().join(", "))
    }));
    lines
}

/// The highest of all resources of one type, for each metric. The rest is counted, so the rank is complete.
fn ranks_of_type(series: &[Series], kind: &str, every: &str, resources: usize) -> Vec<String> {
    let mut lines = vec![format!("all {resources} observed resources of type {every} were asked and ranked")];
    for of_one in series.chunk_by(|a, b| a.metric == b.metric) {
        let measured = of_one.iter().take_while(|one| !one.points.is_empty()).count();
        lines.push(format!("{}: {measured} with values, {} without (switched off, not used or not measured)", of_one[0].metric, of_one.len() - measured));
        lines.extend(of_one[..measured].iter().take(SHOWN_OF_TYPE).enumerate().map(|(at, one)| format!("{} {}", at + 1, one.line(kind, false))));
        if measured > SHOWN_OF_TYPE {
            lines.push(format!("the other {} are all lower than number {SHOWN_OF_TYPE}", measured - SHOWN_OF_TYPE));
        }
    }
    lines
}

/// The steps of one operation on one resource share a correlation. Its result is the furthest step.
fn operations(events: &[Value], failed_only: bool) -> Vec<Value> {
    let text = |value: &Value| value.as_str().unwrap_or("").to_string();
    let weight = |status: &str| ["Started", "Accepted", "Succeeded", "Canceled", "Failed"].iter().position(|s| *s == status).unwrap_or(2);
    let mut single: BTreeMap<(String, String, String), (String, String, String, String, String)> = BTreeMap::new();
    for event in events {
        // An audit of a policy tells about the policy, not about somebody's work.
        let operation = text(&event["operationName"]["value"]);
        if operation.to_ascii_lowercase().starts_with("microsoft.authorization/policies/") {
            continue;
        }
        let resource = text(&event["resourceId"]);
        let status = text(&event["status"]["value"]);
        let time = text(&event["eventTimestamp"]).chars().take(19).collect::<String>();
        let why = text(&event["properties"]["statusMessage"]);
        let key = (text(&event["correlationId"]), operation.clone(), resource.to_ascii_lowercase());
        let new = (status, time, text(&event["caller"]), resource, why);
        single.entry(key).and_modify(|old| if weight(&new.0) > weight(&old.0) { *old = new.clone() }).or_insert(new);
    }
    let mut groups: BTreeMap<(String, String, String, String), (usize, String, String, String)> = BTreeMap::new();
    for ((_, operation, _), (status, time, caller, resource, why)) in single {
        if failed_only && status != "Failed" {
            continue;
        }
        let place = extract_resource_group_from_arm_id(&resource);
        let target = if place.is_empty() || last_part(&resource).eq_ignore_ascii_case(&place) { last_part(&resource).to_string() } else { format!("{place}/{}", last_part(&resource)) };
        let seen = groups.entry((caller, operation, target, status)).or_insert((0, time.clone(), time.clone(), String::new()));
        seen.0 += 1;
        seen.1 = seen.1.clone().min(time.clone());
        seen.2 = seen.2.clone().max(time);
        if !why.is_empty() {
            seen.3 = why.chars().take(300).collect();
        }
    }
    let mut rows: Vec<((String, String, String, String), (usize, String, String, String))> = groups.into_iter().collect();
    // Failures first, then the newest.
    rows.sort_by(|a, b| (b.0 .3 == "Failed").cmp(&(a.0 .3 == "Failed")).then_with(|| b.1 .2.cmp(&a.1 .2)));
    let mut rows: Vec<Value> = rows
        .into_iter()
        .map(|((caller, operation, target, status), (times, first, last, why))| {
            json!({"operation": operation, "target": target, "result": status, "by": caller, "times": times,
                "first": format!("{first}Z"), "last": format!("{last}Z"), "why": why})
        })
        .collect();
    mark_still_off(&mut rows);
    rows
}

/// One line for each caller, the busiest first.
fn callers(operations: &[Value]) -> Vec<String> {
    #[derive(Default)]
    struct Work {
        kinds: [u64; 3],
        failed: u64,
        last: String,
        places: BTreeMap<String, u64>,
        names: BTreeMap<String, u64>,
    }
    let mut all: BTreeMap<&str, Work> = BTreeMap::new();
    for row in operations {
        let text = |key: &str| row[key].as_str().unwrap_or("");
        let (work, times) = (all.entry(text("by")).or_default(), row["times"].as_u64().unwrap_or(0));
        let name = text("operation").to_ascii_lowercase();
        work.kinds[if name.ends_with("/write") { 0 } else if name.ends_with("/delete") { 1 } else { 2 }] += times;
        work.failed += if text("result") == "Failed" { times } else { 0 };
        work.last = std::mem::take(&mut work.last).max(text("last").to_string());
        *work.places.entry(text("target").split('/').next().unwrap_or("").to_string()).or_default() += times;
        *work.names.entry(text("operation").trim_start_matches("Microsoft.").to_string()).or_default() += times;
    }
    let most = |counts: &BTreeMap<String, u64>| {
        let mut counts: Vec<(&String, &u64)> = counts.iter().collect();
        counts.sort_by(|a, b| b.1.cmp(a.1));
        counts.iter().take(4).map(|(name, n)| format!("{name} {n}")).collect::<Vec<_>>().join(", ")
    };
    let mut rows: Vec<(&str, Work)> = all.into_iter().collect();
    rows.sort_by_key(|(_, work)| std::cmp::Reverse(work.kinds.iter().sum::<u64>()));
    rows.iter()
        .map(|(caller, work)| {
            format!(
                "{} | writes {}, deletes {}, other actions {}, failed {} | last {} | in {} places, most in: {} | mostly: {}",
                if caller.is_empty() { "(no caller recorded)" } else { caller },
                work.kinds[0], work.kinds[1], work.kinds[2], work.failed, work.last, work.places.len(), most(&work.places), most(&work.names)
            )
        })
        .collect()
}

/// Answers of one subscription by their question. The lock lets one question at a time through.
type CostAnswers = std::sync::Arc<tokio::sync::Mutex<BTreeMap<String, (std::time::Instant, Value)>>>;
const COSTS_KEPT_FOR: Duration = Duration::from_secs(20 * 60);

/// The same question within one hour is the same one: the amounts are per day.
fn cost_key(body: &Value) -> String {
    let mut body = body.clone();
    for end in ["from", "to"] {
        if let Some(hour) = body["timePeriod"][end].as_str().and_then(|at| at.get(..13)).map(String::from) {
            body["timePeriod"][end] = Value::String(hour);
        }
    }
    body.to_string()
}

/// Groups and services are asked for together, so that both questions are one.
fn cost_groupings(by: &str) -> Vec<&str> {
    if matches!(by, "ResourceGroupName" | "ServiceName") { vec!["ResourceGroupName", "ServiceName"] } else { vec![by] }
}

fn cost_rows(answer: &Value, by: &str) -> Vec<(String, String, f64)> {
    let columns = answer["properties"]["columns"].as_array().map(Vec::as_slice).unwrap_or_default();
    let place = |name: &str| columns.iter().position(|c| c["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(name)));
    let (Some(cost), Some(name), Some(currency)) = (place("Cost"), place(if by == "Day" { "UsageDate" } else { by }), place("Currency")) else {
        return Vec::new();
    };
    let plain = |value: &Value| value.as_str().map_or_else(|| value.to_string(), String::from);
    let rows = answer["properties"]["rows"].as_array().into_iter().flatten();
    rows.filter_map(|row| Some((plain(&row[name]), plain(&row[currency]), row[cost].as_f64()?))).collect()
}

/// Sums by currency and name.
type CostSums = BTreeMap<(String, String), f64>;

/// This month up to now, the same days of last month, and the whole last month.
fn months(now: u64) -> [(String, String); 3] {
    let day_start = now - now % 86_400;
    let day: u64 = format_utc_rfc3339(now).get(8..10).and_then(|day| day.parse().ok()).unwrap_or(1);
    let this_start = day_start - (day - 1) * 86_400;
    let whole = last_month(now);
    let before_start = fdai_domain_core::anti_hallucination::parse_rfc3339_epoch_secs(&whole.0).map_or(0, |at| at.max(0).unsigned_abs());
    // Last month can be shorter than this one.
    let before_end = (before_start + (now - this_start)).min(this_start - 1);
    [
        (format_utc_rfc3339(this_start), format_utc_rfc3339(now)),
        (whole.0.clone(), format_utc_rfc3339(before_end)),
        whole,
    ]
}

/// The last complete days and as many days before them.
fn days_and_before(now: u64, days: u64) -> [(String, String); 2] {
    let end = (now - now % 86_400).saturating_sub(86_400);
    let start = end.saturating_sub(days * 86_400);
    let of = |from: u64, to: u64| (format_utc_rfc3339(from), format_utc_rfc3339(to.saturating_sub(1)));
    [of(start, end), of(start.saturating_sub(days * 86_400), start)]
}

/// One period without a subscription would look like a saving, so both have to be complete.
fn comparable(notes: &[&Vec<String>]) -> Result<(), String> {
    let missing: BTreeSet<&str> = notes.iter().copied().flatten().map(String::as_str).collect();
    if missing.is_empty() { Ok(()) } else { Err(format!("the periods cannot be compared: {}", missing.into_iter().collect::<Vec<_>>().join("; "))) }
}

/// One line for each name with both periods, the largest increase first and the decreases at the end.
fn change_lines(this: &CostSums, before: &CostSums, whole: Option<&CostSums>, (now_is, then_is): (&str, &str)) -> Vec<String> {
    let at = |sums: &CostSums, key: &(String, String)| sums.get(key).copied().unwrap_or(0.0);
    let mut lines = Vec::new();
    let currencies: BTreeSet<&String> = this.keys().chain(before.keys()).map(|(currency, _)| currency).collect();
    for currency in currencies {
        let names: BTreeSet<&(String, String)> = this.keys().chain(before.keys()).filter(|(c, _)| c == currency).collect();
        let sum = |sums: &CostSums| sums.iter().filter(|((c, _), _)| c == currency).map(|(_, amount)| amount).sum::<f64>();
        lines.push(format!(
            "all together: {now_is} {:.2} {currency}, {then_is} {:.2} {currency}, change {:+.2} {currency}{}",
            sum(this), sum(before), sum(this) - sum(before),
            whole.map(|whole| format!("; the whole last month {:.2} {currency}", sum(whole))).unwrap_or_default()
        ));
        let mut rows: Vec<(&str, f64, f64)> = names.iter().map(|key| (key.1.as_str(), at(this, key), at(before, key))).collect();
        rows.sort_by(|a, b| (b.1 - b.2).total_cmp(&(a.1 - a.2)));
        let edge = 15;
        let shown = rows.iter().enumerate().filter(|(i, _)| rows.len() <= 2 * edge || *i < edge || *i >= rows.len() - edge);
        for (_, (name, now, then)) in shown {
            let short = name.rsplit("/resourcegroups/").next().unwrap_or(name);
            let factor = if *then >= 0.01 { format!("{:+.0}%", (now - then) / then * 100.0) } else { String::from("new") };
            lines.push(format!("{} | {now_is} {now:.2} | {then_is} {then:.2} | change {:+.2} {currency} ({factor})", if short.is_empty() { "(without a name)" } else { short }, now - then));
        }
        if rows.len() > 2 * edge {
            lines.push(format!("{} more with smaller changes are left out", rows.len() - 2 * edge));
        }
    }
    lines
}

fn nameless(by: &str) -> &'static str {
    if by == "ResourceGroupName" { "(in no resource group: billed to the subscription itself, such as GitHub or a marketplace offer)" } else { "(without a name)" }
}

/// The time of a sum of costs and the words for it. Without them the sums of the calendar month before were
/// given as those of the last 30 days, and another resource came first.
fn cost_period(asked: &str, days: i64, now: u64) -> ((String, String), String) {
    let (time, name) = match asked {
        "this_month" => {
            let [this, ..] = months(now);
            (this, String::from("this calendar month up to now"))
        }
        "last_month" => (last_month(now), String::from("the calendar month before this one, which is not the last 30 days")),
        _ => ((format_utc_rfc3339(now.saturating_sub(days.unsigned_abs() * 86_400)), format_utc_rfc3339(now)), format!("the last {days} days")),
    };
    let day = |at: &str| at.get(..10).unwrap_or(at).to_string();
    let head = format!("period {} to {}: {name}. Give these dates with every sum", day(&time.0), day(&time.1));
    (time, head)
}

fn cost_lines(sums: &BTreeMap<(String, String), f64>, by: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let currencies: BTreeSet<&String> = sums.keys().map(|(currency, _)| currency).collect();
    for currency in currencies {
        let mut rows: Vec<(&String, f64)> = sums.iter().filter(|((c, _), _)| c == currency).map(|((_, name), sum)| (name, *sum)).collect();
        let total: f64 = rows.iter().map(|row| row.1).sum();
        if by != "Day" {
            rows.sort_by(|a, b| b.1.total_cmp(&a.1));
        }
        lines.push(format!("total {total:.2} {currency} in {} groups", rows.len()));
        let shown = rows.len().min(if by == "Day" { 90 } else { 25 });
        for (at, (name, sum)) in rows.iter().take(shown).enumerate() {
            let short = if by == "ResourceId" { name.rsplit("/resourcegroups/").next().unwrap_or(name) } else { name };
            let share = if total > 0.0 { sum / total * 100.0 } else { 0.0 };
            lines.push(format!("{} {} | {sum:.2} {currency} | {share:.1}%", at + 1, if short.is_empty() { nameless(by) } else { short }));
        }
        if shown < rows.len() {
            let rest: f64 = rows[shown..].iter().map(|row| row.1).sum();
            lines.push(format!("the other {} together | {rest:.2} {currency}", rows.len() - shown));
        }
    }
    lines
}

/// The first and the last address of a block of IPv4.
fn block(cidr: &str) -> Option<(u32, u32)> {
    let (address, bits) = cidr.split_once('/')?;
    let size = 32u32.checked_sub(bits.parse().ok()?)?;
    let first = u32::from(address.parse::<std::net::Ipv4Addr>().ok()?);
    let rest = if size == 32 { u32::MAX } else { (1 << size) - 1 };
    Some((first & !rest, first | rest))
}

/// The largest blocks that no subnet uses, at most six.
fn free_blocks(spaces: &[String], subnets: &[String]) -> Vec<String> {
    let mut used: Vec<(u32, u32)> = subnets.iter().filter_map(|s| block(s)).collect();
    used.sort_unstable();
    let mut free: Vec<(u32, String)> = Vec::new();
    for (first, last) in spaces.iter().filter_map(|s| block(s)) {
        let mut at = u64::from(first);
        let end = u64::from(last) + 1;
        let inside = used.iter().filter(|(from, to)| *from >= first && *to <= last);
        for (from, to) in inside.map(|(from, to)| (u64::from(*from), u64::from(*to) + 1)).chain([(end, end)]) {
            while at < from {
                // The largest block that starts here: limited by its alignment and by the gap.
                let bits = at.trailing_zeros().min((from - at).ilog2()).min(32);
                let address = std::net::Ipv4Addr::from(u32::try_from(at).unwrap_or(u32::MAX));
                free.push((32 - bits, format!("{address}/{}", 32 - bits)));
                at += 1 << bits;
            }
            at = at.max(to);
        }
    }
    free.sort();
    free.into_iter().take(6).map(|(_, cidr)| cidr).collect()
}

/// With names only these networks (or the networks of these groups) are told, and then with their subnets.
fn network_lines(rows: &[Value], names: &[&str]) -> Vec<String> {
    let asked = |row: &Value| names.is_empty() || names.iter().any(|n| [&row["name"], &row["resourceGroup"]].iter().any(|v| v.as_str().is_some_and(|v| v.eq_ignore_ascii_case(n))));
    let texts = |value: &Value| value.as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect::<Vec<_>>();
    let name = |row: &Value| format!("{} ({})", row["name"].as_str().unwrap_or(""), row["resourceGroup"].as_str().unwrap_or(""));
    let (mut lines, mut peerings, mut blocks) = (Vec::new(), Vec::new(), Vec::new());
    for row in rows {
        let spaces = texts(&row["spaces"]);
        let size = |cidr: &String| block(cidr).map_or(0, |(first, last)| u64::from(last - first) + 1);
        let subnets: Vec<String> = row["subnets"].as_array().into_iter().flatten().flat_map(|subnet| {
            let one = subnet["properties"]["addressPrefix"].as_str().map(String::from);
            one.into_iter().chain(texts(&subnet["properties"]["addressPrefixes"])).collect::<BTreeSet<_>>()
        }).collect();
        let free = spaces.iter().map(size).sum::<u64>().saturating_sub(subnets.iter().map(size).sum());
        let links = row["peerings"].as_array().map(Vec::as_slice).unwrap_or_default();
        if !asked(row) {
            blocks.extend(spaces.iter().filter_map(|space| Some((row, space.clone(), block(space)?))));
            continue;
        }
        lines.push(format!(
            "network {} | {} | {} | {} subnets | {free} addresses free for new subnets | {} peerings",
            name(row), row["location"].as_str().unwrap_or(""), spaces.join(", "), subnets.len(), links.len()
        ));
        if !names.is_empty() {
            for subnet in row["subnets"].as_array().into_iter().flatten() {
                let own = &subnet["properties"];
                let range = own["addressPrefix"].as_str().map_or_else(|| texts(&own["addressPrefixes"]).join(", "), String::from);
                let part = |label: &str, id: &Value| id.as_str().map_or_else(String::new, |id| format!(" | {label} {}", last_part(id)));
                lines.push(format!(
                    "subnet {} of {} | {range} | {} interfaces{}{}{}{}", subnet["name"].as_str().unwrap_or(""), row["name"].as_str().unwrap_or(""),
                    own["ipConfigurations"].as_array().map_or(0, Vec::len), part("NSG", &own["networkSecurityGroup"]["id"]), part("route table", &own["routeTable"]["id"]),
                    part("NAT gateway", &own["natGateway"]["id"]), part("delegated to", &own["delegations"][0]["properties"]["serviceName"])
                ));
            }
            lines.push(format!("free ranges of {}: {}", row["name"].as_str().unwrap_or(""), free_blocks(&spaces, &subnets).join(", ")));
        }
        for link in links {
            let state = link["properties"]["peeringState"].as_str().unwrap_or("unknown");
            let remote = link["properties"]["remoteVirtualNetwork"]["id"].as_str().unwrap_or("").to_ascii_lowercase();
            let known = rows.iter().find(|other| other["id"].as_str() == Some(remote.as_str()));
            peerings.push((state != "Connected" || known.is_none(), format!(
                "peering {} to {} | {state}{}", name(row), known.map_or_else(|| last_part(&remote).to_string(), name),
                if known.is_none() { " | the other network is not in the observed subscriptions or is gone" } else { "" }
            )));
        }
        blocks.extend(spaces.iter().filter_map(|space| Some((row, space.clone(), block(space)?))));
    }
    peerings.sort_by_key(|(bad, _)| !bad);
    let bad = peerings.iter().filter(|(bad, _)| *bad).count();
    let mut overlaps = Vec::new();
    for (at, (one, space, (first, last))) in blocks.iter().enumerate() {
        for (other, other_space, (from, to)) in &blocks[at + 1..] {
            if one["id"] != other["id"] && (asked(one) || asked(other)) && first <= to && from <= last {
                overlaps.push(format!("overlap {} {space} with {} {other_space}", name(one), name(other)));
            }
        }
    }
    let mut out = vec![format!("{}{} networks, {} peerings of which {bad} are not in order, {} overlaps of address spaces", if names.is_empty() { "" } else { "the named networks out of " }, rows.len(), peerings.len(), overlaps.len())];
    out.extend(overlaps.into_iter().take(60));
    out.extend(peerings.into_iter().map(|(_, line)| line).take(80));
    out.extend(lines);
    out
}

/// One resource group. A part that could not be read says so, and is not taken for "there is none".
fn group_lines(place: &Value, resources: &Result<Vec<Value>, String>, locks: &Result<Vec<Value>, String>, policies: &Result<Vec<Value>, String>) -> Vec<String> {
    let text = |value: &Value| value.as_str().unwrap_or("").to_string();
    let part = |what: &str, read: &Result<Vec<Value>, String>, line: &dyn Fn(&[Value]) -> String| match read {
        Ok(rows) if rows.is_empty() => format!("{what}: none, this was read completely"),
        Ok(rows) => format!("{what}: {}", line(rows)),
        Err(why) => format!("{what}: NOT READ, {}", why.chars().take(160).collect::<String>()),
    };
    let tags = text(&place["tags"]);
    vec![
        format!(
            "resource group {} | exists | location {} | subscription {}{}",
            text(&place["name"]), text(&place["location"]), text(&place["subscriptionId"]), if tags.is_empty() { String::new() } else { format!(" | tags {tags}") }
        ),
        part("locks", locks, &|rows| {
            rows.iter().map(|lock| format!("{} ({})", text(&lock["name"]), text(&lock["properties"]["level"]))).collect::<Vec<_>>().join(", ")
        }),
        part("policies that apply here, assigned here or above", policies, &|rows| {
            let names = rows.iter().map(|row| {
                let own = &row["properties"];
                let name = if own["displayName"].as_str().unwrap_or("").is_empty() { text(&row["name"]) } else { text(&own["displayName"]) };
                format!("{name}{}", if own["enforcementMode"] == "DoNotEnforce" { " (not enforced)" } else { "" })
            });
            format!("{}. {}. Whether one of them refuses a certain setting shows only when it is tried", rows.len(), names.collect::<Vec<_>>().join("; "))
        }),
        part("resources", resources, &|rows| {
            let mut kinds: BTreeMap<String, Vec<String>> = BTreeMap::new();
            for row in rows.iter().filter(|row| row["left_out"].is_null()) {
                kinds.entry(text(&row["type"])).or_default().push(text(&row["name"]));
            }
            let some = |names: &[String]| if names.len() > 12 { format!("{} and {} more", names[..12].join(", "), names.len() - 12) } else { names.join(", ") };
            format!("{}. {}", rows.len(), kinds.iter().map(|(kind, names)| format!("{kind} {}: {}", names.len(), some(names))).collect::<Vec<_>>().join("; "))
        }),
    ]
}

/// Where the traffic of a network leaves it: the address in the route, what holds it, and whether that runs.
/// A network whose appliance is switched off looks healthy in every other read.
fn way_out_lines(networks: &[Value], names: &[&str], routes: &[Value], holders: &[Value], machines: &[Value]) -> Vec<String> {
    let text = |row: &Value, key: &str| row[key].as_str().unwrap_or("").to_string();
    let asked = |row: &Value| names.is_empty() || ["name", "resourceGroup"].iter().any(|key| names.iter().any(|n| n.eq_ignore_ascii_case(row[*key].as_str().unwrap_or(""))));
    let mut ways: BTreeMap<(String, String), BTreeSet<String>> = BTreeMap::new();
    for network in networks.iter().filter(|row| asked(row)) {
        for subnet in network["subnets"].as_array().into_iter().flatten() {
            let table = subnet["properties"]["routeTable"]["id"].as_str().unwrap_or("").to_ascii_lowercase();
            for route in routes.iter().filter(|route| !table.is_empty() && text(route, "id") == table) {
                ways.entry((text(route, "hop"), text(route, "prefix"))).or_default().insert(text(network, "name"));
            }
        }
    }
    let machine = |id: &str| machines.iter().find(|m| text(m, "id") == id).map(|m| (format!("VM {} ({})", text(m, "name"), text(m, "resourceGroup")), text(m, "power")));
    let mut lines: Vec<(bool, String)> = Vec::new();
    for ((hop, prefix), used_by) in ways {
        let (mut parts, mut behind) = (Vec::new(), Vec::new());
        for holder in holders.iter().filter(|h| text(h, "address") == hop) {
            let kind = last_part(holder["type"].as_str().unwrap_or("")).trim_end_matches('s').to_string();
            parts.push(format!("{kind} {} ({})", text(holder, "name"), text(holder, "resourceGroup")));
            behind.extend(machine(&text(holder, "machine")));
            let pools = text(holder, "pools");
            let cards: BTreeSet<&str> = pools.split('"').filter(|part| part.contains("/networkinterfaces/")).filter_map(|part| part.split("/ipconfigurations").next()).collect();
            let of_card = |card: &str| holders.iter().find(|h| text(h, "id") == card).map(|h| text(h, "machine"));
            behind.extend(cards.into_iter().filter_map(of_card).filter_map(|id| machine(&id)));
        }
        let runs = |power: &String| power.eq_ignore_ascii_case("PowerState/running");
        let off = !behind.is_empty() && !behind.iter().any(|(_, power)| runs(power));
        let what = if parts.is_empty() { String::from("nothing that was found in the observed subscriptions") } else { parts.join(" or ") };
        let machines = behind.iter().map(|(name, power)| format!("{name} is {power}")).collect::<Vec<_>>().join(", ");
        lines.push((off, format!(
            "{}way out: {prefix} goes to {hop}, which is {what}{}{} | used by {} networks: {}",
            if off { "BROKEN NOW, " } else { "" },
            if machines.is_empty() { String::new() } else { format!(", behind it {machines}") },
            if off { ". While it is off, traffic to these addresses goes nowhere" } else { "" },
            used_by.len(), used_by.into_iter().collect::<Vec<_>>().join(", ")
        )));
    }
    lines.sort_by_key(|(off, _)| !off);
    lines.into_iter().map(|(_, line)| line).take(30).collect()
}

/// The names of the observed subscriptions. Each step of a look needs them and they hardly ever change,
/// so they are kept for a few minutes. What is observed is still decided anew for every request.
async fn names_of(reader: &Reader<'_>) -> Vec<Value> {
    const KEPT_FOR: Duration = Duration::from_secs(300);
    static KEPT: tokio::sync::RwLock<Option<(Instant, Vec<Value>)>> = tokio::sync::RwLock::const_new(None);
    let named = |names: &[Value]| {
        reader.scope.iter().all(|place| names.iter().any(|n| n["subscriptionId"].as_str().is_some_and(|id| id.eq_ignore_ascii_case(&place.subscription))))
    };
    if let Some((at, names)) = KEPT.read().await.as_ref() {
        if at.elapsed() < KEPT_FOR && named(names) {
            return names.clone();
        }
    }
    let query = "resourcecontainers | where type =~ 'microsoft.resources/subscriptions' | project subscriptionId, name";
    let names = reader.graph(query).await.map(|found| found.0).unwrap_or_default();
    if !names.is_empty() {
        *KEPT.write().await = Some((Instant::now(), names.clone()));
    }
    names
}

/// What FDAI observes, with the names of the subscriptions.
async fn scope_of(state: &AzureInventoryObserverState, base: &str, token: &str) -> Result<Vec<ReadScope>, String> {
    let ids = state.resolve_subscriptions(base, token).await?;
    let groups = scope_spec::rg_allowlist_map(&state.load_saved_scope_specs().await);
    let all: Vec<ReadScope> = ids.iter().map(|id| ReadScope { subscription: id.clone(), ..ReadScope::default() }).collect();
    let names = names_of(&Reader { base, token, scope: &all }).await;
    Ok(all
        .into_iter()
        .map(|place| {
            let known = names.iter().find(|n| n["subscriptionId"].as_str().is_some_and(|id| id.eq_ignore_ascii_case(&place.subscription)));
            ReadScope {
                name: known.and_then(|n| n["name"].as_str()).unwrap_or("").to_string(),
                groups: groups.get(&place.subscription.to_ascii_lowercase()).cloned().unwrap_or_default(),
                ..place
            }
        })
        .collect())
}

async fn read_all(state: &AzureInventoryObserverState, asked: &Asked, person: Option<&str>) -> Result<Value, (StatusCode, &'static str)> {
    if asked.reads.len() > MAX_READS || actors::too_many(&asked.who) {
        return Err((StatusCode::BAD_REQUEST, "too_many_reads"));
    }
    let token = state.acquire_cached_arm_token(false).await.map_err(|_| (StatusCode::BAD_GATEWAY, "azure_access_unavailable"))?;
    let base = state.config.arm_base_url.trim_end_matches('/');
    let scope = scope_of(state, base, &token).await.map_err(|_| (StatusCode::BAD_GATEWAY, "observed_scope_unavailable"))?;
    if scope.is_empty() {
        return Err((StatusCode::CONFLICT, "nothing_is_observed"));
    }
    let scope = within_choice(scope, &asked.subscriptions, &asked.groups);
    if scope.is_empty() {
        return Err((StatusCode::CONFLICT, "the_chosen_place_is_not_observed"));
    }
    let reader = Reader { base, token: &token, scope: &scope };
    let results = futures_util::future::join_all(asked.reads.iter().map(|read| async {
        match checked_read(read, &scope) {
            Ok(read) => reader.run_for(&read, person).await,
            Err(why) => json!({"title": read["title"], "kind": read["kind"], "ok": false, "error": why}),
        }
    }));
    let who = async {
        if asked.who.is_empty() { Value::Null } else { reader.actors(&asked.who).await }
    };
    let (results, who) = tokio::join!(results, who);
    Ok(json!({
        "who": who, "scope": scope.iter().map(ReadScope::to_json).collect::<Vec<_>>(), "results": results,
        "read_at": format_utc_rfc3339_now(), "execution_authority": false,
    }))
}

pub(super) async fn handle_azure_read(
    State(state): State<AzureInventoryObserverState>,
    headers: HeaderMap,
    Json(asked): Json<Asked>,
) -> Response {
    if let Err(refused) = crate::effect_observation_gateway::require_internal_reader(&headers).await {
        return refused;
    }
    let person = headers.get(denied_reads::PERSON_HEADER).and_then(|value| value.to_str().ok()).filter(|token| denied_reads::is_for_azure(token));
    match read_all(&state, &asked, person).await {
        Ok(found) => json_no_store(StatusCode::OK, found),
        Err((status, code)) => json_no_store(status, json!({"error": code, "execution_authority": false})),
    }
}

/// The place of a resource that was asked by its name. The log needs one full id.
fn the_one(name: &str, mut ids: Vec<String>) -> Result<String, String> {
    match ids.len() {
        // A deleted resource is still in the log, only not under its name.
        0 => Err(format!("no observed resource has the name {name} now. If it was deleted, read its resource group with \"group\" instead")),
        1 => Ok(ids.remove(0)),
        many => Err(format!("{many} resources have the name {name}. Use one full id: {}", ids.iter().take(3).cloned().collect::<Vec<_>>().join(" or "))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_only_takes_places_away() {
        let place = |id: &str, groups: &[&str]| ReadScope { subscription: id.into(), name: id.into(), groups: groups.iter().map(ToString::to_string).collect() };
        let all = || vec![place("A", &[]), place("b", &["rg-1", "rg-2"])];
        let texts = |items: &[&str]| items.iter().map(ToString::to_string).collect::<Vec<_>>();
        assert_eq!(within_choice(all(), &[], &[]), all());
        assert_eq!(within_choice(all(), &texts(&["a"]), &[]), [place("A", &[])]);
        assert_eq!(within_choice(all(), &[], &texts(&["RG-1", "rg-9"])), [place("A", &["RG-1", "rg-9"]), place("b", &["RG-1"])]);
        assert!(within_choice(all(), &texts(&["b"]), &texts(&["rg-9"])).is_empty());
        assert!(within_choice(all(), &texts(&["c"]), &[]).is_empty());
    }

    #[test]
    fn the_steps_of_one_operation_count_once_with_its_result() {
        let event = |correlation: &str, status: &str, time: &str| json!({
            "correlationId": correlation, "status": {"value": status}, "eventTimestamp": time, "caller": "ann",
            "operationName": {"value": "Microsoft.Compute/virtualMachines/start/action"},
            "resourceId": "/subscriptions/s/resourceGroups/rg/providers/Microsoft.Compute/virtualMachines/vm-a", "properties": {"statusMessage": "no capacity"}});
        let events = [
            event("1", "Succeeded", "2026-12-28T01:01:00.1Z"), event("1", "Started", "2026-12-28T01:00:00Z"),
            event("2", "Succeeded", "2026-12-28T03:00:00Z"), event("3", "Failed", "2026-12-28T02:00:00Z"),
        ];
        let rows = operations(&events, false);
        assert_eq!((rows.len(), &rows[0]["result"], &rows[0]["times"]), (2, &json!("Failed"), &json!(1)));
        assert_eq!((&rows[1]["times"], &rows[1]["first"], &rows[1]["target"]), (&json!(2), &json!("2026-12-28T01:01:00Z"), &json!("rg/vm-a")));
        assert_eq!(operations(&events, true).len(), 1);
    }

    #[test]
    fn what_is_still_off_comes_first() {
        let row = |operation: &str, target: &str, last: &str| json!({"operation": format!("Microsoft.Compute/virtualMachines/{operation}/action"), "target": target,
            "result": "Succeeded", "by": "ann", "times": 1, "first": last, "last": last});
        let mut rows = vec![row("deallocate", "rg/vm-a", "2026-12-28T01:00:00Z"), row("deallocate", "rg/vm-b", "2026-12-28T01:00:00Z"), row("start", "RG/VM-A", "2026-12-28T02:00:00Z")];
        mark_still_off(&mut rows);
        assert_eq!((&rows[0]["now"], &rows[1]["now"], &rows[2]["now"]), (&Value::Null, &json!(STILL_OFF), &Value::Null));
        // More than fits: thousands of newer restarts do not push it out.
        rows.extend((0..900).map(|n| row("restart", &format!("rg-{n}/{}", "x".repeat(60)), "2026-12-28T05:00:00Z")));
        let lines = activity_lines(&rows);
        assert!(lines[1].contains("rg/vm-b") && lines[1].contains(STILL_OFF), "{}", lines[1]);
    }

    #[test]
    fn the_previous_revision_stands_second() {
        let row = |n: usize| json!({"name": format!("app--{n}"), "properties": {"createdTime": format!("2026-12-{n:02}T00:00:00+00:00"), "active": n == 12, "template": {"containers": [{"name": "x".repeat(900)}]}}});
        let rows = newest_first(&(1..=12).map(row).collect::<Vec<_>>());
        let (lines, shown) = row_lines(&rows, MAX_CHARS);
        assert!(shown == 12 && lines[1].contains("app--11") && !lines[1].contains("containers"), "{}", lines[1]);
        assert!(newest_first(&[row(1), row(2)])[1]["properties"]["template"].is_object());
    }

    #[test]
    fn costs_are_summed_ranked_and_shared_out() {
        let answer = json!({"properties": {"columns": [{"name": "Cost"}, {"name": "ResourceGroupName"}, {"name": "Currency"}],
            "rows": [[1.0, "rg-a", "USD"], [2.0, "rg-b", "USD"], [1.0, "rg-a", "USD"]]}});
        let mut sums = BTreeMap::new();
        for (name, currency, amount) in cost_rows(&answer, "ResourceGroupName") {
            *sums.entry((currency, name)).or_default() += amount * if amount > 1.5 { 3.0 } else { 1.0 };
        }
        assert_eq!(cost_lines(&sums, "ResourceGroupName"), ["total 8.00 USD in 2 groups", "1 rg-b | 6.00 USD | 75.0%", "2 rg-a | 2.00 USD | 25.0%"]);
    }

    #[test]
    fn overlaps_and_broken_peerings_are_found_here() {
        let network = |name: &str, space: &str, peerings: Value| json!({"id": name, "name": name, "resourceGroup": "rg", "location": "krc", "spaces": [space],
            "subnets": [{"properties": {"addressPrefix": space.replace("/16", "/24")}}], "peerings": peerings});
        let peering = json!([{"properties": {"peeringState": "Disconnected", "remoteVirtualNetwork": {"id": "B"}}}]);
        let lines = network_lines(&[network("a", "10.0.0.0/16", peering), network("b", "10.0.4.0/24", json!([])), network("c", "10.1.0.0/16", json!([]))], &[]);
        assert_eq!(lines[0], "3 networks, 1 peerings of which 1 are not in order, 1 overlaps of address spaces");
        assert_eq!(lines[1], "overlap a (rg) 10.0.0.0/16 with b (rg) 10.0.4.0/24");
        assert_eq!(lines[2], "peering a (rg) to b (rg) | Disconnected");
        assert!(lines[3].contains("65280 addresses free"), "{}", lines[3]);
        let one = network_lines(&[network("a", "10.0.0.0/16", json!([])), network("c", "10.1.0.0/16", json!([]))], &["A"]);
        assert!(one.iter().any(|l| l.contains("| 10.0.0.0/24 |")) && !one.iter().any(|l| l.contains("network c")), "{one:?}");
        assert!(one.last().is_some_and(|l| l.starts_with("free ranges of a: 10.0.128.0/17, 10.0.64.0/18")), "{one:?}");
        assert_eq!(free_blocks(&["10.0.0.0/24".into()], &["10.0.0.0/27".into(), "10.0.0.64/26".into()]), ["10.0.0.128/25", "10.0.0.32/27"]);
        assert_eq!((block("0.0.0.0/0"), block("10.0.0.0/33"), block("x/8")), (Some((0, u32::MAX)), None, None));
    }

    #[test]
    fn a_group_tells_what_was_not_read() {
        let place = json!({"name": "rg", "location": "krc", "subscriptionId": "s", "tags": ""});
        let vm = json!({"name": "vm-a", "type": "microsoft.compute/virtualmachines"});
        let policy = json!({"name": "x", "properties": {"displayName": "Deny public", "enforcementMode": "Default"}});
        let lines = group_lines(&place, &Ok(vec![vm]), &Ok(Vec::new()), &Err(String::from("HTTP 403")));
        assert_eq!(lines[0], "resource group rg | exists | location krc | subscription s");
        assert!(lines[1] == "locks: none, this was read completely" && lines[2].contains("NOT READ, HTTP 403"), "{lines:?}");
        assert_eq!(lines[3], "resources: 1. microsoft.compute/virtualmachines 1: vm-a");
        assert!(group_lines(&place, &Ok(Vec::new()), &Ok(Vec::new()), &Ok(vec![policy]))[2].contains("above: 1. Deny public. Whether"));
    }

    #[test]
    fn a_way_out_that_is_switched_off_is_seen() {
        let network = |name: &str, table: &str| json!({"name": name, "resourceGroup": "rg", "subnets": [{"properties": {"routeTable": {"id": table}}}]});
        let networks = [network("a", "/T1"), network("b", "/t2"), network("c", "")];
        let routes = [json!({"id": "/t1", "prefix": "0.0.0.0/0", "hop": "10.0.0.9"}), json!({"id": "/t2", "prefix": "0.0.0.0/0", "hop": "10.1.0.4"})];
        let nic = "/s/providers/microsoft.network/networkinterfaces/nic";
        let holders = [
            json!({"id": "/lb", "name": "lb", "resourceGroup": "hub", "type": "microsoft.network/loadbalancers", "address": "10.0.0.9", "pools": format!("[{{\"id\":\"{nic}/ipconfigurations/one\"}}]")}),
            json!({"id": nic, "name": "nic", "resourceGroup": "hub", "type": "microsoft.network/networkinterfaces", "address": "10.0.0.5", "machine": "/vm"}),
            json!({"id": "/fw", "name": "fw", "resourceGroup": "hub", "type": "microsoft.network/azurefirewalls", "address": "10.1.0.4"}),
        ];
        let vm = |power: &str| [json!({"id": "/vm", "name": "gate", "resourceGroup": "hub", "power": power})];
        let lines = way_out_lines(&networks, &[], &routes, &holders, &vm("PowerState/deallocated"));
        assert!(lines[0].starts_with("BROKEN NOW, way out: 0.0.0.0/0 goes to 10.0.0.9, which is loadbalancer lb (hub), behind it VM gate (hub) is PowerState/deallocated"), "{lines:?}");
        assert!(lines[1].starts_with("way out") && lines[1].contains("azurefirewall fw (hub) | used by 1 networks: b"), "{lines:?}");
        let running = way_out_lines(&networks, &["A"], &routes, &holders, &vm("PowerState/running"));
        assert!(running.len() == 1 && !running[0].contains("BROKEN"), "{running:?}");
    }

    #[test]
    fn a_list_of_quotas_is_complete_and_short() {
        let row = |name: &str, now: i64, limit: i64| json!({"name": {"value": name, "localizedValue": name}, "currentValue": now, "limit": limit});
        let lines = quota_lines(&[row("A", 0, 10), row("B", 16, 100), row("C", 0, 10), row("D", 0, 0)]).expect("quotas");
        assert_eq!(lines, ["B: 16 of 100 used, 84 left", "nothing used, all 10 left: A, C", "limit 0, none can be created: D"]);
        assert_eq!(quota_lines(&[json!({"name": "x"})]), None);
    }

    #[test]
    fn the_last_month_is_given_in_days() {
        // 2026-03-01T00:00:10Z
        assert_eq!(last_month(1_772_323_210), ("2026-02-01T00:00:00Z".into(), "2026-02-28T23:59:59Z".into()));
    }

    #[test]
    fn an_error_says_where_the_query_is_wrong() {
        let query = "resources\n| extend kind = tolower(type)";
        let why = r#"ARM HTTP 400 Bad Request: {"error":{"code":"BadRequest","message":"Please provide below info","details":[{"code":"InvalidQuery","message":"Query is invalid."},
            {"code":"ParserFailure","message":"ParserFailure","additionalProperties":{"characterPositionInLine":14,"line":2,"token":"="}}]}}"#;
        assert_eq!(plain_error(why, query), "the query is not valid. ParserFailure at '=' near: | extend kind = tolower(type)");
        assert_eq!(plain_error(r#"HTTP 404: {"error":{"code":"ResourceGroupNotFound","message":"rg-x could not be found."}}"#, ""), "ResourceGroupNotFound: rg-x could not be found.");
        assert_eq!(plain_error("no answer in time", ""), "no answer in time");
        let lost = r#"HTTP 400: {"error":{"code":"BadRequest","details":[{"code":"InvalidQuery","message":"Query is invalid."},{"code":"Operator_FailedToResolveEntity","message":"'join' operator: Failed to resolve column named 'rid'"}]}}"#;
        let said = plain_error(lost, "resources");
        assert!(said.contains("column named 'rid'. A column behind on must exist") && said.len() < 500, "{said}");
    }

    #[test]
    fn a_long_history_shows_what_matters_and_counts_the_rest() {
        let row = |operation: &str, target: String, last: &str| json!({"operation": operation, "target": target, "result": "Succeeded", "by": "ann", "times": 1,
            "first": last, "last": last, "why": ""});
        let mut rows: Vec<Value> = (0..400).map(|i| row("Microsoft.App/containerApps/listSecrets/action", format!("rg-{}/app-{i}", i % 7), "2026-12-28T10:00:00Z")).collect();
        rows.extend((0..9).map(|i| row("Microsoft.Compute/disks/delete", format!("rg-x/disk-{i}"), "2026-12-28T09:00:00Z")));
        rows.push(row("Microsoft.Compute/virtualMachines/deallocate/action", String::from("rg-hub/vm-hub"), "2026-12-28T08:00:00Z"));
        let lines = activity_lines(&rows);
        assert!(lines[1].contains("rg-hub/vm-hub"), "{}", lines[1]);
        assert!(lines[2].contains("disk-0") && lines[2].contains("and 6 more") && lines[2].contains("times: 9"), "{}", lines[2]);
        assert_eq!(lines[3], "all other 400 operations, counted by group and person:");
        assert_eq!(lines.len(), 4 + 7);
    }

    #[test]
    fn each_holder_of_a_role_counts_once_with_its_widest_right_first() {
        let assignment = |id: &str, role: &str, who: &str, scope: &str| json!({"id": id, "properties": {"roleDefinitionId": format!("/x/{role}"), "principalId": who, "principalType": "User", "scope": scope, "createdOn": "2026-08-24T05:49:57Z"}});
        let all = [
            assignment("1", "r-c", "bob", "/subscriptions/s/resourceGroups/rg-a"), assignment("2", "r-c", "bob", "/subscriptions/s/resourceGroups/rg-b"),
            assignment("3", "r-o", "ann", "/providers/Microsoft.Management/managementGroups/mg"), assignment("3", "r-o", "ann", "/providers/Microsoft.Management/managementGroups/mg"),
            assignment("4", "r-r", "eve", "/subscriptions/s"),
        ];
        let roles = [("r-o", "Owner"), ("r-c", "Contributor"), ("r-r", "Reader")].map(|(a, b)| (a.to_string(), b.to_string())).into();
        let holders = [(String::from("bob"), String::from("identity of app"))].into();
        let lines = access_lines(&all, &roles, &holders, &["owner", "Contributor"]);
        assert!(lines[0].starts_with("4 role assignments") && lines[0].contains("Contributor 2, Owner 1, Reader 1"), "{}", lines[0]);
        assert!(lines[1].starts_with("holders below, each counted once where its right is widest: Owner 1 on a management group, Contributor 1 on a resource group. ") && lines[1].contains("holds for every subscription"), "{}", lines[1]);
        assert_eq!(lines[2], "Owner | User ann | name only in Microsoft Entra ID | on management group mg | newest from 2026-08-24");
        assert_eq!(lines[3], "Contributor | User bob | identity of app | on resource group rg-a, resource group rg-b | newest from 2026-08-24");
        assert_eq!(lines.len(), 4);
    }

    #[test]
    fn an_end_date_comes_first_and_none_is_told_too() {
        let undated = [(String::from("secrets of vault v"), vec![String::from("a"), String::from("b")])].into();
        let lines = expiry_lines(vec![(String::from("2027-02-01"), String::from("late")), (String::from("2026-12-01"), String::from("over"))], &undated, "2026-12-29");
        assert_eq!(lines, ["2 with an end date, of which 1 already ended; 2 without an end date", "ends 2026-12-01 | over", "ends 2027-02-01 | late", "no end date | secrets of vault v | 2 | a, b"]);
    }

    #[tokio::test]
    async fn nobody_reads_without_signing_in() {
        let answer = handle_azure_read(State(AzureInventoryObserverState::from_env()), HeaderMap::new(), Json(Asked::default())).await;
        assert!(matches!(answer.status().as_u16(), 401 | 403), "{}", answer.status());
    }

    /// Reads the real Azure with the signed-in developer. Set `FDAI_AZURE_READ_ASK` to the request.
    #[tokio::test]
    #[ignore = "needs a database and an Azure sign-in"]
    async fn a_real_azure_answers() {
        let Ok(ask) = std::env::var("FDAI_AZURE_READ_ASK") else {
            println!("skipped: FDAI_AZURE_READ_ASK is not set");
            return;
        };
        let asked: Asked = serde_json::from_str(&ask).expect("json");
        let found = read_all(&AzureInventoryObserverState::from_env(), &asked, None).await;
        println!("{}", serde_json::to_string_pretty(&found.expect("read")).expect("json"));
    }

    #[test]
    fn each_caller_gets_one_line_with_its_work() {
        let row = |by: &str, operation: &str, target: &str, result: &str, times: u64, last: &str| json!({"by": by, "operation": operation, "target": target, "result": result, "times": times, "last": last});
        let lines = callers(&[
            row("robot", "Microsoft.App/containerApps/write", "rg-a/app", "Succeeded", 5, "2026-12-28T01:00:00Z"),
            row("robot", "Microsoft.App/containerApps/delete", "rg-b/app", "Failed", 2, "2026-12-28T03:00:00Z"),
            row("person", "Microsoft.Compute/virtualMachines/start/action", "rg-a/vm", "Succeeded", 1, "2026-12-28T02:00:00Z"),
        ]);
        assert_eq!(lines.len(), 2);
        assert!(lines[0].starts_with("robot | writes 5, deletes 2, other actions 0, failed 2 | last 2026-12-28T03:00:00Z | in 2 places, most in: rg-a 5, rg-b 2"), "{}", lines[0]);
        assert!(lines[1].starts_with("person | writes 0, deletes 0, other actions 1, failed 0"), "{}", lines[1]);
    }

    #[test]
    fn a_month_is_compared_with_the_same_days_of_the_month_before() {
        let at = |text: &str| fdai_domain_core::anti_hallucination::parse_rfc3339_epoch_secs(text).unwrap().unsigned_abs();
        let [this, before, whole] = months(at("2026-12-10T06:00:00Z"));
        assert_eq!((this.0.as_str(), before.0.as_str(), before.1.as_str()), ("2026-12-01T00:00:00Z", "2026-11-01T00:00:00Z", "2026-11-10T06:00:00Z"));
        assert_eq!(whole.1, "2026-11-30T23:59:59Z");
        // The 31st has no partner in a month of 30 days.
        assert_eq!(months(at("2026-12-31T06:00:00Z"))[1].1, "2026-11-30T23:59:59Z");

        let of = |rows: &[(&str, f64)]| rows.iter().map(|(name, sum)| ((String::from("USD"), (*name).to_string()), *sum)).collect::<CostSums>();
        let (this, before, whole) = (of(&[("Models", 100.0), ("Machines", 50.0)]), of(&[("Machines", 80.0), ("Models", 10.0)]), of(&[("Machines", 90.0), ("Models", 12.0)]));
        let lines = change_lines(&this, &before, Some(&whole), ("this month", "same days of last month"));
        assert!(lines[0].contains("this month 150.00 USD, same days of last month 90.00 USD, change +60.00 USD; the whole last month 102.00 USD"), "{}", lines[0]);
        assert_eq!(lines[1], "Models | this month 100.00 | same days of last month 10.00 | change +90.00 USD (+900%)");
        assert!(lines[2].starts_with("Machines") && lines[2].ends_with("change -30.00 USD (-38%)"), "{}", lines[2]);

        let [week, earlier] = days_and_before(at("2026-12-30T06:00:00Z"), 7);
        assert_eq!((week.0.as_str(), week.1.as_str()), ("2026-12-22T00:00:00Z", "2026-12-28T23:59:59Z"));
        assert_eq!((earlier.0.as_str(), earlier.1.as_str()), ("2026-12-15T00:00:00Z", "2026-12-21T23:59:59Z"));
        let lines = change_lines(&this, &before, None, ("these days", "the days before"));
        assert_eq!(lines[0], "all together: these days 150.00 USD, the days before 90.00 USD, change +60.00 USD");
        assert!(comparable(&[&Vec::new()]).is_ok() && comparable(&[&Vec::new(), &vec![String::from("x was not read")]]).is_err());
    }

    #[test]
    fn costs_by_group_and_by_service_are_one_question_within_an_hour() {
        let ask = |by: &str, to: &str| cost_key(&json!({"dataset": {"grouping": cost_groupings(by)}, "timePeriod": {"from": "2026-12-01T00:00:00Z", "to": to}}));
        assert_eq!(ask("ResourceGroupName", "2026-12-30T04:01:00Z"), ask("ServiceName", "2026-12-30T04:59:00Z"));
        assert_ne!(ask("ServiceName", "2026-12-30T04:01:00Z"), ask("ServiceName", "2026-12-30T05:01:00Z"));
        assert_ne!(ask("ServiceName", "2026-12-30T04:01:00Z"), ask("ResourceId", "2026-12-30T04:01:00Z"));
        assert_eq!(cost_key(&json!({"timeframe": "MonthToDate"})), cost_key(&json!({"timeframe": "MonthToDate"})));
        let answer = json!({"properties": {"columns": [{"name": "Cost"}, {"name": "ResourceGroupName"}, {"name": "ServiceName"}, {"name": "Currency"}],
            "rows": [[2.0, "rg-a", "VM", "USD"], [3.0, "rg-a", "Disk", "USD"]]}});
        assert_eq!(cost_rows(&answer, "ResourceGroupName").iter().map(|row| row.2).sum::<f64>(), 5.0);
        assert_eq!(cost_rows(&answer, "ServiceName")[1].0, "Disk");
        let sums = CostSums::from([((String::from("USD"), String::new()), 5.0)]);
        assert!(cost_lines(&sums, "ResourceGroupName")[1].starts_with("1 (in no resource group") && cost_lines(&sums, "ServiceName")[1].starts_with("1 (without a name)"));
    }

    #[test]
    fn versions_of_kubernetes_are_one_line_each_without_their_upgrades() {
        let one = |version: &str, plans: &[&str], patches: &[&str]| json!({"version": version, "capabilities": {"supportPlan": plans}, "isDefault": version == "1.35",
            "patchVersions": patches.iter().map(|p| ((*p).to_string(), json!({"upgrades": ["9.9.9"]}))).collect::<serde_json::Map<_, _>>()});
        let lines = version_lines(&json!({"values": [one("1.9", &["AKSLongTermSupport"], &["1.9.2", "1.9.10"]), one("1.35", &["KubernetesOfficial", "AKSLongTermSupport"], &["1.35.1"])]})).unwrap();
        assert_eq!(lines, ["1.35 | support plans KubernetesOfficial and AKSLongTermSupport, default for new clusters | patches, newest first: 1.35.1",
            "1.9 | support plans AKSLongTermSupport | patches, newest first: 1.9.10, 1.9.2"]);
        assert_eq!(version_lines(&json!({"name": "x"})), None);
    }

    #[test]
    fn a_rank_over_a_type_counts_what_it_does_not_show() {
        let one = |name: usize, points: Vec<(String, f64)>| Series { resource: format!("app-{name}"), metric: String::from("Cpu"), unit: String::from("Percent"), points, ..Series::default() };
        let mut series: Vec<Series> = (0..25_u32).map(|i| one(i as usize, vec![(String::from("2026-12-28T01:00"), f64::from(100 - i))])).collect();
        series.push(one(99, Vec::new()));
        let lines = ranks_of_type(&series, "Average", "microsoft.app/containerapps", 26);
        assert_eq!(lines[1], "Cpu: 25 with values, 1 without (switched off, not used or not measured)");
        assert!(lines[2].starts_with("1 app-0 | Cpu (Percent) | mean 100"), "{}", lines[2]);
        assert_eq!(lines.last().unwrap(), "the other 5 are all lower than number 20");
    }

    #[test]
    fn a_machine_that_networks_need_stands_before_the_other_stops() {
        let row = |target: &str, now: &str| json!({"operation": "Microsoft.Compute/virtualMachines/deallocate/action", "target": target, "now": now});
        let off = still_off(&[row("rg/VM-Hub", STILL_OFF), row("rg/vm-test", STILL_OFF), row("rg/vm-back", "")]);
        assert_eq!(off, BTreeSet::from([String::from("vm-hub"), String::from("vm-test")]));
        let networks = [
            String::from("BROKEN NOW, way out: 0.0.0.0/0 goes to 10.0.0.4, behind it VM vm-hub (rg) is PowerState/deallocated | used by 12 networks: a"),
            String::from("way out: 0.0.0.0/0 goes to 10.0.0.9, behind it VM vm-other (rg) is PowerState/running | used by 1 networks: b"),
        ];
        let lines = needed_lines(&off, &networks);
        assert_eq!((lines.len(), &lines[1]), (2, &networks[0]));
        assert!(needed_lines(&BTreeSet::from([String::from("vm-test")]), &networks).is_empty());
    }

    #[test]
    fn a_name_for_the_activity_log_must_mean_one_resource() {
        assert_eq!(the_one("a", vec![String::from("/s/a")]).expect("one"), "/s/a");
        assert!(the_one("a", Vec::new()).expect_err("none").contains("\"group\""));
        assert!(the_one("a", vec![String::from("/s/a"), String::from("/t/a")]).expect_err("two").contains("/s/a or /t/a"));
    }

    #[test]
    fn a_sum_of_costs_names_its_days() {
        let now = 1_772_323_210; // 2026-03-01
        let head = |asked: &str| cost_period(asked, 30, now).1;
        assert!(head("last_month").starts_with("period 2026-02-01 to 2026-02-28: the calendar month before"));
        assert!(head("this_month").starts_with("period 2026-03-01 to 2026-03-01: this calendar month"));
        assert!(head("days").starts_with("period 2026-01-30 to 2026-03-01: the last 30 days"));
    }
}
