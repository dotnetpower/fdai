#!/usr/bin/env bash
# Synthetic mock regression suite for the search for changes made by hand (lib/manual-changes.sh) in
# update-console-azure.sh: what is found, what the update does with it, and what the next run compares with.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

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
MOCK_GROUP_TAGS='{"fdai:managed":"true","cost-center":"one"}' run 0 --dry-run
change keep tags_added rg-fdai-mock
has "rg-fdai-mock: tags were removed: env."
hasnt "template_changed"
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

echo "[test] 5. A stopped database is named with the command that starts it, cannot be checked, and starts first"
database() { sed -n 's/^FDAI_DATABASE_JSON=//p' "$OUT" | tail -n 1 | jq -e "$1" >/dev/null || fail "the database report does not match: $1"; }
stopped_database() {
  installed
  edit 'map(if .name == "ca-custom-ops" then .properties.runningStatus = "Stopped" else . end)
    + [.[0] | .name = "pg" | .id = "/apps/pg" | .tags = {} | .properties.runningStatus = "Stopped" | .properties.template.containers[0].image = "custacr123.azurecr.io/fdai-pgvector:1.2.0"]'
}
stopped_database
run 0 --dry-run
change restore app_stopped pg
database '.mode == "plan" and .result == "not_checked" and .stopped and (.start_command | startswith("az rest --method post --url \"https://") and contains("/containerApps/pg/start?")) and (.backup_command | contains("-n pg "))'
nothing_written "dry-run"
run 3 --dry-run --check-database
database '.mode == "check" and .result == "blocked" and .reason == "stopped" and .stopped'
has "the database app 'pg' is stopped, so its data cannot be checked. Nothing was changed."
nothing_written "check"
run 1 --yes
grep -m1 "/start?" "$MOCK_LOG" | grep -q "/containerApps/pg/start" || fail "the database must start before the other apps"

echo "[test] PASS: changes made by hand are found, explained and handled before the first change."
