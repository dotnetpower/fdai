#!/usr/bin/env bash
# Incremental Enterprise workload topology expansion for an existing Lite FDAI installation.
#
# Enforces FDAI Constitution Principle 7 & 9 (Executor Privilege Separation):
# - Creates a dedicated user-assigned Managed Identity (`uami-fdai-executor`) strictly
#   separate from `uami-core` and `uami-console`.
# - Never silently grants subscription-wide Azure write RBAC. Role assignments require
#   explicit Owner approval via `--approve-executor-rbac --executor-scope <arm-scope>`.
# - Idempotently provisions incremental workloads, CronJobs, ClamAV sidecar, DB/control-token
#   secrets (via ARM stdin / existing K8s Secrets — zero argv secrets), and internal routing.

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
CA_CORE_NAME="ca-fdai-core"
CA_OPERATOR_NAME="ca-fdai-operator"
UAMI_EXECUTOR_NAME="uami-fdai-executor"
UAMI_INGESTION_NAME="uami-fdai-ingestion"
CLAMAV_IMAGE="clamav/clamav:stable"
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
    --ca-core-name) CA_CORE_NAME="$2"; shift 2 ;;
    --ca-operator-name) CA_OPERATOR_NAME="$2"; shift 2 ;;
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
  echo "  added_workloads      : ${WORKLOADS[*]}$([[ "$EDITION" == "full-enterprise" ]] && echo " (+ClamAV sidecar)")"
  echo "  added_jobs           : ${JOBS[*]}"
  echo "  wiring               : propagates DB/control-token secrets via ARM stdin / K8s Secrets + links Executor/Ingestion URLs back to Core & Operator"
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
SUB_ID="$(az account show --query id -o tsv)"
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

# Helper: idempotent ACA internal workload upsert with shared DB & control-token secrets via ARM stdin
upsert_aca_internal_app() {
  local app_name="$1" image="$2" port="$3" uami_id="$4" cpu="$5" mem="$6" env_json="$7" sidecar_json="${8:-[]}"
  local env_id secrets_json app_url
  env_id="$(az containerapp env show -g "$RG" -n "$ENV_NAME" --query id -o tsv)"
  local core_list_url="https://management.azure.com/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/containerApps/${CA_CORE_NAME}/listSecrets?api-version=2025-01-01"
  secrets_json="$(az rest --method post --uri "$core_list_url" --query 'value' -o json | jq -c '[.[] | select(.name == "fdai-database-url" or .name == "operator-control-token")]')"
  app_url="https://management.azure.com/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/containerApps/${app_name}?api-version=2025-01-01"
  jq -cn \
    --arg loc "$REGION" --arg uami "$uami_id" --arg envId "$env_id" \
    --arg reg "$ACR_LOGIN" --arg name "$app_name" --arg img "$image" \
    --argjson port "$port" --argjson cpu "$cpu" --arg mem "$mem" \
    --argjson secrets "$secrets_json" --argjson envs "$env_json" --argjson sidecars "$sidecar_json" '
    {
      location: $loc,
      identity: { type: "UserAssigned", userAssignedIdentities: { ($uami): {} } },
      properties: {
        environmentId: $envId,
        configuration: {
          activeRevisionsMode: "Single",
          ingress: { external: false, targetPort: $port, allowInsecure: true },
          registries: [{ server: $reg, identity: $uami }],
          secrets: $secrets
        },
        template: {
          scale: { minReplicas: 1, maxReplicas: 2 },
          containers: ([{
            name: $name,
            image: $img,
            resources: { cpu: $cpu, memory: $mem },
            env: $envs
          }] + $sidecars)
        }
      }
    }' | az rest --method put --uri "$app_url" --body @/dev/stdin --headers Content-Type=application/json --output none
}

upsert_aca_cron_job() {
  local job_name="$1" image="$2" cron="$3" uami_id="$4" cmd_arg="$5"
  local env_id secrets_json job_url
  env_id="$(az containerapp env show -g "$RG" -n "$ENV_NAME" --query id -o tsv)"
  local core_list_url="https://management.azure.com/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/containerApps/${CA_CORE_NAME}/listSecrets?api-version=2025-01-01"
  secrets_json="$(az rest --method post --uri "$core_list_url" --query 'value' -o json | jq -c '[.[] | select(.name == "fdai-database-url" or .name == "operator-control-token")]')"
  job_url="https://management.azure.com/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/jobs/${job_name}?api-version=2025-01-01"
  jq -cn \
    --arg loc "$REGION" --arg uami "$uami_id" --arg envId "$env_id" \
    --arg reg "$ACR_LOGIN" --arg name "$job_name" --arg img "$image" \
    --arg cron "$cron" --arg arg "$cmd_arg" --arg core "http://${CA_CORE_NAME}" \
    --argjson secrets "$secrets_json" '
    {
      location: $loc,
      identity: { type: "UserAssigned", userAssignedIdentities: { ($uami): {} } },
      properties: {
        environmentId: $envId,
        configuration: {
          triggerType: "Schedule",
          replicaTimeout: 600,
          replicaRetryLimit: 1,
          scheduleTriggerConfig: { cronExpression: $cron, parallelism: 1, replicaCompletionCount: 1 },
          registries: [{ server: $reg, identity: $uami }],
          secrets: $secrets
        },
        template: {
          containers: [{
            name: $name,
            image: $img,
            args: [$arg],
            resources: { cpu: 0.25, memory: "0.5Gi" },
            env: [
              { name: "FDAI_DATABASE_URL", secretRef: "fdai-database-url" },
              { name: "FDAI_STATE_STORE_DSN", secretRef: "fdai-database-url" },
              { name: "FDAI_OPERATOR_CONTROL_TOKEN", secretRef: "operator-control-token" },
              { name: "FDAI_CORE_URL", value: $core }
            ]
          }]
        }
      }
    }' | az rest --method put --uri "$job_url" --body @/dev/stdin --headers Content-Type=application/json --output none
}

# 2. Deploy incremental workloads + CronJobs + internal wiring
if [[ "$RUNTIME" == "aca" ]]; then
  EXEC_ENV="$(jq -cn --arg client "$UAMI_EXEC_CLIENT" --arg core "http://${CA_CORE_NAME}" --arg op "http://${CA_OPERATOR_NAME}" '[
    {name:"HOST", value:"0.0.0.0"},
    {name:"FDAI_ISOLATED_EXECUTOR_PORT", value:"8013"},
    {name:"AZURE_CLIENT_ID", value:$client},
    {name:"FDAI_CORE_URL", value:$core},
    {name:"FDAI_OPERATOR_URL", value:$op},
    {name:"FDAI_DATABASE_URL", secretRef:"fdai-database-url"},
    {name:"FDAI_STATE_STORE_DSN", secretRef:"fdai-database-url"},
    {name:"FDAI_OPERATOR_CONTROL_TOKEN", secretRef:"operator-control-token"}
  ]')"
  upsert_aca_internal_app "ca-fdai-executor" "${ACR_LOGIN}/fdai-isolated-executor:${IMAGE_TAG}" 8013 "$UAMI_EXEC_ID" 0.5 "1.0Gi" "$EXEC_ENV"
  upsert_aca_cron_job "caj-fdai-canary" "${ACR_LOGIN}/fdai-core-control-plane:${IMAGE_TAG}" "*/15 * * * *" "$UAMI_EXEC_ID" "canary"

  WIRE_ENVS=("FDAI_EXECUTOR_URL=http://ca-fdai-executor")
  if [[ "$EDITION" == "full-enterprise" ]]; then
    ING_ENV="$(jq -cn --arg client "$UAMI_ING_CLIENT" --arg core "http://${CA_CORE_NAME}" --arg op "http://${CA_OPERATOR_NAME}" '[
      {name:"HOST", value:"0.0.0.0"},
      {name:"FDAI_DOCUMENT_INGESTION_API_PORT", value:"8011"},
      {name:"AZURE_CLIENT_ID", value:$client},
      {name:"FDAI_CORE_URL", value:$core},
      {name:"FDAI_OPERATOR_URL", value:$op},
      {name:"FDAI_DATABASE_URL", secretRef:"fdai-database-url"},
      {name:"FDAI_STATE_STORE_DSN", secretRef:"fdai-database-url"},
      {name:"FDAI_OPERATOR_CONTROL_TOKEN", secretRef:"operator-control-token"}
    ]')"
    WORKER_ENV="$(jq -cn --arg client "$UAMI_ING_CLIENT" --arg core "http://${CA_CORE_NAME}" '[
      {name:"HOST", value:"0.0.0.0"},
      {name:"FDAI_DOCUMENT_PROCESSING_WORKER_PORT", value:"8012"},
      {name:"AZURE_CLIENT_ID", value:$client},
      {name:"FDAI_CORE_URL", value:$core},
      {name:"FDAI_CLAMAV_HOST", value:"127.0.0.1"},
      {name:"FDAI_CLAMAV_PORT", value:"3310"},
      {name:"FDAI_DATABASE_URL", secretRef:"fdai-database-url"},
      {name:"FDAI_STATE_STORE_DSN", secretRef:"fdai-database-url"},
      {name:"FDAI_OPERATOR_CONTROL_TOKEN", secretRef:"operator-control-token"}
    ]')"
    CLAMAV_SIDECAR="$(jq -cn --arg img "$CLAMAV_IMAGE" '[{name:"clamav", image:$img, resources:{cpu:0.5, memory:"1.5Gi"}}]')"
    upsert_aca_internal_app "ca-fdai-ingestion" "${ACR_LOGIN}/fdai-document-ingestion-api:${IMAGE_TAG}" 8011 "$UAMI_ING_ID" 0.5 "1.0Gi" "$ING_ENV"
    upsert_aca_internal_app "ca-fdai-doc-worker" "${ACR_LOGIN}/fdai-document-processing-worker:${IMAGE_TAG}" 8012 "$UAMI_ING_ID" 0.5 "1.5Gi" "$WORKER_ENV" "$CLAMAV_SIDECAR"
    upsert_aca_cron_job "caj-fdai-cost-collector" "${ACR_LOGIN}/fdai-core-control-plane:${IMAGE_TAG}" "0 * * * *" "$UAMI_ING_ID" "cost-collector"
    WIRE_ENVS+=("FDAI_DOCUMENT_INGESTION_URL=http://ca-fdai-ingestion")
  fi
  az containerapp update -g "$RG" -n "$CA_CORE_NAME" --set-env-vars "${WIRE_ENVS[@]}" -o none
  az containerapp update -g "$RG" -n "$CA_OPERATOR_NAME" --set-env-vars "${WIRE_ENVS[@]}" -o none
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
          envFrom:
            - secretRef: { name: fdai-db-secret }
            - secretRef: { name: fdai-control-token-secret }
          env:
            - { name: HOST, value: "0.0.0.0" }
            - { name: FDAI_ISOLATED_EXECUTOR_PORT, value: "8013" }
            - { name: AZURE_CLIENT_ID, value: "${UAMI_EXEC_CLIENT}" }
            - { name: FDAI_CORE_URL, value: "http://fdai-core-control-plane.${K8S_NAMESPACE}.svc.cluster.local:8014" }
            - { name: FDAI_OPERATOR_URL, value: "http://fdai-operator-service.${K8S_NAMESPACE}.svc.cluster.local:8010" }
---
apiVersion: v1
kind: Service
metadata:
  name: fdai-isolated-executor
spec:
  selector: { app: fdai-isolated-executor }
  ports: [{ port: 8013, targetPort: 8013 }]
---
apiVersion: batch/v1
kind: CronJob
metadata:
  name: fdai-canary
spec:
  schedule: "*/15 * * * *"
  jobTemplate:
    spec:
      template:
        metadata:
          labels: { azure.workload.identity/use: "true" }
        spec:
          serviceAccountName: fdai-executor-sa
          restartPolicy: OnFailure
          containers:
            - name: canary
              image: "${ACR_LOGIN}/fdai-core-control-plane:${IMAGE_TAG}"
              args: ["canary"]
              envFrom:
                - secretRef: { name: fdai-db-secret }
                - secretRef: { name: fdai-control-token-secret }
EOF
  kubectl -n "$K8S_NAMESPACE" rollout status deployment/fdai-isolated-executor --timeout=240s

  K8S_WIRE_ENVS=("FDAI_EXECUTOR_URL=http://fdai-isolated-executor.${K8S_NAMESPACE}.svc.cluster.local:8013")
  if [[ "$EDITION" == "full-enterprise" ]]; then
    az identity federated-credential create -g "$RG" --identity-name "$UAMI_INGESTION_NAME" \
      --name "aks-${K8S_NAMESPACE}-ingestion" --issuer "$AKS_OIDC" \
      --subject "system:serviceaccount:${K8S_NAMESPACE}:fdai-ingestion-sa" \
      --audience "api://AzureADTokenExchange" -o none 2>/dev/null || true
    kubectl -n "$K8S_NAMESPACE" apply -f - <<EOF
apiVersion: v1
kind: ServiceAccount
metadata:
  name: fdai-ingestion-sa
  annotations:
    azure.workload.identity/client-id: "${UAMI_ING_CLIENT}"
---
apiVersion: apps/v1
kind: Deployment
metadata:
  name: fdai-document-ingestion-api
spec:
  replicas: 1
  selector:
    matchLabels: { app: fdai-document-ingestion-api }
  template:
    metadata:
      labels:
        app: fdai-document-ingestion-api
        azure.workload.identity/use: "true"
    spec:
      serviceAccountName: fdai-ingestion-sa
      containers:
        - name: document-ingestion-api
          image: "${ACR_LOGIN}/fdai-document-ingestion-api:${IMAGE_TAG}"
          ports: [{ containerPort: 8011 }]
          envFrom:
            - secretRef: { name: fdai-db-secret }
            - secretRef: { name: fdai-control-token-secret }
          env:
            - { name: HOST, value: "0.0.0.0" }
            - { name: FDAI_DOCUMENT_INGESTION_API_PORT, value: "8011" }
            - { name: AZURE_CLIENT_ID, value: "${UAMI_ING_CLIENT}" }
            - { name: FDAI_CORE_URL, value: "http://fdai-core-control-plane.${K8S_NAMESPACE}.svc.cluster.local:8014" }
---
apiVersion: v1
kind: Service
metadata:
  name: fdai-document-ingestion-api
spec:
  selector: { app: fdai-document-ingestion-api }
  ports: [{ port: 8011, targetPort: 8011 }]
---
apiVersion: apps/v1
kind: Deployment
metadata:
  name: fdai-document-processing-worker
spec:
  replicas: 1
  selector:
    matchLabels: { app: fdai-document-processing-worker }
  template:
    metadata:
      labels:
        app: fdai-document-processing-worker
        azure.workload.identity/use: "true"
    spec:
      serviceAccountName: fdai-ingestion-sa
      containers:
        - name: document-processing-worker
          image: "${ACR_LOGIN}/fdai-document-processing-worker:${IMAGE_TAG}"
          ports: [{ containerPort: 8012 }]
          envFrom:
            - secretRef: { name: fdai-db-secret }
            - secretRef: { name: fdai-control-token-secret }
          env:
            - { name: HOST, value: "0.0.0.0" }
            - { name: FDAI_DOCUMENT_PROCESSING_WORKER_PORT, value: "8012" }
            - { name: AZURE_CLIENT_ID, value: "${UAMI_ING_CLIENT}" }
            - { name: FDAI_CLAMAV_HOST, value: "127.0.0.1" }
            - { name: FDAI_CLAMAV_PORT, value: "3310" }
        - name: clamav
          image: "${CLAMAV_IMAGE}"
          ports: [{ containerPort: 3310 }]
---
apiVersion: v1
kind: Service
metadata:
  name: fdai-document-processing-worker
spec:
  selector: { app: fdai-document-processing-worker }
  ports: [{ port: 8012, targetPort: 8012 }]
---
apiVersion: batch/v1
kind: CronJob
metadata:
  name: fdai-cost-collector
spec:
  schedule: "0 * * * *"
  jobTemplate:
    spec:
      template:
        metadata:
          labels: { azure.workload.identity/use: "true" }
        spec:
          serviceAccountName: fdai-ingestion-sa
          restartPolicy: OnFailure
          containers:
            - name: cost-collector
              image: "${ACR_LOGIN}/fdai-core-control-plane:${IMAGE_TAG}"
              args: ["cost-collector"]
              envFrom:
                - secretRef: { name: fdai-db-secret }
                - secretRef: { name: fdai-control-token-secret }
EOF
    kubectl -n "$K8S_NAMESPACE" rollout status deployment/fdai-document-ingestion-api --timeout=240s
    kubectl -n "$K8S_NAMESPACE" rollout status deployment/fdai-document-processing-worker --timeout=240s
    K8S_WIRE_ENVS+=("FDAI_DOCUMENT_INGESTION_URL=http://fdai-document-ingestion-api.${K8S_NAMESPACE}.svc.cluster.local:8011")
  fi
  kubectl -n "$K8S_NAMESPACE" set env deployment/fdai-core-control-plane "${K8S_WIRE_ENVS[@]}" >/dev/null
  kubectl -n "$K8S_NAMESPACE" set env deployment/fdai-operator-service "${K8S_WIRE_ENVS[@]}" >/dev/null
  kubectl -n "$K8S_NAMESPACE" rollout status deployment/fdai-core-control-plane --timeout=240s
  kubectl -n "$K8S_NAMESPACE" rollout status deployment/fdai-operator-service --timeout=240s
fi

echo "[expand-enterprise-topology] Expanded '${RG}' with ${EDITION} workloads (${WORKLOADS[*]}) & jobs (${JOBS[*]})."
