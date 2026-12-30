#!/usr/bin/env bash
# One scaling pass over the Docker CI runner VMs. Runs every five minutes, and repeatedly from
# .github/workflows/ci-runner-demand.yml as soon as a workflow that needs these runners starts.
#   baseline VM off            -> start it (Spot eviction, manual stop, or platform stop)
#   demand VM stopped by itself -> deallocate it so compute billing ends
#   demand VM deallocated       -> start it only while docker jobs wait for a runner
# A VM tagged fdai:ci-hold=true is never touched.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -uo pipefail

: "${RESOURCE_GROUP:?}" "${GITHUB_REPOSITORY:?}" "${RUNNER_LABEL:?}" "${WORKFLOW_PATHS:?}"
api="${GITHUB_API_URL:-https://api.github.com}"
# One listing plus three job lookups per five-minute pass stays below GitHub's 60 anonymous calls an hour.
max_job_lookups="${MAX_JOB_LOOKUPS:-3}"
# A job that waits this long although capacity looks free means that capacity is not usable.
stuck_seconds="${STUCK_SECONDS:-300}"
# Operators can start demand VMs ahead of a known burst.
prewarm="${PREWARM:-0}"
# A caller that runs passes back to back does not wait for Azure to finish each power change.
no_wait=()
[[ "${NO_WAIT:-false}" == "true" ]] && no_wait=(--no-wait)
now="$(date +%s)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
# Without a token, GitHub is read anonymously. The header file keeps a token out of process arguments.
github_auth=()
if [[ -n "${GITHUB_TOKEN:-}" ]]; then
  (umask 077; printf 'Authorization: Bearer %s\n' "$GITHUB_TOKEN" >"$work/github-auth")
  github_auth=(-H "@$work/github-auth")
fi
failed=0

log() { printf '%s %s\n' "$(date -u +%FT%TZ)" "$*"; }

power_action() { # <start|deallocate> <vm>...
  local action="$1" vm pids=() names=()
  shift
  for vm in "$@"; do
    timeout 200 az vm "$action" -g "$RESOURCE_GROUP" -n "$vm" "${no_wait[@]}" --only-show-errors -o none 2>"$work/$vm.err" &
    pids+=("$!") names+=("$vm")
  done
  succeeded=0
  local i
  for i in "${!pids[@]}"; do
    if wait "${pids[$i]}"; then
      log "$action ok: ${names[$i]}"
      succeeded=$((succeeded + 1))
    else
      log "$action FAILED: ${names[$i]}: $(tr '\n' ' ' <"$work/${names[$i]}.err" | cut -c1-400)"
      failed=1
    fi
  done
}

# Prints "<waiting> <stuck> <in progress>" for jobs that target this runner pool.
read_demand() {
  local runs ids id count=0
  runs="$(curl -fsS -m 20 "${github_auth[@]}" "$api/repos/$GITHUB_REPOSITORY/actions/runs?per_page=100")" || return 1
  ids="$(jq -r --arg paths "$WORKFLOW_PATHS" '
    ($paths | split(",")) as $wanted
    | .workflow_runs | map(select(.status != "completed" and (.path | IN($wanted[]))))
    | sort_by(.created_at)[] | .id' <<<"$runs")" || return 1
  : >"$work/jobs"
  for id in $ids; do
    count=$((count + 1))
    if ((count > max_job_lookups)); then
      log "more than $max_job_lookups active runs; the rest wait for the next pass" >&2
      break
    fi
    curl -fsS -m 20 "${github_auth[@]}" "$api/repos/$GITHUB_REPOSITORY/actions/runs/$id/jobs?per_page=100" >>"$work/jobs" || return 1
  done
  jq -rs --arg pool "$RUNNER_LABEL" --argjson now "$now" --argjson stuck "$stuck_seconds" '
    [.[].jobs[] | select(.labels | index($pool))] as $jobs
    | ($jobs | map(select(.status == "queued"))) as $waiting
    | [($waiting | length),
       ($waiting | map(select($now - (.created_at | fromdate) >= $stuck)) | length),
       ($jobs | map(select(.status == "in_progress")) | length)]
    | @tsv' "$work/jobs"
}

az vm list -g "$RESOURCE_GROUP" --only-show-errors -o json \
  --query "[?tags.\"fdai:ci-pool\"=='docker'].{name:name,tier:tags.\"fdai:ci-tier\",hold:tags.\"fdai:ci-hold\"}" >"$work/vms" ||
  { log "cannot list runner VMs"; exit 1; }

mapfile -t rows < <(jq -r 'sort_by(.name | length, .)[] | [.name, .tier // "none", .hold // "false"] | @tsv' "$work/vms")
((${#rows[@]} > 0)) || { log "no runner VM carries the fdai:ci-pool tag"; exit 1; }
for row in "${rows[@]}"; do
  IFS=$'\t' read -r name _ _ <<<"$row"
  az vm get-instance-view -g "$RESOURCE_GROUP" -n "$name" --only-show-errors -o tsv \
    --query "instanceView.statuses[?starts_with(code,'PowerState/')].code | [0]" >"$work/$name.power" 2>/dev/null &
done
wait

running=0 revive=() release=() spare=()
for row in "${rows[@]}"; do
  IFS=$'\t' read -r name tier hold <<<"$row"
  power="$(cat "$work/$name.power")"
  power="${power#PowerState/}"
  log "state: $name tier=$tier power=${power:-unknown} hold=$hold"
  case "$power" in
    running | starting) running=$((running + 1)) ;;
    stopped | deallocated)
      [[ "$hold" == "true" ]] && continue
      if [[ "$tier" == "baseline" ]]; then
        revive+=("$name")
      elif [[ "$tier" == "demand" && "$power" == "stopped" ]]; then
        release+=("$name")
      elif [[ "$tier" == "demand" ]]; then
        spare+=("$name")
      fi
      ;;
  esac
done

if ((${#revive[@]} > 0)); then
  power_action start "${revive[@]}"
  running=$((running + succeeded))
fi
((${#release[@]} == 0)) || power_action deallocate "${release[@]}"

if ((${#spare[@]} > 0)); then
  if demand="$(read_demand)"; then
    read -r waiting stuck busy <<<"$demand"
    free=$((running > busy ? running - busy : 0))
    wanted=$((waiting > free ? waiting - free : 0))
    wanted=$((stuck > wanted ? stuck : wanted))
    ((stuck == 0 || free == 0)) || log "WARNING: $stuck job(s) wait although $free runner VM(s) look free; check GitHub runner status"
  else
    log "GitHub demand is unknown; no demand VM starts in this pass"
    waiting=unknown busy=unknown wanted=0
    failed=1
  fi
  wanted=$((prewarm > wanted ? prewarm : wanted))
  wanted=$((wanted > ${#spare[@]} ? ${#spare[@]} : wanted))
  log "demand: waiting=$waiting busy=$busy running=$running starting=$wanted"
  ((wanted == 0)) || power_action start "${spare[@]:0:wanted}"
fi

exit "$failed"
