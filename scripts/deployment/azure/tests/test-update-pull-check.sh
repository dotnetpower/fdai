#!/usr/bin/env bash
# Mock suite for what update-console-azure.sh tries before it changes anything: the firewall behind the default route
# runs, and Azure can get an image through the network of the apps (lib/pull-check.sh).

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)"
SCRIPTS_DIR="$ROOT/scripts/deployment/azure"
TMPDIR_TEST="$(mktemp -d)"
trap 'rm -rf "${TMPDIR_TEST:?}"' EXIT
# shellcheck source=update-console-mocks.sh
source "$(dirname "${BASH_SOURCE[0]}")/update-console-mocks.sh"
write_catalog "2099-01-01T00:00:00Z" "$MOCK_CATALOG_FILE"
export FDAI_ALLOW_UNSIGNED_UPDATE_CATALOG=1 FDAI_SKIP_M365_MAIL_APP=1 FDAI_SKIP_MAIL_LOGIC_APP=1
export FDAI_ACA_READBACK_MAX_ATTEMPTS=2 FDAI_ACA_READBACK_INTERVAL_SECS=0 FDAI_ACA_RETRY_DELAY=0 FDAI_DB_LOG_DELAY=0 FDAI_PULL_POLL_DELAY=0
# shellcheck source=update-manual-changes-mocks.sh
source "$(dirname "${BASH_SOURCE[0]}")/update-manual-changes-mocks.sh"

FW="/subscriptions/$SUB/resourceGroups/rg-hub/providers/Microsoft"
export MOCK_LBS MOCK_NICS
MOCK_LBS="$(jq -cn --arg n "$FW.Network/networkInterfaces/nic-fw/ipConfigurations/ip1" \
  '[{name: "lb-fw", frontendIPConfigurations: [{privateIPAddress: "10.1.0.4"}], backendAddressPools: [{backendIPConfigurations: [{id: $n}]}]}]')"
MOCK_NICS="$(jq -cn --arg n "$FW.Network/networkInterfaces/nic-fw" --arg v "$FW.Compute/virtualMachines/vm-fw" \
  '[{id: $n, virtualMachine: {id: $v}, ipConfigurations: [{privateIPAddress: "10.1.0.5"}]}]')"
pull() { # pull <jq condition>: the last result for the Hub
  sed -n 's/^FDAI_PULL_JSON=//p' "$OUT" | tail -n 1 | jq -e "$1" >/dev/null || fail "result does not match: $1"
}
called() { grep -qE -- "$1" "$MOCK_LOG" || fail "not called: $1"; }
not_called() { ! grep -qE -- "$1" "$MOCK_LOG" || fail "called: $1"; }
ready() { # an installation whose apps get their images with an identity
  installed
  edit 'map(.properties.configuration.registries = [{server: "custacr123.azurecr.io", identity: "/id/pull"}])'
  local app config # the record of the last run must fit
  for app in ca-custom-core ca-custom-ops ca-custom-web; do
    config="$( (source "$SCRIPTS_DIR/lib/az-common.sh"; source "$SCRIPTS_DIR/lib/manual-changes.sh"; jq -c --arg n "$app" '.[] | select(.name == $n)' "$MOCK_ACA_LIST" | _fdai_mc_aca_config) )"
    edit "map(if .name == \"$app\" then .tags[\"fdai:baseline\"] |= sub(\";[^;]*\$\"; \";${config}\") else . end)"
  done
  rm -f "${STATE_DIR:?}/pull_puts" "${STATE_DIR:?}/pull_job.json" "${STATE_DIR:?}/job_exists" "${STATE_DIR:?}/job_puts" "${STATE_DIR:?}/last_job.json"
}
good=$'FDAI_PULL_HOST=login.microsoftonline.com 6 6\nFDAI_PULL_HOST=management.azure.com 6 6\nFDAI_PULL_DONE'

echo "[test] 1. A stopped firewall ends a check and an update before the first change and prints how to start it"
for mode in --dry-run --yes; do
  ready; MOCK_VM_STATE=PowerState/deallocated run 3 "$mode"
  change stop firewall_stopped 10.1.0.4
  has "ERROR: the firewall 10.1.0.4 does not run"
  has "az vm start --ids \"$FW.Compute/virtualMachines/vm-fw\""
  nothing_written "$mode"
done
ready; run 0 --dry-run
hasnt "firewall_"
# A machine that holds the address itself, without a load balancer.
ready; MOCK_LBS='[]' MOCK_NICS="$(jq -c '.[0].ipConfigurations[0].privateIPAddress = "10.1.0.4"' <<<"$MOCK_NICS")" MOCK_VM_STATE=PowerState/stopped run 3 --dry-run
change stop firewall_stopped 10.1.0.4
# What cannot be read is said, and never counts as running.
ready; MOCK_LBS='[]' MOCK_NICS='[]' run 0 --dry-run
change info firewall_unknown vnet-spoke

echo "[test] 2. A check that did not try the network says so and changes nothing"
ready; run 0 --dry-run
pull '.result == "not_checked" and .reason == "not_asked" and .firewall == "10.1.0.4"'
nothing_written "preview"
run 2 --yes --check-pull

echo "[test] 3. The check starts one job with the identity and an image of the apps, and deletes it"
ready; MOCK_PULL_LOG="$good" run 0 --dry-run --check-pull
pull '.result == "ok" and .reason == "" and (.hosts | length) == 2 and .attempts == 1'
has "FDAI_STAGE_DONE=network"
jq -e '.identity.userAssignedIdentities["/id/pull"] and .properties.configuration.registries == [{server: "custacr123.azurecr.io", identity: "/id/pull"}]
  and .properties.template.containers[0].image == "custacr123.azurecr.io/fdai-console-v1:1.2.0"
  and (.properties.template.containers[0].env[0].value | contains("login.microsoftonline.com") and contains(".login.microsoft.com") and contains("management.azure.com"))' \
  "$STATE_DIR/pull_job.json" >/dev/null || fail "the job is not like the apps"
called "containerapp job delete .*caj-fdai-update-pull"
not_called "acr import|containerapp update|containerapp job delete .*migrate"
# The job ended well, but Azure did not show its output: the image counts, the addresses stay unknown.
ready; FDAI_PULL_LOG_TRIES=1 run 0 --dry-run --check-pull
pull '.result == "ok" and .reason == "hosts_unread" and .hosts == []'

echo "[test] 4. A connection that is lost now and then is shown, and does not count as good"
ready; MOCK_PULL_LOG="${good/login.microsoftonline.com 6/login.microsoftonline.com 4}" run 0 --dry-run --check-pull
pull '.result == "unstable" and .hosts[0] == {host: "login.microsoftonline.com", ok: 4, tries: 6}'
has "WARNING: the network of the apps lost connections during the check (firewall 10.1.0.4): login.microsoftonline.com (2 of 6 tries)"
# An address that never answers is another finding. A lost connection next to it counts more.
ready; MOCK_PULL_LOG="${good/management.azure.com 6/management.azure.com 0}" run 0 --dry-run --check-pull
pull '.result == "blocked" and .hosts[1] == {host: "management.azure.com", ok: 0, tries: 6}'
has "WARNING: Azure got the image, but the apps never reached management.azure.com through the firewall 10.1.0.4. Allow TCP 443"
hasnt "lost connections"
ready; MOCK_PULL_LOG=$'FDAI_PULL_HOST=login.microsoftonline.com 3 6\nFDAI_PULL_HOST=management.azure.com 0 6\nFDAI_PULL_DONE' run 0 --dry-run --check-pull
pull '.result == "unstable"'
ready; MOCK_PULL_LOG="$good" MOCK_PULL_PUT_ERROR="unable to pull image x" MOCK_PULL_PUT_OK_AT=3 run 0 --dry-run --check-pull
pull '.result == "unstable" and .attempts == 3'

echo "[test] 5. A blocked network ends the check and names the address"
timeout='Bad Request({"error":{"code":"WebhookValidationTimeout","message":"Validation of container app creation/update timed out, which might be caused by required network access being blocked."}})'
ready; MOCK_PULL_PUT_ERROR="$timeout" run 3 --dry-run --check-pull
pull '.result == "failed" and .reason == "pull" and .attempts == 2'
has "failed to connect to login.microsoftonline.com through the firewall 10.1.0.4"
[[ "$(wc -l < "$STATE_DIR/pull_puts")" == 2 ]] || fail "a timeout of minutes is repeated once"
called "containerapp job delete .*caj-fdai-update-pull"
ready; MOCK_PULL_STATUS=Failed run 3 --dry-run --check-pull
pull '.result == "failed"'
ready; MOCK_PULL_PUT_ERROR="(AuthorizationFailed) no write access" run 3 --dry-run --check-pull
pull '.result == "failed" and .reason == "job"'
hasnt "failed to connect to"

echo "[test] 6. An update tries every new image before the database, and stops without a change"
ready; MOCK_PULL_PUT_ERROR="$timeout" run 1 --yes
has "No app and no database was changed."
not_called "containerapp update|containerapp job start|PUT .*jobs/caj-fdai-update-migrate"
ready; run 0 --yes --no-verify-live
jq -e '[.properties.template.containers[].image | split("/")[1] | split("[:@]"; "")[0]] | sort == ["fdai-console-v1", "fdai-core-control-plane", "fdai-operator-service", "fdai-pg-migrator"]' \
  "$STATE_DIR/pull_job.json" >/dev/null || fail "every new image must be tried"
[[ "$(grep -n 'FDAI_PULL_JSON=' "$OUT" | cut -d: -f1)" -lt "$(grep -n 'FDAI_STAGE_START=database' "$OUT" | cut -d: -f1)" ]] || fail "the images come before the database"

echo "[test] 7. Without an identity for the registry nothing is guessed"
installed; edit 'map(del(.identity) | del(.properties.configuration.registries))'; run 0 --dry-run --check-pull
pull '.result == "not_checked" and .reason == "no_image"'

echo "[test] PASS: the firewall and the network of the apps are tried before the first change."
