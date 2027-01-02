// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! One request through all parts of an application in the order of time, from Application Insights: each step with
//! its start, its length and the time that it spent itself and not in the steps below it.

use super::free_query::rows_of;
use super::*;

const MOST_STEPS: usize = 60;
const DEEPEST: usize = 12;

#[derive(Clone, Debug, Default, PartialEq)]
struct Step {
    id: String,
    parent: String,
    part: String,
    what: String,
    /// Milliseconds since the first step.
    start: f64,
    ms: f64,
    /// The part of `ms` in which no step below it ran.
    own: f64,
    depth: usize,
    failed: bool,
    code: String,
    said: Vec<String>,
}

fn word(row: &Value, key: &str) -> String {
    row[key].as_str().map_or_else(|| row[key].as_i64().map(|n| n.to_string()).unwrap_or_default(), |text| text.trim().to_string())
}

fn amount(row: &Value, key: &str) -> f64 {
    row[key].as_f64().or_else(|| row[key].as_str()?.parse().ok()).filter(|n| n.is_finite()).unwrap_or(0.0)
}

/// How much of a span the steps below it cover together. Some of them run at the same time.
fn covered(start: f64, end: f64, mut below: Vec<(f64, f64)>) -> f64 {
    below.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (mut at, mut sum) = (start, 0.0);
    for (from, to) in below {
        let (from, to) = (from.max(at), to.min(end));
        if to > from {
            sum += to - from;
            at = to;
        }
    }
    sum
}

/// The steps as a tree in the order of time. Errors and warnings go to the step in which they were written.
fn steps_of(rows: &[Value]) -> Vec<Step> {
    let is_step = |row: &&Value| matches!(row["Kind"].as_str(), Some("request" | "dependency"));
    let mut all: Vec<Step> = rows.iter().filter(is_step).map(|row| Step {
        id: word(row, "Id"), parent: word(row, "Parent"), part: word(row, "Part"), what: word(row, "What"), start: amount(row, "Start"), ms: amount(row, "Ms"),
        failed: row["Ok"] == false || row["Ok"] == "False" || row["Ok"] == 0, code: word(row, "Code"), ..Step::default()
    }).collect();
    for row in rows.iter().filter(|row| !is_step(row)) {
        let (parent, said) = (word(row, "Parent"), word(row, "What"));
        if let Some(step) = all.iter_mut().find(|step| step.id == parent).filter(|step| step.said.len() < 3 && !step.said.contains(&said)) {
            step.said.push(said);
        }
    }
    for at in 0..all.len() {
        let (start, end) = (all[at].start, all[at].start + all[at].ms);
        let below = all.iter().enumerate().filter(|(n, other)| *n != at && other.parent == all[at].id).map(|(_, other)| (other.start, other.start + other.ms)).collect();
        all[at].own = (all[at].ms - covered(start, end, below)).max(0.0);
    }
    all.sort_by(|a, b| a.start.total_cmp(&b.start).then(b.ms.total_cmp(&a.ms)));
    let mut out: Vec<Step> = Vec::new();
    let mut open: Vec<(usize, usize)> = (0..all.len()).rev().filter(|n| !all.iter().any(|other| other.id == all[*n].parent && other.id != all[*n].id)).map(|n| (n, 0)).collect();
    let mut seen = BTreeSet::new();
    while let Some((at, depth)) = open.pop() {
        if !seen.insert(at) {
            continue;
        }
        open.extend((0..all.len()).rev().filter(|n| all[*n].parent == all[at].id && *n != at).map(|n| (n, (depth + 1).min(DEEPEST))));
        out.push(Step { depth, ..all[at].clone() });
    }
    out
}

impl Step {
    fn line(&self) -> String {
        let code = if self.code.is_empty() { String::new() } else { format!(", answer {}", self.code) };
        let said = if self.said.is_empty() { String::new() } else { format!("; written there: {}", self.said.join(" / ")) };
        format!("{}{}{}: {} | starts at {} ms, takes {} ms, {} ms of it itself{code}{said}", "  ".repeat(self.depth), if self.failed { "FAILED " } else { "" }, self.part, self.what, round(self.start), round(self.ms), round(self.own))
    }
}

/// Where the request failed first, seen from below: the failed step without a failed one under it.
fn deepest_failure(steps: &[Step]) -> Option<&Step> {
    steps.iter().filter(|step| step.failed && !steps.iter().any(|other| other.failed && other.parent == step.id && other.id != step.id)).max_by_key(|step| step.depth)
}

impl Reader<'_> {
    pub(super) async fn request(&self, read: &Value) -> Result<Found, String> {
        let place = self.telemetry_of(read["target"].as_str().unwrap_or("")).await?;
        checked_read(&json!({"kind": "query", "target": place}), self.scope)?;
        let hours = read["hours"].as_i64().unwrap_or(24);
        let (from, to) = period(hours);
        let ask = |query: String| { let (place, from, to) = (place.clone(), from.clone(), to.clone()); async move { crate::azure_log_observer::lines::query_one(&place, &query, &from, &to).await.map(|answer| rows_of(&answer)) } };
        let mut found = Found::default();
        let mut operation = read["operation"].as_str().unwrap_or("").to_string();
        if operation.is_empty() {
            let name = read["name"].as_str().unwrap_or("");
            let named = if name.is_empty() { String::new() } else { format!(" | where name contains '{name}' or url contains '{name}'") };
            let order = if read["pick"] == "failed" { "where success == false | top 1 by timestamp desc" } else { "top 1 by duration desc" };
            let rows = ask(format!("requests{named} | {order} | project Operation=operation_Id, Name=name, Part=cloud_RoleName")).await?;
            let Some(row) = rows.first() else {
                found.notes.push(format!("no {}request{} was recorded in the last {hours} hours", if read["pick"] == "failed" { "failed " } else { "" }, if name.is_empty() { String::new() } else { format!(" with {name} in its name") }));
                return Ok(found);
            };
            operation = word(row, "Operation");
            if operation.is_empty() || !operation.chars().all(|c| c.is_ascii_alphanumeric() || "-_.|".contains(c)) {
                return Err(String::from("this request has no operation id, so its steps are not linked"));
            }
            let (request, part) = (word(row, "Name").replace(['\'', '\\'], ""), word(row, "Part").replace(['\'', '\\'], ""));
            let usual = ask(format!("requests | where name == '{request}' and cloud_RoleName == '{part}' | summarize N=sum(itemCount), P50=percentilew(duration, itemCount, 50), P95=percentilew(duration, itemCount, 95), Failed=sumif(itemCount, success == false)")).await.unwrap_or_default();
            if let Some(row) = usual.first().filter(|row| amount(row, "N") > 0.0) {
                found.lines.push(format!("{} of the last {hours} hours. {} such requests to {part}: half within {} ms, 95 % within {} ms, {} failed", if read["pick"] == "failed" { "the newest failed request" } else { "the slowest request" }, round(amount(row, "N")), round(amount(row, "P50")), round(amount(row, "P95")), round(amount(row, "Failed"))));
            }
        }
        let rows = ask(format!("union requests, dependencies, exceptions, (traces | where severityLevel >= 2) | where operation_Id == '{operation}' | extend Begin=toscalar(union requests, dependencies | where operation_Id == '{operation}' | summarize min(timestamp)) \
            | project At=timestamp, Start=datetime_diff('microsecond', timestamp, Begin) / 1000.0, Kind=itemType, Id=id, Parent=operation_ParentId, Part=cloud_RoleName, What=substring(case(itemType == 'dependency', strcat(type, ' ', target, ' ', name), itemType == 'exception', strcat(type, ': ', outerMessage), itemType == 'trace', message, name), 0, 200), Ms=duration, Ok=success, Code=resultCode | top 400 by At asc")).await?;
        let steps = steps_of(&rows);
        if steps.is_empty() {
            found.notes.push(format!("nothing with the operation id {operation} was recorded in the last {hours} hours. Application Insights may have left it out (sampling), or it is older"));
            return Ok(found);
        }
        let at = rows.first().and_then(|row| row["At"].as_str()?.get(..16)).map(in_korea).unwrap_or_default();
        let whole = steps.iter().map(|step| step.start + step.ms).fold(0.0, f64::max);
        found.lines.push(format!("operation {operation} at {at} (Korean time): {} ms in {} steps through {} parts", round(whole), steps.len(), steps.iter().map(|step| &step.part).collect::<BTreeSet<_>>().len()));
        if let Some(step) = steps.iter().max_by(|a, b| a.own.total_cmp(&b.own)) {
            found.lines.push(format!("MOST TIME IS LOST IN {}: {} with {} ms of its own, {} % of the whole", step.part, step.what, round(step.own), round(step.own / whole.max(f64::MIN_POSITIVE) * 100.0)));
        }
        if let Some(step) = deepest_failure(&steps) {
            found.lines.push(format!("IT FAILED FIRST IN {}: {}{}", step.part, step.what, if step.code.is_empty() { String::new() } else { format!(", answer {}", step.code) }));
        }
        found.lines.extend(steps.iter().take(MOST_STEPS).map(Step::line));
        if steps.len() > MOST_STEPS {
            found.notes.push(format!("{} more steps are not shown", steps.len() - MOST_STEPS));
        }
        found.total = found.lines.len();
        found.way = json!({"request": operation, "at": at, "whole": round(whole), "left_out": steps.len().saturating_sub(MOST_STEPS), "steps": steps.iter().take(MOST_STEPS).map(|step| json!({
            "depth": step.depth, "part": step.part, "what": step.what, "start": round(step.start), "ms": round(step.ms), "own": round(step.own), "failed": step.failed, "first_failed": deepest_failure(&steps).is_some_and(|first| std::ptr::eq(first, step)), "code": step.code,
        })).collect::<Vec<_>>()});
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(kind: &str, id: &str, parent: &str, start: f64, ms: f64, ok: bool) -> Value {
        json!({"Kind": kind, "Id": id, "Parent": parent, "Part": format!("part-{id}"), "What": format!("do {id}"), "Start": start, "Ms": ms, "Ok": ok, "Code": if ok { "200" } else { "500" }})
    }

    #[test]
    fn the_steps_form_a_tree_and_own_time_leaves_out_what_runs_below() {
        let rows = [
            row("request", "web", "outside", 0.0, 1_000.0, false), row("dependency", "call", "web", 100.0, 700.0, false), row("request", "api", "call", 120.0, 650.0, false),
            row("dependency", "sql", "api", 150.0, 400.0, true), row("dependency", "cache", "api", 200.0, 100.0, true),
            json!({"Kind": "exception", "Id": "", "Parent": "api", "What": "Timeout: no answer"}), json!({"Kind": "trace", "Id": "", "Parent": "gone", "What": "lost"}),
        ];
        let steps = steps_of(&rows);
        assert_eq!(steps.iter().map(|step| (step.id.as_str(), step.depth, step.own)).collect::<Vec<_>>(), [("web", 0, 300.0), ("call", 1, 50.0), ("api", 2, 250.0), ("sql", 3, 400.0), ("cache", 3, 100.0)]);
        assert_eq!(deepest_failure(&steps).map(|step| step.id.as_str()), Some("api"));
        assert!(steps[2].line().starts_with("    FAILED part-api: do api | starts at 120 ms, takes 650 ms, 250 ms of it itself, answer 500; written there: Timeout"), "{}", steps[2].line());
    }

    #[test]
    fn a_circle_of_steps_ends_and_a_step_without_its_parent_still_shows() {
        let steps = steps_of(&[row("request", "a", "a", 0.0, 10.0, true), row("dependency", "x", "missing", 5.0, 1.0, true), row("dependency", "b", "c", 1.0, 1.0, true), row("dependency", "c", "b", 2.0, 1.0, true)]);
        assert_eq!(steps.iter().map(|step| step.id.as_str()).collect::<Vec<_>>(), ["a", "x"]);
    }
}
