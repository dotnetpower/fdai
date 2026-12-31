#!/usr/bin/env bash
# Synthetic mock regression suite for update-console-azure.sh: runtimes, rollback, jobs and sign-in. Continues the numbers of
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

# --- Test 23: Full-private ACA detected via env.vnetConfiguration.internal==true even when ingress.external==true ---
echo "[test] 23. Full-private ACA detected via environment internal=true (no external curl rollback)"
write_aca_list \
  "custacr123.azurecr.io/fdai-core-control-plane:1.2.0" \
  "custacr123.azurecr.io/fdai-operator-service:1.2.0" \
  "custacr123.azurecr.io/fdai-console-v1:1.2.0" 0 true
: > "$MOCK_LOG"
MOCK_ACA_ENV_INTERNAL="true" MOCK_HEALTH_CODE="000" \
  bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --only console-v1 --allow-skew --skip-migrations --yes >/dev/null
grep -q "containerapp env show --ids /env/1" "$MOCK_LOG"
! grep -q "fdai-console-v1:1.2.0" "$MOCK_LOG"

# --- Test 24: Missing fdai-database-url secret fails closed in run_aca_migration_job ---
echo "[test] 24. Unreadable fdai-database-url secret fails closed before rollout"
if MOCK_EMPTY_DB_SECRET="1" bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --only console-v1 --allow-skew --yes 2>/dev/null; then
  echo "FAIL: unreadable fdai-database-url secret must fail closed" >&2
  exit 1
fi

# --- Test 25: a failed import into a private registry stops before any change and never opens it ---
echo "[test] 25. Failed import into a private registry changes nothing and names the fix"
: > "$MOCK_LOG"
if import_out="$(MOCK_ACR_PUBLIC="Disabled" MOCK_ACR_IMPORT_FAIL="1" \
  bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --yes 2>&1)"; then
  echo "FAIL: a failed import must stop the update" >&2
  exit 1
fi
grep -q "az acr update -g rg-fdai-mock -n custacr123 --allow-trusted-services true" <<<"$import_out"
! grep -qE "acr update|containerapp update|containerapp job start" "$MOCK_LOG"

# --- Test 26: rollback snapshot persisted 0600 under FDAI_STATE_HOME and job body via stdin ---
echo "[test] 26. Rollback snapshot persisted (0600) and migration job body sent via stdin (no temp file)"
write_aca_list \
  "custacr123.azurecr.io/fdai-core-control-plane@${DG_OLD}" \
  "custacr123.azurecr.io/fdai-operator-service@${DG_OLD}" \
  "custacr123.azurecr.io/fdai-console-v1@${DG_OLD}"
rm -f "$FDAI_STATE_HOME"/update-snapshots/*.json
: > "$MOCK_LOG"
upd_out="$(MOCK_HEALTH_CODE=200 bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --yes 2>&1)"
snap="$(ls -1 "$FDAI_STATE_HOME"/update-snapshots/*.json | head -n 1)"
[[ -n "$snap" && -f "$snap" ]] || { echo "FAIL: snapshot not persisted" >&2; exit 1; }
[[ "$(stat -c '%a' "$snap")" == "600" ]] || { echo "FAIL: snapshot must be 0600" >&2; exit 1; }
jq -e '.schema == "fdai.update-snapshot.v1" and (.entries | length) == 3 and (.pitr_restore_point | length) > 0' "$snap" >/dev/null
grep -q "Rollback snapshot saved: ${snap}" <<<"$upd_out"
! grep -q "BODY_FILE_USED" "$MOCK_LOG"
jq -e '.properties.configuration.secrets[0].value == "postgresql://user:pass@pg:5432/fdai"' "$STATE_DIR/last_job.json" >/dev/null
grep -q "fdai-ledger-migrate" "$STATE_DIR/last_job.json"

echo "[test] 26b. A migration job whose image pull was refused is sent and started again, any other refusal stops at once"
: > "$MOCK_LOG"; rm -f "$STATE_DIR"/job_{puts,starts}
MOCK_JOB_PUT_ERROR="Field 'image' is invalid with details: unable to pull image using Managed identity id" \
  MOCK_JOB_IMAGE_AT_START=3 FDAI_ACA_JOB_START_POLLS=1 FDAI_ACA_RETRY_DELAY=0 MOCK_HEALTH_CODE=200 \
  bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --yes >/dev/null 2>&1 \
  || { echo "FAIL: a refused image pull must be repeated" >&2; exit 1; }
[[ "$(wc -l < "$STATE_DIR/job_puts")" -eq 3 && "$(wc -l < "$STATE_DIR/job_starts")" -eq 3 ]]
[[ "$(grep -c "containerapp job stop " "$MOCK_LOG")" -eq 2 ]]
! grep -q "BODY_FILE_USED" "$MOCK_LOG"
: > "$MOCK_LOG"; rm -f "$STATE_DIR"/job_{puts,starts}
MOCK_JOB_PUT_ERROR="Conflict: Request specified that resource 'job' is new, but resource already exists. This may be due to a pending delete operation, try again later." \
  MOCK_JOB_PUT_OK_AT=2 FDAI_ACA_RETRY_DELAY=0 MOCK_HEALTH_CODE=200 \
  bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --yes >/dev/null 2>&1 \
  || { echo "FAIL: a job must be sent again while Azure still deletes the earlier one" >&2; exit 1; }
[[ "$(wc -l < "$STATE_DIR/job_puts")" -ge 2 ]]
: > "$MOCK_LOG"; rm -f "$STATE_DIR"/job_{puts,starts}
if put_out="$(MOCK_JOB_PUT_ERROR="(AuthorizationFailed) the client does not have authorization" FDAI_ACA_RETRY_DELAY=0 \
  bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --yes 2>&1)"; then
  echo "FAIL: a migration job that Azure refuses must stop the update" >&2
  exit 1
fi
grep -q "AuthorizationFailed" <<<"$put_out" && grep -q "Aborting before workload rollout" <<<"$put_out"
[[ "$(wc -l < "$STATE_DIR/job_puts")" -eq 1 && ! -f "$STATE_DIR/job_starts" ]]
! grep -q "containerapp update" "$MOCK_LOG"

# --- Test 27: --rollback <snapshot> restores previous images and verifies them ---
echo "[test] 27. --rollback restores snapshot images with readback verification"
: > "$MOCK_LOG"
rb_out="$(bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --rollback "$snap" --yes 2>&1)"
grep -q "ROLLBACK completed and verified" <<<"$rb_out"
grep -q "containerapp update -g rg-fdai-mock -n ca-custom-web --image custacr123.azurecr.io/fdai-console-v1@${DG_OLD}" "$MOCK_LOG"
grep -q "containerapp update -g rg-fdai-mock -n ca-custom-core --image custacr123.azurecr.io/fdai-core-control-plane@${DG_OLD}" "$MOCK_LOG"
grep -q "^AZ: tag update .*fdai:baseline=v1;.*;rollback;" "$MOCK_LOG" || { echo "FAIL: a rollback must be recorded, or the next update calls it a change made by hand" >&2; exit 1; }
if bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-other --rollback "$snap" --yes >/dev/null 2>&1; then
  echo "FAIL: rollback snapshot for a different RG must be refused" >&2
  exit 1
fi

# --- Test 28: rollback verification failure exits 4 (no || true masking) ---
echo "[test] 28. Unverifiable rollback exits with code 4"
jq '.entries[2].image = "custacr123.azurecr.io/fdai-console-v1:1.2.0"' "$snap" > "${snap%.json}-bad.json"
chmod 600 "${snap%.json}-bad.json"
set +e
MOCK_FAIL_APP="ca-custom-web" bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --rollback "${snap%.json}-bad.json" --yes >/dev/null 2>&1
rb_rc=$?
set -e
[[ "$rb_rc" -eq 4 ]] || { echo "FAIL: unverified rollback must exit 4 (got $rb_rc)" >&2; exit 1; }

# --- Test 29: jobs built from release images are updated with core (canary) ---
echo "[test] 29. ACA job running the core image is rolled out with the release"
write_aca_list \
  "custacr123.azurecr.io/fdai-core-control-plane@${DG_OLD}" \
  "custacr123.azurecr.io/fdai-operator-service@${DG_OLD}" \
  "custacr123.azurecr.io/fdai-console-v1@${DG_OLD}"
export MOCK_ACA_JOBS_FILE="$TMPDIR_TEST/jobs.json"
jq -cn --arg img "custacr123.azurecr.io/fdai-core-control-plane@${DG_OLD}" \
  '[{name:"caj-fdai-canary", properties:{template:{containers:[{name:"caj-fdai-canary", image:$img}]}}}]' > "$MOCK_ACA_JOBS_FILE"
: > "$MOCK_LOG"
MOCK_HEALTH_CODE=200 bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --skip-migrations --yes >/dev/null 2>&1
grep -q "containerapp job update -g rg-fdai-mock -n caj-fdai-canary --image custacr123.azurecr.io/fdai-core-control-plane@${DG_CORE} --container-name caj-fdai-canary" "$MOCK_LOG"

# --- Test 30: enterprise workload with no pinned digest fails closed (skew) unless --allow-skew ---
echo "[test] 30. Enterprise executor without a pinned release digest fails closed (exit 3)"
jq '. + [{name:"ca-fdai-executor", location:"koreacentral", properties:{environmentId:"/env/1", latestReadyRevisionName:"rev-001", template:{containers:[{name:"ca-fdai-executor", image:"custacr123.azurecr.io/fdai-isolated-executor:1.2.0"}]}}}]' "$MOCK_ACA_LIST" > "${MOCK_ACA_LIST}.ent"
mv "${MOCK_ACA_LIST}.ent" "$MOCK_ACA_LIST"
set +e
skew_out="$(bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --dry-run 2>&1)"
skew_rc=$?
set -e
[[ "$skew_rc" -eq 3 ]] || { echo "FAIL: unpinned enterprise workload must fail with exit 3 (got $skew_rc)" >&2; exit 1; }
grep -q "isolated-executor (app ca-fdai-executor)" <<<"$skew_out"
bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --dry-run --allow-skew >/dev/null 2>&1
unset MOCK_ACA_JOBS_FILE

# --- Test 31: region lookup failure fails closed (no koreacentral fallback) ---
echo "[test] 31. Resource-group/region read failure (429) fails closed"
set +e
MOCK_GROUP_SHOW_FAIL=1 FDAI_AZ_RETRY_ATTEMPTS=2 bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --dry-run >/dev/null 2>&1
region_rc=$?
set -e
[[ "$region_rc" -eq 1 ]] || { echo "FAIL: region read failure must exit 1 (got $region_rc)" >&2; exit 1; }
! grep -v "^ *#" "$SCRIPTS_DIR/update-console-azure.sh" | grep -q "koreacentral"

# --- Test 32: still-running AKS migration job is never deleted on timeout ---
echo "[test] 32. AKS migration timeout keeps the running Job and exits non-zero"
printf '%s' "custacr123.azurecr.io/fdai-core-control-plane:1.2.0" > "$STATE_DIR/k8s_fdai-core-control-plane"
printf '%s' "custacr123.azurecr.io/fdai-operator-service:1.2.0" > "$STATE_DIR/k8s_fdai-operator-service"
printf '%s' "custacr123.azurecr.io/fdai-console-v1:1.2.0" > "$STATE_DIR/k8s_fdai-console-v1"
rm -f "$STATE_DIR/k8s_job_applied"
: > "$MOCK_LOG"
set +e
MOCK_MODE="aks" MOCK_K8S_JOB_STATE=running FDAI_MIGRATION_TIMEOUT_SECS=1 \
  bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --yes >/dev/null 2>&1
mig_rc=$?
set -e
[[ "$mig_rc" -ne 0 ]] || { echo "FAIL: AKS migration timeout must exit non-zero" >&2; exit 1; }
grep -q "apply -f -" "$MOCK_LOG"
! grep -q "delete job fdai-update-migrate" <(sed -n '/apply -f -/,$p' "$MOCK_LOG")
! grep -q "set image" "$MOCK_LOG"
rm -f "$STATE_DIR/k8s_job_applied"

# --- Test 33: AKS core-only update runs live health via service proxy ---
echo "[test] 33. AKS live health check (service proxy) runs for core-only update and rolls back on failure"
: > "$MOCK_LOG"
set +e
hc_out="$(MOCK_MODE="aks" MOCK_K8S_HEALTH_FAIL=1 FDAI_LIVE_PROBE_ATTEMPTS=1 \
  bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --only core-control-plane --allow-skew --skip-migrations --yes 2>&1)"
hc_rc=$?
set -e
[[ "$hc_rc" -ne 0 ]] || { echo "FAIL: failing AKS live health must exit non-zero" >&2; exit 1; }
grep -q "live health check failed for AKS service .fdai-core-control-plane.*portforward" <<<"$hc_out"
grep -q "get --raw /api/v1/namespaces/fdai/services/fdai-core-control-plane:8080/proxy/healthz" "$MOCK_LOG"
grep -q "set image deployment/fdai-core-control-plane core-control-plane=custacr123.azurecr.io/fdai-core-control-plane:1.2.0" "$MOCK_LOG"

# --- Test 34: a network policy that blocks the API-server proxy does not fail a healthy update ---
echo "[test] 34. AKS live health falls back to a forwarded port when a network policy blocks the service proxy"
: > "$MOCK_LOG"
fwd_out="$(MOCK_MODE="aks" MOCK_K8S_HEALTH_FAIL=1 MOCK_K8S_FORWARD_OK=1 FDAI_LIVE_PROBE_ATTEMPTS=1 \
  bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --only core-control-plane --allow-skew --skip-migrations --yes 2>&1)" \
  || { echo "FAIL: a healthy service behind a network policy must not fail the update" >&2; echo "$fwd_out" >&2; exit 1; }
grep -q "port-forward --address 127.0.0.1 svc/fdai-core-control-plane :8080" "$MOCK_LOG"
grep -q "Live health verified for service fdai-core-control-plane" <<<"$fwd_out"
! grep -q "ROLLBACK" <<<"$fwd_out"

# --- Test 35: Dry-run detects corrupted 270-char Easy Auth secret, disabled ID token, missing redirect & IP CIDR ---
echo "[test] 35. Dry-run preflight detects corrupted Easy Auth secret, enableIdTokenIssuance=false, missing redirect, and IP CIDR"
write_aca_list \
  "custacr123.azurecr.io/fdai-core-control-plane:1.2.0" \
  "custacr123.azurecr.io/fdai-operator-service:1.2.0" \
  "custacr123.azurecr.io/fdai-console-v1:1.2.0"
jq '(.[2].properties.configuration.ingress.ipSecurityRestrictions) = [{"name":"allow-cidr-1","ipAddressRange":"203.0.113.5/32","action":"Allow"}]' "$MOCK_ACA_LIST" > "${MOCK_ACA_LIST}.ip"
mv "${MOCK_ACA_LIST}.ip" "$MOCK_ACA_LIST"
printf 'WARNING: The output includes credentials that you must protect.\ncorrupted-secret-value' > "$STATE_DIR/corrupted_secret.txt"
: > "$MOCK_LOG"
dry_auth_out="$(MOCK_EASY_AUTH=1 MOCK_ENTRA_SECRET_FILE="$STATE_DIR/corrupted_secret.txt" \
  MOCK_ID_TOKEN_ISSUANCE=false MOCK_APP_REDIRECTS_JSON='[]' \
  bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --dry-run)"
grep -q "Auth / Easy Auth : REPAIR REQUIRED" <<<"$dry_auth_out"
grep -q "corrupted or rejected by Entra" <<<"$dry_auth_out"
grep -q "enableIdTokenIssuance=false" <<<"$dry_auth_out"
grep -q "missing redirect URI" <<<"$dry_auth_out"
grep -q "Ingress IP Rules : 203.0.113.5/32" <<<"$dry_auth_out"
! grep -q "AUTH_SECRET_PATCHED\|ENTRA_APP_PATCHED\|REV_RESTARTED" "$MOCK_LOG"

# --- Test 36: Live upgrade auto-repairs corrupted Easy Auth secret + Entra app + verifies fail-closed boundary ---
echo "[test] 36. Live upgrade auto-repairs corrupted Easy Auth secret (clean stdout only), patches Entra app, and verifies boundary"
write_aca_list \
  "custacr123.azurecr.io/fdai-core-control-plane:1.2.0" \
  "custacr123.azurecr.io/fdai-operator-service:1.2.0" \
  "custacr123.azurecr.io/fdai-console-v1:1.2.0"
rm -f "$STATE_DIR/last_con_patch.json" "$STATE_DIR/last_app_patch.json"
: > "$MOCK_LOG"
live_auth_out="$(MOCK_EASY_AUTH=1 MOCK_ENTRA_SECRET_FILE="$STATE_DIR/corrupted_secret.txt" \
  MOCK_ID_TOKEN_ISSUANCE=false MOCK_APP_REDIRECTS_JSON='[]' \
  FDAI_LIVE_PROBE_ATTEMPTS=1 FDAI_AUTH_SECRET_WAIT_ATTEMPTS=2 FDAI_AUTH_SECRET_WAIT_INTERVAL=0 \
  FDAI_ENTRA_SECRET_PROPAGATION_ATTEMPTS=2 FDAI_ENTRA_SECRET_PROPAGATION_INTERVAL=0 \
  bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --yes)"
grep -q "ENTRA_APP_PATCHED" "$MOCK_LOG"
grep -q "AUTH_SECRET_PATCHED" "$MOCK_LOG"
grep -q "REV_RESTARTED" "$MOCK_LOG"
grep -q "Console live health & fail-closed Easy Auth verified" <<<"$live_auth_out"
# Verify the rotated secret written via PATCH stdin has ZERO warning contamination
patched_sec="$(jq -r '.properties.configuration.secrets[] | select(.name=="microsoft-provider-authentication-secret") | .value' "$STATE_DIR/last_con_patch.json")"
[[ "$patched_sec" == "clean-rotated-secret-001" ]] || { echo "FAIL: rotated secret contaminated or wrong: ${patched_sec}" >&2; exit 1; }
[[ "$(jq -r '.web.implicitGrantSettings.enableIdTokenIssuance' "$STATE_DIR/last_app_patch.json")" == "true" ]] \
  || { echo "FAIL: enableIdTokenIssuance was not patched to true" >&2; exit 1; }
jq -e '.web.redirectUris | index("https://console.example.invalid/.auth/login/aad/callback") != null' "$STATE_DIR/last_app_patch.json" >/dev/null \
  || { echo "FAIL: callback redirectUri was not merged" >&2; exit 1; }
# Ensure rotated secret value was never leaked to stdout
! grep -q "clean-rotated-secret-001" <<<"$live_auth_out"

# --- Test 36b: an update of an older installation adds the sign-in address of the log window ---
echo "[test] 36b. Missing log window address is added beside the existing ones, and a missing right never fails the update"
write_aca_list \
  "custacr123.azurecr.io/fdai-core-control-plane:1.2.0" \
  "custacr123.azurecr.io/fdai-operator-service:1.2.0" \
  "custacr123.azurecr.io/fdai-console-v1:1.2.0"
callback="https://console.example.invalid/.auth/login/aad/callback"
run_spa() { # run_spa [update option...]
  MOCK_EASY_AUTH=1 MOCK_ENTRA_SECRET="valid-entra-secret" FDAI_LIVE_PROBE_ATTEMPTS=1 \
    bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --skip-migrations "$@" 2>&1
}
spa_out="$(MOCK_APP_SPA_JSON='[]' run_spa --dry-run)"
grep -q "missing redirect URI(s): https://console.example.invalid/setup/logs$" <<<"$spa_out"
rm -f "$STATE_DIR/last_app_patch.json"
MOCK_APP_REDIRECTS_JSON="[\"https://other.example.invalid/x\",\"$callback\"]" MOCK_APP_SPA_JSON='["https://other.example.invalid/spa"]' run_spa --yes >/dev/null
jq -e --arg cb "$callback" '.web.redirectUris == [$cb, "https://other.example.invalid/x"]
  and .spa.redirectUris == ["https://console.example.invalid/setup/logs", "https://other.example.invalid/spa"]' "$STATE_DIR/last_app_patch.json" >/dev/null \
  || { echo "FAIL: the log window address was not merged into the existing ones" >&2; exit 1; }

write_aca_list \
  "custacr123.azurecr.io/fdai-core-control-plane:1.2.0" \
  "custacr123.azurecr.io/fdai-operator-service:1.2.0" \
  "custacr123.azurecr.io/fdai-console-v1:1.2.0"
: > "$MOCK_LOG"
spa_out="$(MOCK_APP_SPA_JSON='["https://other.example.invalid/spa"]' MOCK_APP_PATCH_DENIED=1 run_spa --yes)" \
  || { echo "FAIL: a missing Entra right must not fail the update" >&2; exit 1; }
grep -q "READY: updated" <<<"$spa_out"
! grep -q "ROLLBACK" <<<"$spa_out"
[[ "$(grep -c "WARNING: the sign-in app could not be changed" <<<"$spa_out")" -eq 1 ]]
# The command of the warning is one line, and it keeps the existing addresses as well.
admin_cmd="$(sed -n 's/.*WARNING: the sign-in app could not be changed.*can run: //p' <<<"$spa_out")"
(cd "$TMPDIR_TEST" && MOCK_EASY_AUTH=1 MOCK_APP_SPA_JSON='["https://other.example.invalid/spa"]' bash -c "$admin_cmd")
jq -e '.spa.redirectUris == ["https://console.example.invalid/setup/logs", "https://other.example.invalid/spa"]
  and .web.implicitGrantSettings.enableIdTokenIssuance' "$TMPDIR_TEST/fdai-sign-in.json" >/dev/null \
  || { echo "FAIL: the administrator command does not keep the existing addresses" >&2; exit 1; }
grep -q "applications(appId=" <<<"$admin_cmd"

spa_out="$(MOCK_APP_UNREADABLE=1 run_spa --dry-run)"
grep -q "WARNING: the sign-in app could not be read" <<<"$spa_out"

# --- Test 37: Already-current images + broken Easy Auth still repairs auth without re-importing/migrating ---
echo "[test] 37. Already-current images with broken Easy Auth trigger auth-only repair and skip redundant import/migration"
write_aca_list \
  "custacr123.azurecr.io/fdai-core-control-plane@${DG_CORE}" \
  "custacr123.azurecr.io/fdai-operator-service@${DG_OP}" \
  "custacr123.azurecr.io/fdai-console-v1@${DG_WEB}"
: > "$MOCK_LOG"
auth_only_out="$(MOCK_EASY_AUTH=1 MOCK_ENTRA_SECRET_FILE="$STATE_DIR/corrupted_secret.txt" \
  FDAI_LIVE_PROBE_ATTEMPTS=1 FDAI_AUTH_SECRET_WAIT_ATTEMPTS=2 FDAI_AUTH_SECRET_WAIT_INTERVAL=0 \
  FDAI_ENTRA_SECRET_PROPAGATION_ATTEMPTS=2 FDAI_ENTRA_SECRET_PROPAGATION_INTERVAL=0 \
  bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --yes)"
grep -q "AUTH_SECRET_PATCHED" "$MOCK_LOG"
grep -q "REV_RESTARTED" "$MOCK_LOG"
! grep -q "acr import" "$MOCK_LOG"
! grep -q "containerapp job start" "$MOCK_LOG"
grep -q "skipping ACR import and proceeding to auth repair" <<<"$auth_only_out"

: > "$MOCK_LOG"
MOCK_KV=1 MOCK_EASY_AUTH=1 MOCK_ENTRA_SECRET_FILE="$STATE_DIR/corrupted_secret.txt" \
  FDAI_LIVE_PROBE_ATTEMPTS=1 FDAI_AUTH_SECRET_WAIT_ATTEMPTS=2 FDAI_AUTH_SECRET_WAIT_INTERVAL=0 \
  FDAI_ENTRA_SECRET_PROPAGATION_ATTEMPTS=2 FDAI_ENTRA_SECRET_PROPAGATION_INTERVAL=0 \
  bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --yes >/dev/null
[[ "$(jq -r .properties.value "$STATE_DIR/vault_secret.json")" == "clean-rotated-secret-001" ]] \
  || { echo "FAIL: the rotated secret is not in Key Vault" >&2; exit 1; }
jq -e '.properties.configuration.secrets | length == 2 and all(.[]; .keyVaultUrl != null and (has("value") | not))' "$STATE_DIR/last_con_patch.json" >/dev/null \
  || { echo "FAIL: a Key Vault reference became a stored value" >&2; exit 1; }

# The sign-in was broken before the update, so a missing right leaves a warning and never undoes the update.
write_aca_list \
  "custacr123.azurecr.io/fdai-core-control-plane:1.2.0" \
  "custacr123.azurecr.io/fdai-operator-service:1.2.0" \
  "custacr123.azurecr.io/fdai-console-v1:1.2.0"
: > "$MOCK_LOG"
denied_out="$(MOCK_CRED_DENIED=1 MOCK_EASY_AUTH=1 MOCK_ENTRA_SECRET_FILE="$STATE_DIR/corrupted_secret.txt" \
  FDAI_LIVE_PROBE_ATTEMPTS=1 FDAI_LIVE_PROBE_INTERVAL=0 \
  bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --skip-migrations --yes 2>&1)" \
  || { echo "FAIL: a missing right to renew the client secret stopped the update" >&2; tail -20 <<<"$denied_out" >&2; exit 1; }
grep -q "WARNING: the client secret of the Console sign-in is no longer valid" <<<"$denied_out"
! grep -q "ca-custom-web --image custacr123.azurecr.io/fdai-console-v1:1.2.0" "$MOCK_LOG" || { echo "FAIL: rolled back" >&2; exit 1; }

# A secret that ends soon is announced; the hint picks the secret in use among several.
soon="$(date -u -d '+10 days 1 hour' +%Y-%m-%dT%H:%M:%SZ)"; late="$(date -u -d '+300 days' +%Y-%m-%dT%H:%M:%SZ)"
expiry() {
  MOCK_APP_CREDS_JSON="$1" MOCK_EASY_AUTH=1 MOCK_ENTRA_SECRET="valid-entra-secret" \
    bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --dry-run 2>&1
}
grep -q "expires in 10 day(s)" <<<"$(expiry "[{\"hint\":\"val\",\"endDateTime\":\"$soon\"},{\"hint\":\"xyz\",\"endDateTime\":\"$late\"}]")" \
  || { echo "FAIL: no warning about the ending client secret" >&2; exit 1; }
! grep -q "client secret of the Console sign-in expires" <<<"$(expiry "[{\"hint\":\"val\",\"endDateTime\":\"$late\"},{\"hint\":\"xyz\",\"endDateTime\":\"$soon\"}]")" \
  || { echo "FAIL: warns about a secret that is not in use" >&2; exit 1; }

# An installation without a sign-in app has nothing to renew. The update says so and leaves it alone.
jq -cn '{properties: {platform: {enabled: true}, identityProviders: {azureActiveDirectory: {enabled: true, registration: {
  openIdIssuer: "https://login.microsoftonline.com/22222222-3333-4444-5555-666666666666/v2.0",
  clientId: "00000000-0000-0000-0000-000000000000", clientSecretSettingName: "microsoft-provider-authentication-secret"}}}}}' > "$STATE_DIR/no-app-auth.json"
: > "$MOCK_LOG"
no_app="$(MOCK_AUTH_FILE="$STATE_DIR/no-app-auth.json" MOCK_ENTRA_SECRET=placeholder \
  bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --dry-run 2>&1)" || { echo "FAIL: a missing sign-in app stopped the update" >&2; exit 1; }
grep -q "the Console sign-in is not set up yet" <<<"$no_app" || { echo "FAIL: the missing sign-in is not said" >&2; tail -30 <<<"$no_app" >&2; exit 1; }
! grep -q "REPAIR REQUIRED" <<<"$no_app" || { echo "FAIL: nothing can be repaired without an app" >&2; exit 1; }
! grep -q "ad app credential reset\|ad app show" "$MOCK_LOG" || { echo "FAIL: asked Entra for an app that does not exist" >&2; exit 1; }

# --- Test 38: Broken Easy Auth boundary after rollout triggers automatic rollback ---
echo "[test] 38. Easy Auth boundary violation after rollout (unauth meta=200 or root=500) rolls back updated apps"
write_aca_list \
  "custacr123.azurecr.io/fdai-core-control-plane:1.2.0" \
  "custacr123.azurecr.io/fdai-operator-service:1.2.0" \
  "custacr123.azurecr.io/fdai-console-v1:1.2.0"
: > "$MOCK_LOG"
set +e
MOCK_EASY_AUTH=1 MOCK_ENTRA_SECRET="valid-entra-secret" MOCK_ROOT_REDIRECT_BROKEN=1 \
  FDAI_LIVE_PROBE_ATTEMPTS=1 FDAI_LIVE_PROBE_INTERVAL=0 \
  bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --skip-migrations --yes >/dev/null 2>&1
ab_rc=$?
set -e
[[ "$ab_rc" -ne 0 ]] || { echo "FAIL: broken Easy Auth redirect must fail and trigger rollback" >&2; exit 1; }
grep -q "ca-custom-web --image custacr123.azurecr.io/fdai-console-v1:1.2.0" "$MOCK_LOG"

# --- Test 39: Cross-component assertion key mismatch & 0-Owner warning surfaced without leaking secrets ---
echo "[test] 39. Cross-component easy-auth-assertion-key mismatch and 0-Owner warning surfaced with zero secret leakage"
mismatch_out="$(MOCK_EASY_AUTH=1 MOCK_ENTRA_SECRET="valid-entra-secret" \
  MOCK_CON_ASSERT_KEY="secret-alpha-xyz" MOCK_OP_ASSERT_KEY="secret-beta-999" MOCK_OWNER_ASSIGNED_COUNT=0 \
  bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --dry-run)"
grep -q "easy-auth-assertion-key mismatch" <<<"$mismatch_out"
grep -q "0 users assigned to the 'Owner' appRole" <<<"$mismatch_out"
! grep -q "secret-alpha-xyz\|secret-beta-999" <<<"$mismatch_out"

# --- Test 40: fdai_validate_entra_client_secret fast-rejects warning/newline contamination offline ---
echo "[test] 40. fdai_validate_entra_client_secret fast-rejects warning/newline corruption offline"
(
  # shellcheck source=../lib/az-common.sh
  source "$SCRIPTS_DIR/lib/az-common.sh"
  rc=0
  fdai_validate_entra_client_secret "app-1" "tenant-1" $'WARNING: The output includes credentials that you must protect.\nactual-secret' || rc=$?
  [[ "$rc" -eq 1 ]] || { echo "FAIL: corrupted warning secret must return rc=1 (got $rc)" >&2; exit 1; }
)

echo "[test] PASS: the runtime, rollback and sign-in checks passed."
