#!/usr/bin/env bash
# Synthetic mock regression suite for update-console-azure.sh: access to Azure OpenAI and mail. Continues the numbers of test-update-console-azure.sh; runs beside it.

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
# Enable explicit unsigned opt-in for synthetic keyless tests below (verified separately)
export FDAI_ALLOW_UNSIGNED_UPDATE_CATALOG=1
export FDAI_SKIP_M365_MAIL_APP=1 # only test 49b prepares the mail app
export FDAI_SKIP_MAIL_LOGIC_APP=1 # only test 49c prepares the mail Logic App

# --- Tests 44-49: Azure OpenAI access ---
# add_openai <endpoint for core> <endpoint for operator> <endpoint for console>
add_openai() {
  jq --arg c "$1" --arg o "$2" --arg w "$3" '
    def bind($ep; $id): .identity.userAssignedIdentities = {
          "/uami/other": {clientId: "CID-OTHER", principalId: "p-other"},
          ("/uami/" + $id): {clientId: ("CID-" + $id), principalId: ("p-" + $id)}}
      | .properties.template.containers[0].env = ([{name: "AZURE_CLIENT_ID", value: ("cid-" + $id)}, {name: "SECRET", secretRef: "x"}]
          + (if $ep == "" then [] else [{name: "AZURE_OPENAI_ENDPOINT", value: $ep}, {name: "AZURE_OPENAI_DEPLOYMENT_NAME", value: "chat"}] end));
    map(if .name == "ca-custom-core" then bind($c; "core") elif .name == "ca-custom-ops" then bind($o; "ops") else bind($w; "web") end)
  ' "$MOCK_ACA_LIST" > "$MOCK_ACA_LIST.tmp"
  mv "$MOCK_ACA_LIST.tmp" "$MOCK_ACA_LIST"
}
created() { { grep "^AZ: role assignment create" "$MOCK_LOG" || true; } | grep -oE -- "--assignee-object-id [^ ]+" | cut -d' ' -f2 | sort | paste -sd, -; }
OAI=https://oai-1.openai.azure.com

echo "[test] 44. Update dry-run lists missing Azure OpenAI roles without granting them"
old_images; add_openai "$OAI" "$OAI" "$OAI/"
MOCK_ROLE_HELD="p-core p-web" oai_run 0 --dry-run
oai_has "Azure OpenAI access: 2 app(s) verified, 1 role(s) missing, 0 warning(s)"
oai_has "operator-service: will grant 'Cognitive Services OpenAI User' to identity p-ops on /subscriptions/sub-ai/accounts/oai-1"
[[ -z "$(created)" ]] || oai_fail "dry-run must not grant roles"

echo "[test] 45. Update grants only the missing roles, in the account's subscription, then rolls out"
MOCK_ROLE_HELD="p-core p-web" oai_run 0 --yes
[[ "$(created)" == "p-ops" ]] || oai_fail "granted: $(created)"
grep -q "role assignment create .*--scope /subscriptions/sub-ai/accounts/oai-1 --subscription sub-ai" "$MOCK_LOG" || oai_fail "wrong grant scope"
oai_has "READY: updated"
[[ "$(grep -nE "role assignment create|containerapp update" "$MOCK_LOG" | head -1)" == *"role assignment create"* ]] || oai_fail "grants must precede the rollout"

echo "[test] 46. A denied grant never blocks the update and prints the admin command next to READY"
MOCK_ROLE_DENY=1 oai_run 0 --yes
oai_has 'az role assignment create --assignee-object-id "p-ops" --assignee-principal-type ServicePrincipal --role "Cognitive Services OpenAI User" --scope "/subscriptions/sub-ai/accounts/oai-1" --subscription "sub-ai"'
grep -B1 "READY: updated" "$TMPDIR_TEST/oai.out" | grep -q "WARNING: Azure OpenAI" || oai_fail "warnings must be repeated before READY"
! grep -q "ROLLBACK" "$TMPDIR_TEST/oai.out" || oai_fail "a denied grant must not roll back"
MOCK_ROLE_READ=denied oai_run 0 --yes
[[ -z "$(created)" ]] || oai_fail "unreadable roles must not be treated as missing"
oai_has "role assignments on oai-1 could not be read"

echo "[test] 47. Already-current release still repairs access, without touching workloads"
current_images; add_openai "$OAI" "$OAI" "$OAI"
oai_run 2
[[ -z "$(created)" ]] || oai_fail "grants need approval"
oai_run 0 --yes
[[ "$(created)" == "p-core,p-ops,p-web" ]] || oai_fail "granted: $(created)"
oai_has "All selected components are already running release '1.10.0'"
! grep -qE "containerapp update|acr import|job start" "$MOCK_LOG" || oai_fail "workloads must not change"
MOCK_ROLE_HELD="p-core p-ops p-web" oai_run 0
oai_has "No changes needed"
oai_run 0 --skip-openai-access --yes
[[ -z "$(created)" ]] && ! grep -q "ResourceGraph" "$MOCK_LOG" || oai_fail "--skip-openai-access must skip the check"

# Both early exits must wait for pending observer access, or a role grant alone would end the update first.
[[ "$(grep -cE '^if \[\[ "\$ALL_ALREADY_CURRENT" -eq 1 && "\$AUTH_REPAIR_PENDING" -eq 0 && "\$OBSERVER_ACCESS_PENDING" -eq 0( &&|  *\]\])' "$SCRIPTS_DIR/update-console-azure.sh")" -eq 2 ]] \
  || oai_fail "an early exit ignores pending observer access"

echo "[test] 47b. The account photo permission is checked only when the photo is on, and never granted"
old_images; add_openai "" "" ""
oai_run 0 --dry-run
! grep -q "Account Photo" "$TMPDIR_TEST/oai.out" || oai_fail "photo is off by default"
jq 'map(if (.name | test("core|ops") | not) then .properties.template.containers[0].env += [{name:"FDAI_CONSOLE_ACCOUNT_PHOTO", value:"graph"}] else . end)' \
  "$MOCK_ACA_LIST" > "$MOCK_ACA_LIST.tmp" && mv "$MOCK_ACA_LIST.tmp" "$MOCK_ACA_LIST"
oai_run 0 --dry-run
oai_has "Account Photo    : PERMISSION MISSING (ProfilePhoto.Read.All)"
oai_has "/v1.0/servicePrincipals/p-web/appRoleAssignments"
MOCK_PHOTO_HELD=1 oai_run 0 --yes
oai_has "Account Photo    : up to date"
oai_has "READY: updated"
! grep -q "rest --method POST .*appRoleAssignments" "$MOCK_LOG" || oai_fail "the updater must not grant Graph permissions"
! grep -qE "FDAI_CONSOLE_ACCOUNT_PHOTO|--(remove|replace)-env-vars" "$MOCK_LOG" || oai_fail "the update must leave the setting alone"

echo "[test] 48. Unconnected apps and unknown endpoints are reported and never granted or connected"
current_images; add_openai "https://gateway.example" "" ""
FDAI_SKIP_AI_MODEL=0 oai_run 0 --yes
oai_has "Not connected to Azure OpenAI: operator-service console-v1."
oai_has "core-control-plane: could not find the account behind https://gateway.example"
[[ -z "$(created)" ]] || oai_fail "must not grant on an unrelated account"
! grep -q "set-env-vars" "$MOCK_LOG" || oai_fail "update must not connect an account by itself"

echo "[test] 49. AKS apps are matched to their identities; an unknown identity is reported, not granted"
printf '%s' "custacr123.azurecr.io/fdai-core-control-plane:1.2.0" > "$STATE_DIR/k8s_fdai-core-control-plane"
printf '%s' "custacr123.azurecr.io/fdai-operator-service:1.2.0" > "$STATE_DIR/k8s_fdai-operator-service"
printf '%s' "custacr123.azurecr.io/fdai-console-v1:1.2.0" > "$STATE_DIR/k8s_fdai-console-v1"
MOCK_MODE=aks MOCK_ROLE_HELD="p-core" oai_run 0 --yes
[[ "$(created)" == "p-ops" ]] || oai_fail "granted: $(created)"
oai_has "console-v1: could not determine which managed identity it uses"

echo "[test] 49b. The Microsoft 365 mail app is listed first, prepared after approval, and never blocks the update"
export FDAI_SKIP_M365_MAIL_APP=0
MAIL_BASE=(--skip-openai-access --skip-observer-access)
MAIL_ID=aaaaaaaa-0000-0000-0000-000000000001
mail_writes() { grep -cE "ad app (create|update|federated-credential create)|FDAI_GRAPH_MAIL_APP_ID" "$MOCK_LOG" || true; }
mail_recorded() {
  jq --arg id "$MAIL_ID" 'map(if .name == "ca-custom-web" then .properties.template.containers[0].env += [{name:"FDAI_GRAPH_MAIL_APP_ID", value:$id}] else . end)' "$MOCK_ACA_LIST" > "$MOCK_ACA_LIST.tmp"
  mv "$MOCK_ACA_LIST.tmp" "$MOCK_ACA_LIST"
}
mail_env() {
  jq 'map(if .name == "ca-custom-core" then .properties.template.containers[0].env = [{name:"AZURE_CLIENT_ID", value:"cid-fdai-core-control-plane"}] else . end)' "$MOCK_ACA_LIST" > "$MOCK_ACA_LIST.tmp"
  mv "$MOCK_ACA_LIST.tmp" "$MOCK_ACA_LIST"
}
current_images; add_openai "" "" ""
oai_run 0 "${MAIL_BASE[@]}" --dry-run
oai_has "NOT included: Core's managed identity was not found"
mail_env
oai_run 0 "${MAIL_BASE[@]}" --dry-run
oai_has "M365 Mail App    : WILL BE PREPARED"
oai_has "create the app registration 'fdai-mail-rg-fdai-mock' (no permission, no secret)"
oai_has "trust the core managed identity p-core"
[[ "$(mail_writes)" == "0" ]] || oai_fail "a dry run must not write"
oai_run 0 "${MAIL_BASE[@]}" --yes
[[ "$(grep -c "ad app federated-credential create" "$MOCK_LOG")" == "2" ]] || oai_fail "both identities must be trusted"
grep -q "containerapp update .*-n ca-custom-web .*--set-env-vars FDAI_GRAPH_MAIL_APP_ID=$MAIL_ID" "$MOCK_LOG" || oai_fail "the Console must learn the app ID"
oai_has "READY: updated"
MOCK_MAIL_APP=denied oai_run 0 "${MAIL_BASE[@]}" --yes
oai_has "the Microsoft 365 mail app is not complete (ERROR: Insufficient privileges)"
oai_has "READY: updated"
! grep -q "FDAI_GRAPH_MAIL_APP_ID" "$MOCK_LOG" || oai_fail "no app ID may be invented"
MOCK_FAIL_MAIL_ENV=1 oai_run 0 "${MAIL_BASE[@]}" --yes
oai_has "restoring the previous value"
MOCK_MAIL_APP=unreadable oai_run 0 "${MAIL_BASE[@]}"
oai_has "M365 Mail App    : not checked"
oai_has "No changes needed"
oai_run 0 "${MAIL_BASE[@]}" --skip-m365-mail-app
oai_has "No changes needed"
mail_recorded
MOCK_EASY_AUTH=0 oai_run 0 "${MAIL_BASE[@]}" --dry-run
oai_has "return from the administrator approval to https://"
! grep -q "create the app registration" "$TMPDIR_TEST/oai.out" || oai_fail "the recorded app must be used"
export MOCK_AUTH_FILE="$STATE_DIR/auth-config.json" MOCK_EASY_AUTH=1 MOCK_ENTRA_SECRET="valid-entra-secret"
rm -f "$MOCK_AUTH_FILE"
oai_run 0 "${MAIL_BASE[@]}" --dry-run
oai_has "let /setup/mail-approval, where the approval returns, open without a Console sign-in"
[[ ! -e "$MOCK_AUTH_FILE" ]] || oai_fail "a dry run must not write the sign-in settings"
oai_run 0 "${MAIL_BASE[@]}" --yes
oai_has "Verified: the sign-in settings of ca-custom-web now let /setup/mail-approval through"
oai_has "READY: updated"
oai_has "will open without a sign-in"
jq -e '.properties.globalValidation.excludedPaths == ["/favicon.ico", "/apple-touch-icon.png", "/brand/fdai-favicon.svg", "/teams", "/api/v1/outside-calls", "/setup/mail-approval"] and .properties.platform.enabled' "$MOCK_AUTH_FILE" >/dev/null || oai_fail "wrong sign-in settings"
oai_run 0 "${MAIL_BASE[@]}" --dry-run
! grep -q "where the approval returns\|will open without a sign-in" "$TMPDIR_TEST/oai.out" || oai_fail "the exceptions must be added once"
rm -f "$MOCK_AUTH_FILE"
oai_run 0 "${MAIL_BASE[@]}" --skip-auth-repair --dry-run
! grep -q "where the approval returns\|will open without a sign-in" "$TMPDIR_TEST/oai.out" || oai_fail "--skip-auth-repair must keep the sign-in settings"
unset MOCK_AUTH_FILE MOCK_EASY_AUTH MOCK_ENTRA_SECRET
export FDAI_SKIP_M365_MAIL_APP=1

echo "[test] 49c. The mail Logic App is listed first, prepared after approval, and never blocks the update"
export FDAI_SKIP_MAIL_LOGIC_APP=0
LOGIC_URL=https://prod-1.koreacentral.logic.azure.com/workflows/abc/triggers/manual/paths/invoke
logic_writes() { grep -cE "rest --method PUT .*logic-fdai-mail|FDAI_MAIL_LOGIC_APP_URL=" "$MOCK_LOG" || true; }
current_images; add_openai "" "" ""; mail_env
oai_run 0 "${MAIL_BASE[@]}" --dry-run
oai_has "Mail Logic App   : WILL BE PREPARED"
oai_has "create the Logic App 'logic-fdai-mail' that only the Console and Core can call"
oai_has "let the console managed identity p-web manage that connection only"
oai_has "tell the Console and Core its address"
[[ "$(logic_writes)" == "0" ]] || oai_fail "a dry run must not write"
MOCK_MAIL_LOGIC=denied oai_run 0 "${MAIL_BASE[@]}" --yes
oai_has "the mail Logic App is not complete (ERROR: (AuthorizationFailed) no right)"
oai_has "READY: updated"
! grep -q "FDAI_MAIL_LOGIC_APP_URL=" "$MOCK_LOG" || oai_fail "no address may be invented"
MOCK_FAIL_MAIL_ENV=logic oai_run 0 "${MAIL_BASE[@]}" --yes
oai_has "ca-custom-web did not become ready with the mail Logic App settings; restoring the previous values"
rm -f "$STATE_DIR"/mail-{workflow,connection}
oai_run 0 "${MAIL_BASE[@]}" --yes
grep -q "containerapp update .*-n ca-custom-web .*--set-env-vars FDAI_MAIL_LOGIC_APP_URL=$LOGIC_URL FDAI_MAIL_CONNECTION_ID=/subscriptions/.*/Microsoft.Web/connections/logic-fdai-mail " "$MOCK_LOG" || oai_fail "the Console must learn the address and the connection"
grep -q "containerapp update .*-n ca-custom-core .*--set-env-vars FDAI_MAIL_LOGIC_APP_URL=$LOGIC_URL -o" "$MOCK_LOG" || oai_fail "Core must learn the address only"
oai_has "READY: updated"
oai_run 0 "${MAIL_BASE[@]}" --skip-mail-logic-app
oai_has "No changes needed"
rm -f "$STATE_DIR"/mail-{workflow,connection}
export FDAI_SKIP_MAIL_LOGIC_APP=1

echo "[test] PASS: the access checks passed."
