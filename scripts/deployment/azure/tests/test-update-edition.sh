#!/usr/bin/env bash
# Synthetic mock regression suite for update-console-azure.sh: the edition choice (lib/edition.sh). Continues the numbers of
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

# --- Tests 120-124: --edition ---
ED_BASE=(--skip-openai-access --skip-observer-access)
export FDAI_ACA_READBACK_MAX_ATTEMPTS=2 FDAI_ACA_READBACK_INTERVAL_SECS=0
ed_env() { # ed_env <env JSON>: settings of the Operator API and the Console
  jq --argjson e "$1" 'map(if (.name | test("ops|web")) then .properties.template.containers[0].env = $e else . end)' "$MOCK_ACA_LIST" > "$MOCK_ACA_LIST.tmp"
  mv "$MOCK_ACA_LIST.tmp" "$MOCK_ACA_LIST"
}
ed_unset() { ! grep -q "FDAI_STENCIL" "$MOCK_LOG" || oai_fail "$1"; }
LITE='[{"name":"FDAI_STENCIL_EDITION","value":"lite-observe-alert"},{"name":"FDAI_STENCIL_ID","value":"lite-observe-alert"},{"name":"FDAI_STENCIL_ENFORCE_INACTIVE_MENUS","value":"1"}]'
CUSTOM='[{"name":"FDAI_STENCIL_ID","value":"mine"},{"name":"FDAI_STENCIL_ENABLED_PANELS","value":"a,b"}]'
STANDARD="FDAI_STENCIL_EDITION=standard-sre FDAI_STENCIL_ID=standard-sre FDAI_STENCIL_ENFORCE_INACTIVE_MENUS=1 FDAI_STENCIL_ENABLED_PANELS="

echo "[test] 120. Without --edition an update reports the edition and keeps it"
old_images; ed_env "$LITE"
oai_run 0 "${ED_BASE[@]}" --yes
oai_has "Edition          : lite-observe-alert (kept)"
oai_has 'FDAI_EDITION_JSON={"current":"lite-observe-alert","target":"lite-observe-alert","result":"kept"}'
ed_unset "an update must not change the edition by itself"
old_images; ed_env "$CUSTOM"
oai_run 0 "${ED_BASE[@]}" --dry-run
oai_has "Edition          : custom (kept)"
old_images; ed_env '[]'
oai_run 0 "${ED_BASE[@]}" --dry-run
oai_has "Edition          : full-enterprise (kept)"

echo "[test] 121. --edition is shown first, needs approval, and then changes the Operator API and the Console only"
old_images; ed_env "$LITE"
oai_run 0 "${ED_BASE[@]}" --edition standard --dry-run
oai_has "Edition          : lite-observe-alert -> standard-sre (--edition)"
oai_has '"result":"planned"'
ed_unset "a check must not change the edition"
oai_run 0 "${ED_BASE[@]}" --edition standard --yes
[[ "$(grep -c -- "--set-env-vars ${STANDARD}" "$MOCK_LOG")" -eq 2 ]] || oai_fail "both apps need the edition"
! grep "FDAI_STENCIL" "$MOCK_LOG" | grep -q "ca-custom-core" || oai_fail "Core has no edition"
oai_has '"target":"standard-sre","result":"changed"'

echo "[test] 122. The edition changes also when the version is current, and the same edition changes nothing"
current_images; ed_env "$LITE"
oai_run 0 "${ED_BASE[@]}" --edition standard-sre --dry-run
oai_has "edition change required"
current_images; ed_env "$LITE"
oai_run 0 "${ED_BASE[@]}" --edition lite --yes
oai_has "No changes needed"
ed_unset "the installed edition needs no change"

echo "[test] 123. An app that does not start gets the earlier edition back, and the update stays"
old_images; ed_env "$LITE"
MOCK_FAIL_EDITION=1 FDAI_AZ_RETRY_MAX=1 oai_run 0 "${ED_BASE[@]}" --edition enterprise --yes
oai_has "the edition was NOT changed"
oai_has '"result":"failed"'
oai_has "READY: updated"
grep "FDAI_STENCIL_EDITION=lite-observe-alert" "$MOCK_LOG" | grep -q "containerapp update" || oai_fail "the earlier edition was not restored"

echo "[test] 124. Unknown names and settings from a secret are refused before a change"
oai_run 2 "${ED_BASE[@]}" --edition gold --yes
oai_has "--edition must be lite, standard or enterprise"
old_images; ed_env '[{"name":"FDAI_STENCIL_EDITION","secretRef":"x"}]'
oai_run 2 "${ED_BASE[@]}" --edition lite --yes
oai_has "reads its edition from a secret"
ed_unset "a referenced setting must stay"
oai_run 0 "${ED_BASE[@]}" --dry-run
oai_has "Edition          : not checked"

echo "[test] PASS: the edition checks passed."
