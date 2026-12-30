#!/usr/bin/env bash
# Collects why an FDAI installation does not work when its Console does not open.
#
# It only reads: the state of the containers, their latest log lines, and the state of the database.
# Names of the customer are replaced with aliases. The result is one text file in the current
# folder. Nothing is sent anywhere; look through the file, then hand it over yourself.
#
#   collect-diagnostics.sh --resource-group <name> [--subscription <id>] [--k8s-namespace fdai] [--output <file>]
#
# It needs az (signed in) and jq, as in Azure Cloud Shell. The log lines need the right to read logs
# of the containers (Contributor of the resource group); without it, the rest is still collected.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

RESOURCE_GROUP=""
SUBSCRIPTION=""
NAMESPACE="fdai"
OUTPUT="fdai-diagnostics-$(date -u +%Y%m%d%H%M).txt"
LIB_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/lib"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --resource-group|-g) RESOURCE_GROUP="${2:?}"; shift 2 ;;
    --subscription) SUBSCRIPTION="${2:?}"; shift 2 ;;
    --k8s-namespace) NAMESPACE="${2:?}"; shift 2 ;;
    --output) OUTPUT="${2:?}"; shift 2 ;;
    -h|--help) sed -n '2,12p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "ERROR: unknown option: $1" >&2; exit 2 ;;
  esac
done
[[ -n "$RESOURCE_GROUP" ]] || { echo "ERROR: --resource-group is required." >&2; exit 2; }
[[ "$NAMESPACE" =~ ^[a-z0-9-]+$ ]] || { echo "ERROR: --k8s-namespace is not valid." >&2; exit 2; }
[[ ! -e "$OUTPUT" ]] || { echo "ERROR: $OUTPUT already exists." >&2; exit 2; }
for tool in az jq; do
  command -v "$tool" >/dev/null || { echo "ERROR: $tool is not installed." >&2; exit 2; }
done

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
RAW="$WORK/raw"
scope=(--resource-group "$RESOURCE_GROUP")
[[ -z "$SUBSCRIPTION" ]] || scope+=(--subscription "$SUBSCRIPTION")

# One silent service must not hold up the others.
az() { timeout 90 az "$@"; }

# section <title> <command...>: the output of the command, or the reason why there is none.
section() {
  local title="$1"
  shift
  printf '\n== %s\n' "$title" >> "$RAW"
  if ! "$@" >> "$RAW" 2> "$WORK/err"; then
    printf 'NOT READ: %s\n' "$(grep -v '^WARNING' "$WORK/err" | head -c 600)" >> "$RAW"
  fi
}

# The lines that tell a cause, and the last ones before the end.
cause_lines() {
  awk '{ line[NR] = $0 } tolower($0) ~ /error|warn|panic|fail|refused|denied|timed out|started|stopped|killed|unhealthy|backoff/ { hit[NR] = 1 }
       END { for (n = 1; n <= NR; n++) if (hit[n] || n > NR - 25) print substr(line[n], 1, 600) }' | tail -n 150
}
app_logs() { az containerapp logs show "${scope[@]}" --name "$1" --type console --tail 300 --format text | cause_lines; }
# Azure writes these only as JSON.
app_events() { az containerapp logs show "${scope[@]}" --name "$1" --type system --tail 100 --format json | jq -Rr 'fromjson? | "\(.TimeStamp // .time // "") \(.Type // "") \(.Reason // "") \(.Msg // .Log // "") (\(.Count // 1) times)"' | tail -n 60; }
database_storage() { az monitor metrics list --resource "$1" --metric storage_percent cpu_percent active_connections --interval PT1H --aggregation Maximum --query "value[].{metric:name.value, last_hours:timeseries[0].data[-3:].maximum}" -o json | jq -c '.[]'; }
cluster_state() {
  # shellcheck disable=SC2016 # the cluster expands it
  az aks command invoke "${scope[@]}" --name "$1" --query logs -o tsv --command 'N='"$NAMESPACE"'; kubectl -n $N get pods; kubectl -n $N get events --sort-by=.lastTimestamp | tail -n 40; for p in $(kubectl -n $N get pods -o name); do echo "-- $p"; kubectl -n $N logs $p --all-containers --previous --tail=80 2>/dev/null; kubectl -n $N logs $p --all-containers --tail=150; done' | cause_lines
}

echo "Reading the installation. This takes about a minute."
if ! az group show --name "$RESOURCE_GROUP" ${SUBSCRIPTION:+--subscription "$SUBSCRIPTION"} -o none 2> "$WORK/err"; then
  echo "ERROR: the resource group cannot be read: $(head -c 300 "$WORK/err")" >&2
  exit 1
fi

az resource list "${scope[@]}" --query "[].name" -o json > "$WORK/resources" 2>/dev/null || echo '[]' > "$WORK/resources"
az account show ${SUBSCRIPTION:+--subscription "$SUBSCRIPTION"} --query "[name, user.name]" -o json > "$WORK/account" 2>/dev/null || echo '[]' > "$WORK/account"
known="$(jq -nc --arg group "$RESOURCE_GROUP" --slurpfile r "$WORK/resources" --slurpfile a "$WORK/account" \
  '[["group", $group]] + [$a[0][]? | strings | ["sub", .]] + [$r[0][]? | ["res", .]]')"

section "Container apps" az containerapp list "${scope[@]}" --query "[].{name:name, image:properties.template.containers[0].image, state:properties.runningStatus, provisioning:properties.provisioningState, revision:properties.latestRevisionName, ready:properties.latestReadyRevisionName}" -o json
while IFS= read -r app; do
  [[ -n "$app" ]] || continue
  section "Replicas of $app" az containerapp replica list "${scope[@]}" --name "$app" --query "[].properties.{state:runningState, why:runningStateDetails, containers:containers[].{restarts:restartCount, state:runningState, why:runningStateDetails}}" -o json
  section "Platform events of $app" app_events "$app"
  section "Log of $app" app_logs "$app"
done < <(az containerapp list "${scope[@]}" --query "[].name" -o tsv 2>/dev/null || true)

while IFS= read -r cluster; do
  [[ -n "$cluster" ]] || continue
  section "Cluster $cluster" az aks show "${scope[@]}" --name "$cluster" --query "{power:powerState.code, provisioning:provisioningState, version:currentKubernetesVersion}" -o json
  section "Pods of $cluster" cluster_state "$cluster"
done < <(az aks list "${scope[@]}" --query "[].name" -o tsv 2>/dev/null || true)

section "Databases" az postgres flexible-server list "${scope[@]}" --query "[].{name:name, state:state, version:version, size:sku.name, storage_gb:storage.storageSizeGb, grows:storage.autoGrow, ha:highAvailability.state}" -o json
while IFS= read -r id; do
  [[ -z "$id" ]] || section "Use of the database ${id##*/}" database_storage "$id"
done < <(az postgres flexible-server list "${scope[@]}" --query "[].id" -o tsv 2>/dev/null || true)

{
  printf 'FDAI diagnostics for a Console that does not open\nmade_at %s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)"
  printf 'Names are replaced with aliases, such as res#1. They stay the same within this file.\n'
  jq -Rrs --argjson known "$known" -f "$LIB_DIR/mask-diagnostics.jq" < "$RAW"
} > "$WORK/out"
install -m 600 "$WORK/out" "$OUTPUT"
echo "Done: $OUTPUT ($(wc -c < "$OUTPUT" | tr -d ' ') bytes)"
echo "Nothing was sent. Look through the file, then hand it over."
