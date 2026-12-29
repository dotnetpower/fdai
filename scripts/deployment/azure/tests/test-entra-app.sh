#!/usr/bin/env bash
# Offline tests for lib/entra-app.sh. No Azure calls.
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
