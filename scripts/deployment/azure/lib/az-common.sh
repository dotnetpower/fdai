# shellcheck shell=bash
# Shared helpers for FDAI Azure deploy/update/migration scripts.
#
# Source with:
#   source "$(dirname "${BASH_SOURCE[0]}")/lib/az-common.sh"
#
# The Hub binary materializes deploy-console-azure.sh / update-console-azure.sh into a temp
# directory; this file must be materialized next to them as lib/az-common.sh.
#
# Provides:
#   fdai_require_bash4                 - abort on bash < 4 (macOS /bin/bash 3.2)
#   fdai_is_guid / fdai_lower          - GUID validation and lowercase helper
#   fdai_sha256                        - portable digest (sha256sum | shasum -a 256 | openssl)
#   fdai_install_az_subscription_wrapper <sub>  - scope every ARM `az` call to <sub>
#   fdai_hold_install_lock <sub> <rg>  - refuse a second installer for the same group on this computer
#   fdai_release_install_lock          - remove that lock; call it from the EXIT trap
#   az_retry <az args...>              - retry on 429/5xx/Conflict/AnotherOperationInProgress
#   az_read <az args...>               - rc 0 found, rc 3 not found, rc 1 read failure
#   fdai_init_cloud_endpoints          - FDAI_ARM_ENDPOINT / FDAI_PG_DNS_SUFFIX / FDAI_AAD_ENDPOINT / FDAI_GRAPH_ENDPOINT
#   fdai_validate_entra_client_secret  - OAuth2 validation + warning/newline corruption check (zero argv secrets)
#   fdai_verify_easy_auth_boundary     - live /healthz, /readyz, unauth API block & Entra login redirect check
#   fdai_openai_account_for_endpoint / fdai_openai_role_state / fdai_ensure_openai_role /
#   fdai_openai_grant_command          - keyless Azure OpenAI access checks shared by deploy and update
#   fdai_version_ge / fdai_require_tool_versions - minimum tool versions
#   fdai_require_pg_dump_compatible <server_major> - pg_dump major >= server major
#   fdai_ledger_migrator_script / fdai_ledger_migrator_cmd [bundle] - apply each migration file
#                                      once, recorded in public.fdai_schema_migrations, with role/grant verification
#   fdai_installation_report_*         - choice, notice, and sending of the installation report to the Release Hub
#   fdai_installation_status_*         - status code of the installation for the request of the release list
#   fdai_pg_tls_*                      - certificate of the self-hosted PostgreSQL and the CA mount of its clients
#
# This file must stay parseable by bash 3.2 up to (and including) the version guard.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

if [ -z "${BASH_VERSINFO:-}" ] || [ "${BASH_VERSINFO[0]:-0}" -lt 4 ]; then
  echo "ERROR: bash >= 4 is required (found ${BASH_VERSION:-unknown}). On macOS install a modern bash (e.g. 'brew install bash') and re-run with it." >&2
  exit 2
fi

if [[ -n "${_FDAI_AZ_COMMON_LOADED:-}" ]]; then
  return 0 2>/dev/null || true
fi
_FDAI_AZ_COMMON_LOADED=1

fdai_require_bash4() {
  if (( BASH_VERSINFO[0] < 4 )); then
    echo "ERROR: bash >= 4 is required (found ${BASH_VERSION})." >&2
    exit 2
  fi
}

fdai_lower() {
  printf '%s' "${1,,}"
}

fdai_is_guid() {
  [[ "${1:-}" =~ ^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$ ]]
}

# Prints the object ID when exactly one Entra user has this address. Guests are found by mail, because
# their sign-in address is not their user principal name. The caller validates the address first.
# `fdai-hub` uses the same filter in hub_bootstrap_console_owner.rs.
fdai_entra_user_id() {
  local ids
  ids="$(az ad user list --filter "userPrincipalName eq '$1' or mail eq '$1' or otherMails/any(m:m eq '$1')" \
    --query "[].id" -o tsv </dev/null 2>/dev/null)" || return 1
  fdai_is_guid "$ids" || return 1
  printf '%s\n' "$ids"
}

# ---------------------------------------------------------------------------
# One installer per resource group
# ---------------------------------------------------------------------------
# The lock is a link whose target is the process ID, because creating a link either works or fails as a
# whole, and macOS has no flock. It covers this computer only: Azure offers no cheap lock on a group.
_FDAI_INSTALL_LOCK=""
fdai_hold_install_lock() {
  local lock holder
  lock="${TMPDIR:-/tmp}/fdai-install-$(fdai_lower "$1-$2" | fdai_sha256 | cut -c1-16).lock"
  if ! ln -s "$$" "$lock" 2>/dev/null; then
    holder="$(readlink "$lock" 2>/dev/null || true)"
    if [[ "$holder" =~ ^[0-9]+$ ]] && ps -p "$holder" >/dev/null 2>&1; then
      echo "ERROR: another FDAI installation or update of resource group '$2' is running on this computer (process ${holder}). Wait until it ends. If process ${holder} is not an FDAI installer, delete ${lock} and retry." >&2
      return 1
    fi
    # The earlier run was killed before it could remove its lock.
    rm -f "$lock" 2>/dev/null || true
    if ! ln -s "$$" "$lock" 2>/dev/null; then
      echo "ERROR: cannot take the installation lock ${lock}. Another installer may have just started. Retry, or delete the file if none is running." >&2
      return 1
    fi
  fi
  _FDAI_INSTALL_LOCK="$lock"
}

fdai_release_install_lock() {
  if [[ -n "$_FDAI_INSTALL_LOCK" && "$(readlink "$_FDAI_INSTALL_LOCK" 2>/dev/null || true)" == "$$" ]]; then
    rm -f "$_FDAI_INSTALL_LOCK"
  fi
  _FDAI_INSTALL_LOCK=""
}

# ---------------------------------------------------------------------------
# Portable digests
# ---------------------------------------------------------------------------
fdai_sha256() {
  if command -v sha256sum >/dev/null 2>&1; then
    command sha256sum "$@" | awk '{print $1}'
  elif command -v shasum >/dev/null 2>&1; then
    command shasum -a 256 "$@" | awk '{print $1}'
  elif command -v openssl >/dev/null 2>&1; then
    if [[ $# -gt 0 ]]; then
      openssl dgst -sha256 -r "$@" | awk '{print $1}'
    else
      openssl dgst -sha256 -r | awk '{print $1}'
    fi
  else
    echo "ERROR: no SHA-256 tool available (sha256sum, shasum, or openssl)." >&2
    return 1
  fi
}

# Provide GNU coreutils-compatible sha256sum/sha1sum shims on macOS/BSD (shasum output and
# `-c` check format are identical), so legacy `| sha256sum | cut -c1-6` call sites keep working.
if ! command -v sha256sum >/dev/null 2>&1 && command -v shasum >/dev/null 2>&1; then
  sha256sum() { command shasum -a 256 "$@"; }
fi
if ! command -v sha1sum >/dev/null 2>&1 && command -v shasum >/dev/null 2>&1; then
  sha1sum() { command shasum -a 1 "$@"; }
fi

# ---------------------------------------------------------------------------
# Subscription-scoped az wrapper
# ---------------------------------------------------------------------------
FDAI_AZ_SUBSCRIPTION_ID="${FDAI_AZ_SUBSCRIPTION_ID:-}"

# Runs the Azure CLI. While FDAI_AZ_DEADLINE holds a value of SECONDS, a call ends there: a network that drops
# packets gives no answer, and the CLI alone waits many minutes. Ends with 124 when the time is up.
_fdai_az_run() {
  if [[ -z "${FDAI_AZ_DEADLINE:-}" ]] || ! command -v timeout >/dev/null 2>&1; then
    command az "$@"
    return $?
  fi
  [[ "$SECONDS" -lt "$FDAI_AZ_DEADLINE" ]] || return 124
  timeout -k 5 "$((FDAI_AZ_DEADLINE - SECONDS))" az "$@"
}

fdai_install_az_subscription_wrapper() {
  FDAI_AZ_SUBSCRIPTION_ID="$1"
  # Scope ARM reads/writes to FDAI_AZ_SUBSCRIPTION_ID without mutating the global CLI default,
  # skipping tenant/global subcommands that do not accept --subscription.
  az() {
    case "${1:-}" in
      ad|rest|extension|account|login|logout|version|config|configure|cloud|bicep)
        _fdai_az_run "$@"
        return $?
        ;;
    esac
    local _arg
    for _arg in "$@"; do
      case "$_arg" in
        --subscription|--subscription=*)
          _fdai_az_run "$@"
          return $?
          ;;
      esac
    done
    if [[ -n "${FDAI_AZ_SUBSCRIPTION_ID:-}" ]]; then
      _fdai_az_run "$@" --subscription "$FDAI_AZ_SUBSCRIPTION_ID"
    else
      _fdai_az_run "$@"
    fi
  }
}

# ---------------------------------------------------------------------------
# Retry / read classification
# ---------------------------------------------------------------------------
# ---------------------------------------------------------------------------
# Parallel steps: independent work of one stage runs at the same time. A step only gets work done early.
# The caller asks `fdai_step_ok <name>` and runs the same function in order when the answer is no, so a
# real failure prints the same error and administrator commands as an installation without parallel steps:
#   fdai_step_start vault bind_vault; fdai_step_wait
#   if ! fdai_step_ok vault; then bind_vault; fi    # not `||`: that would switch `set -e` off in bind_vault
# A step is a subshell: variables that it sets are lost. FDAI_PARALLEL_STEPS=0 runs everything in order.
# The caller cleans up TEMP_FILES and calls fdai_step_stop when it exits.
# ---------------------------------------------------------------------------
declare -A _FDAI_STEP_PID=() _FDAI_STEP_RC=()
_FDAI_STEP_DIR=""

# fdai_step_start <name> <function> [argument]...
fdai_step_start() {
  local name="$1"
  shift
  unset "_FDAI_STEP_RC[$name]"
  [[ "${FDAI_PARALLEL_STEPS:-1}" == "1" ]] || return 0
  if [[ -z "$_FDAI_STEP_DIR" ]]; then
    _FDAI_STEP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/.fdai-steps-XXXXXX")"
    TEMP_FILES+=("$_FDAI_STEP_DIR")
  fi
  (
    trap - EXIT INT TERM
    set -e
    "$@"
    # fdai-ignore: fdai-ql/shell-unbounded-loop reason=each call starts one job, and the installer calls it a fixed number of times
  ) </dev/null >"${_FDAI_STEP_DIR}/${name}" 2>&1 &
  _FDAI_STEP_PID["$name"]=$!
}

# fdai_step_wait : waits for every started step and shows the output of each one when it ends.
fdai_step_wait() {
  local name rc running reason began="$SECONDS"
  [[ ${#_FDAI_STEP_PID[@]} -gt 0 ]] || return 0
  echo "[fdai-steps] Running ${#_FDAI_STEP_PID[@]} steps at the same time: $(printf '%s\n' "${!_FDAI_STEP_PID[@]}" | sort | paste -sd ',' - | sed 's/,/, /g')"
  while [[ ${#_FDAI_STEP_PID[@]} -gt 0 ]]; do
    jobs -rp >"${_FDAI_STEP_DIR}/.running"
    running="$(<"${_FDAI_STEP_DIR}/.running")"
    for name in "${!_FDAI_STEP_PID[@]}"; do
      ! grep -qx "${_FDAI_STEP_PID[$name]}" <<<"$running" || continue
      rc=0
      wait "${_FDAI_STEP_PID[$name]}" || rc=$?
      unset "_FDAI_STEP_PID[$name]"
      _FDAI_STEP_RC["$name"]="$rc"
      if [[ "$rc" -eq 0 ]]; then
        cat "${_FDAI_STEP_DIR}/${name}"
        echo "[fdai-steps] Done: ${name} ($((SECONDS - began))s)"
      else
        # The run in order prints the full error; markers for the Hub must not appear twice.
        reason="$(grep -v 'FDAI_' "${_FDAI_STEP_DIR}/${name}" | grep 'ERROR' | tail -n 1 | cut -c1-300 || true)"
        echo "[fdai-steps] '${name}' did not finish at the same time as the others (rc=${rc}${reason:+: ${reason}}); it runs again in order." >&2
      fi
    done
    [[ ${#_FDAI_STEP_PID[@]} -eq 0 ]] || sleep "${FDAI_STEP_POLL_SECS:-1}"
  done
}

# fdai_step_ok <name> : true when the step ran and finished without an error.
fdai_step_ok() { [[ "${_FDAI_STEP_RC[$1]:-1}" == "0" ]]; }

_fdai_stop_tree() {
  local child
  for child in $(pgrep -P "$1" 2>/dev/null || true); do _fdai_stop_tree "$child"; done
  kill "$1" 2>/dev/null || true
}

# fdai_step_stop : ends the steps that still run, when the installer stops early.
fdai_step_stop() {
  local name
  for name in "${!_FDAI_STEP_PID[@]}"; do _fdai_stop_tree "${_FDAI_STEP_PID[$name]}"; done
  _FDAI_STEP_PID=()
}

fdai_az_error_is_transient() {
  local err="$1"
  # A resolver of a new Container Apps environment can keep the public address of a registry for up to an hour
  # after its private endpoint was made. Until then the closed registry refuses single pulls while others work.
  # A firewall on the way out cuts that connection instead: Get "https://<registry>/v2/": EOF.
  grep -qiE 'unable to pull image|WebhookValidationTimeout|client with IP .* is not allowed access|Get "https://[^"]+/v2/' <<<"$err" && return 0
  grep -qiE '(^|[^0-9])(429|500|502|503|504)([^0-9]|$)|TooManyRequests|Throttl|Retry-After|RetryableError|InternalServerError|ServiceUnavailable|GatewayTimeout|BadGateway|\(Conflict\)|Code: Conflict|"code": *"Conflict"|AnotherOperationInProgress|OperationNotAllowed.*(in progress|is in progress)|ServerBusy|Connection (reset|aborted|refused)|timed out|Read timed out|Temporary failure in name resolution|RemoteDisconnected' <<<"$err"
}

# ResourceNotProvisioned: a Container App whose first deployment failed has no secrets to read yet.
fdai_az_error_is_not_found() {
  local err="$1"
  grep -qiE -- 'ResourceNotFound|ResourceNotProvisioned|ResourceGroupNotFound|ParentResourceNotFound|SecretNotFound|NotFound\)|Code: NotFound|"code": *"NotFound"|was not found|could not be found|cannot be found|does not exist|not found in|No secret|[Ss]ecret not found|(^|[^0-9])404([^0-9]|$)' <<<"$err"
}

fdai_az_retry_after_secs() {
  local err="$1" ra
  ra="$(grep -oiE 'retry-after[^0-9]{0,6}[0-9]+' <<<"$err" | grep -oE '[0-9]+$' | head -n 1 || true)"
  [[ "$ra" =~ ^[0-9]+$ ]] && printf '%s' "$ra"
}

# az_retry <az args...>
#   Runs `az` (the subscription wrapper when installed) with bounded exponential backoff on
#   throttling/5xx/Conflict/AnotherOperationInProgress, honouring Retry-After. stdout of the
#   successful attempt is printed; the final stderr is printed to stderr (or written to
#   $FDAI_AZ_ERR_FILE when set). Do NOT use for commands that read a body from stdin.
#   Tunables: FDAI_AZ_RETRY_ATTEMPTS (default 5), FDAI_AZ_RETRY_BASE_DELAY (default 2s),
#   FDAI_AZ_RETRY_MAX_DELAY (default 60s).
az_retry() {
  local attempts="${FDAI_AZ_RETRY_ATTEMPTS:-5}"
  local base="${FDAI_AZ_RETRY_BASE_DELAY:-2}"
  local max_delay="${FDAI_AZ_RETRY_MAX_DELAY:-60}"
  local n=1 rc=0 out="" err="" wait_s ra errf
  errf="$(mktemp "${TMPDIR:-/tmp}/.fdai-az-err-XXXXXX")"
  while :; do
    rc=0
    out="$(az "$@" 2>"$errf")" || rc=$?
    if [[ "$rc" -eq 0 ]]; then
      rm -f "$errf"
      [[ -n "$out" ]] && printf '%s\n' "$out"
      return 0
    fi
    err="$(cat "$errf" 2>/dev/null || true)"
    if (( n < attempts )) && fdai_az_error_is_transient "$err"; then
      ra="$(fdai_az_retry_after_secs "$err" || true)"
      if [[ -n "$ra" ]]; then
        wait_s="$ra"
      else
        wait_s=$(( base * (1 << (n - 1)) ))
      fi
      (( wait_s > max_delay )) && wait_s="$max_delay"
      echo "[fdai-az] transient Azure CLI error (attempt ${n}/${attempts}, rc=${rc}); retrying in ${wait_s}s: ${err%%$'\n'*}" >&2
      sleep "$wait_s"
      n=$(( n + 1 ))
      continue
    fi
    if [[ -n "${FDAI_AZ_ERR_FILE:-}" ]]; then
      printf '%s' "$err" > "$FDAI_AZ_ERR_FILE"
    else
      [[ -n "$err" ]] && printf '%s\n' "$err" >&2
    fi
    rm -f "$errf"
    return "$rc"
  done
}

# True when every container of the execution still waits for its image. An unknown state is not "waiting".
aca_job_waits_for_image() {
  local replicas
  replicas="$(az rest --method GET -o json 2>/dev/null </dev/null \
    --uri "${FDAI_ARM_ENDPOINT:-https://management.azure.com}/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/jobs/$1/executions/$2/replicas?api-version=2024-10-02-preview")" || return 1
  jq -e '[.value[]?.properties.containers[]?] | length > 0 and all(.runningState == "Waiting" and .started == false and (.restartCount // 0) == 0)' \
    <<<"$replicas" >/dev/null 2>&1
}

# True when a container of the execution runs. An unknown state does not count as running.
aca_job_runs() {
  az rest --method GET -o json 2>/dev/null </dev/null \
    --uri "${FDAI_ARM_ENDPOINT:-https://management.azure.com}/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/jobs/$1/executions/$2/replicas?api-version=2024-10-02-preview" \
    | jq -e 'any(.value[]?.properties.containers[]?; .runningState == "Running")' >/dev/null 2>&1
}

# run_aca_job_execution <job> [polls] : starts the job, waits for it, and sets ACA_JOB_EXEC, ACA_JOB_STATUS and ACA_JOB_STARTS.
# Azure does not repeat a refused image pull of a job. A new node can still know only the public address of a
# registry that was just closed, so an execution whose container never started is stopped and started again.
# FDAI_ACA_POLL_HOOK names a function that is called after each poll; it ends the waiting when it fails.
run_aca_job_execution() {
  local job="$1" polls="${2:-90}" attempt i
  for attempt in 1 2 3 4; do
    ACA_JOB_STATUS="Running" ACA_JOB_STARTS="$attempt"
    ACA_JOB_EXEC="$(az containerapp job start -g "$RG" -n "$job" --query name -o tsv)" || return 1
    for i in $(seq 1 "$polls"); do
      ACA_JOB_STATUS="$(az containerapp job execution show -g "$RG" -n "$job" --job-execution-name "$ACA_JOB_EXEC" --query properties.status -o tsv 2>/dev/null || echo Running)"
      case "$ACA_JOB_STATUS" in Succeeded|Failed|Stopped|Degraded) return 0 ;; esac
      [[ -z "${FDAI_ACA_POLL_HOOK:-}" ]] || "$FDAI_ACA_POLL_HOOK" "$job" "$ACA_JOB_EXEC" || return 0
      if [[ "$attempt" -lt 4 && "$i" -ge "${FDAI_ACA_JOB_START_POLLS:-15}" ]] && aca_job_waits_for_image "$job" "$ACA_JOB_EXEC"; then
        echo "[fdai-az] Job ${job} could not get its image yet (attempt ${attempt}/4; the private registry address may still be spreading) - starting it again..." >&2
        az containerapp job stop -g "$RG" -n "$job" --job-execution-name "$ACA_JOB_EXEC" -o none >/dev/null 2>&1 || true
        continue 2
      fi
      sleep "${FDAI_ACA_POLL_DELAY:-5}"
    done
    if aca_job_waits_for_image "$job" "$ACA_JOB_EXEC"; then
      echo "ERROR: job ${job} never started, because Azure could not get its image from the private registry. Resume to try again." >&2
    fi
    return 0
  done
}

# az_read <az args...>
#   Read path that distinguishes "resource absent" from "could not read":
#     rc 0 -> found (stdout = value)
#     rc 3 -> not found (ResourceNotFound / 404 / does not exist)
#     rc 1 -> read failure after retries (throttling, auth, network) - callers must fail closed
az_read() {
  local errf rc=0 out err
  errf="$(mktemp "${TMPDIR:-/tmp}/.fdai-az-read-XXXXXX")"
  out="$(FDAI_AZ_ERR_FILE="$errf" az_retry "$@")" || rc=$?
  if [[ "$rc" -eq 0 ]]; then
    rm -f "$errf"
    [[ -n "$out" ]] && printf '%s\n' "$out"
    return 0
  fi
  err="$(cat "$errf" 2>/dev/null || true)"
  rm -f "$errf"
  if fdai_az_error_is_not_found "$err"; then
    return 3
  fi
  echo "[fdai-az] Azure read failed (rc=${rc}): az ${1:-} ${2:-} ${3:-} ...: ${err%%$'\n'*}" >&2
  return 1
}

# ---------------------------------------------------------------------------
# Sovereign-cloud aware endpoints (derived once from `az cloud show`)
# ---------------------------------------------------------------------------
FDAI_ARM_ENDPOINT="${FDAI_ARM_ENDPOINT:-}"
FDAI_PG_DNS_SUFFIX="${FDAI_PG_DNS_SUFFIX:-}"
FDAI_AAD_ENDPOINT="${FDAI_AAD_ENDPOINT:-}"
FDAI_GRAPH_ENDPOINT="${FDAI_GRAPH_ENDPOINT:-}"
FDAI_CLOUD_NAME="${FDAI_CLOUD_NAME:-}"

fdai_init_cloud_endpoints() {
  if [[ -n "$FDAI_ARM_ENDPOINT" && -n "$FDAI_PG_DNS_SUFFIX" && -n "$FDAI_AAD_ENDPOINT" && -n "$FDAI_GRAPH_ENDPOINT" ]]; then
    return 0
  fi
  local cj arm pg aad graph name
  cj="$(command az cloud show -o json 2>/dev/null || true)"
  if [[ -n "$cj" ]] && jq -e 'type == "object"' <<<"$cj" >/dev/null 2>&1; then
    arm="$(jq -r '.endpoints.resourceManager // empty' <<<"$cj")"
    pg="$(jq -r '.suffixes.postgresqlServerEndpoint // empty' <<<"$cj")"
    aad="$(jq -r '.endpoints.activeDirectory // empty' <<<"$cj")"
    graph="$(jq -r '.endpoints.microsoftGraphResourceId // empty' <<<"$cj")"
    name="$(jq -r '.name // empty' <<<"$cj")"
  fi
  arm="${arm:-https://management.azure.com/}"
  pg="${pg:-.postgres.database.azure.com}"
  aad="${aad:-https://login.microsoftonline.com/}"
  graph="${graph:-https://graph.microsoft.com/}"
  FDAI_ARM_ENDPOINT="${FDAI_ARM_ENDPOINT:-${arm%/}}"
  FDAI_PG_DNS_SUFFIX="${FDAI_PG_DNS_SUFFIX:-${pg#.}}"
  FDAI_AAD_ENDPOINT="${FDAI_AAD_ENDPOINT:-${aad%/}}"
  FDAI_GRAPH_ENDPOINT="${FDAI_GRAPH_ENDPOINT:-${graph%/}}"
  FDAI_CLOUD_NAME="${FDAI_CLOUD_NAME:-${name:-AzureCloud}}"
  if [[ ! "$FDAI_ARM_ENDPOINT" =~ ^https://[A-Za-z0-9.-]+(:[0-9]+)?$ ]]; then
    echo "ERROR: invalid ARM endpoint '${FDAI_ARM_ENDPOINT}' from 'az cloud show'." >&2
    exit 2
  fi
  if [[ ! "$FDAI_PG_DNS_SUFFIX" =~ ^[A-Za-z0-9.-]+$ ]]; then
    echo "ERROR: invalid PostgreSQL DNS suffix '${FDAI_PG_DNS_SUFFIX}' from 'az cloud show'." >&2
    exit 2
  fi
  if [[ ! "$FDAI_AAD_ENDPOINT" =~ ^https://[A-Za-z0-9.-]+(:[0-9]+)?$ ]]; then
    echo "ERROR: invalid Active Directory endpoint '${FDAI_AAD_ENDPOINT}' from 'az cloud show'." >&2
    exit 2
  fi
  if [[ ! "$FDAI_GRAPH_ENDPOINT" =~ ^https://[A-Za-z0-9.-]+(:[0-9]+)?$ ]]; then
    echo "ERROR: invalid Microsoft Graph endpoint '${FDAI_GRAPH_ENDPOINT}' from 'az cloud show'." >&2
    exit 2
  fi
  export FDAI_ARM_ENDPOINT FDAI_PG_DNS_SUFFIX FDAI_AAD_ENDPOINT FDAI_GRAPH_ENDPOINT FDAI_CLOUD_NAME
}

# ---------------------------------------------------------------------------
# Keyless Azure OpenAI access: every app identity needs a data-plane role on the account
# ---------------------------------------------------------------------------
FDAI_OPENAI_ROLE="Cognitive Services OpenAI User"

# fdai_openai_account_for_endpoint <endpoint> <subscription_id>
# Prints {id,name,resourceGroup} of the account that serves <endpoint>, looking in <subscription_id>
# first and then in every subscription the caller can read. Shared regional and non-Azure endpoints
# never match, so a role is only ever granted on the account the apps really call.
# Returns: 0 = found, 3 = no such account is visible, 1 = lookup failed.
fdai_openai_account_for_endpoint() {
  local endpoint="${1,,}" sub="$2" host subdomain="" accounts match query
  [[ "$endpoint" =~ ^https://([a-z0-9.-]+)(/.*)?$ ]] || return 3
  host="${BASH_REMATCH[1]}"
  [[ "$host" != *.api.cognitive.microsoft.* ]] || return 3
  if [[ "$host" =~ ^([a-z0-9-]+)\.(openai|cognitiveservices|services\.ai)\.azure\.(com|us|cn)$ ]]; then
    subdomain="${BASH_REMATCH[1]}"
  fi
  match='[ .[]
    | select((((.properties.customSubDomainName // "") | ascii_downcase) as $d | $subdomain != "" and $d == $subdomain)
        or ((.properties.endpoint // "") | ascii_downcase | rtrimstr("/")) == ("https://" + $host))
    | {id, name, resourceGroup} ] | if length == 1 then .[0] else empty end'
  accounts="$(az cognitiveservices account list --subscription "$sub" -o json 2>/dev/null || true)"
  accounts="$(jq -c --arg host "$host" --arg subdomain "$subdomain" "$match" <<<"${accounts:-[]}" 2>/dev/null || true)"
  if [[ -z "$accounts" ]]; then
    # One Resource Graph call covers all other subscriptions. host/subdomain are limited to [a-z0-9.-] above.
    query="Resources | where type =~ 'microsoft.cognitiveservices/accounts' | where tostring(properties.endpoint) startswith 'https://${host}'"
    [[ -z "$subdomain" ]] || query+=" or tostring(properties.customSubDomainName) =~ '${subdomain}'"
    accounts="$(az rest --method POST \
      --uri "${FDAI_ARM_ENDPOINT:-https://management.azure.com}/providers/Microsoft.ResourceGraph/resources?api-version=2021-03-01" \
      --headers "Content-Type=application/json" \
      --body "$(jq -cn --arg q "${query} | project id, name, resourceGroup, properties" '{query:$q}')" -o json 2>/dev/null)" || return 1
    accounts="$(jq -c '.data | arrays' <<<"$accounts" 2>/dev/null)" || return 1
    [[ -n "$accounts" ]] || return 1
    accounts="$(jq -c --arg host "$host" --arg subdomain "$subdomain" "$match" <<<"$accounts" 2>/dev/null)" || return 1
  fi
  [[ -n "$accounts" ]] || return 3
  printf '%s\n' "$accounts"
}

# fdai_openai_role_state <principal_id> <account_id>
# Prints present, missing, or unknown (assignments could not be read). Inherited grants count.
fdai_openai_role_state() {
  local principal="$1" account="$2" sub roles
  sub="$(cut -d/ -f3 <<<"$account")"
  if ! roles="$(az role assignment list --assignee "$principal" --scope "$account" --include-inherited \
    --subscription "$sub" --query "[].roleDefinitionName" -o json 2>/dev/null)"; then
    echo unknown
    return 0
  fi
  jq -r --arg role "$FDAI_OPENAI_ROLE" '
    # Built-in roles whose data actions cover model inference. "Azure AI ..." are earlier names of "Foundry ...".
    if any(.[]; IN($role, "Cognitive Services OpenAI Contributor", "Cognitive Services User", "Azure AI Developer",
      "Foundry User", "Foundry Owner", "Foundry Project Manager", "Azure AI User", "Azure AI Project Manager"))
    then "present" else "missing" end' <<<"${roles:-[]}" 2>/dev/null || echo unknown
}

# fdai_ensure_openai_role <principal_id> <account_id>
# Returns: 0 = already held or granted now, 1 = the grant failed (first error line on stderr).
fdai_ensure_openai_role() {
  local principal="$1" account="$2" sub err
  [[ "$(fdai_openai_role_state "$principal" "$account")" != "present" ]] || return 0
  sub="$(cut -d/ -f3 <<<"$account")"
  if err="$(az role assignment create --assignee-object-id "$principal" --assignee-principal-type ServicePrincipal \
    --role "$FDAI_OPENAI_ROLE" --scope "$account" --subscription "$sub" -o none 2>&1)" \
    || grep -qi "RoleAssignmentExists" <<<"$err"; then
    return 0
  fi
  grep -v '^WARNING' <<<"$err" | head -n 1 >&2
  return 1
}

# fdai_openai_grant_command <principal_id> <account_id> - the command an Azure RBAC admin can run instead.
fdai_openai_grant_command() {
  printf 'az role assignment create --assignee-object-id "%s" --assignee-principal-type ServicePrincipal --role "%s" --scope "%s" --subscription "%s"\n' \
    "$1" "$FDAI_OPENAI_ROLE" "$2" "$(cut -d/ -f3 <<<"$2")"
}

# ---------------------------------------------------------------------------
# Account menu organization name: recorded at installation, because Azure Resource Manager can omit the
# name when the Console managed identity asks
# ---------------------------------------------------------------------------
# fdai_clean_org_name <name> - prints the trimmed name; rc 1 when the Console would not show it.
fdai_clean_org_name() {
  jq -ner --arg n "$1" '$n | gsub("^\\s+|\\s+$"; "")
    | select(length > 0 and length <= 160 and (startswith("secretref:") | not)
        and (explode | all(. >= 32 and (. < 127 or . > 159))))' 2>/dev/null
}

# fdai_tenant_display_name <tenant_id> - prints the name of the tenant as the signed-in account sees it.
fdai_tenant_display_name() {
  local rows name
  rows="$(az rest --method GET \
    --uri "${FDAI_ARM_ENDPOINT:-https://management.azure.com}/tenants?api-version=2022-12-01" -o json 2>/dev/null)" || return 1
  name="$(jq -er --arg t "${1,,}" '[.value[] | select((.tenantId // "" | ascii_downcase) == $t) | .displayName // empty][0] // empty' \
    <<<"$rows" 2>/dev/null)" || return 1
  fdai_clean_org_name "$name"
}

# ---------------------------------------------------------------------------
# Account menu photo (optional): the Console identity reads profile photos through Microsoft Graph
# ---------------------------------------------------------------------------
FDAI_GRAPH_APP_ID="00000003-0000-0000-c000-000000000000"
FDAI_PHOTO_PERMISSION="ProfilePhoto.Read.All"

# Prints "<Graph service principal ID> <app role ID>" of the photo permission; rc 1 when unreadable.
_fdai_photo_role() {
  local sp
  sp="$(az rest --method GET \
    --uri "${FDAI_GRAPH_ENDPOINT:-https://graph.microsoft.com}/v1.0/servicePrincipals(appId='${FDAI_GRAPH_APP_ID}')?\$select=id,appRoles" \
    -o json 2>/dev/null)" || return 1
  jq -er --arg p "$FDAI_PHOTO_PERMISSION" '
    (.appRoles[] | select(.value == $p and (.allowedMemberTypes | index("Application"))) | .id) as $role
    | "\(.id) \($role)"' <<<"$sp" 2>/dev/null
}

# fdai_photo_access_state <principal_id> - prints present, missing, or unknown (could not be read).
fdai_photo_access_state() {
  local role assigned
  if ! role="$(_fdai_photo_role)" || ! assigned="$(az rest --method GET \
    --uri "${FDAI_GRAPH_ENDPOINT:-https://graph.microsoft.com}/v1.0/servicePrincipals/$1/appRoleAssignments" \
    -o json 2>/dev/null)"; then
    echo unknown
    return 0
  fi
  jq -r --arg sp "${role% *}" --arg role "${role#* }" '
    if (.value | type) != "array" then "unknown"
    elif any(.value[]; .resourceId == $sp and .appRoleId == $role) then "present"
    else "missing" end' <<<"$assigned" 2>/dev/null || echo unknown
}

# fdai_ensure_photo_access <principal_id>
# Returns: 0 = already held or granted now, 1 = not granted (first error line on stderr).
fdai_ensure_photo_access() {
  local principal="$1" role body err
  [[ "$(fdai_photo_access_state "$principal")" != "present" ]] || return 0
  if ! role="$(_fdai_photo_role)"; then
    echo "Microsoft Graph permissions could not be read." >&2
    return 1
  fi
  body="$(jq -cn --arg p "$principal" --arg sp "${role% *}" --arg r "${role#* }" \
    '{principalId:$p, resourceId:$sp, appRoleId:$r}')"
  if err="$(az rest --method POST \
    --uri "${FDAI_GRAPH_ENDPOINT:-https://graph.microsoft.com}/v1.0/servicePrincipals/${principal}/appRoleAssignments" \
    --headers "Content-Type=application/json" --body "$body" -o none 2>&1)" \
    || grep -qi "already exist" <<<"$err"; then
    return 0
  fi
  grep -v '^WARNING' <<<"$err" | head -n 1 >&2
  return 1
}

# fdai_photo_grant_command <principal_id> - what an administrator who can consent to Graph runs instead.
fdai_photo_grant_command() {
  local graph="${FDAI_GRAPH_ENDPOINT:-https://graph.microsoft.com}"
  cat <<PHOTO_GRANT_EOF
GRAPH_SP_ID=\$(az ad sp show --id ${FDAI_GRAPH_APP_ID} --query id -o tsv)
ROLE_ID=\$(az ad sp show --id ${FDAI_GRAPH_APP_ID} --query "appRoles[?value=='${FDAI_PHOTO_PERMISSION}' && contains(allowedMemberTypes, 'Application')].id | [0]" -o tsv)
az rest --method POST --uri "${graph}/v1.0/servicePrincipals/$1/appRoleAssignments" --headers "Content-Type=application/json" --body "{\"principalId\":\"$1\",\"resourceId\":\"\${GRAPH_SP_ID}\",\"appRoleId\":\"\${ROLE_ID}\"}"
PHOTO_GRANT_EOF
}

# ---------------------------------------------------------------------------
# Microsoft 365 mail app: lets FDAI's managed identities sign in to a Microsoft 365 tenant without a secret.
# It holds no permission. A Microsoft 365 administrator approves it from the Console mail card.
# ---------------------------------------------------------------------------
FDAI_MAIL_APP_AUDIENCE="api://AzureADTokenExchange"
# Where Microsoft returns after the approval; must match 13-graph-mail.js and the Console route. Easy Auth
# must let it through: it copies the `scope` that Microsoft adds into its own sign-in, which then fails.
FDAI_MAIL_APPROVAL_PATH="/setup/mail-approval"

# The FDAI icons. A browser asks for them before the sign-in too; when Easy Auth answers with the Microsoft
# sign-in page instead, the tab and the shortcuts keep the Microsoft icon. They hold nothing but the logo.
# /teams is the start page of the chat inside Teams. It holds no data and does not exist until an
# administrator turns it on. The Microsoft sign-in page refuses to open inside Teams, so this page must come first.
# /api/v1/outside-calls starts a check that a person set up. It takes signed requests only and answers no question.
FDAI_CONSOLE_OPEN_PATHS=(/favicon.ico /apple-touch-icon.png /brand/fdai-favicon.svg /teams /api/v1/outside-calls)

# fdai_easy_auth_allows_path <path...> - reads the authConfigs JSON from stdin; true when all of them are open.
fdai_easy_auth_allows_path() {
  jq -e '$ARGS.positional - (.properties.globalValidation.excludedPaths // []) == []' --args "$@" >/dev/null 2>&1
}

# The Console paths that an AKS observer calls. Core checks the observer's signature on each request, so
# they need no sign-in. Must match OBSERVER_SIGNED_PATHS in fdai-contracts.
FDAI_OBSERVER_PATHS=(/v1/connector/probe /v1/connector/events/cursor /v1/connector/events /v1/connector/snapshots)

# fdai_easy_auth_observer_paths_match <on|off> - reads the authConfigs JSON from stdin.
fdai_easy_auth_observer_paths_match() {
  jq -e --arg want "$1" '(.properties.globalValidation.excludedPaths // []) as $have
    | [$ARGS.positional[] | . as $p | $have | index($p) != null] | if $want == "on" then all else any | not end' \
    --args "${FDAI_OBSERVER_PATHS[@]}" >/dev/null 2>&1
}

# fdai_easy_auth_allow_path <authConfigs/current URL> <path...>
# Lets the paths through without a sign-in and keeps every other setting. When Azure does not store exactly
# that, the previous settings are written back. Returns 1 with the reason on stderr.
fdai_easy_auth_allow_path() {
  local url="$1" before after want err
  before="$(az rest --method GET --uri "$url" -o json 2>/dev/null)" \
    && jq -e '.properties | type == "object"' <<<"$before" >/dev/null 2>&1 \
    || { echo "The Console sign-in settings could not be read." >&2; return 1; }
  ! fdai_easy_auth_allows_path "${@:2}" <<<"$before" || return 0
  want="$(jq -c '{properties: (.properties | .globalValidation.excludedPaths |= ((. // []) + ($ARGS.positional - (. // []))))}' --args "${@:2}" <<<"$before")"
  if ! err="$(az rest --method PUT --uri "$url" --headers "Content-Type=application/json" --body "$want" -o none 2>&1)"; then
    grep -v '^WARNING' <<<"$err" | head -n 1 >&2
    return 1
  fi
  after="$(az rest --method GET --uri "$url" -o json 2>/dev/null || true)"
  jq -en --argjson want "$want" --argjson after "${after:-null}" '$after.properties == $want.properties' >/dev/null 2>&1 && return 0
  if az rest --method PUT --uri "$url" --headers "Content-Type=application/json" --body "$(jq -c '{properties}' <<<"$before")" -o none 2>/dev/null; then
    echo "Azure did not store the Console sign-in settings as sent, so the previous ones were restored." >&2
  else
    echo "Azure did not store the Console sign-in settings as sent, and the previous ones could NOT be restored. Check Authentication on the Console app." >&2
  fi
  return 1
}

# Prints the app ID of an unrecorded app that already trusts one of the identities, or of an unfinished
# one left under this name. An app that someone else could sign in as is never taken over.
_fdai_mail_app_find() {
  local me apps app creds owners
  me="$(az ad signed-in-user show --query id -o tsv 2>/dev/null || true)"
  apps="$(az ad app list --filter "startswith(displayName,'fdai-mail')" \
    --query "[?signInAudience=='AzureADMultipleOrgs' && !passwordCredentials && !keyCredentials].{id:appId,name:displayName}" -o json 2>/dev/null)" || return 1
  while IFS= read -r app; do
    [[ -n "$app" ]] || continue
    creds="$(az ad app federated-credential list --id "${app%% *}" -o json 2>/dev/null)" || return 1
    owners="$(az ad app owner list --id "${app%% *}" --query "[].id" -o json 2>/dev/null)" || return 1
    if jq -en --argjson creds "$creds" --argjson owners "$owners" --arg me "$me" --arg issuer "$MAIL_APP_ISSUER" \
      --arg name "${app#* }" --arg want "$MAIL_APP_NAME" '
      ($owners - [$me] | length) == 0
      and all($creds[]; .issuer == $issuer and (.subject | IN($ARGS.positional[])))
      and (($creds | length) > 0 or $name == $want)' --args "${MAIL_APP_SUBJECTS[@]#*=}" >/dev/null; then
      echo "${app%% *}"
      return 0
    fi
  done < <(jq -r '.[] | "\(.id) \(.name)"' <<<"$apps")
}

# fdai_mail_app_inspect <recorded app ID or ""> <name for a new app> <tenant ID> <console principal> <core principal> [console origin...]
# Read-only. Sets MAIL_APP_ID, MAIL_APP_STATE (missing, incomplete, ready) and MAIL_APP_PLAN.
# Returns 1 when Microsoft Entra could not be read.
fdai_mail_app_inspect() {
  local recorded="$1" app creds item rc=0
  MAIL_APP_ID="" MAIL_APP_STATE="missing" MAIL_APP_NAME="$2"
  MAIL_APP_ISSUER="${FDAI_AAD_ENDPOINT:-https://login.microsoftonline.com}/$3/v2.0"
  MAIL_APP_PLAN=() MAIL_APP_MISSING_SUBJECTS=() MAIL_APP_REDIRECTS=()
  MAIL_APP_SUBJECTS=("console=$4")
  [[ -z "$5" || "$5" == "$4" ]] || MAIL_APP_SUBJECTS+=("core=$5")
  for item in "${@:6}"; do MAIL_APP_REDIRECTS+=("${item}${FDAI_MAIL_APPROVAL_PATH}"); done
  app='{}' creds='[]'
  if fdai_is_guid "$recorded"; then
    app="$(az_read ad app show --id "$recorded" -o json 2>/dev/null)" || rc=$?
    [[ "$rc" -ne 1 ]] || return 1
    [[ "$rc" -eq 3 ]] || MAIL_APP_ID="$recorded"
  fi
  if [[ -z "$MAIL_APP_ID" ]]; then
    MAIL_APP_ID="$(_fdai_mail_app_find)" || { MAIL_APP_ID=""; return 1; }
    [[ -z "$MAIL_APP_ID" ]] || app="$(az_read ad app show --id "$MAIL_APP_ID" -o json 2>/dev/null)" || return 1
  fi
  if [[ -n "$MAIL_APP_ID" ]]; then
    creds="$(az_read ad app federated-credential list --id "$MAIL_APP_ID" -o json 2>/dev/null)" || return 1
  else
    app='{}'
    MAIL_APP_PLAN+=("create the app registration '${MAIL_APP_NAME}' (no permission, no secret)")
  fi
  for item in "${MAIL_APP_SUBJECTS[@]}"; do
    jq -e --arg i "$MAIL_APP_ISSUER" --arg s "${item#*=}" --arg a "$FDAI_MAIL_APP_AUDIENCE" \
      'any(.[]; .issuer == $i and .subject == $s and (.audiences | index($a)))' <<<"$creds" >/dev/null && continue
    MAIL_APP_MISSING_SUBJECTS+=("$item")
    MAIL_APP_PLAN+=("trust the ${item%%=*} managed identity ${item#*=}")
  done
  # Redirect URIs are replaced as a whole, so the ones already there are sent again.
  mapfile -t MAIL_APP_MERGED_REDIRECTS < <(jq -r '(.web.redirectUris // []) + $ARGS.positional | unique[]' --args "${MAIL_APP_REDIRECTS[@]}" <<<"$app")
  MAIL_APP_REDIRECTS_MISSING="$(jq -r '$ARGS.positional - (.web.redirectUris // []) | length' --args "${MAIL_APP_REDIRECTS[@]}" <<<"$app")"
  [[ "$MAIL_APP_REDIRECTS_MISSING" == "0" ]] || MAIL_APP_PLAN+=("return from the administrator approval to ${MAIL_APP_REDIRECTS[*]}")
  [[ -z "$MAIL_APP_ID" ]] || MAIL_APP_STATE="$([[ "${#MAIL_APP_PLAN[@]}" -eq 0 ]] && echo ready || echo incomplete)"
}

# fdai_mail_app_apply - carries out what fdai_mail_app_inspect found.
# Returns 1 with the first error line on stderr. MAIL_APP_ID is set as soon as the app exists.
fdai_mail_app_apply() {
  local item try err="" redirects=()
  [[ "${#MAIL_APP_MERGED_REDIRECTS[@]}" -eq 0 ]] || redirects=(--web-redirect-uris "${MAIL_APP_MERGED_REDIRECTS[@]}")
  if [[ -z "$MAIL_APP_ID" ]]; then
    if ! err="$(az ad app create --display-name "$MAIL_APP_NAME" --sign-in-audience AzureADMultipleOrgs \
      "${redirects[@]}" --query appId -o tsv 2>&1)"; then
      grep -v '^WARNING' <<<"$err" | head -n 1 >&2
      return 1
    fi
    err="$(grep -v '^WARNING' <<<"$err" | tail -n 1 | tr -d '\r')"
    fdai_is_guid "$err" || { echo "Azure CLI returned no application ID." >&2; return 1; }
    MAIL_APP_ID="$err"
  elif [[ "$MAIL_APP_REDIRECTS_MISSING" != "0" ]]; then
    if ! err="$(az ad app update --id "$MAIL_APP_ID" "${redirects[@]}" -o none 2>&1)"; then
      grep -v '^WARNING' <<<"$err" | head -n 1 >&2
      return 1
    fi
  fi
  for item in "${MAIL_APP_MISSING_SUBJECTS[@]}"; do
    # A new app can take a few seconds to be found everywhere in Microsoft Entra.
    for try in 1 2 3 4 5; do
      if err="$(az ad app federated-credential create --id "$MAIL_APP_ID" -o none --parameters "$(jq -cn \
        --arg n "fdai-${item%%=*}-$(cut -c1-8 <<<"${item#*=}")" --arg i "$MAIL_APP_ISSUER" --arg s "${item#*=}" --arg a "$FDAI_MAIL_APP_AUDIENCE" \
        '{name:$n, issuer:$i, subject:$s, audiences:[$a]}')" 2>&1)"; then
        continue 2
      fi
      fdai_az_error_is_not_found "$err" && [[ "$try" -lt 5 ]] || break
      sleep "${FDAI_MAIL_APP_RETRY_SECS:-3}"
    done
    grep -v '^WARNING' <<<"$err" | head -n 1 >&2
    return 1
  done
}

# ---------------------------------------------------------------------------
# Mail Logic App: sends through an Outlook connection that a person signs in to from the Console mail card.
# Only the managed identities of the Console and Core can call it; its shared access key is off. The
# Console may manage that one connection and nothing else.
# ---------------------------------------------------------------------------
FDAI_MAIL_LOGIC_NAME="logic-fdai-mail"
FDAI_MAIL_LOGIC_ROLE="Logic App Contributor"
# `check` proves the caller without a mail. A failed send is never repeated, and the run history keeps no
# mail contents. mail_logic_app.rs reads these answers.
_fdai_mail_logic_definition() {
  cat <<'MAIL_LOGIC_EOF'
{
  "$schema": "https://schema.management.azure.com/providers/Microsoft.Logic/schemas/2016-06-01/workflowdefinition.json#",
  "contentVersion": "1.0.0.0",
  "parameters": {"$connections": {"defaultValue": {}, "type": "Object"}},
  "triggers": {"manual": {"type": "Request", "kind": "Http", "inputs": {"schema": {}},
    "runtimeConfiguration": {"secureData": {"properties": ["inputs", "outputs"]}}}},
  "actions": {"Check_only": {"type": "If", "runAfter": {},
    "expression": {"and": [{"equals": ["@triggerBody()?['check']", true]}]},
    "actions": {"Ready": {"type": "Response", "kind": "Http", "runAfter": {}, "inputs": {"statusCode": 200, "body": {"status": "ready"}}}},
    "else": {"actions": {
      "Send_mail": {"type": "ApiConnection", "runAfter": {}, "limit": {"timeout": "PT1M"},
        "runtimeConfiguration": {"secureData": {"properties": ["inputs", "outputs"]}},
        "inputs": {"host": {"connection": {"name": "@parameters('$connections')['office365']['connectionId']"}},
          "method": "post", "path": "/v2/Mail", "retryPolicy": {"type": "none"},
          "body": {"To": "@{join(triggerBody()?['to'],';')}", "Subject": "@{triggerBody()?['subject']}",
            "Body": "@{triggerBody()?['html']}", "Importance": "Normal",
            "Attachments": "@coalesce(triggerBody()?['attachments'],json('[]'))"}}},
      "Accepted": {"type": "Response", "kind": "Http", "runAfter": {"Send_mail": ["Succeeded"]},
        "inputs": {"statusCode": 200, "body": {"status": "accepted"}}},
      "Refused": {"type": "Response", "kind": "Http", "runAfter": {"Send_mail": ["Failed"]},
        "inputs": {"statusCode": 502, "body": {"status": "refused", "code": "@coalesce(outputs('Send_mail')?['statusCode'],0)"}}},
      "Unconfirmed": {"type": "Response", "kind": "Http", "runAfter": {"Send_mail": ["TimedOut"]},
        "inputs": {"statusCode": 504, "body": {"status": "unconfirmed"}}}
    }}}},
  "outputs": {}
}
MAIL_LOGIC_EOF
}

_fdai_mail_logic_url() {
  jq -r '.properties.accessEndpoint // empty | sub(":443/"; "/") | select(test("^https://[A-Za-z0-9.-]+\\.logic\\.azure\\.com/workflows/[A-Za-z0-9-]+$")) | . + "/triggers/manual/paths/invoke"' 2>/dev/null
}

# fdai_mail_logic_inspect <subscription ID> <resource group> <region> <tenant ID> <console principal> <core principal or "">
# Read-only. Sets MAIL_LOGIC_STATE (unsupported, missing, incomplete, ready), MAIL_LOGIC_PLAN, and, once they
# exist, MAIL_LOGIC_URL and MAIL_LOGIC_CONNECTION_ID. Returns 1 with the reason on stderr when Azure could
# not be read or another resource uses the name.
fdai_mail_logic_inspect() {
  local sub="$1" region="$3" ns state item rc roles logic='null' connection='null'
  # The tags of the installation: a tag policy also checks these two resources.
  local tags="${FDAI_MAIL_LOGIC_TAGS:-}"; [[ -n "$tags" ]] || tags='{}'
  local arm="${FDAI_ARM_ENDPOINT:-https://management.azure.com}" group="/subscriptions/$1/resourceGroups/$2/providers"
  region="${region// /}" region="${region,,}" # Container Apps reports "Korea Central", the connection "koreacentral"
  MAIL_LOGIC_STATE="missing" MAIL_LOGIC_URL="" MAIL_LOGIC_CONNECTION_ID="" MAIL_LOGIC_PRINCIPAL="$5"
  MAIL_LOGIC_PLAN=() MAIL_LOGIC_PROVIDERS=() MAIL_LOGIC_CONNECTION_BODY="" MAIL_LOGIC_BODY="" MAIL_LOGIC_NEEDS_ROLE=0
  if [[ "$arm" != "https://management.azure.com" ]]; then MAIL_LOGIC_STATE="unsupported"; return 0; fi
  MAIL_LOGIC_CONNECTION_PATH="${group}/Microsoft.Web/connections/${FDAI_MAIL_LOGIC_NAME}"
  MAIL_LOGIC_CONNECTION_URI="${arm}${MAIL_LOGIC_CONNECTION_PATH}?api-version=2016-06-01"
  MAIL_LOGIC_URI="${arm}${group}/Microsoft.Logic/workflows/${FDAI_MAIL_LOGIC_NAME}?api-version=2019-05-01"
  for ns in Microsoft.Logic Microsoft.Web; do
    state="$(az_read provider show -n "$ns" --query registrationState -o tsv 2>/dev/null)" \
      || { echo "The resource provider ${ns} could not be read." >&2; return 1; }
    [[ "$state" == "Registered" ]] || { MAIL_LOGIC_PROVIDERS+=("$ns"); MAIL_LOGIC_PLAN+=("register the resource provider ${ns}"); }
  done
  # An unregistered provider holds no resource, and Azure answers a read with an error instead of "not found".
  for item in connection logic; do
    ns="$([[ "$item" == "logic" ]] && echo Microsoft.Logic || echo Microsoft.Web)"
    [[ " ${MAIL_LOGIC_PROVIDERS[*]} " != *" ${ns} "* ]] || continue
    rc=0
    state="$(az_read rest --method GET --uri "$([[ "$item" == "logic" ]] && echo "$MAIL_LOGIC_URI" || echo "$MAIL_LOGIC_CONNECTION_URI")" -o json 2>/dev/null)" || rc=$?
    [[ "$rc" -ne 3 ]] || continue
    [[ "$rc" -eq 0 ]] && jq -e '.properties | type == "object"' <<<"$state" >/dev/null 2>&1 \
      || { echo "'${FDAI_MAIL_LOGIC_NAME}' could not be read." >&2; return 1; }
    jq -e '.tags["fdai:component"] == "mail"' <<<"$state" >/dev/null \
      || { echo "'${FDAI_MAIL_LOGIC_NAME}' exists without the tag fdai:component=mail, so it is left alone." >&2; return 1; }
    if [[ "$item" == "logic" ]]; then logic="$state"; else connection="$state"; fi
  done

  if [[ "$connection" == "null" ]]; then
    # An existing connection is never written again: that could drop the sign-in it holds.
    MAIL_LOGIC_CONNECTION_BODY="$(jq -cn --arg r "$region" --arg api "/subscriptions/${sub}/providers/Microsoft.Web/locations/${region}/managedApis/office365" --argjson tags "$tags" \
      '{location:$r, tags:($tags + {"fdai:managed":"true", "fdai:component":"mail"}), properties:{displayName:"FDAI mail sender", api:{id:$api}}}')"
    MAIL_LOGIC_PLAN+=("create the Outlook connection '${FDAI_MAIL_LOGIC_NAME}' (signed in to nothing until an Owner uses the Console mail card)")
  else
    MAIL_LOGIC_CONNECTION_ID="$MAIL_LOGIC_CONNECTION_PATH"
  fi
  MAIL_LOGIC_BODY="$(jq -cn --arg r "$region" --arg tenant "$4" --arg console "$5" --arg core "$6" --arg name "$FDAI_MAIL_LOGIC_NAME" \
    --arg connection "$MAIL_LOGIC_CONNECTION_PATH" --arg sub "$sub" --argjson definition "$(_fdai_mail_logic_definition)" \
    --argjson now "$logic" --argjson link "$connection" --argjson tags "$tags" '
    def policy($oid): {type:"AAD", claims:[{name:"iss", value:"https://sts.windows.net/\($tenant)/"}, {name:"aud", value:"https://management.azure.com/"}, {name:"oid", value:$oid}]};
    ($now.properties.accessControl.triggers.openAuthenticationPolicies.policies["fdai-core"]) as $known
    # An unknown Core identity keeps the access it has.
    | ({"fdai-console": policy($console)}
        + (if $core != "" and $core != $console then {"fdai-core": policy($core)} elif $core == "" and $known then {"fdai-core": $known} else {} end)) as $policies
    | {location: ($now.location // $r), tags: (($now.tags // {}) + $tags + {"fdai:managed":"true", "fdai:component":"mail"}),
       properties: {state: ($now.properties.state // "Enabled"), definition: $definition,
         parameters: {"$connections": {value: {office365: {connectionId: $connection, connectionName: $name,
           id: ($link.properties.api.id // "/subscriptions/\($sub)/providers/Microsoft.Web/locations/\($r)/managedApis/office365")}}}},
         accessControl: {triggers: {openAuthenticationPolicies: {policies: $policies}, sasAuthenticationPolicy: {state: "Disabled"}}}}}')"
  if [[ "$logic" == "null" ]]; then
    MAIL_LOGIC_PLAN+=("create the Logic App '${FDAI_MAIL_LOGIC_NAME}' that only the Console and Core can call (Consumption plan, billed per mail)")
  else
    MAIL_LOGIC_URL="$(_fdai_mail_logic_url <<<"$logic")"
    if jq -en --argjson want "$MAIL_LOGIC_BODY" --argjson now "$logic" '
      def ours: .properties | {definition, parameters, access: .accessControl.triggers};
      ($want | ours) == ($now | ours)' >/dev/null; then
      MAIL_LOGIC_BODY=""
    else
      MAIL_LOGIC_PLAN+=("correct the Logic App '${FDAI_MAIL_LOGIC_NAME}'")
    fi
  fi
  roles='[]'
  if [[ "$connection" != "null" ]]; then
    roles="$(az role assignment list --assignee "$5" --scope "$MAIL_LOGIC_CONNECTION_PATH" --include-inherited \
      --subscription "$sub" --query "[].roleDefinitionName" -o json 2>/dev/null)" \
      || { echo "The role assignments on '${FDAI_MAIL_LOGIC_NAME}' could not be read." >&2; return 1; }
  fi
  if ! jq -e --arg role "$FDAI_MAIL_LOGIC_ROLE" 'any(.[]; IN($role, "Contributor", "Owner"))' <<<"${roles:-[]}" >/dev/null; then
    MAIL_LOGIC_NEEDS_ROLE=1
    MAIL_LOGIC_PLAN+=("let the console managed identity $5 manage that connection only (${FDAI_MAIL_LOGIC_ROLE})")
  fi
  if [[ "${#MAIL_LOGIC_PLAN[@]}" -eq 0 && -n "$MAIL_LOGIC_URL" ]]; then MAIL_LOGIC_STATE="ready"
  elif [[ "$logic" != "null" || "$connection" != "null" ]]; then MAIL_LOGIC_STATE="incomplete"; fi
}

# fdai_mail_logic_apply - carries out what fdai_mail_logic_inspect found. Returns 1 with the first error
# line on stderr. MAIL_LOGIC_URL and MAIL_LOGIC_CONNECTION_ID are set as soon as both resources exist.
fdai_mail_logic_apply() {
  local ns out errf
  errf="$(mktemp "${TMPDIR:-/tmp}/.fdai-mail-logic-XXXXXX")"
  _fdai_mail_logic_failed() { grep -v '^WARNING' "$errf" | grep -m 1 . >&2 || echo "Azure gave no reason." >&2; rm -f "$errf"; return 1; }
  for ns in "${MAIL_LOGIC_PROVIDERS[@]}"; do
    az provider register -n "$ns" --wait >/dev/null 2>"$errf" || { _fdai_mail_logic_failed; return 1; }
  done
  if [[ -n "$MAIL_LOGIC_CONNECTION_BODY" ]]; then
    FDAI_AZ_ERR_FILE="$errf" az_retry rest --method PUT --uri "$MAIL_LOGIC_CONNECTION_URI" --headers "Content-Type=application/json" \
      --body "$MAIL_LOGIC_CONNECTION_BODY" -o none >/dev/null || { _fdai_mail_logic_failed; return 1; }
    MAIL_LOGIC_CONNECTION_ID="$MAIL_LOGIC_CONNECTION_PATH"
  fi
  if [[ -n "$MAIL_LOGIC_BODY" ]]; then
    out="$(FDAI_AZ_ERR_FILE="$errf" az_retry rest --method PUT --uri "$MAIL_LOGIC_URI" --headers "Content-Type=application/json" \
      --body "$MAIL_LOGIC_BODY" -o json)" || { _fdai_mail_logic_failed; return 1; }
    MAIL_LOGIC_URL="$(_fdai_mail_logic_url <<<"$out")"
    [[ -n "$MAIL_LOGIC_URL" ]] || { echo "Azure returned no usable address for '${FDAI_MAIL_LOGIC_NAME}'." > "$errf"; _fdai_mail_logic_failed; return 1; }
  fi
  if [[ "$MAIL_LOGIC_NEEDS_ROLE" -eq 1 ]]; then
    if ! az role assignment create --assignee-object-id "$MAIL_LOGIC_PRINCIPAL" --assignee-principal-type ServicePrincipal \
      --role "$FDAI_MAIL_LOGIC_ROLE" --scope "$MAIL_LOGIC_CONNECTION_PATH" --subscription "$(cut -d/ -f3 <<<"$MAIL_LOGIC_CONNECTION_PATH")" \
      -o none 2>"$errf" && ! grep -qi "RoleAssignmentExists" "$errf"; then
      _fdai_mail_logic_failed; return 1
    fi
  fi
  rm -f "$errf"
}

# ---------------------------------------------------------------------------
# Shared Entra ID / Easy Auth verification helpers (zero argv secrets)
# ---------------------------------------------------------------------------
# fdai_validate_entra_client_secret <app_id> <tenant_id> <secret_val>
# Returns: 0 = valid, 1 = invalid/expired/corrupted (AADSTS7000215/7000222 or warning text), 2 = network error
# FDAI_ENTRA_APP_UNKNOWN is 1 when the tenant has no app with this ID (AADSTS700016), also while a new app propagates.
fdai_validate_entra_client_secret() {
  local app_id="$1" tenant_id="$2" secret_val="$3"
  # shellcheck disable=SC2034
  FDAI_ENTRA_APP_UNKNOWN=0
  [[ -n "$app_id" && -n "$tenant_id" && -n "$secret_val" ]] || return 1
  # Fast-reject secrets contaminated by Azure CLI stderr warnings or newlines (e.g. 2>&1 capture).
  if [[ "$secret_val" == *$'\n'* || "$secret_val" == *$'\r'* \
     || "$secret_val" == *"WARNING:"* || "$secret_val" == *"credentials that you must protect"* ]]; then
    return 1
  fi
  local aad_base="${FDAI_AAD_ENDPOINT:-https://login.microsoftonline.com}"
  aad_base="${aad_base%/}"
  local resp="" err_code="" has_invalid_code=""
  # Pass form body via stdin so client_secret never appears in curl CLI argv / ps.
  resp="$(jq -rn --arg cid "$app_id" --arg sec "$secret_val" --arg scp "api://${app_id}/.default" \
    '"grant_type=client_credentials&client_id=" + ($cid | @uri) + "&client_secret=" + ($sec | @uri) + "&scope=" + ($scp | @uri)' \
    | curl --proto '=https' --tlsv1.2 -sS -m 15 -X POST \
      -H "Content-Type: application/x-www-form-urlencoded" \
      --data-binary @- \
      "${aad_base}/${tenant_id}/oauth2/v2.0/token" 2>/dev/null || true)"
  if [[ -z "$resp" ]] || ! jq -e 'type == "object"' <<<"$resp" >/dev/null 2>&1; then
    return 2
  fi
  # shellcheck disable=SC2034
  if jq -e '(.error_codes // []) | any(. == 700016)' <<<"$resp" >/dev/null 2>&1; then
    FDAI_ENTRA_APP_UNKNOWN=1
    return 1
  fi
  err_code="$(jq -r '.error // empty' <<<"$resp" 2>/dev/null || true)"
  has_invalid_code="$(jq -r 'if ((.error_codes // []) | any(. == 7000215 or . == 7000222)) then "yes" else "no" end' <<<"$resp" 2>/dev/null || echo no)"
  if [[ "$err_code" == "invalid_client" || "$has_invalid_code" == "yes" ]]; then
    return 1
  fi
  return 0
}

# fdai_verify_easy_auth_boundary <console_fqdn> [ip_restricted=0] [attempts=12] [interval=5]
# Verifies /healthz=200, /readyz=200, unauthenticated /api/v1/meta & mutation blocked (401/302, never 200),
# and unauthenticated root '/' redirects to Entra login (302, 401 Bearer challenge, or Easy Auth JS redirect).
# Prints diagnostic status summary on success or actionable error on stderr on failure.
fdai_verify_easy_auth_boundary() {
  local fqdn="$1"
  local ip_restricted="${2:-0}"
  local attempts="${3:-${FDAI_LIVE_PROBE_ATTEMPTS:-12}}"
  local interval="${4:-${FDAI_LIVE_PROBE_INTERVAL:-5}}"
  local aad_base="${FDAI_AAD_ENDPOINT:-https://login.microsoftonline.com}"
  aad_base="${aad_base%/}"
  local aad_host="${aad_base#https://}"
  aad_host="${aad_host%%/*}"

  local attempt qh="000" qr="000" health_ok=0
  for attempt in $(seq 1 "$attempts"); do
    qh="$(curl --proto '=https' --tlsv1.2 -sS -m 10 -o /dev/null -w '%{http_code}' "https://${fqdn}/healthz" 2>/dev/null || echo 000)"
    qr="$(curl --proto '=https' --tlsv1.2 -sS -m 10 -o /dev/null -w '%{http_code}' "https://${fqdn}/readyz" 2>/dev/null || echo 000)"
    if [[ "$qh" == "200" && "$qr" == "200" ]]; then
      health_ok=1
      break
    fi
    if [[ "$qh" == "403" && "$ip_restricted" == "1" ]]; then
      echo "ip_restricted_403"
      return 0
    fi
    sleep "$interval"
  done
  if [[ "$health_ok" -ne 1 ]]; then
    echo "ERROR: Console live health check failed (https://${fqdn}: /healthz=${qh}, /readyz=${qr})." >&2
    return 1
  fi

  local unauth_meta="000" unauth_mut="000" root_code="000" root_loc="" auth_ok=0
  local root_hdr="" root_challenge="" root_body=""
  for attempt in $(seq 1 "$attempts"); do
    unauth_meta="$(curl --proto '=https' --tlsv1.2 -sS -m 10 -o /dev/null -w '%{http_code}' "https://${fqdn}/api/v1/meta" 2>/dev/null || echo 000)"
    unauth_mut="$(curl --proto '=https' --tlsv1.2 -sS -m 10 -X POST -H 'Content-Type: application/json' -d '{"alert_key":"inv:probe","action":"ack"}' -o /dev/null -w '%{http_code}' "https://${fqdn}/api/v1/subscription-shield/inbox-alerts/action" 2>/dev/null || echo 000)"
    root_hdr="$(curl --proto '=https' --tlsv1.2 -sS -m 10 -D - -o /dev/null -H 'Accept: text/html' "https://${fqdn}/" 2>/dev/null || true)"
    root_code="$(printf '%s' "$root_hdr" | awk 'toupper($1) ~ /^HTTP\// {c=$2} END{print c+0}')"
    root_loc="$(printf '%s' "$root_hdr" | awk -F': ' 'tolower($1)=="location"{sub(/\r$/,"",$2); print $2; exit}')"
    if [[ "$root_code" == "401" ]]; then
      root_challenge="$(printf '%s' "$root_hdr" | awk 'tolower($1)=="www-authenticate:"{print; exit}')"
      if [[ "$root_challenge" == *"authorization_uri=\"${aad_base}/"* || "$root_challenge" == *'authorization_uri="https://login.microsoftonline.com/'* ]]; then
        root_code="302"
        root_loc="${aad_base}/ (401 Bearer challenge)"
      fi
    fi
    if [[ "$root_code" != "302" ]]; then
      root_body="$(curl --proto '=https' --tlsv1.2 -sS -m 10 \
        -A 'Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36' \
        -H 'Accept: text/html,application/xhtml+xml' "https://${fqdn}/" 2>/dev/null | head -c 4096 || true)"
      if [[ "$root_body" == *"window.location.replace('${aad_base}/"* || "$root_body" == *"window.location.replace('https://login.microsoftonline.com/"* ]]; then
        root_code="302"
        root_loc="${aad_base}/ (Easy Auth fragment-preserving redirect page)"
      fi
    fi
    if [[ "$unauth_meta" == "200" || "$unauth_mut" == "200" ]]; then
      echo "ERROR: fail-closed Easy Auth boundary violated on https://${fqdn}: unauthenticated request succeeded (meta=${unauth_meta}, mut=${unauth_mut})." >&2
      return 1
    fi
    if [[ ("$unauth_meta" == "302" || "$unauth_meta" == "401") \
       && ("$unauth_mut" == "302" || "$unauth_mut" == "401") \
       && "$root_code" == "302" \
       && ("$root_loc" == *"$aad_host"* || "$root_loc" == *"login.microsoftonline.com"* || "$root_loc" == *"/.auth/login/aad"*) ]]; then
      auth_ok=1
      break
    fi
    sleep "$interval"
  done
  if [[ "$auth_ok" -ne 1 ]]; then
    echo "ERROR: fail-closed Easy Auth boundary did not converge on https://${fqdn} (meta=${unauth_meta}, mut=${unauth_mut}, root_http=${root_code}, root_location=${root_loc:-none}; expected redirect to ${aad_host})." >&2
    return 1
  fi
  echo "healthz=200, readyz=200, unauth_meta=${unauth_meta}, unauth_mut=${unauth_mut}, root_redirect=302->entra"
  return 0
}

# ---------------------------------------------------------------------------
# Tool version guards
# ---------------------------------------------------------------------------
# fdai_version_ge <actual> <minimum>  (dotted numeric; leading 'v'/'jq-' tolerated)
fdai_version_ge() {
  local a="${1#v}" b="${2#v}"
  a="${a#jq-}"
  local -a av bv
  IFS='.' read -r -a av <<<"${a%%[^0-9.]*}"
  IFS='.' read -r -a bv <<<"${b%%[^0-9.]*}"
  local i x y
  for i in 0 1 2; do
    x="${av[$i]:-0}"; y="${bv[$i]:-0}"
    [[ "$x" =~ ^[0-9]+$ ]] || x=0
    [[ "$y" =~ ^[0-9]+$ ]] || y=0
    if (( 10#$x > 10#$y )); then return 0; fi
    if (( 10#$x < 10#$y )); then return 1; fi
  done
  return 0
}

_fdai_check_min_version() {
  local tool="$1" actual="$2" min="$3"
  if [[ -z "$actual" ]]; then
    echo "[fdai-preflight] WARN: could not determine ${tool} version (minimum ${min}); continuing." >&2
    return 0
  fi
  if ! fdai_version_ge "$actual" "$min"; then
    local how=""
    [[ "$tool" != "az" ]] || how=" with 'az upgrade'"
    echo "ERROR: ${tool} ${actual} is older than the required minimum ${min}. Upgrade ${tool}${how} (or set FDAI_SKIP_TOOL_VERSION_CHECK=1 at your own risk)." >&2
    return 1
  fi
}

# fdai_pg_ensure_db <resource group> <server> <database>
# Creating a database that exists succeeds. Another failure must stop the installation here: without
# the database, a later stage ends with an error that does not name the cause.
fdai_pg_ensure_db() {
  local err=""
  err="$(az postgres flexible-server db create -g "$1" -s "$2" -n "$3" -o none 2>&1 >/dev/null)" && return 0
  az postgres flexible-server db show -g "$1" -s "$2" -n "$3" -o none >/dev/null 2>&1 && return 0
  echo "ERROR: Azure did not create the database '$3' on the PostgreSQL server '$2': $(tail -n 3 <<<"$err" | cut -c1-500)" >&2
  return 1
}

# fdai_pg_enable_storage_growth <resource group> <server>
# Let Azure enlarge the disk before it is full. PostgreSQL accepts no more writes on a full disk, and then
# FDAI stops as a whole. The disk grows only when it is needed and never shrinks. The tag
# 'fdai:storage-auto-grow' with the value 'off' on the server keeps the current setting. A refusal is only
# a warning, because the installation works without it until the disk is full.
fdai_pg_enable_storage_growth() {
  local rg="$1" server="$2" info="" now="" err=""
  if ! info="$(az postgres flexible-server show -g "$rg" -n "$server" -o json 2>/dev/null)" || [[ -z "$info" ]]; then
    echo "WARNING: Could not read the disk settings of the PostgreSQL server '${server}', so automatic disk growth was not checked." >&2
    return 0
  fi
  now="$(jq -r 'if ((.tags // {})["fdai:storage-auto-grow"] // "" | ascii_downcase) == "off" then "off" else (.storage.autoGrow // "Disabled") end' <<<"$info")"
  [[ "$now" == "Disabled" ]] || return 0
  if err="$(az postgres flexible-server update -g "$rg" -n "$server" --storage-auto-grow Enabled --yes -o none 2>&1 >/dev/null </dev/null)"; then
    echo "[fdai-postgres] Azure now enlarges the disk of '${server}' before it is full."
  else
    echo "WARNING: Automatic disk growth of the PostgreSQL server '${server}' was not turned on. Turn it on in the Azure portal under Compute + storage: $(tail -n 3 <<<"$err" | cut -c1-500)" >&2
  fi
  return 0
}

# fdai_pg_apply_settings <resource group> <server>
# Set the extensions that the migrations create, and the audit and connection logs. Call it as late as
# possible: a zone-redundant server reports Ready minutes before its standby exists, and until then Azure
# refuses every setting. Values that an operator chose stay, and extensions are only added.
FDAI_PG_EXTENSIONS="VECTOR,PG_TRGM,PGCRYPTO,UUID-OSSP,PGAUDIT"
fdai_pg_apply_settings() {
  local rg="$1" server="$2" list="" err="" name want have i told=0
  if ! list="$(az postgres flexible-server parameter list -g "$rg" -s "$server" -o json 2>/dev/null)" || [[ -z "$list" ]]; then
    echo "ERROR: Could not read the settings of the PostgreSQL server '${server}'." >&2
    return 1
  fi
  while IFS=$'\t' read -r -u 9 name want; do
    if [[ "$name" == "azure.extensions" ]]; then
      have="$(jq -r '[.[] | select(.name == "azure.extensions") | .value // ""] | first // "" | ascii_upcase | gsub(" "; "")' <<<"$list")"
      want="$(jq -rn --arg h "$have" --arg w "$want" '($h | split(",") | map(select(. != ""))) as $a | $a + (($w | split(",")) - $a) | join(",")')"
      [[ "$want" != "$have" ]] || continue
    else
      have="$(jq -r --arg n "$name" --arg w "$want" '[.[] | select(.name == $n)] | first // {} | if (.source // "system-default") != "system-default" or (.value // "" | ascii_downcase) == ($w | ascii_downcase) then "keep" else "" end' <<<"$list")"
      [[ -z "$have" ]] || continue
    fi
    for i in $(seq 1 "${FDAI_PG_SETTING_POLLS:-80}"); do
      err="$(az postgres flexible-server parameter set -g "$rg" -s "$server" --name "$name" --value "$want" -o none 2>&1 >/dev/null </dev/null)" && continue 2
      grep -qiE 'UpdateUnAllowedDuringHA|provisioned with high availability|ServerIsBusy' <<<"$err" || break
      if [[ "$told" -eq 0 ]]; then
        echo "[fdai-postgres] Waiting until Azure finishes the standby of '${server}'. It refuses settings until then, usually for about 5 minutes..."
        told=1
      fi
      sleep "${FDAI_PG_SETTING_INTERVAL:-15}"
    done
    err="$(tail -n 3 <<<"$err" | cut -c1-500)"
    if [[ "$name" == "azure.extensions" ]]; then
      echo "ERROR: Azure did not allow the database extensions (${want}) on the PostgreSQL server '${server}', and the database migrations need them: ${err}" >&2
      return 1
    fi
    echo "WARNING: The setting '${name}' of the PostgreSQL server '${server}' was not applied: ${err}" >&2
  done 9<<SETTINGS
azure.extensions	${FDAI_PG_EXTENSIONS}
ssl_min_protocol_version	TLSv1.2
pgaudit.log	DDL,ROLE,WRITE
connection_throttle.enable	on
log_connections	on
log_disconnections	on
log_checkpoints	on
SETTINGS
  return 0
}

# fdai_require_tool_versions <tool>...   (supported: az jq kubectl pg_dump psql)
# 2.87 changed the PostgreSQL database and firewall options that the scripts use, and 2.87 itself cannot
# list virtual networks of a subscription. Older versions fail there in the middle of an installation.
FDAI_MIN_AZ_VERSION="${FDAI_MIN_AZ_VERSION:-2.88.0}"
FDAI_MIN_JQ_VERSION="${FDAI_MIN_JQ_VERSION:-1.6}"
FDAI_MIN_KUBECTL_VERSION="${FDAI_MIN_KUBECTL_VERSION:-1.27.0}"
FDAI_MIN_PG_CLIENT_VERSION="${FDAI_MIN_PG_CLIENT_VERSION:-14.0}"
fdai_require_tool_versions() {
  [[ "${FDAI_SKIP_TOOL_VERSION_CHECK:-0}" == "1" ]] && return 0
  local tool v rc=0
  for tool in "$@"; do
    command -v "$tool" >/dev/null 2>&1 || continue
    v=""
    case "$tool" in
      az)
        v="$(command az version -o json 2>/dev/null | jq -r '."azure-cli" // empty' 2>/dev/null || true)"
        _fdai_check_min_version az "$v" "$FDAI_MIN_AZ_VERSION" || rc=1
        ;;
      jq)
        v="$(jq --version 2>/dev/null | sed -E 's/^jq-//' || true)"
        _fdai_check_min_version jq "$v" "$FDAI_MIN_JQ_VERSION" || rc=1
        ;;
      kubectl)
        v="$(kubectl version --client -o json 2>/dev/null | jq -r '.clientVersion.gitVersion // empty' 2>/dev/null || true)"
        _fdai_check_min_version kubectl "${v#v}" "$FDAI_MIN_KUBECTL_VERSION" || rc=1
        ;;
      pg_dump|psql|pg_restore)
        v="$("$tool" --version 2>/dev/null | grep -oE '[0-9]+(\.[0-9]+)+' | head -n 1 || true)"
        _fdai_check_min_version "$tool" "$v" "$FDAI_MIN_PG_CLIENT_VERSION" || rc=1
        ;;
    esac
  done
  return "$rc"
}

# fdai_pg_client_major <tool>  -> prints client major version (e.g. 16)
fdai_pg_client_major() {
  "${1:-pg_dump}" --version 2>/dev/null | grep -oE '[0-9]+(\.[0-9]+)*' | head -n 1 | cut -d. -f1
}

# fdai_require_pg_dump_compatible <server_major>
fdai_require_pg_dump_compatible() {
  local server_major="$1" client_major
  [[ "${FDAI_SKIP_TOOL_VERSION_CHECK:-0}" == "1" ]] && return 0
  client_major="$(fdai_pg_client_major pg_dump)"
  if [[ ! "$server_major" =~ ^[0-9]+$ || ! "$client_major" =~ ^[0-9]+$ ]]; then
    echo "[fdai-preflight] WARN: could not compare pg_dump (${client_major:-?}) and server (${server_major:-?}) major versions; continuing." >&2
    return 0
  fi
  if (( client_major < server_major )); then
    echo "ERROR: pg_dump major ${client_major} is older than source server major ${server_major}; install PostgreSQL client >= ${server_major}." >&2
    return 1
  fi
}

# fdai_secure_state_dir <subdir>  -> creates ~/.fdai/<subdir> (0700) and prints its path
fdai_secure_state_dir() {
  local base="${FDAI_STATE_HOME:-${HOME:-/tmp}/.fdai}" d
  d="${base}/${1}"
  mkdir -p "$d"
  chmod 700 "$base" "$d" 2>/dev/null || true
  printf '%s' "$d"
}

# --- Ledger-aware PostgreSQL migrator -------------------------------------------------------
# The migrator SQL bundle concatenates every migration file behind a "-- <relative path>.sql"
# header. Replaying the whole bundle on an existing database fails on the first non-idempotent
# DDL (for example a plain CREATE INDEX), so this runner applies each file at most once, in its
# own transaction, and records it in public.fdai_schema_migrations inside that transaction.
#
# Legacy databases migrated before the ledger existed (public tables present, ledger empty) were
# built by exactly one successful full replay of an older bundle, because every later replay
# failed. They are adopted without re-running old files: each file is probed in a transaction
# that always rolls back, the last file whose probe fails is the newest file the old bundle
# already applied, and every file up to it is recorded as mode='adopted'. Idempotent files right
# after it succeed whether or not they were applied, so each is adopted only while a rolled-back
# run proves it changes nothing: no system catalog row, no user row and no sequence. Own OIDs are
# ignored, so dropping and recreating an identical trigger or policy is no change. The first
# file with any effect, or whose effect cannot be measured, ends adoption; it and later files
# run for real. Re-running old files is wrong: an older CREATE OR REPLACE FUNCTION or GRANT
# would silently override the newer definition a later file had already applied. Once the
# ledger is populated, only unrecorded files run and any error fails closed.
#
# The runner is POSIX sh and needs only psql, awk, grep, sha256sum, and mktemp, so it runs in
# both the Debian pgvector image and the Alpine migrator image.
# shellcheck source=database-guard.sh
source "${BASH_SOURCE[0]%/*}/database-guard.sh"

fdai_ledger_migrator_script() {
  cat <<'FDAI_LEDGER_MIGRATOR_EOF'
#!/bin/sh
set -eu
SQL="${1:-/tmp/fdai-migrations.sql}"
[ -r "$SQL" ] || { echo "[fdai-pg-migrator] ERROR: migration bundle '$SQL' is not readable." >&2; exit 2; }
CONN=""
if [ -n "${FDAI_DATABASE_URL:-}" ] && [ -z "${PGHOST:-}" ]; then CONN="$FDAI_DATABASE_URL"; fi
export PGOPTIONS="${PGOPTIONS:-} -c client_min_messages=warning"
W="$(mktemp -d /tmp/fdai-mig-XXXXXX)"
trap 'rm -rf "$W"' EXIT
trap 'exit 143' INT TERM
q() { psql ${CONN:+"$CONN"} -X -q -v ON_ERROR_STOP=1 "$@"; }
NONTX='CONCURRENTLY|ADD VALUE|VACUUM'
# Split the bundle: $W/0.sql is the preamble, $W/<n>.sql is file n, $W/index lists "<n> <name>".
awk -v d="$W" 'BEGIN { n = 0; out = d "/0.sql"; printf "" > out }
  /^-- [A-Za-z0-9_.\/-]+\.sql$/ { n++; out = d "/" n ".sql"; printf "" > out; print n, substr($0, 4) >> (d "/index"); next }
  { print >> out }' "$SQL"
[ -s "$W/index" ] || { echo "[fdai-pg-migrator] ERROR: no '-- <file>.sql' headers found in '$SQL'." >&2; exit 2; }
# Heal prebuilt older migrator bundles (e.g. 0.5.12..0.5.20) where services/0104 altered
# document_connector_item before services/0107 created it, keeping 1..N numbering monotonic.
if awk '
  BEGIN { i104 = 0; i107 = 0 }
  $2 == "services/0104_branches__document-ingestion-api__versions__20260905_native_sharepoint_connector_state.sql" { i104 = NR }
  $2 == "services/0107_branches__document-ingestion-api__versions__20260905_sharepoint_delta_state.sql" { i107 = NR }
  END { exit !(i104 > 0 && i107 > i104) }
' "$W/index"; then
  mkdir -p "$W/ord"
  awk '
    BEGIN { i104 = 0; i107 = 0; tot = 0 }
    { tot++; num[tot] = $1; name[tot] = $2
      if ($2 == "services/0104_branches__document-ingestion-api__versions__20260905_native_sharepoint_connector_state.sql") i104 = tot
      if ($2 == "services/0107_branches__document-ingestion-api__versions__20260905_sharepoint_delta_state.sql") i107 = tot
    }
    END {
      k = 0
      for (i = 1; i <= tot; i++) {
        if (i == i107) continue
        if (i == i104) { k++; print k, num[i107], name[i107] }
        k++; print k, num[i], name[i]
      }
    }
  ' "$W/index" > "$W/remap"
  : > "$W/index"
  while read -r new_n old_n name; do
    mv "$W/$old_n.sql" "$W/ord/$new_n.sql"
    printf '%s %s\n' "$new_n" "$name" >> "$W/index"
  done < "$W/remap"
  mv "$W/ord/"*.sql "$W/"
  rmdir "$W/ord"
  rm -f "$W/remap"
  echo "[fdai-pg-migrator] NOTE: normalized legacy bundle order (services/0107 before services/0104)."
fi
FDAI_LEDGER_MIGRATOR_EOF
  fdai_database_guard_script
  cat <<'FDAI_LEDGER_MIGRATOR_EOF'
# Only one migrator works on a database. This connection holds the lock until this program ends, however it ends.
# A server that just restarts refuses connections for a moment, so a refused one is tried again.
mkfifo "$W/lock.in"
lock_connect() {
  q -tA -f - < "$W/lock.in" > "$W/lock.out" 2>&1 &
  exec 9> "$W/lock.in"
}
# Writing to a connection that ended would end this program without a reason.
lock_ask() { (trap '' PIPE; echo "SELECT 'fdai_lock ' || pg_try_advisory_lock(7310582640113);" >&9) 2>/dev/null; }
lock_connect
i=0
while ! grep -q '^fdai_lock true$' "$W/lock.out"; do
  if [ "$i" -ge "${FDAI_DB_LOCK_WAIT:-60}" ]; then
    if grep -q '^fdai_lock false$' "$W/lock.out"; then
      [ -z "$GUARD" ] || blocked running
      echo "[fdai-pg-migrator] ERROR: another migration of this database is still running. Wait until it ends and start again." >&2
    else
      tail -n 5 "$W/lock.out" >&2
      [ -z "$GUARD" ] || blocked unreachable
      echo "[fdai-pg-migrator] ERROR: the database did not accept a connection. Nothing was changed." >&2
    fi
    exit 5
  fi
  if [ $((i % 5)) -eq 0 ] || grep -q 'psql: error' "$W/lock.out"; then lock_ask || { exec 9>&-; lock_connect; lock_ask || true; }; fi
  i=$((i + 1))
  sleep 1
done
if [ -n "$GUARD" ]; then
  guard_database
  if [ "$GUARD" = update ]; then row_counts "$(q -tAc 'SELECT current_database();')" > "$W/records.before" 2>/dev/null || : > "$W/records.before"; fi
  if [ -n "$GUARD" ]; then report ok; fi
  if [ "$GUARD" = check ]; then exit 0; fi
fi
q -f "$W/0.sql"
# Pre-create FDAI NOLOGIN runtime roles idempotently so fresh clusters never skip
# conditional `IF EXISTS (SELECT 1 FROM pg_roles ...)` GRANT blocks in earlier files.
q -c "DO \$fdai_roles\$
DECLARE
  r text;
BEGIN
  FOREACH r IN ARRAY ARRAY[
    'fdai_ingestion_api',
    'fdai_ingestion_worker',
    'fdai_ingestion_cohost',
    'fdai_core',
    'fdai_operational_evidence_verifier',
    'fdai_operational_evidence_reader',
    'fdai_code_security_worker',
    'fdai_executor',
    'fdai_operator'
  ] LOOP
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = r) THEN
      BEGIN
        EXECUTE format('CREATE ROLE %I NOLOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOREPLICATION NOBYPASSRLS', r);
      EXCEPTION WHEN insufficient_privilege THEN
        RAISE WARNING 'insufficient_privilege creating role %', r;
      END;
    END IF;
  END LOOP;
END
\$fdai_roles\$;"
q -c "CREATE TABLE IF NOT EXISTS public.fdai_schema_migrations (name text PRIMARY KEY, sha256 text NOT NULL, mode text NOT NULL DEFAULT 'applied', applied_at timestamptz NOT NULL DEFAULT now());"
LEDGER_N="$(q -tAc "SELECT count(*) FROM public.fdai_schema_migrations;")"
PRE_TABLES="$(q -tAc "SELECT count(*) FROM information_schema.tables WHERE table_schema = 'public' AND table_name <> 'fdai_schema_migrations';")"
if [ "$LEDGER_N" = "0" ] && [ "$PRE_TABLES" != "0" ]; then
  echo "[fdai-pg-migrator] Existing schema without a migration ledger (${PRE_TABLES} public tables): probing which files are already applied."
  LAST=0
  while read -r n name; do
    grep -qiE "$NONTX" "$W/$n.sql" && continue
    if ! { cat "$W/$n.sql"; printf '\nDO $fdai$ BEGIN RAISE EXCEPTION %s; END $fdai$;\n' "'fdai_probe_rollback'"; } \
      | q --single-transaction -f - > "$W/probe.log" 2>&1 && ! grep -q 'fdai_probe_rollback' "$W/probe.log"; then
      LAST="$n"
    fi
  done < "$W/index"
  cat > "$W/fp.sql" <<'FDAI_FP_EOF'
CREATE FUNCTION pg_temp.fdai_fp() RETURNS text LANGUAGE plpgsql SET search_path = pg_catalog AS $fdai_fp$
DECLARE r record; h text; acc text := '';
BEGIN
  IF current_setting('track_counts') <> 'on' THEN RAISE EXCEPTION 'fdai_fp needs track_counts'; END IF;
  FOR r IN SELECT c.oid::regclass AS rel FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
    WHERE n.nspname = 'pg_catalog' AND has_table_privilege(c.oid, 'SELECT')
      AND ((c.relkind = 'r' AND c.relname NOT LIKE 'pg\_statistic%' AND c.relname NOT IN ('pg_database', 'pg_shdepend'))
        OR c.relname IN ('pg_roles', 'pg_sequences', 'pg_stats_ext'))
    ORDER BY c.relname
  LOOP
    EXECUTE format('SELECT md5(coalesce(string_agg(x, '''' ORDER BY x), '''')) FROM (SELECT md5((to_jsonb(t) - ''{oid,relpages,reltuples,relallvisible,relfrozenxid,relminmxid}''::text[])::text) AS x FROM %s t) s',
      CASE r.rel::text WHEN 'pg_depend' THEN '(SELECT pg_describe_object(classid, objid, objsubid) AS o, pg_describe_object(refclassid, refobjid, refobjsubid) AS r, deptype FROM pg_depend)' ELSE r.rel::text END) INTO h;
    acc := acc || h;
  END LOOP;
  SELECT coalesce(sum(n_tup_ins + n_tup_upd + n_tup_del), 0)::text INTO h FROM pg_stat_xact_all_tables
    WHERE schemaname NOT IN ('pg_catalog', 'pg_toast', 'information_schema');
  RETURN md5(acc || h);
END $fdai_fp$;
SELECT pg_temp.fdai_fp() AS fdai_before \gset
FDAI_FP_EOF
  while read -r n name; do
    [ "$n" -gt "$LAST" ] || continue
    grep -qiE "$NONTX" "$W/$n.sql" && break
    { cat "$W/fp.sql" "$W/$n.sql"; printf "\nSELECT 'fdai_probe_noop' WHERE pg_temp.fdai_fp() = :'fdai_before';\nROLLBACK;\n"; } \
      | q --single-transaction -tA -f - > "$W/probe.log" 2>/dev/null || break
    grep -qx 'fdai_probe_noop' "$W/probe.log" || break
    LAST="$n"
  done < "$W/index"
  awk -v last="$LAST" '$1 <= last { print $1, $2 }' "$W/index" | while read -r n name; do
    printf "INSERT INTO public.fdai_schema_migrations (name, sha256, mode) VALUES ('%s', '%s', 'adopted') ON CONFLICT (name) DO NOTHING;\n" "$name" "$(sha256sum "$W/$n.sql" | cut -d' ' -f1)"
  done > "$W/adopt.sql"
  q --single-transaction -f "$W/adopt.sql"
  echo "[fdai-pg-migrator] Adopted files 1..${LAST} of $(wc -l < "$W/index") as already applied; applying the rest."
fi
q -tAc "SELECT name FROM public.fdai_schema_migrations;" > "$W/applied"
SKIPPED=0
TODO="$(awk -v r="$W/applied" 'BEGIN { while ((getline l < r) > 0) seen[l] = 1 } !($2 in seen)' "$W/index" | wc -l | tr -d ' ')"
# An index that is built without blocking writers stays behind unusable when its build is interrupted, and
# IF NOT EXISTS then takes it for a finished one.
invalid_indexes() {
  grep -oiE 'CREATE (UNIQUE )?INDEX CONCURRENTLY (IF NOT EXISTS )?[a-z0-9_.]+' "$1" | awk '{ print $NF }' | sort -u | while read -r idx; do
    q -tAc "SELECT '$idx' FROM pg_index WHERE indexrelid = to_regclass('$idx') AND NOT indisvalid;"
  done
}
# A waiting change holds up every query behind it. So it gives up soon, lets them pass, and tries again.
apply_file() {
  if grep -qiE "$NONTX" "$f"; then
    invalid_indexes "$f" > "$W/invalid"
    while read -r idx; do q -c "DROP INDEX CONCURRENTLY IF EXISTS $idx;" || return 1; done < "$W/invalid"
    # An interrupted file starts again from its first statement, so what it already did must not stop it.
    { echo "SET lock_timeout = '120s';"
      sed -E 's/(CREATE (UNIQUE )?INDEX CONCURRENTLY )(IF NOT EXISTS )?/\1IF NOT EXISTS /Ig; s/(DROP INDEX CONCURRENTLY )(IF EXISTS )?/\1IF EXISTS /Ig' "$f"
    } > "$W/run.sql"
    q -v VERBOSITY=verbose -f "$W/run.sql" || return 1
    if [ -n "$(invalid_indexes "$f")" ]; then echo "ERROR: an index of this file is not usable"; return 1; fi
    q -c "$rec"
  else
    { echo "SET LOCAL lock_timeout = '10s';"; tx_body "$f"; printf '\n%s\n' "$rec"; } | q -v VERBOSITY=verbose --single-transaction -f -
  fi
}
while read -r n name; do
  f="$W/$n.sql"
  if grep -qxF "$name" "$W/applied"; then SKIPPED=$((SKIPPED + 1)); continue; fi
  sha="$(sha256sum "$f" | cut -d' ' -f1)"
  rec="INSERT INTO public.fdai_schema_migrations (name, sha256, mode) VALUES ('$name', '$sha', 'applied') ON CONFLICT (name) DO NOTHING;"
  [ -z "$GUARD" ] || echo "FDAI_DB_PROGRESS=$((APPLIED + 1))/$TODO $name"
  try=1
  while :; do
    rc=0
    apply_file > "$W/log" 2>&1 || rc=$?
    [ "$rc" -ne 0 ] || break
    [ "$(reason_for "$(sql_state "$W/log")")" = busy ] && [ "$try" -lt "${FDAI_DB_LOCK_TRIES:-20}" ] || break
    echo "[fdai-pg-migrator] '$name' waits for other work on its tables (try $try)."
    try=$((try + 1))
    sleep "${FDAI_DB_LOCK_PAUSE:-5}"
  done
  if [ "$rc" -ne 0 ]; then
    state="$(sql_state "$W/log")"
    report failed "$(reason_for "$state")" "$state" "$(error_field "$W/log" TABLE)" "$(error_field "$W/log" CONSTRAINT)" "$name"
    echo "[fdai-pg-migrator] ERROR: migration '$name' failed (exit=$rc):" >&2
    # DETAIL can hold stored values.
    grep -vE '^DETAIL:' "$W/log" | tail -n 20 >&2
    exit 3
  fi
  APPLIED=$((APPLIED + 1))
done < "$W/index"
# Verify every bundle file is recorded in the ledger and core runtime roles have schema USAGE.
INDEX_COUNT="$(wc -l < "$W/index" | tr -d ' ')"
RECORDED_COUNT="$(q -tAc "SELECT count(*) FROM public.fdai_schema_migrations;")"
if [ "${RECORDED_COUNT:-0}" -lt "${INDEX_COUNT:-1}" ]; then
  echo "[fdai-pg-migrator] ERROR: ledger count (${RECORDED_COUNT:-0}) is less than bundle files (${INDEX_COUNT:-0})." >&2
  exit 3
fi
q -c "DO \$fdai_grants\$
DECLARE
  r text;
BEGIN
  FOREACH r IN ARRAY ARRAY['fdai_core', 'fdai_operator', 'fdai_executor'] LOOP
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = r) THEN
      IF NOT has_schema_privilege(r, 'public', 'USAGE') THEN
        EXECUTE format('GRANT USAGE ON SCHEMA public TO %I', r);
      END IF;
    END IF;
  END LOOP;
END
\$fdai_grants\$;"
TABLE_COUNT="$(q -tAc "SELECT count(*) FROM information_schema.tables WHERE table_schema = 'public';")"
echo "[fdai-pg-migrator] applied=${APPLIED} already_recorded=${SKIPPED} public_tables=${TABLE_COUNT} ledger_total=${RECORDED_COUNT}"
# The page shows that the records are still there. A count that takes too long is left out.
if [ -s "$W/records.before" ] && row_counts "$(q -tAc 'SELECT current_database();')" > "$W/records.after" 2>/dev/null; then
  R_RECORDS="$(printf '{"before":%s,"after":%s}' "$(rows_json < "$W/records.before")" "$(rows_json < "$W/records.after")")"
fi
report updated
echo "$TABLE_COUNT" | grep -Eq '^[1-9][0-9]*$'
FDAI_LEDGER_MIGRATOR_EOF
}

# Prints a /bin/sh -c command that materializes the ledger migrator and runs it against $1
# (default /tmp/fdai-migrations.sql). FDAI_DB_GUARD turns on the check of database-guard.sh. Use it to override the entrypoint of prebuilt migrator
# images whose baked fdai-run-migrations.sh still replays the whole bundle.
fdai_ledger_migrator_cmd() {
  local sql="${1:-/tmp/fdai-migrations.sql}" b64
  b64="$(fdai_ledger_migrator_script | base64 | tr -d '\n')"
  printf '_fdai_m="$(mktemp /tmp/fdai-ledger-migrate-XXXXXX)"; printf %%s %s | base64 -d > "$_fdai_m"; exec /bin/sh "$_fdai_m" %s' "$b64" "$sql"
}

# ---------------------------------------------------------------------------
# TLS of the self-hosted PostgreSQL (runs next to the apps in Container Apps or AKS)
# ---------------------------------------------------------------------------
# Each installation has its own CA. One PEM text (the "bundle") holds the server key, the server certificate,
# and the CA certificate; the CA key is never kept. Only the server reads the bundle. Clients get the CA
# certificate, which is public, as a file. A new bundle is safe at any time as long as the clients get its CA.
FDAI_PG_CA_DIR=/etc/fdai/pg-ca
FDAI_PG_CA_NAME=fdai-postgres-ca

# fdai_pg_tls_dsn <user> <password> <host> <database>
fdai_pg_tls_dsn() {
  printf 'postgresql://%s:%s@%s:5432/%s?sslmode=verify-full&sslrootcert=%s/ca.crt' "$1" "$2" "$3" "$4" "$FDAI_PG_CA_DIR"
}

# fdai_pg_tls_generate <host> : prints a new bundle. The body runs in a subshell, so its trap stays local.
fdai_pg_tls_generate() (
  set -e
  umask 077
  d="$(mktemp -d "${TMPDIR:-/tmp}/.fdai-pg-tls-XXXXXX")"
  trap 'rm -rf "$d"' EXIT
  cat > "$d/openssl.cnf" <<EOF
[req]
distinguished_name = dn
prompt = no
[dn]
CN = FDAI PostgreSQL
[ca]
basicConstraints = critical,CA:TRUE,pathlen:0
keyUsage = critical,keyCertSign,cRLSign
subjectKeyIdentifier = hash
[server]
basicConstraints = critical,CA:FALSE
keyUsage = critical,digitalSignature
extendedKeyUsage = serverAuth
subjectAltName = DNS:$1
EOF
  for name in ca server; do
    openssl genpkey -algorithm EC -pkeyopt ec_paramgen_curve:P-256 -out "$d/$name.key" 2>/dev/null
  done
  openssl req -new -x509 -sha256 -days 3650 -config "$d/openssl.cnf" -extensions ca \
    -subj "/CN=FDAI PostgreSQL CA" -set_serial "0x01$(openssl rand -hex 15)" -key "$d/ca.key" -out "$d/ca.crt"
  openssl req -new -sha256 -config "$d/openssl.cnf" -subj "/CN=FDAI PostgreSQL server" -key "$d/server.key" -out "$d/server.csr"
  openssl x509 -req -sha256 -days 3649 -in "$d/server.csr" -CA "$d/ca.crt" -CAkey "$d/ca.key" \
    -set_serial "0x01$(openssl rand -hex 15)" -extfile "$d/openssl.cnf" -extensions server -out "$d/server.crt" 2>/dev/null
  cat "$d/server.key" "$d/server.crt" "$d/ca.crt"
)

# fdai_pg_tls_ca <bundle> : prints the CA certificate (the last certificate of the bundle)
fdai_pg_tls_ca() {
  awk '/-----BEGIN CERTIFICATE-----/ { pem = ""; on = 1 } on { pem = pem $0 "\n" } /-----END CERTIFICATE-----/ { on = 0 }
    END { printf "%s", pem }' <<<"$1"
}

# fdai_pg_tls_usable <bundle> <host> : the key, both certificates, and the host belong together, and the
# certificates are valid for at least 90 more days.
fdai_pg_tls_usable() (
  [[ "$(grep -c -- '-----BEGIN CERTIFICATE-----' <<<"$1")" -eq 2 ]] || exit 1
  umask 077
  d="$(mktemp -d "${TMPDIR:-/tmp}/.fdai-pg-tls-XXXXXX")" || exit 1
  trap 'rm -rf "$d"' EXIT
  fdai_pg_tls_ca "$1" > "$d/ca.crt"
  printf '%s\n' "$1" > "$d/server.pem"
  openssl verify -CAfile "$d/ca.crt" "$d/server.pem" >/dev/null 2>&1 \
    && openssl x509 -in "$d/server.pem" -noout -checkend 7776000 >/dev/null 2>&1 \
    && openssl x509 -in "$d/ca.crt" -noout -checkend 7776000 >/dev/null 2>&1 \
    && [[ "$(openssl x509 -in "$d/server.pem" -noout -text | grep -o 'DNS:[^, ]*')" == "DNS:$2" ]] \
    && [[ "$(openssl x509 -in "$d/server.pem" -noout -pubkey)" == "$(openssl pkey -in "$d/server.pem" -pubout 2>/dev/null)" ]]
)

# Prints the shell code that a database container runs before PostgreSQL starts. PostgreSQL reads the key
# only from a file that it owns, so the code moves the bundle out of the environment into one and sets
# pg_tls_file to its path. The first command removes the file of an earlier start of the same container.
fdai_pg_tls_server_setup() {
  printf '%s' 'rm -rf /tmp/fdai-pg-tls.*; pg_tls_dir="$(mktemp -d /tmp/fdai-pg-tls.XXXXXX)" && pg_tls_file="$pg_tls_dir/server.pem" && (umask 077 && printf "%s\n" "$FDAI_PG_SERVER_TLS" > "$pg_tls_file") && { [ "$(id -u)" != 0 ] || chown -R postgres "$pg_tls_dir"; } || exit 1; unset FDAI_PG_SERVER_TLS; '
}

# fdai_pg_tls_aca_mount <CA certificate> < Container App or job JSON
# Gives the first container the CA file. An empty argument (managed database) leaves the JSON unchanged.
# The digest variable makes a new revision when the CA changes.
fdai_pg_tls_aca_mount() {
  [[ -n "$1" ]] || { cat; return; }
  jq -c --arg ca "$1" --arg sha "$(fdai_sha256 <<<"$1")" --arg name "$FDAI_PG_CA_NAME" --arg dir "$FDAI_PG_CA_DIR" '
    .properties.configuration.secrets = ((.properties.configuration.secrets // [] | map(select(.name != $name))) + [{name:$name, value:$ca}])
    | .properties.template.volumes = ((.properties.template.volumes // [] | map(select(.name != $name)))
        + [{name:$name, storageType:"Secret", secrets:[{secretRef:$name, path:"ca.crt"}]}])
    | .properties.template.containers[0] |= (
        .volumeMounts = ((.volumeMounts // [] | map(select(.volumeName != $name))) + [{volumeName:$name, mountPath:$dir}])
        | .env = ((.env // [] | map(select(.name != "FDAI_PG_CA_SHA256"))) + [{name:"FDAI_PG_CA_SHA256", value:$sha}]))'
}

# fdai_pg_tls_aca_has_ca <CA certificate> <Container App or job JSON>
fdai_pg_tls_aca_has_ca() {
  [[ -n "$1" ]] || return 0
  jq -e --arg sha "$(fdai_sha256 <<<"$1")" \
    '.properties.template.containers[0].env // [] | any(.name == "FDAI_PG_CA_SHA256" and .value == $sha)' <<<"$2" >/dev/null 2>&1
}

# fdai_pg_tls_aks_apply_ca <namespace> <CA certificate>
fdai_pg_tls_aks_apply_ca() {
  jq -cn --arg ca "$2" --arg name "$FDAI_PG_CA_NAME" '{apiVersion:"v1", kind:"ConfigMap",
    metadata:{name:$name, labels:{"app.kubernetes.io/part-of":"fdai"}}, data:{"ca.crt":$ca}}' \
    | kubectl -n "$1" apply -f - >/dev/null
}

# fdai_pg_tls_aks_ca <namespace> : prints the CA certificate; empty for a managed database, rc 1 when unreadable
fdai_pg_tls_aks_ca() {
  local json
  json="$(kubectl -n "$1" get configmap "$FDAI_PG_CA_NAME" --ignore-not-found -o json </dev/null)" || return 1
  [[ -z "$json" ]] || jq -r '.data["ca.crt"] // empty' <<<"$json"
}

# fdai_pg_tls_aks_mount <CA certificate> < Deployment, Job, or CronJob JSON
fdai_pg_tls_aks_mount() {
  [[ -n "$1" ]] || { cat; return; }
  jq -c --arg sha "$(fdai_sha256 <<<"$1")" --arg name "$FDAI_PG_CA_NAME" --arg dir "$FDAI_PG_CA_DIR" '
    def mount:
      .metadata.annotations["fdai.io/pg-ca-sha256"] = $sha
      | .spec.volumes = ((.spec.volumes // [] | map(select(.name != $name))) + [{name:$name, configMap:{name:$name}}])
      | .spec.containers[0].volumeMounts = ((.spec.containers[0].volumeMounts // [] | map(select(.name != $name)))
          + [{name:$name, mountPath:$dir, readOnly:true}]);
    if .kind == "CronJob" then .spec.jobTemplate.spec.template |= mount else .spec.template |= mount end'
}

# Clients of the self-hosted database carry this mark once they were started after the TLS database URL was
# stored. A client without it may still hold the URL of an earlier version, which connects without TLS.
FDAI_PG_CLIENT_MARK=FDAI_PG_CLIENT_TLS

# fdai_pg_tls_aca_mark_client < Container App or job JSON
fdai_pg_tls_aca_mark_client() {
  jq -c --arg name "$FDAI_PG_CLIENT_MARK" '.properties.template.containers[0].env |= ((. // [] | map(select(.name != $name))) + [{name:$name, value:"verify-full"}])'
}

# fdai_pg_tls_aca_client_marked <Container App or job JSON>
fdai_pg_tls_aca_client_marked() {
  jq -e --arg name "$FDAI_PG_CLIENT_MARK" '.properties.template.containers[0].env // [] | any(.name == $name and .value == "verify-full")' <<<"$1" >/dev/null 2>&1
}

# Prints the shell script that makes the self-hosted PostgreSQL refuse connections without TLS.
# It runs next to psql and connects as the database administrator through the PG* variables: over TLS from
# Container Apps, over the local socket inside the AKS pod. FDAI_PG_CHECK_HOST is the address for the last test.
#
# The rule is a change of pg_hba.conf in the data directory plus a reload, so nothing restarts and a later
# restart keeps it. The script changes nothing while a client is connected without TLS. The last line is
#   FDAI_PG_TLS=required          exit 0:  connections without TLS are refused
#   FDAI_PG_TLS=waiting <clients> exit 10: clients without TLS are connected; run the installer again later
# and any other end is an error with the earlier rules in place.
fdai_pg_tls_require_script() {
  cat <<'FDAI_PG_REQUIRE_EOF'
set -eu
W="$(mktemp -d /tmp/fdai-pg-require-tls.XXXXXX)"
trap 'rm -rf "$W"' EXIT
cat > "$W/require.sql" <<'SQL'
\set QUIET on
\set ON_ERROR_STOP on
\pset tuples_only on
\pset format unaligned
SET log_statement = 'none';
CREATE FUNCTION pg_temp.open_rules() RETURNS bigint LANGUAGE sql AS $f$
  SELECT count(*) FROM pg_hba_file_rules WHERE type IN ('host', 'hostnossl') AND error IS NULL
    AND auth_method <> 'reject' AND coalesce(address, '') NOT IN ('127.0.0.1', '::1')
$f$;
CREATE FUNCTION pg_temp.is_usable() RETURNS boolean LANGUAGE sql AS $f$
  SELECT count(*) FILTER (WHERE error IS NOT NULL) = 0
    AND count(*) FILTER (WHERE type = 'hostssl' AND 'all' = ANY (database)) > 0 FROM pg_hba_file_rules
$f$;
SELECT coalesce(string_agg(DISTINCT format('%s(%s)', coalesce(nullif(a.application_name, ''), 'unnamed'), a.usename), ','), '') AS plain
  FROM pg_stat_ssl s JOIN pg_stat_activity a USING (pid)
 WHERE NOT s.ssl AND a.client_addr IS NOT NULL AND NOT a.client_addr <<= '127.0.0.0/8' AND a.client_addr <> '::1' \gset
SELECT pg_temp.open_rules() = 0 AND pg_temp.is_usable() AS done, :'plain' <> '' AS waiting \gset
\if :done
  \echo STATE=required
\elif :waiting
  \echo STATE=waiting :plain
\else
  SELECT quote_literal(current_setting('hba_file')) AS f \gset
  SELECT 'cat >/dev/null; f=' || :'f' || '; umask 077; cp -p "$f" "$f.before-tls" && awk ''
      ($1 == "host" || $1 == "hostnossl") && $4 !~ /^(127\.0\.0\.1(\/32)?|::1(\/128)?)$/ { if ($1 == "hostnossl") next; sub(/host/, "hostssl") }
      { print }'' "$f" > "$f.new" && mv "$f.new" "$f"' AS change,
    'cat >/dev/null; f=' || :'f' || '; mv "$f.before-tls" "$f"' AS undo \gset
  COPY (SELECT 1) TO PROGRAM :'change';
  SELECT pg_temp.open_rules() = 0 AND pg_temp.is_usable() AS good \gset
  \if :good
    SELECT pg_reload_conf() AS reloaded \gset
    \echo STATE=changed
  \else
    COPY (SELECT 1) TO PROGRAM :'undo';
    \echo STATE=unusable
  \endif
\endif
SQL
# Pooled connections of clients that were just replaced close within about a minute.
tries="${FDAI_PG_WAIT_TRIES:-12}"
while :; do
  psql -X -f "$W/require.sql" > "$W/out" || { cat "$W/out" >&2; exit 1; }
  state="$(sed -n 's/^STATE=//p' "$W/out")"
  tries=$((tries - 1))
  case "$state" in waiting*) [ "$tries" -gt 0 ] || break; sleep 10 ;; *) break ;; esac
done
case "$state" in
  waiting*) echo "FDAI_PG_TLS=$state"; exit 10 ;;
  required|changed) ;;
  *) echo "ERROR: the connection rules of the database could not be changed (${state:-no answer}); the earlier rules stay." >&2; exit 1 ;;
esac
# Prove it with new connections: one without TLS must be refused for that reason, one with TLS must work.
refused=0
for _ in 1 2 3 4 5 6 7 8 9 10; do
  if PGHOST="$FDAI_PG_CHECK_HOST" PGSSLMODE=disable PGCONNECT_TIMEOUT=5 psql -X -w -tAc 'SELECT 1' >"$W/plain" 2>&1; then
    sleep 1
  elif grep -q 'no pg_hba.conf entry .*no encryption' "$W/plain"; then
    refused=1; break
  else
    sleep 1
  fi
done
if [ "$refused" != 1 ]; then
  echo "ERROR: the database did not refuse a connection without TLS: $(head -n 1 "$W/plain")" >&2
  exit 1
fi
if ! PGHOST="$FDAI_PG_CHECK_HOST" PGSSLMODE="${PGSSLMODE:-require}" PGCONNECT_TIMEOUT=10 psql -X -w -tAc 'SELECT 1' >"$W/tls" 2>&1; then
  echo "ERROR: the database refused a connection with TLS: $(head -n 1 "$W/tls")" >&2
  exit 1
fi
echo "FDAI_PG_TLS=required"
FDAI_PG_REQUIRE_EOF
}

# fdai_check_image_signatures <log tag> <release> <registry> <repository@sha256:digest>...
# Checks who signed the images before one is copied or started, and sets FDAI_IMAGE_SIGNATURES to
# {image digest: signature digest}. Returns 1 when a release that FDAI signs has an image without a valid
# signature. Releases before 0.6.94 have no image signatures.
FDAI_IMAGE_SIGNATURES='{}'
fdai_check_image_signatures() {
  local tag="$1" release="$2" registry="$3" helper="${FDAI_ENROLLMENT_HELPER:-fdai-hub}" result allowed=0 errors reason
  shift 3
  FDAI_IMAGE_SIGNATURES='{}'
  [[ $# -gt 0 ]] || return 0
  [[ "${FDAI_ALLOW_UNSIGNED_IMAGES:-0}" != "1" ]] || allowed=1
  if ! command -v "$helper" >/dev/null 2>&1; then
    echo "[${tag}] WARNING: the image signatures were not checked, because '${helper}' was not found." >&2
    return 0
  fi
  errors="$(mktemp)"
  if [[ "$("$helper" --help 2>/dev/null </dev/null || true)" != *verify-image-signatures* ]]; then
    echo "ERROR: '${helper}' is too old to check the image signatures. Update fdai-hub, and start again." >&2
  # The helper reads the signatures through the Release Hub when this computer can't reach the registry.
  elif result="$(FDAI_RELEASE_HUB_URL="${RELEASE_HUB_URL:-${HUB_URL:-${FDAI_RELEASE_HUB_URL:-}}}" \
    "$helper" verify-image-signatures "$release" "$registry" "$@" 2>"$errors" </dev/null)" &&
    jq -e '.signatures | type == "object"' >/dev/null 2>&1 <<<"$result"; then
    FDAI_IMAGE_SIGNATURES="$(jq -c '.signatures' <<<"$result")"
    if [[ "$(jq -r '.status' <<<"$result")" == "verified" ]]; then
      echo "[${tag}] Checked the signatures of $# images of release ${release}."
    else
      echo "[${tag}] Release ${release} is older than the first release with signed images, so there is no image signature to check."
    fi
    rm -f "$errors"
    return 0
  elif reason="$(tr '\n' ' ' <"$errors")" && [[ "$reason" == "Could not read the signature"* ]]; then
    # The release names the digest of each image, so Azure copies exactly these images. A signature that was
    # read and is missing or wrong still stops: the helper reports it first.
    echo "[${tag}] WARNING: continuing without checked image signatures, because they could not be read. ${reason}" >&2
    rm -f "$errors"
    return 0
  else
    echo "ERROR: the image signatures of release '${release}' were not accepted. Nothing was copied. ${reason}" >&2
  fi
  rm -f "$errors"
  if [[ "$allowed" -eq 1 ]]; then
    echo "[${tag}] WARNING: continuing without checked image signatures (FDAI_ALLOW_UNSIGNED_IMAGES=1)." >&2
    return 0
  fi
  echo "To accept the images without this check, set FDAI_ALLOW_UNSIGNED_IMAGES=1." >&2
  return 1
}

# fdai_copy_image_signatures <log tag> <target registry name> <source registry> <repository@sha256:digest>...
# Copies the checked signatures next to the copied images, because `az acr import` leaves them behind. A
# signature gets no tag: a tag would look like another version of the image. A failed copy doesn't stop the
# installation, because the images were already checked.
fdai_copy_image_signatures() {
  local tag="$1" target="$2" source="$3" image repo signature pid failed=0 copied=0
  local -a pids=()
  shift 3
  for image in "$@"; do
    repo="${image%%@*}"
    signature="$(jq -r --arg image "${image#*@}" '.[$image] // empty' <<<"$FDAI_IMAGE_SIGNATURES")"
    [[ "$signature" =~ ^sha256:[0-9a-f]{64}$ ]] || continue
    az acr import -n "$target" --source "${source}/${repo}@${signature}" --repository "$repo" --force -o none \
      </dev/null >/dev/null 2>&1 &
    pids+=("$!")
  done
  [[ "${#pids[@]}" -gt 0 ]] || return 0
  for pid in "${pids[@]}"; do
    if wait "$pid"; then copied=$((copied + 1)); else failed=$((failed + 1)); fi
  done
  echo "[${tag}] Copied ${copied} image signatures to ${target}."
  if [[ "$failed" -gt 0 ]]; then
    echo "[${tag}] WARNING: ${failed} image signatures were not copied to ${target}. The images were checked before, but a scan of ${target} reports them as unsigned." >&2
  fi
}

# The database image of an installation with its own PostgreSQL. deploy_rs/k8s-postgres-statefulset.yaml, the
# release workflow and CI use the same image.
FDAI_PGVECTOR_PINNED_IMAGE="pgvector/pgvector:pg16@sha256:e838cd233b5941791bc946b55c6bfc7daa2eaab344941e33345e734908a940d5"

# fdai_copy_database_image_signature <log tag> <release> <target registry name> <source registry>
# Copies FDAI's signature of the database image next to that image. Its digest is pinned above, so a missing
# signature doesn't stop anything. It only means that a scan reports the image as unsigned.
fdai_copy_database_image_signature() {
  local tag="$1" release="$2" target="$3" source="$4" helper="${FDAI_ENROLLMENT_HELPER:-fdai-hub}" result
  local image="fdai-pgvector@${FDAI_PGVECTOR_PINNED_IMAGE##*@}" FDAI_IMAGE_SIGNATURES='{}'
  if [[ "$("$helper" --help 2>/dev/null </dev/null || true)" == *verify-image-signatures* ]] &&
    result="$(FDAI_RELEASE_HUB_URL="${RELEASE_HUB_URL:-${HUB_URL:-${FDAI_RELEASE_HUB_URL:-}}}" \
      "$helper" verify-image-signatures "$release" "$source" "$image" 2>/dev/null </dev/null)"; then
    FDAI_IMAGE_SIGNATURES="$(jq -c '.signatures // {}' <<<"$result" 2>/dev/null || echo '{}')"
  fi
  if [[ "$(jq -r 'length' <<<"$FDAI_IMAGE_SIGNATURES")" == "0" ]]; then
    echo "[${tag}] NOTE: no signature of the database image was copied, so a scan of ${target} reports it as unsigned."
    return 0
  fi
  fdai_copy_image_signatures "$tag" "$target" "$source" "$image"
}

# ---------------------------------------------------------------------------
# Installation report: tells the Release Hub which environment runs which version
# ---------------------------------------------------------------------------
# The callers print what is sent before anything changes. `--installation-report off` sends nothing, and a tag on
# the resource group remembers the choice for later updates. A report that fails never stops an installation.
FDAI_INSTALLATION_REPORT_TAG="fdai-installation-report"
_FDAI_INSTALLATION_REPORT_EXPLICIT="" # the option of this run: on, off, or empty
_FDAI_INSTALLATION_REPORT_SEND=0

# fdai_installation_report_option <on|off>
fdai_installation_report_option() {
  case "${1:-}" in
    on|off) _FDAI_INSTALLATION_REPORT_EXPLICIT="$1" ;;
    *) echo "ERROR: --installation-report must be on or off (got '${1:-}')." >&2; return 2 ;;
  esac
}

# fdai_installation_report_notice <hub-url>: the text for a plan. Without a Release Hub nothing is sent.
fdai_installation_report_notice() {
  [[ "${1:-}" == https://* ]] || { echo "not sent (no Release Hub)"; return 0; }
  if [[ "$_FDAI_INSTALLATION_REPORT_EXPLICIT" == "off" ]]; then
    echo "off (nothing is sent to ${1})"
  else
    echo "at the end, the subscription ID, version, region, install or update, and a hash that tells installations apart are sent to ${1}; an update also sends the status code of the installation with its request for the release list (turn off with --installation-report off)"
  fi
}

# fdai_installation_report_resolve <log-prefix> <hub-url> <resource-group>: reads the remembered choice.
# Call it before the user confirms the run.
fdai_installation_report_resolve() {
  local log="$1" hub="$2" rg="$3" remembered="" rc=0
  _FDAI_INSTALLATION_REPORT_SEND=0
  [[ "$hub" == https://* ]] || return 0
  if [[ -z "$_FDAI_INSTALLATION_REPORT_EXPLICIT" ]]; then
    remembered="$(az_read group show -n "$rg" --query "tags.\"${FDAI_INSTALLATION_REPORT_TAG}\"" -o tsv)" || rc=$?
    if [[ "$rc" -ne 0 && "$rc" -ne 3 ]]; then
      echo "[${log}] Installation report: not sent, because the choice stored on resource group '${rg}' could not be read."
      return 0
    elif [[ "$remembered" == "off" ]]; then
      echo "[${log}] Installation report: off (chosen earlier for resource group '${rg}'; turn on with --installation-report on)."
      return 0
    fi
  fi
  [[ "$_FDAI_INSTALLATION_REPORT_EXPLICIT" == "off" ]] || _FDAI_INSTALLATION_REPORT_SEND=1
  echo "[${log}] Installation report: $(fdai_installation_report_notice "$hub")."
}

# fdai_installation_report_remember <log-prefix> <subscription> <resource-group>: stores a choice made in this run.
fdai_installation_report_remember() {
  [[ -n "$_FDAI_INSTALLATION_REPORT_EXPLICIT" ]] || return 0
  az tag update --resource-id "/subscriptions/${2}/resourceGroups/${3}" --operation Merge \
    --tags "${FDAI_INSTALLATION_REPORT_TAG}=${_FDAI_INSTALLATION_REPORT_EXPLICIT}" -o none </dev/null >/dev/null 2>&1 ||
    echo "[${1}] WARNING: the choice '--installation-report ${_FDAI_INSTALLATION_REPORT_EXPLICIT}' could not be stored on resource group '${3}'. Give the option again at the next update." >&2
}

# fdai_installation_report_key <subscription> <resource-group>: tells installations apart without naming them.
fdai_installation_report_key() { printf 'fdai-installation-report-v1:%s:%s' "${1,,}" "${2,,}" | fdai_sha256; }

# ---------------------------------------------------------------------------
# Status code: the health that the installation states, sent with the request for the release list
# ---------------------------------------------------------------------------
# The Console writes FDAI_STATUS_CODE=<code> to its log. It is read through Azure, so it also works where the
# Console itself cannot be opened from here. The choice of the installation report covers it. A code that cannot
# be read is sent as UNREAD, or as STOPPED when the Console does not run, and neither the list nor the update
# waits long for it. After an update the same request carries the code of the new version.
FDAI_INSTALLATION_STATUS_QUERY="" # address part for the release list, without the question mark
_FDAI_INSTALLATION_STATUS_FILE=""
_FDAI_INSTALLATION_STATUS_PID=""
_FDAI_INSTALLATION_STATUS_WAIT="${FDAI_INSTALLATION_STATUS_WAIT_SECONDS:-10}"
_FDAI_INSTALLATION_STATUS_CODE="" # what the last request carried

# _fdai_status_code_in: the last status code in the log lines on stdin.
_fdai_status_code_in() { grep -oE 'FDAI_STATUS_CODE=H1-[0-9A-Z.+-]{5,110}' | tail -n 1 | cut -d= -f2; }

# _fdai_read_status_code <subscription> <resource-group> <aca|aks> <console> <Container Apps environment ID> <namespace> [UTC time]
# With a time, the workspace gives only what was written later. The log stream and AKS show the running version anyway.
_fdai_read_status_code() {
  local sub="$1" rg="$2" runtime="$3" console="$4" environment="$5" namespace="$6" customer="" workspace query code="" from="ago(2h)"
  [[ "$console" =~ ^[A-Za-z0-9-]+$ ]] || return 0
  [[ ! "${7:-}" =~ ^[0-9T:-]+Z$ ]] || from="datetime(${7})"
  if [[ "$runtime" == "aks" ]]; then
    timeout 9 kubectl -n "$namespace" logs "deployment/${console}" --since=2h --tail=20000 2>/dev/null | _fdai_status_code_in || true
    return 0
  fi
  # Azure Resource Manager answers this, so a firewall that allows the update allows it too.
  [[ -z "$environment" ]] || customer="$(timeout 6 az containerapp env show --ids "$environment" \
    --query properties.appLogsConfiguration.logAnalyticsConfiguration.customerId -o tsv 2>/dev/null)" || customer=""
  if [[ "$customer" =~ ^[0-9a-fA-F-]{36}$ ]]; then
    workspace="$(timeout 6 az monitor log-analytics workspace list --subscription "$sub" --query "[?customerId=='${customer}'].id | [0]" -o tsv 2>/dev/null)" || workspace=""
    if [[ "$workspace" == /subscriptions/* ]]; then
      query="ContainerAppConsoleLogs_CL | where TimeGenerated > ${from} and ContainerAppName_s == '${console}' and Log_s has 'FDAI_STATUS_CODE' | top 1 by TimeGenerated | project Log_s"
      code="$(timeout 6 az rest --method post --url "https://management.azure.com${workspace}/query?api-version=2017-10-01" \
        --body "$(jq -cn --arg query "$query" '{query: $query}')" -o json 2>/dev/null | _fdai_status_code_in)" || code=""
    fi
  fi
  [[ -n "$code" ]] || code="$(timeout 8 az containerapp logs show --subscription "$sub" -g "$rg" -n "$console" --type console --tail 300 --format text 2>/dev/null | _fdai_status_code_in)" || code=""
  [[ -z "$code" ]] || printf '%s\n' "$code"
}

# fdai_installation_status_start <same arguments>: reads the code beside the other work. Nothing without the choice.
fdai_installation_status_start() {
  [[ "$_FDAI_INSTALLATION_REPORT_SEND" -eq 1 ]] || return 0
  _FDAI_INSTALLATION_STATUS_FILE="$(mktemp "${TMPDIR:-/tmp}/.fdai-status-XXXXXX")" || return 0
  _fdai_read_status_code "$@" > "$_FDAI_INSTALLATION_STATUS_FILE" 2>/dev/null </dev/null &
  _FDAI_INSTALLATION_STATUS_PID=$!
}

# fdai_installation_status_query <log-prefix> <hub-url> <subscription> <resource-group> [stopped]: sets the address
# part and says what leaves the environment.
fdai_installation_status_query() {
  local log="$1" hub="${2%/}" key code="" deadline why="could not be read from the installation"
  FDAI_INSTALLATION_STATUS_QUERY=""
  [[ "$_FDAI_INSTALLATION_REPORT_SEND" -eq 1 ]] || return 0
  key="$(fdai_installation_report_key "$3" "$4")" || return 0
  if [[ -n "$_FDAI_INSTALLATION_STATUS_PID" ]]; then
    deadline=$((SECONDS + _FDAI_INSTALLATION_STATUS_WAIT))
    while kill -0 "$_FDAI_INSTALLATION_STATUS_PID" 2>/dev/null && [[ "$SECONDS" -lt "$deadline" ]]; do sleep 0.2; done
    kill "$_FDAI_INSTALLATION_STATUS_PID" 2>/dev/null || true
    wait "$_FDAI_INSTALLATION_STATUS_PID" 2>/dev/null || true
    code="$(cat "$_FDAI_INSTALLATION_STATUS_FILE" 2>/dev/null)" || code=""
    rm -f "$_FDAI_INSTALLATION_STATUS_FILE"
    _FDAI_INSTALLATION_STATUS_PID=""
  fi
  if [[ ! "$code" =~ ^H1-[0-9A-Z.+-]{5,110}$ ]]; then
    code="UNREAD"
    [[ "${5:-}" != "stopped" ]] || { code="STOPPED"; why="could not be read, because the Console is stopped"; }
  fi
  _FDAI_INSTALLATION_STATUS_CODE="$code"
  FDAI_INSTALLATION_STATUS_QUERY="installation=${key}&status=${code//+/%2B}"
  if [[ "$code" != H1-* ]]; then
    echo "[${log}] Status code: ${why}, so ${code} is sent to ${hub} with the request for the release list. The update is not affected."
  else
    echo "[${log}] Status code: ${code} is sent to ${hub} with the request for the release list, together with the hash that tells installations apart (turn off with --installation-report off)."
  fi
}

# _fdai_installation_status_send <hub-url> <subscription> <resource-group> <code>: asks for the release list once
# more, only so that its address carries the code.
_fdai_installation_status_send() {
  local key
  key="$(fdai_installation_report_key "$2" "$3")" || return 0
  curl --proto '=https' --tlsv1.2 -fsS -m 20 -o /dev/null \
    "${1%/}/v1/catalog/export?installation=${key}&status=${4//+/%2B}" >/dev/null 2>&1 || true
}

# fdai_installation_status_again <log-prefix> <hub-url> <arguments of _fdai_read_status_code>: reads the code once more
# before anything is replaced, when the Console was stopped and runs again.
fdai_installation_status_again() {
  local log="$1" hub="${2%/}" code; shift 2
  [[ "$_FDAI_INSTALLATION_REPORT_SEND" -eq 1 && "$_FDAI_INSTALLATION_STATUS_CODE" == "STOPPED" ]] || return 0
  code="$(_fdai_read_status_code "$@" 2>/dev/null </dev/null)" || code=""
  [[ "$code" =~ ^H1-[0-9A-Z.+-]{5,110}$ ]] || return 0
  _FDAI_INSTALLATION_STATUS_CODE="$code"
  _fdai_installation_status_send "$hub" "$1" "$2" "$code"
  echo "[${log}] Status code: the Console runs again, and ${code} was sent to ${hub} with a request for the release list."
}

# fdai_installation_status_after <log-prefix> <hub-url> <arguments of _fdai_read_status_code>: sends the code of the
# version that runs now. The Console writes its first code two minutes after its start, so this waits beside the
# finished run and holds nothing up.
fdai_installation_status_after() {
  local log="$1" hub="${2%/}"; shift 2
  [[ "$_FDAI_INSTALLATION_REPORT_SEND" -eq 1 && "$4" =~ ^[A-Za-z0-9-]+$ && "${FDAI_INSTALLATION_STATUS_AFTER_SECONDS:-900}" -gt 0 ]] || return 0
  echo "[${log}] Status code: within ${FDAI_INSTALLATION_STATUS_AFTER_SECONDS:-900} seconds the code of the running version is sent to ${hub} with a request for the release list. This run does not wait for it."
  (
    trap - EXIT INT TERM
    trap '' HUP
    deadline=$((SECONDS + ${FDAI_INSTALLATION_STATUS_AFTER_SECONDS:-900}))
    code=""
    while :; do
      code="$(_fdai_read_status_code "$@")" || code=""
      [[ ! "$code" =~ ^H1-[0-9A-Z.+-]{5,110}$ && "$SECONDS" -lt "$deadline" ]] || break
      sleep "${FDAI_INSTALLATION_STATUS_AFTER_INTERVAL:-20}"
    done
    [[ "$code" =~ ^H1-[0-9A-Z.+-]{5,110}$ ]] || code="UNREAD"
    _fdai_installation_status_send "$hub" "$1" "$2" "$code"
  ) </dev/null >/dev/null 2>&1 &
  disown "$!" 2>/dev/null || true
}

# fdai_installation_report_send <log-prefix> <hub-url> <subscription> <resource-group> <region> <version> <install|update>
fdai_installation_report_send() {
  local log="$1" hub="${2%/}" sub="${3,,}" rg="${4,,}" region="${5,,}" version="${6#v}" operation="$7" key body code
  [[ "$_FDAI_INSTALLATION_REPORT_SEND" -eq 1 && "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+ ]] || return 0
  key="$(fdai_installation_report_key "$sub" "$rg")" || return 0
  body="$(jq -cn --arg key "$key" --arg sub "$sub" --arg version "$version" --arg region "${region// /}" --arg operation "$operation" \
    '{installation_key:$key, subscription_id:$sub, release_version:$version, region:$region, operation:$operation}')" || return 0
  code="$(curl --proto '=https' --tlsv1.2 -sS -m 10 --retry 1 -o /dev/null -w '%{http_code}' -X POST \
    -H 'Content-Type: application/json' --data-binary "$body" "${hub}/v1/installation-reports" 2>/dev/null)" || code="${code:-000}"
  if [[ "$code" == "202" ]]; then
    echo "[${log}] Installation report: recorded at ${hub} (release ${version})."
  else
    echo "[${log}] NOTE: ${hub} did not record the installation report (HTTP ${code:-000}). This run is not affected." >&2
  fi
  return 0
}
