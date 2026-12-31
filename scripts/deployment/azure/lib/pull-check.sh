# shellcheck shell=bash
# Tries what an update needs from the network before it changes the database or an app: Azure Container Apps gets an
# image with the identity of the apps from the subnet of the apps, and a container there reaches the sign-in several
# times, because a firewall can also cut only some connections. Source it after az-common.sh.
#
# The result goes to the Lifecycle Hub as FDAI_PULL_JSON={...}:
#   result: ok | unstable (the image came, but some tries failed) | blocked (the image came, but an address never
#           answered) | failed | not_checked, with a reason
#   hosts: [{host, ok, tries}], attempts: how often Azure was asked, firewall: next hop of the apps, or ""

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

# What Azure says when it could not sign in or get an image. A firewall that drops the connection ends in the timeout.
FDAI_PULL_REFUSED='unable to pull image|required network access being blocked|operation expired|WebhookValidationTimeout'
FDAI_PULL_JOB="caj-fdai-update-pull"
FDAI_PULL_PREFIX="FDAI_PULL_JSON="

# fdai_pull_report <result> [reason] [hosts as JSON] [attempts]
fdai_pull_report() {
  jq -cnr --arg r "$1" --arg why "${2:-}" --argjson hosts "${3:-[]}" --argjson n "${4:-0}" --arg fw "${MC_NET_HOP:-}" --arg p "$FDAI_PULL_PREFIX" \
    '$p + ({result: $r, reason: $why, hosts: $hosts, attempts: $n, firewall: $fw} | tojson)'
}

# The addresses that every start of an app needs. Azure signs in at the regional address first.
fdai_pull_hosts() { # fdai_pull_hosts <region>
  local aad="${FDAI_AAD_ENDPOINT:-https://login.microsoftonline.com}" arm="${FDAI_ARM_ENDPOINT:-https://management.azure.com}" region="${1,,}"
  aad="${aad#https://}" arm="${arm#https://}" region="${region//[^a-z0-9]/}"
  echo "${aad%%/*}"
  [[ "${aad%%/*}" != login.microsoftonline.com || -z "$region" ]] || echo "${region}.login.microsoft.com"
  echo "${arm%%/*}"
}

# Runs inside the container. Any answer counts, also an error page. Without curl it reports no address.
_fdai_pull_script() {
  cat <<'EOS'
command -v curl >/dev/null 2>&1 || exit 0
d=$(mktemp -d); i=0
while [ $i -lt "$TRIES" ]; do
  for h in $HOSTS; do (curl -s -o /dev/null --connect-timeout 8 --max-time 12 "https://$h/" && echo x >> "$d/$h") & done
  wait; i=$((i+1)); [ $i -ge "$TRIES" ] || sleep "$PAUSE"
done
for h in $HOSTS; do echo "FDAI_PULL_HOST=$h $(cat "$d/$h" 2>/dev/null | wc -l | tr -d ' ') $TRIES"; done
echo FDAI_PULL_DONE
EOS
}

# fdai_pull_job_body <registry> <identity or ""> <image>...: a manual job with one container per image.
fdai_pull_job_body() {
  local registry="$1" identity="$2" region="${ACA_REGION:-$RG_LOCATION}"
  shift 2
  jq -n --arg loc "$region" --arg env "$ACA_ENV_ID" --arg reg "$registry" --arg id "$identity" --arg script "$(_fdai_pull_script)" \
    --arg hosts "$(fdai_pull_hosts "$region" | paste -sd ' ' -)" --arg tries "${FDAI_PULL_TRIES:-6}" --arg pause "${FDAI_PULL_PAUSE:-4}" '
    { location: $loc,
      identity: (if $id == "" then {type: "None"} else {type: "UserAssigned", userAssignedIdentities: {($id): {}}} end),
      properties: { environmentId: $env,
        configuration: { triggerType: "Manual", replicaTimeout: 300, replicaRetryLimit: 0,
          registries: (if $id == "" then [] else [{server: $reg, identity: $id}] end),
          manualTriggerConfig: {replicaCompletionCount: 1, parallelism: 1} },
        template: { containers: [$ARGS.positional | to_entries[] | {name: "image-\(.key)", image: .value, resources: {cpu: 0.25, memory: "0.5Gi"},
          command: ["/bin/sh", "-c", $script], env: [{name: "HOSTS", value: $hosts}, {name: "TRIES", value: $tries}, {name: "PAUSE", value: $pause}]}] } } }' \
    --args "$@"
}

_fdai_pull_delete() { az containerapp job delete -g "$RG" -n "$FDAI_PULL_JOB" --yes </dev/null >/dev/null 2>&1 || true; }

# fdai_pull_hosts_json <log text>
fdai_pull_hosts_json() {
  { grep -oE 'FDAI_PULL_HOST=[a-z0-9.-]+ [0-9]+ [0-9]+' <<<"$1" || true; } \
    | jq -Rnc '[inputs | ltrimstr("FDAI_PULL_HOST=") | split(" ") | {host: .[0], ok: (.[1] | tonumber), tries: (.[2] | tonumber)}] | unique_by(.host)'
}

# A private registry needs the identity of the apps. Without one, or for another registry, the job would fail although
# the apps work.
fdai_pull_possible() { # fdai_pull_possible <image>
  [[ "$USE_DIRECT_PULL" -ne 0 ]] || [[ -n "$ACA_UAMI_MIGRATE" && "$1" == "${TARGET_ACR_LOGIN}/"* ]]
}

# fdai_pull_check run <image>: Azure gets the image, starts it, and the container tries the addresses.
# fdai_pull_check images <image>...: Azure gets every image when it accepts the job. Nothing starts.
# Fails when the update cannot work. PULL_CLEANUP holds the command that removes the job while it exists.
PULL_CLEANUP=()
fdai_pull_check() {
  local mode="$1" identity="" hosts='[]' bad blocked reason=""
  shift
  [[ "$USE_DIRECT_PULL" -ne 0 ]] || identity="$ACA_UAMI_MIGRATE"
  PULL_CLEANUP=(_fdai_pull_delete)
  _fdai_pull_delete
  aca_put_job "$FDAI_PULL_JOB" "$(fdai_pull_job_body "$TARGET_ACR_LOGIN" "$identity" "$@")"
  if [[ "$JOB_PROV" != "Succeeded" ]]; then
    reason=job
    ! grep -qiE "$FDAI_PULL_REFUSED" <<<"$JOB_ERROR" || reason=pull
  elif [[ "$mode" == run ]]; then
    ACA_JOB_STATUS="" ACA_JOB_EXEC="" ACA_JOB_STARTS=1
    if ! FDAI_ACA_POLL_DELAY="${FDAI_PULL_POLL_DELAY:-5}" run_aca_job_execution "$FDAI_PULL_JOB" "${FDAI_PULL_POLLS:-60}"; then
      reason=job
    elif [[ "$ACA_JOB_STATUS" != "Succeeded" ]]; then
      reason=job
      ! aca_job_waits_for_image "$FDAI_PULL_JOB" "$ACA_JOB_EXEC" || reason=pull
    else
      # The image came, which is what counts most. Azure shows the output late, so the wait for it has an end.
      fdai_db_aca_log "$FDAI_PULL_JOB" "$ACA_JOB_EXEC" "${FDAI_PULL_LOG_TRIES:-9}" image-0 FDAI_PULL_DONE
      hosts="$(fdai_pull_hosts_json "$DB_LOG")"
      DB_LOG=""
    fi
  fi
  _fdai_pull_delete
  PULL_CLEANUP=()
  [[ "$mode" != run ]] || JOB_ATTEMPTS=$((JOB_ATTEMPTS + ${ACA_JOB_STARTS:-1} - 1))
  if [[ -n "$reason" ]]; then
    fdai_pull_report failed "$reason" "$hosts" "$JOB_ATTEMPTS"
    if [[ "$reason" == pull ]]; then print_refused_pull "$JOB_ERROR"; fi
    [[ -z "$JOB_ERROR" ]] || printf '%s\n' "${JOB_ERROR:0:900}" >&2
    return 1
  fi
  # An address that never answers is closed on purpose or forgotten. That is another finding than a lost connection.
  blocked="$(jq -r '[.[] | select(.ok == 0) | .host] | join(", ")' <<<"$hosts")"
  bad="$(jq -r '[.[] | select(.ok > 0 and .ok < .tries) | "\(.host) (\(.tries - .ok) of \(.tries) tries)"] | join(", ")' <<<"$hosts")"
  if [[ -n "$bad" || "$JOB_ATTEMPTS" -gt 1 ]]; then
    fdai_pull_report unstable "" "$hosts" "$JOB_ATTEMPTS"
    echo "[update-console-azure] WARNING: the network of the apps lost connections during the check${MC_NET_HOP:+ (firewall ${MC_NET_HOP})}: ${bad:-Azure got the image only at attempt ${JOB_ATTEMPTS}}. The update repeats such steps, but it can fail." >&2
  elif [[ -n "$blocked" ]]; then
    fdai_pull_report blocked "" "$hosts" "$JOB_ATTEMPTS"
    echo "[update-console-azure] WARNING: Azure got the image, but the apps never reached ${blocked}${MC_NET_HOP:+ through the firewall ${MC_NET_HOP}}. Allow TCP 443 to these addresses from the FDAI network." >&2
  else
    fdai_pull_report ok "$(if [[ "$mode" == run && "$hosts" == "[]" ]]; then echo hosts_unread; fi)" "$hosts" "$JOB_ATTEMPTS"
    echo "[update-console-azure] Verified: Azure Container Apps got $([[ $# -eq 1 ]] && echo "an image" || echo "$# images") with the identity and the network of the apps."
  fi
}
