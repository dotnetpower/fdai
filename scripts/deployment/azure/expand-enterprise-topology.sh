#!/usr/bin/env bash
# Incremental Enterprise workload topology expansion for an existing Lite FDAI installation.
#
# Enforces FDAI Constitution Principle 7 & 9 (Executor Privilege Separation):
# - Creates a dedicated user-assigned Managed Identity (`uami-fdai-executor`) strictly
#   separate from `uami-core` and `uami-console`.
# - Never silently grants subscription-wide Azure write RBAC. Role assignments require
#   explicit Owner approval via `--approve-executor-rbac --executor-scope <arm-scope>`.
# - Preserves existing PostgreSQL data, Entra App registration, and Trial/Entitlement anchors.

set -euo pipefail
set +x
umask 077

RUNTIME="aca"
EDITION="full-enterprise"
RG=""
SUBSCRIPTION_ID=""
REGION=""
ACR_LOGIN=""
IMAGE_TAG="${FDAI_RELEASE_VERSION:-latest}"
ENV_NAME="cae-fdai-console"
AKS_CLUSTER=""
K8S_NAMESPACE="fdai"
UAMI_EXECUTOR_NAME="uami-fdai-executor"
UAMI_INGESTION_NAME="uami-fdai-ingestion"
APPROVE_EXECUTOR_RBAC=0
EXECUTOR_SCOPE=""
EXECUTOR_ROLE="Reader"
DRY_RUN=0

usage() {
  cat <<'EOF'
Usage: scripts/deployment/azure/expand-enterprise-topology.sh \
  --resource-group <existing-rg> \
  --edition standard-sre|full-enterprise \
  [--runtime aca|aks] \
  [--subscription <subscription-id>] \
  [--acr-login <acr.azurecr.io>] \
  [--image-tag <tag>] \
  [--env-name <aca-env>] \
  [--aks-cluster <name> --k8s-namespace <ns>] \
  [--approve-executor-rbac --executor-scope <arm-scope> --executor-role <role>] \
  [--dry-run]
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --runtime) RUNTIME="$2"; shift 2 ;;
    --edition) EDITION="$2"; shift 2 ;;
    --resource-group|-g) RG="$2"; shift 2 ;;
    --subscription|-s) SUBSCRIPTION_ID="$2"; shift 2 ;;
    --region|-l) REGION="$2"; shift 2 ;;
    --acr-login) ACR_LOGIN="$2"; shift 2 ;;
    --image-tag) IMAGE_TAG="$2"; shift 2 ;;
    --env-name) ENV_NAME="$2"; shift 2 ;;
    --aks-cluster) AKS_CLUSTER="$2"; shift 2 ;;
    --k8s-namespace) K8S_NAMESPACE="$2"; shift 2 ;;
    --uami-executor-name) UAMI_EXECUTOR_NAME="$2"; shift 2 ;;
    --uami-ingestion-name) UAMI_INGESTION_NAME="$2"; shift 2 ;;
    --approve-executor-rbac) APPROVE_EXECUTOR_RBAC=1; shift ;;
    --executor-scope) EXECUTOR_SCOPE="$2"; shift 2 ;;
    --executor-role) EXECUTOR_ROLE="$2"; shift 2 ;;
    --dry-run) DRY_RUN=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "ERROR: unknown argument '$1'" >&2; usage >&2; exit 2 ;;
  esac
done

case "$RUNTIME" in
  aca|container-apps) RUNTIME="aca" ;;
  aks) RUNTIME="aks" ;;
  *) echo "ERROR: --runtime must be aca or aks, got '$RUNTIME'" >&2; exit 2 ;;
esac

case "$EDITION" in
  standard|standard-sre)
    EDITION="standard-sre"
    WORKLOADS=("isolated-executor")
    JOBS=("canary")
    ;;
  enterprise|full|full-enterprise)
    EDITION="full-enterprise"
    WORKLOADS=("isolated-executor" "document-ingestion-api" "document-processing-worker")
    JOBS=("canary" "cost-collector")
    ;;
  *)
    echo "ERROR: --edition must be standard-sre or full-enterprise for topology expansion, got '$EDITION'" >&2
    exit 2
    ;;
esac

if [[ -z "$RG" || ! "$RG" =~ ^[A-Za-z0-9._()-]{1,90}$ ]]; then
  echo "ERROR: valid --resource-group is required." >&2
  exit 2
fi
if [[ "$APPROVE_EXECUTOR_RBAC" -eq 1 && -z "$EXECUTOR_SCOPE" ]]; then
  echo "ERROR: --approve-executor-rbac requires an explicit --executor-scope (never silent subscription-wide mutation)." >&2
  exit 2
fi

if [[ "$DRY_RUN" -eq 1 ]]; then
  echo "[expand-enterprise-topology] DRY RUN (no Azure resources mutated)"
  echo "  runtime              : ${RUNTIME}"
  echo "  resource_group       : ${RG}"
  echo "  target_edition       : ${EDITION}"
  echo "  dedicated_identities : ${UAMI_EXECUTOR_NAME} (isolated-executor only)$([[ "$EDITION" == "full-enterprise" ]] && echo ", ${UAMI_INGESTION_NAME}")"
  echo "  added_workloads      : ${WORKLOADS[*]}"
  echo "  added_jobs           : ${JOBS[*]}"
  echo "  executor_rbac        : $([[ "$APPROVE_EXECUTOR_RBAC" -eq 1 ]] && echo "explicit scope=${EXECUTOR_SCOPE} role=${EXECUTOR_ROLE}" || echo "deferred (manual Owner review required; zero silent mutation RBAC)")"
  exit 0
fi

for bin in az jq; do
  if ! command -v "$bin" >/dev/null 2>&1; then
    echo "ERROR: required tool '$bin' is not installed." >&2
    exit 2
  fi
done
if [[ -n "$SUBSCRIPTION_ID" ]]; then
  az() { command az "$@" --subscription "$SUBSCRIPTION_ID"; }
fi
if [[ "$(az group exists --name "$RG" -o tsv)" != "true" ]]; then
  echo "ERROR: resource group '$RG' does not exist." >&2
  exit 2
fi
REGION="${REGION:-$(az group show -n "$RG" --query location -o tsv)}"
if [[ -z "$ACR_LOGIN" ]]; then
  ACR_LOGIN="$(az acr list -g "$RG" --query '[0].loginServer' -o tsv)"
fi
if [[ -z "$ACR_LOGIN" ]]; then
  echo "ERROR: could not discover ACR in '${RG}'; pass --acr-login." >&2
  exit 2
fi
ACR_ID="$(az acr list -g "$RG" --query "[?loginServer=='${ACR_LOGIN}'] | [0].id" -o tsv)"

# 1. Provision dedicated UAMI for isolated-executor (strictly separated from uami-core / uami-console)
az identity create -g "$RG" -n "$UAMI_EXECUTOR_NAME" -l "$REGION" -o none
UAMI_EXEC_ID="$(az identity show -g "$RG" -n "$UAMI_EXECUTOR_NAME" --query id -o tsv)"
UAMI_EXEC_PRINCIPAL="$(az identity show -g "$RG" -n "$UAMI_EXECUTOR_NAME" --query principalId -o tsv)"
UAMI_EXEC_CLIENT="$(az identity show -g "$RG" -n "$UAMI_EXECUTOR_NAME" --query clientId -o tsv)"
if [[ -n "$ACR_ID" ]]; then
  az role assignment create --assignee-object-id "$UAMI_EXEC_PRINCIPAL" --assignee-principal-type ServicePrincipal \
    --role AcrPull --scope "$ACR_ID" -o none 2>/dev/null || true
fi

if [[ "$APPROVE_EXECUTOR_RBAC" -eq 1 ]]; then
  az role assignment create --assignee-object-id "$UAMI_EXEC_PRINCIPAL" --assignee-principal-type ServicePrincipal \
    --role "$EXECUTOR_ROLE" --scope "$EXECUTOR_SCOPE" -o none
else
  echo "[expand-enterprise-topology] NOTE: No Azure mutation RBAC was assigned to '${UAMI_EXECUTOR_NAME}'."
  echo "  Review and run explicitly as Owner when ready for governed execution:"
  echo "  az role assignment create --assignee-object-id ${UAMI_EXEC_PRINCIPAL} --assignee-principal-type ServicePrincipal --role <scoped-role> --scope <target-arm-scope>"
fi

if [[ "$EDITION" == "full-enterprise" ]]; then
  az identity create -g "$RG" -n "$UAMI_INGESTION_NAME" -l "$REGION" -o none
  UAMI_ING_ID="$(az identity show -g "$RG" -n "$UAMI_INGESTION_NAME" --query id -o tsv)"
  UAMI_ING_PRINCIPAL="$(az identity show -g "$RG" -n "$UAMI_INGESTION_NAME" --query principalId -o tsv)"
  UAMI_ING_CLIENT="$(az identity show -g "$RG" -n "$UAMI_INGESTION_NAME" --query clientId -o tsv)"
  if [[ -n "$ACR_ID" ]]; then
    az role assignment create --assignee-object-id "$UAMI_ING_PRINCIPAL" --assignee-principal-type ServicePrincipal \
      --role AcrPull --scope "$ACR_ID" -o none 2>/dev/null || true
  fi
fi

# 2. Deploy incremental workloads (internal ingress only; zero external exposure)
if [[ "$RUNTIME" == "aca" ]]; then
  az containerapp create -g "$RG" -n "ca-fdai-executor" --environment "$ENV_NAME" \
    --image "${ACR_LOGIN}/fdai-isolated-executor:${IMAGE_TAG}" \
    --user-assigned "$UAMI_EXEC_ID" --registry-server "$ACR_LOGIN" --registry-identity "$UAMI_EXEC_ID" \
    --ingress internal --target-port 8013 --allow-insecure \
    --min-replicas 1 --max-replicas 2 --cpu 0.5 --memory 1.0Gi \
    --env-vars "HOST=0.0.0.0" "FDAI_ISOLATED_EXECUTOR_PORT=8013" "AZURE_CLIENT_ID=${UAMI_EXEC_CLIENT}" -o none
  if [[ "$EDITION" == "full-enterprise" ]]; then
    az containerapp create -g "$RG" -n "ca-fdai-ingestion" --environment "$ENV_NAME" \
      --image "${ACR_LOGIN}/fdai-document-ingestion-api:${IMAGE_TAG}" \
      --user-assigned "$UAMI_ING_ID" --registry-server "$ACR_LOGIN" --registry-identity "$UAMI_ING_ID" \
      --ingress internal --target-port 8011 --allow-insecure \
      --min-replicas 1 --max-replicas 2 --cpu 0.5 --memory 1.0Gi \
      --env-vars "HOST=0.0.0.0" "FDAI_DOCUMENT_INGESTION_API_PORT=8011" "AZURE_CLIENT_ID=${UAMI_ING_CLIENT}" -o none
    az containerapp create -g "$RG" -n "ca-fdai-doc-worker" --environment "$ENV_NAME" \
      --image "${ACR_LOGIN}/fdai-document-processing-worker:${IMAGE_TAG}" \
      --user-assigned "$UAMI_ING_ID" --registry-server "$ACR_LOGIN" --registry-identity "$UAMI_ING_ID" \
      --ingress internal --target-port 8012 --allow-insecure \
      --min-replicas 1 --max-replicas 2 --cpu 0.5 --memory 1.5Gi \
      --env-vars "HOST=0.0.0.0" "FDAI_DOCUMENT_PROCESSING_WORKER_PORT=8012" "AZURE_CLIENT_ID=${UAMI_ING_CLIENT}" -o none
  fi
else
  az aks get-credentials -g "$RG" -n "${AKS_CLUSTER:-aks-fdai}" --overwrite-existing >/dev/null
  AKS_OIDC="$(az aks show -g "$RG" -n "${AKS_CLUSTER:-aks-fdai}" --query oidcIssuerProfile.issuerUrl -o tsv)"
  az identity federated-credential create -g "$RG" --identity-name "$UAMI_EXECUTOR_NAME" \
    --name "aks-${K8S_NAMESPACE}-executor" --issuer "$AKS_OIDC" \
    --subject "system:serviceaccount:${K8S_NAMESPACE}:fdai-executor-sa" \
    --audience "api://AzureADTokenExchange" -o none 2>/dev/null || true
  kubectl -n "$K8S_NAMESPACE" apply -f - <<EOF
apiVersion: v1
kind: ServiceAccount
metadata:
  name: fdai-executor-sa
  annotations:
    azure.workload.identity/client-id: "${UAMI_EXEC_CLIENT}"
---
apiVersion: apps/v1
kind: Deployment
metadata:
  name: fdai-isolated-executor
spec:
  replicas: 1
  selector:
    matchLabels: { app: fdai-isolated-executor }
  template:
    metadata:
      labels:
        app: fdai-isolated-executor
        azure.workload.identity/use: "true"
    spec:
      serviceAccountName: fdai-executor-sa
      containers:
        - name: isolated-executor
          image: "${ACR_LOGIN}/fdai-isolated-executor:${IMAGE_TAG}"
          ports: [{ containerPort: 8013 }]
          env:
            - { name: HOST, value: "0.0.0.0" }
            - { name: FDAI_ISOLATED_EXECUTOR_PORT, value: "8013" }
            - { name: AZURE_CLIENT_ID, value: "${UAMI_EXEC_CLIENT}" }
EOF
  kubectl -n "$K8S_NAMESPACE" rollout status deployment/fdai-isolated-executor --timeout=240s
fi

echo "[expand-enterprise-topology] Expanded '${RG}' with ${EDITION} workloads (${WORKLOADS[*]})."
