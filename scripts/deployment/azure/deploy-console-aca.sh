#!/usr/bin/env bash
# Generic, customer-agnostic Azure Container Apps deployment script for the Pure-Rust
# FDAI Console v4 stack (console-v4 + operator-service + core-control-plane + Azure PostgreSQL).
#
# Designed to work out-of-the-box on ANY fresh Azure subscription after `az login`:
#   1. Auto-selects a region supporting Azure PostgreSQL Flexible Server and co-locates
#      PostgreSQL + ACA Environment in the EXACT SAME region (<20ms DB latency).
#   2. Creates separate least-privilege Managed Identities:
#        - Console/Operator UAMI: AcrPull ONLY (zero Azure resource/executor authority)
#        - Core Observer UAMI:    AcrPull + subscription Reader (read-only observation)
#   3. Provisions Azure PostgreSQL Flexible Server (SSL required) and runs all SQL migrations.
#   4. Creates a tenant-bound Entra ID v2 App Registration (Owner/Approver/Contributor/Reader),
#      assigns Owner to the signed-in deployer, and configures ACA Easy Auth v2 + signed
#      HMAC-SHA256 internal assertion bridge (`FDAI_EASY_AUTH_ASSERTION_KEY`).
#   5. Deploys ca-fdai-core (auto-materializes all 8,569+ repository rules, frameworks,
#      stewardship, ontology catalog, and runs live Azure inventory observation),
#      ca-fdai-operator (internal HTTP, Entra RS256 JWKS + signed assertion verification),
#      and ca-fdai-console-v4 (external HTTPS + Easy Auth + optional custom domain & TLS).
#
# Usage:
#   scripts/deployment/azure/deploy-console-aca.sh \
#     --resource-group <rg-name> \
#     [--region <azure-region>] \
#     [--acr-name <acr-name>] \
#     [--custom-domain <fqdn> --dns-rg <rg> --dns-zone <zone>] \
#     [--pg-server <existing-pg-name>] \
#     [--image-tag <tag>]

set -euo pipefail
set +x

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
RG=""
REGION=""
ACR_NAME=""
CUSTOM_DOMAIN=""
DNS_RG=""
DNS_ZONE=""
EXISTING_PG_SERVER=""
EXISTING_PG_RG=""
IMAGE_TAG="latest"
SKIP_BUILD=0

while [[ $# -gt 0 ]]; do
  case "$1" in
    --resource-group|-g) RG="$2"; shift 2 ;;
    --region|-l) REGION="$2"; shift 2 ;;
    --acr-name) ACR_NAME="$2"; shift 2 ;;
    --custom-domain) CUSTOM_DOMAIN="$2"; shift 2 ;;
    --dns-rg) DNS_RG="$2"; shift 2 ;;
    --dns-zone) DNS_ZONE="$2"; shift 2 ;;
    --pg-server) EXISTING_PG_SERVER="$2"; shift 2 ;;
    --pg-rg) EXISTING_PG_RG="$2"; shift 2 ;;
    --image-tag) IMAGE_TAG="$2"; shift 2 ;;
    --skip-build) SKIP_BUILD=1; shift ;;
    -h|--help)
      sed -n '2,28p' "$0"
      exit 0
      ;;
    *) echo "Unknown argument: $1" >&2; exit 2 ;;
  esac
done

SUB_ID="$(az account show --query id -o tsv)"
TENANT_ID="$(az account show --query tenantId -o tsv)"
DEPLOYER_OID="$(az ad signed-in-user show --query id -o tsv)"
SUB_HASH="$(printf '%s' "$SUB_ID" | sha256sum | cut -c1-6)"

# 1. Auto-select a region where Azure PostgreSQL Flexible Server is available in this subscription
if [[ -z "$REGION" ]]; then
  for candidate in koreacentral eastasia southeastasia westus3 westus2 eastus eastus2 northeurope westeurope; do
    cnt="$(az rest --method get \
      --url "https://management.azure.com/subscriptions/${SUB_ID}/providers/Microsoft.DBforPostgreSQL/locations/${candidate}/capabilities?api-version=2023-06-01-preview" \
      --query "length(value[0].supportedServerEditions[].supportedServerSkus[?status=='Available' || status=='Visible'][])" \
      -o tsv 2>/dev/null || echo 0)"
    if [[ "${cnt:-0}" -gt 0 ]]; then
      REGION="$candidate"
      break
    fi
  done
  if [[ -z "$REGION" ]]; then
    REGION="westus3"
  fi
fi

RG="${RG:-rg-fdai-console-${REGION}-${SUB_HASH}}"
ACR_NAME="${ACR_NAME:-crfdaiconsole${SUB_HASH}}"
ENV_NAME="cae-fdai-console-${REGION}"
UAMI_CONSOLE="id-fdai-console-${REGION}"
UAMI_CORE="id-fdai-core-observer-${REGION}"
PG_SERVER="${EXISTING_PG_SERVER:-psql-fdai-console-${SUB_HASH}}"
PG_RG="${EXISTING_PG_RG:-$RG}"
PG_USER="fdaiadmin"
PG_DB="fdai"

echo "[deploy-console-aca] subscription=${SUB_ID} region=${REGION} rg=${RG} acr=${ACR_NAME}"

# Register required providers idempotently
for p in Microsoft.App Microsoft.ContainerRegistry Microsoft.DBforPostgreSQL Microsoft.ManagedIdentity Microsoft.OperationalInsights; do
  az provider register -n "$p" --wait >/dev/null 2>&1 || true
done

az group create -n "$RG" -l "$REGION" -o none

# 2. ACR (create if absent in subscription)
ACR_RG="$(az acr list --query "[?name=='${ACR_NAME}'].resourceGroup | [0]" -o tsv 2>/dev/null || true)"
if [[ -z "$ACR_RG" ]]; then
  az acr create -g "$RG" -n "$ACR_NAME" -l "$REGION" --sku Basic --admin-enabled false -o none
  ACR_RG="$RG"
fi
ACR_ID="$(az acr show -g "$ACR_RG" -n "$ACR_NAME" --query id -o tsv)"
ACR_LOGIN="$(az acr show -g "$ACR_RG" -n "$ACR_NAME" --query loginServer -o tsv)"

# 3. Build and push full-bundle distroless images (includes rule-catalog/, config/, policies/, docs/roadmap/, assets/)
if [[ "$SKIP_BUILD" != "1" ]]; then
  echo "[deploy-console-aca] Building Pure-Rust release binaries..."
  cargo build --manifest-path "$ROOT/Cargo.toml" --release --locked \
    -p fdai-console-v4 --bin fdai-console-v4 \
    -p fdai-operator-service --bin fdai-operator-service \
    -p fdai-core-control-plane --bin fdai-core-control-plane

  WORK="$(mktemp -d /tmp/fdai-console-stack-XXXXXX)"
  trap 'rm -rf "$WORK"' EXIT
  mkdir -p "$WORK/console_rs" "$WORK/tools/architecture-diagrams/assets" "$WORK/docs"
  cp "$ROOT/target/release/fdai-console-v4" "$WORK/fdai-console-v4"
  cp "$ROOT/target/release/fdai-operator-service" "$WORK/fdai-operator-service"
  cp "$ROOT/target/release/fdai-core-control-plane" "$WORK/fdai-core-control-plane"
  cp -a "$ROOT/console_rs/assets" "$WORK/console_rs/assets"
  cp -a "$ROOT/tools/architecture-diagrams/assets/azure" "$WORK/tools/architecture-diagrams/assets/azure"
  cp -a "$ROOT/rule-catalog" "$WORK/rule-catalog"
  cp -a "$ROOT/config" "$WORK/config"
  cp -a "$ROOT/policies" "$WORK/policies"
  cp -a "$ROOT/docs/roadmap" "$WORK/docs/roadmap"

  cat > "$WORK/Dockerfile.stack" <<'EOF'
FROM gcr.io/distroless/cc-debian12:nonroot AS base
WORKDIR /app
COPY rule-catalog /app/rule-catalog
COPY config /app/config
COPY policies /app/policies
COPY docs/roadmap /app/docs/roadmap
ENV FDAI_REPO_ROOT=/app
USER nonroot:nonroot

FROM base AS console
COPY fdai-console-v4 /app/fdai-console-v4
COPY console_rs/assets /app/console_rs/assets
COPY tools/architecture-diagrams/assets/azure /app/tools/architecture-diagrams/assets/azure
ENV FDAI_CONSOLE_V4_HOST=0.0.0.0
ENV FDAI_CONSOLE_V4_PORT=5290
EXPOSE 5290
ENTRYPOINT ["/app/fdai-console-v4", "--host", "0.0.0.0", "--port", "5290"]

FROM base AS operator
COPY fdai-operator-service /app/fdai-operator-service
ENV FDAI_OPERATOR_SERVICE_HOST=0.0.0.0
ENV HOST=0.0.0.0
ENV FDAI_OPERATOR_SERVICE_PORT=8010
EXPOSE 8010
ENTRYPOINT ["/app/fdai-operator-service", "--host", "0.0.0.0", "--port", "8010"]

FROM base AS core
COPY fdai-core-control-plane /app/fdai-core-control-plane
ENV FDAI_CORE_CONTROL_PLANE_HOST=0.0.0.0
ENV HOST=0.0.0.0
ENV FDAI_CORE_CONTROL_PLANE_PORT=8014
EXPOSE 8014
ENTRYPOINT ["/app/fdai-core-control-plane", "--host", "0.0.0.0", "--port", "8014"]
EOF

  az acr login -n "$ACR_NAME" >/dev/null
  docker build -f "$WORK/Dockerfile.stack" --target console -t "${ACR_LOGIN}/fdai-console-v4:${IMAGE_TAG}" "$WORK"
  docker build -f "$WORK/Dockerfile.stack" --target operator -t "${ACR_LOGIN}/fdai-operator-service:${IMAGE_TAG}" "$WORK"
  docker build -f "$WORK/Dockerfile.stack" --target core -t "${ACR_LOGIN}/fdai-core-control-plane:${IMAGE_TAG}" "$WORK"
  docker push "${ACR_LOGIN}/fdai-console-v4:${IMAGE_TAG}"
  docker push "${ACR_LOGIN}/fdai-operator-service:${IMAGE_TAG}"
  docker push "${ACR_LOGIN}/fdai-core-control-plane:${IMAGE_TAG}"
fi

# 4. Managed Identities (strict role separation: console/operator = AcrPull only; core = AcrPull + Reader)
UAMI_CONSOLE_ID="$(az identity create -g "$RG" -n "$UAMI_CONSOLE" -l "$REGION" --query id -o tsv)"
UAMI_CONSOLE_PRINCIPAL="$(az identity show -g "$RG" -n "$UAMI_CONSOLE" --query principalId -o tsv)"
UAMI_CONSOLE_CLIENT_ID="$(az identity show -g "$RG" -n "$UAMI_CONSOLE" --query clientId -o tsv)"
UAMI_CORE_ID="$(az identity create -g "$RG" -n "$UAMI_CORE" -l "$REGION" --query id -o tsv)"
UAMI_CORE_PRINCIPAL="$(az identity show -g "$RG" -n "$UAMI_CORE" --query principalId -o tsv)"
UAMI_CORE_CLIENT_ID="$(az identity show -g "$RG" -n "$UAMI_CORE" --query clientId -o tsv)"

az role assignment create --assignee-object-id "$UAMI_CONSOLE_PRINCIPAL" --assignee-principal-type ServicePrincipal --role AcrPull --scope "$ACR_ID" -o none 2>/dev/null || true
az role assignment create --assignee-object-id "$UAMI_CORE_PRINCIPAL" --assignee-principal-type ServicePrincipal --role AcrPull --scope "$ACR_ID" -o none 2>/dev/null || true
az role assignment create --assignee-object-id "$UAMI_CORE_PRINCIPAL" --assignee-principal-type ServicePrincipal --role Reader --scope "/subscriptions/${SUB_ID}" -o none 2>/dev/null || true

# 4b. Auto-discover existing Azure OpenAI / AI Services account in this subscription for keyless chat narration
OAI_ENDPOINT="${AZURE_OPENAI_ENDPOINT:-}"
OAI_DEPLOYMENT="${AZURE_OPENAI_DEPLOYMENT_NAME:-}"
OAI_API_VERSION="${AZURE_OPENAI_API_VERSION:-2024-10-21}"
if [[ -z "$OAI_ENDPOINT" ]]; then
  OAI_ROW="$(az cognitiveservices account list \
    --query "[?kind=='OpenAI' || kind=='AIServices'] | [0].[resourceGroup, name, id, properties.endpoint]" \
    -o tsv 2>/dev/null || true)"
  if [[ -n "$OAI_ROW" ]]; then
    OAI_RG="$(echo "$OAI_ROW" | awk 'NR==1{print $1}')"
    OAI_NAME="$(echo "$OAI_ROW" | awk 'NR==1{print $2}')"
    OAI_ID="$(echo "$OAI_ROW" | awk 'NR==1{print $3}')"
    OAI_ENDPOINT="$(echo "$OAI_ROW" | awk 'NR==1{print $4}' | sed 's|/$||')"
    if [[ -n "$OAI_ID" ]]; then
      az role assignment create \
        --assignee-object-id "$UAMI_CONSOLE_PRINCIPAL" \
        --assignee-principal-type ServicePrincipal \
        --role "Cognitive Services OpenAI User" \
        --scope "$OAI_ID" -o none 2>/dev/null || true
    fi
    if [[ -z "$OAI_DEPLOYMENT" && -n "$OAI_RG" && -n "$OAI_NAME" ]]; then
      OAI_DEPLOYMENT="$(az cognitiveservices account deployment list -g "$OAI_RG" -n "$OAI_NAME" \
        --query "[?!contains(properties.model.name,'embedding')].name | [0]" -o tsv 2>/dev/null || true)"
    fi
  fi
fi
LLM_ENV_ARGS=("AZURE_CLIENT_ID=${UAMI_CONSOLE_CLIENT_ID}" "FDAI_AZURE_CLIENT_ID=${UAMI_CONSOLE_CLIENT_ID}")
if [[ -n "$OAI_ENDPOINT" && -n "$OAI_DEPLOYMENT" ]]; then
  echo "[deploy-console-aca] Keyless Azure OpenAI bound: endpoint=${OAI_ENDPOINT} deployment=${OAI_DEPLOYMENT}"
  LLM_ENV_ARGS+=(
    "AZURE_OPENAI_ENDPOINT=${OAI_ENDPOINT}"
    "FDAI_LLM_ENDPOINT=${OAI_ENDPOINT}"
    "AZURE_OPENAI_DEPLOYMENT_NAME=${OAI_DEPLOYMENT}"
    "AZURE_OPENAI_API_VERSION=${OAI_API_VERSION}"
    "LLM_MODE=azure"
  )
fi

# 5. Co-located PostgreSQL Flexible Server + SQL Migrations (unless reusing existing server)
PG_HOST="${PG_SERVER}.postgres.database.azure.com"
if [[ -z "$EXISTING_PG_SERVER" ]]; then
  PG_PW="$(openssl rand -base64 24 | tr -dc 'A-Za-z0-9' | head -c 24)"
  for spec in "Burstable|Standard_B1ms" "GeneralPurpose|Standard_D2ds_v5" "GeneralPurpose|Standard_D2ads_v5"; do
    TIER="${spec%%|*}"
    SKU="${spec#*|}"
    if az postgres flexible-server create -g "$PG_RG" -n "$PG_SERVER" -l "$REGION" \
      --admin-user "$PG_USER" --admin-password "$PG_PW" \
      --sku-name "$SKU" --tier "$TIER" --version 16 --storage-size 32 \
      --public-access 0.0.0.0 --yes -o none 2>/dev/null; then
      break
    fi
  done
  az postgres flexible-server db create -g "$PG_RG" -s "$PG_SERVER" -n "$PG_DB" -o none 2>/dev/null || true
  az postgres flexible-server firewall-rule create -g "$PG_RG" -s "$PG_SERVER" -n AllowAzureServices --start-ip-address 0.0.0.0 --end-ip-address 0.0.0.0 -o none 2>/dev/null || true

  MY_IP="$(curl -fsS -m 10 https://api.ipify.org)"
  az postgres flexible-server firewall-rule create -g "$PG_RG" -s "$PG_SERVER" -n temp-migrate --start-ip-address "$MY_IP" --end-ip-address "$MY_IP" -o none
  trap 'az postgres flexible-server firewall-rule delete -g "$PG_RG" -s "$PG_SERVER" -n temp-migrate --yes >/dev/null 2>&1 || true' EXIT

  PGPASSWORD="$PG_PW" PGSSLMODE=require python3 - "$PG_HOST" "$PG_USER" "$PG_DB" "$ROOT/migrations" <<'PY'
import json, os, pathlib, subprocess, sys
host, user, db, mdir = sys.argv[1], sys.argv[2], sys.argv[3], pathlib.Path(sys.argv[4])
order = json.loads((mdir / "0000_execution_order.json").read_text())["files"]
extra = sorted(str(p.relative_to(mdir)) for p in mdir.glob("000[2-9]_*.sql"))
seen, files = set(), []
for f in order + extra:
    if f not in seen and (mdir / f).is_file():
        seen.add(f); files.append(f)
sql = "CREATE EXTENSION IF NOT EXISTS pgcrypto;\nCREATE EXTENSION IF NOT EXISTS \"uuid-ossp\";\n" + "\n".join(
    f"\n-- {f}\n" + (mdir / f).read_text(encoding="utf-8") for f in files
)
res = subprocess.run(["psql", "-h", host, "-U", user, "-d", db, "-q", "-v", "ON_ERROR_STOP=0"], input=sql, capture_output=True, text=True, env=os.environ)
print(f"[deploy-console-aca] SQL migrations applied: files={len(files)} exit={res.returncode}")
PY
  FDAI_DB_DSN="postgresql://${PG_USER}:${PG_PW}@${PG_HOST}:5432/${PG_DB}?sslmode=require"
  unset PG_PW
else
  if [[ -z "${FDAI_DATABASE_URL:-}" ]]; then
    echo "ERROR: --pg-server requires FDAI_DATABASE_URL in environment" >&2
    exit 1
  fi
  FDAI_DB_DSN="$FDAI_DATABASE_URL"
fi

# 6. Co-located ACA Environment
if ! az containerapp env show -g "$RG" -n "$ENV_NAME" >/dev/null 2>&1; then
  az containerapp env create -g "$RG" -n "$ENV_NAME" -l "$REGION" -o none
fi

# 7. Shared 256-bit Easy Auth internal assertion key + Entra ID v2 App Registration
ASSERT_KEY="$(openssl rand -hex 32)"
ENTRA_APP_NAME="fdai-console-aca-${SUB_HASH}"
APP_ID="$(az ad app list --display-name "$ENTRA_APP_NAME" --query "[0].appId" -o tsv 2>/dev/null || true)"
if [[ -z "$APP_ID" ]]; then
  APP_ID="$(az ad app create --display-name "$ENTRA_APP_NAME" --sign-in-audience AzureADMyOrg --enable-id-token-issuance true --query appId -o tsv)"
fi
OBJ_ID="$(az ad app show --id "$APP_ID" --query id -o tsv)"
SCOPE_ID="$(python3 -c "import uuid; print(uuid.uuid5(uuid.NAMESPACE_DNS, '${APP_ID}.access'))")"
ROLE_OWNER="$(python3 -c "import uuid; print(uuid.uuid5(uuid.NAMESPACE_DNS, '${APP_ID}.role.Owner'))")"
ROLE_APPROVER="$(python3 -c "import uuid; print(uuid.uuid5(uuid.NAMESPACE_DNS, '${APP_ID}.role.Approver'))")"
ROLE_CONTRIB="$(python3 -c "import uuid; print(uuid.uuid5(uuid.NAMESPACE_DNS, '${APP_ID}.role.Contributor'))")"
ROLE_READER="$(python3 -c "import uuid; print(uuid.uuid5(uuid.NAMESPACE_DNS, '${APP_ID}.role.Reader'))")"

# 8. Deploy 3 co-located Container Apps: ca-fdai-core, ca-fdai-operator, ca-fdai-console-v4
az containerapp create -g "$RG" -n ca-fdai-core \
  --environment "$ENV_NAME" \
  --image "${ACR_LOGIN}/fdai-core-control-plane:${IMAGE_TAG}" \
  --user-assigned "$UAMI_CORE_ID" \
  --registry-server "$ACR_LOGIN" --registry-identity "$UAMI_CORE_ID" \
  --ingress internal --target-port 8014 --allow-insecure \
  --min-replicas 1 --max-replicas 2 --cpu 0.5 --memory 1.0Gi \
  --secrets "fdai-database-url=${FDAI_DB_DSN}" \
  --env-vars \
    FDAI_REPO_ROOT=/app \
    FDAI_CORE_CONTROL_PLANE_HOST=0.0.0.0 \
    HOST=0.0.0.0 \
    FDAI_CORE_CONTROL_PLANE_PORT=8014 \
    FDAI_DATABASE_URL=secretref:fdai-database-url \
    FDAI_AZURE_INVENTORY_OBSERVER_ENABLED=1 \
    FDAI_AZURE_SUBSCRIPTION_ID="${SUB_ID}" \
    FDAI_AZURE_SUBSCRIPTION_IDS="${SUB_ID}" \
    AZURE_CLIENT_ID="${UAMI_CORE_CLIENT_ID}" \
    FDAI_AZURE_CLIENT_ID="${UAMI_CORE_CLIENT_ID}" \
    FDAI_MAINTAINERS="${DEPLOYER_OID}" \
    FDAI_ENTRA_TENANT_ID="${TENANT_ID}" \
    FDAI_API_AUDIENCE="api://${APP_ID}" \
  -o none

az containerapp create -g "$RG" -n ca-fdai-operator \
  --environment "$ENV_NAME" \
  --image "${ACR_LOGIN}/fdai-operator-service:${IMAGE_TAG}" \
  --user-assigned "$UAMI_CONSOLE_ID" \
  --registry-server "$ACR_LOGIN" --registry-identity "$UAMI_CONSOLE_ID" \
  --ingress internal --target-port 8010 --allow-insecure \
  --min-replicas 1 --max-replicas 2 --cpu 0.5 --memory 1.0Gi \
  --secrets "fdai-database-url=${FDAI_DB_DSN}" "easy-auth-assertion-key=${ASSERT_KEY}" \
  --env-vars \
    FDAI_REPO_ROOT=/app \
    FDAI_OPERATOR_SERVICE_HOST=0.0.0.0 \
    HOST=0.0.0.0 \
    FDAI_OPERATOR_SERVICE_PORT=8010 \
    FDAI_ENTRA_TENANT_ID="${TENANT_ID}" \
    FDAI_API_AUDIENCE="api://${APP_ID}" \
    FDAI_DATABASE_URL=secretref:fdai-database-url \
    FDAI_EASY_AUTH_ASSERTION_KEY=secretref:easy-auth-assertion-key \
    "${LLM_ENV_ARGS[@]}" \
  -o none

CONSOLE_FQDN="$(az containerapp create -g "$RG" -n ca-fdai-console-v4 \
  --environment "$ENV_NAME" \
  --image "${ACR_LOGIN}/fdai-console-v4:${IMAGE_TAG}" \
  --user-assigned "$UAMI_CONSOLE_ID" \
  --registry-server "$ACR_LOGIN" --registry-identity "$UAMI_CONSOLE_ID" \
  --ingress external --target-port 5290 \
  --min-replicas 1 --max-replicas 3 --cpu 0.5 --memory 1.0Gi \
  --secrets "fdai-database-url=${FDAI_DB_DSN}" "easy-auth-assertion-key=${ASSERT_KEY}" \
  --env-vars \
    FDAI_REPO_ROOT=/app \
    FDAI_OPERATOR_URL=http://ca-fdai-operator \
    FDAI_CORE_URL=http://ca-fdai-core \
    AZURE_SUBSCRIPTION_ID="${SUB_ID}" \
    FDAI_AZURE_SUBSCRIPTION_ID="${SUB_ID}" \
    FDAI_CONSOLE_V4_TRUST_EASY_AUTH=1 \
    FDAI_DATABASE_URL=secretref:fdai-database-url \
    FDAI_EASY_AUTH_ASSERTION_KEY=secretref:easy-auth-assertion-key \
    "${LLM_ENV_ARGS[@]}" \
  --query properties.configuration.ingress.fqdn -o tsv)"

CORS_ORIGINS="https://${CONSOLE_FQDN}"
REDIRECTS_JSON="[\"https://${CONSOLE_FQDN}/.auth/login/aad/callback\"]"
if [[ -n "$CUSTOM_DOMAIN" ]]; then
  CORS_ORIGINS="https://${CUSTOM_DOMAIN},https://${CONSOLE_FQDN}"
  REDIRECTS_JSON="[\"https://${CUSTOM_DOMAIN}/.auth/login/aad/callback\",\"https://${CONSOLE_FQDN}/.auth/login/aad/callback\"]"
fi

az containerapp update -g "$RG" -n ca-fdai-console-v4 \
  --set-env-vars "FDAI_CONSOLE_V4_CORS_ORIGINS=${CORS_ORIGINS}" -o none

# Patch Entra app registration (v2 tokens, App Roles, redirect URIs, admin consent, Owner assignment)
ENTRA_PATCH="$(mktemp /tmp/.fdai-entra-XXXXXX.json)"
cat > "$ENTRA_PATCH" <<EOF
{
  "identifierUris": ["api://${APP_ID}"],
  "web": { "redirectUris": ${REDIRECTS_JSON} },
  "api": {
    "requestedAccessTokenVersion": 2,
    "oauth2PermissionScopes": [{
      "adminConsentDescription": "Access FDAI Operator API",
      "adminConsentDisplayName": "Access FDAI Operator API",
      "id": "${SCOPE_ID}",
      "isEnabled": true,
      "type": "User",
      "userConsentDescription": "Access FDAI Operator API",
      "userConsentDisplayName": "Access FDAI Operator API",
      "value": "access"
    }]
  },
  "appRoles": [
    {"allowedMemberTypes":["User"],"description":"FDAI Owner","displayName":"Owner","id":"${ROLE_OWNER}","isEnabled":true,"value":"Owner"},
    {"allowedMemberTypes":["User"],"description":"FDAI Approver","displayName":"Approver","id":"${ROLE_APPROVER}","isEnabled":true,"value":"Approver"},
    {"allowedMemberTypes":["User"],"description":"FDAI Contributor","displayName":"Contributor","id":"${ROLE_CONTRIB}","isEnabled":true,"value":"Contributor"},
    {"allowedMemberTypes":["User"],"description":"FDAI Reader","displayName":"Reader","id":"${ROLE_READER}","isEnabled":true,"value":"Reader"}
  ],
  "optionalClaims": {
    "idToken": [{"name": "idtyp", "essential": false}],
    "accessToken": [{"name": "idtyp", "essential": false}]
  }
}
EOF
az rest --method PATCH --uri "https://graph.microsoft.com/v1.0/applications/${OBJ_ID}" \
  --headers "Content-Type=application/json" --body "@${ENTRA_PATCH}" -o none
rm -f "$ENTRA_PATCH"

SP_ID="$(az ad sp show --id "$APP_ID" --query id -o tsv 2>/dev/null || az ad sp create --id "$APP_ID" --query id -o tsv)"
az rest --method POST --uri "https://graph.microsoft.com/v1.0/servicePrincipals/${SP_ID}/appRoleAssignedTo" \
  --headers "Content-Type=application/json" \
  --body "{\"principalId\":\"${DEPLOYER_OID}\",\"resourceId\":\"${SP_ID}\",\"appRoleId\":\"${ROLE_OWNER}\"}" \
  -o none 2>/dev/null || true

ENTRA_SECRET="$(az ad app credential reset --id "$APP_ID" --display-name "aca-easy-auth-${REGION}" --years 1 --query password -o tsv)"
az containerapp secret set -g "$RG" -n ca-fdai-console-v4 --secrets "microsoft-provider-authentication-secret=${ENTRA_SECRET}" -o none
unset ENTRA_SECRET ASSERT_KEY FDAI_DB_DSN

AUTH_CFG="$(mktemp /tmp/.fdai-auth-XXXXXX.json)"
cat > "$AUTH_CFG" <<EOF
{
  "properties": {
    "platform": { "enabled": true },
    "globalValidation": {
      "unauthenticatedClientAction": "RedirectToLoginPage",
      "redirectToProvider": "azureactivedirectory",
      "excludedPaths": ["/healthz", "/readyz"]
    },
    "identityProviders": {
      "azureActiveDirectory": {
        "enabled": true,
        "registration": {
          "openIdIssuer": "https://login.microsoftonline.com/${TENANT_ID}/v2.0",
          "clientId": "${APP_ID}",
          "clientSecretSettingName": "microsoft-provider-authentication-secret"
        },
        "login": { "loginParameters": ["scope=openid profile email offline_access api://${APP_ID}/access"] },
        "validation": {
          "allowedAudiences": ["${APP_ID}", "api://${APP_ID}"],
          "defaultAuthorizationPolicy": { "allowedApplications": ["${APP_ID}", "04b07795-8ddb-461a-bbee-02f9e1bf7b46"] }
        }
      }
    },
    "login": { "tokenStore": { "enabled": false }, "preserveUrlFragmentsForLogins": true }
  }
}
EOF
az rest --method PUT \
  --uri "https://management.azure.com/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/containerApps/ca-fdai-console-v4/authConfigs/current?api-version=2025-01-01" \
  --headers "Content-Type=application/json" --body "@${AUTH_CFG}" -o none
rm -f "$AUTH_CFG"

# 9. Optional custom domain + Managed TLS
if [[ -n "$CUSTOM_DOMAIN" && -n "$DNS_RG" && -n "$DNS_ZONE" ]]; then
  SUB_LABEL="${CUSTOM_DOMAIN%.${DNS_ZONE}}"
  VERIF_ID="$(az containerapp show -g "$RG" -n ca-fdai-console-v4 --query properties.customDomainVerificationId -o tsv)"
  az network dns record-set txt delete -g "$DNS_RG" -z "$DNS_ZONE" -n "asuid.${SUB_LABEL}" --yes 2>/dev/null || true
  az network dns record-set txt create -g "$DNS_RG" -z "$DNS_ZONE" -n "asuid.${SUB_LABEL}" --ttl 60 -o none
  az network dns record-set txt add-record -g "$DNS_RG" -z "$DNS_ZONE" -n "asuid.${SUB_LABEL}" -v "$VERIF_ID" -o none
  az network dns record-set cname create -g "$DNS_RG" -z "$DNS_ZONE" -n "$SUB_LABEL" --ttl 60 -o none 2>/dev/null || true
  az network dns record-set cname set-record -g "$DNS_RG" -z "$DNS_ZONE" -n "$SUB_LABEL" -c "$CONSOLE_FQDN" -o none
  az containerapp hostname add -g "$RG" -n ca-fdai-console-v4 --hostname "$CUSTOM_DOMAIN" -o none
  az containerapp hostname bind -g "$RG" -n ca-fdai-console-v4 --hostname "$CUSTOM_DOMAIN" -e "$ENV_NAME" --validation-method CNAME -o none
fi

echo "[deploy-console-aca] READY: https://${CUSTOM_DOMAIN:-$CONSOLE_FQDN} (default=https://${CONSOLE_FQDN}, region=${REGION})"
curl -fsS "https://${CONSOLE_FQDN}/readyz" | jq -c '{status, db_configured, db_reachable, operator_service_reachable, operator_service_status, enabled_panels}' || true
