// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Which part of an application calls which other part, how long that takes and how often it fails, from the
//! telemetry of Application Insights. The span before is read with it, so that "slower" is measured.

use super::free_query::rows_of;
use super::*;

const MOST_LINES: usize = 40;
/// A share of failures, and a number of them, below which a call is not marked.
const FAILING: f64 = 0.01;
const FEWEST: f64 = 3.0;
/// So many times as long as before, and at least so many milliseconds, is slower.
const LONGER: f64 = 1.5;
const LONG_MS: f64 = 200.0;
const VERY_LONG_MS: f64 = 2_000.0;

#[derive(Clone, Debug, Default, PartialEq)]
struct Call {
    from: String,
    to: String,
    kind: String,
    n: f64,
    failed: f64,
    p95: f64,
    /// The same in the span before, when there was any call.
    before: Option<(f64, f64, f64)>,
    first_failure: String,
}

impl Call {
    fn share(&self) -> f64 {
        if self.n > 0.0 { self.failed / self.n } else { 0.0 }
    }

    fn state(&self) -> &'static str {
        if self.failed >= FEWEST && self.share() >= FAILING {
            return "failing";
        }
        let longer = self.before.is_some_and(|(_, _, p95)| p95 > 0.0 && self.p95 >= p95 * LONGER);
        if (longer && self.p95 >= LONG_MS) || self.p95 >= VERY_LONG_MS { "slow" } else { "fine" }
    }

    fn line(&self) -> String {
        let percent = |part: f64, all: f64| round(if all > 0.0 { part / all * 100.0 } else { 0.0 });
        let then = self.before.map_or_else(|| String::from("no call in the span before"), |(n, failed, p95)| format!("before: {} calls, {} % failed, 95 % within {} ms", round(n), percent(failed, n), round(p95)));
        let since = if self.failed > 0.0 && self.first_failure.len() >= 16 { format!(", first failure {} (Korean time)", in_korea(&self.first_failure[..16])) } else { String::new() };
        let mark = match self.state() { "failing" => "FAILING ", "slow" => "SLOW ", _ => "" };
        format!("{mark}{} -> {} ({}): {} calls, {} failed ({} %){since}, 95 % within {} ms; {then}", self.from, self.to, self.kind, round(self.n), round(self.failed), percent(self.failed, self.n), round(self.p95))
    }
}

fn word(row: &Value, key: &str) -> String {
    row[key].as_str().unwrap_or("").trim().to_string()
}

/// Azure gives a large number sometimes as a text.
fn amount(row: &Value, key: &str) -> f64 {
    row[key].as_f64().or_else(|| row[key].as_str()?.parse().ok()).filter(|n| n.is_finite()).unwrap_or(0.0)
}

/// Azure writes `host | name of the part` for some calls.
fn place_called(target: &str) -> &str {
    target.split(" | ").next().unwrap_or(target).trim()
}

/// The calls with both spans in one. `answered` says which part of the application answered at an address.
fn calls_of(rows: &[Value], answered: &[Value]) -> Vec<Call> {
    let mut names: BTreeMap<String, String> = BTreeMap::new();
    for row in answered {
        // The most frequent one comes first.
        names.entry(word(row, "To").to_ascii_lowercase()).or_insert_with(|| word(row, "Answered"));
    }
    let mut all: BTreeMap<(String, String, String), [(f64, f64, f64); 2]> = BTreeMap::new();
    let mut since: BTreeMap<(String, String, String), String> = BTreeMap::new();
    for row in rows {
        let (from, target) = (word(row, "From"), word(row, "To"));
        if target.is_empty() {
            continue;
        }
        let to = names.get(&target.to_ascii_lowercase()).filter(|name| !name.is_empty()).cloned().unwrap_or_else(|| place_called(&target).to_string());
        let kind = word(row, "Kind");
        let key = (if from.is_empty() { String::from("(without a name)") } else { from }, to, if kind.is_empty() { String::from("call") } else { kind });
        let later = row["Later"] == true || amount(row, "Later") == 1.0;
        let span = &mut all.entry(key.clone()).or_default()[usize::from(!later)];
        // Two addresses of one part: the slower one says how long it can take.
        *span = (span.0 + amount(row, "Calls"), span.1 + amount(row, "Failed"), span.2.max(amount(row, "P95")));
        let first = word(row, "FirstFailure");
        if later && !first.is_empty() {
            let known = since.entry(key).or_insert_with(|| first.clone());
            if first < *known {
                *known = first;
            }
        }
    }
    let mut calls: Vec<Call> = all.into_iter().filter(|(_, [now, _])| now.0 > 0.0).map(|(key, [now, then])| {
        let first_failure = since.remove(&key).unwrap_or_default();
        let (from, to, kind) = key;
        Call { from, to, kind, n: now.0, failed: now.1, p95: now.2, before: (then.0 > 0.0).then_some(then), first_failure }
    }).collect();
    let weight = |call: &Call| match call.state() { "failing" => 2, "slow" => 1, _ => 0 };
    calls.sort_by(|a, b| weight(b).cmp(&weight(a)).then(b.failed.total_cmp(&a.failed)).then(b.n.total_cmp(&a.n)));
    calls
}

/// The marked calls behind which nothing else is marked: there a disturbance begins that goes up through the callers.
fn deepest(calls: &[Call]) -> Vec<&Call> {
    let marked: Vec<&Call> = calls.iter().filter(|call| call.state() != "fine").collect();
    marked.iter().filter(|call| call.from != call.to && !marked.iter().any(|other| other.from == call.to && other.to != call.from)).copied().collect()
}

impl Reader<'_> {
    /// The Application Insights of the target: itself, the one that its settings name, or the only one beside it.
    pub(super) async fn telemetry_of(&self, target: &str) -> Result<String, String> {
        const KIND: &str = "/microsoft.insights/components/";
        let ids = self.real_ids(&[target]).await;
        let own: Vec<&String> = ids.iter().filter(|id| id.to_ascii_lowercase().contains(KIND)).collect();
        if let [one] = own.as_slice() {
            return Ok((*one).clone());
        }
        let id = ids.first().ok_or_else(|| format!("no observed resource has the name {target}"))?.replace('\'', "");
        let parts: Vec<&str> = id.trim_matches('/').split('/').collect();
        let (Some(subscription), Some(group)) = (parts.get(1), parts.get(3)) else { return Err(format!("{target} is no resource of a resource group")) };
        let (app, near) = (
            format!("resources | where id =~ '{id}' | project tags, settings = tostring(properties.template.containers)"),
            format!("resources | where type =~ 'microsoft.insights/components' and subscriptionId =~ '{subscription}' | project id, name, resourceGroup, key = tostring(properties.InstrumentationKey)"),
        );
        let (app, near) = tokio::join!(self.fixed(&app), self.fixed(&near));
        let (app, near) = (app?, near?);
        let linked = app.first().and_then(|row| row["tags"].as_object()).into_iter().flatten().find(|(key, _)| key.eq_ignore_ascii_case("hidden-link: /app-insights-resource-id")).and_then(|(_, id)| id.as_str());
        if let Some(id) = linked {
            return Ok(id.to_string());
        }
        let settings = app.first().map(|row| word(row, "settings")).unwrap_or_default();
        let named = near.iter().find(|row| { let key = word(row, "key"); !key.is_empty() && settings.contains(&key) });
        let named = named.or_else(|| near.iter().find(|row| word(row, "name").eq_ignore_ascii_case(last_part(&id))));
        if let Some(row) = named {
            return Ok(word(row, "id"));
        }
        let beside: Vec<String> = near.iter().filter(|row| word(row, "resourceGroup").eq_ignore_ascii_case(group)).map(|row| word(row, "id")).collect();
        match beside.as_slice() {
            [one] => Ok(one.clone()),
            [] => Err(format!("no Application Insights belongs to {target} by its settings, its name or its resource group, so its calls are not recorded or are in another place. Give the Application Insights as target")),
            many => Err(format!("several Application Insights are beside {target}, so give one of them as target: {}", many.iter().take(6).map(|id| last_part(id)).collect::<Vec<_>>().join(", "))),
        }
    }

    pub(super) async fn calls(&self, read: &Value) -> Result<Found, String> {
        let target = read["target"].as_str().unwrap_or("");
        let place = self.telemetry_of(target).await?;
        checked_read(&json!({"kind": "query", "target": place}), self.scope)?;
        let hours = read["hours"].as_i64().unwrap_or(3);
        let ((start, to), (middle, _)) = (period(hours * 2), period(hours));
        let sums = "Calls=sum(itemCount), Failed=sumif(itemCount, success == false), P95=percentilew(duration, itemCount, 95), FirstFailure=minif(timestamp, success == false)";
        let (out, back, asked) = (
            format!("dependencies | where isnotempty(target) and type !startswith 'InProc' | extend Later = timestamp >= datetime({middle}) | summarize {sums} by From=cloud_RoleName, To=target, Kind=type, Later | top 400 by Calls desc"),
            format!("dependencies | where timestamp >= datetime({middle}) and isnotempty(target) | project Call=id, To=target | join kind=inner (requests | where timestamp >= datetime({middle}) and isnotempty(operation_ParentId) | project Call=operation_ParentId, Answered=cloud_RoleName) on Call | summarize Times=count() by To, Answered | top 200 by Times desc"),
            format!("requests | extend Later = timestamp >= datetime({middle}) | summarize {sums} by Part=cloud_RoleName, Later | top 100 by Calls desc"),
        );
        let ask = |query: String| { let (place, start, to) = (place.clone(), start.clone(), to.clone()); async move { crate::azure_log_observer::lines::query_one(&place, &query, &start, &to).await.map(|answer| rows_of(&answer)) } };
        let (out, back, asked) = tokio::join!(ask(out), ask(back), ask(asked));
        let calls = calls_of(&out?, &back.unwrap_or_default());
        let asked = asked.unwrap_or_default();
        let mut found = Found::default();
        found.lines.push(format!("calls recorded by {} in the last {hours} hours, compared with the {hours} hours before", last_part(&place)));
        for row in asked.iter().filter(|row| row["Later"] == true || amount(row, "Later") == 1.0).take(20) {
            let then = asked.iter().find(|other| other["Part"] == row["Part"] && other["Later"] != row["Later"]);
            let of = |row: &Value| format!("{} requests, {} failed, 95 % within {} ms", round(amount(row, "Calls")), round(amount(row, "Failed")), round(amount(row, "P95")));
            found.lines.push(format!("{} was asked: {}; before: {}", word(row, "Part"), of(row), then.map_or_else(|| String::from("nothing"), of)));
        }
        let start = deepest(&calls);
        if !start.is_empty() {
            found.lines.push(format!("THE DEEPEST CALLS WITH TROUBLE, where nothing further behind is failing or slow: {}", start.iter().take(5).map(|call| format!("{} -> {}", call.from, call.to)).collect::<Vec<_>>().join("; ")));
        }
        found.lines.extend(calls.iter().take(MOST_LINES).map(Call::line));
        if calls.is_empty() {
            found.notes.push(String::from("no call to another part was recorded in this time. The application may not send its calls to Application Insights"));
        }
        if calls.len() > MOST_LINES {
            found.notes.push(format!("{} more calls without trouble are not shown", calls.len() - MOST_LINES));
        }
        found.total = found.lines.len();
        found.way = json!({"hours": hours, "calls": calls.iter().take(MOST_LINES).map(|call| json!({
            "from": call.from, "to": call.to, "kind": call.kind, "is": call.state(), "n": call.n, "failed": call.failed, "p95": round(call.p95), "before": call.before.map(|then| round(then.2)),
        })).collect::<Vec<_>>()});
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(from: &str, to: &str, later: bool, n: f64, failed: f64, p95: f64) -> Value {
        json!({"From": from, "To": to, "Kind": "HTTP", "Later": later, "Calls": n, "Failed": failed, "P95": p95, "FirstFailure": if failed > 0.0 { "2027-01-02T01:05:00Z" } else { "" }})
    }

    #[test]
    fn a_disturbance_is_followed_to_its_deepest_call() {
        let rows = [
            row("web", "orders.internal:80", true, 100.0, 20.0, 900.0), row("web", "orders.internal:80", false, 90.0, 0.0, 120.0),
            row("orders", "db-shop | shop", true, 100.0, 20.0, 800.0), row("orders", "db-shop | shop", false, 90.0, 0.0, 10.0),
            row("web", "cache:6379", true, 500.0, 1.0, 3.0), row("web", "", true, 9.0, 9.0, 9.0),
        ];
        let calls = calls_of(&rows, &[json!({"To": "orders.internal:80", "Answered": "orders"})]);
        assert_eq!(calls.iter().map(|c| (c.from.as_str(), c.to.as_str(), c.state())).collect::<Vec<_>>(), [("orders", "db-shop", "failing"), ("web", "orders", "failing"), ("web", "cache:6379", "fine")]);
        assert_eq!(deepest(&calls).iter().map(|c| c.to.as_str()).collect::<Vec<_>>(), ["db-shop"]);
        assert_eq!(calls[1].line(), "FAILING web -> orders (HTTP): 100 calls, 20 failed (20 %), first failure 01-02 10:05 (Korean time), 95 % within 900 ms; before: 90 calls, 0 % failed, 95 % within 120 ms");
    }

    #[test]
    fn slower_needs_a_measured_before_or_a_very_long_time() {
        let state = |p95: f64, before: Option<f64>| Call { n: 10.0, p95, before: before.map(|then| (10.0, 0.0, then)), ..Call::default() }.state();
        assert_eq!([state(300.0, Some(100.0)), state(300.0, None), state(90.0, Some(10.0)), state(2_500.0, None)], ["slow", "fine", "fine", "slow"]);
    }

    #[test]
    fn two_parts_that_call_each_other_still_have_a_start() {
        let rows = [row("a", "b", true, 10.0, 5.0, 9.0), row("b", "a", true, 10.0, 5.0, 9.0)];
        assert_eq!(deepest(&calls_of(&rows, &[])).len(), 2);
    }
}
