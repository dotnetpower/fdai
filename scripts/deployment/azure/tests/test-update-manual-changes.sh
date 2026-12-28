#!/usr/bin/env bash
# Synthetic mock regression suite for the search for changes made by hand (lib/manual-changes.sh) in
# update-console-azure.sh: what is found, what the update does with it, and what the next run compares with.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)"
SCRIPTS_DIR="$ROOT/scripts/deployment/azure"
TMPDIR_TEST="$(mktemp -d)"
trap 'rm -rf "$TMPDIR_TEST"' EXIT
# shellcheck source=update-console-mocks.sh
source "$(dirname "${BASH_SOURCE[0]}")/update-console-mocks.sh"
write_catalog "2099-01-01T00:00:00Z" "$MOCK_CATALOG_FILE"
export FDAI_ALLOW_UNSIGNED_UPDATE_CATALOG=1 FDAI_SKIP_M365_MAIL_APP=1 FDAI_SKIP_MAIL_LOGIC_APP=1
export FDAI_ACA_READBACK_MAX_ATTEMPTS=2 FDAI_ACA_READBACK_INTERVAL_SECS=0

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
  local app config tags
  tags="$(jq -cn --arg t "$TABLE" --arg h "$HUB" '{"fdai:baseline-route-table": $t, "fdai:baseline-route": "10.1.0.4|to-hub", "fdai:baseline-peering": "to-hub|false", "fdai:baseline-hub": $h}')"
  for app in ca-custom-core ca-custom-ops ca-custom-web; do
    config="$( (source "$SCRIPTS_DIR/lib/az-common.sh"; source "$SCRIPTS_DIR/lib/manual-changes.sh"; jq -c --arg n "$app" '.[] | select(.name == $n)' "$MOCK_ACA_LIST" | _fdai_mc_aca_config) )"
    edit "map(if .name == \"$app\" then .tags = ({env: \"prd\", \"fdai:baseline\": \"v1;rev-001;1.2.0;2026-01-01T00:00:00Z;${config}\", \"fdai:baseline-tags\": \"env\"} + (if .name == \"ca-custom-core\" then ${tags} else {} end)) else . end)"
  done
  network
}
export MOCK_SUBNET_ID="$VNET/subnets/snet-apps"

echo "[test] 1. An untouched installation reports nothing, one without a record says so"
installed; run 0 --dry-run
has "Changes made by hand since the last installation or update: none found"
hasnt "FDAI_MANUAL_CHANGE_JSON="
edit 'map(del(.tags))'; run 0 --dry-run
change info no_baseline rg-fdai-mock
nothing_written "dry-run"

echo "[test] 2. Changed settings are named without their values, and the update says that it keeps them"
installed
edit 'map(if .name == "ca-custom-core" then .properties.latestRevisionName = "rev-009" | .tags.owner = "team"
    | .properties.template.scale = {minReplicas: 2, maxReplicas: 5}
    | .properties.template.containers[0].env = [{name: "FDAI_REGION", value: "s3cret-value"}, {name: "EXTRA", value: "s3cret-extra"}]
    | .properties.template.containers[0].resources.memory = "2Gi"
  elif .name == "ca-custom-web" then .properties.configuration.ingress.ipSecurityRestrictions = [{action: "Allow", ipAddressRange: "192.0.2.0/24"}] else . end)'
run 0 --dry-run
for c in env_added env_removed env_changed scale_changed resources_changed tags_added; do change keep "$c" ca-custom-core; done
change keep config_changed ca-custom-web
has "[KEEP] ca-custom-core: settings were added: EXTRA. The update keeps this."
has "the number of replicas was changed (1-2 -> 2-5)"
hasnt "s3cret"

echo "[test] 3. Another image is replaced, or kept when this update does not touch the app"
installed
edit 'map(if .name == "ca-custom-ops" then .properties.latestRevisionName = "rev-007" | .properties.template.containers[0].image = "custacr123.azurecr.io/fdai-operator-service:1.1.0" else . end)'
run 0 --dry-run
change replace image_changed ca-custom-ops
has "fdai-operator-service:1.2.0 -> fdai-operator-service:1.1.0"
run 0 --dry-run --only console-v1 --allow-skew
change keep image_changed ca-custom-ops

echo "[test] 4. A stopped app and a stopped revision start again before the images and the database"
installed
edit 'map(if .name == "ca-custom-ops" then .properties.runningStatus = "Stopped" else . end)'
MOCK_STOPPED_REVISION=rev-001 run 0 --dry-run
change restore app_stopped ca-custom-ops
change restore revision_stopped ca-custom-core
nothing_written "dry-run"
MOCK_STOPPED_REVISION=rev-001 run 1 --yes
has "a stopped app could not be started. No image and no database was changed."
grep -q "^AZ: rest --method POST .*/containerApps/ca-custom-ops/start" "$MOCK_LOG" || grep -q "^AZ: containerapp revision activate" "$MOCK_LOG" || fail "nothing was started"
! grep -qE "^AZ: (containerapp update|containerapp job start|acr import)" "$MOCK_LOG" || fail "the update went on"
installed
MOCK_STOPPED_REVISION=rev-001 run 0 --yes --no-verify-live
start_line="$(grep -n -m1 "^AZ: containerapp revision activate" "$MOCK_LOG" | cut -d: -f1)"
job_line="$(grep -n -m1 "^AZ: containerapp job start" "$MOCK_LOG" | cut -d: -f1)"
[[ -n "$start_line" && -n "$job_line" && "$start_line" -lt "$job_line" ]] || fail "the revision must start before the migrations"

echo "[test] 5. A missing route, route table or peering stops the update and prints the repair"
installed; echo '{"routes":[]}' > "$STATE_DIR/route-table.json"
for mode in --dry-run --yes; do
  run 3 "$mode"
  change stop route_missing vnet-spoke
  has "az network route-table route create"; has '--next-hop-ip-address "10.1.0.4"'; has '-n "to-hub"'
  has "--accept-network-changes"
  nothing_written "$mode"
done
run 0 --dry-run --accept-network-changes
change keep route_missing vnet-spoke
installed; echo '{}' > "$STATE_DIR/subnet.json"; run 3 --dry-run
change stop route_detached vnet-spoke
has "az network vnet subnet update --ids"
installed; echo '[]' > "$STATE_DIR/peerings.json"; run 3 --dry-run
change stop peering_missing vnet-spoke
has 'az network vnet peering delete --subscription "'"$SUB"'" -g "rg-hub" --vnet-name "vnet-hub" -n "from-hub"'
has '--allow-gateway-transit true'
[[ "$(grep -c "^ *az network vnet peering create" "$OUT")" == 2 ]] || fail "both sides must be created"
installed; edit 'map(del(.tags))'; jq -c '.[0].peeringState = "Disconnected"' "$STATE_DIR/peerings.json" > "$STATE_DIR/p"; mv "$STATE_DIR/p" "$STATE_DIR/peerings.json"
run 3 --dry-run
change stop peering_disconnected vnet-spoke

echo "[test] 6. A changed next hop, a lock and a rejected private endpoint"
installed; sed -i 's/10.1.0.4/10.1.0.9/' "$STATE_DIR/route-table.json"; run 0 --dry-run
change keep route_changed vnet-spoke
installed
MOCK_LOCKS='[{"name":"freeze","level":"ReadOnly"},{"name":"nodelete","level":"CanNotDelete"}]' run 3 --yes
change stop lock_readonly rg-fdai-mock
hasnt "nodelete"; hasnt "--accept-network-changes"; nothing_written "lock"
MOCK_PRIVATE_ENDPOINTS='[{"name":"pep-kv","privateLinkServiceConnections":[{"privateLinkServiceConnectionState":{"status":"Rejected"}}]}]' run 3 --dry-run
change stop endpoint_disconnected pep-kv

echo "[test] 7. A successful update records what it leaves, reports every app, and marks its stages"
installed; run 0 --yes --no-verify-live
[[ "$(grep -c "^AZ: tag update .*fdai:baseline=v1;" "$MOCK_LOG")" == 3 ]] || fail "each app needs a record"
grep -q "^AZ: tag update --resource-id /apps/ca-custom-core .*fdai:baseline-route=10.1.0.4|to-hub.*fdai:baseline-hub=${HUB}" "$MOCK_LOG" || fail "Core must hold the network"
grep -q "^AZ: tag update .*fdai:baseline-tags=env " "$MOCK_LOG" || fail "the names of the other tags must be recorded"
[[ "$(grep -c '^FDAI_RUN_FACT_JSON=.*"group":"apps"' "$OUT")" == 3 ]] || fail "the final state of each app is missing"
for stage in inspect release plan images database rollout settings verify; do
  has "FDAI_STAGE_START=${stage}"; has "FDAI_STAGE_DONE=${stage}"
done

echo "[test] 8. A failed update still reports what runs now, and records nothing"
installed; MOCK_ACA_REV_FAILED=1 MOCK_ACA_ASYNC_LAG_CALLS=99 run 4 --yes --no-verify-live
grep -q '^FDAI_RUN_FACT_JSON=.*"group":"apps"' "$OUT" || fail "the final state is missing after a failure"
! grep -q "^AZ: tag update .*fdai:baseline=v1;" "$MOCK_LOG" || fail "a failed run must not replace the record"

echo "[test] 9. A preview tells how to back up a database in a container, without its password, and names the versions"
write_aca_list "custacr123.azurecr.io/fdai-core-control-plane:1.2.0" "custacr123.azurecr.io/fdai-operator-service:1.2.0" "custacr123.azurecr.io/fdai-console-v1:1.2.0"
run 0 --dry-run
hasnt "no automatic backup"
jq '. + [{name: "ca-pg", location: "koreacentral", properties: {environmentId: "/env/1", provisioningState: "Succeeded", template: {containers: [{image: "custacr123.azurecr.io/fdai-pgvector:pg16",
  env: [{name: "POSTGRES_USER", value: "fdaiadmin"}, {name: "POSTGRES_PASSWORD", secretRef: "pg-password"}, {name: "POSTGRES_DB", value: "fdai"}]}]}}}]' \
  "$MOCK_ACA_LIST" > "$TMPDIR_TEST/aca.new" && mv "$TMPDIR_TEST/aca.new" "$MOCK_ACA_LIST"
run 0 --dry-run
has "WARNING: the database 'ca-pg' has no automatic backup. Make one before the update: az containerapp exec -g rg-fdai-mock -n ca-pg --command \"pg_dump -U fdaiadmin -d fdai"
hasnt "pg-password"
has "    version  : 1.2.0 -> "

echo "[test] PASS: changes made by hand are found, explained and handled before the first change."
