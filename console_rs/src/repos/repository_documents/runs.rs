// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The pipeline runs of a connected repository before a moment: what was built or rolled out shortly before
//! errors began, by whom, from which commit, and the step at which a run failed.

use std::cmp::Reverse;

use serde_json::Value;

use super::{iso_of, safe, short, text, Found};
use crate::repos::repository_documents::reader::{escaped, Reader};
use crate::repos::repository_documents::Service;
use fdai_domain_core::anti_hallucination::parse_rfc3339_epoch_secs;

const MOST: usize = 50;
const SHOWN: usize = 25;
const OF_BRANCH: usize = 15;
/// Failed runs whose failing step is read too.
const EXPLAINED: usize = 3;

struct Run {
    id: String,
    name: String,
    state: String,
    begun: String,
    ended: String,
    branch: String,
    commit: String,
    who: String,
    link: String,
}

impl Run {
    fn failed(&self) -> bool {
        matches!(self.state.as_str(), "failure" | "failed" | "timed_out" | "startup_failure" | "partiallySucceeded")
    }

    fn line(&self) -> String {
        let who = if self.who.is_empty() { String::new() } else { format!(" by {}", safe(&self.who)) };
        let ended = if self.ended.is_empty() { String::from("has not ended") } else { format!("ended {}", self.ended) };
        format!("{}: {} | started {} | {ended} | branch {} commit {}{who} {}", self.state.to_uppercase(), safe(&self.name), self.begun, safe(&self.branch), short(&self.commit), self.link)
    }
}

/// `2027-01-02T01:00:00.1234567Z` without the part of a second.
fn whole_seconds(time: &str) -> String {
    time.split_once('.').map_or_else(|| time.to_string(), |(whole, _)| format!("{whole}Z"))
}

impl Reader<'_> {
    pub(super) async fn runs(&self, asked: &Value) -> Result<Found, &'static str> {
        let now = i64::try_from(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs()).unwrap_or(0);
        let until = parse_rfc3339_epoch_secs(text(asked, "before")).unwrap_or(now);
        let hours = i64::try_from(asked["hours"].as_u64().unwrap_or(24)).unwrap_or(24);
        let (since, until) = (iso_of(until - hours * 3600), iso_of(until));
        let mut runs = self.runs_between(&since, &until, "").await.map_err(|code| match code {
            // The repository itself answers, so the token lacks only the right to see the pipelines.
            "repository_no_access" | "repository_not_found" => "code_runs_no_access",
            other => other,
        })?;
        // In a busy repository the runs of pull requests would push out those of the branch that is rolled out.
        let full = runs.len() >= MOST;
        if full {
            let branch = self.branch().await.unwrap_or_default();
            let mut of_branch = if branch.is_empty() { Vec::new() } else { self.runs_between(&since, &until, &branch).await.unwrap_or_default() };
            of_branch.truncate(OF_BRANCH);
            runs.retain(|run| !of_branch.iter().any(|one| one.id == run.id));
            runs.truncate(SHOWN - of_branch.len());
            runs.extend(of_branch);
        }
        // What ended last stands first, because a rollout takes effect at its end.
        runs.sort_by_cached_key(|run| Reverse(if run.ended.is_empty() { run.begun.clone() } else { run.ended.clone() }));
        let mut found = Found { total: if full { MOST } else { runs.len() }, ..Found::default() };
        found.lines.push(format!("{}: {}{} pipeline runs from {since} to {until}, the last one first. That a run ended before an error does not prove that it caused it", self.place.repository, if full { "more than " } else { "" }, found.total));
        let why = futures_util::future::join_all(runs.iter().take(SHOWN).filter(|run| run.failed()).take(EXPLAINED).map(|run| self.failing_steps(run))).await;
        let mut why = why.into_iter();
        for run in runs.iter().take(SHOWN) {
            found.lines.push(run.line());
            if run.failed() {
                found.lines.extend(why.next().unwrap_or_default().iter().take(4).map(|step| format!("    failed at: {}", safe(step))));
            }
        }
        if found.total > SHOWN {
            found.note = format!("only {SHOWN} runs are listed: the last ones of the connected branch, and the last ones of other branches. Ask again with fewer hours");
        } else if runs.is_empty() {
            found.lines.push(String::from("No pipeline of this repository ran in this time. A rollout by another repository, another tool or by hand is not seen here"));
        }
        Ok(found)
    }

    async fn runs_between(&self, since: &str, until: &str, branch: &str) -> Result<Vec<Run>, &'static str> {
        let root = self.root();
        let (from, to) = (escaped(since), escaped(until));
        let only = |key: &str, start: &str| if branch.is_empty() { String::new() } else { format!("&{key}={}", escaped(&format!("{start}{branch}"))) };
        let plain = |value: &Value| value.as_str().unwrap_or("").to_string();
        Ok(match self.place.service {
            Service::GitHub => {
                let all = self.json(&format!("{root}/actions/runs?per_page={MOST}&created={from}..{to}{}", only("branch", ""))).await?;
                all["workflow_runs"].as_array().into_iter().flatten().map(|one| {
                    let done = one["status"] == "completed";
                    Run {
                        id: one["id"].to_string(), name: format!("{} ({})", text(one, "name"), text(one, "display_title")),
                        state: plain(&one[if done { "conclusion" } else { "status" }]), begun: plain(&one["run_started_at"]),
                        ended: if done { plain(&one["updated_at"]) } else { String::new() }, branch: plain(&one["head_branch"]),
                        commit: plain(&one["head_sha"]), who: plain(&one["triggering_actor"]["login"]), link: plain(&one["html_url"]),
                    }
                }).collect()
            }
            Service::GitLab => {
                let all = self.json(&format!("{root}/pipelines?per_page={MOST}&updated_after={from}&updated_before={to}{}", only("ref", ""))).await?;
                all.as_array().into_iter().flatten().map(|one| {
                    let open = matches!(text(one, "status"), "created" | "waiting_for_resource" | "preparing" | "pending" | "running" | "manual" | "scheduled");
                    Run {
                        id: one["id"].to_string(), name: format!("{} ({})", one["name"].as_str().map_or_else(|| format!("pipeline {}", one["id"]), String::from), text(one, "source")), state: plain(&one["status"]),
                        begun: whole_seconds(text(one, "created_at")), ended: if open { String::new() } else { whole_seconds(text(one, "updated_at")) },
                        branch: plain(&one["ref"]), commit: plain(&one["sha"]), who: String::new(), link: plain(&one["web_url"]),
                    }
                }).collect()
            }
            Service::AzureDevOps => {
                // The builds know the repository only by its id.
                let about = self.json(&format!("{root}?api-version=7.1")).await?;
                let id = text(&about, "id");
                if id.is_empty() {
                    return Err("repository_answer_unreadable");
                }
                let all = self.json(&format!("{}/_apis/build/builds?repositoryId={}&repositoryType=TfsGit&minTime={from}&maxTime={to}&queryOrder=queueTimeDescending&$top={MOST}{}&api-version=7.1", self.devops_project(), escaped(id), only("branchName", "refs/heads/"))).await?;
                all["value"].as_array().into_iter().flatten().map(|one| {
                    let done = one["status"] == "completed";
                    let begun = if one["startTime"].is_string() { "startTime" } else { "queueTime" };
                    Run {
                        id: one["id"].to_string(), name: format!("{} {}", text(&one["definition"], "name"), text(one, "buildNumber")),
                        state: plain(&one[if done { "result" } else { "status" }]), begun: whole_seconds(text(one, begun)),
                        ended: if done { whole_seconds(text(one, "finishTime")) } else { String::new() },
                        branch: text(one, "sourceBranch").trim_start_matches("refs/heads/").to_string(), commit: plain(&one["sourceVersion"]),
                        who: plain(&one["requestedFor"]["displayName"]), link: plain(&one["_links"]["web"]["href"]),
                    }
                }).collect()
            }
        })
    }

    /// The step at which a run failed, when the service tells it. The run is shown without it otherwise.
    async fn failing_steps(&self, run: &Run) -> Vec<String> {
        let (root, id) = (self.root(), &run.id);
        let address = match self.place.service {
            Service::GitHub => format!("{root}/actions/runs/{id}/jobs?per_page=50"),
            Service::GitLab => format!("{root}/pipelines/{id}/jobs?scope[]=failed&per_page=20"),
            Service::AzureDevOps => format!("{}/_apis/build/builds/{id}/timeline?api-version=7.1", self.devops_project()),
        };
        let Ok(all) = self.json(&address).await else { return Vec::new() };
        let list = |value: &Value| value.as_array().cloned().unwrap_or_default();
        match self.place.service {
            Service::GitHub => list(&all["jobs"]).iter().filter(|job| job["conclusion"] == "failure").map(|job| {
                let steps = list(&job["steps"]);
                let step = steps.iter().find(|step| step["conclusion"] == "failure").map_or("", |step| text(step, "name"));
                format!("{} / {step}", text(job, "name"))
            }).collect(),
            Service::GitLab => list(&all).iter().map(|job| format!("{} / {} ({})", text(job, "stage"), text(job, "name"), text(job, "failure_reason"))).collect(),
            Service::AzureDevOps => list(&all["records"]).iter().filter(|one| one["type"] == "Task" && one["result"] == "failed").map(|one| {
                let said = one["issues"].as_array().into_iter().flatten().find(|issue| issue["type"] == "error").map_or("", |issue| text(issue, "message"));
                format!("{}: {}", text(one, "name"), safe(said))
            }).collect(),
        }
    }
}

#[cfg(test)]
#[path = "runs_tests.rs"]
mod tests;
