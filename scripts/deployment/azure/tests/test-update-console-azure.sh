#!/usr/bin/env bash
# Synthetic mock regression suite for update-console-azure.sh and publish-console-release.sh
# (zero live Azure or network calls).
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

# ---------------------------------------------------------------------------
# Shared mock toolchain (az, curl, kubectl)
# ---------------------------------------------------------------------------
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
if [[ "$url" == *"/auth/config" ]]; then
  echo '{}'
  exit 0
fi
if [[ "$url" == *"/v1/installation-reports" ]]; then
  echo "REPORT: $url" >> "$MOCK_LOG"
  printf 202
  exit 0
fi
if [[ "$url" == *"/v1/catalog/export" ]]; then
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
    if [[ "${MOCK_FAIL_APP:-}" == "$app" && "$img" != *"${DG_OLD:-}"* ]]; then
      exit 1
    fi
    if [[ "${MOCK_FAIL_MAIL_ENV:-0}" == "logic" && "$*" == *"-n ca-custom-web "*"FDAI_MAIL_LOGIC_APP_URL=https"* ]]; then exit 1; fi
    if [[ "${MOCK_FAIL_MAIL_ENV:-0}" == "1" && "$*" == *"FDAI_GRAPH_MAIL_APP_ID=aaaaaaaa"* ]]; then exit 1; fi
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
      echo "postgresql://user:pass@pg:5432/fdai"
    fi
    ;;
  "containerapp revision restart "*)
    echo "REV_RESTARTED" >> "$MOCK_LOG"
    exit 0
    ;;
  "ad app show "*)
    if [[ "${MOCK_EASY_AUTH:-0}" == "1" ]]; then
      jq -cn \
        --arg id "obj-app-001" \
        --argjson idtok "${MOCK_ID_TOKEN_ISSUANCE:-true}" \
        --argjson redirs "${MOCK_APP_REDIRECTS_JSON:-[\"https://console.example.invalid/.auth/login/aad/callback\"]}" \
        '{
          id: $id,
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
  "containerapp job start "*) echo x >> "$STATE_DIR/job_starts"; echo "exec-00$(wc -l < "$STATE_DIR/job_starts" | tr -d ' ')" ;;
  "containerapp job execution show "*)
    if [[ -n "${MOCK_JOB_IMAGE_AT_START:-}" && "$(wc -l < "$STATE_DIR/job_starts")" -lt "$MOCK_JOB_IMAGE_AT_START" ]]; then echo "Running"; else echo "Succeeded"; fi ;;
  "rest --method GET "*"/executions/"*"/replicas"*)
    echo '{"value":[{"properties":{"containers":[{"runningState":"Waiting","started":false,"restartCount":0}]}}]}' ;;
  "rest --method PUT "*"/jobs/"*)
    cat > "$STATE_DIR/last_job.json"
    if [[ -n "${MOCK_JOB_PUT_ERROR:-}" ]]; then
      echo x >> "$STATE_DIR/job_puts"
      if [[ "$(wc -l < "$STATE_DIR/job_puts")" -lt 3 ]]; then echo "ERROR: ${MOCK_JOB_PUT_ERROR}" >&2; exit 1; fi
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

# --- Test 2b: Unsigned catalog fails closed by default unless --allow-unsigned / env is set ---
echo "[test] 2b. Unsigned catalog fails closed by default without --hub-public-key or --allow-unsigned"
write_catalog "2099-01-01T00:00:00Z" "$MOCK_CATALOG_FILE"
write_aca_list "custacr123.azurecr.io/fdai-core-control-plane:1.2.0" "custacr123.azurecr.io/fdai-operator-service:1.2.0" "custacr123.azurecr.io/fdai-console-v1:1.2.0"
if bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --dry-run 2>/dev/null; then
  echo "FAIL: unsigned catalog must fail closed unless --allow-unsigned or FDAI_ALLOW_UNSIGNED_UPDATE_CATALOG=1 is set" >&2
  exit 1
fi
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

# --- Test 13: publish-console-release.sh --dry-run includes pg-migrator & anonymous_pull ---
echo "[test] 13. publish-console-release.sh --dry-run emits pg-migrator and anonymous_pull=true"
pub_out="$(bash "$SCRIPTS_DIR/publish-console-release.sh" \
  --release-hub-url https://hub.msfdai.com \
  --acr pubfdai \
  --version 1.11.0 \
  --source-commit aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa \
  --dry-run)"
grep -q '"component": "pg-migrator"' <<<"$pub_out"
grep -q '"anonymous_pull": true' <<<"$pub_out"

# --- Test 13b: change titles since the previous release are recorded, and an unknown range is not ---
echo "[test] 13b. publish-console-release.sh records change titles since the newest older release"
CHANGES_REPO="$TMPDIR_TEST/changes-repo"
git init -q "$CHANGES_REPO"
changes_commit() {
  git -C "$CHANGES_REPO" -c user.name=test -c user.email=test@example.invalid -c commit.gpgsign=false \
    -c core.hooksPath=/dev/null commit -q --allow-empty -m "$1"
  git -C "$CHANGES_REPO" rev-parse HEAD
}
c_base="$(changes_commit "chore: base")"
c_prev="$(changes_commit "feat(console): previous release")"
c_fix="$(changes_commit 'fix(hub): keep "quotes" and $(symbols)')"
c_head="$(changes_commit "feat(hub): newest change")"
recorded_changes() (
  # $1 version, $2 commit to publish, $3 JSON array of {id, commit} already registered
  ROOT="$CHANGES_REPO" VERSION="$1" SOURCE_COMMIT="$2"
  CAT_PREFLIGHT="$(jq -cn --argjson known "$3" \
    '{releases: [$known[] | {id, manifest: ({source_commit: .commit} | tojson)}]}')"
  eval "$(sed -n '/^MAX_CHANGE_TITLES=/,/^}/p' "$SCRIPTS_DIR/publish-console-release.sh")"
  release_changes_json
)
known="$(jq -cn --arg base "$c_base" --arg prev "$c_prev" --arg head "$c_head" \
  '[{id:"0.6.9",commit:$base},{id:"0.6.10",commit:$prev},{id:"0.7.0",commit:$head}]')"
changes="$(recorded_changes 0.6.11 "$c_head" "$known")"
jq -e --arg prev "$c_prev" '.since_release == "0.6.10" and .since_commit == $prev and .total == 2
  and .titles == ["feat(hub): newest change", "fix(hub): keep \"quotes\" and $(symbols)"]' <<<"$changes" >/dev/null \
  || { echo "FAIL: change titles must cover the commits since 0.6.10, got: $changes" >&2; exit 1; }
jq -e '.total == 0 and .titles == []' <<<"$(recorded_changes 0.6.11 "$c_prev" "$known")" >/dev/null \
  || { echo "FAIL: a rebuild of the same commit must record zero changes" >&2; exit 1; }
[[ "$(recorded_changes 0.6.11 "$c_base" "$known")" == "null" ]] \
  || { echo "FAIL: a commit older than the previous release must record nothing" >&2; exit 1; }
[[ "$(recorded_changes 0.1.0 "$c_head" "$known")" == "null" ]] \
  || { echo "FAIL: the first release has no range to record" >&2; exit 1; }
missing="$(jq -cn '[{id:"0.6.10",commit:("d"*40)}]')"
[[ "$(recorded_changes 0.6.11 "$c_head" "$missing")" == "null" ]] \
  || { echo "FAIL: a commit missing from a shallow checkout must record nothing" >&2; exit 1; }
[[ "$(recorded_changes 0.6.11 "$c_fix" "$known" | jq '.total')" == "1" ]]
! grep -q '"changes"' <<<"$pub_out" \
  || { echo "FAIL: a manifest without a known range must not claim changes" >&2; exit 1; }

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

# --- Test 18: publish-console-release.sh --buildx-cache-ref uses registry cache and exports once per stack ---
echo "[test] 18. publish-console-release.sh --buildx-cache-ref reads 3x/exports 1x for console stack + 1x for lifecycle-agent"
cat > "$MOCK_BIN/docker" <<'MOCK_DOCKER'
#!/usr/bin/env bash
set -euo pipefail
echo "DOCKER: $*" >> "$MOCK_LOG"
MOCK_DOCKER
chmod +x "$MOCK_BIN/docker"
: > "$MOCK_LOG"
MOCK_PUBLISH_DIGEST="$DG_CORE" MOCK_PUBLISH_VERSION="1.12.0" \
  bash "$SCRIPTS_DIR/publish-console-release.sh" \
    --release-hub-url https://hub.msfdai.com \
    --acr pubfdai \
    --version 1.12.0 \
    --source-commit aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa \
    --buildx-cache-ref ghcr.io/dotnetpower/fdai/buildcache:release-console-stack >/dev/null
buildx_calls="$(grep -c '^DOCKER: buildx build ' "$MOCK_LOG")"
cache_from_calls="$(grep -c ' --cache-from type=registry,ref=ghcr.io/dotnetpower/fdai/buildcache:release-console-stack ' "$MOCK_LOG")"
cache_to_calls="$(grep -c ' --cache-to type=registry,ref=ghcr.io/dotnetpower/fdai/buildcache:release-console-stack,mode=max,image-manifest=true,oci-mediatypes=true ' "$MOCK_LOG")"
agent_cache_from_calls="$(grep -c ' --cache-from type=registry,ref=ghcr.io/dotnetpower/fdai/buildcache:release-console-stack-lifecycle-agent ' "$MOCK_LOG")"
agent_cache_to_calls="$(grep -c ' --cache-to type=registry,ref=ghcr.io/dotnetpower/fdai/buildcache:release-console-stack-lifecycle-agent,mode=max,image-manifest=true,oci-mediatypes=true ' "$MOCK_LOG")"
[[ "$buildx_calls" -eq 4 ]] || { echo "FAIL: expected 4 docker buildx build calls (3 console + 1 lifecycle-agent), got $buildx_calls" >&2; exit 1; }
[[ "$cache_from_calls" -eq 3 ]] || { echo "FAIL: expected 3 console registry --cache-from calls, got $cache_from_calls" >&2; exit 1; }
[[ "$cache_to_calls" -eq 1 ]] || { echo "FAIL: expected exactly 1 console registry --cache-to export, got $cache_to_calls" >&2; exit 1; }
[[ "$agent_cache_from_calls" -eq 1 ]] || { echo "FAIL: expected 1 lifecycle-agent registry --cache-from call, got $agent_cache_from_calls" >&2; exit 1; }
[[ "$agent_cache_to_calls" -eq 1 ]] || { echo "FAIL: expected 1 lifecycle-agent registry --cache-to export, got $agent_cache_to_calls" >&2; exit 1; }
grep -q -- '--target lifecycle-agent .*CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16' "$MOCK_LOG" || { echo "FAIL: lifecycle-agent buildx call missing CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16" >&2; exit 1; }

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
MOCK_MODE="aks" MOCK_K8S_HEALTH_FAIL=1 FDAI_LIVE_PROBE_ATTEMPTS=1 \
  bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --only core-control-plane --allow-skew --skip-migrations --yes >/dev/null 2>&1
hc_rc=$?
set -e
[[ "$hc_rc" -ne 0 ]] || { echo "FAIL: failing AKS live health must exit non-zero" >&2; exit 1; }
grep -q "get --raw /api/v1/namespaces/fdai/services/fdai-core-control-plane:8080/proxy/healthz" "$MOCK_LOG"
grep -q "set image deployment/fdai-core-control-plane core-control-plane=custacr123.azurecr.io/fdai-core-control-plane:1.2.0" "$MOCK_LOG"

# --- Test 34: publish-console-release.sh reuses cached fdai-lifecycle-agent via imagetools create ---
echo "[test] 34. publish-console-release.sh reuses content-hashed fdai-lifecycle-agent without rebuilding"
: > "$MOCK_LOG"
MOCK_AGENT_CACHE_HIT=1 MOCK_PUBLISH_DIGEST="$DG_CORE" MOCK_PUBLISH_VERSION="1.13.0" \
  bash "$SCRIPTS_DIR/publish-console-release.sh" \
    --release-hub-url https://hub.msfdai.com \
    --acr pubfdai \
    --version 1.13.0 \
    --source-commit aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa \
    --buildx-cache-ref ghcr.io/dotnetpower/fdai/buildcache:release-console-stack >/dev/null
reused_buildx_calls="$(grep -c '^DOCKER: buildx build ' "$MOCK_LOG")"
[[ "$reused_buildx_calls" -eq 3 ]] || { echo "FAIL: expected 3 console docker buildx build calls when lifecycle-agent is reused, got $reused_buildx_calls" >&2; exit 1; }
grep -q '^DOCKER: buildx imagetools create -t pubfdai.azurecr.io/fdai-lifecycle-agent:1.13.0 pubfdai.azurecr.io/fdai-lifecycle-agent:agent-' "$MOCK_LOG" || {
  echo "FAIL: expected docker buildx imagetools create reuse for fdai-lifecycle-agent" >&2
  exit 1
}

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

# --- Test 41: every released image, including pg-migrator, is scanned before it reaches the ACR ---
echo "[test] 41. publish-console-release.sh scans fdai-pg-migrator before push and before cached retag"
cat > "$MOCK_BIN/trivy" <<'MOCK_TRIVY'
#!/usr/bin/env bash
echo "TRIVY: $*" >> "$MOCK_LOG"
if [[ -n "${MOCK_TRIVY_FAIL:-}" && "${*: -1}" == *"$MOCK_TRIVY_FAIL"* ]]; then exit 1; fi
MOCK_TRIVY
chmod +x "$MOCK_BIN/trivy"
publish_scanned() {
  : > "$MOCK_LOG"
  MOCK_PUBLISH_DIGEST="$DG_CORE" MOCK_PUBLISH_VERSION="1.12.0" \
    bash "$SCRIPTS_DIR/publish-console-release.sh" --release-hub-url https://hub.msfdai.com --acr pubfdai \
    --version 1.12.0 --source-commit aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa "$@" >"$TMPDIR_TEST/publish.out" 2>&1
}
line_of() { grep -nE -m1 -- "$1" "$MOCK_LOG" | cut -d: -f1; }
publish_scanned --trivy-scan || { cat "$TMPDIR_TEST/publish.out" >&2; echo "FAIL: scanned publish failed" >&2; exit 1; }
for repo in fdai-core-control-plane fdai-operator-service fdai-console-v1 fdai-pg-migrator fdai-lifecycle-agent; do
  scan_at="$(line_of "^TRIVY: image --exit-code 1 .*/${repo}:")"
  push_at="$(line_of "^DOCKER: (push .*/${repo}:|buildx imagetools create .*/${repo}:)")"
  [[ -n "$scan_at" && -n "$push_at" && "$scan_at" -lt "$push_at" ]] \
    || { echo "FAIL: ${repo} is not scanned before push (scan=${scan_at:-none} push=${push_at:-none})" >&2; exit 1; }
done
# The stack images are scanned in parallel, and the default file cache allows one process at a time.
! grep '^TRIVY: image ' "$MOCK_LOG" | grep -qv -- ' --cache-backend memory ' \
  || { echo "FAIL: parallel Trivy scans must not share the locked file cache" >&2; exit 1; }
if MOCK_TRIVY_FAIL=fdai-pg-migrator publish_scanned --trivy-scan; then
  echo "FAIL: a vulnerable fdai-pg-migrator image must fail the release" >&2; exit 1
fi
! grep -qE '^DOCKER: (push|buildx imagetools create) .*fdai-pg-migrator' "$MOCK_LOG" \
  || { echo "FAIL: a vulnerable fdai-pg-migrator image reached the ACR" >&2; exit 1; }
# Both content-hashed images may be reused only after the cached copy passes the current scan.
for cached in "fdai-pg-migrator mig" "fdai-lifecycle-agent agent"; do
  read -r repo prefix <<<"$cached"
  MOCK_MIG_CACHED=true MOCK_AGENT_CACHE_HIT=1 publish_scanned --trivy-scan \
    || { cat "$TMPDIR_TEST/publish.out" >&2; echo "FAIL: cached publish failed" >&2; exit 1; }
  scan_at="$(line_of "^TRIVY: image .*/${repo}:${prefix}-")"
  retag_at="$(line_of "^DOCKER: buildx imagetools create .*/${repo}:${prefix}-")"
  [[ -n "$scan_at" && -n "$retag_at" && "$scan_at" -lt "$retag_at" ]] \
    || { echo "FAIL: cached ${repo} is not scanned before retag (scan=${scan_at:-none} retag=${retag_at:-none})" >&2; exit 1; }
  if MOCK_MIG_CACHED=true MOCK_AGENT_CACHE_HIT=1 MOCK_TRIVY_FAIL="$repo" publish_scanned --trivy-scan; then
    echo "FAIL: a vulnerable cached ${repo} image must fail the release" >&2; exit 1
  fi
  ! grep -qE "^DOCKER: (push|buildx imagetools create) .*${repo}" "$MOCK_LOG" \
    || { echo "FAIL: a vulnerable cached ${repo} image reached the ACR" >&2; exit 1; }
  grep -qE "^DOCKER: (buildx )?build --no-cache .*${repo}" "$MOCK_LOG" \
    || { echo "FAIL: a rejected cached ${repo} image must be rebuilt without layer cache" >&2; exit 1; }
done

# --- Test 42: split CI modes (--print-agent-hash, --only-stack, --only-agent, --skip-build --component-digest) ---
echo "[test] 42. publish-console-release.sh split modes enforce fail-fast migrator, digest verification, and idempotent mirroring"
cat > "$MOCK_BIN/az_split" <<'MOCK_AZ_SPLIT'
#!/usr/bin/env bash
set -euo pipefail
echo "AZ: $*" >> "$MOCK_LOG"
case "$*" in
  "acr manifest show-metadata "*"--registry mirroracr"*)
    if [[ "${MOCK_MIRROR_HAS_DIGEST:-0}" == "1" ]]; then exit 0; else exit 1; fi
    ;;
  "acr manifest show-metadata "*"--registry pubfdai"*)
    if [[ "${MOCK_SRC_MISSING_DIGEST:-0}" == "1" ]]; then exit 1; else exit 0; fi
    ;;
  "acr show -n "*" --query loginServer"*) echo "pubfdai.azurecr.io" ;;
  "acr show -n "*" --query {sku:sku.name"*) echo '{"sku":"Standard","anon":true}' ;;
  "acr repository show-tags "*"--repository fdai-pg-migrator"*) echo "${MOCK_MIG_CACHED:-false}" ;;
  "acr repository show-tags "*"--repository fdai-lifecycle-agent"*)
    [[ "${MOCK_AGENT_CACHE_HIT:-0}" == "1" ]] && echo "true" || echo "false"
    ;;
  "acr manifest list-metadata "*) echo "${MOCK_PUBLISH_DIGEST:-$DG_CORE}" ;;
  "acr import "*) exit 0 ;;
  *) exit 0 ;;
esac
MOCK_AZ_SPLIT
chmod +x "$MOCK_BIN/az_split"
SPLIT_BIN="$TMPDIR_TEST/split_bin"
mkdir -p "$SPLIT_BIN"
ln -sf "$MOCK_BIN/az_split" "$SPLIT_BIN/az"
for tool in docker trivy curl; do ln -sf "$MOCK_BIN/$tool" "$SPLIT_BIN/$tool"; done

hash_off="$(FDAI_RELEASE_LTO=off bash "$SCRIPTS_DIR/publish-console-release.sh" --print-agent-hash)"
hash_thin="$(FDAI_RELEASE_LTO=thin bash "$SCRIPTS_DIR/publish-console-release.sh" --print-agent-hash)"
[[ "$hash_off" =~ ^[0-9a-f]{12}$ && "$hash_thin" =~ ^[0-9a-f]{12}$ && "$hash_off" != "$hash_thin" ]] \
  || { echo "FAIL: agent content hash must be 12-hex and change with FDAI_RELEASE_LTO (off=$hash_off thin=$hash_thin)" >&2; exit 1; }

# --only-stack builds/scans migrator BEFORE console stack and writes 4 digests without calling Release Hub API
: > "$MOCK_LOG"
stack_dg_file="$TMPDIR_TEST/stack.digests"
PATH="$SPLIT_BIN:$PATH" MOCK_PUBLISH_DIGEST="$DG_CORE" \
  bash "$SCRIPTS_DIR/publish-console-release.sh" \
    --only-stack --acr pubfdai --mirror-acr mirroracr --image-tag ci-aaaaaaaaaa \
    --source-commit aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa \
    --trivy-scan --buildx-cache-ref pubfdai.azurecr.io/buildcache:release-console-stack \
    --digest-output-file "$stack_dg_file" >/dev/null
mig_scan_line="$(line_of "^TRIVY: image .*fdai-pg-migrator:ci-aaaaaaaaaa")"
con_build_line="$(line_of "^DOCKER: buildx build .*--target console ")"
[[ -n "$mig_scan_line" && -n "$con_build_line" && "$mig_scan_line" -lt "$con_build_line" ]] \
  || { echo "FAIL: fdai-pg-migrator scan must run before console build (mig=$mig_scan_line con=$con_build_line)" >&2; exit 1; }
for comp in core-control-plane operator-service console-v1 pg-migrator; do
  grep -qx "${comp}=${DG_CORE}" "$stack_dg_file" || { echo "FAIL: missing ${comp} in stack digest output" >&2; exit 1; }
done
! grep -q "fdai-lifecycle-agent" "$MOCK_LOG" || { echo "FAIL: --only-stack must not build lifecycle-agent" >&2; exit 1; }

# --only-agent writes lifecycle-agent digest and reuses cache when present + clean
: > "$MOCK_LOG"
agent_dg_file="$TMPDIR_TEST/agent.digests"
PATH="$SPLIT_BIN:$PATH" MOCK_AGENT_CACHE_HIT=1 MOCK_PUBLISH_DIGEST="$DG_OP" \
  bash "$SCRIPTS_DIR/publish-console-release.sh" \
    --only-agent --acr pubfdai --mirror-acr mirroracr \
    --source-commit aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa \
    --trivy-scan --buildx-cache-ref pubfdai.azurecr.io/buildcache:release-console-stack \
    --digest-output-file "$agent_dg_file" >/dev/null
grep -qx "lifecycle-agent=${DG_OP}" "$agent_dg_file" || { echo "FAIL: missing lifecycle-agent digest" >&2; exit 1; }
! grep -q '^DOCKER: buildx build ' "$MOCK_LOG" || { echo "FAIL: --only-agent cache hit must not rebuild" >&2; exit 1; }
grep -q "^TRIVY: image .*fdai-lifecycle-agent:agent-${hash_off}" "$MOCK_LOG" \
  || { echo "FAIL: --only-agent cache hit must rescan with Trivy" >&2; exit 1; }

# --skip-build --component-digest skips redundant acr import when mirror already holds digests,
# attaches canonical SemVer tags in source ACR, fails when source lacks digest, and rejects already-registered versions.
: > "$MOCK_LOG"
PATH="$SPLIT_BIN:$PATH" MOCK_MIRROR_HAS_DIGEST=1 MOCK_PUBLISH_VERSION="1.20.0" \
  bash "$SCRIPTS_DIR/publish-console-release.sh" \
    --release-hub-url https://hub.msfdai.com --acr pubfdai --mirror-acr mirroracr \
    --version 1.20.0 --source-commit aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa \
    --skip-build \
    --component-digest "core-control-plane=${DG_CORE}" \
    --component-digest "operator-service=${DG_OP}" \
    --component-digest "console-v1=${DG_WEB}" \
    --component-digest "pg-migrator=${DG_MIG}" \
    --component-digest "lifecycle-agent=${DG_OLD}" >/dev/null
! grep -q '^AZ: acr import ' "$MOCK_LOG" || { echo "FAIL: must skip acr import when mirror already contains digest" >&2; exit 1; }
for repo_pair in "fdai-core-control-plane:${DG_CORE}" "fdai-operator-service:${DG_OP}" "fdai-console-v1:${DG_WEB}" "fdai-pg-migrator:${DG_MIG}" "fdai-lifecycle-agent:${DG_OLD}"; do
  r="${repo_pair%%:*}"
  d="${repo_pair#*:}"
  grep -q "^DOCKER: buildx imagetools create -t pubfdai\.azurecr\.io/${r}:1\.20\.0 pubfdai\.azurecr\.io/${r}@${d}$" "$MOCK_LOG" \
    || { echo "FAIL: missing canonical SemVer retag for ${r}:1.20.0" >&2; exit 1; }
done
if PATH="$SPLIT_BIN:$PATH" MOCK_SRC_MISSING_DIGEST=1 MOCK_PUBLISH_VERSION="1.21.0" \
  bash "$SCRIPTS_DIR/publish-console-release.sh" \
    --release-hub-url https://hub.msfdai.com --acr pubfdai \
    --version 1.21.0 --source-commit aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa \
    --skip-build \
    --component-digest "core-control-plane=${DG_CORE}" \
    --component-digest "operator-service=${DG_OP}" \
    --component-digest "console-v1=${DG_WEB}" \
    --component-digest "pg-migrator=${DG_MIG}" \
    --component-digest "lifecycle-agent=${DG_OLD}" >/dev/null 2>&1; then
  echo "FAIL: --component-digest missing from source ACR must fail closed" >&2
  exit 1
fi
if PATH="$SPLIT_BIN:$PATH" MOCK_CATALOG_ALREADY_REGISTERED="1.3.0" MOCK_PUBLISH_VERSION="1.3.0" \
  bash "$SCRIPTS_DIR/publish-console-release.sh" \
    --release-hub-url https://hub.msfdai.com --acr pubfdai \
    --version 1.3.0 --source-commit aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa \
    --skip-build \
    --component-digest "core-control-plane=${DG_CORE}" \
    --component-digest "operator-service=${DG_OP}" \
    --component-digest "console-v1=${DG_WEB}" \
    --component-digest "pg-migrator=${DG_MIG}" \
    --component-digest "lifecycle-agent=${DG_OLD}" >/dev/null 2>&1; then
  echo "FAIL: --component-digest against an already-registered release must fail closed" >&2
  exit 1
fi

# --sign-images signs every image and the list behind its version tag before the release is registered,
# leaves a signed image alone, and publishes nothing when signing fails.
cat > "$SPLIT_BIN/cosign" <<'MOCK_COSIGN'
#!/usr/bin/env bash
echo "COSIGN: $*" >> "$MOCK_LOG"
ref="${!#}"
case "$1" in
  verify) grep -qxF "$ref" "$MOCK_SIGNED" ;;
  sign) [[ "$ref" != *"${MOCK_SIGN_FAIL:-none}"* ]] && echo "$ref" >> "$MOCK_SIGNED" ;;
esac
MOCK_COSIGN
printf '#!/bin/sh\nexit 0\n' > "$SPLIT_BIN/sleep"
rm "$SPLIT_BIN/docker"
cat > "$SPLIT_BIN/docker" <<'MOCK_DOCKER_TAGS'
#!/usr/bin/env bash
echo "DOCKER: $*" >> "$MOCK_LOG"
case "$*" in
  "buildx imagetools inspect "*) echo "sha256:$(printf 'e%.0s' {1..64})" ;;
  "run "*" --help") echo "fdai-agent ${MOCK_AGENT_VERBS-verify-image-signatures}" ;;
  "run "*" verify-image-signatures "*) exit "${MOCK_CUSTOMER_CHECK:-0}" ;;
esac
MOCK_DOCKER_TAGS
chmod +x "$SPLIT_BIN/cosign" "$SPLIT_BIN/sleep" "$SPLIT_BIN/docker"
export MOCK_SIGNED="$TMPDIR_TEST/signed-images"
: > "$MOCK_SIGNED"
publish_signed() { # <version>
  : > "$MOCK_LOG"
  PATH="$SPLIT_BIN:$PATH" MOCK_PUBLISH_VERSION="$1" GITHUB_SERVER_URL=https://github.com GITHUB_REPOSITORY=example/repo \
    GITHUB_WORKFLOW_REF=example/repo/.github/workflows/release.yml@refs/heads/main ACTIONS_ID_TOKEN_REQUEST_URL=https://token.example \
    bash "$SCRIPTS_DIR/publish-console-release.sh" \
      --release-hub-url https://hub.msfdai.com --acr pubfdai \
      --version "$1" --source-commit aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa \
      --skip-build --sign-images \
      --component-digest "core-control-plane=${DG_CORE}" \
      --component-digest "operator-service=${DG_OP}" \
      --component-digest "console-v1=${DG_WEB}" \
      --component-digest "pg-migrator=${DG_MIG}" \
      --component-digest "lifecycle-agent=${DG_OLD}" > "$TMPDIR_TEST/sign.out" 2>&1
}
if MOCK_SIGN_FAIL=fdai-pg-migrator publish_signed 1.24.0; then
  echo "FAIL: a release with an unsigned image must not be published" >&2
  exit 1
fi
! grep -q 'Uploaded OCI manifest' "$TMPDIR_TEST/sign.out" || { echo "FAIL: registered a release with an unsigned image" >&2; exit 1; }
: > "$MOCK_SIGNED"
if MOCK_SIGN_FAIL=fdai-pgvector publish_signed 1.24.0 || grep -q 'Uploaded OCI manifest' "$TMPDIR_TEST/sign.out"; then
  echo "FAIL: a release without a signed database image must not be published" >&2
  exit 1
fi
if MOCK_CUSTOMER_CHECK=1 publish_signed 1.24.0 || grep -q 'Uploaded OCI manifest' "$TMPDIR_TEST/sign.out"; then
  echo "FAIL: a release that installations would refuse must not be published" >&2
  exit 1
fi
grep -q "^DOCKER: run .*FDAI_IMAGE_SIGNER_IDENTITY=https://github.com/example/repo/.* verify-image-signatures 1.24.0 pubfdai.azurecr.io .*fdai-pg-migrator@${DG_MIG}" "$MOCK_LOG" \
  || { echo "FAIL: the release must be checked as installations check it" >&2; exit 1; }
MOCK_AGENT_VERBS= publish_signed 1.23.0 || { echo "FAIL: a release with an older agent must be published" >&2; exit 1; }
: > "$MOCK_SIGNED"
publish_signed 1.24.0 || { cat "$TMPDIR_TEST/sign.out" >&2; echo "FAIL: signed publish failed" >&2; exit 1; }
[[ "$(sort -u "$MOCK_SIGNED" | wc -l)" == 11 && "$(wc -l < "$MOCK_SIGNED")" == 11 ]] \
  || { echo "FAIL: each of the 5 images, its version tag and the database image must be signed exactly once" >&2; exit 1; }
grep -q '/fdai-pgvector@sha256:' "$MOCK_SIGNED" && grep -q '^DOCKER: run .* verify-image-signatures .*fdai-pgvector@sha256:' "$MOCK_LOG" \
  || { echo "FAIL: the database image must be signed and checked with the release" >&2; exit 1; }
grep -q -- '^COSIGN: verify --certificate-identity https://github.com/example/repo/.github/workflows/release.yml@refs/heads/main ' "$MOCK_LOG" \
  || { echo "FAIL: a signature must be checked against this workflow" >&2; exit 1; }
last_sign="$(grep -n '] Signed ' "$TMPDIR_TEST/sign.out" | tail -1 | cut -d: -f1)"
first_upload="$(grep -n -m1 'Uploaded OCI manifest' "$TMPDIR_TEST/sign.out" | cut -d: -f1)"
[[ -n "$last_sign" && -n "$first_upload" && "$last_sign" -lt "$first_upload" ]] || { echo "FAIL: images must be signed before the release is registered" >&2; exit 1; }
publish_signed 1.25.0 && ! grep -q '^COSIGN: sign ' "$MOCK_LOG" || { echo "FAIL: a signed image must not be signed again" >&2; exit 1; }
if PATH="$SPLIT_BIN:$PATH" env -u GITHUB_WORKFLOW_REF bash "$SCRIPTS_DIR/publish-console-release.sh" \
  --release-hub-url https://hub.msfdai.com --acr pubfdai --version 1.26.0 --skip-build --sign-images >/dev/null 2>&1; then
  echo "FAIL: --sign-images must refuse to run outside a GitHub workflow" >&2
  exit 1
fi

# --- Test 43: FDAI_RELEASE_LTO defaults to off, honors thin override, and rejects invalid values ---
echo "[test] 43. publish-console-release.sh passes CARGO_PROFILE_RELEASE_LTO=off by default and validates overrides"
: > "$MOCK_LOG"
MOCK_PUBLISH_DIGEST="$DG_CORE" MOCK_PUBLISH_VERSION="1.22.0" \
  bash "$SCRIPTS_DIR/publish-console-release.sh" \
    --release-hub-url https://hub.msfdai.com --acr pubfdai \
    --version 1.22.0 --source-commit aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa \
    --buildx-cache-ref pubfdai.azurecr.io/buildcache:release-console-stack >/dev/null
grep -q -- 'CARGO_PROFILE_RELEASE_LTO=off .*--target console ' "$MOCK_LOG" || { echo "FAIL: console build missing CARGO_PROFILE_RELEASE_LTO=off" >&2; exit 1; }
grep -q -- '--target lifecycle-agent .*CARGO_PROFILE_RELEASE_LTO=off' "$MOCK_LOG" || { echo "FAIL: lifecycle-agent build missing CARGO_PROFILE_RELEASE_LTO=off" >&2; exit 1; }
grep -qE '^DOCKER: build --no-cache .*fdai-pg-migrator:1\.22\.0' "$MOCK_LOG" || { echo "FAIL: fresh fdai-pg-migrator build must pass --no-cache so apk upgrade never uses a stale runner layer" >&2; exit 1; }
: > "$MOCK_LOG"
FDAI_RELEASE_LTO=thin MOCK_PUBLISH_DIGEST="$DG_CORE" MOCK_PUBLISH_VERSION="1.23.0" \
  bash "$SCRIPTS_DIR/publish-console-release.sh" \
    --release-hub-url https://hub.msfdai.com --acr pubfdai \
    --version 1.23.0 --source-commit aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa \
    --buildx-cache-ref pubfdai.azurecr.io/buildcache:release-console-stack >/dev/null
grep -q -- 'CARGO_PROFILE_RELEASE_LTO=thin .*--target console ' "$MOCK_LOG" || { echo "FAIL: console build did not honor FDAI_RELEASE_LTO=thin" >&2; exit 1; }
if FDAI_RELEASE_LTO=bogus bash "$SCRIPTS_DIR/publish-console-release.sh" --print-agent-hash >/dev/null 2>&1; then
  echo "FAIL: invalid FDAI_RELEASE_LTO must fail closed" >&2
  exit 1
fi

grep -q 'RUN apk upgrade --no-cache && apk add --no-cache postgresql16-client' "$SCRIPTS_DIR/publish-console-release.sh" \
  || { echo "FAIL: fdai-pg-migrator Dockerfile must run apk upgrade --no-cache before installing postgresql16-client" >&2; exit 1; }
for f in publish-console-release.sh:1 deploy-console-azure.sh:2; do
  [[ "$(grep -A1 -x 'USER 65532:65532' "$SCRIPTS_DIR/${f%:*}" | grep -c 'ENTRYPOINT.*fdai-run-migrations.sh')" == "${f#*:}" ]] \
    || { echo "FAIL: every fdai-pg-migrator Dockerfile in ${f%:*} must run as a non-root user" >&2; exit 1; }
done
grep -q '^ALPINE_PINNED_IMAGE="alpine:3\.23@sha256:' "$SCRIPTS_DIR/publish-console-release.sh" \
  || { echo "FAIL: fdai-pg-migrator must pin supported Alpine 3.23 instead of EOL 3.21" >&2; exit 1; }
! grep -q 'alpine:3\.21' "$SCRIPTS_DIR/publish-console-release.sh" \
  || { echo "FAIL: publish-console-release.sh must not reference EOL alpine:3.21" >&2; exit 1; }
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
oai_run 0 --yes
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
jq -e '.properties.globalValidation.excludedPaths == ["/setup/mail-approval"] and .properties.platform.enabled' "$MOCK_AUTH_FILE" >/dev/null || oai_fail "wrong sign-in settings"
oai_run 0 "${MAIL_BASE[@]}" --dry-run
! grep -q "where the approval returns" "$TMPDIR_TEST/oai.out" || oai_fail "the exception must be added once"
rm -f "$MOCK_AUTH_FILE"
oai_run 0 "${MAIL_BASE[@]}" --skip-auth-repair --dry-run
! grep -q "where the approval returns" "$TMPDIR_TEST/oai.out" || oai_fail "--skip-auth-repair must keep the sign-in settings"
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

echo "[test] PASS: all 55 synthetic update-console-azure and publish-console-release checks passed."
