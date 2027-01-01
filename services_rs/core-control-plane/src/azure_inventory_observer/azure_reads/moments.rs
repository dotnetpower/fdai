// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What happened around one moment: releases beside the time when errors began, and the same measured values
//! before and after a change. Everything is counted here, so that no model has to compare two long lists.

use super::backends::Part;
use super::*;
use fdai_domain_core::anti_hallucination::parse_rfc3339_epoch_secs;

const APPS: [&str; 2] = ["/microsoft.app/containerapps/", "/microsoft.web/sites/"];
const SHOWN_RELEASES: usize = 15;
const SHOWN_STARTS: usize = 3;
/// What is worth comparing first. Azure decides which of them a type has.
const USEFUL: [&str; 34] = [
    "Requests", "TotalRequests", "RequestCount", "Http5xx", "Http4xx", "FailedRequests", "ResponseTime", "HttpResponseTime", "ApplicationGatewayTotalTime", "TotalLatency",
    "UnhealthyHostCount", "RestartCount", "Replicas", "FunctionExecutionCount", "CpuPercentage", "CpuTime", "Percentage CPU", "node_cpu_usage_percentage", "cpu_percent",
    "MemoryPercentage", "WorkingSetBytes", "MemoryWorkingSet", "Available Memory Percentage", "node_memory_working_set_percentage", "memory_percent", "active_connections", "connections_failed",
    "connection_failed", "storage_percent", "Transactions", "Availability", "SuccessE2ELatency", "VM Uncached IOPS Consumed Percentage", "usedmemorypercentage",
];
const COMPARED: usize = 9;
/// How long the values of a minute take to arrive, in seconds.
const LATE: u64 = 180;

fn epoch(at: &str) -> Option<u64> {
    parse_rfc3339_epoch_secs(at).and_then(|secs| u64::try_from(secs).ok())
}

/// The start of an interval, as a metric names it.
fn start_of(at: &str) -> u64 {
    epoch(&format!("{at}:00Z")).unwrap_or(0)
}

fn korea(secs: u64) -> String {
    in_korea(&format_utc_rfc3339(secs)[..16])
}

/// One version that went live.
#[derive(Debug, Clone)]
struct Release {
    at: u64,
    said: String,
}

/// When errors began: a value far above the usual one after a quiet time. One bad interval is enough, a few
/// single errors are not.
fn starts(points: &[(u64, f64)], step: u64) -> Vec<(u64, f64, f64)> {
    let mut values: Vec<f64> = points.iter().map(|p| p.1).collect();
    values.sort_by(f64::total_cmp);
    let usual = values.get(values.len() / 2).copied().unwrap_or(0.0);
    let limit = (usual * 4.0 + 1.0).max(5.0);
    let (mut last_bad, mut out): (Option<u64>, Vec<(u64, f64, f64)>) = (None, Vec::new());
    for (at, value) in points.iter().filter(|(_, value)| *value >= limit) {
        if last_bad.is_none_or(|last| at.saturating_sub(last) > step * 3) {
            out.push((*at, *value, usual));
        } else if let Some(now) = out.last_mut() {
            now.1 = now.1.max(*value);
        }
        last_bad = Some(*at);
    }
    out
}

/// A missing interval of an error count is a quiet one, so it has to be there to count as usual.
fn filled(parts: &[Part], (from, to): (u64, u64), step: u64) -> Vec<(u64, f64)> {
    let mut all: BTreeMap<u64, f64> = (from / step..to / step).map(|n| (n * step, 0.0)).collect();
    for (at, value) in parts.iter().flat_map(|part| &part.points) {
        *all.entry(start_of(at) / step * step).or_default() += value;
    }
    all.into_iter().collect()
}

fn start_lines(starts: &[(u64, f64, f64)], releases: &[Release], step: u64) -> Vec<String> {
    let minutes = step / 60;
    starts.iter().rev().take(SHOWN_STARTS).map(|(at, peak, usual)| {
        // The value belongs to an interval, so a release inside it can still be the earlier one.
        let before = releases.iter().filter(|one| one.at < at + step).max_by_key(|one| one.at);
        let near = match before {
            Some(one) if one.at >= *at => format!("the newest release before or in this interval went live at {}: {}", korea(one.at), one.said),
            Some(one) => format!("the newest release before it went live {} earlier, at {}: {}", long(at - one.at), korea(one.at), one.said),
            None => String::from("no release is known before it"),
        };
        format!("errors began at {} (Korean time), up to {} in {minutes} minutes, usual {}. {near}", korea(*at), round(*peak), round(*usual))
    }).collect()
}

fn long(secs: u64) -> String {
    match secs / 60 {
        m if m < 120 => format!("{m} minutes"),
        m if m < 2_880 => format!("{} hours", m / 60),
        m => format!("{} days", m / 1_440),
    }
}

fn revision(row: &Value) -> Option<Release> {
    let own = &row["properties"];
    let text = |value: &Value| value.as_str().unwrap_or("").to_string();
    let images: Vec<String> = own["template"]["containers"].as_array().into_iter().flatten().map(|one| last_part(one["image"].as_str().unwrap_or("")).to_string()).collect();
    let traffic = own["trafficWeight"].as_i64().unwrap_or(0);
    Some(Release {
        at: epoch(own["createdTime"].as_str()?)?,
        said: format!("revision {} with {}, {}, {} % of the traffic now, {}{}", text(&row["name"]), images.join(" and "), if own["active"] == true { "active" } else { "not active" }, traffic, text(&own["healthState"]),
            own["provisioningError"].as_str().filter(|why| !why.is_empty()).map(|why| format!(", error: {}", why.chars().take(200).collect::<String>())).unwrap_or_default()),
    })
}

/// The writes of the resource itself, each once. An application that keeps one revision drops the earlier ones,
/// so only the activity log still knows when they went live.
fn writes(events: &[Value], id: &str) -> Vec<Release> {
    let text = |value: &Value| value.as_str().unwrap_or("").to_string();
    let mut single: BTreeMap<String, Release> = BTreeMap::new();
    for event in events {
        let operation = text(&event["operationName"]["value"]).to_ascii_lowercase();
        let is_own = text(&event["resourceId"]).eq_ignore_ascii_case(id);
        let kind = ["/sites/write", "/containerapps/write", "/slotsswap/action", "/sites/publish/action", "/sites/config/write"].into_iter().find(|end| operation.ends_with(end));
        let (Some(kind), true, Some(at)) = (kind, is_own, epoch(&text(&event["eventTimestamp"]))) else { continue };
        let what = match kind { "/slotsswap/action" => "slot swap", "/sites/config/write" => "settings changed", "/sites/publish/action" => "publish", _ => "new version or settings" };
        let failed = text(&event["status"]["value"]) == "Failed";
        let one = single.entry(text(&event["correlationId"])).or_insert_with(|| Release { at, said: format!("{what} by {}", text(&event["caller"])) });
        one.at = one.at.min(at);
        if failed && !one.said.ends_with("FAILED") {
            one.said.push_str(", FAILED");
        }
    }
    single.into_values().collect()
}

/// A revision and the write that made it are one release, and only the write knows who did it.
fn joined(mut releases: Vec<Release>, writes: Vec<Release>) -> Vec<Release> {
    for write in writes {
        match releases.iter_mut().find(|one| one.at.abs_diff(write.at) <= 120 && one.said.starts_with("revision")) {
            Some(one) => one.said.push_str(&format!(" ({})", write.said)),
            None => releases.push(write),
        }
    }
    releases.sort_by_key(|one| std::cmp::Reverse(one.at));
    releases
}

fn deployment(row: &Value) -> Option<Release> {
    let own = &row["properties"];
    let first = |keys: &[&str]| keys.iter().find_map(|key| own[*key].as_str().filter(|text| !text.is_empty())).unwrap_or("").to_string();
    let result = match own["status"].as_i64() {
        Some(4) => "succeeded",
        Some(3) => "FAILED",
        Some(_) => "not finished",
        None => "result unknown",
    };
    let message = fdai_domain_core::telemetry_governance::redact_untrusted_log_payload(first(&["message"]).lines().next().unwrap_or("")).sanitized;
    Some(Release {
        at: epoch(&first(&["end_time", "endTime", "start_time", "startTime", "received_time", "receivedTime"]))?,
        said: format!("deployment {result}{}, by {} with {}: {}", if own["active"] == true { ", live now" } else { "" }, first(&["author", "deployer"]), first(&["deployer"]), message.chars().take(160).collect::<String>()),
    })
}

/// The same span on both sides of a moment.
fn sides(at: u64, now: u64, hours: u64) -> Result<(u64, u64), String> {
    let passed = now.saturating_sub(at);
    // Azure shows the values of the last minutes late, and a quiet minute would look like an improvement.
    let complete = if passed < 3_600 { passed.saturating_sub(LATE).max(passed.min(600)) } else { passed };
    let after = complete.min(hours * 3_600);
    if after < 600 {
        return Err(String::from("less than ten minutes have passed since this time, so there is nothing to compare yet"));
    }
    Ok((at - after, at + after))
}

/// What one metric was on one side: its sum, mean or highest value, the highest interval, and how many intervals hold a value.
fn side_of(kind: &str, some: &[f64]) -> Option<(f64, f64, usize)> {
    let (sum, highest) = (some.iter().sum::<f64>(), some.iter().copied().fold(f64::MIN, f64::max));
    let value = match kind {
        "Total" | "Count" => sum,
        "Maximum" => highest,
        _ => sum / some.len() as f64,
    };
    (!some.is_empty()).then_some((value, highest, some.len()))
}

/// An interval that holds the moment itself belongs to neither side.
fn both_sides(kind: &str, points: &[(u64, f64)], at: u64, step: u64) -> [Option<(f64, f64, usize)>; 2] {
    let values = |is_in: &dyn Fn(u64) -> bool| points.iter().filter(|(start, _)| is_in(*start)).map(|p| p.1).collect::<Vec<_>>();
    [side_of(kind, &values(&|start| start + step <= at)), side_of(kind, &values(&|start| start >= at))]
}

/// One metric before and after.
fn compared(name: &str, unit: &str, kind: &str, points: &[(u64, f64)], at: u64, step: u64) -> String {
    let [before, after] = both_sides(kind, points, at, step);
    let what = match kind {
        "Total" | "Count" => "sum",
        "Maximum" => "highest",
        _ => "mean",
    };
    let head = format!("{name} ({unit}, {what})");
    match (before, after) {
        (Some(b), Some(a)) => {
            let change = if b.0.abs() < 1e-9 { String::from(if a.0.abs() < 1e-9 { "no change" } else { "new, there was none before" }) } else { match (a.0 - b.0) / b.0.abs() * 100.0 { few if few.abs() < 0.5 => String::from("no change"), change => format!("{change:+.0} %") } };
            let held = if b.2 == a.2 { String::new() } else { format!(" | measured in {} intervals before and {} after", b.2, a.2) };
            format!("{head} | before {} | after {} | {change} | highest interval {} and {}{held}", round(b.0), round(a.0), round(b.1), round(a.1))
        }
        (None, Some(a)) => format!("{head} | before no value | after {}", round(a.0)),
        (Some(b), None) => format!("{head} | before {} | after no value", round(b.0)),
        (None, None) => format!("{head} | no value on either side"),
    }
}

impl Reader<'_> {
    pub(super) async fn releases(&self, read: &Value) -> Result<Found, String> {
        let id = self.one_target(read, &APPS, "a container app, a web app, a function app").await?;
        let hours = read["hours"].as_i64().unwrap_or(24);
        let (from, to) = period(hours);
        let (step, secs) = if hours <= 48 { ("PT5M", 300) } else { ("PT1H", 3_600) };
        let is_site = id.to_ascii_lowercase().contains(APPS[1]);
        let list = if is_site { format!("{id}/deployments?api-version=2023-12-01") } else { format!("{id}/revisions?api-version=2024-03-01") };
        let (metric, filter) = if is_site { ("Http5xx", "") } else { ("Requests", "statusCodeCategory eq '5xx'") };
        let acts = format!("eventTimestamp ge '{from}' and eventTimestamp le '{to}' and resourceUri eq '{id}'");
        let subscription = extract_subscription_from_arm_id(&id);
        let place = self.scope.iter().find(|place| place.subscription.eq_ignore_ascii_case(&subscription)).ok_or("this subscription is not observed")?;
        let (list, failed, acts) = tokio::join!(self.pages(&list), self.split(&id, metric, "Total", step, (&from, &to), filter), self.events(place, &acts));
        let mut found = Found { lines: vec![format!("{}: releases and server errors (5xx) over the last {hours} hours", last_part(&id))], ..Found::default() };
        let acts = match acts {
            Ok((events, note)) => {
                found.notes.extend(note);
                events
            }
            Err(why) => {
                found.notes.push(format!("the changes of this resource were not read: {}", plain_error(&why, "").chars().take(160).collect::<String>()));
                Vec::new()
            }
        };
        let releases: Vec<Release> = match list {
            Ok(rows) => rows.iter().filter_map(if is_site { deployment } else { revision }).collect(),
            Err(why) => {
                let why = if why.contains("decode error") { String::from("its plan keeps no such list") } else { plain_error(&why, "").chars().take(160).collect() };
                found.notes.push(format!("the list of deployments was not read, so the releases come from the activity log: {why}"));
                Vec::new()
            }
        };
        let releases = joined(releases, writes(&acts, &id));
        match failed {
            Ok(parts) => {
                let points = filled(&parts, (epoch(&from).unwrap_or(0), epoch(&to).unwrap_or(0)), secs);
                let began = starts(&points, secs);
                if began.is_empty() {
                    let all: f64 = points.iter().map(|p| p.1).sum();
                    found.lines.push(format!("no clear start of errors: {} server errors in the whole period", round(all)));
                } else {
                    found.lines.extend(start_lines(&began, &releases, secs));
                    found.lines.push(String::from("a short time between both is a hint and no proof. Compare the error lines before and after"));
                }
            }
            Err(why) => found.notes.push(format!("the server errors were not read: {}", plain_error(&why, "").chars().take(160).collect::<String>())),
        }
        let more = releases.len().saturating_sub(SHOWN_RELEASES);
        found.lines.extend(releases.iter().take(SHOWN_RELEASES).map(|one| format!("release {} (Korean time): {}", korea(one.at), one.said)));
        if more > 0 {
            found.notes.push(format!("{more} older releases are not shown"));
        }
        found.total = found.lines.len();
        Ok(found)
    }

    pub(super) async fn before_after(&self, read: &Value) -> Result<Found, String> {
        let id = self.one_target(read, &["/providers/"], "one resource with metrics").await?;
        let at = epoch(read["at"].as_str().unwrap_or("")).ok_or("at must be a time with its zone")?;
        let now = fdai_contracts::digest::now_unix_secs_i64().max(0).unsigned_abs();
        let (from, to) = sides(at, now, read["hours"].as_u64().unwrap_or(6))?;
        let known = self.pages(&format!("{id}/providers/Microsoft.Insights/metricDefinitions?api-version=2018-01-01")).await?;
        let name = |one: &Value| one["name"]["value"].as_str().unwrap_or("").to_string();
        let wanted = strings(read, "metrics");
        let find = |asked: &str| known.iter().find(|one| name(one).eq_ignore_ascii_case(asked));
        let mut picked: Vec<&Value> = if wanted.is_empty() { USEFUL.iter().filter_map(|asked| find(asked)).collect() } else { wanted.iter().filter_map(|asked| find(asked)).collect() };
        if picked.is_empty() && wanted.is_empty() {
            picked = known.iter().take(COMPARED).collect();
        }
        if picked.is_empty() {
            return Err(format!("this resource has no such metric. It has: {}", known.iter().map(name).take(40).collect::<Vec<_>>().join(", ")));
        }
        picked.truncate(COMPARED);
        let has_minutes = picked.iter().all(|one| one["metricAvailabilities"].as_array().is_some_and(|all| all.iter().any(|a| a["timeGrain"] == "PT1M")));
        let (step, secs) = match to - from {
            short if short <= 7_200 && has_minutes => ("PT1M", 60),
            some if some <= 48 * 3_600 => ("PT5M", 300),
            _ => ("PT1H", 3_600),
        };
        // The requests that failed are a part of the requests in a container app.
        let has_codes = picked.iter().any(|one| name(one) == "Requests" && one["dimensions"].as_array().is_some_and(|all| all.iter().any(|d| d["value"] == "statusCodeCategory")));
        let mut asked: Vec<(String, String, &str)> = picked.iter().map(|one| {
            let kind = ["Total", "Count", "Maximum"].into_iter().find(|kind| one["primaryAggregationType"] == *kind).unwrap_or("Average");
            (name(one), name(one), kind)
        }).collect();
        if has_codes {
            asked.insert(1, (String::from("Requests"), String::from("Requests with 5xx"), "Total"));
        }
        let (start, end) = (format_utc_rfc3339(from), format_utc_rfc3339(to));
        let query = |metric: &str, shown: &str, kind: &str| {
            let filter = if shown.ends_with("5xx") && metric != shown { format!("&$filter={}", in_url("statusCodeCategory eq '5xx'")) } else { String::new() };
            format!("{id}/providers/Microsoft.Insights/metrics?api-version=2023-10-01&metricnames={}&aggregation={kind}&interval={step}&timespan={}/{}{filter}", in_url(metric), in_url(&start), in_url(&end))
        };
        let answers = futures_util::future::join_all(asked.iter().map(|(metric, shown, kind)| {
            let path = query(metric, shown, kind);
            async move { self.get(&path).await }
        })).await;
        let mut found = Found { lines: vec![format!("{}: the {} before {} (Korean time) beside the {} after it", last_part(&id), long(at - from), korea(at), long(to - at))], ..Found::default() };
        let mut sums: BTreeMap<String, [f64; 2]> = BTreeMap::new();
        for ((_, shown, kind), answer) in asked.iter().zip(answers) {
            let mut one = match answer {
                Ok(answer) => Series::of(last_part(&id), &answer["value"][0], kind, step),
                Err(why) => {
                    found.notes.push(format!("{shown} was not read: {}", plain_error(&why, "").chars().take(120).collect::<String>()));
                    continue;
                }
            };
            one.metric.clone_from(shown);
            let points: Vec<(u64, f64)> = one.points.iter().map(|(at, value)| (start_of(at), *value)).collect();
            let sum = |is_after: bool| points.iter().filter(|(start, _)| if is_after { *start >= at } else { start + secs <= at }).map(|p| p.1).sum::<f64>();
            sums.insert(shown.clone(), [sum(false), sum(true)]);
            let [before, after] = both_sides(kind, &points, at, secs).map(|side| side.map(|side| side.0));
            found.values.push(json!({"metric": shown, "unit": one.unit, "kind": kind, "before": before, "after": after, "minutes": (to - at) / 60}));
            found.lines.push(compared(shown, &one.unit, kind, &points, at, secs));
            found.series.extend(charts(std::slice::from_ref(&one), kind));
        }
        let failed = sums.get("Requests with 5xx").or_else(|| sums.get("Http5xx"));
        if let (Some(all), Some(failed)) = (sums.get("Requests"), failed) {
            let share = |side: usize| if all[side] > 0.0 { format!("{:.2} %", failed[side] / all[side] * 100.0) } else { String::from("no requests") };
            found.lines.insert(1, format!("share of requests that failed (5xx) | before {} | after {}", share(0), share(1)));
        }
        if let Some(line) = self.cost_around(&id, at, now).await {
            found.lines.push(line);
        }
        found.total = found.lines.len();
        Ok(found)
    }

    /// The cost of one resource for each whole day before and after. The bill of the last day is never complete.
    async fn cost_around(&self, id: &str, at: u64, now: u64) -> Option<String> {
        let day = at - at % 86_400;
        let days = (now.saturating_sub(day) / 86_400).saturating_sub(2).min(14);
        if days == 0 {
            return Some(String::from("cost | too early to compare: Azure bills a day about two days later"));
        }
        let (from, to) = (day - days * 86_400, day + 86_400 + days * 86_400 - 1);
        let body = json!({
            "type": "ActualCost", "timeframe": "Custom", "timePeriod": {"from": format_utc_rfc3339(from), "to": format_utc_rfc3339(to)},
            "dataset": {"granularity": "Daily", "aggregation": {"totalCost": {"name": "Cost", "function": "Sum"}},
                "filter": {"dimensions": {"name": "ResourceId", "operator": "In", "values": [id.to_ascii_lowercase()]}}},
        });
        let url = format!("{}/subscriptions/{}/providers/Microsoft.CostManagement/query?api-version=2023-11-01", self.base, extract_subscription_from_arm_id(id));
        let answer = match tokio::time::timeout(Duration::from_secs(8), self.cost_answer(url, body)).await {
            Ok(Ok(answer)) => answer,
            Ok(Err(why)) => return Some(format!("cost | not read: {}", plain_error(&why, "").chars().take(120).collect::<String>())),
            Err(_) => return Some(String::from("cost | not read in time")),
        };
        Some(cost_sides(&answer, &format_utc_rfc3339(day)[..10], days))
    }
}

fn cost_sides(answer: &Value, day: &str, days: u64) -> String {
    let (mut before, mut after, mut currency) = (0.0, 0.0, String::new());
    for (date, unit, amount) in cost_rows(answer, "Day") {
        let date: String = date.chars().filter(char::is_ascii_digit).take(8).collect();
        match date.cmp(&day.replace('-', "")) {
            std::cmp::Ordering::Less => before += amount,
            std::cmp::Ordering::Greater => after += amount,
            std::cmp::Ordering::Equal => {}
        }
        currency = unit;
    }
    let per = |sum: f64| round(sum / days as f64);
    format!("cost ({}, mean of a day over {days} whole days on each side, without the day itself) | before {} | after {}", if currency.is_empty() { "none billed" } else { &currency }, per(before), per(after))
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEP: u64 = 300;

    fn quiet_then(bad: &[(u64, f64)]) -> Vec<(u64, f64)> {
        (0..60).map(|n| (n * STEP, bad.iter().find(|(at, _)| *at == n).map_or(0.0, |p| p.1))).collect()
    }

    #[test]
    fn errors_begin_after_a_quiet_time_and_few_are_none() {
        assert!(starts(&quiet_then(&[(10, 3.0), (30, 4.0)]), STEP).is_empty());
        let began = starts(&quiet_then(&[(10, 40.0), (11, 90.0), (13, 50.0), (40, 7.0)]), STEP);
        assert_eq!(began, [(10 * STEP, 90.0, 0.0), (40 * STEP, 7.0, 0.0)], "one gap does not end it");
        // What always fails has no start.
        let always: Vec<(u64, f64)> = (0..60).map(|n| (n * STEP, 50.0)).collect();
        assert!(starts(&always, STEP).is_empty());
    }

    #[test]
    fn the_release_before_the_start_is_named_and_a_later_one_is_not() {
        let releases = [Release { at: 9_000, said: "late".into() }, Release { at: 2_900, said: "v2".into() }, Release { at: 100, said: "v1".into() }];
        let line = &start_lines(&[(3_000, 90.0, 0.0)], &releases, STEP)[0];
        assert!(line.contains("went live 1 minutes earlier") && line.ends_with(": v2"), "{line}");
        let inside = &start_lines(&[(3_000, 90.0, 0.0)], &[Release { at: 3_100, said: "v3".into() }], STEP)[0];
        assert!(inside.contains("before or in this interval") && inside.ends_with(": v3"), "{inside}");
        assert!(start_lines(&[(3_000, 9.0, 0.0)], &[], STEP)[0].contains("no release is known before it"));
    }

    #[test]
    fn a_release_has_its_time_and_its_result() {
        let site = deployment(&json!({"properties": {"status": 3, "author": "dev", "deployer": "GitHub", "message": "fix: cart\nmore", "end_time": "2026-12-28T01:00:00.123Z"}})).unwrap();
        assert_eq!((site.at, site.said.as_str()), (epoch("2026-12-28T01:00:00Z").unwrap(), "deployment FAILED, by dev with GitHub: fix: cart"));
        let app = revision(&json!({"name": "web--2", "properties": {"createdTime": "2026-12-28T01:00:00+00:00", "active": true, "trafficWeight": 100, "healthState": "Healthy", "template": {"containers": [{"image": "r.example.com/web:2"}]}}})).unwrap();
        assert_eq!(app.said, "revision web--2 with web:2, active, 100 % of the traffic now, Healthy");
        assert!(deployment(&json!({"properties": {}})).is_none());
    }

    #[test]
    fn a_dropped_revision_is_still_known_from_the_activity_log() {
        let id = "/subscriptions/s/resourceGroups/g/providers/Microsoft.App/containerApps/web";
        let event = |correlation: &str, at: &str, status: &str, operation: &str| json!({"correlationId": correlation, "eventTimestamp": at, "status": {"value": status}, "caller": "dev", "resourceId": id.to_uppercase(), "operationName": {"value": operation}});
        let write = "Microsoft.App/containerApps/write";
        let writes = writes(&[event("a", "2026-12-28T01:00:20Z", "Succeeded", write), event("a", "2026-12-28T01:00:00Z", "Started", write), event("b", "2026-12-28T05:00:00Z", "Failed", write),
            event("c", "2026-12-28T06:00:00Z", "Succeeded", "Microsoft.App/containerApps/getAuthToken/action")], id);
        assert_eq!(writes.len(), 2);
        let all = joined(vec![Release { at: epoch("2026-12-28T01:00:09Z").unwrap(), said: "revision web--2".into() }], writes);
        assert_eq!(all.iter().map(|one| one.said.as_str()).collect::<Vec<_>>(), ["new version or settings by dev, FAILED", "revision web--2 (new version or settings by dev)"]);
    }

    #[test]
    fn both_sides_are_equally_long() {
        assert_eq!(sides(100_000, 200_000, 6), Ok((78_400, 121_600)));
        assert_eq!(sides(100_000, 103_600, 6), Ok((96_400, 103_600)), "only one hour has passed");
        assert_eq!(sides(100_000, 100_900, 6), Ok((99_280, 100_720)), "the last minutes are not complete");
        assert_eq!(sides(100_000, 100_650, 6), Ok((99_400, 100_600)));
        assert!(sides(100_000, 100_100, 6).is_err() && sides(100_000, 90_000, 6).is_err());
    }

    #[test]
    fn a_change_is_counted_here() {
        let points = [(0, 10.0), (300, 10.0), (450, 999.0), (600, 30.0), (900, 30.0)];
        let line = compared("Requests", "Count", "Total", &points, 600, STEP);
        assert!(line.contains("(Count, sum) | before 20 | after 60 | +200 % | highest interval 10 and 30"), "{line}");
        assert!(compared("x", "Count", "Total", &[(0, 0.0), (600, 4.0)], 600, STEP).contains("new, there was none before"));
        assert!(compared("x", "Percent", "Average", &[(0, 4.0)], 600, STEP).contains("before 4 | after no value"));
    }

    #[test]
    fn the_day_of_the_change_counts_for_no_side() {
        let answer = json!({"properties": {"columns": [{"name": "Cost"}, {"name": "UsageDate"}, {"name": "Currency"}], "rows": [[2.0, 20_261_226, "USD"], [4.0, 20_261_227, "USD"], [99.0, 20_261_228, "USD"], [9.0, 20_261_229, "USD"], [9.0, 20_261_230, "USD"]]}});
        assert!(cost_sides(&answer, "2026-12-28", 2).ends_with("before 3 | after 9"), "{}", cost_sides(&answer, "2026-12-28", 2));
    }
}
