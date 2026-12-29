#!/usr/bin/env bash
# Console sign-in settings of the Entra app, shared by the deployer and the administrator handoff.
# A Managed Identity usually has no Microsoft Graph access, so the deployer prints one command block
# that applies the same settings. The filters must not contain a single quote: the block quotes them.

# shellcheck disable=SC2034,SC2016
ENTRA_APP_PATCH_JQ='
([$app.api.oauth2PermissionScopes[]? | select(.value == "access") | .id][0] // $sid) as $scope
| ([["Owner", $own], ["Approver", $apr], ["Contributor", $con], ["Reader", $rdr]]
   | map(. as [$name, $new]
     | {allowedMemberTypes: ["User"], description: ("FDAI " + $name), displayName: $name, isEnabled: true, value: $name,
        id: ([$app.appRoles[]? | select(.value == $name) | .id][0] // $new)})) as $roles
| {
    identifierUris: ((($app.identifierUris // []) + ["api://" + $appId]) | unique),
    web: {
      redirectUris: ((($app.web.redirectUris // []) + $add) | unique),
      implicitGrantSettings: (($app.web.implicitGrantSettings // {}) + {enableIdTokenIssuance: true})
    },
    spa: {redirectUris: ((($app.spa.redirectUris // [])
      + [$add[] | select(contains("/.auth/")) | split("/.auth/")[0] + "/setup/logs"]) | unique)},
    api: {
      requestedAccessTokenVersion: 2,
      oauth2PermissionScopes: ([$app.api.oauth2PermissionScopes[]? | select(.value != "access" and .id != $scope)] + [{
        adminConsentDescription: "Access FDAI Operator API", adminConsentDisplayName: "Access FDAI Operator API",
        userConsentDescription: "Access FDAI Operator API", userConsentDisplayName: "Access FDAI Operator API",
        id: $scope, isEnabled: true, type: "User", value: "access"}])
    },
    appRoles: ([$app.appRoles[]? | select(.value as $v | .id as $i | $roles | all(.value != $v and .id != $i))] + $roles),
    optionalClaims: (["idToken", "accessToken"] | map({(.): [{name: "idtyp", essential: false}]}) | add)
  }'

# Lets the Azure CLI request a Console access grant. Graph rejects this in the same PATCH as a new scope.
# shellcheck disable=SC2034,SC2016
ENTRA_PREAUTH_JQ='
"04b07795-8ddb-461a-bbee-02f9e1bf7b46" as $cli
| ([$app.api.oauth2PermissionScopes[]? | select(.value == "access") | .id][0] // $sid) as $scope
| ($app.api.preAuthorizedApplications // []) as $existing
| {api: {preAuthorizedApplications: ([$existing[] | select(.appId != $cli)] + [{
    appId: $cli,
    delegatedPermissionIds: (([$existing[] | select(.appId == $cli) | .delegatedPermissionIds[]?] + [$scope]) | unique)
  }])}}'

entra_app_setup_pending() {
  [[ -n "${APP_ID:-}" ]] && [[ -z "${OBJ_ID:-}" || "${FDAI_SKIP_ENTRA_GRAPH_MUTATION:-0}" == "1" ]]
}

# Prints the assignments of USER_OID for the owner that the operator named, or a placeholder.
_entra_owner_line() {
  local owner="${CONSOLE_OWNER:-<USER_OBJECT_ID>}"
  if [[ "$owner" =~ ^[0-9a-fA-F-]{36}$ || "$owner" == "<USER_OBJECT_ID>" ]]; then
    printf 'USER_OID="%s"\n' "$owner"
  else
    printf 'USER_OID=$(az ad user show --id "%s" --query id -o tsv)\n' "$owner"
  fi
}

# The command an Entra administrator runs once so that people can sign in. Without Graph access it
# also applies the sign-in settings. Argument: redirect URI list as JSON.
entra_owner_grant_cli() {
  local redirects="${1:-[]}"
  [[ -n "${APP_ID:-}" ]] || return 0
  echo "# Run once as Entra Application Administrator or Cloud Application Administrator."
  if entra_app_setup_pending; then
    cat <<EOF
# Needs bash, Azure CLI, and jq. Azure Cloud Shell has all of them.
APP_ID="${APP_ID}"
$(_entra_owner_line)
APP_JSON=\$(az ad app show --id "\$APP_ID" -o json)
APP_URI="https://graph.microsoft.com/v1.0/applications/\$(printf '%s' "\$APP_JSON" | jq -r .id)"
az rest --method PATCH --uri "\$APP_URI" --headers "Content-Type=application/json" --body "\$(jq -cn --argjson app "\$APP_JSON" --arg appId "\$APP_ID" --argjson add '${redirects}' --arg sid "${SCOPE_ID}" --arg own "${ROLE_OWNER}" --arg apr "${ROLE_APPROVER}" --arg con "${ROLE_CONTRIB}" --arg rdr "${ROLE_READER}" '${ENTRA_APP_PATCH_JQ}')"
# Microsoft Graph needs a few seconds before it accepts the new scope.
for _ in 1 2 3 4 5 6; do
  sleep 5
  az rest --method PATCH --uri "\$APP_URI" --headers "Content-Type=application/json" --body "\$(jq -cn --argjson app "\$APP_JSON" --arg sid "${SCOPE_ID}" '${ENTRA_PREAUTH_JQ}')" && break
done
EOF
  else
    printf 'APP_ID="%s"\n' "$APP_ID"
    _entra_owner_line
  fi
  cat <<'EOF'
SP_ID=$(az ad sp show --id "$APP_ID" --query id -o tsv 2>/dev/null || az ad sp create --id "$APP_ID" --query id -o tsv)
ROLE_ID=$(az ad app show --id "$APP_ID" --query "appRoles[?value=='Owner'].id | [0]" -o tsv)
az rest --method POST --uri "https://graph.microsoft.com/v1.0/servicePrincipals/${SP_ID}/appRoleAssignedTo" --headers "Content-Type=application/json" --body '{"principalId":"'"$USER_OID"'","resourceId":"'"$SP_ID"'","appRoleId":"'"$ROLE_ID"'"}'
EOF
}

# Prints the owner_role_handoff object. Arguments: 1 when the owner has the role, service principal
# id, redirect URI list as JSON.
entra_owner_handoff_json() {
  local assigned=false pending=false principal="" cli=""
  if [[ "$1" == "1" ]]; then
    assigned=true principal="${DEPLOYER_OID:-}"
  else
    cli="$(entra_owner_grant_cli "${3:-[]}")"
    entra_app_setup_pending && pending=true
  fi
  jq -cn --argjson assigned "$assigned" --argjson pending "$pending" --arg app_id "${APP_ID:-}" \
    --arg app_name "${ENTRA_APP_NAME:-}" --arg sp_id "${2:-}" --arg role_id "${ROLE_OWNER:-}" \
    --arg principal "$principal" --arg cli "$cli" '
    def opt: if . == "" then null else . end;
    {assigned: $assigned, app_setup_required: $pending, entra_app_id: ($app_id | opt), entra_app_name: ($app_name | opt),
     service_principal_id: ($sp_id | opt), owner_role_id: ($role_id | opt), assigned_principal_id: ($principal | opt),
     grant_cli: ($cli | opt)}'
}
