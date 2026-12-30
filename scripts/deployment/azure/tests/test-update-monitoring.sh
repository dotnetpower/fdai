#!/usr/bin/env bash
# Synthetic mock regression suite for update-console-azure.sh: mandatory monitoring and stopped clusters. Continues the numbers of
# test-update-console-azure.sh and runs beside it.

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
export FDAI_ALLOW_UNSIGNED_UPDATE_CATALOG=1
export FDAI_SKIP_M365_MAIL_APP=1
export FDAI_SKIP_MAIL_LOGIC_APP=1

# --- Tests 50-55: mandatory monitoring and stopped AKS clusters ---
MM_OFF='[{"name":"FDAI_MANDATORY_MONITORING_ENABLED","value":"false"},{"name":"FDAI_MANDATORY_SCHEDULER_ENABLED","value":"false"}]'
MM_ON='[{"name":"FDAI_MANDATORY_MONITORING_ENABLED","value":"true"},{"name":"FDAI_MANDATORY_SCHEDULER_ENABLED","value":"true"}]'
MM_REF='[{"name":"FDAI_MANDATORY_SCHEDULER_ENABLED","secretRef":"x"}]'
MM_SET="FDAI_MANDATORY_MONITORING_ENABLED=true FDAI_MANDATORY_SCHEDULER_ENABLED=true"
MM_BASE=(--skip-openai-access --skip-observer-access)
export FDAI_ACA_READBACK_MAX_ATTEMPTS=2 FDAI_ACA_READBACK_INTERVAL_SECS=0
core_env() {
  jq --argjson e "$1" 'map(if .name == "ca-custom-core" then .properties.template.containers[0].env = $e else . end)' "$MOCK_ACA_LIST" > "$MOCK_ACA_LIST.tmp"
  mv "$MOCK_ACA_LIST.tmp" "$MOCK_ACA_LIST"
}
k8s_old_images() {
  local c
  for c in core-control-plane operator-service console-v1; do printf '%s' "custacr123.azurecr.io/fdai-${c}:1.2.0" > "$STATE_DIR/k8s_fdai-${c}"; done
}
mm_unset() { ! grep -q "FDAI_MANDATORY" "$MOCK_LOG" || oai_fail "$1"; }

echo "[test] 50. ACA: missing mandatory monitoring is reported and never changed without the option"
old_images; core_env '[]'
oai_run 0 "${MM_BASE[@]}" --dry-run
oai_has "Monitoring       : NOT RUNNING"
oai_has "run the update again with --enable-mandatory-monitoring"
oai_run 0 "${MM_BASE[@]}" --yes
grep -B1 "READY: updated" "$TMPDIR_TEST/oai.out" | grep -q "WARNING: mandatory monitoring does not run" || oai_fail "the warning must be repeated before READY"
mm_unset "the update must not change the setting by itself"
current_images; core_env '[]'
oai_run 0 "${MM_BASE[@]}"
oai_has "No changes needed"
oai_has "WARNING: mandatory monitoring does not run"

echo "[test] 51. ACA: --enable-mandatory-monitoring needs approval, then changes only Core, also when images are current"
oai_run 0 "${MM_BASE[@]}" --enable-mandatory-monitoring --dry-run
oai_has "mandatory monitoring change required"
mm_unset "dry-run must not change the setting"
oai_run 2 "${MM_BASE[@]}" --enable-mandatory-monitoring
mm_unset "the change needs approval"
printf '%s' "custacr123.azurecr.io/fdai-core-control-plane@${DG_CORE}" > "$STATE_DIR/img_ca-custom-core"
oai_run 0 "${MM_BASE[@]}" --enable-mandatory-monitoring --yes
grep -q "containerapp update .*-n ca-custom-core .*--set-env-vars ${MM_SET} " "$MOCK_LOG" || oai_fail "Core setting was not applied"
[[ "$(grep -c "containerapp update" "$MOCK_LOG")" -eq 1 ]] || oai_fail "only Core may change"
oai_has "ready with mandatory monitoring turned on"
old_images; core_env '[]'
printf '%s' "custacr123.azurecr.io/fdai-core-control-plane:1.2.0" > "$STATE_DIR/img_ca-custom-core"
oai_run 0 "${MM_BASE[@]}" --only console-v1 --allow-skew --enable-mandatory-monitoring --yes
! grep -q "containerapp update .*-n ca-custom-core .*--image" "$MOCK_LOG" || oai_fail "Core's image must stay when Core is not selected"

echo "[test] 52. An explicit opt-out is preserved; a running or referenced setting is left alone"
old_images; core_env "$MM_OFF"
oai_run 0 "${MM_BASE[@]}" --yes
oai_has "Monitoring       : off by choice"
mm_unset "an opt-out must be preserved"
! grep -q "WARNING: mandatory monitoring" "$TMPDIR_TEST/oai.out" || oai_fail "an opt-out is not a warning"
core_env '[{"name":"FDAI_MANDATORY_MONITORING_ENABLED","value":""},{"name":"FDAI_MANDATORY_SCHEDULER_ENABLED","value":"true"}]'
oai_run 0 "${MM_BASE[@]}" --dry-run
oai_has "Monitoring       : off by choice"
core_env "$MM_ON"
oai_run 0 "${MM_BASE[@]}" --enable-mandatory-monitoring --yes
oai_has "Monitoring       : on"
mm_unset "nothing to change when it already runs"
core_env "$MM_REF"
oai_run 0 "${MM_BASE[@]}" --dry-run
oai_has "Monitoring       : not checked (Core reads the setting from a secret or ConfigMap)"
oai_run 2 "${MM_BASE[@]}" --enable-mandatory-monitoring --yes
mm_unset "a referenced setting must not be overwritten"

echo "[test] 53. A failed change restores the setting that was in effect and says so before READY"
old_images; core_env '[]'
MOCK_FAIL_MONITORING=1 FDAI_AZ_RETRY_MAX=1 oai_run 0 "${MM_BASE[@]}" --enable-mandatory-monitoring --yes
grep -q -- "--set-env-vars FDAI_MANDATORY_MONITORING_ENABLED=true FDAI_MANDATORY_SCHEDULER_ENABLED=false " "$MOCK_LOG" || oai_fail "previous setting was not restored"
grep -B1 "READY: updated" "$TMPDIR_TEST/oai.out" | grep -q "was NOT turned on" || oai_fail "the failure must be repeated before READY"

echo "[test] 54. AKS: monitoring is reported, enabled on request, and an opt-out is preserved"
k8s_old_images
MOCK_MODE=aks oai_run 0 "${MM_BASE[@]}" --yes
oai_has "Monitoring       : NOT RUNNING"
mm_unset "the update must not change the setting by itself"
k8s_old_images
MOCK_MODE=aks oai_run 0 "${MM_BASE[@]}" --enable-mandatory-monitoring --yes
grep -q "KUBECTL: -n fdai set env deployment/fdai-core-control-plane ${MM_SET}" "$MOCK_LOG" || oai_fail "Core setting was not applied"
k8s_old_images
MOCK_MODE=aks MOCK_K8S_CORE_ENV="$MM_OFF" oai_run 0 "${MM_BASE[@]}" --yes
oai_has "Monitoring       : off by choice"
mm_unset "an opt-out must be preserved"

echo "[test] 55. A stopped AKS cluster ends update and rollback with the start command, before any change"
for args in "--dry-run" "--runtime aks --yes"; do
  # shellcheck disable=SC2086
  MOCK_MODE=aks MOCK_AKS_POWER=Stopped oai_run 2 $args
  oai_has "AKS cluster 'aks-fdai-mock' is stopped"
  oai_has 'az aks start --resource-group "rg-fdai-mock" --name "aks-fdai-mock" --subscription "11111111-2222-3333-4444-555555555555"'
  ! grep -qE "^KUBECTL|get-credentials|AZ: aks start" "$MOCK_LOG" || oai_fail "a stopped cluster must not be used or started"
done
AKS_SNAPSHOT="$(grep -l '"runtime": "aks"' "$FDAI_STATE_HOME"/update-snapshots/*.json | head -1)"
[[ -n "$AKS_SNAPSHOT" ]] || oai_fail "no AKS snapshot to test"
MOCK_MODE=aks MOCK_AKS_POWER=Stopped oai_run 2 --rollback "$AKS_SNAPSHOT" --yes
oai_has "az aks start"

echo "[test] PASS: the monitoring checks passed."
