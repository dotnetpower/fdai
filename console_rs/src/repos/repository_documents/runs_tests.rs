// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![allow(clippy::expect_used)]

use serde_json::json;

use super::super::read_at;
use super::*;
use crate::repos::repository_documents::{reader::tests::Fake, Place};

const COMMIT: &str = "9f1c2ab49f1c2ab49f1c2ab49f1c2ab49f1c2ab4";
const SPAN: &str = "2027-01-01T02%3A00%3A00Z";
const END: &str = "2027-01-02T02%3A00%3A00Z";

fn place(service: &str, repository: &str) -> Place {
    Place::parse(service, repository, "", "").expect("place")
}

fn asked() -> Value {
    json!({"kind": "code_runs", "before": "2027-01-02T11:00:00+09:00", "hours": 24, "path": ""})
}

#[tokio::test]
async fn github_runs_show_what_ended_last_and_where_it_failed() {
    let fake = Fake::start().await;
    let run = |id: u32, name: &str, state: (&str, Value), begun: &str, ended: &str| json!({
        "id": id, "name": name, "display_title": "Shorter timeout", "status": state.0, "conclusion": state.1, "run_started_at": begun, "updated_at": ended,
        "head_branch": "main", "head_sha": COMMIT, "triggering_actor": {"login": "kim"}, "html_url": format!("https://github.example/runs/{id}"),
    });
    let runs = [
        run(1, "Test", ("completed", json!("failure")), "2027-01-02T01:10:00Z", "2027-01-02T01:12:00Z"),
        run(2, "Deploy", ("completed", json!("success")), "2027-01-02T01:00:00Z", "2027-01-02T01:30:00Z"),
        run(3, "Nightly", ("in_progress", Value::Null), "2027-01-02T01:05:00Z", "2027-01-02T01:59:00Z"),
    ];
    fake.answer(&format!("/repos/acme/ops/actions/runs?per_page=50&created={SPAN}..{END}"), 200, json!({"workflow_runs": runs}));
    fake.answer("/repos/acme/ops/actions/runs/1/jobs?per_page=50", 200, json!({"jobs": [{"name": "unit", "conclusion": "failure", "steps": [{"name": "Build", "conclusion": "success"}, {"name": "Run tests", "conclusion": "failure"}]}]}));
    let found = read_at(&place("github", "acme/ops"), &fake.base, false, &asked()).await.expect("runs");
    let said = found.lines.join("\n");
    let at = |text: &str| said.find(text).unwrap_or_else(|| panic!("{text} is missing in {said}"));
    assert!(at("SUCCESS: Deploy (Shorter timeout)") < at("FAILURE: Test") && at("FAILURE: Test") < at("IN_PROGRESS: Nightly"), "{said}");
    assert!(said.contains("    failed at: unit / Run tests") && said.contains("branch main commit 9f1c2ab49f by kim https://github.example/runs/2"), "{said}");
    assert!(said.contains("has not ended") && found.total == 3, "{said}");
}

#[tokio::test]
async fn gitlab_and_azure_devops_runs_say_the_same() {
    let fake = Fake::start().await;
    let root = "/projects/team%2Fshop";
    fake.answer(&format!("{root}/pipelines?per_page=50&updated_after={SPAN}&updated_before={END}"), 200, json!([
        {"id": 7, "sha": COMMIT, "ref": "main", "status": "failed", "source": "push", "name": "Release", "created_at": "2027-01-02T01:00:00.123Z", "updated_at": "2027-01-02T01:09:00.500Z", "web_url": "https://gitlab.example/p/7"},
    ]));
    fake.answer(&format!("{root}/pipelines/7/jobs?scope[]=failed&per_page=20"), 200, json!([{"stage": "deploy", "name": "helm", "failure_reason": "script_failure"}]));
    let said = read_at(&place("gitlab", "team/shop"), &fake.base, false, &asked()).await.expect("runs").lines.join("\n");
    assert!(said.contains("FAILED: Release (push) | started 2027-01-02T01:00:00Z | ended 2027-01-02T01:09:00Z") && said.contains("failed at: deploy / helm (script_failure)"), "{said}");

    let project = "/org/My%20Project";
    fake.answer(&format!("{project}/_apis/git/repositories/shop?api-version=7.1"), 200, r#"{"id": "repo-id", "defaultBranch": "refs/heads/main"}"#);
    fake.answer(&format!("{project}/_apis/build/builds?repositoryId=repo-id&repositoryType=TfsGit&minTime={SPAN}&maxTime={END}&queryOrder=queueTimeDescending&$top=50&api-version=7.1"), 200, json!({"value": [
        {"id": 9, "buildNumber": "20270102.1", "status": "completed", "result": "failed", "queueTime": "2027-01-02T00:59:00.1Z", "startTime": "2027-01-02T01:00:00.1234567Z", "finishTime": "2027-01-02T01:05:00.7Z",
         "sourceBranch": "refs/heads/main", "sourceVersion": COMMIT, "requestedFor": {"displayName": "Kim"}, "definition": {"name": "shop-deploy"}, "_links": {"web": {"href": "https://dev.azure.com/org/b/9"}}},
    ]}));
    fake.answer(&format!("{project}/_apis/build/builds/9/timeline?api-version=7.1"), 200, json!({"records": [
        {"type": "Job", "name": "Job", "result": "failed"}, {"type": "Task", "name": "Deploy app", "result": "failed", "issues": [{"type": "warning", "message": "old"}, {"type": "error", "message": "password=\"hunter2-secret\" was refused"}]},
    ]}));
    let said = read_at(&place("azure-devops", "org/My Project/shop"), &fake.base, false, &asked()).await.expect("runs").lines.join("\n");
    assert!(said.contains("FAILED: shop-deploy 20270102.1 | started 2027-01-02T01:00:00Z | ended 2027-01-02T01:05:00Z | branch main commit 9f1c2ab49f by Kim https://dev.azure.com/org/b/9"), "{said}");
    assert!(said.contains("failed at: Deploy app:") && !said.contains("hunter2"), "{said}");
}

#[tokio::test]
async fn nothing_and_no_right_are_told_apart() {
    let fake = Fake::start().await;
    fake.answer(&format!("/repos/acme/ops/actions/runs?per_page=50&created={SPAN}..{END}"), 200, json!({"workflow_runs": []}));
    let ops = place("github", "acme/ops");
    assert!(read_at(&ops, &fake.base, false, &asked()).await.expect("none").lines[1].starts_with("No pipeline of this repository ran"));
    fake.answer(&format!("/repos/acme/ops/actions/runs?per_page=50&created={SPAN}..{END}"), 403, "{}");
    assert_eq!(read_at(&ops, &fake.base, false, &asked()).await.expect_err("refused"), "code_runs_no_access");
}

#[tokio::test]
async fn in_a_busy_repository_the_runs_of_the_branch_stay() {
    let fake = Fake::start().await;
    fake.github(COMMIT, &[]);
    let run = |id: usize, branch: &str, minute: usize| json!({
        "id": id, "name": "CI", "display_title": "x", "status": "completed", "conclusion": "success", "run_started_at": "2027-01-01T03:00:00Z",
        "updated_at": format!("2027-01-02T01:{minute:02}:00Z"), "head_branch": branch, "head_sha": COMMIT, "html_url": format!("https://github.example/runs/{id}"),
    });
    let all = format!("/repos/acme/ops/actions/runs?per_page=50&created={SPAN}..{END}");
    fake.answer(&all, 200, json!({"workflow_runs": (0..50).map(|n| run(n, "feature", 59 - n)).collect::<Vec<_>>()}));
    fake.answer(&format!("{all}&branch=main"), 200, json!({"workflow_runs": [run(900, "main", 2)]}));
    let found = read_at(&place("github", "acme/ops"), &fake.base, false, &asked()).await.expect("runs");
    assert!(found.lines[0].contains("more than 50 pipeline runs") && found.lines.len() == 1 + SHOWN, "{:?}", found.lines);
    assert!(found.lines[SHOWN].contains("branch main") && found.note.starts_with("only 25 runs"), "{:?}", found.lines);
}
