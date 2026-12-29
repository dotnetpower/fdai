#!/usr/bin/env bash
# Synthetic mock regression suite for the search for changes made by hand (lib/manual-changes.sh) in
# update-console-azure.sh: the network, locks, the record of a run and
# the final state. Continues the numbers of test-update-manual-changes.sh.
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
# shellcheck source=update-manual-changes-mocks.sh
source "$(dirname "${BASH_SOURCE[0]}")/update-manual-changes-mocks.sh"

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
grep -q "^AZ: tag update .*fdai:baseline-tags=env .*fdai:baseline-group-tags=env,fdai:managed" "$MOCK_LOG" || fail "the names of the other tags must be recorded"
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

echo "[test] 10. An image that is known only by its digest has the recorded version, so a downgrade is noticed"
installed
edit 'map(if .name == "ca-custom-core" then .properties.template.containers[0].image = "custacr123.azurecr.io/fdai-core-control-plane@sha256:'"$(printf 'e%.0s' {1..64})"'" | .tags["fdai:baseline"] |= sub(";1.2.0;"; ";99.0.0;") else . end)'
run_any() { bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --dry-run > "$OUT" 2>&1 || true; }
run_any
has "    version  : 99.0.0 -> "
grep -A1 -F "core-control-plane" "$OUT" | grep -q "DOWNGRADE" || fail "the downgrade must be noticed"

echo "[test] 11. Behind a firewall a refused image pull names the sign-in address, and only then"
refused='Bad Request({"error":{"message":"Invalid value: x: unable to pull image using Managed identity y for registry z"}})'
named="failed to connect to login.microsoftonline.com through the firewall 10.1.0.4"
installed; rm -f "$STATE_DIR/job_puts"
MOCK_JOB_PUT_ERROR="$refused" MOCK_JOB_PUT_OK_AT=99 FDAI_ACA_RETRY_DELAY=0 run 1 --yes
has "ERROR: Azure Container Apps could not pull the image, most likely because it $named"
has "(attempt 1/5; the firewall 10.1.0.4 may block login.microsoftonline.com, or"
[[ "$(grep -m1 '^ERROR:' "$OUT")" == *"$named"* ]] || fail "the address must be the first error, because the Hub shows that one"
! grep -q "^AZ: containerapp update" "$MOCK_LOG" || fail "no app may change after a refused migration job"
# The firewall opens during the attempts: the update goes on, and no address counts as blocked.
installed; rm -f "$STATE_DIR/job_puts"
MOCK_JOB_PUT_ERROR="$refused" FDAI_ACA_RETRY_DELAY=0 run 0 --yes --no-verify-live
hasnt "failed to connect to"
installed; echo '{"routes":[]}' > "$STATE_DIR/route-table.json"; edit 'map(del(.tags))'; rm -f "$STATE_DIR/job_puts"
MOCK_JOB_PUT_ERROR="$refused" MOCK_JOB_PUT_OK_AT=99 FDAI_ACA_RETRY_DELAY=0 run 1 --yes
hasnt "login.microsoftonline.com"

echo "[test] 12. An app whose new image Azure refused never changed, so nothing is sent again and the way back is complete"
expired="Failed to provision revision for container app 'ca-custom-web'. Error details: Operation expired."
for refuse_error in "$refused" "$expired" ""; do # Azure answers at once with a reason, or marks the app as failed later without one
  installed; rm -f "$STATE_DIR"/refused_*; : > "$MOCK_LOG"
  MOCK_REFUSE_APP=ca-custom-web MOCK_REFUSE_ERROR="$refuse_error" FDAI_AZ_RETRY_ATTEMPTS=1 run 1 --yes
  has "$named"
  [[ -z "$refuse_error" ]] || grep -Fxq "ERROR: $refuse_error" "$OUT" || fail "the words of Azure are missing"
  hasnt "| Running"
  has "ROLLBACK: console-v1 (ca-custom-web) never left revision rev-001 with custacr123.azurecr.io/fdai-console-v1:1.2.0; nothing to restore."
  has "ROLLBACK completed and verified."
  [[ "$(grep -c "^AZ: containerapp update .*-n ca-custom-web --image" "$MOCK_LOG")" -eq 1 ]] || fail "the app must not get its old image again"
done
rm -f "$STATE_DIR"/refused_*

echo "[test] 13. An app that names a refused image is judged by the image that runs, so the next update replaces it"
installed
edit 'map(if .name == "ca-custom-web" then .properties.provisioningState = "Failed" | .properties.template.containers[0].image = "custacr123.azurecr.io/fdai-console-v1:REFUSED-1.10.0" else . end)'
run 0 --dry-run
has "    current  : custacr123.azurecr.io/fdai-console-v1:1.2.0"
hasnt "REFUSED"

echo "[test] PASS: network changes, locks, records and the final state are handled."
