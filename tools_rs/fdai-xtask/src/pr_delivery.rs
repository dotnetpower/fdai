// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use serde_json::Value;
use std::fs::OpenOptions;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const TOTAL: Duration = Duration::from_secs(2 * 60 * 60);
const NO_PROGRESS: Duration = Duration::from_secs(30 * 60);
const INTERVAL: Duration = Duration::from_secs(30);
const FIELDS: &str = "state,headRefOid,baseRefName,mergeStateStatus,reviewDecision,isDraft,autoMergeRequest,statusCheckRollup,mergeCommit";
const WORKSPACE_CHECK: &str = "Pure-Rust workspace check, xtask, SQL migrations & tests";
const WORKSPACE_AGGREGATE: &str = "required";
const CONTAINER_AGGREGATE: &str = "container PR validation";
const CONTAINER_WORKFLOW: &str =
    include_str!("../../../.github/workflows/container-supply-chain.yml");

struct Target<'a> {
    repo: &'a str,
    pr: &'a str,
    base: &'a str,
    head: &'a str,
}

fn valid_ref(value: &str) -> bool {
    value.split('/').all(|segment| {
        !segment.is_empty()
            && !segment.starts_with(['.', '-'])
            && segment
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    })
}

fn valid_sha(value: &str) -> bool {
    value.len() == 40 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

impl<'a> Target<'a> {
    fn parse(args: &'a [String]) -> Result<Self, String> {
        if let [repo, pr, base, head] = args {
            if repo.split('/').count() == 2
                && valid_ref(repo)
                && pr.bytes().all(|b| b.is_ascii_digit())
                && pr.parse::<u64>().is_ok_and(|number| number > 0)
                && valid_ref(base)
                && valid_sha(head)
            {
                return Ok(Self {
                    repo,
                    pr,
                    base,
                    head,
                });
            }
        }
        Err(
            "Usage: fdai-xtask pr-delivery-watch OWNER/REPO PR_NUMBER BASE EXPECTED_HEAD_SHA"
                .into(),
        )
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Decision<'a> {
    Wait,
    Merge,
    Verify(&'a str),
}

fn text<'a>(value: &'a Value, field: &str) -> Result<&'a str, String> {
    value[field]
        .as_str()
        .ok_or_else(|| format!("GitHub response lacks a string {field}"))
}

fn decide<'a>(
    target: &Target<'_>,
    pr: &'a Value,
    require_container: bool,
) -> Result<Decision<'a>, String> {
    if text(pr, "headRefOid")? != target.head || text(pr, "baseRefName")? != target.base {
        return Err("PR head or base changed; verify a new candidate before resuming".into());
    }
    match text(pr, "state")? {
        "MERGED" => {
            let sha = text(&pr["mergeCommit"], "oid")?;
            if !valid_sha(sha) {
                return Err("GitHub did not report a valid merge SHA".into());
            }
            return Ok(Decision::Verify(sha));
        }
        "OPEN" => {}
        state => return Err(format!("PR is not open: {state:?}")),
    }
    if pr["isDraft"].as_bool() != Some(false) || pr.get("autoMergeRequest") != Some(&Value::Null) {
        return Err(
            "PR is a draft or has an unverified auto-merge setting; check it before resuming"
                .into(),
        );
    }
    let checks = pr["statusCheckRollup"]
        .as_array()
        .ok_or("GitHub did not return PR checks")?;
    let mut pending = false;
    let mut required = vec![WORKSPACE_CHECK, WORKSPACE_AGGREGATE];
    if require_container {
        required.push(CONTAINER_AGGREGATE);
    }
    let mut passed = Vec::new();
    for check in checks {
        let (name, state) = match check.get("status") {
            Some(_) => {
                let name = text(check, "name")?;
                match text(check, "status")? {
                    "COMPLETED" => (name, text(check, "conclusion")?),
                    "QUEUED" | "IN_PROGRESS" | "WAITING" | "PENDING" | "REQUESTED" => {
                        (name, "PENDING")
                    }
                    status => {
                        return Err(format!("Unexpected check status {status:?} for {name:?}"))
                    }
                }
            }
            None => (text(check, "context")?, text(check, "state")?),
        };
        match state {
            "SUCCESS" => passed.push(name),
            "SKIPPED" if !required.contains(&name) => {}
            "EXPECTED" | "PENDING" => pending = true,
            _ => {
                return Err(format!(
                    "CI check {name:?} ended with {state:?}; diagnose this head"
                ))
            }
        }
    }
    let merge_state = text(pr, "mergeStateStatus")?;
    let review = text(pr, "reviewDecision")?;
    match merge_state {
        "BEHIND" | "DIRTY" | "DRAFT" => {
            return Err(format!("PR cannot merge in state {merge_state:?}"))
        }
        _ if pending || required.iter().any(|name| !passed.contains(name)) => {
            return Ok(Decision::Wait)
        }
        _ if !matches!(review, "" | "APPROVED") => {
            return Err(format!(
                "PR is not eligible for protected merge: review {review:?}"
            ))
        }
        "UNKNOWN" | "BLOCKED" | "UNSTABLE" | "HAS_HOOKS" => return Ok(Decision::Wait),
        "CLEAN" => {}
        _ => {
            return Err(format!(
                "PR is not eligible for protected merge: {merge_state:?}"
            ))
        }
    }
    Ok(Decision::Merge)
}

fn command(
    cwd: &Path,
    program: &str,
    args: &[&str],
    operation: &str,
    deadline: Instant,
) -> Result<String, String> {
    let seconds = deadline
        .saturating_duration_since(Instant::now())
        .as_secs()
        .min(25);
    if seconds == 0 {
        return Err("Delivery deadline reached".into());
    }
    let limit = seconds.to_string();
    let output = Command::new("timeout")
        .args(["--kill-after=2s", &limit, program])
        .args(args)
        .current_dir(cwd)
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_PAGER", "cat")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("Could not start {operation}: {error}"))?;
    if !output.status.success() {
        return Err(format!("{operation} failed ({})", output.status));
    }
    String::from_utf8(output.stdout)
        .map_err(|error| format!("{operation} returned invalid UTF-8: {error}"))
}

fn watch(
    target: &Target<'_>,
    require_container: bool,
    end: Instant,
    mut github: impl FnMut(&[&str], &str, Instant) -> Result<String, String>,
    mut wait: impl FnMut(Duration),
) -> Result<String, String> {
    let mut last_progress = Instant::now();
    let mut previous = None;
    let mut merge_requested = false;
    let mut merge_error = None;
    loop {
        let deadline = end.min(last_progress + NO_PROGRESS);
        if Instant::now() >= deadline {
            return Err("CI monitoring expired before a verified merge".into());
        }
        let payload = github(
            &[
                "pr",
                "view",
                target.pr,
                "--repo",
                target.repo,
                "--json",
                FIELDS,
            ],
            "Read pinned pull request",
            deadline,
        )?;
        let pr: Value = serde_json::from_str(&payload)
            .map_err(|error| format!("Invalid GitHub PR response: {error}"))?;
        let decision = decide(target, &pr, require_container)?;
        if !matches!(decision, Decision::Verify(_)) {
            if let Some(error) = merge_error {
                return Err(format!(
                    "{error}; GitHub did not verify a merge, no retry was sent"
                ));
            }
        }
        if previous.as_ref() != Some(&pr) {
            last_progress = Instant::now();
            println!("PR #{}: {decision:?}", target.pr);
        }
        match decision {
            Decision::Wait => {}
            Decision::Merge if !merge_requested => {
                merge_error = github(
                    &[
                        "pr",
                        "merge",
                        target.pr,
                        "--repo",
                        target.repo,
                        "--squash",
                        "--match-head-commit",
                        target.head,
                    ],
                    "Protected GitHub merge",
                    deadline,
                )
                .err();
                merge_requested = true;
            }
            Decision::Merge => {}
            Decision::Verify(sha) => {
                let endpoint = format!("repos/{}/compare/{sha}...{}", target.repo, target.base);
                let status = github(
                    &["api", &endpoint, "--jq", ".status"],
                    "Verify merge on remote base",
                    deadline,
                )?;
                return match status.trim() {
                    "identical" | "ahead" => Ok(format!(
                        "PR #{} merged; {sha} is reachable from {}",
                        target.pr, target.base
                    )),
                    _ => Err(
                        "GitHub does not report the merge SHA as an ancestor of the base".into(),
                    ),
                };
            }
        }
        previous = Some(pr);
        wait(
            INTERVAL.min(
                end.min(last_progress + NO_PROGRESS)
                    .saturating_duration_since(Instant::now()),
            ),
        );
    }
}

fn container_paths(workflow: &str) -> Result<Vec<String>, String> {
    let paths = workflow
        .split_once("\n  pull_request:\n    paths:\n")
        .and_then(|(_, rest)| rest.split_once("\n  workflow_dispatch:"))
        .map(|(paths, _)| paths)
        .ok_or("Cannot identify the container workflow's pull request paths")?;
    paths
        .lines()
        .map(|line| {
            let path = line
                .strip_prefix("      - \"")
                .and_then(|line| line.strip_suffix('"'))
                .filter(|path| !path.is_empty() && !path.starts_with(['!', '/']))
                .ok_or("Unsupported container workflow path filter")?;
            Ok(format!(":(glob){path}"))
        })
        .collect()
}

pub fn run(root: &Path, args: &[String]) -> Result<String, String> {
    let target = Target::parse(args)?;
    let deadline = Instant::now() + TOTAL;
    let common = command(
        root,
        "git",
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        "Locate Git state directory",
        deadline,
    )?;
    let lock = Path::new(common.trim()).join(format!(
        "fdai-pr-watch-{}-{}",
        target.repo.replace('/', "-"),
        target.pr
    ));
    let lease = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&lock)
        .map_err(|error| format!("Cannot open PR watcher lease {}: {error}", lock.display()))?;
    lease.try_lock().map_err(|error| {
        format!(
            "Cannot acquire PR watcher lease {}: {error}",
            lock.display()
        )
    })?;
    let paths = container_paths(CONTAINER_WORKFLOW)?;
    let range = format!("refs/remotes/origin/{}...{}", target.base, target.head);
    let mut args = vec!["diff", "--name-only", "--no-renames", &range, "--"];
    args.extend(paths.iter().map(String::as_str));
    let require_container = !command(
        root,
        "git",
        &args,
        "Determine required container CI for the pinned commit",
        deadline,
    )?
    .is_empty();
    watch(
        &target,
        require_container,
        deadline,
        |args, operation, limit| command(root, "gh", args, operation, limit),
        std::thread::sleep,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const HEAD: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const MERGE_SHA: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const TARGET: Target<'static> = Target {
        repo: "example/project",
        pr: "17",
        base: "main",
        head: HEAD,
    };

    fn snapshot(checks: Value) -> Value {
        json!({
            "state": "OPEN", "headRefOid": HEAD, "baseRefName": "main",
            "mergeStateStatus": "CLEAN", "reviewDecision": "", "isDraft": false,
            "autoMergeRequest": null, "statusCheckRollup": checks,
        })
    }

    fn passed_checks() -> Value {
        json!([
            {"name":WORKSPACE_CHECK,"status":"COMPLETED","conclusion":"SUCCESS"},
            {"name":WORKSPACE_AGGREGATE,"status":"COMPLETED","conclusion":"SUCCESS"}
        ])
    }

    #[test]
    fn pending_ci_is_never_mergeable_even_if_github_reports_clean() {
        for checks in [
            json!([]),
            json!([{"name":"Verify CI source admission","status":"COMPLETED","conclusion":"SUCCESS"}]),
            json!([{"name":WORKSPACE_CHECK,"status":"COMPLETED","conclusion":"SUCCESS"}]),
            json!([{"name":"Build","status":"IN_PROGRESS","conclusion":""}]),
            json!([{"context":"Build","state":"PENDING"}]),
        ] {
            assert_eq!(
                decide(&TARGET, &snapshot(checks), false),
                Ok(Decision::Wait)
            );
        }
    }

    #[test]
    fn failed_ci_stops_even_with_other_checks_pending() {
        let pr = snapshot(json!([
            {"name":"Build","status":"IN_PROGRESS","conclusion":""},
            {"context":"Policy","state":"FAILURE"}
        ]));
        assert!(matches!(decide(&TARGET, &pr, false), Err(error) if error.contains("Policy")));
    }

    #[test]
    fn all_checks_must_pass_on_the_pinned_head_and_reviews_remain_effective() {
        let mut pr = snapshot(passed_checks());
        assert_eq!(decide(&TARGET, &pr, false), Ok(Decision::Merge));
        assert_eq!(decide(&TARGET, &pr, true), Ok(Decision::Wait));
        pr["mergeStateStatus"] = json!("BLOCKED");
        assert_eq!(decide(&TARGET, &pr, false), Ok(Decision::Wait));
        pr["reviewDecision"] = json!("REVIEW_REQUIRED");
        assert!(decide(&TARGET, &pr, false).is_err());
        pr["reviewDecision"] = json!("APPROVED");
        pr["headRefOid"] = json!(MERGE_SHA);
        assert!(decide(&TARGET, &pr, false).is_err());
    }

    #[test]
    fn a_merged_pull_request_still_requires_base_ancestry_verification() {
        let mut pr = snapshot(json!([]));
        pr["state"] = json!("MERGED");
        assert!(decide(&TARGET, &pr, false).is_err());
        pr["mergeCommit"] = json!({"oid": MERGE_SHA});
        assert_eq!(decide(&TARGET, &pr, false), Ok(Decision::Verify(MERGE_SHA)));
    }

    #[test]
    fn mandatory_ci_cannot_be_skipped() {
        let pr = snapshot(json!([
            {"name":WORKSPACE_CHECK,"status":"COMPLETED","conclusion":"SKIPPED"}
        ]));
        assert!(decide(&TARGET, &pr, false).is_err());
    }

    #[test]
    fn required_checks_and_container_trigger_match_the_workflows() -> Result<(), String> {
        let ci = include_str!("../../../.github/workflows/ci.yml");
        for expected in [WORKSPACE_CHECK, WORKSPACE_AGGREGATE] {
            assert!(ci
                .lines()
                .any(|line| line.trim().strip_prefix("name: ") == Some(expected)));
        }
        assert!(CONTAINER_WORKFLOW
            .lines()
            .any(|line| line.trim().strip_prefix("name: ") == Some(CONTAINER_AGGREGATE)));
        let paths = container_paths(CONTAINER_WORKFLOW)?;
        assert!(paths.iter().any(|path| path == ":(glob)crates/**"));
        assert!(container_paths("\n  pull_request:\n  workflow_dispatch:").is_err());
        Ok(())
    }

    #[test]
    fn watcher_waits_for_ci_then_merges_the_same_head_and_verifies_ancestry() -> Result<(), String>
    {
        let pending = snapshot(json!([
            {"name":WORKSPACE_CHECK,"status":"IN_PROGRESS","conclusion":""}
        ]));
        let passed = snapshot(passed_checks());
        let mut merged = passed.clone();
        merged["state"] = json!("MERGED");
        merged["mergeCommit"] = json!({"oid": MERGE_SHA});
        let mut calls = Vec::new();
        let mut pauses = Vec::new();
        let mut responses = [
            pending.to_string(),
            passed.to_string(),
            String::new(),
            merged.to_string(),
            "ahead".into(),
        ]
        .into_iter();
        let outcome = watch(
            &TARGET,
            false,
            Instant::now() + TOTAL,
            |args, _, _| {
                calls.push(args.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>());
                responses
                    .next()
                    .ok_or_else(|| "Unexpected GitHub call".into())
            },
            |duration| pauses.push(duration),
        )?;
        assert_eq!(calls.len(), 5);
        assert_eq!(&calls[0][..2], ["pr", "view"]);
        assert_eq!(&calls[1][..2], ["pr", "view"]);
        assert_eq!(
            &calls[2],
            &[
                "pr",
                "merge",
                TARGET.pr,
                "--repo",
                TARGET.repo,
                "--squash",
                "--match-head-commit",
                HEAD
            ]
        );
        assert_eq!(&calls[3][..2], ["pr", "view"]);
        assert_eq!(
            calls[4][1],
            format!(
                "repos/{}/compare/{MERGE_SHA}...{}",
                TARGET.repo, TARGET.base
            )
        );
        assert_eq!(pauses, [INTERVAL, INTERVAL]);
        assert!(outcome.contains(MERGE_SHA));
        Ok(())
    }

    #[test]
    fn watcher_does_not_send_a_merge_after_ci_failure_or_expiry() {
        let failed = snapshot(json!([
            {"name":WORKSPACE_CHECK,"status":"COMPLETED","conclusion":"FAILURE"}
        ]));
        for (deadline, expected_calls) in [(Instant::now(), 0), (Instant::now() + TOTAL, 1)] {
            let mut calls = 0;
            let mut pauses = 0;
            let result = watch(
                &TARGET,
                false,
                deadline,
                |args, _, _| {
                    assert_eq!(&args[..2], ["pr", "view"]);
                    calls += 1;
                    Ok(failed.to_string())
                },
                |_| pauses += 1,
            );
            assert!(result.is_err());
            assert_eq!(calls, expected_calls);
            assert_eq!(pauses, 0);
        }
    }

    #[test]
    fn watcher_reconciles_an_indeterminate_merge_without_sending_it_again() {
        let open = snapshot(passed_checks());
        let mut merged = open.clone();
        merged["state"] = json!("MERGED");
        merged["mergeCommit"] = json!({"oid": MERGE_SHA});
        for observed in [open.clone(), merged] {
            let mut merges = 0;
            let mut observations = [open.to_string(), observed.to_string()].into_iter();
            let result = watch(
                &TARGET,
                false,
                Instant::now() + TOTAL,
                |args, _, _| match args[..2] {
                    ["pr", "view"] => observations.next().ok_or_else(|| "Unexpected query".into()),
                    ["pr", "merge"] => {
                        merges += 1;
                        Err("Merge command timed out".into())
                    }
                    _ if args[0] == "api" => Ok("ahead".into()),
                    _ => Err("Unexpected command".into()),
                },
                |_| {},
            );
            assert_eq!(merges, 1);
            assert_eq!(result.is_ok(), observed["state"] == "MERGED");
        }
    }
}
