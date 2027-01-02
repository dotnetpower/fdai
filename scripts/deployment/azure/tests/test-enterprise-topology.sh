#!/usr/bin/env bash
# Mocked runs of expand-enterprise-topology.sh. New workloads must read the secrets the way the installed
# Core does: Key Vault with their own identity, or copies when the installation has no vault.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

SCRIPTS_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
T="$(mktemp -d "${TMPDIR:-/tmp}/.fdai-topology-test-XXXXXX")"
trap 'rm -rf "$T"' EXIT
mkdir -p "$T/bin"
export MOCK_DIR="$T/state" MOCK_LOG="$T/calls.log"
export PATH="$T/bin:$PATH" FDAI_KV_RETRY_DELAY=0 FDAI_KV_REF_RETRY_DELAY=0 FDAI_AZ_RETRY_BASE_DELAY=0 FDAI_ACA_POLL_DELAY=0
fail() { echo "FAIL: $*" >&2; tail -n 20 "$T/out" >&2 || true; exit 1; }

cat > "$T/bin/az" <<'MOCK'
#!/usr/bin/env bash
set -uo pipefail
printf '%s\n' "$*" >> "$MOCK_LOG"
arg() { local k="$1"; shift; while [[ $# -gt 1 ]]; do [[ "$1" == "$k" ]] && { printf '%s' "$2"; return; }; shift; done; }
SUB=11111111-2222-3333-4444-555555555555
if [[ "${MOCK_KV:-0}" == 1 ]]; then
  secrets='[{"name":"fdai-database-url","keyVaultUrl":"https://kv-top.vault.azure.net/secrets/fdai-database-url","identity":"/ids/core"},{"name":"operator-control-token","keyVaultUrl":"https://kv-top.vault.azure.net/secrets/operator-control-token","identity":"/ids/core"}]'
else secrets='[{"name":"fdai-database-url"},{"name":"operator-control-token"}]'; fi
[[ "${MOCK_CA:-0}" == 1 ]] && secrets="$(jq -c '. + [{name:"fdai-postgres-ca"}]' <<<"$secrets")"
case "$*" in
  "account show"*) echo "$SUB" ;;
  "cloud show"*) echo '{}' ;;
  "group show"*) echo koreacentral ;;
  "acr list"*loginServer*) echo acrtop.azurecr.io ;;
  "acr repository show-tags"*) [[ -z "${MOCK_TAG:-1}" ]] || echo "${MOCK_TAG:-1.2.0}" ;;
  "acr import"*) : ;;
  "acr list"*) echo '[{"id":"/acr","name":"acrtop","loginServer":"acrtop.azurecr.io","publicNetworkAccess":"Enabled"}]' ;;
  "containerapp env show"*defaultDomain*) echo env.example.invalid ;;
  "containerapp env show"*) echo /env/id ;;
  "containerapp env list"*) echo cae-top ;;
  "containerapp job list"*) echo '[]' ;;
  "containerapp revision list"*) echo rev-1 ;;
  "containerapp list"*) jq -cn --argjson s "$secrets" '[{name:"ca-core", properties:{configuration:{secrets:$s}, template:{containers:[{image:"acr/fdai-core-control-plane:1"}]}}},{name:"ca-ops", properties:{template:{containers:[{image:"acr/fdai-operator-service:1"}]}}}]' ;;
  "containerapp secret show"*"fdai-postgres-ca"*) echo '{"name":"fdai-postgres-ca","value":"ca-line-1\nca-line-2\n"}' ;;
  "containerapp update"*|"identity create"*|"role assignment create"*|"aks get-credentials"*|"identity federated-credential create"*) : ;;
  "identity show"*) n="$(arg -n "$@")"; case "$(arg --query "$@")" in id) echo "/ids/$n" ;; principalId) echo "principal-$n" ;; *) echo "client-$n" ;; esac ;;
  "aks show"*) echo https://issuer.example.invalid/ ;;
  "keyvault show"*) echo '{"name":"kv-top","id":"/subscriptions/s/resourceGroups/rg-top/providers/Microsoft.KeyVault/vaults/kv-top","properties":{"vaultUri":"https://kv-top.vault.azure.net/","enableRbacAuthorization":true}}' ;;
  "rest "*"/ca-core/listSecrets"*) jq -c --argjson had "${MOCK_TOKEN:-0}" 'map(. + {value:(if .name == "fdai-database-url" then "postgresql://u:pw-top@db:5432/fdai" else "token-top" end)})
    + (if $had == 1 then [{name:"executor-dispatch-token", value:"dispatch-top"}] else [] end)' <<<"$secrets" ;;
  "rest "*"/listSecrets"*) jq -c 'map(. + {value:(if .name == "fdai-database-url" then "postgresql://u:pw-top@db:5432/fdai" else "token-top" end)})' <<<"$secrets" ;;
  "rest "*"/roleAssignments?"*) echo '[]' ;;
  "rest "*"/roleAssignments/"*)
    [[ "${MOCK_DENY:-0}" == 1 ]] && { echo '(AuthorizationFailed) no' >&2; exit 1; }
    jq -r --arg u "$(arg --uri "$@")" '"\(.properties.principalId) \($u | capture("/secrets/(?<n>[^/]+)/").n)"' <<<"$(arg --body "$@")" >> "$MOCK_DIR/grants" ;;
  "rest "*"Microsoft.App/"*)
    uri="$(arg --uri "$@")"; n="${uri##*/}"; body="$(arg --body "$@")"
    if [[ "$body" == "@/dev/stdin" ]]; then cat > "$MOCK_DIR/put-${n%%\?*}.json"; else cp "${body#@}" "$MOCK_DIR/put-${n%%\?*}.json"; fi
    # Azure accepts the definition, and the image pull fails later in the operation.
    if [[ "${n%%\?*}" == "${MOCK_REFUSED_PULL:-}" ]]; then
      echo x >> "$MOCK_DIR/sent"
      op=done; [[ "$(wc -l < "$MOCK_DIR/sent")" -gt "${MOCK_REFUSALS:-1}" ]] || op=refused
      echo "INFO:     'Azure-AsyncOperation': 'https://management.azure.com/operations/${op}'" >&2
    fi ;;
  "rest "*"/operations/refused"*) echo '{"status":"Failed","error":{"code":"ContainerAppOperationError","message":"unable to pull image: client with IP 192.0.2.10 is not allowed access"}}' ;;
  "rest "*"/operations/done"*) echo '{"status":"Succeeded"}' ;;
  *) echo "unexpected az $*" >&2; exit 1 ;;
esac
MOCK

cat > "$T/bin/kubectl" <<'MOCK'
#!/usr/bin/env bash
set -uo pipefail
printf 'kubectl %s\n' "$*" >> "$MOCK_LOG"
case "$*" in
  *"get secretproviderclass"*)
    if [[ "${MOCK_KV:-0}" == 1 ]]; then echo '{"items":[{"metadata":{"name":"fdai-kv-core"},"spec":{"parameters":{"clientID":"client-core","keyvaultName":"kv-top","tenantId":"tenant-top","objects":"array:\n  - |\n    objectName: fdai-database-url\n    objectType: secret\n"}}}]}'
    else echo "error: the server doesn't have a resource type \"secretproviderclass\"" >&2; exit 1; fi ;;
  *"get secret fdai-executor-dispatch-secret"*)
    [[ "${MOCK_TOKEN:-0}" == 1 ]] || { echo 'Error from server (NotFound): secrets not found' >&2; exit 1; }
    jq -cn '{data:{FDAI_EXECUTOR_DISPATCH_TOKEN:("dispatch-top"|@base64)}}' ;;
  *"get secret fdai-kv-"*) jq -cn '{data:{FDAI_DATABASE_URL:("dsn-top"|@base64), FDAI_STATE_STORE_DSN:("dsn-top"|@base64), FDAI_OPERATOR_CONTROL_TOKEN:("token-top"|@base64)}}' ;;
  *"get configmap fdai-postgres-ca"*) [[ "${MOCK_CA:-0}" != 1 ]] || echo '{"data":{"ca.crt":"ca-line-1\nca-line-2\n"}}' ;;
  *"create --dry-run=client -f - -o json")
    # Enough of the manifest for the script: kind, name, and a container that still has envFrom.
    # Like kubectl, a client dry run writes the namespace into every object.
    ns=default; [[ "$1" == "-n" ]] && ns="$2"
    awk '/^kind:/{k=$2} /^  name:/ && !n {n=$2} /^---/{print k, n; k=n=""} END{print k, n}' | while read -r k n; do
      jq -cn --arg k "$k" --arg n "$n" --arg ns "$ns" '{spec:{containers:[{name:"app", env:[], envFrom:[{secretRef:{name:"fdai-db-secret"}}], volumeMounts:[{name:"tmp"}]}], volumes:[{name:"tmp"}]}} as $pod
        | {kind:$k, metadata:{name:$n, namespace:$ns}, spec:(if $k == "Deployment" then {template:$pod} elif $k == "CronJob" then {jobTemplate:{spec:{template:$pod}}} else {} end)}'
    done ;;
  *"apply -f -"*)
    body="$(cat)"
    grep -q '"namespace":"default"' <<<"$body" && { echo 'the namespace from the provided object "default" does not match' >&2; exit 1; }
    printf -- '---\n%s\n' "$body" >> "$MOCK_DIR/applied" ;;
  *"rollout status"*|*"rollout restart"*|*"set env"*|*"delete secret"*) : ;;
  *) echo "unexpected kubectl $*" >&2; exit 1 ;;
esac
MOCK
chmod +x "$T/bin/az" "$T/bin/kubectl"

RC=0
run() {
  rm -rf "$MOCK_DIR"; mkdir -p "$MOCK_DIR"; : > "$MOCK_LOG"; RC=0
  bash "$SCRIPTS_DIR/expand-enterprise-topology.sh" --resource-group rg-top --edition full-enterprise \
    --clamav-image acrtop.azurecr.io/fdai-clamav:stable "$@" > "$T/out" 2>&1 || RC=$?
  ! grep -qE 'pw-top|token-top|dispatch-top' "$MOCK_LOG" "$T/out" || fail "a secret value reached an argument or the output"
}

echo "[test] 1. ACA with Key Vault: every new app and job reads the vault with its own identity"
MOCK_KV=1 run --runtime aca
[[ "$RC" -eq 0 ]] || fail "exit $RC"
for pair in ca-fdai-executor:executor caj-fdai-canary:executor ca-fdai-ingestion:ingestion ca-fdai-doc-worker:ingestion caj-fdai-cost-collector:ingestion; do
  jq -e --arg id "/ids/uami-fdai-${pair#*:}" '.identity.userAssignedIdentities[$id] != null and (.properties.configuration.secrets
    | map(select(.name != "executor-dispatch-token")) | length == 2 and all(.[]; .identity == $id and (.keyVaultUrl | startswith("https://kv-top.")) and (has("value") | not)))' \
    "$MOCK_DIR/put-${pair%%:*}.json" >/dev/null || fail "${pair%%:*} does not read the vault with its own identity"
done
[[ "$(sort -u "$MOCK_DIR/grants" | wc -l)" -eq 4 ]] || fail "each identity gets two secrets"

token() { jq -r '.properties.configuration.secrets[] | select(.name == "executor-dispatch-token") | .value' "$MOCK_DIR/put-$1.json"; }
[[ "$(token ca-core)" =~ ^[0-9a-f]{64}$ && "$(token ca-core)" == "$(token ca-fdai-executor)" ]] || fail "Core and the executor share a new token"
[[ "$(jq '.properties.configuration.secrets | length' "$MOCK_DIR/put-ca-core.json")" -eq 3 ]] || fail "Core keeps its other secrets"
! grep -l executor-dispatch-token "$MOCK_DIR"/put-*.json | grep -vE '/put-(ca-core|ca-fdai-executor)\.json$' || fail "another workload got the token"
grep -q 'containerapp update .*ca-core .*FDAI_EXECUTOR_DISPATCH_TOKEN=secretref:executor-dispatch-token' "$MOCK_LOG" || fail "Core reads the token"

echo "[test] 1a. A later run keeps the token"
MOCK_TOKEN=1 MOCK_KV=1 run --runtime aca
[[ "$RC" -eq 0 && "$(token ca-fdai-executor)" == dispatch-top && ! -f "$MOCK_DIR/put-ca-core.json" ]] || fail "the token changed"

echo "[test] 1b. ACA with a self-hosted database: every new app and job gets the CA file"
MOCK_CA=1 MOCK_KV=1 run --runtime aca
[[ "$RC" -eq 0 ]] || fail "exit $RC"
for n in ca-fdai-executor caj-fdai-canary ca-fdai-ingestion ca-fdai-doc-worker caj-fdai-cost-collector; do
  jq -e '(.properties.configuration.secrets | map(select(.name != "executor-dispatch-token")) | length == 3 and any(.name == "fdai-postgres-ca" and .value == "ca-line-1\nca-line-2"))
    and .properties.template.volumes[0].storageType == "Secret"
    and .properties.template.containers[0].volumeMounts == [{volumeName:"fdai-postgres-ca", mountPath:"/etc/fdai/pg-ca"}]' \
    "$MOCK_DIR/put-${n}.json" >/dev/null || fail "${n} has no CA file"
done

echo "[test] 1c. The executor comes from the signed release when the registry does not have it"
printf '#!/usr/bin/env bash\ncase "$1" in --help) echo verify-image-signatures ;; verify-installation-release) [[ "$3 $4" == "all 1.2.0" ]] && printf "%%s" "$MOCK_RELEASE" ;; verify-image-signatures) echo "{\\"status\\":\\"verified\\",\\"signatures\\":{}}" ;; esac\n' > "$T/bin/hub-helper"
chmod +x "$T/bin/hub-helper"
digest="sha256:$(printf 'e%.0s' {1..64})"
export FDAI_ENROLLMENT_HELPER=hub-helper
MOCK_RELEASE="{\"registry\":\"pub.azurecr.io\",\"images\":{\"isolated-executor\":\"$digest\"}}" MOCK_TAG=0.9.0 MOCK_KV=1 run --runtime aca --image-tag 1.2.0
[[ "$RC" -eq 0 ]] && grep -qF "acr import -n acrtop --source pub.azurecr.io/fdai-isolated-executor@$digest -t fdai-isolated-executor:1.2.0" "$MOCK_LOG" || fail "the executor was not copied"
MOCK_RELEASE='{"registry":"pub.azurecr.io","images":{}}' MOCK_TAG=0.9.0 MOCK_KV=1 run --runtime aca --image-tag 1.2.0
[[ "$RC" -eq 1 && -z "$(ls "$MOCK_DIR")" ]] && grep -q 'has no image of the executor' "$T/out" && ! grep -q 'identity create' "$MOCK_LOG" || fail "a release without an executor must stop before any change"
MOCK_TAG=1.2.0 MOCK_KV=1 run --runtime aca --image-tag 1.2.0
[[ "$RC" -eq 0 ]] && ! grep -q 'acr import' "$MOCK_LOG" || fail "an existing image is not copied again"
unset FDAI_ENROLLMENT_HELPER

echo "[test] 2. ACA without Key Vault: values are copied as before, and nobody gets a vault role"
run --runtime aca
[[ "$RC" -eq 0 && ! -f "$MOCK_DIR/grants" ]] || fail "exit $RC"
jq -e '.properties.configuration.secrets | length == 3 and all(.[]; (.value | length > 0) and (has("keyVaultUrl") | not))' "$MOCK_DIR/put-ca-fdai-executor.json" >/dev/null || fail "copied secrets"

echo "[test] 2a. ACA without Key Vault: an image pull that the registry refuses once is sent again"
for n in ca-fdai-ingestion caj-fdai-canary; do
  MOCK_REFUSED_PULL="$n" run --runtime aca
  [[ "$RC" -eq 0 && "$(wc -l < "$MOCK_DIR/sent")" -eq 2 ]] || fail "${n}: the refused pull was not sent again (exit $RC)"
done
MOCK_REFUSED_PULL=ca-fdai-ingestion MOCK_REFUSALS=99 run --runtime aca
[[ "$RC" -ne 0 ]] && grep -q "'ca-fdai-ingestion' was not updated: .*unable to pull image" "$T/out" || fail "a lasting refusal must stop with its reason (exit $RC)"

echo "[test] 3. An account that may not grant roles stops before any workload and gets the commands"
MOCK_KV=1 MOCK_DENY=1 run --runtime aca
[[ "$RC" -eq 1 && -z "$(ls "$MOCK_DIR")" ]] || fail "must stop before the first workload"
grep -q 'az role assignment create .*principal-uami-fdai-executor.*/secrets/fdai-database-url' "$T/out" || fail "administrator command"

echo "[test] 4. AKS with Key Vault: workloads mount their own class and drop the shared Secrets"
MOCK_KV=1 run --runtime aks
[[ "$RC" -eq 0 ]] || fail "exit $RC"
! grep -q 'fdai-db-secret' "$MOCK_DIR/applied" || fail "a workload still reads fdai-db-secret"
grep -v '^---' "$MOCK_DIR/applied" | jq -es '
  [.[] | if .kind == "List" then .items[] else . end] as $all
  | def classes($k): [$all[] | select(.kind == $k) | {(.metadata.name): ([.. | objects | .secretProviderClass? // empty] | unique)}] | add;
    ([$all[] | select(.kind == "SecretProviderClass") | "\(.metadata.name)=\(.spec.parameters.clientID)=\(.spec.parameters.tenantId)"] | sort)
      == ["fdai-kv-executor=client-uami-fdai-executor=tenant-top", "fdai-kv-ingestion=client-uami-fdai-ingestion=tenant-top"]
    and classes("Deployment") == {"fdai-isolated-executor":["fdai-kv-executor"], "fdai-document-ingestion-api":["fdai-kv-ingestion"], "fdai-document-processing-worker":["fdai-kv-ingestion"]}
    and classes("CronJob") == {"fdai-canary":["fdai-kv-executor"], "fdai-cost-collector":["fdai-kv-ingestion"]}' >/dev/null || fail "AKS manifests"

grep -q '"kind":"Secret".*FDAI_EXECUTOR_DISPATCH_TOKEN' "$MOCK_DIR/applied" || fail "the executor token is not created"
grep -q 'rollout restart' "$MOCK_LOG" || fail "both services read the new token"
grep -q 'set env deployment/fdai-console-v1 FDAI_VAULT_READS_B64=[A-Za-z0-9_-]' "$MOCK_LOG" || fail "the Console learns what the new identities read"

echo "[test] 4a. A later AKS run keeps the token"
MOCK_TOKEN=1 MOCK_KV=1 run --runtime aks
[[ "$RC" -eq 0 ]] || fail "exit $RC"
! grep -q '"kind":"Secret"' "$MOCK_DIR/applied" && ! grep -q 'rollout restart' "$MOCK_LOG" || fail "the token changed"
grep -q 'set env deployment/fdai-core-control-plane --from=secret/fdai-executor-dispatch-secret' "$MOCK_LOG" || fail "Core reads the token"

echo "[test] 4b. AKS with a self-hosted database: every workload mounts the CA file"
MOCK_CA=1 MOCK_KV=1 run --runtime aks
[[ "$RC" -eq 0 ]] || fail "exit $RC"
grep -v '^---' "$MOCK_DIR/applied" | jq -es '
  [.[] | if .kind == "List" then .items[] else . end | select(.kind == "Deployment" or .kind == "CronJob")]
  | length == 5 and all(.[]; ([.. | objects | select(.mountPath? == "/etc/fdai/pg-ca")] | length == 1)
      and ([.. | objects | .configMap?.name // empty] == ["fdai-postgres-ca"]))' >/dev/null || fail "CA mount"

echo "[test] 5. AKS without Key Vault: workloads keep the shared Secrets"
run --runtime aks
[[ "$RC" -eq 0 && ! -f "$MOCK_DIR/grants" ]] || fail "exit $RC"
grep -q 'secretRef: { name: fdai-db-secret }' "$MOCK_DIR/applied" && ! grep -q secretProviderClass "$MOCK_DIR/applied" || fail "shared Secrets"

echo "[test] 6. A later Core deployment keeps the executor address and the token"
(
  source "$SCRIPTS_DIR/lib/az-common.sh"; source "$SCRIPTS_DIR/lib/key-vault.sh"
  kept="$(jq -cn '{properties:{template:{containers:[{env:[
    {name:"HOST", value:"0.0.0.0"}, {name:"FDAI_EXECUTOR_URL", value:"https://exec"},
    {name:"FDAI_EXECUTOR_DISPATCH_TOKEN", secretRef:"executor-dispatch-token"}]}]}}}' | fdai_aca_topology_env)"
  [[ "$kept" == $'FDAI_EXECUTOR_URL=https://exec\nFDAI_EXECUTOR_DISPATCH_TOKEN=secretref:executor-dispatch-token' ]] || exit 1
  [[ -z "$(fdai_aca_topology_env <<<null)" ]] || exit 1
  MOCK_TOKEN=1 fdai_aca_keep_executor_token /x/ca-core <<<'[{"name":"a"}]' \
    | jq -e '. == [{name:"a"}, {name:"executor-dispatch-token", value:"dispatch-top"}]' >/dev/null
) || fail "the executor connection is lost"
[[ "$(grep -c '_TOPOLOGY_ENV_ARGS\[@\]' "$SCRIPTS_DIR/deploy-console-azure.sh")" -eq 2 ]] || fail "Core and Operator keep it"

echo "[test] PASS: all mocked enterprise topology checks passed."
