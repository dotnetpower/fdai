# shellcheck shell=bash
# Synthetic az, curl and kubectl for the update suites. The suite sets TMPDIR_TEST and SCRIPTS_DIR first.
# ---------------------------------------------------------------------------
# Shared mock toolchain (az, curl, kubectl)
# ---------------------------------------------------------------------------

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

export FDAI_SKIP_AI_MODEL="${FDAI_SKIP_AI_MODEL:-1}" # only test-update-ai-model.sh connects or creates a model
export FDAI_INSTALLATION_STATUS_AFTER_SECONDS=0 # it outlives the run; one test turns it on
MOCK_BIN="$TMPDIR_TEST/bin"
STATE_DIR="$TMPDIR_TEST/state"
mkdir -p "$MOCK_BIN" "$STATE_DIR"

DG_OLD="sha256:1111111111111111111111111111111111111111111111111111111111111111"
DG_CORE="sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
DG_OP="sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
DG_WEB="sha256:cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc"
DG_MIG="sha256:dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd"

write_catalog() {
  local expires_at="$1"
  local file="$2"
  local m_old m_new m_rec
  m_old="$(jq -cn --arg dg "$DG_OLD" '{
    schema_version:"fdai.application-release.v1", release_id:"1.2.0",
    source_commit:"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", schema_target:10,
    distributions:{oci:{registry:"pubfdai.azurecr.io", anonymous_pull:true}},
    images:[
      {component:"core-control-plane", repository:"fdai-core-control-plane", image_digest:$dg},
      {component:"operator-service", repository:"fdai-operator-service", image_digest:$dg},
      {component:"console-v1", repository:"fdai-console-v1", image_digest:$dg}
    ]
  }')"
  m_new="$(jq -cn --arg c "$DG_CORE" --arg o "$DG_OP" --arg w "$DG_WEB" --arg m "$DG_MIG" '{
    schema_version:"fdai.application-release.v1", release_id:"1.10.0",
    source_commit:"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", schema_target:12,
    distributions:{oci:{registry:"pubfdai.azurecr.io", anonymous_pull:true}},
    images:[
      {component:"core-control-plane", repository:"fdai-core-control-plane", image_digest:$c},
      {component:"operator-service", repository:"fdai-operator-service", image_digest:$o},
      {component:"console-v1", repository:"fdai-console-v1", image_digest:$w},
      {component:"pg-migrator", repository:"fdai-pg-migrator", image_digest:$m}
    ]
  }')"
  m_rec="$(jq -cn --arg dg "$DG_WEB" '{
    schema_version:"fdai.application-release.v1", release_id:"9.0.0",
    source_commit:"cccccccccccccccccccccccccccccccccccccccc", schema_target:99,
    distributions:{oci:{registry:"pubfdai.azurecr.io", anonymous_pull:true}},
    images:[
      {component:"core-control-plane", repository:"fdai-core-control-plane", image_digest:$dg},
      {component:"operator-service", repository:"fdai-operator-service", image_digest:$dg},
      {component:"console-v1", repository:"fdai-console-v1", image_digest:$dg}
    ]
  }')"
  jq -cn \
    --arg exp "$expires_at" \
    --arg m_old "$m_old" --arg m_new "$m_new" --arg m_rec "$m_rec" \
    '{
      schema_version: "fdai.release-catalog-export.v1",
      expires_at: $exp,
      channels: { RELEASE: ["1.2.0", "1.10.0", "9.0.0"] },
      releases: [
        { id: "1.2.0", published_at: "2026-01-01T00:00:00Z", recalled_at: null, channels: ["RELEASE"], manifest: $m_old },
        { id: "1.10.0", published_at: "2026-06-01T00:00:00Z", recalled_at: null, channels: ["RELEASE"], manifest: $m_new },
        { id: "9.0.0", published_at: "2026-07-01T00:00:00Z", recalled_at: "2026-07-02T00:00:00Z", channels: ["RELEASE"], manifest: $m_rec }
      ]
    }' > "$file"
}

cat > "$MOCK_BIN/curl" <<'MOCK_CURL'
#!/usr/bin/env bash
set -euo pipefail
out_file=""
url=""
write_out=""
dump_headers=0
while [[ $# -gt 0 ]]; do
  case "$1" in
    -o) out_file="$2"; shift 2 ;;
    -w) write_out="$2"; shift 2 ;;
    -D) dump_headers=1; shift 2 ;;
    -H|-m|--connect-timeout|--max-time|--retry|--retry-delay|--proto|--data-binary|-X|-d|-A) shift 2 ;;
    -fsSL|-fsS|-sS|--http1.1|--tlsv1.2) shift ;;
    http://*|https://*) url="$1"; shift ;;
    *) shift ;;
  esac
done
if [[ "$url" == *"/oauth2/v2.0/token" ]]; then
  body="$(cat || true)"
  if [[ "$body" == *"clean-rotated-secret"* || "$body" == *"valid-entra-secret"* ]]; then
    echo '{"token_type":"Bearer","access_token":"mock-tok"}'
  else
    echo '{"error":"invalid_client","error_codes":[7000215]}'
  fi
  exit 0
fi
if [[ "$url" == https://prices.azure.com/* ]]; then
  echo "${MOCK_PRICES:-{\}}"
  exit 0
fi
if [[ "$url" == *"/auth/config" ]]; then
  echo '{}'
  exit 0
fi
if [[ "$url" == *"/v1/installation-reports" ]]; then
  echo "REPORT: $url" >> "$MOCK_LOG"
  printf 202
  exit 0
fi
if [[ "$url" == *"/v1/catalog/export" || "$url" == *"/v1/catalog/export?"* ]]; then
  echo "LIST: $url" >> "$MOCK_LOG"
  [[ "$url" != *"?"* || "${MOCK_STATUS_REFUSED:-0}" == "0" ]] || exit 22
  if [[ -n "$out_file" ]]; then
    cp "$MOCK_CATALOG_FILE" "$out_file"
  else
    cat "$MOCK_CATALOG_FILE"
  fi
  exit 0
fi
if [[ "$url" == *"/v1/catalog" ]]; then
  if [[ -n "${MOCK_CATALOG_ALREADY_REGISTERED:-}" ]]; then
    printf '{"revision":1,"releases":[{"id":"%s"}]}\n' "$MOCK_CATALOG_ALREADY_REGISTERED"
  else
    echo '{"revision":1,"releases":[]}'
  fi
  exit 0
fi
if [[ "$url" == *"/v1/releases/"*"/publish" && -n "${MOCK_PUBLISH_VERSION:-}" ]]; then
  tmp_cat="${MOCK_CATALOG_FILE}.tmp"
  jq --arg v "$MOCK_PUBLISH_VERSION" '.releases += [{id:$v, published_at:"2026-12-23T00:00:00Z", recalled_at:null, channels:["DEV"], digest:"sha256:1234", signature:"sig", manifest:"{}"}]' "$MOCK_CATALOG_FILE" > "$tmp_cat"
  mv "$tmp_cat" "$MOCK_CATALOG_FILE"
  echo '{}'
  exit 0
fi
if [[ "$url" == *"/healthz" || "$url" == *"/readyz" ]]; then
  code="${MOCK_HEALTH_CODE:-200}"
  printf '%s' "$code"
  exit 0
fi
if [[ "$url" == *"/api/v1/meta" ]]; then
  printf '%s' "${MOCK_UNAUTH_META_CODE:-401}"
  exit 0
fi
if [[ "$url" == *"/api/v1/subscription-shield/inbox-alerts/action" ]]; then
  printf '%s' "${MOCK_UNAUTH_MUT_CODE:-401}"
  exit 0
fi
if [[ "$dump_headers" -eq 1 ]]; then
  if [[ "${MOCK_ROOT_REDIRECT_BROKEN:-0}" == "1" ]]; then
    printf 'HTTP/2 500\r\ncontent-type: text/html\r\n\r\n'
  else
    printf 'HTTP/2 302\r\nlocation: https://login.microsoftonline.com/22222222-3333-4444-5555-666666666666/oauth2/v2.0/authorize\r\n\r\n'
  fi
  exit 0
fi
exit 0
MOCK_CURL
chmod +x "$MOCK_BIN/curl"

cat > "$MOCK_BIN/az" <<'MOCK_AZ'
#!/usr/bin/env bash
set -euo pipefail
echo "AZ: $*" >> "$MOCK_LOG"

case "$*" in
  "acr repository show-tags "*"--repository fdai-pg-migrator "*) echo "${MOCK_MIG_CACHED:-false}" ;;
  "cognitiveservices account list "*) echo '[]' ;;
  "identity list "*)
    echo '[{"id":"/uami/core","clientId":"cid-fdai-core-control-plane","principalId":"p-core"},{"id":"/uami/ops","clientId":"cid-fdai-operator-service","principalId":"p-ops"},{"id":"/uami/web","clientId":"cid-web","principalId":"p-web"}]' ;;
  "provider show -n Microsoft.Logic "*|"provider show -n Microsoft.Web "*) echo Registered ;;
  "rest --method "*"/logic-fdai-mail?api-version="*)
    if [[ "$*" == *"/workflows/"* ]]; then f="$STATE_DIR/mail-workflow"; else f="$STATE_DIR/mail-connection"; fi
    if [[ "$3" == "PUT" ]]; then
      [[ "${MOCK_MAIL_LOGIC:-}" != "denied" ]] || { echo "ERROR: (AuthorizationFailed) no right" >&2; exit 1; }
      while [[ "$1" != "--body" ]]; do shift; done
      jq -c '.properties.accessEndpoint = "https://prod-1.koreacentral.logic.azure.com:443/workflows/abc"' <<<"$2" > "$f"
    fi
    [[ -e "$f" ]] || { echo "ERROR: Not Found(ResourceNotFound)" >&2; exit 3; }
    cat "$f" ;;
  "rest --method GET "*"servicePrincipals(appId="*)
    echo '{"id":"graph-sp","appRoles":[{"id":"role-photo","value":"ProfilePhoto.Read.All","allowedMemberTypes":["Application"]}]}' ;;
  "rest --method GET "*"/servicePrincipals/p-web/appRoleAssignments"*)
    if [[ "${MOCK_PHOTO_HELD:-0}" == "1" ]]; then echo '{"value":[{"resourceId":"graph-sp","appRoleId":"role-photo"}]}'; else echo '{"value":[]}'; fi ;;
  "rest --method POST "*"Microsoft.ResourceGraph"*)
    echo '{"data":[{"id":"/subscriptions/sub-ai/accounts/oai-1","name":"oai-1","resourceGroup":"rg-ai","properties":{"customSubDomainName":"oai-1","endpoint":"https://oai-1.openai.azure.com/"}}]}' ;;
  "role assignment list "*)
    [[ "${MOCK_ROLE_READ:-ok}" == "ok" ]] || exit 1
    if [[ -n "${MOCK_ROLE_HELD:-}" && " $MOCK_ROLE_HELD " == *" $5 "* ]]; then echo '["Cognitive Services OpenAI User"]'; else echo '[]'; fi ;;
  "role assignment create "*)
    if [[ "${MOCK_ROLE_DENY:-0}" == "1" ]]; then echo "ERROR: (AuthorizationFailed) no roleAssignments/write" >&2; exit 1; fi ;;
  "account set "*) exit 0 ;;
  "version"*) echo '{"azure-cli":"2.89.1"}' ;;
  "account get-access-token "*) exit 0 ;;
  "account show"*) echo "11111111-2222-3333-4444-555555555555" ;;
  "group exists "*) echo "true" ;;
  "group show "*fdai-installation-report*) echo "${MOCK_REPORT_CHOICE:-}" ;;
  "group show "*"--query tags "*) echo "${MOCK_GROUP_TAGS:-null}" ;;
  "group show "*)
    if [[ "${MOCK_GROUP_SHOW_FAIL:-0}" == "1" ]]; then
      echo "ERROR: (TooManyRequests) Rate limit exceeded. Retry-After: 0" >&2
      exit 1
    fi
    echo "koreacentral"
    ;;
  "containerapp job list "*)
    if [[ -n "${MOCK_ACA_JOBS_FILE:-}" ]]; then cat "$MOCK_ACA_JOBS_FILE"; else echo "[]"; fi
    ;;
  "containerapp job update "*)
    job="" img=""
    args=("$@")
    for ((i=0; i<${#args[@]}; i++)); do
      if [[ "${args[$i]}" == "-n" ]]; then job="${args[$((i+1))]}"; fi
      if [[ "${args[$i]}" == "--image" ]]; then img="${args[$((i+1))]}"; fi
    done
    printf '%s' "$img" > "$STATE_DIR/jobimg_${job}"
    ;;
  "containerapp job show -g "*" -n caj-fdai-canary "*)
    img="$(cat "$STATE_DIR/jobimg_caj-fdai-canary" 2>/dev/null || echo "")"
    jq -cn --arg img "$img" '{provisioningState:"Succeeded", template:{containers:[{name:"caj-fdai-canary", image:$img}]}}'
    ;;
  "containerapp env show --ids "*customerId*) echo "${MOCK_LOG_CUSTOMER:-}" ;;
  "monitor log-analytics workspace list "*customerId*) echo "/subscriptions/s/resourceGroups/g/providers/Microsoft.OperationalInsights/workspaces/w" ;;
  "rest --method post "*"/workspaces/w/query"*) printf '%s\n' "${MOCK_LOG_ROWS:-}" ;;
  "containerapp logs show "*) printf '%s\n' "${MOCK_LOG_STREAM:-}"; sleep "${MOCK_LOG_STREAM_SLEEP:-0}" ;;
  "containerapp env show --ids "*infrastructureSubnetId*) echo "${MOCK_SUBNET_ID:-}" ;;
  "containerapp env show --ids "*)
    echo "${MOCK_ACA_ENV_INTERNAL:-false}"
    ;;
  "containerapp list "*)
    if [[ "${MOCK_MODE:-aca}" == "aks" ]]; then
      echo "[]"
    else
      cat "$MOCK_ACA_LIST"
    fi
    ;;
  "containerapp show "*)
    if [[ "$*" == *"--query properties.provisioningState"* ]]; then
      echo "Succeeded"
      exit 0
    fi
    if [[ "$*" == *"--query properties.latestReadyRevisionName"* || "$*" == *"--query properties.latestRevisionName"* ]]; then
      echo "rev-002"
      exit 0
    fi
    app=""
    args=("$@")
    for ((i=0; i<${#args[@]}; i++)); do
      if [[ "${args[$i]}" == "-n" ]]; then app="${args[$((i+1))]}"; fi
    done
    if [[ -e "$STATE_DIR/refused_${app}" ]]; then
      if [[ -n "${MOCK_REFUSE_ERROR:-}" && ! -s "$STATE_DIR/refused_${app}" ]]; then
        echo x > "$STATE_DIR/refused_${app}"; echo '{"provisioningState":"InProgress"}'; exit 0
      fi
      jq -c --arg n "$app" '.[] | select(.name == $n) | .properties | .provisioningState = "Failed" | .template.containers[0].image = "custacr123.azurecr.io/refused:9" | .latestRevisionName = "rev-001" | .runningStatus = "Running"' "$MOCK_ACA_LIST"
      exit 0
    fi
    img="$(cat "$STATE_DIR/img_${app}" 2>/dev/null || echo "")"
    show_count_file="$STATE_DIR/show_count_${app}"
    show_count=$(( $(cat "$show_count_file" 2>/dev/null || echo 0) + 1 ))
    printf '%s' "$show_count" > "$show_count_file"
    ready_rev="rev-002"
    if [[ "${MOCK_ACA_ASYNC_LAG_CALLS:-0}" -gt 0 && "$show_count" -le "${MOCK_ACA_ASYNC_LAG_CALLS:-0}" ]]; then
      ready_rev="rev-001"
    fi
    jq -cn --arg img "$img" --arg ready "$ready_rev" '{
      provisioningState: "Succeeded",
      latestRevisionName: "rev-002",
      latestReadyRevisionName: $ready,
      template: { containers: [{ image: $img }] }
    }'
    ;;
  "containerapp revision list "*)
    app="$(sed 's/.* -n \([^ ]*\).*/\1/' <<<"$*")"
    jq -c --arg n "$app" --arg stopped "${MOCK_STOPPED_REVISION:-}" '[.[] | select(.name == $n) | (.properties.latestRevisionName // .properties.latestReadyRevisionName) | {name: ., properties: {active: (. != $stopped)}}]' "$MOCK_ACA_LIST" ;;
  "containerapp revision show "*"--query properties.template "*)
    [[ -e "$STATE_DIR/base-template.json" ]] || { echo "ERROR: (RevisionNotFound) not found" >&2; exit 3; }
    app="$(sed 's/.* -n \([^ ]*\).*/\1/' <<<"$*")"
    jq -c --arg n "$app" '.[$n]' "$STATE_DIR/base-template.json" ;;
  "containerapp revision activate "*) exit 0 ;;
  "network vnet subnet show "*) cat "$STATE_DIR/subnet.json" ;;
  "network route-table show "*) cat "$STATE_DIR/route-table.json" ;;
  "network vnet peering list "*) if [[ "$*" == *vnet-hub* ]]; then cat "$STATE_DIR/hub-peerings.json" 2>/dev/null || echo '[]'; else cat "$STATE_DIR/peerings.json"; fi ;;
  "network private-endpoint list "*) echo "${MOCK_PRIVATE_ENDPOINTS:-[]}" ;;
  "lock list "*) echo "${MOCK_LOCKS:-[]}" ;;
  "containerapp revision show "*" --revision rev-001 --query properties"*)
    # What runs: the list of the mock has the images from before the run.
    app="$(sed 's/.* -n \([^ ]*\).*/\1/' <<<"$*")"
    jq -c --arg n "$app" '.[] | select(.name == $n) | .properties.template.containers | map(.image |= sub("REFUSED-.*$"; "1.2.0"))
      | if $ARGS.named.only == "1" then . else {active: true, runningState: "Running", provisioningState: "Provisioned", template: {containers: .}} end' \
      --arg only "$([[ "$*" != *".containers "* ]] || echo 1)" "$MOCK_ACA_LIST" ;;
  "containerapp revision show "*)
    if [[ "${MOCK_ACA_REV_FAILED:-0}" == "1" ]]; then
      jq -cn '{
        provisioningState: "Failed",
        runningState: "Failed",
        provisioningError: "ImagePullBackOff: unauthorized"
      }'
    else
      jq -cn '{
        provisioningState: "Provisioning",
        runningState: "Activating",
        provisioningError: null
      }'
    fi
    ;;
  "containerapp update "*)
    app="" img=""
    args=("$@")
    for ((i=0; i<${#args[@]}; i++)); do
      if [[ "${args[$i]}" == "-n" ]]; then app="${args[$((i+1))]}"; fi
      if [[ "${args[$i]}" == "--image" ]]; then img="${args[$((i+1))]}"; fi
    done
    # Azure refuses the new image: at once with an error, or later without one. Both leave the app as it is.
    if [[ "${MOCK_REFUSE_APP:-}" == "$app" ]]; then
      touch "$STATE_DIR/refused_${app}"
      [[ -n "${MOCK_REFUSE_ERROR:-}" ]] || exit 0
      printf '| Running ..\r                \r\033[KERROR: %s\n' "${MOCK_REFUSE_ERROR}" >&2
      exit 1
    fi
    if [[ "${MOCK_FAIL_APP:-}" == "$app" && "$img" != *"${DG_OLD:-}"* ]]; then
      exit 1
    fi
    if [[ "${MOCK_FAIL_MAIL_ENV:-0}" == "logic" && "$*" == *"-n ca-custom-web "*"FDAI_MAIL_LOGIC_APP_URL=https"* ]]; then exit 1; fi
    if [[ "${MOCK_FAIL_MAIL_ENV:-0}" == "1" && "$*" == *"FDAI_GRAPH_MAIL_APP_ID=aaaaaaaa"* ]]; then exit 1; fi
    if [[ "${MOCK_FAIL_EDITION:-0}" == "1" && "$*" == *"FDAI_STENCIL_EDITION=full-enterprise"* ]]; then exit 1; fi
    if [[ "${MOCK_FAIL_MONITORING:-0}" == "1" && "$*" == *"FDAI_MANDATORY_SCHEDULER_ENABLED=true"* ]]; then exit 1; fi
    [[ -z "$img" ]] || printf '%s' "$img" > "$STATE_DIR/img_${app}"
    ;;
  "containerapp secret show "*)
    if [[ "$*" == *"microsoft-provider-authentication-secret"* ]]; then
      if [[ -n "${MOCK_ENTRA_SECRET_FILE:-}" && -f "$MOCK_ENTRA_SECRET_FILE" ]]; then
        cat "$MOCK_ENTRA_SECRET_FILE"
      else
        printf '%s' "${MOCK_ENTRA_SECRET:-valid-entra-secret}"
      fi
    elif [[ "$*" == *"easy-auth-assertion-key"* ]]; then
      if [[ "$*" == *"-n ca-custom-ops"* && -n "${MOCK_OP_ASSERT_KEY:-}" ]]; then
        printf '%s' "$MOCK_OP_ASSERT_KEY"
      else
        printf '%s' "${MOCK_CON_ASSERT_KEY:-same-assert-key}"
      fi
    elif [[ "$*" == *"operator-control-token"* ]]; then
      printf '%s' "same-control-token"
    elif [[ "${MOCK_EMPTY_DB_SECRET:-0}" == "1" ]]; then
      echo ""
    else
      echo "postgresql://user:pass@${MOCK_DB_HOST:-pg}:5432/fdai"
    fi
    ;;
  "containerapp revision restart "*)
    echo "REV_RESTARTED" >> "$MOCK_LOG"
    exit 0
    ;;
  "ad app show "*)
    if [[ "${MOCK_EASY_AUTH:-0}" == "1" && "${MOCK_APP_UNREADABLE:-0}" == "0" ]]; then
      jq -cn \
        --arg id "obj-app-001" \
        --argjson creds "${MOCK_APP_CREDS_JSON:-[]}" \
        --argjson spa "${MOCK_APP_SPA_JSON:-[\"https://console.example.invalid/setup/logs\"]}" \
        --argjson idtok "${MOCK_ID_TOKEN_ISSUANCE:-true}" \
        --argjson redirs "${MOCK_APP_REDIRECTS_JSON:-[\"https://console.example.invalid/.auth/login/aad/callback\"]}" \
        '{
          id: $id,
          passwordCredentials: $creds,
          spa: { redirectUris: $spa },
          web: { redirectUris: $redirs, implicitGrantSettings: { enableIdTokenIssuance: $idtok } },
          appRoles: [{ id: "role-owner-1", value: "Owner", isEnabled: true }]
        }'
    else
      echo '{}'
    fi
    ;;
  "ad sp show "*)
    if [[ "${MOCK_EASY_AUTH:-0}" == "1" ]]; then
      echo "sp-obj-001"
    else
      echo ""
    fi
    ;;
  "ad app list "*) if [[ "${MOCK_MAIL_APP:-}" == "unreadable" ]]; then exit 1; fi; echo '[]' ;;
  "ad app federated-credential list "*)
    jq -cn --arg i "https://login.microsoftonline.com/11111111-2222-3333-4444-555555555555/v2.0" \
      '[("p-web", "p-core") | {issuer:$i, subject:., audiences:["api://AzureADTokenExchange"]}]' ;;
  "ad app create "*)
    if [[ "${MOCK_MAIL_APP:-}" == "denied" ]]; then echo "ERROR: Insufficient privileges" >&2; exit 1; fi
    echo "aaaaaaaa-0000-0000-0000-000000000001" ;;
  "ad app credential reset "*)
    if [[ "${MOCK_CRED_DENIED:-0}" == "1" ]]; then echo "ERROR: Insufficient privileges to complete the operation." >&2; exit 1; fi
    echo "WARNING: The output includes credentials that you must protect." >&2
    printf '%s\n' "clean-rotated-secret-001"
    exit 0
    ;;
  "rest --method GET "*"/authConfigs/current"*)
    if [[ -s "${MOCK_AUTH_FILE:-}" ]]; then
      cat "$MOCK_AUTH_FILE"
    elif [[ "${MOCK_EASY_AUTH:-0}" == "1" ]]; then
      jq -cn '{
        properties: {
          platform: { enabled: true },
          identityProviders: {
            azureActiveDirectory: {
              enabled: true,
              registration: {
                openIdIssuer: "https://login.microsoftonline.com/22222222-3333-4444-5555-666666666666/v2.0",
                clientId: "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee",
                clientSecretSettingName: "microsoft-provider-authentication-secret"
              }
            }
          }
        }
      }'
    else
      exit 1
    fi
    ;;
  "rest --method PUT "*"/authConfigs/current"*)
    body="$*"; body="${body#*--body }"; printf '%s\n' "${body% -o none}" > "$MOCK_AUTH_FILE" ;;
  "rest --method GET "*"/appRoleAssignedTo"*)
    echo "${MOCK_OWNER_ASSIGNED_COUNT:-1}"
    ;;
  "keyvault show "*)
    jq -cn '{name:"kv-upd", id:"/subscriptions/1111/resourceGroups/rg-fdai-mock/providers/Microsoft.KeyVault/vaults/kv-upd", properties:{vaultUri:"https://kv-upd.vault.azure.net/", enableRbacAuthorization:true}}'
    ;;
  "rest --method put "*"/vaults/kv-upd/secrets/"*)
    cat > "$STATE_DIR/vault_secret.json"
    ;;
  "rest --verbose --method PATCH "*)
    args=("$@")
    for ((i=0; i<${#args[@]}; i++)); do
      [[ "${args[$i]}" == "--body" ]] && cp "${args[$((i+1))]#@}" "$STATE_DIR/last_con_patch.json"
    done
    echo "AUTH_SECRET_PATCHED" >> "$MOCK_LOG"
    ;;
  "rest --method POST "*"/listSecrets"*)
    if [[ "$*" == *"value[].name"* ]]; then
      printf 'fdai-database-url\nmicrosoft-provider-authentication-secret\n'
    else
      jq -cn --arg kv "${MOCK_KV:-0}" '[{name:"fdai-database-url",value:"postgresql://user:pass@pg:5432/fdai"},{name:"microsoft-provider-authentication-secret",value:"old"}]
        | if $kv == "1" then map(. + {keyVaultUrl:("https://kv-upd.vault.azure.net/secrets/" + .name), identity:"/uami/console"}) else . end'
    fi
    ;;
  "rest --method PATCH "*"/containerApps/"*)
    cat > "$STATE_DIR/last_con_patch.json"
    echo "AUTH_SECRET_PATCHED" >> "$MOCK_LOG"
    exit 0
    ;;
  "rest --method PATCH "*"/applications/"*)
    if [[ "${MOCK_APP_PATCH_DENIED:-0}" == "1" ]]; then
      echo "Forbidden({\"error\":{\"code\":\"Authorization_RequestDenied\"}})" >&2
      exit 1
    fi
    args=("$@")
    for ((i=0; i<${#args[@]}; i++)); do
      if [[ "${args[$i]}" == "--body" ]]; then
        body_arg="${args[$((i+1))]#@}"
        [[ -f "$body_arg" ]] && cp "$body_arg" "$STATE_DIR/last_app_patch.json"
      fi
    done
    echo "ENTRA_APP_PATCHED" >> "$MOCK_LOG"
    exit 0
    ;;
  "containerapp job delete "*)
    rm -f "$STATE_DIR/job_exists"
    exit 0
    ;;
  "containerapp job show "*)
    if [[ -f "$STATE_DIR/job_exists" ]]; then
      if [[ "$*" == *"provisioningState"* ]]; then
        echo "Succeeded"
      else
        echo "/subscriptions/11111111-2222-3333-4444-555555555555/resourceGroups/rg-fdai-mock/providers/Microsoft.App/jobs/caj-fdai-update-migrate"
      fi
      exit 0
    fi
    echo "ERROR: (ResourceNotFound) The Resource 'Microsoft.App/jobs/caj-fdai-update-migrate' was not found." >&2
    exit 1
    ;;
  "containerapp job logs show "*caj-fdai-update-pull*) printf '%s\n' "${MOCK_PULL_LOG:-}" ;;
  "containerapp job logs show "*) printf '%s\n' "${MOCK_DB_LOG:-}" ;;
  "rest --method POST --resource https://api.loganalytics.io "*) printf '%s\n' "${MOCK_DB_WORKSPACE_ROWS:-}" ;;
  "postgres flexible-server show "*"-drill"*)
    # Azure can refuse a deletion for a while; the server is gone when the counter is used up.
    [[ -e "$STATE_DIR/pg_drill" ]] || { echo "ERROR: (ResourceNotFound) The Resource was not found." >&2; exit 3; }
    case "$*" in
      *fullyQualifiedDomainName*) sed 's/$/.postgres.database.azure.com/' "$STATE_DIR/pg_drill" ;;
      *publicNetworkAccess*) echo "${MOCK_DRILL_PUBLIC:-Disabled}" ;;
      *) echo /subscriptions/s/pg-drill ;;
    esac ;;
  "postgres flexible-server restore "*"-drill"*)
    [[ -z "${MOCK_RESTORE_ERROR:-}" ]] || { echo "ERROR: $MOCK_RESTORE_ERROR" >&2; exit 1; }
    sed -E 's/.* -n ([^ ]+) .*/\1/' <<<"$*" > "$STATE_DIR/pg_drill"
    sleep "${MOCK_RESTORE_SECS:-0}" ;;
  "postgres flexible-server delete "*"-drill"*)
    echo x >> "$STATE_DIR/drill_deletes"
    [[ "$(wc -l < "$STATE_DIR/drill_deletes")" -le "${MOCK_DRILL_BUSY:-0}" ]] || rm -f "$STATE_DIR/pg_drill" ;;
  "postgres flexible-server list "*) echo "${MOCK_PG_LIST:-[]}" ;;
  "network private-endpoint create "*"-drill"*) touch "$STATE_DIR/pep_drill" ;;
  "network private-endpoint delete "*"-drill"*) rm -f "$STATE_DIR/pep_drill" ;;
  "network private-endpoint show "*"-drill"*)
    [[ -e "$STATE_DIR/pep_drill" ]] || { echo "ERROR: (ResourceNotFound) The Resource was not found." >&2; exit 3; } ;;
  "postgres flexible-server show "*"-back"*)
    [[ -e "$STATE_DIR/pg_restored" ]] || exit 3
    case "$*" in *fullyQualifiedDomainName*) sed 's/$/.postgres.database.azure.com/' "$STATE_DIR/pg_restored" ;; *) echo /subscriptions/s/pg-back ;; esac ;;
  "postgres flexible-server restore "*) sed -E 's/.* -n ([^ ]+) .*/\1/' <<<"$*" > "$STATE_DIR/pg_restored" ;;
  "postgres flexible-server delete "*) rm -f "$STATE_DIR/pg_restored" ;;
  "network private-endpoint dns-zone-group list "*) echo /zones/pg ;;
  "network private-endpoint "*" -n pep-psql-mock-back"*|"network private-endpoint dns-zone-group create "*) exit 0 ;;
  "postgres flexible-server show "*)
    jq -cn --argjson gb "$(cat "$STATE_DIR/pg_disk" 2>/dev/null || echo 32)" '{id: "/subscriptions/s/pg", name: "psql-mock", location: "Korea Central", state: "Ready", sku: {name: "Standard_D2ds_v5"}, backup: {earliestRestoreDate: "'"${MOCK_PG_EARLIEST:-2020-01-01T00:00:00Z}"'"}, storage: {storageSizeGb: $gb, autoGrow: "Enabled"}}' ;;
  "postgres flexible-server update "*"--storage-size "*)
    if [[ "${MOCK_GROW_DENIED:-0}" == "1" ]]; then echo "ERROR: (AuthorizationFailed) no write access" >&2; exit 1; fi
    sed -E 's/.*--storage-size ([0-9]+).*/\1/' <<<"$*" > "$STATE_DIR/pg_disk" ;;
  "monitor metrics list "*"storage_free"*)
    jq -cn --argjson mb "${MOCK_DB_FREE_MB:-20000}" '{value: [{timeseries: [{data: [{average: 1}, {average: ($mb * 1048576)}, {average: null}]}]}]}' ;;
  "containerapp job start "*) echo x >> "$STATE_DIR/job_starts"; echo "exec-00$(wc -l < "$STATE_DIR/job_starts" | tr -d ' ')" ;;
  "containerapp job execution show "*caj-fdai-update-pull*) echo "${MOCK_PULL_STATUS:-Succeeded}" ;;
  "containerapp job execution show "*)
    if [[ -n "${MOCK_JOB_STATUS:-}" ]]; then echo "$MOCK_JOB_STATUS"; elif [[ -n "${MOCK_JOB_IMAGE_AT_START:-}" && "$(wc -l < "$STATE_DIR/job_starts")" -lt "$MOCK_JOB_IMAGE_AT_START" ]]; then echo "Running"; else echo "Succeeded"; fi ;;
  "rest --method GET "*"/executions/"*"/replicas"*)
    echo '{"value":[{"properties":{"containers":[{"runningState":"Waiting","started":false,"restartCount":0}]}}]}' ;;
  "rest --method PUT "*"/jobs/caj-fdai-update-pull"*)
    cat > "$STATE_DIR/pull_job.json"
    if [[ -n "${MOCK_PULL_PUT_ERROR:-}" ]]; then
      echo x >> "$STATE_DIR/pull_puts"
      if [[ "$(wc -l < "$STATE_DIR/pull_puts")" -lt "${MOCK_PULL_PUT_OK_AT:-99}" ]]; then echo "ERROR: ${MOCK_PULL_PUT_ERROR}" >&2; exit 1; fi
    fi
    touch "$STATE_DIR/job_exists" ;;
  "network lb list "*) echo "${MOCK_LBS:-[]}" ;;
  "network nic list "*) echo "${MOCK_NICS:-[]}" ;;
  "vm get-instance-view "*) echo "${MOCK_VM_STATE:-PowerState/running}" ;;
  "rest --method PUT "*"/jobs/"*)
    cat > "$STATE_DIR/last_job.json"
    if [[ -n "${MOCK_JOB_PUT_ERROR:-}" ]]; then
      echo x >> "$STATE_DIR/job_puts"
      if [[ "$(wc -l < "$STATE_DIR/job_puts")" -lt "${MOCK_JOB_PUT_OK_AT:-3}" ]]; then echo "ERROR: ${MOCK_JOB_PUT_ERROR}" >&2; exit 1; fi
    fi
    touch "$STATE_DIR/job_exists"
    [[ "$*" == *"--body @/dev/stdin"* ]] || echo "BODY_FILE_USED" >> "$MOCK_LOG"
    ;;
  "rest --method PUT "*)
    touch "$STATE_DIR/job_exists"
    # Capture body (stdin or file) for UAMI/job inspection
    args=("$@")
    for ((i=0; i<${#args[@]}; i++)); do
      if [[ "${args[$i]}" == "--body" ]]; then
        body_arg="${args[$((i+1))]#@}"
        if [[ "$body_arg" == "/dev/stdin" ]]; then
          cat > "$STATE_DIR/last_job.json"
        elif [[ -f "$body_arg" ]]; then
          cp "$body_arg" "$STATE_DIR/last_job.json"
          echo "BODY_FILE_USED" >> "$MOCK_LOG"
        fi
      fi
    done
    exit 0
    ;;
  "acr list -o json"*) echo '[{"name":"custacr123","resourceGroup":"rg-fdai-mock"}]' ;;
  "acr list --query [?name=="*) echo "rg-fdai-mock" ;;
  "acr list -g "*) echo "custacr123" ;;
  "acr repository show-tags "*"--repository fdai-lifecycle-agent"*)
    if [[ "${MOCK_AGENT_CACHE_HIT:-0}" == "1" ]]; then
      echo "true"
    else
      echo "false"
    fi
    exit 0
    ;;
  "acr show -g "*" -n "*)
    jq -cn --arg pub "${MOCK_ACR_PUBLIC:-Enabled}" '{loginServer:"custacr123.azurecr.io", publicNetworkAccess:$pub}'
    ;;
  "acr show -n "*" --query loginServer"*) echo "pubfdai.azurecr.io" ;;
  "acr show -n "*" --query {sku:sku.name"*) echo '{"sku":"Standard","anon":true}' ;;
  "acr import "*)
    exit "${MOCK_ACR_IMPORT_FAIL:-0}"
    ;;
  "acr manifest list-metadata "*"-o json"*) echo "[]" ;;
  "acr manifest list-metadata "*) echo "${MOCK_PUBLISH_DIGEST:-}" ;;
  "aks list "*)
    if [[ "${MOCK_MODE:-aca}" == "aks" ]]; then echo "aks-fdai-mock"; else echo ""; fi
    ;;
  "aks show "*"--query powerState.code "*) echo "${MOCK_AKS_POWER:-Running}" ;;
  "aks get-credentials "*) exit 0 ;;
  *) exit 0 ;;
esac
MOCK_AZ
chmod +x "$MOCK_BIN/az"

cat > "$MOCK_BIN/kubectl" <<'MOCK_KUBECTL'
#!/usr/bin/env bash
set -euo pipefail
echo "KUBECTL: $*" >> "$MOCK_LOG"
case "$*" in
  *"get secret fdai-kv-"*)
    [[ "${MOCK_KV:-0}" == "1" && "$*" == *"fdai-kv-core"* ]] || { echo 'Error from server (NotFound): secrets not found' >&2; exit 1; }
    jq -cn '{data:{FDAI_DATABASE_URL:("postgresql://user:pass@psql-mock.postgres.database.azure.com:5432/fdai"|@base64)}}'
    ;;
  *"get secret fdai-db-secret"*)
    [[ "${MOCK_KV:-0}" == "0" ]] || { echo 'Error from server (NotFound): secrets not found' >&2; exit 1; }
    jq -cn '{data:{FDAI_DATABASE_URL:("postgresql://user:pass@psql-mock.postgres.database.azure.com:5432/fdai"|@base64)}}'
    ;;
  *"get deployment fdai-lifecycle-agent"*)
    [[ "${MOCK_AGENT:-0}" == "1" ]] && exit 0 || exit 1
    ;;
  *"get deployment "*" -o jsonpath={.spec.template.spec.containers[0].image}"*)
    dep="$(awk '{for(i=1;i<=NF;i++) if($i=="deployment"){print $(i+1); exit}}' <<<"$*")"
    cat "$STATE_DIR/k8s_${dep}"
    ;;
  *"get deployment "*" -o jsonpath={.metadata.annotations"*)
    echo "1"
    ;;
  *"get deployment "*" -o json"*)
    dep="$(awk '{for(i=1;i<=NF;i++) if($i=="deployment"){print $(i+1); exit}}' <<<"$*")"
    jq -cn --arg cid "CID-${dep}" '{spec:{template:{spec:{containers:[{env:[
      {name:"AZURE_CLIENT_ID",value:$cid},{name:"AZURE_OPENAI_ENDPOINT",value:"https://oai-1.openai.azure.com"},{name:"AZURE_OPENAI_DEPLOYMENT_NAME",value:"chat"}]}]}}}}'
    ;;
  *"get deployment/"*" -o json"*)
    dep="$(awk '{for(i=1;i<=NF;i++) if($i ~ /^deployment\//){sub(/^deployment\//,"",$i); print $i; exit}}' <<<"$*")"
    img="$(cat "$STATE_DIR/k8s_${dep}")"
    jq -cn --arg img "$img" --argjson env "${MOCK_K8S_CORE_ENV:-[]}" '{
      metadata:{generation:2},
      spec:{replicas:1, template:{spec:{containers:[{image:$img, env:$env}]}}},
      status:{observedGeneration:2, availableReplicas:1}
    }'
    ;;
  *"set image deployment/"*)
    dep="$(awk '{for(i=1;i<=NF;i++) if($i ~ /^deployment\//){sub(/^deployment\//,"",$i); print $i; exit}}' <<<"$*")"
    spec="${@: -1}"
    img="${spec#*=}"
    printf '%s' "$img" > "$STATE_DIR/k8s_${dep}"
    ;;
  *" logs job/fdai-update-migrate"*) printf '%s\n' "${MOCK_DB_LOG:-}" ;;
  *"apply -f -"*)
    cat > "$STATE_DIR/last_k8s_apply.yaml"
    touch "$STATE_DIR/k8s_job_applied"
    exit 0
    ;;
  *"get job fdai-update-migrate -o json"*)
    if [[ -f "$STATE_DIR/k8s_job_applied" ]]; then
      if [[ "${MOCK_K8S_JOB_STATE:-succeeded}" == "running" ]]; then
        echo '{"status":{"active":1}}'
      elif [[ "${MOCK_K8S_JOB_STATE:-succeeded}" == "failed" ]]; then
        echo '{"status":{"failed":1}}'
      else
        echo '{"status":{"succeeded":1}}'
      fi
    else
      exit 1
    fi
    ;;
  *"delete job "*)
    rm -f "$STATE_DIR/k8s_job_applied"
    exit 0
    ;;
  *"rollout status "*|*"wait --for=condition=complete"*)
    exit 0
    ;;
  *"get --raw "*)
    [[ "${MOCK_K8S_HEALTH_FAIL:-0}" == "1" ]] && exit 1
    echo ok
    ;;
  *"port-forward "*)
    [[ "${MOCK_K8S_FORWARD_OK:-0}" == "1" ]] || { echo "error: pods is forbidden: cannot create resource pods/portforward" >&2; exit 1; }
    echo "Forwarding from 127.0.0.1:45999 -> 8080"
    exec sleep 20
    ;;
  *"get svc "*)
    echo 8080
    ;;
  *) exit 0 ;;
esac
MOCK_KUBECTL
chmod +x "$MOCK_BIN/kubectl"

write_aca_list() {
  local core_img="$1" op_img="$2" web_img="$3" with_agent="${4:-0}" ingress_ext="${5:-true}"
  local agent_arr='[]'
  if [[ "$with_agent" == "1" ]]; then
    agent_arr='[{"name":"ca-fdai-lifecycle-agent","location":"koreacentral","properties":{"environmentId":"/env/1","template":{"containers":[{"image":"custacr123.azurecr.io/fdai-lifecycle-agent:1.2.0"}]}}}]'
  fi
  jq -cn \
    --arg ci "$core_img" --arg oi "$op_img" --arg wi "$web_img" \
    --argjson ext "$ingress_ext" \
    --argjson extra "$agent_arr" '
    [
      {
        name: "ca-custom-core", location: "koreacentral",
        identity: { userAssignedIdentities: { "/uami/core": {} } },
        properties: {
          environmentId: "/env/1", latestReadyRevisionName: "rev-001",
          template: { containers: [{ name: "core-control-plane", image: $ci }] }
        }
      },
      {
        name: "ca-custom-ops", location: "koreacentral",
        identity: { userAssignedIdentities: { "/uami/ops": {} } },
        properties: {
          environmentId: "/env/1", latestReadyRevisionName: "rev-001",
          template: { containers: [{ name: "operator-service", image: $oi }] }
        }
      },
      {
        name: "ca-custom-web", location: "koreacentral",
        identity: { userAssignedIdentities: { "/uami/unrelated": {}, "/uami/acr-pull": {} } },
        properties: {
          environmentId: "/env/1", latestReadyRevisionName: "rev-001",
          configuration: {
            ingress: { fqdn: "console.example.invalid", external: $ext },
            registries: [{ server: "custacr123.azurecr.io", identity: "/uami/acr-pull" }]
          },
          template: { containers: [{ name: "console-v1", image: $wi }] }
        }
      }
    ] + $extra
  ' > "$MOCK_ACA_LIST"
}

export PATH="$MOCK_BIN:$PATH"
export STATE_DIR
export MOCK_CATALOG_FILE="$TMPDIR_TEST/catalog.json"
export MOCK_ACA_LIST="$TMPDIR_TEST/aca-list.json"
export MOCK_LOG="$TMPDIR_TEST/mock.log"
export DG_OLD
export FDAI_STATE_HOME="$TMPDIR_TEST/fdai-home"
export FDAI_AZ_RETRY_BASE_DELAY=0
export FDAI_LIVE_PROBE_INTERVAL=0
export FDAI_MIGRATION_POLL_INTERVAL=0
export FDAI_DB_LOG_DELAY=0
# The script holds one lock for each resource group in this folder. Suites use the same name at the same time.
export TMPDIR="$TMPDIR_TEST/tmp"
mkdir -p "$TMPDIR"

old_images() { write_aca_list "custacr123.azurecr.io/fdai-core-control-plane:1.2.0" "custacr123.azurecr.io/fdai-operator-service:1.2.0" "custacr123.azurecr.io/fdai-console-v1:1.2.0"; }
current_images() { write_aca_list "custacr123.azurecr.io/fdai-core-control-plane@${DG_CORE}" "custacr123.azurecr.io/fdai-operator-service@${DG_OP}" "custacr123.azurecr.io/fdai-console-v1@${DG_WEB}"; }
oai_fail() { echo "FAIL: $1" >&2; cat "$TMPDIR_TEST/oai.out" >&2; exit 1; }
# oai_run <expected-rc> [updater args...]
oai_run() {
  local want="$1" rc=0; shift
  : > "$MOCK_LOG"
  bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock "$@" > "$TMPDIR_TEST/oai.out" 2>&1 < /dev/null || rc=$?
  [[ "$rc" -eq "$want" ]] || oai_fail "exit code $rc, expected $want ($*)"
}
oai_has() { grep -Fq -- "$1" "$TMPDIR_TEST/oai.out" || oai_fail "missing output: $1"; }
