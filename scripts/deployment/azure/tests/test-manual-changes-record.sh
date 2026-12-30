#!/usr/bin/env bash
# Unit tests for the record that lib/manual-changes.sh keeps after a run: AKS documents without values, the peering
# that leads to the firewall, and what stays when Azure or the cluster cannot be read. No script runs, no cloud call.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

SCRIPTS_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
# shellcheck source=../lib/az-common.sh
source "$SCRIPTS_DIR/lib/az-common.sh"
# shellcheck source=../lib/manual-changes.sh
source "$SCRIPTS_DIR/lib/manual-changes.sh"
export FDAI_AZ_SUBSCRIPTION_ID="11111111-2222-3333-4444-555555555555"
SUBNET="/subscriptions/s/resourceGroups/rg/providers/Microsoft.Network/virtualNetworks/vnet-app/subnets/snet"
HUB="/subscriptions/s/resourceGroups/hub/providers/Microsoft.Network/virtualNetworks/vnet-hub"

fail() { echo "FAIL: $*" >&2; exit 1; }
az_read() {
  case "$*" in
    "network vnet subnet show "*) jq -n '{routeTable: {id: "/subscriptions/s/resourceGroups/rg/providers/Microsoft.Network/routeTables/rt"}}' ;;
    "network route-table show "*) [[ ! -e "$WORK/no-route" ]] || return 1; echo '{"routes":[{"name":"to-hub","addressPrefix":"0.0.0.0/0","nextHopType":"VirtualAppliance","nextHopIpAddress":"10.1.0.4"}]}' ;;
    "network vnet peering list "*) cat "$WORK/peerings.json" ;;
    "group show "*) echo '{"env":"prd"}' ;;
    "containerapp list "*) [[ ! -e "$WORK/no-apps" ]] || return 1; cat "$WORK/apps.json" ;;
    "network private-endpoint list "*) echo '[]' ;;
    *) return 1 ;;
  esac
}
az() { case "$*" in "lock list "*) cat "$WORK/locks.json" ;; "tag update "*) echo "$*" >> "$WORK/tags" ;; esac; }
kubectl() {
  case "$*" in
    *"get deployments"*) [[ ! -e "$WORK/no-deployments" ]] || return 1; cat "$WORK/deployments.json" ;;
    *"get configmap"*) cat "$WORK/configmap.json" 2>/dev/null ;;
    *"apply "*) cat > "$WORK/applied.json"; cp "$WORK/applied.json" "$WORK/configmap.json" ;;
  esac
}
codes() { printf '%s\n' "${FDAI_MANUAL_CHANGES[@]}" | jq -rs 'map(.decision + ":" + .code) | join(" ")'; }
peerings() {
  jq -n --arg h "$HUB" '[{name: "aaa-dns", peeringState: "Connected", remoteVirtualNetwork: {id: "/x/vnet-dns"}, remoteAddressSpace: {addressPrefixes: ["10.9.0.0/24"]}},
    {name: "to-hub", peeringState: "Connected", remoteVirtualNetwork: {id: $h}, remoteAddressSpace: {addressPrefixes: ["10.1.0.0/24"]}}]' > "$WORK/peerings.json"
}
peerings

echo "[test] 1. An AKS record names settings but holds no value, and the next run finds each change"
jq -n '{items: [{metadata: {name: "fdai-core"}, spec: {replicas: 1, template: {spec: {containers: [{name: "core", image: "r/fdai-core:1",
  env: [{name: "PLAIN", value: "s3cret-plain"}, {name: "REF", valueFrom: {secretKeyRef: {name: "a", key: "b"}}}], args: ["--password=s3cret-arg"],
  envFrom: [{configMapRef: {name: "one"}}], resources: {requests: {memory: "1Gi"}, limits: {memory: "2Gi"}}}]}}}}]}' > "$WORK/deployments.json"
fdai_baseline_record t s rg 1.0.0 "$SUBNET" fdai | grep -q "Recorded the settings" || fail "the record must be written"
grep -q PLAIN "$WORK/applied.json" || fail "the names must be recorded"
! grep -q "s3cret" "$WORK/applied.json" || fail "a value reached the record"
jq -e --arg h "$HUB" '.data["baseline.json"] | fromjson | .network.hub == $h and .network.peering == "to-hub|false"' "$WORK/applied.json" >/dev/null || fail "the peering to the firewall must be recorded"
FDAI_MANUAL_CHANGES=(); fdai_mc_inspect_aks fdai ""
[[ "${#FDAI_MANUAL_CHANGES[@]}" -eq 0 ]] || fail "an untouched deployment: $(codes)"
[[ "$(fdai_mc_recorded_version fdai-core)" == 1.0.0 ]] || fail "the version must be recorded"
fdai_baseline_record t s rg 2.0.0 "$SUBNET" fdai "fdai-web" >/dev/null; fdai_mc_inspect_aks fdai ""
[[ "$(fdai_mc_recorded_version fdai-core)" == 1.0.0 ]] || fail "an app outside this update must keep its version"
cp "$WORK/deployments.json" "$WORK/original.json"
jq '.items[0].spec.template.spec.containers[0] |= (.env[0].value = "s3cret-new" | .args = ["--other"] | .envFrom[0].configMapRef.name = "two" | .resources.requests.memory = "1500Mi")' "$WORK/original.json" > "$WORK/deployments.json"
fdai_mc_inspect_aks fdai ""
[[ "$(codes)" == "keep:env_changed keep:resources_changed keep:command_changed keep:template_changed" ]] || fail "changes on AKS: $(codes)"
[[ "${FDAI_MANUAL_CHANGES[1]}" == *"1Gi/2Gi"*"1500Mi/2Gi"* ]] || fail "the request must be shown: ${FDAI_MANUAL_CHANGES[1]}"
[[ "${FDAI_MANUAL_CHANGES[*]}" != *s3cret* ]] || fail "a value reached the output"

echo "[test] 2. What cannot be read keeps the older record and is said"
touch "$WORK/no-route"
fdai_baseline_record t s rg 1.0.0 "$SUBNET" fdai >/dev/null
jq -e --arg h "$HUB" '.data["baseline.json"] | fromjson | .network.hub == $h' "$WORK/applied.json" >/dev/null || fail "an unreadable network must keep its record"
touch "$WORK/no-deployments"; rm "$WORK/applied.json"
fdai_baseline_record t s rg 1.0.0 "$SUBNET" fdai 2>&1 | grep -q "WARNING: the settings of fdai could not be recorded" || fail "a missing record must be said"
[[ ! -e "$WORK/applied.json" ]] || fail "an empty record must not replace a good one"
jq -n --arg h "$HUB" '[{id: "/apps/core", name: "app-core", tags: {"fdai:baseline-hub": $h}, properties: {latestRevisionName: "r1", template: {containers: [{name: "c", image: "r/fdai-core-control-plane:1"}]}}}]' > "$WORK/apps.json"
fdai_baseline_record t s rg 1.0.0 "" >/dev/null
grep -q "fdai:baseline=v1;r1;1.0.0" "$WORK/tags" || fail "the app must be recorded"
! grep -q "fdai:baseline-hub" "$WORK/tags" || fail "an unknown network must not clear the record"
rm "$WORK/no-route" "$WORK/tags"; fdai_baseline_record t s rg 1.0.0 "$SUBNET" >/dev/null
grep -q "fdai:baseline-peering=to-hub|false fdai:baseline-hub=${HUB}" "$WORK/tags" || fail "the peering to the firewall must be recorded on Core"
touch "$WORK/no-apps"
fdai_baseline_record t s rg 1.0.0 "$SUBNET" 2>&1 | grep -q "WARNING: the settings of rg could not be recorded" || fail "an unreadable list must be said"

echo "[test] 3. A lock counts only where the update writes"
lock() { jq -n --arg id "$1" '[{name: "freeze", level: "ReadOnly", id: $id}]' > "$WORK/locks.json"; FDAI_MANUAL_CHANGES=(); fdai_mc_inspect_group s rg; [[ "${#FDAI_MANUAL_CHANGES[@]}" == "$2" ]] || fail "lock $1"; }
R=/subscriptions/s/resourceGroups/rg/providers
lock "$R/Microsoft.Storage/storageAccounts/x/providers/Microsoft.Authorization/locks/freeze" 0
lock "$R/Microsoft.App/containerApps/x/providers/Microsoft.Authorization/locks/freeze" 1
lock "$R/Microsoft.Authorization/locks/freeze" 1
lock "/subscriptions/s/providers/Microsoft.Authorization/locks/freeze" 1

echo "[test] PASS: the record is complete, holds no value, and survives a failed read."
