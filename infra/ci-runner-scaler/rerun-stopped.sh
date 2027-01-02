#!/usr/bin/env bash
# Runs a pull request check again, once, when it failed only because Azure took back its Spot runner VM.
# Runs from .github/workflows/ci-rerun-stopped.yml.
#   every failed job lost its runner      -> run the failed jobs again
#   one job failed for any other reason   -> leave the run red, so a real failure is never hidden
#   anything is unclear or unreadable     -> leave the run as it is
# The first attempt and its logs stay on the page of the run.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

: "${GITHUB_REPOSITORY:?}" "${RUN_ID:?}" "${RUNNER_LABEL:?}"
# These jobs only repeat the result of the others.
summary_jobs='["required", "container PR validation"]'
# Workflows whose pull request runs publish nothing.
workflows='[".github/workflows/ci.yml", ".github/workflows/container-supply-chain.yml"]'
# GitHub writes this line when the machine of a job shuts down. A cancelled run does not get it.
stopped='^[0-9TZ:.-]+ ##\[error\]The runner has received a shutdown signal\.'

say() {
  printf '%s\n' "$*"
  [[ -z "${GITHUB_STEP_SUMMARY:-}" ]] || printf '%s\n' "$*" >>"$GITHUB_STEP_SUMMARY"
}
leave() { say "Not run again: $*"; exit 0; }

api="repos/$GITHUB_REPOSITORY"
run="$(gh api "$api/actions/runs/$RUN_ID")"
# The run is read again here, because somebody may have started it again in the meantime.
jq -e --arg repo "$GITHUB_REPOSITORY" --argjson workflows "$workflows" '
  .event == "pull_request" and .status == "completed" and .conclusion == "failure" and .run_attempt == 1
  and .head_repository.full_name == $repo and (.path | IN($workflows[]))' <<<"$run" >/dev/null ||
  leave "only the first failed attempt of a pull request check of this repository is run again."

# An old run would cancel the run of a newer commit, because both share one concurrency group.
branch="$(jq -r '.head_branch | @uri' <<<"$run")"
newest="$(gh api "$api/branches/$branch" --jq .commit.sha)" || leave "the branch is gone."
[[ "$newest" == "$(jq -r .head_sha <<<"$run")" ]] || leave "the branch has a newer commit."

jobs="$(gh api "$api/actions/runs/$RUN_ID/attempts/1/jobs?per_page=100")"
jq -e '.total_count == (.jobs | length)' <<<"$jobs" >/dev/null || leave "the run has too many jobs to read at once."
failed="$(jq -r --argjson summary "$summary_jobs" '
  .jobs[] | select((.conclusion | IN("success", "skipped", "neutral") | not) and (.name | IN($summary[]) | not))
  | [.id, .conclusion, (.labels | index($ENV.RUNNER_LABEL) != null), .name] | @tsv' <<<"$jobs")"
[[ -n "$failed" ]] || leave "no failed job was found."

names=()
while IFS=$'\t' read -r id conclusion pool name; do
  [[ "$conclusion" == "failure" && "$pool" == "true" ]] || leave "\"$name\" ended as $conclusion without a stopped runner."
  # A step that failed by itself leaves an error of its own next to the cancellation.
  gh api "$api/check-runs/$id/annotations?per_page=100" |
    jq -e '[.[] | select(.annotation_level == "failure") | .message] | length > 0 and all(. == "The operation was canceled.")' >/dev/null ||
    leave "\"$name\" has an error of its own."
  # A log holds colors, which a newer gh prints only with this option and an older one doesn't know.
  log="$(gh api "$api/actions/jobs/$id/logs" --allow-escape-sequences 2>/dev/null || gh api "$api/actions/jobs/$id/logs")" || leave "the log of \"$name\" cannot be read."
  grep -Eq "$stopped" <<<"$log" || leave "the log of \"$name\" does not say that its runner stopped."
  names+=("$name")
done <<<"$failed"

gh api -X POST "$api/actions/runs/$RUN_ID/rerun-failed-jobs" --silent
say "Run again once, because the runner VM stopped: $(printf '"%s" ' "${names[@]}")"
