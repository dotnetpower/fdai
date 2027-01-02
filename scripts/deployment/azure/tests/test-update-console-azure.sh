#!/usr/bin/env bash
# Synthetic mock regression suite for update-console-azure.sh and publish-console-release.sh
# (zero live Azure or network calls).

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)"
SCRIPTS_DIR="$ROOT/scripts/deployment/azure"
TMPDIR_TEST="$(mktemp -d)"
trap 'rm -rf "$TMPDIR_TEST"' EXIT

echo "[test] 1. Syntax checks (bash -n)"
bash -n "$SCRIPTS_DIR/update-console-azure.sh"
bash -n "$SCRIPTS_DIR/publish-console-release.sh"

echo "[test] 2. CLI input validation (leading hyphen RG, invalid component)"
if bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group -evil --dry-run 2>/dev/null; then
  echo "FAIL: leading-hyphen --resource-group must fail" >&2
  exit 1
fi
if bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-ok --only unknown-app --dry-run 2>/dev/null; then
  echo "FAIL: invalid --only component must fail" >&2
  exit 1
fi

# shellcheck source=update-console-mocks.sh
source "$(dirname "${BASH_SOURCE[0]}")/update-console-mocks.sh"

# --- Test 2b: Unsigned catalog fails closed by default unless --allow-unsigned / env is set ---
echo "[test] 2b. Unsigned catalog fails closed by default without --hub-public-key or --allow-unsigned"
write_catalog "2099-01-01T00:00:00Z" "$MOCK_CATALOG_FILE"
write_aca_list "custacr123.azurecr.io/fdai-core-control-plane:1.2.0" "custacr123.azurecr.io/fdai-operator-service:1.2.0" "custacr123.azurecr.io/fdai-console-v1:1.2.0"
if bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --dry-run 2>/dev/null; then
  echo "FAIL: unsigned catalog must fail closed unless --allow-unsigned or FDAI_ALLOW_UNSIGNED_UPDATE_CATALOG=1 is set" >&2
  exit 1
fi
echo "[test] 2c. The built-in key is used for hub.msfdai.com only"
cat > "$TMPDIR_TEST/record-helper" <<'EOF'
#!/usr/bin/env bash
printf '%s %s\n' "$2" "$FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64" >> "$FDAI_TEST_HELPER_LOG"
exit 1
EOF
chmod +x "$TMPDIR_TEST/record-helper"
export FDAI_TEST_HELPER_LOG="$TMPDIR_TEST/helper.log"
: > "$FDAI_TEST_HELPER_LOG"
FDAI_ENROLLMENT_HELPER="$TMPDIR_TEST/record-helper" bash "$SCRIPTS_DIR/update-console-azure.sh" \
  --resource-group rg-fdai-mock --dry-run >/dev/null 2>&1 || true
official_key="$(awk -F'"' '/^OFFICIAL_HUB_PUBLIC_KEY_B64=/ { print $2 }' "$SCRIPTS_DIR/update-console-azure.sh")"
[[ ${#official_key} -eq 44 ]]
grep -qxF "https://hub.msfdai.com $official_key" "$FDAI_TEST_HELPER_LOG"
: > "$FDAI_TEST_HELPER_LOG"
other_rc=0
other_out="$(FDAI_ENROLLMENT_HELPER="$TMPDIR_TEST/record-helper" bash "$SCRIPTS_DIR/update-console-azure.sh" \
  --resource-group rg-fdai-mock --hub-url https://releases.example.com --dry-run 2>&1)" || other_rc=$?
[[ "$other_rc" -eq 2 && ! -s "$FDAI_TEST_HELPER_LOG" ]]
grep -q "public key is required for https://releases.example.com" <<<"$other_out"
# Enable explicit unsigned opt-in for synthetic keyless tests below (verified separately)
export FDAI_ALLOW_UNSIGNED_UPDATE_CATALOG=1
export FDAI_SKIP_M365_MAIL_APP=1 # only test 49b prepares the mail app
export FDAI_SKIP_MAIL_LOGIC_APP=1 # only test 49c prepares the mail Logic App

# --- Test 3: Expired catalog rejected ---
echo "[test] 3. Expired catalog rejected fail-closed"
write_catalog "2020-01-01T00:00:00Z" "$MOCK_CATALOG_FILE"
write_aca_list "custacr123.azurecr.io/fdai-core-control-plane:1.2.0" "custacr123.azurecr.io/fdai-operator-service:1.2.0" "custacr123.azurecr.io/fdai-console-v1:1.2.0"
if bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --dry-run 2>/dev/null; then
  echo "FAIL: expired catalog should fail" >&2
  exit 1
fi

# --- Test 4: Latest non-recalled SemVer selection + dry-run ---
echo "[test] 4. Latest non-recalled SemVer (1.10.0 over 1.2.0, skipping recalled 9.0.0) + dry-run"
write_catalog "2099-01-01T00:00:00Z" "$MOCK_CATALOG_FILE"
: > "$MOCK_LOG"
dry_out="$(bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --dry-run)"
grep -q "Target Release   : 1.10.0" <<<"$dry_out"
grep -q "ca-custom-web" <<<"$dry_out"
grep -q "fdai-pg-migrator@${DG_MIG}" <<<"$dry_out"
! grep -q "containerapp update" "$MOCK_LOG"

# --- Test 5: Full 3-service ACA update + registry that stays private + migrator job ---
echo "[test] 5. Full ACA update without opening the private registry, migrator job, and sequential rollout"
: > "$MOCK_LOG"
MOCK_ACR_PUBLIC="Disabled" MOCK_HEALTH_CODE="200" \
  bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --yes >/dev/null
! grep -q "acr update" "$MOCK_LOG"
grep -q "acr import -n custacr123 --source pubfdai.azurecr.io/fdai-pg-migrator@${DG_MIG}" "$MOCK_LOG"
grep -q "containerapp job start -g rg-fdai-mock -n caj-fdai-update-migrate" "$MOCK_LOG"
grep -q "containerapp update -g rg-fdai-mock -n ca-custom-core --image custacr123.azurecr.io/fdai-core-control-plane@${DG_CORE}" "$MOCK_LOG"
grep -q "containerapp update -g rg-fdai-mock -n ca-custom-ops --image custacr123.azurecr.io/fdai-operator-service@${DG_OP}" "$MOCK_LOG"
grep -q "containerapp update -g rg-fdai-mock -n ca-custom-web --image custacr123.azurecr.io/fdai-console-v1@${DG_WEB}" "$MOCK_LOG"
# The Console learns the new Core image, which carries the AKS observer. No other app does.
grep "FDAI_CORE_IMAGE=" "$MOCK_LOG" > "$STATE_DIR/core_image_calls"
[[ "$(wc -l < "$STATE_DIR/core_image_calls")" -eq 1 ]]
grep -q -- "-n ca-custom-web .*--set-env-vars FDAI_CORE_IMAGE=custacr123.azurecr.io/fdai-core-control-plane@${DG_CORE}" "$STATE_DIR/core_image_calls"
# Every app learns the database address, and no credential comes with it.
[[ "$(grep -cE "containerapp update .*FDAI_DATABASE_HOST=pg( |$)" "$MOCK_LOG")" -eq 3 ]]
! grep -E "containerapp update" "$MOCK_LOG" | grep -q "user:pass"
eval "$(sed -n '/^database_host_of() {/,/^}/p' "$SCRIPTS_DIR/lib/update-database-job.sh")"
[[ "$(database_host_of 'postgresql://u:p%40w@db.postgres.database.azure.com:5432/fdai?sslmode=require')" == "db.postgres.database.azure.com" ]]
for odd in 'postgresql://u:p@w@db:5432/fdai' 'postgresql://u:p/w@db/fdai' 'host=db password=secret' ''; do
  [[ -z "$(database_host_of "$odd")" ]] || { echo "FAIL: an unclear database address was used" >&2; exit 1; }
done

# Who installed this mock is not known, so Core gets no note about it.
! grep -q "FDAI_INSTALLATION_ACCOUNTS" "$MOCK_LOG"

# --- Test 5b: an older installation learns its own accounts ---
echo "[test] 5b. Core learns who installed FDAI, once, and only from the first role of Core"
_id() { printf '00000000-0000-0000-0000-0000000000%s' "$1"; }
RUNTIME=aca; SUB_ID=s; RG=rg
eval "$(sed -n '/^note_installation_accounts() {/,/^}/p; /^app_identity_principal() {/,/^}/p' "$SCRIPTS_DIR/update-console-azure.sh")"
(
  source "$SCRIPTS_DIR/lib/access-record.sh"
  declare -A APP_NAMES=([core-control-plane]=core [console-v1]=web [operator-service]=ops)
  noted=""; T_COMP=(); T_NAME=()
  app_env_json() { jq -cn --arg c "cid-$1" --arg m "$(_id a1)" --arg noted "$noted" '[{name:"AZURE_CLIENT_ID",value:$c},{name:"FDAI_MAINTAINERS",value:$m}] + (if $noted == "" then [] else [{name:"FDAI_INSTALLATION_ACCOUNTS",value:$noted}] end)'; }
  az_retry() { jq -cn --arg c "$(_id c2)" --arg w "$(_id c1)" --arg o "$(_id c3)" '[{clientId:"cid-core-control-plane",principalId:$c},{clientId:"cid-console-v1",principalId:$w},{clientId:"cid-operator-service",principalId:$o}]'; }
  creator="$(_id a1)"
  az() { jq -cn --arg by "$creator" '[{createdOn:"2026-03-01",createdBy:$by}]'; }
  fdai_signed_in_oid() { _id b7; }
  _install_accounts_env=(); note_installation_accounts
  [[ "${_install_accounts_env[*]}" == "FDAI_INSTALLATION_ACCOUNTS=installer=$(_id a1),core=$(_id c2),console=$(_id c1),operator=$(_id c3)" ]] || { echo "FAIL: ${_install_accounts_env[*]}" >&2; exit 1; }
  creator="$(_id b7)"; _install_accounts_env=(); note_installation_accounts
  [[ "${_install_accounts_env[*]}" == *"installer=$(_id b7),"* ]] || { echo "FAIL: the account that updates now" >&2; exit 1; }
  creator="$(_id e1)"; _install_accounts_env=(); note_installation_accounts
  [[ "${#_install_accounts_env[@]}" -eq 0 ]] || { echo "FAIL: an unknown installer" >&2; exit 1; }
  creator="$(_id a1)"; noted="installer=x"; _install_accounts_env=(); note_installation_accounts
  [[ "${#_install_accounts_env[@]}" -eq 0 ]] || { echo "FAIL: an existing note was replaced" >&2; exit 1; }
  # The agent came after the note.
  T_COMP=(console-v1 lifecycle-agent); T_NAME=(web agent)
  az_retry() { jq -cn --arg a "$(_id C4)" '[{clientId:"cid-lifecycle-agent",principalId:$a}]'; }
  note="installer=$(_id a1),core=$(_id c2),console=$(_id c1)"
  noted="$note"; _install_accounts_env=(); note_installation_accounts
  [[ "${_install_accounts_env[*]}" == "FDAI_INSTALLATION_ACCOUNTS=${note},agent=$(_id c4)" ]] || { echo "FAIL: the agent was not added: ${_install_accounts_env[*]}" >&2; exit 1; }
  noted=""; az_retry() { jq -cn --arg c "$(_id c2)" --arg a "$(_id c4)" '[{clientId:"cid-core-control-plane",principalId:$c},{clientId:"cid-lifecycle-agent",principalId:$a}]'; }
  _install_accounts_env=(); note_installation_accounts
  [[ "${_install_accounts_env[*]}" == "FDAI_INSTALLATION_ACCOUNTS=installer=$(_id a1),core=$(_id c2),agent=$(_id c4)" ]] || { echo "FAIL: a new note without the agent: ${_install_accounts_env[*]}" >&2; exit 1; }
  for noted in "${note},agent=$(_id d4)" "${note},operator=$(_id c4)"; do
    _install_accounts_env=(); note_installation_accounts
    [[ "${#_install_accounts_env[@]}" -eq 0 ]] || { echo "FAIL: a note with this account or an agent was changed" >&2; exit 1; }
  done
  az_retry() { echo '[]'; }
  noted="$note"; _install_accounts_env=(); note_installation_accounts
  [[ "${#_install_accounts_env[@]}" -eq 0 ]] || { echo "FAIL: an unknown agent was noted" >&2; exit 1; }
)
unset RUNTIME SUB_ID RG

# --- Test 6: Single-component --only console-v1 update ---
echo "[test] 6. Single-component --only console-v1 updates only console app"
: > "$MOCK_LOG"
bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --only console-v1 --allow-skew --skip-migrations --yes >/dev/null
grep -q "ca-custom-web --image custacr123.azurecr.io/fdai-console-v1@${DG_WEB}" "$MOCK_LOG"
! grep -q "ca-custom-core" "$MOCK_LOG"
! grep -q "ca-custom-ops" "$MOCK_LOG"
! grep -q "FDAI_CORE_IMAGE=" "$MOCK_LOG" # Core keeps its image, so the recorded address stays right

# --- Test 7: Direct anonymous pull mode (--direct-pull) ---
echo "[test] 7. Direct anonymous pull skips ACR import and pulls from pubfdai.azurecr.io"
: > "$MOCK_LOG"
bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --only console-v1 --allow-skew --direct-pull --skip-migrations --yes >/dev/null
! grep -q "acr import" "$MOCK_LOG"
grep -q "ca-custom-web --image pubfdai.azurecr.io/fdai-console-v1@${DG_WEB}" "$MOCK_LOG"

# --- Test 7b: image signatures ---
echo "[test] 7b. Image signatures are checked before a copy, and copied with the images"
cat > "$TMPDIR_TEST/signature-helper" <<'MOCK_HELPER'
#!/usr/bin/env bash
echo "HELPER: $*" >> "$MOCK_LOG"
case "$1" in
  --help) echo "fdai-hub ${MOCK_HELPER_VERBS-verify-image-signatures}" ;;
  verify-installation-release)
    echo "HELPER_STATUS: ${FDAI_INSTALLATION_STATUS_QUERY:-none}" >> "$MOCK_LOG"
    jq -n --arg core "$DG_CORE" --arg ops "$DG_OP" --arg web "$DG_WEB" '{release_version:"1.10.0", registry:"pubfdai.azurecr.io",
      images:{"core-control-plane":$core, "operator-service":$ops, "console-v1":$web}}' ;;
  verify-image-signatures)
    echo "HELPER_HUB: ${FDAI_RELEASE_HUB_URL:-none}" >> "$MOCK_LOG"
    [[ "${MOCK_UNREADABLE_SIGNATURE:-0}" == "0" ]] || { echo "Could not read the signature of x: 'registry.example.com' did not answer (timeout)." >&2; exit 1; }
    [[ "${MOCK_BAD_SIGNATURE:-0}" == "0" ]] || { echo "the image has no signature" >&2; exit 1; }
    case "$4" in
      fdai-pgvector@*) [[ "${MOCK_DB_SIGNED:-1}" == "1" ]] || exit 1
        jq -n --arg db "${4#*@}" --arg sig "$MOCK_SIGNATURE" '{status:"verified", signatures:{($db):$sig}}' ;;
      *) jq -n --arg web "$DG_WEB" --arg sig "$MOCK_SIGNATURE" '{status:"verified", signatures:{($web):$sig}}' ;;
    esac ;;
esac
MOCK_HELPER
chmod +x "$TMPDIR_TEST/signature-helper"
export DG_CORE DG_OP DG_WEB MOCK_SIGNATURE="sha256:$(printf 'f%.0s' {1..64})"
signed_update() { # [environment=value ...]
  : > "$MOCK_LOG"
  env FDAI_ALLOW_UNSIGNED_UPDATE_CATALOG=0 FDAI_ENROLLMENT_HELPER="$TMPDIR_TEST/signature-helper" "$@" \
    bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --hub-public-key "$(printf 'A%.0s' {1..43})=" \
    --only console-v1 --allow-skew --skip-migrations --yes > "$TMPDIR_TEST/signed.out" 2>&1
}
signed_update || { cat "$TMPDIR_TEST/signed.out" >&2; echo "FAIL: an update with valid signatures failed" >&2; exit 1; }
grep -qF "HELPER: verify-image-signatures 1.10.0 pubfdai.azurecr.io fdai-console-v1@${DG_WEB}" "$MOCK_LOG"
grep -q "acr import -n custacr123 --source pubfdai.azurecr.io/fdai-console-v1@${MOCK_SIGNATURE} --repository fdai-console-v1 " "$MOCK_LOG" \
  || { echo "FAIL: the signature must be copied without a tag" >&2; exit 1; }
[[ "$(grep -nE 'verify-image-signatures 1|acr import' "$MOCK_LOG" | head -1)" == *verify-image-signatures* ]] \
  || { echo "FAIL: the signature must be checked before the copy" >&2; exit 1; }
grep -q "HELPER_HUB: https://" "$MOCK_LOG" || { echo "FAIL: the check needs the Release Hub address" >&2; exit 1; }
signed_update MOCK_UNREADABLE_SIGNATURE=1 \
  || { cat "$TMPDIR_TEST/signed.out" >&2; echo "FAIL: an unreadable signature must not stop the update" >&2; exit 1; }
grep -q "acr import .*fdai-console-v1@${DG_WEB}" "$MOCK_LOG" || { echo "FAIL: the image must be copied by its digest" >&2; exit 1; }
! grep -q -- "--repository" "$MOCK_LOG" || { echo "FAIL: an unread signature must not be copied" >&2; exit 1; }
grep -q "WARNING: .* they could not be read. .*'registry.example.com' did not answer (timeout)" "$TMPDIR_TEST/signed.out" \
  || { cat "$TMPDIR_TEST/signed.out" >&2; echo "FAIL: the warning must name the address and the reason" >&2; exit 1; }
for refused in MOCK_BAD_SIGNATURE=1 MOCK_HELPER_VERBS=; do
  ! signed_update "$refused" || { echo "FAIL: ${refused}: the update must stop" >&2; exit 1; }
  ! grep -qE "acr import|containerapp update" "$MOCK_LOG" || { echo "FAIL: ${refused}: something was changed" >&2; exit 1; }
done
signed_update MOCK_BAD_SIGNATURE=1 FDAI_ALLOW_UNSIGNED_IMAGES=1 \
  || { echo "FAIL: FDAI_ALLOW_UNSIGNED_IMAGES=1 must accept the images" >&2; exit 1; }
grep -q "continuing without checked image signatures" "$TMPDIR_TEST/signed.out"
! grep -q -- "--repository" "$MOCK_LOG"
# An installation with its own database gets the signature of the database image as well.
! grep -q "fdai-pgvector" "$MOCK_LOG"
cp "$MOCK_ACA_LIST" "$TMPDIR_TEST/aca-list.saved"
jq '. + [{name:"ca-fdai-postgres", properties:{template:{containers:[{image:"custacr123.azurecr.io/fdai-pgvector:pg16"}]}}}]' \
  "$TMPDIR_TEST/aca-list.saved" > "$MOCK_ACA_LIST"
signed_update || { cat "$TMPDIR_TEST/signed.out" >&2; echo "FAIL: an update with a self-hosted database failed" >&2; exit 1; }
grep -q "^HELPER_STATUS: installation=[0-9a-f]*&status=UNREAD$" "$MOCK_LOG" || { echo "FAIL: the signed list request needs the status too" >&2; exit 1; }
grep -q "acr import -n custacr123 --source pubfdai.azurecr.io/fdai-pgvector@${MOCK_SIGNATURE} --repository fdai-pgvector " "$MOCK_LOG" \
  || { echo "FAIL: the signature of the database image must be copied" >&2; exit 1; }
signed_update MOCK_DB_SIGNED=0 || { echo "FAIL: a database image without a signature must not stop the update" >&2; exit 1; }
grep -q "no signature of the database image was copied" "$TMPDIR_TEST/signed.out"
! grep -q -- "--repository fdai-pgvector" "$MOCK_LOG"
cp "$TMPDIR_TEST/aca-list.saved" "$MOCK_ACA_LIST"

# --- Test 8: No-op when already on target digest ---
echo "[test] 8. No-op when already running target digests"
write_aca_list \
  "custacr123.azurecr.io/fdai-core-control-plane@${DG_CORE}" \
  "custacr123.azurecr.io/fdai-operator-service@${DG_OP}" \
  "custacr123.azurecr.io/fdai-console-v1@${DG_WEB}"
: > "$MOCK_LOG"
noop_out="$(bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --yes)"
grep -q "already running release '1.10.0'" <<<"$noop_out"
! grep -q "containerapp update" "$MOCK_LOG"
# An installation from before the report existed appears at the Release Hub when its update runs again.
grep -qx "REPORT: https://hub.msfdai.com/v1/installation-reports" "$MOCK_LOG"
for quiet in "--dry-run" "--only core-control-plane --allow-skew --yes" "--installation-report off --yes"; do
  : > "$MOCK_LOG"
  # shellcheck disable=SC2086
  bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock $quiet >/dev/null
  ! grep -q "^REPORT" "$MOCK_LOG" || { echo "FAIL: '$quiet' must not report the installation" >&2; exit 1; }
done
grep -q "AZ: tag update .*--tags fdai-installation-report=off" "$MOCK_LOG"

echo "[test] 8b. The request for the release list carries the status code, and never depends on it"
key="[0-9a-f]\{64\}"
list_request() { # <expected query pattern or -> [environment=value ...] -- [option ...]
  local expected="$1" vars=() out; shift
  while [[ $# -gt 0 && "$1" != "--" ]]; do vars+=("$1"); shift; done; shift
  : > "$MOCK_LOG"
  out="$(env "${vars[@]}" bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --dry-run "$@" 2>&1)" \
    || { echo "FAIL: a preview failed: $out" >&2; exit 1; }
  if [[ "$expected" == "-" ]]; then
    ! grep -q '^LIST: .*?' "$MOCK_LOG" || { echo "FAIL: a status left the environment although it is off" >&2; exit 1; }
    ! grep -q "Status code:" <<<"$out"
  else
    grep -qx "LIST: https://hub.msfdai.com/v1/catalog/export?installation=${key}&status=${expected}" "$MOCK_LOG" \
      || { echo "FAIL: expected ${expected}: $(grep '^LIST' "$MOCK_LOG")" >&2; exit 1; }
    grep -q "Status code: .*https://hub.msfdai.com" <<<"$out" || { echo "FAIL: the run must say what it sends" >&2; exit 1; }
  fi
}
MOCK_ID=11111111-1111-1111-1111-111111111111
rows='{"tables":[{"rows":[["FDAI_STATUS_CODE=H1-0.7.5-2-N21.M11.+3-MX"]]}]}'
list_request 'H1-0\.7\.5-2-N21\.M11\.%2B3-MX' MOCK_LOG_CUSTOMER=$MOCK_ID MOCK_LOG_ROWS="$rows" --
grep -q "rest --method post --url https://management.azure.com/subscriptions/s/.*api-version=2017-10-01" "$MOCK_LOG"
! grep -q "containerapp logs show" "$MOCK_LOG" # not needed when the workspace has the line
list_request 'H1-0\.7\.5-0-OK-7K' "MOCK_LOG_STREAM=x FDAI_STATUS_CODE=H1-0.7.5-0-OK-7K" --
list_request UNREAD --
list_request UNREAD "MOCK_LOG_STREAM=FDAI_STATUS_CODE=H1-<b>&x=1" --
list_request - "MOCK_LOG_STREAM=FDAI_STATUS_CODE=H1-0.7.5-0-OK-7K" -- --installation-report off
list_request - MOCK_REPORT_CHOICE=off --
_began=$SECONDS
list_request UNREAD MOCK_LOG_STREAM_SLEEP=30 FDAI_INSTALLATION_STATUS_WAIT_SECONDS=1 --
[[ $((SECONDS - _began)) -lt 25 ]] || { echo "FAIL: a silent log held up the update" >&2; exit 1; }
list_request UNREAD MOCK_STATUS_REFUSED=1 -- # the list comes without the status
grep -qx "LIST: https://hub.msfdai.com/v1/catalog/export" "$MOCK_LOG"

# A stopped Console is named as the reason.
cp "$MOCK_ACA_LIST" "$TMPDIR_TEST/aca-list.running"
jq 'map(if .properties.template.containers[0].image | test("console-v1") then .properties.runningStatus = "Stopped" else . end)' \
  "$TMPDIR_TEST/aca-list.running" > "$MOCK_ACA_LIST"
list_request STOPPED --
cp "$TMPDIR_TEST/aca-list.running" "$MOCK_ACA_LIST"
# After an update the code of the running version follows with a list request of its own, and holds nothing up.
: > "$MOCK_LOG"
_began=$SECONDS
after_out="$(MOCK_LOG_STREAM="FDAI_STATUS_CODE=H1-1.10.0-1-M12+-22" MOCK_LOG_STREAM_SLEEP=3 FDAI_INSTALLATION_STATUS_AFTER_SECONDS=30 FDAI_INSTALLATION_STATUS_AFTER_INTERVAL=1 \
  bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --yes)"
grep -q "This run does not wait for it" <<<"$after_out"
for _ in $(seq 1 60); do
  [[ "$(grep -c '^LIST: .*status=H1-1\.10\.0-1-M12%2B-22$' "$MOCK_LOG")" -lt 2 ]] || break
  sleep 0.5
done
[[ "$(sed -n '/^REPORT: /,$p' "$MOCK_LOG" | grep -c '^LIST: .*status=H1-1\.10\.0-1-M12%2B-22$')" == 1 ]] \
  || { echo "FAIL: the state after the update was not sent: $(grep -E '^(LIST|REPORT)' "$MOCK_LOG")" >&2; exit 1; }
: > "$MOCK_LOG"
bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --yes --installation-report off | grep -q "Status code:" \
  && { echo "FAIL: a state is announced although the choice is off" >&2; exit 1; }

# --- Test 9: Downgrade guard + --allow-rollback ---
echo "[test] 9. Downgrade blocked by default, allowed with --allow-rollback"
write_aca_list \
  "custacr123.azurecr.io/fdai-core-control-plane:2.0.0" \
  "custacr123.azurecr.io/fdai-operator-service:2.0.0" \
  "custacr123.azurecr.io/fdai-console-v1:2.0.0"
if bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --dry-run 2>/dev/null; then
  echo "FAIL: downgrade without --allow-rollback must be blocked" >&2
  exit 1
fi
bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --allow-rollback --dry-run >/dev/null

# --- Test 10: Lifecycle Agent conflict guard ---
echo "[test] 10. Lifecycle Agent conflict blocked by default, allowed with --override-lifecycle-agent"
write_aca_list \
  "custacr123.azurecr.io/fdai-core-control-plane:1.2.0" \
  "custacr123.azurecr.io/fdai-operator-service:1.2.0" \
  "custacr123.azurecr.io/fdai-console-v1:1.2.0" 1
if bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --dry-run 2>/dev/null; then
  echo "FAIL: lifecycle agent conflict must be blocked by default" >&2
  exit 1
fi
# Release 1.10.0 pins no lifecycle-agent digest -> the agent would stay on an old image: fail closed (exit 3)
set +e
bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --override-lifecycle-agent --dry-run >/dev/null 2>&1
agent_rc=$?
set -e
[[ "$agent_rc" -eq 3 ]] || { echo "FAIL: unpinned lifecycle-agent must fail closed with skew exit 3 (got $agent_rc)" >&2; exit 1; }
bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --override-lifecycle-agent --allow-skew --dry-run >/dev/null

# --- Test 11: Automatic rollback when console-v1 fails after core & operator updated ---
echo "[test] 11. Automatic rollback restores core & operator when console-v1 fails"
write_aca_list \
  "custacr123.azurecr.io/fdai-core-control-plane@${DG_OLD}" \
  "custacr123.azurecr.io/fdai-operator-service@${DG_OLD}" \
  "custacr123.azurecr.io/fdai-console-v1@${DG_OLD}"
: > "$MOCK_LOG"
if MOCK_FAIL_APP="ca-custom-web" bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --skip-migrations --yes 2>/dev/null; then
  echo "FAIL: failed console rollout must return non-zero" >&2
  exit 1
fi
grep -q "ca-custom-ops --image custacr123.azurecr.io/fdai-operator-service@${DG_OLD}" "$MOCK_LOG"
grep -q "ca-custom-core --image custacr123.azurecr.io/fdai-core-control-plane@${DG_OLD}" "$MOCK_LOG"
# The Console offers the Core image for new observers, so that setting goes back too.
grep "ca-custom-web --image custacr123.azurecr.io/fdai-console-v1@${DG_OLD}" "$MOCK_LOG" \
  | grep -q -- "--set-env-vars FDAI_CORE_IMAGE=custacr123.azurecr.io/fdai-core-control-plane@${DG_OLD}"

# --- Test 12: AKS runtime full + single-component update ---
echo "[test] 12. AKS runtime discovery, migrator job, and single-component update"
printf '%s' "custacr123.azurecr.io/fdai-core-control-plane:1.2.0" > "$STATE_DIR/k8s_fdai-core-control-plane"
printf '%s' "custacr123.azurecr.io/fdai-operator-service:1.2.0" > "$STATE_DIR/k8s_fdai-operator-service"
printf '%s' "custacr123.azurecr.io/fdai-console-v1:1.2.0" > "$STATE_DIR/k8s_fdai-console-v1"
: > "$MOCK_LOG"
MOCK_MODE="aks" bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --only console-v1 --allow-skew --yes >/dev/null
grep -q "KUBECTL: -n fdai apply -f -" "$MOCK_LOG"
grep -q "KUBECTL: -n fdai set image deployment/fdai-console-v1 console-v1=custacr123.azurecr.io/fdai-console-v1@${DG_WEB}" "$MOCK_LOG"
! grep -q "set image deployment/fdai-core-control-plane" "$MOCK_LOG"
grep -q "name: fdai-db-secret" "$STATE_DIR/last_k8s_apply.yaml"
printf '%s' "custacr123.azurecr.io/fdai-console-v1:1.2.0" > "$STATE_DIR/k8s_fdai-console-v1"
kv_out="$(MOCK_KV=1 MOCK_MODE="aks" bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --only console-v1 --allow-skew --yes)"
grep -q "name: fdai-kv-core" "$STATE_DIR/last_k8s_apply.yaml"
! grep -q "outside Azure Key Vault" <<<"$kv_out"

# --- Test 14: Private ACR: server-side import, registry-bound identity, container name ---
echo "[test] 14. Private ACR update uses the registry identity and names the container"
write_aca_list \
  "custacr123.azurecr.io/fdai-core-control-plane:1.2.0" \
  "custacr123.azurecr.io/fdai-operator-service:1.2.0" \
  "custacr123.azurecr.io/fdai-console-v1:1.2.0"
: > "$MOCK_LOG"
MOCK_ACR_PUBLIC="Disabled" MOCK_HEALTH_CODE="200" \
  bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --yes >/dev/null
grep -q "acr import -n custacr123 --source pubfdai.azurecr.io/fdai-console-v1@${DG_WEB}" "$MOCK_LOG"
# Also verify registry-bound UAMI (/uami/acr-pull) was selected for migrator job and --container-name passed
grep -q '"/uami/acr-pull"' "$STATE_DIR/last_job.json"
grep -q "ca-custom-web --image custacr123.azurecr.io/fdai-console-v1@${DG_WEB} --container-name console-v1" "$MOCK_LOG"

# --- Test 15: Full-private ACA (internal ingress) succeeds when workstation curl returns 000 ---
echo "[test] 15. Full-private ACA (ingress.external=false) accepts ARM readiness without rollback"
write_aca_list \
  "custacr123.azurecr.io/fdai-core-control-plane:1.2.0" \
  "custacr123.azurecr.io/fdai-operator-service:1.2.0" \
  "custacr123.azurecr.io/fdai-console-v1:1.2.0" 0 false
: > "$MOCK_LOG"
MOCK_HEALTH_CODE="000" \
  bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --only console-v1 --allow-skew --skip-migrations --yes >/dev/null
grep -q "ca-custom-web --image custacr123.azurecr.io/fdai-console-v1@${DG_WEB}" "$MOCK_LOG"
! grep -q "fdai-console-v1:1.2.0" "$MOCK_LOG"

# --- Test 16: Digest-pinned current workload still triggers downgrade guard ---
echo "[test] 16. Digest-pinned workload (1.10.0) rejects downgrade to --version 1.2.0 unless --allow-rollback"
write_aca_list \
  "custacr123.azurecr.io/fdai-core-control-plane@${DG_CORE}" \
  "custacr123.azurecr.io/fdai-operator-service@${DG_OP}" \
  "custacr123.azurecr.io/fdai-console-v1@${DG_WEB}"
if bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --version 1.2.0 --dry-run 2>/dev/null; then
  echo "FAIL: digest-pinned downgrade without --allow-rollback must be blocked" >&2
  exit 1
fi
bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --version 1.2.0 --allow-rollback --dry-run >/dev/null

# --- Test 17: AKS migration Job manifest enforces restricted Pod securityContext & table check ---
echo "[test] 17. AKS migration Job YAML enforces securityContext and the ledger migrator"
grep -q "runAsNonRoot: true" "$STATE_DIR/last_k8s_apply.yaml"
grep -q "allowPrivilegeEscalation: false" "$STATE_DIR/last_k8s_apply.yaml"
grep -q "RuntimeDefault" "$STATE_DIR/last_k8s_apply.yaml"
grep -q "fdai-ledger-migrate" "$STATE_DIR/last_k8s_apply.yaml"
grep -q "base64 -d" "$STATE_DIR/last_k8s_apply.yaml"
grep -q "app: fdai-pg-migrator" "$STATE_DIR/last_k8s_apply.yaml"
# The embedded runner records each file in the ledger and checks the public table count.
_ledger_b64="$(grep -oE 'printf %s [A-Za-z0-9+/=]+ \| base64 -d' "$STATE_DIR/last_k8s_apply.yaml" | head -1 | cut -d' ' -f3)"
# Decoded first: `grep -q` stops reading early, and pipefail would then report base64 as failed.
_ledger_script="$(printf %s "$_ledger_b64" | base64 -d)"
grep -q "fdai_schema_migrations" <<<"$_ledger_script"
grep -q "public_tables=" <<<"$_ledger_script"

# --- Test 19: ACA async revision readiness lag waits and succeeds without spurious rollback ---
echo "[test] 19. ACA readback polls while latestReadyRevisionName catches up to latestRevisionName"
write_aca_list \
  "custacr123.azurecr.io/fdai-core-control-plane:1.2.0" \
  "custacr123.azurecr.io/fdai-operator-service:1.2.0" \
  "custacr123.azurecr.io/fdai-console-v1:1.2.0" 0
rm -f "$STATE_DIR"/show_count_*
: > "$MOCK_LOG"
lag_out="$(
  MOCK_ACA_ASYNC_LAG_CALLS=2 FDAI_ACA_READBACK_INTERVAL_SECS=0 FDAI_ACA_READBACK_MAX_ATTEMPTS=5 \
    bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --only core-control-plane --allow-skew --skip-migrations --yes
)"
grep -q "Waiting for ACA revision readiness on core-control-plane" <<<"$lag_out"
grep -q "Verified core-control-plane (ca-custom-core)" <<<"$lag_out"
! grep -q "ROLLBACK" <<<"$lag_out"

# --- Test 20: ACA revision terminal failure fast-fails with diagnostic detail and rolls back ---
echo "[test] 20. ACA readback fast-fails on revision provisioning/running failure and rolls back"
rm -f "$STATE_DIR"/show_count_*
: > "$MOCK_LOG"
set +e
fail_out="$(
  MOCK_ACA_ASYNC_LAG_CALLS=5 MOCK_ACA_REV_FAILED=1 FDAI_ACA_READBACK_INTERVAL_SECS=0 FDAI_ACA_READBACK_MAX_ATTEMPTS=5 \
    bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --only core-control-plane --allow-skew --skip-migrations --yes 2>&1
)"
fail_rc=$?
set -e
[[ "$fail_rc" -ne 0 ]] || { echo "FAIL: expected non-zero exit when ACA revision fails" >&2; exit 1; }
grep -q "ImagePullBackOff: unauthorized" <<<"$fail_out"
grep -q "ROLLBACK: core-control-plane (ca-custom-core) -> custacr123.azurecr.io/fdai-core-control-plane:1.2.0" <<<"$fail_out"

# --- Test 21: --channel DEV blocked without --allow-dev; --channel all excludes DEV-only ---
echo "[test] 21. --channel DEV blocked without --allow-dev and --channel all excludes DEV-only releases"
if bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --channel DEV --dry-run 2>/dev/null; then
  echo "FAIL: --channel DEV must be blocked without --allow-dev" >&2
  exit 1
fi
jq '.releases += [{id:"9.9.9", published_at:"2026-12-01T00:00:00Z", recalled_at:null, channels:["DEV"], manifest:.releases[1].manifest}] | .channels.DEV = ["9.9.9"]' "$MOCK_CATALOG_FILE" > "${MOCK_CATALOG_FILE}.dev"
mv "${MOCK_CATALOG_FILE}.dev" "$MOCK_CATALOG_FILE"
all_no_dev="$(bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --channel all --dry-run)"
grep -q "Target Release   : 1.10.0" <<<"$all_no_dev"
all_with_dev="$(bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --channel all --allow-dev --dry-run)"
grep -q "Target Release   : 9.9.9" <<<"$all_with_dev"

# --- Test 22: Missing/invalid expires_at and invalid SOURCE_REGISTRY fail closed ---
echo "[test] 22. Missing expires_at and malicious SOURCE_REGISTRY fail closed"
jq 'del(.expires_at)' "$MOCK_CATALOG_FILE" > "${MOCK_CATALOG_FILE}.noexp"
if MOCK_CATALOG_FILE="${MOCK_CATALOG_FILE}.noexp" bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --dry-run 2>/dev/null; then
  echo "FAIL: missing expires_at must fail closed" >&2
  exit 1
fi
write_catalog "2099-01-01T00:00:00Z" "$MOCK_CATALOG_FILE"
jq '.releases[1].manifest |= (fromjson | .distributions.oci.registry = "evil.io/x;rm -rf /" | tojson)' "$MOCK_CATALOG_FILE" > "${MOCK_CATALOG_FILE}.badreg"
if MOCK_CATALOG_FILE="${MOCK_CATALOG_FILE}.badreg" bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --dry-run 2>/dev/null; then
  echo "FAIL: invalid SOURCE_REGISTRY must fail closed" >&2
  exit 1
fi

echo "[test] PASS: the update checks passed."
