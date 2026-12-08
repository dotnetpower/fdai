//! Pure-Rust GitHub issue review ledger and worker claim label utilities.
//! Replaces `.github/skills/issue-processing/scripts/issue_review_ledger.py`
//! and `.github/skills/issue-processing/scripts/issue_worker_label.py`.
#![forbid(unsafe_code)]

use crate::repo_ops::canonical_json_bytes;
use ring::digest::{Context, SHA256};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

const DEFAULT_BATCH_SIZE: usize = 10;
const MAX_BATCH_SIZE: usize = 10;
const STATE_DIRECTORY: &str = "fdai-issue-processing";
const LEDGER_FILENAME: &str = "reviews.jsonl";
const VERDICTS: &[&str] = &["complete", "partial", "obsolete", "blocked"];
const ACTIONS: &[&str] = &["closed", "closed-not-planned", "kept-open", "review-needed", "deferred"];

const LABEL_PREFIX: &str = "inprogress:";
const LABEL_COLOR: &str = "FBCA04";
const MAX_LABEL_LENGTH: usize = 50;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Issue {
    pub number: i64,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
    pub state: String,
    pub labels: Vec<String>,
    pub url: String,
    pub body: String,
}

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        let hi = b >> 4;
        let lo = b & 0x0f;
        out.push(char::from(if hi < 10 { b'0' + hi } else { b'a' + (hi - 10) }));
        out.push(char::from(if lo < 10 { b'0' + lo } else { b'a' + (lo - 10) }));
    }
    out
}

fn utc_now_iso8601() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3600;
    let min = (rem % 3600) / 60;
    let sec = rem % 60;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);
    format!("{year:04}-{m:02}-{d:02}T{hour:02}:{min:02}:{sec:02}+00:00")
}

fn run_cmd(program: &str, args: &[&str]) -> Result<String, String> {
    let out = Command::new(program)
        .args(args)
        .output()
        .map_err(|e| format!("{program} invocation failed: {e}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let detail = if !stderr.is_empty() {
            stderr
        } else if !stdout.is_empty() {
            stdout
        } else {
            String::from("command failed")
        };
        return Err(detail);
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn resolve_repository(configured: Option<&str>) -> Result<String, String> {
    if let Some(repo) = configured.filter(|s| !s.trim().is_empty()) {
        return Ok(repo.trim().to_string());
    }
    let out = run_cmd("gh", &["repo", "view", "--json", "nameWithOwner", "--jq", ".nameWithOwner"])?;
    let repo = out.trim().to_string();
    if !repo.contains('/') {
        return Err(String::from("unable to resolve the current GitHub repository"));
    }
    Ok(repo)
}

fn default_ledger_path() -> Result<PathBuf, String> {
    let raw = run_cmd("git", &["rev-parse", "--path-format=absolute", "--git-common-dir"])?;
    Ok(PathBuf::from(raw.trim()).join(STATE_DIRECTORY).join(LEDGER_FILENAME))
}

fn head_sha() -> Result<String, String> {
    Ok(run_cmd("git", &["rev-parse", "HEAD"])?.trim().to_string())
}

fn parse_label_names(raw: Option<&Value>) -> Vec<String> {
    let mut names = BTreeSet::new();
    if let Some(arr) = raw.and_then(Value::as_array) {
        for item in arr {
            if let Some(name) = item.get("name").and_then(Value::as_str) {
                names.insert(name.to_string());
            }
        }
    }
    names.into_iter().collect()
}

fn issue_from_json(raw: &Value) -> Result<Issue, String> {
    let Some(obj) = raw.as_object() else {
        return Err(String::from("gh issue payload is not an object"));
    };
    let number = obj
        .get("number")
        .and_then(Value::as_i64)
        .ok_or_else(|| String::from("issue payload missing number"))?;
    Ok(Issue {
        number,
        title: obj.get("title").and_then(Value::as_str).unwrap_or("").to_string(),
        created_at: obj.get("createdAt").and_then(Value::as_str).unwrap_or("").to_string(),
        updated_at: obj.get("updatedAt").and_then(Value::as_str).unwrap_or("").to_string(),
        state: obj.get("state").and_then(Value::as_str).unwrap_or("").to_string(),
        labels: parse_label_names(obj.get("labels")),
        url: obj.get("url").and_then(Value::as_str).unwrap_or("").to_string(),
        body: obj.get("body").and_then(Value::as_str).unwrap_or("").to_string(),
    })
}

#[must_use]
pub fn issue_fingerprint(issue: &Issue) -> String {
    let payload = json!({
        "body": issue.body,
        "labels": issue.labels,
        "title": issue.title,
    });
    let mut ctx = Context::new(&SHA256);
    ctx.update(&canonical_json_bytes(&payload));
    hex_lower(ctx.finish().as_ref())
}

fn list_open_issues(repository: &str) -> Result<Vec<Issue>, String> {
    let output = run_cmd(
        "gh",
        &[
            "issue",
            "list",
            "--repo",
            repository,
            "--state",
            "open",
            "--search",
            "is:issue sort:created-asc",
            "--limit",
            "1000",
            "--json",
            "number,title,createdAt,updatedAt,state,labels,url,body",
        ],
    )?;
    let val: Value =
        serde_json::from_str(&output).map_err(|e| format!("invalid JSON from gh: {e}"))?;
    let Some(arr) = val.as_array() else {
        return Err(String::from("gh issue list did not return a JSON array"));
    };
    let mut issues = Vec::with_capacity(arr.len());
    for item in arr {
        if item.is_object() {
            issues.push(issue_from_json(item)?);
        }
    }
    issues.sort_by(|a, b| a.created_at.cmp(&b.created_at).then_with(|| a.number.cmp(&b.number)));
    Ok(issues)
}

fn get_issue(repository: &str, number: i64) -> Result<Issue, String> {
    let num_s = number.to_string();
    let output = run_cmd(
        "gh",
        &[
            "issue",
            "view",
            &num_s,
            "--repo",
            repository,
            "--json",
            "number,title,createdAt,updatedAt,state,labels,url,body",
        ],
    )?;
    let val: Value =
        serde_json::from_str(&output).map_err(|e| format!("invalid JSON from gh: {e}"))?;
    issue_from_json(&val)
}

pub fn read_ledger_events(path: &Path) -> Result<Vec<Value>, String> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let raw = fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let mut events = Vec::new();
    for (idx, line) in raw.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let ln = idx + 1;
        let event: Value = serde_json::from_str(line)
            .map_err(|e| format!("invalid ledger JSON at line {ln}: {e}"))?;
        let Some(obj) = event.as_object() else {
            return Err(format!("invalid ledger event at line {ln}"));
        };
        if obj.get("issue_number").and_then(Value::as_i64).is_none() {
            return Err(format!("invalid ledger event at line {ln}"));
        }
        let kind = obj.get("event").and_then(Value::as_str).unwrap_or("");
        if !matches!(kind, "reviewed" | "requeued") {
            return Err(format!("unknown ledger event at line {ln}"));
        }
        events.push(event);
    }
    Ok(events)
}

#[must_use]
pub fn latest_ledger_events(events: &[Value]) -> BTreeMap<i64, Value> {
    let mut latest = BTreeMap::new();
    for event in events {
        if let Some(num) = event.get("issue_number").and_then(Value::as_i64) {
            latest.insert(num, event.clone());
        }
    }
    latest
}

pub fn select_next_issues(
    issues: &[Issue],
    latest: &BTreeMap<i64, Value>,
    limit: usize,
) -> Result<Vec<Issue>, String> {
    if limit == 0 || limit > MAX_BATCH_SIZE {
        return Err(format!("batch limit must be between 1 and {MAX_BATCH_SIZE}"));
    }
    let mut sorted = issues.to_vec();
    sorted.sort_by(|a, b| a.created_at.cmp(&b.created_at).then_with(|| a.number.cmp(&b.number)));
    let mut selected = Vec::new();
    for issue in sorted {
        let fp = issue_fingerprint(&issue);
        let current_review = latest.get(&issue.number).is_some_and(|ev| {
            ev.get("event").and_then(Value::as_str) == Some("reviewed")
                && ev.get("issue_fingerprint").and_then(Value::as_str) == Some(fp.as_str())
        });
        if current_review {
            continue;
        }
        selected.push(issue);
        if selected.len() == limit {
            break;
        }
    }
    Ok(selected)
}

fn append_ledger_event(path: &Path, event: &Value) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
        }
    }
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|e| format!("open {}: {e}", path.display()))?;
    let line = String::from_utf8_lossy(&canonical_json_bytes(event)).into_owned();
    writeln!(file, "{line}").map_err(|e| format!("write {}: {e}", path.display()))?;
    file.sync_all()
        .map_err(|e| format!("fsync {}: {e}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

pub fn run_issue_review_ledger_cli(args: &[String]) -> Result<String, String> {
    let mut repo_arg: Option<String> = None;
    let mut ledger_arg: Option<PathBuf> = None;
    let mut rest: Vec<String> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--repo" => {
                i += 1;
                repo_arg = args.get(i).cloned();
            }
            "--ledger" => {
                i += 1;
                ledger_arg = args.get(i).map(PathBuf::from);
            }
            other => rest.push(other.to_string()),
        }
        i += 1;
    }
    let subcmd = rest
        .first()
        .map(String::as_str)
        .ok_or_else(|| String::from("subcommand required: next | status | record | requeue"))?;
    let sub_args = &rest[1..];
    let ledger = match ledger_arg {
        Some(p) => p,
        None => default_ledger_path()?,
    };

    match subcmd {
        "requeue" => {
            let number: i64 = sub_args
                .first()
                .and_then(|s| s.parse().ok())
                .ok_or_else(|| String::from("requeue requires an integer issue number"))?;
            let reason = sub_args
                .windows(2)
                .find(|w| w[0] == "--reason")
                .map(|w| w[1].clone())
                .ok_or_else(|| String::from("requeue requires --reason"))?;
            let ev = json!({
                "schema_version": 1,
                "event": "requeued",
                "issue_number": number,
                "requeued_at": utc_now_iso8601(),
                "requeued_head": head_sha()?,
                "reason": reason,
            });
            append_ledger_event(&ledger, &ev)?;
            Ok(format!("issue-review-ledger: requeued issue=#{number}"))
        }
        "record" => {
            let number: i64 = sub_args
                .first()
                .and_then(|s| s.parse().ok())
                .ok_or_else(|| String::from("record requires an integer issue number"))?;
            let verdict = sub_args
                .windows(2)
                .find(|w| w[0] == "--verdict")
                .map(|w| w[1].as_str())
                .ok_or_else(|| String::from("record requires --verdict"))?;
            if !VERDICTS.contains(&verdict) {
                return Err(format!("invalid verdict: {verdict}"));
            }
            let action = sub_args
                .windows(2)
                .find(|w| w[0] == "--action")
                .map(|w| w[1].as_str())
                .ok_or_else(|| String::from("record requires --action"))?;
            if !ACTIONS.contains(&action) {
                return Err(format!("invalid action: {action}"));
            }
            let evidence = sub_args
                .windows(2)
                .find(|w| w[0] == "--evidence")
                .map(|w| w[1].clone())
                .ok_or_else(|| String::from("record requires --evidence"))?;
            let repository = resolve_repository(repo_arg.as_deref())?;
            let issue = get_issue(&repository, number)?;
            let ev = json!({
                "schema_version": 1,
                "event": "reviewed",
                "issue_number": issue.number,
                "issue_title": issue.title,
                "issue_url": issue.url,
                "issue_state": issue.state,
                "issue_updated_at": issue.updated_at,
                "issue_fingerprint": issue_fingerprint(&issue),
                "reviewed_at": utc_now_iso8601(),
                "reviewed_head": head_sha()?,
                "verdict": verdict,
                "action": action,
                "evidence": evidence,
            });
            append_ledger_event(&ledger, &ev)?;
            Ok(format!(
                "issue-review-ledger: recorded issue=#{} verdict={verdict}",
                issue.number
            ))
        }
        "status" => {
            let repository = resolve_repository(repo_arg.as_deref())?;
            let issues = list_open_issues(&repository)?;
            let events = read_ledger_events(&ledger)?;
            let latest = latest_ledger_events(&events);
            let mut current = 0_usize;
            let mut stale = 0_usize;
            for issue in &issues {
                if let Some(ev) = latest.get(&issue.number) {
                    if ev.get("event").and_then(Value::as_str) == Some("reviewed") {
                        if ev.get("issue_fingerprint").and_then(Value::as_str)
                            == Some(issue_fingerprint(issue).as_str())
                        {
                            current += 1;
                        } else {
                            stale += 1;
                        }
                    }
                }
            }
            let reviewed_total = latest
                .values()
                .filter(|ev| ev.get("event").and_then(Value::as_str) == Some("reviewed"))
                .count();
            Ok(format!(
                "issue-review-ledger: open={} current_open_reviews={current} changed_since_review={stale} reviewed_total={reviewed_total} unreviewed_open={}",
                issues.len(),
                issues.len().saturating_sub(current)
            ))
        }
        "next" => {
            let limit = sub_args
                .windows(2)
                .find(|w| w[0] == "--limit")
                .map(|w| w[1].parse::<usize>())
                .transpose()
                .map_err(|_| String::from("invalid --limit"))?
                .unwrap_or(DEFAULT_BATCH_SIZE);
            let as_json = sub_args.iter().any(|a| a == "--json");
            let repository = resolve_repository(repo_arg.as_deref())?;
            let issues = list_open_issues(&repository)?;
            let events = read_ledger_events(&ledger)?;
            let latest = latest_ledger_events(&events);
            let selected = select_next_issues(&issues, &latest, limit)?;
            if as_json {
                let arr: Vec<Value> = selected
                    .iter()
                    .map(|issue| {
                        json!({
                            "number": issue.number,
                            "title": issue.title,
                            "created_at": issue.created_at,
                            "updated_at": issue.updated_at,
                            "state": issue.state,
                            "labels": issue.labels,
                            "url": issue.url,
                            "body": issue.body,
                            "fingerprint": issue_fingerprint(issue),
                        })
                    })
                    .collect();
                serde_json::to_string_pretty(&arr).map_err(|e| format!("serialize failed: {e}"))
            } else {
                let mut out = String::from("number\tcreated_at\ttitle");
                for issue in &selected {
                    out.push_str(&format!("\n{}\t{}\t{}", issue.number, issue.created_at, issue.title));
                }
                Ok(out)
            }
        }
        other => Err(format!("unknown issue-review-ledger subcommand: {other}")),
    }
}

// =========================================================================
// issue-worker-label
// =========================================================================

pub fn label_for_hostname(hostname: &str) -> Result<String, String> {
    let raw = hostname.trim().to_ascii_lowercase();
    let mut normalized = String::with_capacity(raw.len());
    let mut prev_dash = false;
    for ch in raw.chars() {
        if ch.is_ascii_lowercase() || ch.is_ascii_digit() || matches!(ch, '.' | '_' | '-') {
            if ch == '-' {
                if !prev_dash {
                    normalized.push('-');
                    prev_dash = true;
                }
            } else {
                normalized.push(ch);
                prev_dash = false;
            }
        } else if !prev_dash {
            normalized.push('-');
            prev_dash = true;
        }
    }
    let trimmed = normalized.trim_matches(['.', '-', '_']);
    let cap = MAX_LABEL_LENGTH.saturating_sub(LABEL_PREFIX.len());
    let bounded: String = trimmed.chars().take(cap).collect();
    let final_part = bounded.trim_end_matches(['.', '-', '_']);
    if final_part.is_empty() {
        return Err(String::from("hostname does not contain a valid label identity"));
    }
    Ok(format!("{LABEL_PREFIX}{final_part}"))
}

fn current_hostname() -> Result<String, String> {
    if let Ok(h) = fs::read_to_string("/proc/sys/kernel/hostname") {
        let t = h.trim();
        if !t.is_empty() {
            return Ok(t.to_string());
        }
    }
    Ok(run_cmd("hostname", &[])?.trim().to_string())
}

fn issue_labels(repository: &str, number: i64) -> Result<BTreeSet<String>, String> {
    let num_s = number.to_string();
    let output = run_cmd(
        "gh",
        &["issue", "view", &num_s, "--repo", repository, "--json", "labels"],
    )?;
    let val: Value =
        serde_json::from_str(&output).map_err(|e| format!("invalid JSON from gh: {e}"))?;
    Ok(parse_label_names(val.get("labels")).into_iter().collect())
}

fn foreign_worker_labels(labels: &BTreeSet<String>, current: &str) -> Vec<String> {
    labels
        .iter()
        .filter(|l| l.starts_with(LABEL_PREFIX) && l.as_str() != current)
        .cloned()
        .collect()
}

pub fn run_issue_worker_label_cli(args: &[String]) -> Result<String, String> {
    let mut repo_arg: Option<String> = None;
    let mut rest: Vec<String> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--repo" {
            i += 1;
            repo_arg = args.get(i).cloned();
        } else {
            rest.push(args[i].clone());
        }
        i += 1;
    }
    let subcmd = rest
        .first()
        .map(String::as_str)
        .ok_or_else(|| String::from("subcommand required: claim | release"))?;
    if !matches!(subcmd, "claim" | "release") {
        return Err(format!("unknown issue-worker-label subcommand: {subcmd}"));
    }
    let mut issue_numbers = Vec::new();
    for s in &rest[1..] {
        let n = s
            .parse::<i64>()
            .map_err(|_| format!("invalid issue number: {s}"))?;
        issue_numbers.push(n);
    }
    if issue_numbers.is_empty() {
        return Err(String::from("at least one issue number is required"));
    }
    let repository = resolve_repository(repo_arg.as_deref())?;
    let host = current_hostname()?;
    let label = label_for_hostname(&host)?;

    if subcmd == "claim" {
        let mut by_issue = BTreeMap::new();
        for &num in &issue_numbers {
            let labels = issue_labels(&repository, num)?;
            let foreign = foreign_worker_labels(&labels, &label);
            if !foreign.is_empty() {
                return Err(format!(
                    "issue #{num} is already claimed by {}",
                    foreign.join(", ")
                ));
            }
            by_issue.insert(num, labels);
        }
        let pending: Vec<i64> = issue_numbers
            .iter()
            .copied()
            .filter(|n| by_issue.get(n).is_some_and(|ls| !ls.contains(&label)))
            .collect();
        if !pending.is_empty() {
            let _ = run_cmd(
                "gh",
                &[
                    "label",
                    "create",
                    &label,
                    "--repo",
                    &repository,
                    "--color",
                    LABEL_COLOR,
                    "--description",
                    "Issue review currently claimed by this worker.",
                    "--force",
                ],
            )?;
        }
        for num in pending {
            let num_s = num.to_string();
            let _ = run_cmd(
                "gh",
                &["issue", "edit", &num_s, "--repo", &repository, "--add-label", &label],
            )?;
            let final_labels = issue_labels(&repository, num)?;
            if !final_labels.contains(&label)
                || !foreign_worker_labels(&final_labels, &label).is_empty()
            {
                return Err(format!("unable to verify worker claim for issue #{num}"));
            }
        }
    } else {
        let mut failures = Vec::new();
        for num in issue_numbers {
            let res: Result<(), String> = (|| {
                if !issue_labels(&repository, num)?.contains(&label) {
                    return Ok(());
                }
                let num_s = num.to_string();
                let _ = run_cmd(
                    "gh",
                    &["issue", "edit", &num_s, "--repo", &repository, "--remove-label", &label],
                )?;
                if issue_labels(&repository, num)?.contains(&label) {
                    return Err(format!("unable to verify worker release for issue #{num}"));
                }
                Ok(())
            })();
            if let Err(e) = res {
                failures.push(format!("issue #{num}: {e}"));
            }
        }
        if !failures.is_empty() {
            return Err(failures.join("; "));
        }
    }
    Ok(format!("issue-worker-label: {subcmd} label={label}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_hostname_label_and_selects_unreviewed_issues() {
        assert_eq!(label_for_hostname("My_Dev--Box.01"), Ok(String::from("inprogress:my_dev-box.01")));
        assert!(label_for_hostname("...").is_err());

        let i1 = Issue {
            number: 1,
            title: String::from("Alpha"),
            created_at: String::from("2026-01-01T00:00:00Z"),
            updated_at: String::from("2026-01-01T00:00:00Z"),
            state: String::from("OPEN"),
            labels: vec![String::from("bug")],
            url: String::from("https://example.invalid/1"),
            body: String::from("body"),
        };
        let i2 = Issue {
            number: 2,
            title: String::from("Beta"),
            created_at: String::from("2026-01-02T00:00:00Z"),
            updated_at: String::from("2026-01-02T00:00:00Z"),
            state: String::from("OPEN"),
            labels: Vec::new(),
            url: String::from("https://example.invalid/2"),
            body: String::from("body2"),
        };
        let mut latest = BTreeMap::new();
        latest.insert(
            1,
            json!({
                "event": "reviewed",
                "issue_number": 1,
                "issue_fingerprint": issue_fingerprint(&i1),
            }),
        );
        let picked = select_next_issues(&[i2.clone(), i1], &latest, 5);
        assert_eq!(picked, Ok(vec![i2]));
    }
}
