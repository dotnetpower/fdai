#!/usr/bin/env bash
# Console sign-in settings of the Entra app, shared by the deployer and the administrator handoff.
# A Managed Identity usually has no Microsoft Graph access, so the deployer prints one command block
# that applies the same settings. The filters must not contain a single quote: the block quotes them.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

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

# The client id of a Console without a sign-in app. No app has it, so nobody can sign in.
ENTRA_APP_NONE="00000000-0000-0000-0000-000000000000"

# True when Microsoft Entra ID refused the request because of the rights of this account or a sign-in
# policy. Another administrator can do it later. Every other error can pass by itself and still stops.
entra_denied() {
  grep -qiE -- 'Insufficient privileges|Authorization_RequestDenied|Forbidden|Conditional Access|AADSTS(50076|50079|50105|53000|53001|53002|53003|530003|65001)|does not have permission' <<<"$1"
}

# Leaves a refused change of the sign-in app to an administrator. Arguments: what failed, error text.
entra_defer() {
  if ! entra_denied "$2"; then
    echo "ERROR: $1: $2" >&2
    return 1
  fi
  # Without the text of Azure: the setup page would take it for the reason of a later, different failure.
  echo "[deploy-console-azure] WARNING: $1, because this account has no permission for it. The installation goes on. An Entra administrator runs the command printed at the end, so that people can sign in."
  FDAI_SKIP_ENTRA_GRAPH_MUTATION=1
}

# The sign-in app that an installed Console already uses. An account that cannot read the directory must
# not replace it. Uses the runtime names of the deployer.
entra_installed_app_id() {
  local id=""
  if [[ "${RUNTIME:-}" == "aca" ]]; then
    id="$(az rest --method GET \
      --uri "${ARM_ENDPOINT}/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/containerApps/${CA_CONSOLE_NAME}/authConfigs/current?api-version=2025-01-01" \
      --query properties.identityProviders.azureActiveDirectory.registration.clientId -o tsv 2>/dev/null || true)"
  elif command -v kubectl >/dev/null 2>&1; then
    id="$(kubectl -n "${K8S_NAMESPACE:-fdai}" get deployment/fdai-console-v1 -o json 2>/dev/null \
      | jq -r '[.spec.template.spec.containers[0].env[]? | select(.name == "FDAI_API_AUDIENCE") | .value][0] // "" | ltrimstr("api://")' 2>/dev/null || true)"
  fi
  [[ "$id" =~ ^[0-9a-fA-F-]{36}$ && "$id" != "$ENTRA_APP_NONE" ]] && printf '%s' "$id"
  return 0
}

# True when the installation has to be continued after the administrator ran the command, because this
# Console does not have its app or its client secret yet.
entra_continue_required() {
  [[ "${APP_ID:-}" == "$ENTRA_APP_NONE" || "${ENTRA_SECRET_MISSING:-0}" == "1" ]]
}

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

# Sets APP_ID in the administrator's shell. A missing app is created in the tenant of this installation.
_entra_app_line() {
  if [[ "${APP_ID:-}" != "$ENTRA_APP_NONE" ]]; then
    printf 'APP_ID="%s"\n' "$APP_ID"
    return 0
  fi
  cat <<EOF
APP_ID=""
if [ "\$(az account show --query tenantId -o tsv)" = "${TENANT_ID:-}" ]; then
  APP_ID=\$(az ad app list --filter "displayName eq '${ENTRA_APP_NAME}'" --query "[0].appId" -o tsv)
  [ -n "\$APP_ID" ] || APP_ID=\$(az ad app create --display-name "${ENTRA_APP_NAME}" --sign-in-audience AzureADMyOrg --enable-id-token-issuance true --query appId -o tsv)
else
  echo "Sign in to the tenant of FDAI first: az login --tenant ${TENANT_ID:-}"
fi
EOF
}

# What the installation still needs from the administrator. A person who installs becomes an owner of the
# app and the installation makes the client secret itself. A managed identity cannot do that.
_entra_continue_lines() {
  entra_continue_required || return 0
  if [[ "${DEPLOYER_IS_MANAGED_IDENTITY:-0}" != "1" ]]; then
    printf '# The installing account becomes an owner of this app, so that the installation can create its client secret.\n'
    printf 'az ad app owner add --id "$APP_ID" --owner-object-id "%s"\n' "${DEPLOYER_PRINCIPAL_OID:-${DEPLOYER_OID:-<INSTALLER_OBJECT_ID>}}"
  elif [[ "${ENTRA_SECRET_MISSING:-0}" == "1" ]]; then
    printf '# Prints the client secret once. Save it on the installing VM: ( umask 077; mkdir -p ~/.fdai; cat > ~/.fdai/entra-client-secret )\n'
    printf 'az ad app credential reset --id "$APP_ID" --append --display-name "aca-easy-auth-%s" --years 1 --query password -o tsv\n' "${REGION:-}"
  fi
  printf 'echo "Entra App ID: $APP_ID"\n'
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
$(_entra_app_line)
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
    _entra_app_line
    _entra_owner_line
  fi
  cat <<'EOF'
SP_ID=$(az ad sp show --id "$APP_ID" --query id -o tsv 2>/dev/null || az ad sp create --id "$APP_ID" --query id -o tsv)
ROLE_ID=$(az ad app show --id "$APP_ID" --query "appRoles[?value=='Owner'].id | [0]" -o tsv)
az rest --method POST --uri "https://graph.microsoft.com/v1.0/servicePrincipals/${SP_ID}/appRoleAssignedTo" --headers "Content-Type=application/json" --body '{"principalId":"'"$USER_OID"'","resourceId":"'"$SP_ID"'","appRoleId":"'"$ROLE_ID"'"}'
EOF
  _entra_continue_lines
}

# Prints the command for people who install without the setup page. Argument: owner_role_handoff object.
entra_print_handoff() {
  local cli
  cli="$(jq -r '.grant_cli // empty' <<<"${1:-null}")"
  [[ -n "$cli" ]] || return 0
  printf '\n[deploy-console-azure] TO DO: the sign-in to Console is not finished. An Entra administrator runs this once:\n%s\n' "$cli"
  if entra_continue_required; then
    echo "[deploy-console-azure] TO DO: then run this installation again with the same settings${ENTRA_APP_NAME:+ (or with --entra-app-id <Entra App ID>)}. It only adds the sign-in."
  fi
}

# Prints the owner_role_handoff object. Arguments: 1 when the owner has the role, service principal
# id, redirect URI list as JSON.
entra_owner_handoff_json() {
  local assigned=false pending=false again=false app_id="${APP_ID:-}" principal="" cli=""
  if [[ "$1" == "1" ]]; then
    assigned=true principal="${DEPLOYER_OID:-}"
  else
    cli="$(entra_owner_grant_cli "${3:-[]}")"
    entra_app_setup_pending && pending=true
  fi
  entra_continue_required && again=true
  [[ "$app_id" != "$ENTRA_APP_NONE" ]] || app_id=""
  jq -cn --argjson assigned "$assigned" --argjson pending "$pending" --argjson again "$again" --arg app_id "$app_id" \
    --arg app_name "${ENTRA_APP_NAME:-}" --arg sp_id "${2:-}" --arg role_id "${ROLE_OWNER:-}" \
    --arg principal "$principal" --arg cli "$cli" '
    def opt: if . == "" then null else . end;
    {assigned: $assigned, app_setup_required: $pending, continue_required: $again, entra_app_id: ($app_id | opt), entra_app_name: ($app_name | opt),
     service_principal_id: ($sp_id | opt), owner_role_id: ($role_id | opt), assigned_principal_id: ($principal | opt),
     grant_cli: ($cli | opt)}'
}
