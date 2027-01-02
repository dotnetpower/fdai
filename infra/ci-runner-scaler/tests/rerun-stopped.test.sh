#!/usr/bin/env bash
# Behavior checks for rerun-stopped.sh with a stubbed gh. No network access.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
box="$(mktemp -d)"
trap 'rm -rf "$box"' EXIT
mkdir "$box/bin"
cat >"$box/bin/gh" <<'STUB'
#!/usr/bin/env bash
case "$*" in
  *"-X POST"*) echo "$*" >>"$CASE/posts" ;;
  */attempts/1/jobs*) cat "$CASE/jobs" ;;
  */annotations*) id="${2%/annotations*}"; cat "$CASE/notes-${id##*/}" ;;
  */logs) [[ ! -e "$CASE/new-gh" ]] || { echo "the response contains terminal escape sequences" >&2; exit 1; }; id="${2%/logs}"; cat "$CASE/log-${id##*/}" ;;
  */logs" --allow-escape-sequences") [[ -e "$CASE/new-gh" ]] || { echo "unknown flag" >&2; exit 1; }; id="${2%/logs}"; cat "$CASE/log-${id##*/}" ;;
  */branches/*) cat "$CASE/branch" ;;
  */actions/runs/7) cat "$CASE/run" ;;
  *) echo "unexpected call: $*" >&2; exit 1 ;;
esac
STUB
chmod +x "$box/bin/gh"

notes() { jq -n '[$ARGS.positional[] | {annotation_level: "failure", message: .}] + [{annotation_level: "warning", message: "a note"}]' --args "$@"; }
setup() { # one run whose jobs 1 and 2 lost their runner
  CASE="$(mktemp -d -p "$box")"; export CASE; : >"$CASE/posts"
  jq -n '{event: "pull_request", status: "completed", conclusion: "failure", run_attempt: 1, path: ".github/workflows/ci.yml",
    head_repository: {full_name: "o/r"}, head_branch: "fix/a", head_sha: "abc"}' >"$CASE/run"
  echo abc >"$CASE/branch"
  jq -n '{total_count: 4, jobs: [
    {id: 1, name: "rust", conclusion: "failure", labels: ["fdai-ci-docker"]}, {id: 2, name: "database", conclusion: "failure", labels: ["fdai-ci-docker"]},
    {id: 3, name: "web", conclusion: "success", labels: ["ubuntu-24.04"]}, {id: 4, name: "required", conclusion: "failure", labels: ["ubuntu-24.04"]}]}' >"$CASE/jobs"
  for id in 1 2; do
    notes "The operation was canceled." >"$CASE/notes-$id"
    echo '2026-01-01T00:00:00.1Z ##[error]The runner has received a shutdown signal. This can happen.' >"$CASE/log-$id"
  done
}
change() { jq "$2" "$CASE/$1" >"$CASE/new"; mv "$CASE/new" "$CASE/$1"; }
failures=0
check() { # <name> <expected reruns>
  local count
  GITHUB_REPOSITORY=o/r RUN_ID=7 RUNNER_LABEL=fdai-ci-docker GITHUB_STEP_SUMMARY='' PATH="$box/bin:$PATH" \
    bash "$root/rerun-stopped.sh" >"$CASE/out" 2>&1 || true
  count="$(grep -c 'actions/runs/7/rerun-failed-jobs' "$CASE/posts" || true)"
  if [[ "$count" == "$2" ]]; then echo "ok - $1"; else echo "not ok - $1: $count"; cat "$CASE/out"; failures=1; fi
}

setup; check "jobs that only lost their runner run again" 1
setup; touch "$CASE/new-gh"; check "a gh that refuses colors without an option reads the log too" 1
setup; notes "Process completed with exit code 1." >"$CASE/notes-2"; check "one real failure keeps the whole run red" 0
setup; notes "a test failed" "The operation was canceled." >"$CASE/notes-1"; check "a job with its own error before the stop stays red" 0
setup; echo 'a test prints: The runner has received a shutdown signal.' >"$CASE/log-1"; check "the words inside other output do not count" 0
setup; change jobs '.jobs[2].conclusion = "failure"'; check "a failure on a GitHub runner stays red" 0
setup; change jobs '.jobs[1].conclusion = "cancelled"'; check "a cancelled job is not run again" 0
setup; change jobs '.jobs[1].conclusion = "timed_out"'; check "a job that took too long is not run again" 0
setup; change jobs '.jobs |= [.[2], .[3]] | .total_count = 2'; check "a failed summary alone is not run again" 0
setup; change jobs '.total_count = 101'; check "an incomplete list of jobs is not trusted" 0
setup; change run '.run_attempt = 2'; check "nothing runs a third time" 0
setup; change run '.event = "push"'; check "a run on main is left alone" 0
setup; change run '.path = ".github/workflows/release-hub-publish.yml"'; check "a release is left alone" 0
setup; change run '.head_repository.full_name = "x/r"'; check "a fork is left alone" 0
setup; echo def >"$CASE/branch"; check "an old commit is left alone" 0
setup; rm "$CASE/log-2"; check "an unreadable log is no proof" 0
setup; rm "$CASE/notes-2"; check "unreadable errors are no proof" 0
exit "$failures"
