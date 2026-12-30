// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Explains one run from its log file, so an engineer who was not there understands it at once.
//!
//! The order follows the questions: did it work, what was asked, where did the time go, what did the network
//! block, what did the script do differently from the plan, what exists now, and what is still open.

use crate::hub_bootstrap_egress::{evidence_line, parse_network_checks, parse_network_evidence, parse_plan_checks, NetworkCheck};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Prefix of a line in which the script reports the state of one resource at the end of a run.
pub const RUN_FACT_PREFIX: &str = "FDAI_RUN_FACT_JSON=";
const TAIL_LINES_AFTER_FAILURE: usize = 120;
/// Time without output that is worth a line in the report.
const QUIET_SECS: u64 = 60;
const MAX_MESSAGES: usize = 80;

struct Line<'a> {
    secs: u64,
    stage: &'a str,
    text: &'a str,
}

/// Splits `<time> <seconds>s <stage> | <text>`.
fn parse_line(raw: &str) -> Option<Line<'_>> {
    let (head, text) = raw.split_once(" | ")?;
    let mut fields = head.split_whitespace();
    let _time = fields.next()?;
    let secs = fields.next()?.strip_suffix('s')?.parse().ok()?;
    Some(Line { secs, stage: fields.next()?, text })
}

fn clock(secs: u64) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

/// Removes the script name, so the same warning of two scripts counts as one.
fn message(text: &str) -> &str {
    let text = text.trim();
    match text.strip_prefix('[').and_then(|rest| rest.split_once("] ")) {
        Some((tag, rest)) if tag.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') => rest.trim(),
        _ => text,
    }
}

fn is_repeat(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    ["retry", "retrying", "trying again", "tries again", "started again", "waiting for", "attempt "].iter().any(|w| lower.contains(w))
}

#[derive(Default)]
struct Stage {
    name: String,
    start: Option<u64>,
    end: Option<u64>,
    state: &'static str,
}

fn stages(lines: &[Line<'_>]) -> Vec<Stage> {
    let mut out: Vec<Stage> = Vec::new();
    for line in lines {
        let Some((marker, name)) = line.text.trim().strip_prefix("FDAI_STAGE_").and_then(|r| r.split_once('=')) else { continue };
        let at = out.iter().position(|s| s.name == name).unwrap_or_else(|| {
            out.push(Stage { name: name.to_string(), ..Stage::default() });
            out.len() - 1
        });
        let stage = &mut out[at];
        match marker {
            "START" => {
                stage.start.get_or_insert(line.secs);
                stage.state = "not finished";
            }
            "DONE" => {
                stage.end = Some(line.secs);
                stage.state = "done";
            }
            "SKIPPED" => {
                stage.end = Some(line.secs);
                stage.state = "skipped, verified earlier";
            }
            "REPAIRED" => {
                stage.end = Some(line.secs);
                stage.state = "repaired";
            }
            _ => {}
        }
    }
    out
}

/// Equal messages once, with their number and the first time.
fn grouped<'a>(lines: &'a [Line<'a>], keep: impl Fn(&str) -> bool) -> Vec<(u64, &'a str, &'a str, usize)> {
    let mut out: Vec<(u64, &str, &str, usize)> = Vec::new();
    for line in lines {
        let text = message(line.text);
        if !keep(text) {
            continue;
        }
        match out.iter_mut().find(|(_, _, known, _)| *known == text) {
            Some(entry) => entry.3 += 1,
            None => out.push((line.secs, line.stage, text, 1)),
        }
    }
    out
}

fn write_messages(out: &mut String, title: &str, rows: &[(u64, &str, &str, usize)]) {
    let _ = writeln!(out, "\n## {title}: {}\n", rows.len());
    for (secs, stage, text, count) in rows.iter().take(MAX_MESSAGES) {
        let times = if *count > 1 { format!(" ({count} times)") } else { String::new() };
        let _ = writeln!(out, "- {} {stage}: {text}{times}", clock(*secs));
    }
    if rows.len() > MAX_MESSAGES {
        let _ = writeln!(out, "- ... {} more in the log file", rows.len() - MAX_MESSAGES);
    }
}

fn write_checks(out: &mut String, title: &str, checks: &[NetworkCheck]) {
    if checks.is_empty() {
        return;
    }
    let _ = writeln!(out, "\n## {title}\n");
    for check in checks {
        let _ = writeln!(out, "- {} {}: {}", check.status.to_uppercase(), check.id, check.detail);
    }
}

/// Facts of the script about the resources at the end, by group.
fn run_facts(output: &str) -> BTreeMap<String, Vec<Value>> {
    let mut out: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for raw in output.lines().filter_map(|l| l.split_once(RUN_FACT_PREFIX)).map(|(_, raw)| raw) {
        let Ok(fact) = serde_json::from_str::<Value>(raw.trim()) else { continue };
        let rows = out.entry(fact["group"].as_str().unwrap_or("other").to_string()).or_default();
        // A later reading of the same resource replaces the earlier one.
        rows.retain(|r| r["name"] != fact["name"]);
        rows.push(fact);
    }
    out
}

fn write_facts(out: &mut String, facts: &BTreeMap<String, Vec<Value>>) {
    for (group, rows) in facts {
        let _ = writeln!(out, "\n### {group}\n");
        for row in rows {
            let field = |k: &str| row[k].as_str().unwrap_or("");
            let _ = writeln!(out, "- {} {}: {}", field("state").to_uppercase(), field("name"), field("detail"));
        }
    }
}

/// The report of a run as Markdown.
#[must_use]
pub fn render_report(log: &str) -> String {
    let mut head: BTreeMap<&str, &str> = BTreeMap::new();
    let mut planned: Vec<&str> = Vec::new();
    let mut lines: Vec<Line<'_>> = Vec::new();
    for raw in log.lines() {
        if let Some((key, value)) = raw.strip_prefix("# ").and_then(|r| r.split_once(": ")) {
            if key == "planned" {
                planned.push(value);
            } else {
                head.insert(key, value);
            }
        } else if let Some(line) = parse_line(raw) {
            lines.push(line);
        }
    }
    let get = |key: &str| head.get(key).copied().unwrap_or("-");
    let last = lines.last().map_or(0, |l| l.secs);
    let total = head.get("seconds").and_then(|s| s.parse().ok()).unwrap_or(last);
    let stages = stages(&lines);
    // The Azure CLI prints these on every healthy run. They stay in the complete log.
    let noise = |t: &str| t.trim() == "WARNING:" || t.contains("has been altered by the following extension");
    let warnings = grouped(&lines, |t| t.starts_with("WARN") && !noise(t));
    let errors = grouped(&lines, |t| t.starts_with("ERROR"));
    let repeats = grouped(&lines, |t| is_repeat(t) && !t.starts_with("WARN") && !t.starts_with("ERROR") && !t.contains("_JSON="));
    let facts = run_facts(log);
    let network = parse_network_checks(log);
    let blocked: Vec<&str> =
        network.iter().filter(|c| matches!(c.status.as_str(), "fail" | "warn")).filter_map(|c| c.id.strip_prefix("channel:")).collect();
    let bad_facts = facts.values().flatten().filter(|f| f["state"] != "ok").count();
    let result = get("result");

    let mut out = String::new();
    let _ = writeln!(out, "# FDAI {} report: {}\n", get("run"), get("resource group"));
    let _ = writeln!(out, "## Summary\n");
    let _ = writeln!(
        out,
        "- Result: {}",
        if result == "-" { "no result was written: the run still works, or the Hub was stopped" } else { result }
    );
    if let Some(cause) = head.get("cause") {
        let _ = writeln!(out, "- Cause: {cause}");
    }
    if let Some(open) = stages.iter().find(|s| s.state == "not finished").filter(|_| !result.starts_with("succeeded")) {
        let _ = writeln!(out, "- Stopped in stage: {}", open.name);
    }
    let _ = writeln!(out, "- Time: {} from {} to {}", clock(total), get("started"), get("finished"));
    let _ = writeln!(
        out,
        "- Errors: {}, warnings: {}, blocked addresses: {}, resources that need attention: {bad_facts}",
        errors.len(),
        warnings.len(),
        if blocked.is_empty() { String::from("none found") } else { blocked.join(", ") },
    );

    let _ = writeln!(out, "\n## Inputs\n");
    for key in ["hub", "job", "target", "version", "edition", "subscription", "resource group", "region", "runtime", "network", "vnet", "egress", "private dns", "command"] {
        let _ = writeln!(out, "- {key}: {}", get(key));
    }

    let _ = writeln!(out, "\n## Stages\n\n| Stage | From | Time | State |\n|---|---|---|---|");
    for stage in &stages {
        let start = stage.start.or(stage.end).unwrap_or(0);
        let took = stage.end.unwrap_or(last).saturating_sub(start);
        let _ = writeln!(out, "| {} | {} | {} | {} |", stage.name, clock(start), clock(took), stage.state);
    }
    let mut quiet: Vec<(u64, &Line<'_>)> =
        lines.windows(2).map(|w| (w[1].secs.saturating_sub(w[0].secs), &w[0])).filter(|(gap, _)| *gap >= QUIET_SECS).collect();
    quiet.sort_by_key(|(gap, _)| std::cmp::Reverse(*gap));
    if !quiet.is_empty() {
        let _ = writeln!(out, "\nLongest times without output:\n");
        for (gap, line) in quiet.iter().take(8) {
            let text: String = message(line.text).chars().take(160).collect();
            let _ = writeln!(out, "- {} after {} {}: {text}", clock(*gap), clock(line.secs), line.stage);
        }
    }

    write_checks(&mut out, "Checks before the first change", &parse_plan_checks(log));
    write_checks(&mut out, "Network", &network);
    let evidence = parse_network_evidence(log);
    if !evidence.is_empty() {
        let _ = writeln!(out);
        for fact in &evidence {
            let _ = writeln!(out, "- {}", evidence_line(fact));
        }
    }
    write_messages(&mut out, "Errors", &errors);
    write_messages(&mut out, "Warnings", &warnings);
    write_messages(&mut out, "Repeats and waits", &repeats);

    let _ = writeln!(out, "\n## State at the end");
    if facts.is_empty() {
        let _ = writeln!(out, "\nThe run ended before the script read the resources.");
    }
    write_facts(&mut out, &facts);
    if !planned.is_empty() {
        let _ = writeln!(out, "\n## Planned resources: {}\n", planned.len());
        for row in &planned {
            let _ = writeln!(out, "- {row}");
        }
    }
    if !result.starts_with("succeeded") && !lines.is_empty() {
        let _ = writeln!(out, "\n## Last output\n\n```text");
        for line in lines.iter().skip(lines.len().saturating_sub(TAIL_LINES_AFTER_FAILURE)) {
            let _ = writeln!(out, "{} {} | {}", clock(line.secs), line.stage, line.text);
        }
        let _ = writeln!(out, "```");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = "# run: installation\n# resource group: rg-demo\n# started: 2026-01-01T00:00:00Z\n# planned: ca_core ca-core (Microsoft.App/containerApps)\n\
2026-01-01T00:00:01Z     1s start | FDAI_STAGE_START=providers_rg\n\
2026-01-01T00:00:05Z     5s providers_rg | FDAI_STAGE_DONE=providers_rg\n\
2026-01-01T00:00:06Z     6s db_migrations | FDAI_STAGE_START=db_migrations\n\
2026-01-01T00:03:06Z   186s db_migrations | FDAI_NETWORK_CHECK_JSON={\"id\":\"channel:hub.example\",\"status\":\"fail\",\"detail\":\"hub.example: TCP 443 is blocked\"}\n\
2026-01-01T00:03:07Z   187s db_migrations | WARNING:\n\
2026-01-01T00:03:07Z   187s db_migrations | WARNING: The behavior of this command has been altered by the following extension: containerapp\n\
2026-01-01T00:03:07Z   187s db_migrations | [network-egress] WARN: hub.example is blocked | the installation continues.\n\
2026-01-01T00:03:08Z   188s db_migrations | [network-egress] WARN: hub.example is blocked | the installation continues.\n\
2026-01-01T00:03:09Z   189s db_migrations | FDAI_RUN_FACT_JSON={\"group\":\"Container apps\",\"name\":\"ca-core\",\"state\":\"attention\",\"detail\":\"old\"}\n\
2026-01-01T00:03:10Z   190s db_migrations | FDAI_RUN_FACT_JSON={\"group\":\"Container apps\",\"name\":\"ca-core\",\"state\":\"ok\",\"detail\":\"ready\"}\n";

    #[test]
    fn the_report_answers_what_happened_where_the_time_went_and_what_was_blocked() {
        let report = render_report(&format!("{LOG}# seconds: 200\n# result: failed (exit code 1)\n# cause: quota: ask for more\n"));
        for text in [
            "- Result: failed (exit code 1)",
            "- Cause: quota: ask for more",
            "- Stopped in stage: db_migrations",
            "- Time: 3:20",
            "Errors: 0, warnings: 1, blocked addresses: hub.example, resources that need attention: 0",
            "| providers_rg | 0:01 | 0:04 | done |",
            "| db_migrations | 0:06 | 3:04 | not finished |",
            "- 3:00 after 0:06 db_migrations",
            "is blocked | the installation continues. (2 times)",
            "- OK ca-core: ready",
            "- ca_core ca-core",
            "## Last output",
        ] {
            assert!(report.contains(text), "missing {text:?} in:\n{report}");
        }
    }

    #[test]
    fn a_run_without_a_result_says_so_and_a_good_run_has_no_raw_output() {
        assert!(render_report(LOG).contains("no result was written"));
        assert!(!render_report(&format!("{LOG}# result: succeeded (exit code 0)\n")).contains("## Last output"));
    }
}
