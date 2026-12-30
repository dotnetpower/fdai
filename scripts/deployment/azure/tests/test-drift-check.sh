#!/usr/bin/env bash
# Offline tests for lib/drift-check.sh: what somebody changed by hand must show before a new run changes
# anything, together with what the run does about it.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail
SD="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
fail() { echo "FAIL: $*" >&2; exit 1; }
# shellcheck source=../lib/network-egress.sh
source "$SD/lib/network-egress.sh"
# shellcheck source=../lib/run-report.sh
source "$SD/lib/run-report.sh"
# shellcheck source=../lib/drift-check.sh
source "$SD/lib/drift-check.sh"
RG=rg RUNTIME=aca NETWORK_MODE=private-backends EGRESS_MODE=udr EGRESS_NEXT_HOP_IP=10.0.0.4 RESOLVED_VNET_NAME=vnet PE_KV_NAME=pep-kv KEY_VAULT_NAME=KV NET_HUB_VNET_ID=/s/Hub/hub-vnet
SUBNET_ACA=apps SUBNET_PE=pe ACR_NAME=reg STORAGE_ACCOUNT=st AI_ACCOUNT_NAME=ai
fdai_plan_resources() { echo '[{"type":"Microsoft.KeyVault/vaults","name":"KV"},{"type":"Microsoft.Storage/storageAccounts","name":"st"},{"type":"Microsoft.Insights/components","name":"appi","optional":true}]'; }

LIST='[{"type":"Microsoft.KeyVault/vaults","name":"kv","id":"/x/kv"},{"type":"Microsoft.Storage/storageAccounts","name":"st","id":"/x/st"}]'
ENDPOINTS='[{"name":"pep-kv","privateLinkServiceConnections":[{"privateLinkServiceConnectionState":{"status":"Approved"}}]}]'
VNET='{"name":"vnet","addressSpace":{"addressPrefixes":["10.1.0.0/24"]},"subnets":[{"name":"apps","addressPrefix":"10.1.0.0/26","routeTable":{"id":"/s/rt-vnet"}},{"name":"pe","addressPrefix":"10.1.0.64/26"}],"virtualNetworkPeerings":[{"name":"to-hub","peeringState":"Connected","remoteVirtualNetwork":{"id":"/S/hub/hub-vnet"}}]}'
APPS='[{"name":"web","tags":{"fdai:managed":"true"},"properties":{"runningStatus":"Running","latestReadyRevisionName":"r1","latestRevisionName":"r1","template":{"containers":[{"image":"reg.azurecr.io/a:1"}]}}}]'
ROUTE='{"routes":[{"addressPrefix":"0.0.0.0/0","nextHopIpAddress":"10.0.0.4"}]}'
SHARED=0 IPS='[]' OPEN="" FAILS="" DONE=""
az() {
  [[ -z "$FAILS" || "$*" != *"$FAILS"* ]] || return 1
  case "$*" in
    "resource list"*) echo "$LIST" ;;
    "resource show --ids /x/"*) local id="${4##*/}"; if [[ " $OPEN " == *" $id "* ]]; then echo "{\"name\":\"$id\",\"properties\":{\"publicNetworkAccess\":\"Enabled\"}}"; else echo "{\"name\":\"$id\",\"properties\":{\"publicNetworkAccess\":\"Disabled\"}}"; fi ;;
    "network private-endpoint list"*) echo "$ENDPOINTS" ;;
    "network public-ip list"*) echo "$IPS" ;;
    "network vnet show"*) echo "$VNET" ;;
    "network route-table show"*) echo "$ROUTE" ;;
    "containerapp list"*) echo "$APPS" ;;
    "acr show"*) [[ "$SHARED" == 1 ]] && echo "{}" ;;
    "resource update"*|"rest --method post"*) echo "$*" >&9 ;;
    *) fail "unexpected command: $*" ;;
  esac
}
found() { fdai_drift_check sub | jq -r '"\(.id) \(.status) \(.detail)"'; }
expect() { local out; out="$(found)"; [[ "$out" == *"$1"* && "$out" != *"drift pass"* ]] || fail "want '$1', got: $out"; }

[[ "$(found)" == "drift pass The running installation matches its plan." ]] || fail "nothing changed: $(found)"
echo "PASS unchanged"
( LIST='[{"type":"microsoft.keyvault/vaults","name":"kv","id":"/x/kv"}]'; expect "drift-missing warn Resources of this installation are missing: st." )
( OPEN="kv st"; expect "drift-public warn Public network access was turned on: kv, st." )
( OPEN="kv" NETWORK_MODE=public EGRESS_MODE=""; [[ "$(found)" == "drift pass"* ]] || fail "a public plan allows public access: $(found)" )
( ENDPOINTS="${ENDPOINTS/Approved/Rejected}"; expect "drift-endpoint fail Somebody refused" )
( ENDPOINTS="${ENDPOINTS/Approved/Disconnected}"; expect "drift-endpoint warn These private endpoints lost" )
( IPS='[{"name":"pip-x"}]'; expect "drift-address warn"; expect "pip-x. This run leaves them" )
( VNET="$(jq -c 'del(.subnets[0].routeTable)' <<<"$VNET")"; expect "drift-route warn The subnet apps lost its route table" )
( VNET="$(jq -c '.subnets[0].routeTable.id = "/s/other"' <<<"$VNET")" ROUTE="${ROUTE/10.0.0.4/10.0.0.9}"; expect "app-route fail Subnet apps uses the route table other" )
( ROUTE="${ROUTE/10.0.0.4/10.0.0.9}"; expect "drift-route warn The default route of rt-vnet goes to 10.0.0.9. The plan says 10.0.0.4" )
( VNET="${VNET/hub\/hub-vnet/other}"; expect "drift-peering warn The VNet of this installation has no peering to the hub VNet hub-vnet" )
( VNET="${VNET/Connected/Disconnected}"; expect "drift-peering warn The peering to-hub is not connected" )
( APPS="${APPS/Running/Stopped}"; expect "drift-stopped warn These apps were stopped by hand: web" )
( APPS="${APPS/\"latestReadyRevisionName\":\"r1\"/\"latestReadyRevisionName\":\"r0\"}"; expect "drift-apps warn" )
( APPS="${APPS/reg.azurecr.io/docker.io}"; expect "drift-image warn These apps run an image from another registry: web" )
( FAILS="containerapp list"; expect "drift unverified These parts of the installation cannot be read: container apps" )
( FAILS="resource list"; expect "drift unverified The resources of this installation" )
( fdai_plan_resources() { echo '[{"type":"Microsoft.Network/routeTables","name":"rt-vnet"}]'; }
  VNET="$(jq -c '.subnets[0].routeTable.id = "/s/corp-rt"' <<<"$VNET")"; [[ "$(found)" == "drift pass"* ]] || fail "a prepared route table replaces the planned one: $(found)" )
( fdai_plan_resources() { echo '[{"type":"Microsoft.Network/routeTables","name":"rt-vnet"}]'; }
  VNET="$(jq -c 'del(.subnets[0].routeTable)' <<<"$VNET")"; expect "drift-missing warn Resources of this installation are missing: rt-vnet." )
( fdai_plan_resources() { echo '[{"type":"Microsoft.ContainerRegistry/registries","name":"reg"}]'; }
  expect "drift-missing warn Resources of this installation are missing: reg."
  SHARED=1; [[ "$(found)" == "drift pass"* ]] || fail "a shared registry of another group is not missing: $(found)" )
# Resources of other people in the same group are left alone.
( APPS="$(jq -c '.[0] | .name = "theirs" | .tags = null | .properties.runningStatus = "Stopped" | [.]' <<<"$APPS")"
  ENDPOINTS="${ENDPOINTS/pep-kv/pep-theirs}"; ENDPOINTS="${ENDPOINTS/Approved/Rejected}"
  [[ "$(found)" == "drift pass"* && -z "$(fdai_drift_correct sub 9>&1)" ]] || fail "somebody else's app and endpoint: $(found)" )
echo "PASS changes by hand"

corrected() { fdai_drift_correct sub 9>&1; }
[[ -z "$(corrected)" ]] || fail "nothing to correct: $(corrected)"
( OPEN="kv st"; out="$(corrected)"
  [[ "$out" == *"resource update --ids /x/st --set properties.publicNetworkAccess=Disabled"* && "$out" != *"--ids /x/kv"* ]] || fail "the storage account is closed: $out"
  [[ "$out" == *'FDAI_RUN_FACT_JSON={"group":"Changed outside the installer","name":"st"'* ]] || fail "the report names it: $out" )
( APPS="${APPS/Running/Stopped}"; out="$(corrected)"; [[ "$out" == *"containerApps/web/start"* && "$out" == *"This run started it."* ]] || fail "a stopped app starts: $out" )
echo "PASS corrections"
