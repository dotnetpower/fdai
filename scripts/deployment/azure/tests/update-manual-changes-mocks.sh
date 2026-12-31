# shellcheck shell=bash
# Helpers of the two suites for changes made by hand: an installation as the last run left it, and checks of the output.
# Source it after update-console-mocks.sh.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

SUB=11111111-2222-3333-4444-555555555555
VNET="/subscriptions/$SUB/resourceGroups/rg-fdai-mock/providers/Microsoft.Network/virtualNetworks/vnet-spoke"
HUB="/subscriptions/$SUB/resourceGroups/rg-hub/providers/Microsoft.Network/virtualNetworks/vnet-hub"
TABLE="/subscriptions/$SUB/resourceGroups/rg-fdai-mock/providers/Microsoft.Network/routeTables/rt-spoke"
OUT="$TMPDIR_TEST/out"
fail() { echo "FAIL: $1" >&2; cat "$OUT" >&2; exit 1; }
run() { # <expected-rc> [updater args...]
  local want="$1" rc=0; shift
  : > "$MOCK_LOG"
  bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --skip-openai-access --skip-observer-access "$@" > "$OUT" 2>&1 < /dev/null || rc=$?
  ! grep -q "jq: error\|unbound variable\|command not found" "$OUT" || fail "a command inside the script failed"
  [[ "$rc" -eq "$want" ]] || fail "exit code $rc, expected $want ($*)"
}
has() { grep -Fq -- "$1" "$OUT" || fail "missing output: $1"; }
hasnt() { ! grep -Fq -- "$1" "$OUT" || fail "unexpected output: $1"; }
change() { # <decision> <code> <name>: the line for the Hub
  sed -n 's/^FDAI_MANUAL_CHANGE_JSON=//p' "$OUT" | jq -se --arg d "$1" --arg c "$2" --arg n "$3" 'any(.[]; .decision == $d and .code == $c and .name == $n)' >/dev/null \
    || fail "missing change: $1 $2 $3"
}
nothing_written() { ! grep -qE "^AZ: (containerapp update|containerapp job (start|update|delete)|acr import|tag update|rest --method (PUT|POST|PATCH) )" "$MOCK_LOG" || { cat "$MOCK_LOG" >&2; fail "the update changed something: $1"; }; }
edit() { jq "$1" "$MOCK_ACA_LIST" > "$MOCK_ACA_LIST.tmp"; mv "$MOCK_ACA_LIST.tmp" "$MOCK_ACA_LIST"; }
network() { # good network behind a firewall in the hub
  jq -cn --arg t "$TABLE" '{routeTable: {id: $t}}' > "$STATE_DIR/subnet.json"
  echo '{"routes":[{"name":"to-hub","addressPrefix":"0.0.0.0/0","nextHopType":"VirtualAppliance","nextHopIpAddress":"10.1.0.4"}]}' > "$STATE_DIR/route-table.json"
  jq -cn --arg h "$HUB" '[{name: "to-hub", peeringState: "Connected", useRemoteGateways: false, remoteVirtualNetwork: {id: $h}}]' > "$STATE_DIR/peerings.json"
  jq -cn --arg v "$VNET" '[{name: "from-hub", peeringState: "Disconnected", allowGatewayTransit: true, remoteVirtualNetwork: {id: $v}}]' > "$STATE_DIR/hub-peerings.json"
}
# The installation as the last run left it, with the record of that run.
installed() {
  write_aca_list "custacr123.azurecr.io/fdai-core-control-plane:1.2.0" "custacr123.azurecr.io/fdai-operator-service:1.2.0" "custacr123.azurecr.io/fdai-console-v1:1.2.0"
  edit 'map(.id = "/apps/" + .name | .properties.latestRevisionName = "rev-001" | .properties.runningStatus = "Running" | .properties.provisioningState = "Succeeded"
    | .properties.template.scale = {minReplicas: 1, maxReplicas: 2}
    | .properties.template.containers[0].env = [{name: "FDAI_REGION", value: "one"}, {name: "TOKEN", secretRef: "token"}]
    | .properties.template.containers[0].resources = {cpu: 0.5, memory: "1Gi"})'
  jq 'map({key: .name, value: .properties.template}) | from_entries' "$MOCK_ACA_LIST" > "$STATE_DIR/base-template.json"
  # Azure describes the same container differently for a revision and for the app itself.
  jq 'map_values(.containers[0] += {probes: [], volumeMounts: null} | .scale += {pollingInterval: null})' "$STATE_DIR/base-template.json" > "$STATE_DIR/base.new"
  mv "$STATE_DIR/base.new" "$STATE_DIR/base-template.json"
  edit 'map(.properties.template.containers[0] |= (.imageType = "ContainerImage" | .resources.ephemeralStorage = "2Gi") | .properties.template.scale.pollingInterval = 30)'
  local app config tags
  tags="$(jq -cn --arg t "$TABLE" --arg h "$HUB" '{"fdai:baseline-route-table": $t, "fdai:baseline-route": "10.1.0.4|to-hub", "fdai:baseline-peering": "to-hub|false", "fdai:baseline-hub": $h}')"
  for app in ca-custom-core ca-custom-ops ca-custom-web; do
    config="$( (source "$SCRIPTS_DIR/lib/az-common.sh"; source "$SCRIPTS_DIR/lib/manual-changes.sh"; jq -c --arg n "$app" '.[] | select(.name == $n)' "$MOCK_ACA_LIST" | _fdai_mc_aca_config) )"
    edit "map(if .name == \"$app\" then .tags = ({env: \"prd\", \"fdai:baseline\": \"v1;rev-001;1.2.0;2026-01-01T00:00:00Z;${config}\", \"fdai:baseline-tags\": \"env\", \"fdai:baseline-group-tags\": \"env,fdai:managed\"} + (if .name == \"ca-custom-core\" then ${tags} else {} end)) else . end)"
  done
  network
}
export MOCK_SUBNET_ID="$VNET/subnets/snet-apps" MOCK_GROUP_TAGS='{"env":"prd","fdai:managed":"true"}'
# The firewall of the hub runs.
export MOCK_NICS='[{"id":"/nic/fw","virtualMachine":{"id":"/vm/fw"},"ipConfigurations":[{"privateIPAddress":"10.1.0.4"}]}]'
