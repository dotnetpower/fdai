// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The checks that Azure itself runs on one application ("Diagnose and solve problems" in the portal).

use super::*;

/// Checks of one resource that one read runs, and how many at a time. One takes two to four seconds.
const MAX_CHECKS: usize = 45;
const CHECKS_AT_ONCE: usize = 30;
const DEADLINE_OF_A_CHECK: Duration = Duration::from_secs(9);
/// Characters of one finding in the overview of all checks.
const SHORT: usize = 320;

/// The type in an id, and the version of its interface that has the checks.
const VERSIONS: [(&str, &str); 5] = [
    ("/microsoft.app/containerapps/", "2024-03-01"),
    ("/microsoft.app/managedenvironments/", "2024-03-01"),
    ("/microsoft.web/sites/", "2023-12-01"),
    ("/microsoft.containerservice/managedclusters/", "2024-05-01"),
    ("/microsoft.apimanagement/service/", "2022-08-01"),
];

/// What a check says, without pictures, links and layout.
#[derive(Debug, Default, PartialEq)]
struct Finding {
    /// 0 is critical, 1 a warning, 2 information, 3 nothing found.
    level: u8,
    said: Vec<String>,
}

/// The text without its HTML tags. A single `<` is no tag.
fn plain(text: &str) -> String {
    let (mut out, mut rest) = (String::new(), text);
    while let Some(at) = rest.find('<') {
        let tag = &rest[at + 1..];
        let end = tag.find('>').filter(|_| tag.starts_with(|c: char| c.is_ascii_alphabetic() || c == '/'));
        out.push_str(&rest[..at]);
        out.push(if end.is_some() { ' ' } else { '<' });
        rest = end.map_or(tag, |end| &tag[end + 1..]);
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Azure gives a check a level also when the check itself did not work.
fn did_not_work(said: &str) -> bool {
    let low = said.to_ascii_lowercase();
    ["could not retrieve", "failed to retrieve", "unable to identify", "details were not found", "detector cannot continue"].iter().any(|word| low.contains(word))
}

/// What fails, is down or is slow is looked at before the rest.
fn is_urgent(id: &str, name: &str) -> bool {
    let both = format!("{id} {name}").to_ascii_lowercase();
    ["error", "fail", "down", "availab", "perform", "crash", "exit", "restart", "offline", "slow", "cpu", "memory", "snat", "health", "5xx", "timeout", "latency"].iter().any(|word| both.contains(word))
}

fn finding_of(answer: &Value) -> Finding {
    let mut found = Finding { level: 3, said: Vec::new() };
    for part in answer["properties"]["dataset"].as_array().into_iter().flatten() {
        let columns: Vec<&str> = part["table"]["columns"].as_array().into_iter().flatten().map(|c| c["columnName"].as_str().unwrap_or("")).collect();
        let at = |name: &str| columns.iter().position(|c| c.eq_ignore_ascii_case(name));
        let (Some(status), Some(message)) = (at("Status"), at("Message")) else { continue };
        let rows = part["table"]["rows"].as_array().into_iter().flatten();
        let mut last = String::new();
        for row in rows {
            let text = |at: Option<usize>| at.and_then(|at| row[at].as_str()).map(plain).unwrap_or_default();
            let level = match text(Some(status)).to_ascii_lowercase().as_str() {
                "critical" => 0,
                "warning" => 1,
                "success" => 3,
                _ => 2,
            };
            found.level = found.level.min(level);
            let head = [text(at("Title")), text(Some(message)), text(at("Description"))].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(": ");
            if head != last && !head.is_empty() {
                found.said.push(head.clone());
                last = head;
            }
            let (name, value) = (text(at("Data.Name")), text(at("Data.Value")));
            if !name.is_empty() && !value.is_empty() {
                found.said.push(format!("{name} = {value}"));
            }
        }
    }
    found.said.dedup();
    found
}

/// The worst first. A check without a finding is only named, so that nobody takes it for unread.
fn check_lines(checks: &[(String, String, Finding)], in_full: bool) -> Vec<String> {
    let mut checks: Vec<_> = checks.iter().collect();
    checks.sort_by_key(|(_, _, finding)| finding.level);
    let cap = if in_full { MAX_CHARS } else { SHORT };
    let line = |(id, name, finding): &(String, String, Finding)| {
        let level = ["CRITICAL", "WARNING", "info", "nothing found"][usize::from(finding.level.min(3))];
        let said = fdai_domain_core::telemetry_governance::redact_untrusted_log_payload(&finding.said.join(" | ")).sanitized;
        let short: String = said.chars().take(cap).collect();
        format!("{level}: {name} [{id}]: {short}{}", if short.len() < said.len() { " ..." } else { "" })
    };
    let (quiet, loud): (Vec<_>, Vec<_>) = checks.into_iter().partition(|(_, _, finding)| finding.level == 3 && !in_full);
    let mut lines: Vec<String> = loud.into_iter().map(line).collect();
    if !quiet.is_empty() {
        lines.push(format!("nothing found by: {}", quiet.iter().map(|(_, name, _)| name.as_str()).collect::<Vec<_>>().join(", ")));
    }
    lines
}

impl Reader<'_> {
    pub(super) async fn diagnose(&self, read: &Value) -> Result<Found, String> {
        let target = read["target"].as_str().unwrap_or("");
        let version = |id: &str| VERSIONS.iter().find(|(kind, _)| id.to_ascii_lowercase().contains(kind)).map(|(_, version)| *version);
        let ids = self.real_ids(&[target]).await;
        let with_checks: Vec<(&String, &str)> = ids.iter().filter_map(|id| Some((id, version(id)?))).collect();
        let (id, version) = match with_checks.as_slice() {
            [one] => *one,
            [] => return Err(format!("{target} was not found, or Azure has no checks for its type. They exist for container apps, App Service, Functions, AKS and API Management")),
            many => return Err(format!("several resources have this name, so give the full id of one: {}", many.iter().take(5).map(|(id, _)| id.as_str()).collect::<Vec<_>>().join(" and "))),
        };
        checked_read(&json!({"kind": "diagnose", "target": id}), self.scope)?;
        let (from, to) = period(read["hours"].as_i64().unwrap_or(24));
        let wanted = strings(read, "checks");
        let list = self.pages(&format!("{id}/detectors?api-version={version}")).await?;
        let mut known: Vec<(String, String)> = list
            .iter()
            .filter(|check| wanted.is_empty() || wanted.iter().any(|w| check["name"].as_str().is_some_and(|name| name.eq_ignore_ascii_case(w))))
            .map(|check| {
                let id = check["name"].as_str().unwrap_or("").to_string();
                let name = check["properties"]["metadata"]["name"].as_str().filter(|name| !name.is_empty()).unwrap_or(&id).to_string();
                (id, name)
            })
            .collect();
        if known.is_empty() {
            return Err(String::from("Azure offers no such check for this resource. Leave checks out to see all"));
        }
        let mut found = Found::default();
        known.sort_by_key(|(id, name)| !is_urgent(id, name));
        if known.len() > MAX_CHECKS {
            let more: Vec<String> = known.split_off(MAX_CHECKS).into_iter().map(|(id, _)| id).take(80).collect();
            found.notes.push(format!("these checks were not run, ask for them with checks: {}", more.join(", ")));
        }
        let slots = tokio::sync::Semaphore::new(CHECKS_AT_ONCE);
        let query = format!("api-version={version}&startTime={}&endTime={}", in_url(&from), in_url(&to));
        let until = tokio::time::Instant::now() + Duration::from_secs(16);
        let asked = futures_util::future::join_all(known.into_iter().map(|(check, name)| {
            let (slots, query) = (&slots, &query);
            async move {
                let work = async {
                    let _slot = slots.acquire().await.ok();
                    let path = format!("{id}/detectors/{check}?{query}");
                    tokio::time::timeout(DEADLINE_OF_A_CHECK, self.get(&path)).await.ok()?.ok()
                };
                let answer = tokio::time::timeout_at(until, work).await.ok().flatten();
                (check, name, answer)
            }
        }))
        .await;
        let (mut checks, mut unread) = (Vec::new(), Vec::new());
        for (check, name, answer) in asked {
            match answer {
                Some(answer) => {
                    let finding = finding_of(&answer);
                    // A check that only draws a chart says nothing in words. The values are in metrics.
                    if wanted.is_empty() && finding.said.first().is_some_and(|said| did_not_work(said)) {
                        unread.push(name);
                    } else if !finding.said.is_empty() || !wanted.is_empty() {
                        checks.push((check, name, finding));
                    }
                }
                None => unread.push(name),
            }
        }
        if checks.is_empty() && !unread.is_empty() {
            return Err(String::from("no check of Azure answered in time. Ask for a few of them with checks"));
        }
        found.total = checks.len();
        found.lines = vec![format!("checks of Azure for {} from {from} to {to}, {} gave a result in words", last_part(id), checks.len())];
        let mut room = MAX_CHARS;
        let all = check_lines(&checks, !wanted.is_empty());
        for line in &all {
            let short: String = line.chars().take(room).collect();
            room -= short.chars().count();
            if short.is_empty() {
                found.notes.push(String::from("not every check fits, so ask for single ones with checks"));
                break;
            }
            found.lines.push(short);
        }
        if !unread.is_empty() {
            found.notes.push(format!("no answer from: {}", unread.join(", ")));
        }
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(rows: Value) -> Value {
        let columns: Vec<Value> = ["Status", "Message", "Data.Name", "Data.Value", "Solutions"].iter().map(|name| json!({"columnName": name})).collect();
        json!({"properties": {"dataset": [{"table": {"columns": columns, "rows": rows}}, {"table": {"columns": [{"columnName": "Label"}], "rows": [["x"]]}}]}})
    }

    #[test]
    fn a_check_keeps_its_words_and_its_worst_level() {
        let found = finding_of(&answer(json!([
            ["Info", "Probe <b>failures</b>: 2", "Rate", "0 per hour", null], ["Critical", "Probe <b>failures</b>: 2", "Restarts", "4", null]
        ])));
        assert_eq!(found, Finding { level: 0, said: vec!["Probe failures : 2".into(), "Rate = 0 per hour".into(), "Restarts = 4".into()] });
        assert_eq!(plain("a < b <br/>c"), "a < b c");
        assert!(did_not_work("Sorry, we could not retrieve it") && is_urgent("functionExecutionErrors", "") && !is_urgent("azuredevops", "Releases"));
        assert_eq!(finding_of(&json!({})), Finding { level: 3, said: Vec::new() });
    }

    #[test]
    fn the_worst_stands_first_and_a_quiet_check_is_only_named() {
        let check = |id: &str, level: u8| (id.to_string(), format!("Check {id}"), Finding { level, said: vec!["x".repeat(400)] });
        let lines = check_lines(&[check("a", 3), check("b", 1), check("c", 0)], false);
        assert!(lines[0].starts_with("CRITICAL: Check c [c]") && lines[0].ends_with("...") && lines[1].starts_with("WARNING"), "{lines:?}");
        assert_eq!(lines[2], "nothing found by: Check a");
        assert!(check_lines(&[check("a", 3)], true)[0].len() > 400);
    }
}
