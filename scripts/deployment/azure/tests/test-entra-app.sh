#!/usr/bin/env bash
# Offline tests for lib/entra-app.sh. No Azure calls.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail
SD="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
source "$SD/lib/entra-app.sh"
fail() { echo "FAIL: $*" >&2; exit 1; }
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT

APP_ID=00000000-0000-0000-0000-0000000000a1 ENTRA_APP_NAME=console SCOPE_ID=scope-new
ROLE_OWNER=owner-new ROLE_APPROVER=approver-new ROLE_CONTRIB=contributor-new ROLE_READER=reader-new
export EXISTING='{"id":"obj","web":{"redirectUris":["https://old"]},"api":{"oauth2PermissionScopes":[{"id":"scope-old","value":"access"},{"id":"other","value":"other"}],"preAuthorizedApplications":[{"appId":"x","delegatedPermissionIds":["y"]}]},"appRoles":[{"id":"owner-old","value":"Owner"},{"id":"custom","value":"Custom"}]}'

# Without Graph access, the printed command applies the whole sign-in setup and keeps existing values.
OBJ_ID="" CONSOLE_OWNER=00000000-0000-0000-0000-0000000000b2
handoff="$(entra_owner_handoff_json 0 "" '["https://new/.auth/login/aad/callback"]')"
[[ "$(jq -r .app_setup_required <<<"$handoff")" == true ]] || fail "missing sign-in setup is not reported"
mkdir "$T/bin"
cat > "$T/bin/az" <<'AZ'
#!/usr/bin/env bash
case "$*" in
  *"app show"*"--query"*) echo owner-old ;;
  *"app show"*) printf '%s' "$EXISTING" ;;
  *"sp show"*) echo sp-1 ;;
  "rest "*) printf '%s\n' "${@: -1}" >> "$OUT" ;;
esac
AZ
printf '#!/bin/sh\n' > "$T/bin/sleep"
chmod +x "$T/bin/"*
OUT="$T/bodies" PATH="$T/bin:$PATH" bash -euo pipefail -c "$(jq -r .grant_cli <<<"$handoff")"
[[ "$(wc -l < "$T/bodies")" == 3 ]] || fail "expected two app changes and one role assignment"
jq -se '.[0].web.redirectUris == ["https://new/.auth/login/aad/callback","https://old"]
  and .[0].spa.redirectUris == ["https://new/setup/logs"]
  and (.[0].api.oauth2PermissionScopes | map(.id)) == ["other","scope-old"]
  and (.[0].appRoles | map(.id)) == ["custom","owner-old","approver-new","contributor-new","reader-new"]
  and .[0].api.requestedAccessTokenVersion == 2
  and (.[0].optionalClaims | keys) == ["accessToken","idToken"]
  and (.[1].api.preAuthorizedApplications | map(.delegatedPermissionIds)) == [["y"],["scope-old"]]
  and .[2] == {principalId:"00000000-0000-0000-0000-0000000000b2",resourceId:"sp-1",appRoleId:"owner-old"}' \
  "$T/bodies" >/dev/null || fail "wrong requests: $(cat "$T/bodies")"
echo "PASS sign-in setup handoff"

# With Graph access only the Owner assignment is left, and an assigned Owner needs no command.
OBJ_ID=obj CONSOLE_OWNER=""
handoff="$(entra_owner_handoff_json 0 sp-1 '[]')"
jq -e '.app_setup_required == false and (.grant_cli | contains("--method PATCH") | not) and (.grant_cli | contains("<USER_OBJECT_ID>"))' <<<"$handoff" >/dev/null || fail "wrong Owner command"
CONSOLE_OWNER=owner@example.com
[[ "$(entra_owner_grant_cli)" == *'az ad user show --id "owner@example.com"'* ]] || fail "a user name must be resolved"
DEPLOYER_OID=me
jq -e '.assigned and .grant_cli == null and .assigned_principal_id == "me"' <<<"$(entra_owner_handoff_json 1 sp-1)" >/dev/null || fail "an assigned Owner still gets a command"
echo "PASS Owner handoff"

# An installing account without Entra rights: the sign-in part of the deployer, with a fake Azure CLI.
D="$SD/deploy-console-azure.sh"
{
  awk '/^APP_ID="\$\{ENTRA_APP_ID:-\}"/ {on=1} on {print} on && /emit_stage_done entra_app/ {last=1; next} last && /^fi$/ {exit}' "$D"
  awk '/^patch_entra_app\(\)/,/^}/' "$D"
  echo 'client_secret() {'
  awk '/^  ENTRA_SECRET=""$/ {on=1} /# Store the Entra client secret in Key Vault/ {on=0} on' "$D"
  echo '}'
} > "$T/deployer.sh"
grep -q 'ENTRA_SECRET_MISSING=1' "$T/deployer.sh" && grep -q 'patch_entra_app' "$T/deployer.sh" || fail "the deployer parts were not found"
cat > "$T/bin/az" <<'AZ'
#!/usr/bin/env bash
echo "$*" >> "$CALLS"
denied() { echo "ERROR: Insufficient privileges to complete the operation." >&2; exit 1; }
case "$*" in
  "ad app list"*) printf '%s' "${FOUND:-}" ;;
  "ad app create"*) [[ "${CREATE:-denied}" != denied ]] || denied; [[ "$CREATE" != broken ]] || { echo "ERROR: Connection reset" >&2; exit 1; }; echo "$CREATE" ;;
  "ad app show"*"--query id"*) [[ -z "${READ:-}" ]] || echo obj ;;
  "ad app show"*"-o json"*) [[ -z "${READ:-}" ]] || echo '{"id":"obj"}' ;;
  "ad app show"*) ;;
  "ad app credential reset"*) denied ;;
  *"--method PATCH"*) denied ;;
  *authConfigs*) printf '%s' "${INSTALLED:-}" ;;
esac
AZ
cat > "$T/run.sh" <<'RUN'
set -euo pipefail
source "$SD/lib/entra-app.sh"
ENTRA_APP_NAME=fdai-console-test RUNTIME=aca SUB_HASH=abc SUB_ID=sub RG=rg CA_CONSOLE_NAME=con REGION=koreacentral ARM_ENDPOINT=https://arm
TENANT_ID=00000000-0000-0000-0000-0000000000f0 TEMP_FILES=() ENTRA_OWNER_ROLE_ASSIGNED=0 ENTRA_SP_OBJECT_ID=""
DEPLOYER_OID=00000000-0000-0000-0000-0000000000d0 DEPLOYER_PRINCIPAL_OID=$DEPLOYER_OID EXPLICIT_DEPLOYER_OID=0 ACTIVE_AZ_USER=me
CONSOLE_OWNER=$DEPLOYER_OID
can_auto_skip_stage() { return 0; }
emit_stage_start() { :; }; emit_stage_done() { :; }; emit_stage_skipped() { :; }; emit_stage_repaired() { :; }; report_stage_drift() { :; }
uuid5_dns() { echo "id-$1"; }
validate_entra_client_secret() { [[ "$3" == good ]]; }
source "$T/deployer.sh"
patch_entra_app '["https://con/.auth/login/aad/callback"]'
client_secret
jq -c --arg app "$APP_ID" --arg secret "$ENTRA_SECRET" '. + {app: $app, secret: $secret}' <<<"$(entra_owner_handoff_json 0 "" "$ENTRA_REDIRECTS_JSON")" > "$T/result"
entra_print_handoff "$(cat "$T/result")" > "$T/todo"
RUN
export SD T CALLS="$T/calls" HOME="$T"
sign_in() { : > "$CALLS"; : > "$T/result"; env PATH="$T/bin:$PATH" "$@" bash "$T/run.sh" > "$T/log" 2>&1; }
NONE=00000000-0000-0000-0000-000000000000 REAL=00000000-0000-0000-0000-0000000000a9

sign_in DEPLOYER_IS_MANAGED_IDENTITY=0 || fail "a missing right to register apps stopped the installation: $(cat "$T/log")"
jq -e --arg none "$NONE" '.app == $none and .entra_app_id == null and .continue_required and .app_setup_required and (.secret | length) == 64
  and (.grant_cli | contains("az ad app create")) and (.grant_cli | contains("app owner add")) and (.grant_cli | contains("credential reset") | not)' "$T/result" >/dev/null || fail "wrong result without a sign-in app: $(cat "$T/result")"
grep -q 'run this installation again' "$T/todo" || fail "the last step is not printed"
! grep -qi 'insufficient privileges\|FDAI_PRIVILEGED_HANDOFF' "$T/log" || fail "the setup page would report a later failure as missing Entra rights"
jq -r .grant_cli "$T/result" | bash -n || fail "the command for the administrator is not valid"
sign_in DEPLOYER_IS_MANAGED_IDENTITY=1 || fail "a managed identity stopped the installation"
jq -e '(.grant_cli | contains("credential reset")) and (.grant_cli | contains("app owner add") | not)' "$T/result" >/dev/null || fail "a managed identity needs the client secret from the administrator"
! sign_in DEPLOYER_IS_MANAGED_IDENTITY=0 CREATE=broken || fail "a network error must still stop"
echo "PASS an installation without Entra rights goes on"

# The account cannot read the directory, but the installed Console already has its app and secret.
sign_in DEPLOYER_IS_MANAGED_IDENTITY=0 INSTALLED="$REAL" EXISTING_ENTRA_AUTH_SECRET=good || fail "an update of the installation stopped"
jq -e --arg real "$REAL" '.app == $real and .secret == "good" and .continue_required == false' "$T/result" >/dev/null || fail "a working sign-in was replaced: $(cat "$T/result")"
# The administrator made the app, but the client secret is still refused.
sign_in DEPLOYER_IS_MANAGED_IDENTITY=0 FOUND="$REAL" READ=1 || fail "a refused change of the app stopped the installation: $(cat "$T/log")"
jq -e --arg real "$REAL" '.app == $real and .entra_app_id == $real and .continue_required and .app_setup_required' "$T/result" >/dev/null || fail "wrong result with a refused secret"
# The same with a client secret from the administrator: nothing is left to continue.
mkdir -p "$T/.fdai"; echo good > "$T/.fdai/entra-client-secret"
sign_in DEPLOYER_IS_MANAGED_IDENTITY=1 ENTRA_APP_ID="$REAL" || fail "a prepared app and secret stopped the installation"
jq -e '.secret == "good" and .continue_required == false' "$T/result" >/dev/null || fail "the prepared client secret is not used"
echo "PASS later runs keep or complete the sign-in"
