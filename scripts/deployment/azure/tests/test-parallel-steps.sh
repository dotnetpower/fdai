#!/usr/bin/env bash
# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

# Parallel installation steps: the helper itself, and the Container Apps network stage with a mock `az`.
# The parallel run must create exactly what the run in order creates, and fail in the same way.

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)"
CONSOLE_SCRIPT="$ROOT/scripts/deployment/azure/deploy-console-azure.sh"
LIB="$ROOT/scripts/deployment/azure/lib/az-common.sh"

# bash turns `set -e` off in a function behind `||` or `if`, so the stage runs in a process of its own.
if [[ "${1:-}" == "--stage" ]]; then
  export PATH="${2%/*}/bin:$PATH" MOCK_STATE="$2" MOCK_LOG="$2.log"
  : >"$MOCK_LOG"
  source "$LIB"
  source "${LIB%/*}/private-endpoint.sh"
  source "${LIB%/*}/access-record.sh"
  sleep() { command sleep 0.01; }
  az_tag_args_for_component() { :; }
  fdai_kv_private_dns_zone() { echo privatelink.vaultcore.azure.net; }
  fdai_net_link_zone_to_hub() { :; }
  openai_endpoint_needed() { return 1; }
  AZ_COMP_TAG_CLI_ARGS=() AZ_COMP_AAZ_TAG_CLI_ARGS=()
  RG=rg REGION=koreacentral SUB_ID=s SUB_HASH=abcd NETWORK_MODE=private-backends NETWORK_INTERNAL=1
  PRIVATE_DNS_MODE=auto PRIVATE_DNS_RG="" DATABASE_MODE=self-hosted PRIVATE_PG_ID=""
  ACR_RG=rg ACR_NAME=reg ACR_ID=/acr PE_ACR_NAME=pe-acr PE_ACR_PSC_NAME=psc-acr DNS_LINK_ACR_NAME=link-acr
  FDAI_KV_ID=/kv FDAI_KV_NAME=kv PE_KV_NAME=pe-kv PE_KV_PSC_NAME=psc-kv DNS_LINK_KV_NAME=link-kv
  PE_FILE_NAME=pe-file PE_FILE_PSC_NAME=psc-file PRIVATE_DNS_LINK_NAME=link-file
  VNET_NAME=vnet SUBNET_PE=snet-pe SUBNET_ACA_ID=/snet-aca VNET_PE_PREFIX=10.0.0.64/26
  NEED_ACA_NFS=1 STORAGE_ACCOUNT=stmock STORAGE_TYPE=NfsAzureFile ENV_NAME=env
  LAW_NAME=law LAW_RETENTION_DAYS=30 LAW_DAILY_QUOTA_GB=1 APPI_NAME=appi
  PREBUILT_MIGRATOR_AVAILABLE=1 PREBUILT_PGVECTOR_AVAILABLE=1 RESTORE_ACR_PRIVATE_ON_EXIT=1
  eval "$(awk '
    /^ACR_LOCKED=0/ { print }
    /^lock_acr_private_endpoint\(\)/,/^}/ { print }
    /^bind_postgres_private_endpoint\(\)/,/^}/ { print }
    /^bind_key_vault_private_endpoint\(\)/,/^}/ { print }
    /^start_private_endpoint_steps\(\)/,/^}/ { print }
    /^finish_private_endpoint_steps\(\)/,/^}/ { print }
  ' "$CONSOLE_SCRIPT")"
  eval "$(sed -n '/^  provision_database_share() {/,/^  if \[\[ -z "${APPI_CONN_STR:-}"/p' "$CONSOLE_SCRIPT" | sed '$d')"
  lock_acr_private_endpoint "$VNET_NAME" "$SUBNET_PE"
  echo "result storage=${STORAGE_TYPE} env=${ENV_ID} domain=${ENV_DEFAULT_DOMAIN} ip=${ENV_STATIC_IP} locked=${ACR_LOCKED} restore=${RESTORE_ACR_PRIVATE_ON_EXIT}"
  exit 0
fi

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT
export TMPDIR="$TMP_DIR"
export FDAI_STEP_POLL_SECS=0.05

fail() { echo "FAIL: $*" >&2; exit 1; }
has() { grep -Fq -- "$2" <<<"$1" || fail "$3 (missing '$2' in: $1)"; }
lacks() { ! grep -Fq -- "$2" <<<"$1" || fail "$3 (found '$2')"; }

# 1. Steps overlap, and each one shows its output.
out="$( (
  source "$LIB"
  meet() { : >"$TMP_DIR/$1.here"; for _ in $(seq 1 100); do [[ ! -e "$TMP_DIR/$2.here" ]] || { echo "met $2"; return 0; }; sleep 0.05; done; return 1; }
  fdai_step_start a meet a b
  fdai_step_start b meet b a
  fdai_step_wait
  fdai_step_ok a && fdai_step_ok b || exit 1
) 2>&1)" || fail "two steps must run at the same time: $out"
has "$out" "met a" "the output of a step is shown"
has "$out" "met b" "the output of a step is shown"

# 2. A failed step is named without the markers that the Hub reads, and the run in order still stops the installer.
cat >"$TMP_DIR/broken.sh" <<BROKEN
set -euo pipefail
source "$LIB"
broken() { echo "ERROR: no permission"; echo "--- FDAI_PRIVILEGED_HANDOFF_BEGIN ---"; false; echo "went on"; }
fdai_step_start x broken
fdai_step_wait
echo "after the step"
if ! fdai_step_ok x; then broken; fi
echo "installer went on"
BROKEN
rc=0
out="$(bash "$TMP_DIR/broken.sh" 2>&1)" || rc=$?
[[ "$rc" -ne 0 ]] || fail "a step that fails again in order must stop the installer"
has "$out" "'x' did not finish at the same time as the others (rc=1: ERROR: no permission)" "the failed step is named"
[[ "$(grep -c FDAI_PRIVILEGED <<<"$out")" == 1 ]] || fail "the administrator commands must appear once"
lacks "$out" "went on" "nothing runs after the error"

# 3. The switch turns parallel work off.
out="$( (
  source "$LIB"
  FDAI_PARALLEL_STEPS=0
  fdai_step_start x echo "from the step"
  fdai_step_wait
  if ! fdai_step_ok x; then echo "in order"; fi
) 2>&1)"
[[ "$out" == "in order" ]] || fail "FDAI_PARALLEL_STEPS=0 must run nothing at the same time: $out"
echo "PASS: steps overlap, show their output, and fall back to the run in order"

# 4. An installer that is stopped leaves no process of a step behind.
cat >"$TMP_DIR/stopped.sh" <<STOP
source "$LIB"
TEMP_FILES=()
trap 'fdai_step_stop; exit 143' TERM
slow() { bash -c 'echo \$\$ >"$TMP_DIR/grandchild"; exec sleep 300'; }
fdai_step_start slow slow
fdai_step_wait
STOP
bash "$TMP_DIR/stopped.sh" >/dev/null 2>&1 &
stopped=$!
for _ in $(seq 1 100); do [[ ! -s "$TMP_DIR/grandchild" ]] || break; sleep 0.05; done
grandchild="$(cat "$TMP_DIR/grandchild")"
kill -TERM "$stopped"
wait "$stopped" || true
for _ in $(seq 1 40); do kill -0 "$grandchild" 2>/dev/null || break; sleep 0.05; done
! kill -0 "$grandchild" 2>/dev/null || fail "a stopped installer left process $grandchild behind"
echo "PASS: a stopped installer ends its steps"

# 5. The Container Apps network stage with a mock that remembers what was created.
mkdir -p "$TMP_DIR/bin"
cat >"$TMP_DIR/bin/az" <<'AZ'
#!/usr/bin/env bash
# The state directory holds one file per resource that `create` made.
args="$*"
arg() { local want="$1"; shift; while [[ $# -gt 1 ]]; do [[ "$1" != "$want" ]] || { printf '%s' "$2"; return; }; shift; done; }
name="$(arg -n "$@")"; [[ -n "$name" ]] || name="$(arg --app "$@")"
zone="$(arg -z "$@")"
kind="${args%% -*}"; verb="${kind##* }"; kind="${kind% *}"
endpoint="$(arg --endpoint-name "$@")"; [[ -z "$endpoint" ]] || name=""
key="${kind}.${zone}.${name}${endpoint}"; key="${key//[ \/*@]/_}"
case "$verb" in
  create | add-record | set | update | delete) echo "$args" >>"$MOCK_LOG" ;;
esac
if [[ "$verb" == create && -n "${MOCK_FAIL:-}" && "$kind" == "${MOCK_FAIL}" ]]; then
  if [[ "${MOCK_FAIL_ALWAYS:-0}" == 1 || ! -e "$MOCK_STATE/failed-once" ]]; then
    : >"$MOCK_STATE/failed-once"
    echo "ERROR: (${MOCK_ERROR:-AnotherOperationInProgress}) mock" >&2
    exit 1
  fi
fi
case "$verb" in
  create) arg --private-dns-zone "$@" >"$MOCK_STATE/$key"; [[ "$args" != *"network private-dns link vnet create"* ]] || : >"$MOCK_STATE/linked.$zone"; exit 0 ;;
  get-shared-keys) echo "bW9jay1ub3QtYS1yZWFsLWtleS1tb2Nr"; exit 0 ;;
  list)
    case "$kind" in
      "network private-dns link vnet") [[ ! -e "$MOCK_STATE/linked.$zone" ]] || echo /vnet ;;
      "network private-endpoint dns-zone-group")
        [[ ! -e "$MOCK_STATE/$key" ]] || { printf '[{"name":"default","id":"g","privateDnsZoneConfigs":[{"privateDnsZoneId":"%s"}]}]\n' "$(cat "$MOCK_STATE/$key")"; exit 0; }
        echo '[]' ;;
      *) echo '[]' ;;
    esac
    exit 0 ;;
  show) ;;
  *) exit 0 ;;
esac
case "$kind" in
  "network vnet") [[ "$args" != *dhcpOptions* ]] || exit 0; echo /vnet; exit 0 ;;
  "acr") echo Disabled; exit 0 ;;
  "network private-dns record-set a") exit 0 ;;
esac
[[ -e "$MOCK_STATE/$key" ]] || exit 3
case "$args" in
  *provisioningState*) echo Succeeded ;;
  *customDnsConfigs*) echo '[]' ;;
  *vnetConfiguration.internal*) echo true ;;
  *defaultDomain*) echo mock.example.io ;;
  *staticIp*) echo 10.0.0.9 ;;
  *virtualNetworkLinkState*) echo Completed ;;
  *"-o json"*) echo '{"provisioningState":"Succeeded"}' ;;
  *) echo "/id/$name" ;;
esac
AZ
chmod +x "$TMP_DIR/bin/az"

stage() { mkdir -p "$1"; bash "${BASH_SOURCE[0]}" --stage "$1"; }

FDAI_PARALLEL_STEPS=0 stage "$TMP_DIR/ordered" >"$TMP_DIR/ordered.out" 2>&1 || fail "the stage in order: $(cat "$TMP_DIR/ordered.out")"
stage "$TMP_DIR/parallel" >"$TMP_DIR/parallel.out" 2>&1 || fail "the parallel stage: $(cat "$TMP_DIR/parallel.out")"
[[ "$(wc -l <"$TMP_DIR/ordered.log")" -ge 15 ]] || fail "the mock saw too few changes: $(cat "$TMP_DIR/ordered.log")"
diff <(sort "$TMP_DIR/ordered.log") <(sort "$TMP_DIR/parallel.log") || fail "the parallel run changes something else than the run in order"
diff <(grep '^result' "$TMP_DIR/ordered.out") <(grep '^result' "$TMP_DIR/parallel.out") || fail "the parallel run hands other values to the next stage"
has "$(cat "$TMP_DIR/parallel.out")" "Running 4 steps at the same time: container-environment, database-storage, key-vault-endpoint, registry-endpoint" "the steps are named"
lacks "$(cat "$TMP_DIR/ordered.out")" "[fdai-steps]" "the run in order starts no step"

# A second run changes nothing but the settings that are always written.
stage "$TMP_DIR/parallel" >"$TMP_DIR/again.out" 2>&1 || fail "the second run: $(cat "$TMP_DIR/again.out")"
! grep -E ' create ' "$TMP_DIR/parallel.log" || fail "a second run creates resources again"

# One Azure conflict during the parallel work: the run in order repairs it.
MOCK_FAIL="network private-endpoint" stage "$TMP_DIR/once" >"$TMP_DIR/once.out" 2>&1 || fail "a single conflict must not stop the installation: $(cat "$TMP_DIR/once.out")"
diff <(sort -u "$TMP_DIR/ordered.log") <(sort -u "$TMP_DIR/once.log") || fail "the repaired run changes something else"
has "$(cat "$TMP_DIR/once.out")" "it runs again in order" "the repair is visible"

# Azure Policy refuses NFS: the choice of the other storage must reach the installer, not only the step.
MOCK_FAIL="storage account" MOCK_FAIL_ALWAYS=1 MOCK_ERROR=RequestDisallowedByPolicy \
  stage "$TMP_DIR/policy" >"$TMP_DIR/policy.out" 2>&1 || fail "a policy against NFS must not stop the installation: $(cat "$TMP_DIR/policy.out")"
has "$(cat "$TMP_DIR/policy.out")" "result storage=AzureFile env=" "the installer uses the other storage"
has "$(cat "$TMP_DIR/parallel.out")" "result storage=NfsAzureFile env=" "NFS stays the default"

# An error that stays stops the installation, with the error of Azure in the log.
for kind in "network private-endpoint" "containerapp env" "storage account"; do
  dir="$TMP_DIR/always-${kind// /-}"
  if MOCK_FAIL="$kind" MOCK_FAIL_ALWAYS=1 stage "$dir" >"$dir.out" 2>&1; then fail "a lasting error of '$kind' must stop the installation"; fi
  has "$(cat "$dir.out")" "AnotherOperationInProgress" "the Azure error of '$kind' is shown"
  lacks "$(cat "$dir.out")" "result storage=" "nothing runs after the error of '$kind'"
done
echo "PASS: the network stage creates the same resources in parallel, repairs a conflict, and stops on a lasting error"
echo "ALL PARALLEL STEP TESTS PASSED"
