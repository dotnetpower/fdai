#!/usr/bin/env bash
# Mocked regression suite for lib/az-common.sh, deploy-console-azure.sh hardening (PG password
# never in argv, deployer OID GUID, region fail-closed, completion marker), verify-azure-context.sh
# and infra-down.sh guards. Zero live Azure / Terraform calls.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)"
SD="$ROOT/scripts/deployment/azure"
LIB="$SD/lib/az-common.sh"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
fail() { echo "FAIL: $*" >&2; exit 1; }

echo "[test] 1. bash -n on all owned scripts"
for f in lib/az-common.sh deploy-console-azure.sh update-console-azure.sh migrate-db-to-managed.sh \
  expand-enterprise-topology.sh infra-down.sh verify-azure-context.sh teardown-env.sh deploy-console-aca.sh \
  contributor-plan.sh contributor-target.sh contributor-terraform.sh; do
  bash -n "$SD/$f"
done

# ---------------------------------------------------------------------------
echo "[test] 2. az_retry retries throttling/conflict and az_read distinguishes not-found from failure"
mkdir -p "$T/bin"
cat > "$T/bin/az" <<'EOF'
#!/usr/bin/env bash
n="$(cat "$AZ_COUNT" 2>/dev/null || echo 0)"; n=$((n + 1)); echo "$n" > "$AZ_COUNT"
case "${AZ_MODE:-}" in
  throttle-then-ok) if [[ "$n" -lt 3 ]]; then echo "ERROR: (TooManyRequests) Too many requests. Retry-After: 0" >&2; exit 1; fi; echo "koreacentral" ;;
  conflict-then-ok) if [[ "$n" -lt 2 ]]; then echo "ERROR: (AnotherOperationInProgress) Another operation is in progress" >&2; exit 1; fi; echo ok ;;
  notfound) echo "ERROR: (ResourceNotFound) The Resource 'x' was not found." >&2; exit 3 ;;
  authfail) echo "ERROR: (AuthorizationFailed) does not have authorization" >&2; exit 1 ;;
  always-503) echo "ERROR: (ServiceUnavailable) 503" >&2; exit 1 ;;
esac
EOF
chmod +x "$T/bin/az"
(
  export PATH="$T/bin:$PATH" AZ_COUNT="$T/count" FDAI_AZ_RETRY_BASE_DELAY=0
  # shellcheck source=/dev/null
  source "$LIB"
  rm -f "$AZ_COUNT"; out="$(AZ_MODE=throttle-then-ok az_retry group show -n x 2>/dev/null)"
  [[ "$out" == "koreacentral" && "$(cat "$AZ_COUNT")" == "3" ]] || fail "az_retry must retry 429 (out=$out count=$(cat "$AZ_COUNT"))"
  rm -f "$AZ_COUNT"; out="$(AZ_MODE=conflict-then-ok az_retry group show -n x 2>/dev/null)"
  [[ "$out" == "ok" ]] || fail "az_retry must retry AnotherOperationInProgress"
  rc=0; rm -f "$AZ_COUNT"; AZ_MODE=notfound az_read group show -n x >/dev/null 2>&1 || rc=$?
  [[ "$rc" -eq 3 && "$(cat "$AZ_COUNT")" == "1" ]] || fail "az_read not-found must return 3 without retry (rc=$rc)"
  rc=0; AZ_MODE=authfail az_read group show -n x >/dev/null 2>&1 || rc=$?
  [[ "$rc" -eq 1 ]] || fail "az_read auth failure must return 1 (rc=$rc)"
  rc=0; rm -f "$AZ_COUNT"; AZ_MODE=always-503 FDAI_AZ_RETRY_ATTEMPTS=3 az_read group show -n x >/dev/null 2>&1 || rc=$?
  [[ "$rc" -eq 1 && "$(cat "$AZ_COUNT")" == "3" ]] || fail "az_read persistent 503 must retry then return 1 (rc=$rc)"
  fdai_is_guid "11111111-2222-3333-4444-555555555555" || fail "guid"
  ! fdai_is_guid "user@contoso.com" || fail "UPN is not a GUID"
  ! fdai_is_guid "managed-identity" || fail "identity name is not a GUID"
  fdai_version_ge 2.67.0 2.61.0 && fdai_version_ge 1.7.1 1.6 && ! fdai_version_ge 1.5 1.6 && fdai_version_ge v1.30.2 1.27.0 || fail "version compare"
  fdai_init_cloud_endpoints
  [[ "$FDAI_ARM_ENDPOINT" == "https://management.azure.com" && "$FDAI_PG_DNS_SUFFIX" == "postgres.database.azure.com" ]] || fail "public cloud defaults"
)
(
  cat > "$T/bin/az" <<'EOF'
#!/usr/bin/env bash
[[ "$1 $2" == "cloud show" ]] && echo '{"name":"AzureChinaCloud","endpoints":{"resourceManager":"https://management.chinacloudapi.cn/"},"suffixes":{"postgresqlServerEndpoint":".postgres.database.chinacloudapi.cn"}}'
EOF
  export PATH="$T/bin:$PATH"
  unset FDAI_ARM_ENDPOINT FDAI_PG_DNS_SUFFIX
  # shellcheck source=/dev/null
  source "$LIB"
  fdai_init_cloud_endpoints
  [[ "$FDAI_ARM_ENDPOINT" == "https://management.chinacloudapi.cn" && "$FDAI_PG_DNS_SUFFIX" == "postgres.database.chinacloudapi.cn" ]] || fail "sovereign cloud endpoints from az cloud show"
)

echo "[test] 3. sha256 helper works without sha256sum (shasum/openssl fallback)"
mkdir -p "$T/minbin"
for tool in awk openssl mktemp cat; do ln -sf "$(command -v "$tool")" "$T/minbin/$tool"; done
(
  PATH="$T/minbin"
  # shellcheck source=/dev/null
  source "$LIB"
  h="$(printf 'abc' | fdai_sha256)"
  [[ "$h" == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad" ]] || fail "openssl sha256 fallback ($h)"
)

echo "[test] 4. pg_dump major must be >= server major"
cat > "$T/bin/pg_dump" <<'EOF'
#!/usr/bin/env bash
echo "pg_dump (PostgreSQL) 14.11"
EOF
chmod +x "$T/bin/pg_dump"
(
  export PATH="$T/bin:$PATH"
  # shellcheck source=/dev/null
  source "$LIB"
  ! fdai_require_pg_dump_compatible 16 2>/dev/null || fail "pg_dump 14 vs server 16 must fail"
  fdai_require_pg_dump_compatible 14 || fail "pg_dump 14 vs server 14 must pass"
)

# ---------------------------------------------------------------------------
echo "[test] 5. deploy-console-azure.sh: PG admin password only via stdin (ARM PUT/PATCH), never argv"
cat > "$T/bin/az" <<'EOF'
#!/usr/bin/env bash
echo "ARGV: $*" >> "$AZ_LOG"
if [[ "$*" == *"--body @/dev/stdin"* ]]; then cat >> "$AZ_BODY"; echo >> "$AZ_BODY"; fi
exit 0
EOF
chmod +x "$T/bin/az"
sed -n '/^pg_arm_uri() {/,/^_DB_PREEXISTED=0/p' "$SD/deploy-console-azure.sh" | sed '$d' > "$T/pg-fns.sh"
grep -q '^pg_arm_create() {' "$T/pg-fns.sh" || fail "could not extract pg_arm_create"
(
  export PATH="$T/bin:$PATH" AZ_LOG="$T/az.log" AZ_BODY="$T/az.body"
  # shellcheck source=/dev/null
  source "$LIB"
  az_tags_json_for_component() { echo '{"fdai:component":"state-store"}'; }
  # shellcheck source=/dev/null
  source "$T/pg-fns.sh"
  ARM_ENDPOINT="https://management.azure.com" SUB_ID="1111" PG_RG="rg" PG_SERVER="psql-x" REGION="koreacentral"
  PG_USER="fdaiadmin" NETWORK_MODE="private-backends" DEPLOYMENT_MODE="production" PG_ENTRA_AUTH=0
  printf '%s' "Fd-SuperSecret-123a" | pg_arm_create GeneralPurpose Standard_D2ds_v5
  printf '%s' "Fd-Rotated-456b" | pg_arm_set_admin_password
)
! grep -q "SuperSecret\|Rotated" "$T/az.log" || fail "password leaked into az argv"
grep -q '"administratorLoginPassword":"Fd-SuperSecret-123a"' "$T/az.body" || fail "create body must carry the password"
grep -q '"administratorLoginPassword":"Fd-Rotated-456b"' "$T/az.body" || fail "patch body must carry the rotated password"
grep -q '"publicNetworkAccess":"Disabled"' "$T/az.body" || fail "private mode must disable PG public access"
grep -q '"mode":"ZoneRedundant"' "$T/az.body" || fail "production GP must request zone-redundant HA"
grep -q '"autoGrow":"Enabled"' "$T/az.body" || fail "a new server must enlarge its disk by itself"
! grep -q -- '--admin-password' "$SD/deploy-console-azure.sh" || fail "deploy script still passes --admin-password"
grep -q -- '--allow-pg-downgrade' "$SD/deploy-console-azure.sh" || fail "production downgrade guard missing"

echo "[test] 5b. deploy-console-azure.sh: a trusted Release key without a verifier stops before any Azure call"
cat > "$T/bin/az" <<'EOF'
#!/usr/bin/env bash
echo "$*" >> "$AZ_CALLS"
EOF
chmod +x "$T/bin/az"
rc=0; out="$(PATH="$T/bin:$PATH" AZ_CALLS="$T/az-calls" FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64=AAAA FDAI_ENROLLMENT_HELPER="$T/no-such-program" \
  bash "$SD/deploy-console-azure.sh" --resource-group rg-x --release-hub-url https://hub.example.com --yes 2>&1)" || rc=$?
[[ "$rc" -eq 2 && "$out" == *"verifies the Release signature, was not found"* ]] || fail "unverifiable Release must stop (rc=$rc): $out"
[[ ! -s "$T/az-calls" ]] || fail "Azure was called before the verifier check: $(cat "$T/az-calls")"

echo "[test] 6. deploy-console-azure.sh: non-GUID deployer OID and region read failure fail closed"
cat > "$T/bin/az" <<'EOF'
#!/usr/bin/env bash
case "$*" in
  "version"*) echo '{"azure-cli":"2.89.1"}' ;;
  "account show"*) echo '{"subscription_id":"11111111-2222-3333-4444-555555555555","tenant_id":"aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee","user_name":"vm-identity","user_type":"servicePrincipal","assigned_identity_info":""}' ;;
  "group show"*) echo "ERROR: (TooManyRequests) throttled. Retry-After: 0" >&2; exit 1 ;;
  *) exit 1 ;;
esac
EOF
set +e
out="$(PATH="$T/bin:$PATH" bash "$SD/deploy-console-azure.sh" --resource-group rg-x --yes 2>&1)"; rc=$?
set -e
[[ "$rc" -eq 1 ]] && grep -q "FDAI_MAINTAINERS requires a GUID" <<<"$out" || fail "unresolved deployer OID must abort (rc=$rc)"
set +e
out="$(PATH="$T/bin:$PATH" FDAI_DEPLOYER_OID="not-a-guid" bash "$SD/deploy-console-azure.sh" --resource-group rg-x --yes 2>&1)"; rc=$?
set -e
[[ "$rc" -eq 2 ]] || fail "non-GUID FDAI_DEPLOYER_OID must exit 2 (rc=$rc)"
set +e
out="$(PATH="$T/bin:$PATH" FDAI_AZ_RETRY_ATTEMPTS=2 FDAI_AZ_RETRY_BASE_DELAY=0 FDAI_DEPLOYER_OID="22222222-3333-4444-5555-666666666666" \
  bash "$SD/deploy-console-azure.sh" --resource-group rg-x --yes 2>&1)"; rc=$?
set -e
[[ "$rc" -eq 1 ]] && grep -q "refusing to fall back to a default region" <<<"$out" || fail "region read failure must abort (rc=$rc): $out"
! grep -q 'echo koreacentral)\|echo krc)' "$SD/deploy-console-azure.sh" || fail "koreacentral/krc fallback still present"

echo "[test] 7. deploy-console-azure.sh: completion marker, LAW key stdout-only, pinned agent/migrator"
sed -n '/^emit_deploy_complete() {/,/^}/p;/^_fdai_console_url_aca() {/,/^}/p' "$SD/deploy-console-azure.sh" > "$T/marker-fns.sh"
(
  # shellcheck source=/dev/null
  source "$T/marker-fns.sh"
  RUNTIME=aca CUSTOM_DOMAIN="" CONSOLE_FQDN="ca-web.example.azurecontainerapps.io"
  [[ "$(emit_deploy_complete "$(_fdai_console_url_aca)" aca)" == "FDAI_DEPLOY_COMPLETE url=https://ca-web.example.azurecontainerapps.io runtime=aca" ]] || fail "ACA marker"
  [[ "$(emit_deploy_complete "" aks)" == "FDAI_DEPLOY_COMPLETE url= runtime=aks" ]] || fail "AKS marker"
)
[[ "$(grep -c '^ *emit_deploy_complete ' "$SD/deploy-console-azure.sh")" -eq 3 ]] || fail "marker must follow both ACA READY lines and the AKS READY line"
! grep -q 'get-shared-keys.*2>&1' "$SD/deploy-console-azure.sh" || fail "LAW shared key must be read from stdout only"
sed -n '/^release_image_digest() {/,/^}/p' "$SD/deploy-console-azure.sh" > "$T/digest-fn.sh"
sed -n '/^check_release_images() {/,/^}/p' "$SD/deploy-console-azure.sh" > "$T/signature-gate.sh"
(
  # shellcheck source=/dev/null
  source "$T/digest-fn.sh"
  dg() { printf 'sha256:%s' "$(printf "$1%.0s" {1..64})"; }
  VERIFIED_INSTALL_RELEASE="{\"images\":{\"lifecycle-agent\":\"$(dg a)\"}}" RH_SELECTED_JSON=""
  [[ "$(release_image_digest lifecycle-agent)" == "$(dg a)" ]] || fail "agent digest must come from the signed manifest"
  [[ -z "$(release_image_digest pg-migrator)" ]] || fail "an unnamed image has no digest"
  VERIFIED_INSTALL_RELEASE=""
  for manifest in "{\"images\":[{\"component\":\"console-v1\",\"image_digest\":\"$(dg b)\"}]}" \
    "{\"images\":{\"console-v1\":\"$(dg b)\"}}" "{\"workloads\":{\"console-v1\":{\"digest\":\"$(dg b)\"}}}"; do
    RH_SELECTED_JSON="$(jq -cn --arg manifest "$manifest" '{manifest:$manifest}')"
    [[ "$(release_image_digest console-v1)" == "$(dg b)" ]] || fail "console digest from ${manifest}"
  done
  # The signatures of every image that this installation copies are checked first, and a refusal stops it.
  VERIFIED_INSTALL_RELEASE="$(jq -cn --arg d "$(dg c)" '{images:{"console-v1":$d,"operator-service":$d,"core-control-plane":$d,"pg-migrator":$d,"lifecycle-agent":$d}}')"
  IMAGE_TAG=1.2.3 SOURCE_REGISTRY=src.example.io WITH_LIFECYCLE_AGENT=0 DATABASE_MODE=managed NETWORK_MODE=public
  fdai_check_image_signatures() { echo "$2 $3 ${*:4}" | sed 's/@sha256:c*//g'; }
  source "$T/signature-gate.sh"
  gate() { check_release_images; }
  [[ "$(gate)" == "1.2.3 src.example.io fdai-console-v1 fdai-operator-service fdai-core-control-plane" ]] || fail "signature check: application images"
  WITH_LIFECYCLE_AGENT=1 NETWORK_MODE=private-backends
  [[ "$(gate)" == *" fdai-lifecycle-agent fdai-pg-migrator" ]] || fail "signature check: agent and migrator"
  fdai_check_image_signatures() { return 1; }
  ! (gate) || fail "a refused signature must stop the installation"
  grep -q "^  check_release_images || exit 1" "$SD/deploy-console-azure.sh" || fail "the installation must stop for a refused signature"
) || exit 1
grep -q -- '--allow-unpinned-agent' "$SD/deploy-console-azure.sh" || fail "unpinned agent opt-in flag missing"
! grep -q 'for mig_tag in "${IMAGE_TAG}" "latest"' "$SD/deploy-console-azure.sh" || fail "migrator must not fall back to :latest"
! grep -q 'show-tags -n "$src_acr_short" --repository fdai-pg-migrator' "$SD/deploy-console-azure.sh" || fail "migrator newest-tag fallback removed"

echo "[test] 7b. deploy-console-azure.sh: Core mandatory monitoring is on by default, with an opt-out"
sed -n '/^case "\$MANDATORY_MONITORING" in/,/^)$/p' "$SD/deploy-console-azure.sh" > "$T/mandatory-env.sh"
mandatory_env() { bash -euc "MANDATORY_MONITORING=\"\$1\"; source '$T/mandatory-env.sh'; echo \"\${MANDATORY_MONITORING_ENV_ARGS[*]}\"" _ "$1"; }
[[ "$(mandatory_env 1)" == "FDAI_MANDATORY_MONITORING_ENABLED=true FDAI_MANDATORY_SCHEDULER_ENABLED=true" ]] || fail "mandatory monitoring default env"
[[ "$(mandatory_env 0)" == "FDAI_MANDATORY_MONITORING_ENABLED=false FDAI_MANDATORY_SCHEDULER_ENABLED=false" ]] || fail "opt-out must be explicit"
rc=0; mandatory_env maybe >/dev/null 2>&1 || rc=$?
[[ "$rc" -eq 2 ]] || fail "invalid FDAI_MANDATORY_MONITORING must exit 2 (rc=$rc)"
grep -Fq 'MANDATORY_MONITORING="${FDAI_MANDATORY_MONITORING:-1}"' "$SD/deploy-console-azure.sh" || fail "mandatory monitoring must default to on"
grep -Fq -- '--no-mandatory-monitoring) MANDATORY_MONITORING=0' "$SD/deploy-console-azure.sh" || fail "opt-out flag missing"
grep -Fq '"${MANDATORY_MONITORING_ENV_ARGS[@]}"' < <(sed -n '/^  CORE_APP_ENV=(/,/^  )$/p' "$SD/deploy-console-azure.sh") || fail "ACA core must get the mandatory monitoring env"
grep -A20 -F 'deploy_rs/k8s-core-deployment.yaml" \' "$SD/deploy-console-azure.sh" | grep -Fq '"${MANDATORY_MONITORING_ENV_ARGS[@]}"' || fail "AKS core must get the mandatory monitoring env"

# ---------------------------------------------------------------------------
echo "[test] 8. verify-azure-context.sh compares GUIDs case-insensitively"
cat > "$T/bin/az" <<'EOF'
#!/usr/bin/env bash
case "$*" in
  *"--query tenantId"*) echo "AAAAAAAA-BBBB-CCCC-DDDD-EEEEEEEEEEEE" ;;
  *"--query [id,tenantId]"*) printf '%s\n%s\n' "11111111-2222-3333-4444-55555555ABCD" "AAAAAAAA-BBBB-CCCC-DDDD-EEEEEEEEEEEE" ;;
esac
EOF
PATH="$T/bin:$PATH" bash "$SD/verify-azure-context.sh" 11111111-2222-3333-4444-55555555abcd aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee >/dev/null \
  || fail "mixed-case GUIDs must verify"
if PATH="$T/bin:$PATH" bash "$SD/verify-azure-context.sh" 99999999-2222-3333-4444-55555555abcd aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee >/dev/null 2>&1; then
  fail "different subscription must fail"
fi

# ---------------------------------------------------------------------------
echo "[test] 9. infra-down.sh guards: ARM_SUBSCRIPTION_ID, saved destroy plan, typed confirmation, PG export offer"
REPO="$T/repo"
mkdir -p "$REPO/infra/envs"
: > "$REPO/infra/envs/dev.tfvars"
: > "$REPO/infra/envs/prod.tfvars"
cat > "$T/bin/az" <<'EOF'
#!/usr/bin/env bash
echo "11111111-2222-3333-4444-555555555555"
EOF
cat > "$T/bin/terraform" <<'EOF'
#!/usr/bin/env bash
echo "TF: $*" >> "$TF_LOG"
case "$*" in
  *"workspace show"*) echo default ;;
  *" plan "*) for a in "$@"; do [[ "$a" == -out=* ]] && : > "${a#-out=}"; done ;;
  *" show -json "*) echo '{"resource_changes":[{"address":"azurerm_resource_group.main","type":"azurerm_resource_group","change":{"actions":["delete"]}},{"address":"azurerm_postgresql_flexible_server.db","type":"azurerm_postgresql_flexible_server","change":{"actions":["delete"]}}]}' ;;
esac
EOF
chmod +x "$T/bin/az" "$T/bin/terraform"
export TF_LOG="$T/tf.log"
infra_down() {
  set +e
  env PATH="$T/bin:$PATH" FDAI_REPO_ROOT="$REPO" FDAI_EXPECTED_SUBSCRIPTION_ID="11111111-2222-3333-4444-555555555555" \
    TF_VAR_postgres_admin_password=x "$@" bash "$SD/infra-down.sh" "${INFRA_ARGS[@]}" </dev/null >"$T/infra.out" 2>&1
  INFRA_RC=$?
  set -e
}
INFRA_ARGS=()
: > "$TF_LOG"; infra_down ARM_SUBSCRIPTION_ID="99999999-2222-3333-4444-555555555555"
[[ "$INFRA_RC" -eq 3 ]] || fail "ARM_SUBSCRIPTION_ID mismatch must exit 3 (rc=$INFRA_RC)"
[[ ! -s "$TF_LOG" ]] || fail "terraform must not run on subscription mismatch"
: > "$TF_LOG"; infra_down FDAI_INFRA_DOWN_PG_BACKUP=skip
[[ "$INFRA_RC" -eq 6 ]] || fail "non-interactive run without typed confirmation must exit 6 (rc=$INFRA_RC)"
! grep -q " apply " "$TF_LOG" || fail "apply must not run without confirmation"
: > "$TF_LOG"; infra_down FDAI_INFRA_DOWN_CONFIRM=destroy-fdai
[[ "$INFRA_RC" -eq 6 ]] && grep -q "FDAI_INFRA_DOWN_PG_BACKUP" "$T/infra.out" || fail "PG in plan requires an export decision (rc=$INFRA_RC)"
INFRA_ARGS=(--var-file "$REPO/infra/envs/prod.tfvars")
: > "$TF_LOG"; infra_down FDAI_INFRA_DOWN_CONFIRM=destroy-fdai FDAI_INFRA_DOWN_PG_BACKUP=skip ARM_SUBSCRIPTION_ID="11111111-2222-3333-4444-555555555555"
[[ "$INFRA_RC" -eq 0 ]] || { cat "$T/infra.out" >&2; fail "confirmed destroy (rc=$INFRA_RC)"; }
grep -q "plan -destroy .*-var-file=$REPO/infra/envs/prod.tfvars" "$TF_LOG" || fail "--var-file must select the tfvars"
grep -q "apply -input=false .*destroy.tfplan" "$TF_LOG" || fail "must apply the reviewed saved plan"
! grep -q "auto-approve" "$TF_LOG" || fail "no blanket -auto-approve"
grep -q "plan destroys 2 resource(s)" "$T/infra.out" || fail "destroy count summary"

# ---------------------------------------------------------------------------
echo "[test] 10. deploy-console-azure.sh refuses silent cargo fallback on unbacked Release Hub releases"
grep -q "has no prebuilt OCI container registry" "$SD/deploy-console-azure.sh" \
  || fail "deploy-console-azure.sh must fail closed when a Release Hub release omits distributions.oci.registry"
grep -q "Source build requires a full FDAI repository checkout" "$SD/deploy-console-azure.sh" \
  || fail "deploy-console-azure.sh must guard missing Cargo.toml/cargo before invoking cargo build"

# ---------------------------------------------------------------------------
echo "[test] 11. deploy-console-azure.sh 8-stage hardening (partial-resume migrator check, docker/psql guards, v2 manifest digest parsing, CHROME_BIN)"
grep -q 'missing image fdai-pg-migrator:${IMAGE_TAG} in ACR' "$SD/deploy-console-azure.sh" \
  || fail "acr_images skip check must require fdai-pg-migrator before skipping"
grep -q 'missing image fdai-pgvector:pg16 in ACR' "$SD/deploy-console-azure.sh" \
  || fail "acr_images skip check must require fdai-pgvector:pg16 in self-hosted mode"
# A source build has no source registry; private AKS nodes still need the database image in the ACR.
(
  eval "$(sed -n '/^FDAI_PGVECTOR_PINNED_IMAGE=/p' "$SD/lib/az-common.sh")"
  eval "$(sed -n '/^import_pgvector_image() {/,/^}/p; /^PGVECTOR_PINNED_IMAGE=/p' "$SD/deploy-console-azure.sh")"
  acr_has_tag() { return 1; }
  az() { [[ " $* " == *" --source docker.io/pgvector/pgvector@sha256:"* ]]; }
  ACR_NAME=acr SOURCE_REGISTRY="" PREBUILT_PGVECTOR_AVAILABLE=0
  import_pgvector_image >/dev/null && [[ "$PREBUILT_PGVECTOR_AVAILABLE" == 1 ]] || exit 1
  az() { return 1; }
  ! import_pgvector_image || exit 1
  # A release registry is asked for the pinned image too, never for whatever its tag names today.
  az() { echo "$*" >> "$T/pgvector-import"; }
  SOURCE_REGISTRY=release.example import_pgvector_image >/dev/null
  grep -q -- "--source release.example/fdai-pgvector@${PGVECTOR_PINNED_IMAGE##*@} " "$T/pgvector-import"
) || fail "an installation must copy the pinned PostgreSQL image, and report a failed copy"
# Every place that names the database image names the same one.
_pg_pin="$(sed -n 's/^FDAI_PGVECTOR_PINNED_IMAGE="\(.*\)"$/\1/p' "$SD/lib/az-common.sh")"
for _file in "$SD/deploy-console-azure.sh" "$SD/publish-console-release.sh" "$ROOT/deploy_rs/k8s-postgres-statefulset.yaml" "$ROOT/.github/workflows/ci.yml"; do
  _pins="$(grep -oE 'pgvector/pgvector(:pg16)?@sha256:[0-9a-f]{64}' "$_file" | sort -u)"
  [[ -n "$_pg_pin" && "$_pins" == "$_pg_pin" ]] || fail "${_file} names another database image than lib/az-common.sh: ${_pins}"
done
# Kubernetes cannot prove that a user given by name is not root, so the pod never starts.
! grep -nE '^USER +[^0-9$]' "$SD/deploy-console-azure.sh" "$SD/../../../deploy_rs/Dockerfile.distroless" || fail "container images need a numeric user"
# The Console checks container images with the analyzer, and the analyzer reads registries with curl.
for _file in "$SD/deploy-console-azure.sh" "$ROOT/deploy_rs/Dockerfile.distroless"; do
  grep -Eq '^COPY .*fdai-code-analyzer /usr/local/bin/fdai-code-analyzer$' "$_file" || fail "$_file must install the code analyzer in the Console image"
done
for _stage in "console-runtime-base:$ROOT/deploy_rs/Dockerfile.distroless" "console:$SD/deploy-console-azure.sh"; do
  grep -Eq '^ +curl \\$' < <(awk -v stage="AS ${_stage%%:*}\$" '/^FROM /{on = $0 ~ stage} on' "${_stage#*:}") || fail "${_stage#*:} must install curl in the Console image"
done
# Rust code embeds workspace files. A build file that does not copy their folder cannot compile it.
_embedded="$(grep -rhoE --include='*.rs' '(\.\./){3,}(config|migrations|rule-catalog|security)/' "$ROOT/crates" "$ROOT/services_rs/core-control-plane/src" | sed 's#\.\./##g; s#/$##' | sort -u)"
[[ "$_embedded" == *config* ]] || fail "no embedded workspace files were found"
for _file in distroless aks-observer; do
  for _folder in $_embedded; do
    grep -qE "^COPY ${_folder}[ /]" "$ROOT/deploy_rs/Dockerfile.$_file" || fail "Dockerfile.$_file must copy '$_folder', which Rust code embeds"
  done
done
[[ "$(grep -n 'require_pg_tls_aca || exit 1' "$SD/deploy-console-azure.sh" | tail -1 | cut -d: -f1)" -lt "$(grep -n 'fdai_net_assert_public_ips "$RG" "$(az containerapp' "$SD/deploy-console-azure.sh" | cut -d: -f1)" ]] \
  || fail "a failed public IP check must not leave PostgreSQL open to connections without TLS"
[[ "$(grep -c "Prebuilt migrator image 'fdai-pg-migrator:" "$SD/deploy-console-azure.sh")" -ge 2 ]] \
  || fail "both self-hosted and private-managed ACA migrator fallback paths must guard missing local docker"
grep -q "Local 'psql' client is required for public Managed PostgreSQL migrations" "$SD/deploy-console-azure.sh" \
  || fail "run_public_managed_pg_migration must fail fast when psql is missing"
[[ "$(grep -c 'CHROME_BIN=/usr/bin/chromium' "$SD/deploy-console-azure.sh")" -eq 1 ]] \
  || fail "ACA/AKS runtime env must not override prebuilt image CHROME_BIN (only source-build Dockerfile.stack may set /usr/bin/chromium)"
# Verify v2 object manifest parsing for pg-migrator and lifecycle-agent digests
_v2_rel='{"manifest":"{\"images\":{\"pg-migrator\":\"sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\",\"lifecycle-agent\":{\"image_digest\":\"sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\"}}}"}'
_v2_mig="$(printf '%s' "$_v2_rel" | jq -r '((.manifest | fromjson?) // {}) as $m | (if ($m.images | type) == "array" then ($m.images[]? | select(type == "object" and .component == "pg-migrator") | (.image_digest // .digest // empty)) elif ($m.images | type) == "object" then ($m.images["pg-migrator"] | if type == "string" then . else (.image_digest // .digest // empty) end) else empty end) // empty')"
[[ "$_v2_mig" == "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa" ]] \
  || fail "v2 object manifest pg-migrator digest parse failed: $_v2_mig"
_v2_agent="$(printf '%s' "$_v2_rel" | jq -r '((.manifest | fromjson?) // {}) as $m | (if ($m.images | type) == "array" then ($m.images[]? | select(type == "object" and .component == "lifecycle-agent") | (.image_digest // .digest // empty)) elif ($m.images | type) == "object" then ($m.images["lifecycle-agent"] | if type == "string" then . else (.image_digest // .digest // empty) end) else empty end) // empty')"
[[ "$_v2_agent" == "sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb" ]] \
  || fail "v2 object manifest lifecycle-agent digest parse failed: $_v2_agent"

echo "[test] an unknown initial Console Owner stops the deployment instead of falling back to the deployer"
cat > "$T/bin/az" <<'EOS'
#!/usr/bin/env bash
case "$*" in
  *"ad user list"*one@example.com*) echo 22222222-2222-2222-2222-222222222222 ;;
  *"ad user list"*two@example.com*) printf '%s\n' 22222222-2222-2222-2222-222222222222 33333333-3333-3333-3333-333333333333 ;;
  *"ad user list"*denied@example.com*) echo "ERROR: Insufficient privileges" >&2; exit 1 ;;
  *"ad signed-in-user show"*) echo 44444444-4444-4444-4444-444444444444 ;;
esac
EOS
chmod +x "$T/bin/az"
owner_block="$(sed -n '/^if \[\[ -n "${CONSOLE_OWNER:-}" \]\]; then$/,/^fi$/p' "$SD/deploy-console-azure.sh")"
[[ -n "$owner_block" ]] || fail "owner resolution block not found"
resolve_owner() {
  PATH="$T/bin:$PATH" CONSOLE_OWNER="$1" ACTIVE_AZ_USER="$2" DEPLOYER_IS_MANAGED_IDENTITY="$3" \
    bash -c "set -euo pipefail; source '$LIB'; $owner_block"$'\n''echo "oid=${FDAI_DEPLOYER_OID:-}"' 2>&1
}
[[ "$(resolve_owner one@example.com me@example.com 0)" == *"oid=22222222-2222-2222-2222-222222222222" ]] || fail "a single match must become the Owner"
[[ "$(resolve_owner Denied@example.com denied@example.com 0)" == *"oid=44444444-4444-4444-4444-444444444444" ]] || fail "the signed-in user's own address must resolve"
for owner in nobody@example.com two@example.com denied@example.com; do
  rc=0; out="$(resolve_owner "$owner" me@example.com 0)" || rc=$?
  [[ "$rc" -eq 2 && "$out" == *"does not match exactly one"* ]] || fail "$owner must stop the deployment (rc=$rc out=$out)"
done
[[ "$(resolve_owner denied@example.com systemAssignedIdentity 1)" == *"oid=" ]] || fail "a managed identity continues to the manual Owner step"

echo "[test] the Release Hub image does not build or ship fdai-log-win"
hubs_dockerfile="$SD/../../../deploy_rs/Dockerfile.hubs.rust"
grep -q '/out-win-downloads/fdai-log-windows-x86_64.exe' "$hubs_dockerfile" || fail "the Windows download stage was not found in $hubs_dockerfile"
if grep -nE -- '((-p|--bin) +|release/|downloads/|for bin in .*)fdai-log-win([^d]|$)' "$hubs_dockerfile"; then
  fail "an image build of fdai-log-win is unsigned and unscanned; stage only a qualified, signed build (issue 3177)"
fi

echo "[test] a client dry run of namespaced objects names its namespace (kubectl writes 'default' otherwise, and apply refuses it)"
! grep -nE 'kubectl create .*--dry-run=client' "$SD"/*.sh "$SD"/lib/*.sh | grep -v 'create namespace' || fail "add -n <namespace> before create"

echo "[test] a reopened registry gets repeated tries, any other registry gets one"
(
  eval "$(sed -n '/^acr_retry() {/,/^}/p' "$SD/deploy-console-azure.sh")"
  calls="$(mktemp)"; trap 'rm -f "$calls"' EXIT
  ACR_RETRY_SLEEP=0; ACR_RETRY_TRIES=4
  third_time() { echo x >> "$calls"; [[ "$(wc -l < "$calls")" -ge 3 ]]; }
  RESTORE_ACR_PRIVATE_ON_EXIT=1
  acr_retry third_time push 2>/dev/null || exit 1
  : > "$calls"; never() { echo x >> "$calls"; return 1; }
  ! acr_retry never push 2>/dev/null && [[ "$(wc -l < "$calls")" -eq 4 ]] || exit 1
  : > "$calls"; RESTORE_ACR_PRIVATE_ON_EXIT=0
  ! acr_retry never push 2>/dev/null && [[ "$(wc -l < "$calls")" -eq 1 ]]
) || fail "acr_retry must repeat only while the registry is temporarily open, and must report the last failure"
! grep -nE '^ *(az acr login|docker push)' "$SD/deploy-console-azure.sh" || fail "wrap registry logins and pushes in acr_retry"

echo "[test] an app that Azure accepted but could not pull is sent again, and a failed Core never ends in READY"
(
  eval "$(sed -n '/^put_aca_resource_with_acr_retry() {/,/^}/p; /^require_containerapps_ready() {/,/^}/p' "$SD/deploy-console-azure.sh")"
  sleep() { :; }; fdai_aca_error_is_key_vault() { return 1; }; dump_aca_app_diagnostics() { :; }
  RG=rg; sent=0; reason="unable to pull image using Managed identity"
  fdai_aca_send() {
    sent=$((sent + 1)); FDAI_ACA_OPERATION_ASYNC=1; FDAI_ACA_OPERATION_ERROR="$reason"
    [[ "$sent" -ge 3 ]]
  }
  put_aca_resource_with_acr_retry uri body core 2>/dev/null && [[ "$sent" -eq 3 ]] || exit 1
  sent=0; reason="container crashed"
  put_aca_resource_with_acr_retry uri body core 2>/dev/null && [[ "$sent" -eq 1 ]] || exit 1
  sent=0; reason="DENIED: client with IP '20.0.0.1' is not allowed access. Refer https://aka.ms/acr/firewall to grant access."
  put_aca_resource_with_acr_retry uri body core 2>/dev/null && [[ "$sent" -eq 3 ]] || exit 1
  sent=0; reason='Invalid value: "r.azurecr.io/app:1": Get "https://r.azurecr.io/v2/": EOF'
  put_aca_resource_with_acr_retry uri body core 2>/dev/null && [[ "$sent" -eq 3 ]] || exit 1
  FDAI_ACA_READY_TRIES=2
  az() { case "$*" in *"-n good "*) echo '["Succeeded","r2","r2"]' ;; *"-n stale "*) echo '["Succeeded","r2","r1"]' ;; *) echo '["Failed",null,null]' ;; esac; }
  require_containerapps_ready good || exit 1
  for bad in stale failed; do ! require_containerapps_ready good "$bad" 2>/dev/null || exit 1; done
) || fail "repeat an app whose image pull failed after Azure accepted it, and stop when Core or the operator API is not ready"
[[ "$(grep -c 'require_containerapps_ready "\$CA_CORE_NAME" "\$CA_OPERATOR_NAME" || exit 1' "$SD/deploy-console-azure.sh")" -eq 1 ]] || fail "check Core and the operator API before READY"

echo "[test] every change that pulls an image again is repeated when the registry refuses one pull"
(
  source "$SD/lib/az-common.sh"
  source "$SD/lib/key-vault.sh"
  sleep() { :; }; id=/subscriptions/s/resourceGroups/rg/providers/Microsoft.App/jobs/mig; sent=0; FDAI_KV_NAME=kv; FDAI_KV_URI=https://kv
  fdai_aca_send() {
    sent=$((sent + 1)); FDAI_ACA_OPERATION_ERROR="Field 'image' is invalid with details: unable to pull image using Managed identity id for registry r"
    [[ "$sent" -ge 3 ]]
  }
  fdai_aca_send_with_refs PUT "$id" 2>/dev/null <<<'{}' && [[ "$sent" -eq 3 ]] || exit 1
  fdai_az_error_is_transient "DENIED: client with IP '20.0.0.1' is not allowed access. Refer https://aka.ms/acr/firewall" || exit 1
  fdai_az_error_is_transient 'Invalid value: "r.azurecr.io/app:1": Get "https://r.azurecr.io/v2/": EOF' || exit 1
  ! fdai_az_error_is_transient "ERROR: (AuthorizationFailed) the client does not have authorization" || exit 1
) || fail "a refused image pull must be repeated by fdai_aca_send_with_refs and az_retry"
! grep -nE '(^|[^_y]) *\baz containerapp (job )?update\b' "$SD"/{console-installation-licensing,deploy-console-azure,expand-enterprise-topology,update-console-azure}.sh | grep -vE ':[0-9]+: *(#|echo)|`az|"[^"]*az containerapp' \
  || fail "change Container Apps through az_retry, so a refused image pull is repeated"

echo "[test] a Hub that Azure accepted but could not start is sent again, at most twice"
(
  eval "$(sed -n '/^hub_app_final_state() {/,/^}/p; /^put_hub_aca_resource_with_acr_retry() {/,/^}/p; /^update_hub_app() {/,/^}/p' "$SD/deploy-lifecycle-hub-azure.sh")"
  calls="$(mktemp)"; trap 'rm -f "$calls"' EXIT
  sleep() { :; }; log_warn() { :; }; RG=rg; good=3; answer=""
  puts() { grep -c put "$calls" || true; }
  az() {
    case "$*" in
      "rest --method PUT "*) echo put >> "$calls"
        if [[ -n "$answer" && "$(puts)" -lt "$good" ]]; then echo "$answer"; return 1; fi ;;
      "containerapp show "*) if [[ "$(puts)" -ge "$good" ]]; then echo Succeeded; else echo Failed; fi ;;
      "containerapp update "*) echo put >> "$calls"
        if [[ "$(puts)" -lt "$good" ]]; then echo "unable to pull image using Managed identity" >&2; return 1; fi ;;
    esac
  }
  put_hub_aca_resource_with_acr_retry uri body hub && [[ "$(puts)" -eq 3 ]] || exit 1
  : > "$calls"; good=99
  put_hub_aca_resource_with_acr_retry uri body hub && [[ "$(puts)" -eq 3 ]] || exit 1
  : > "$calls"; good=3; answer="client with IP '20.0.0.1' is not allowed access"
  put_hub_aca_resource_with_acr_retry uri body hub && [[ "$(puts)" -eq 3 ]] || exit 1
  : > "$calls"; answer='Invalid value: "r.azurecr.io/app:1": Get "https://r.azurecr.io/v2/": EOF'
  put_hub_aca_resource_with_acr_retry uri body hub && [[ "$(puts)" -eq 3 ]] || exit 1
  : > "$calls"
  update_hub_app -n hub && [[ "$(puts)" -eq 3 ]] || exit 1
) || fail "repeat a refused image pull of the Lifecycle Hub"

echo "[test] a job whose image pull was refused is started again, and a running one is never stopped"
(
  source "$SD/lib/az-common.sh"
  calls="$(mktemp)"; trap 'rm -f "$calls"' EXIT
  sleep() { :; }; RG=rg; SUB_ID=s; FDAI_ACA_JOB_START_POLLS=2; good=3; state=Waiting; started=false
  starts() { grep -c start "$calls" || true; }
  az() {
    case "$*" in
      "containerapp job start "*) echo start >> "$calls"; echo "job-$(starts)" ;;
      "containerapp job stop "*) echo stop >> "$calls" ;;
      "containerapp job execution show "*) if [[ "$(starts)" -ge "$good" ]]; then echo Succeeded; else echo Running; fi ;;
      "rest "*) [[ "$state" != unknown ]] || return 1
        echo "{\"value\":[{\"properties\":{\"containers\":[{\"runningState\":\"$state\",\"started\":$started,\"restartCount\":0}]}}]}" ;;
    esac
  }
  run_aca_job_execution mig 5 2>/dev/null && [[ "$ACA_JOB_STATUS" == Succeeded && "$ACA_JOB_EXEC" == job-3 && "$(grep -c stop "$calls")" -eq 2 ]] || exit 1
  : > "$calls"; good=99
  out="$(run_aca_job_execution mig 5 2>&1)" && grep -q "ERROR: job mig never started" <<<"$out" && [[ "$(starts)" -eq 4 && "$(grep -c stop "$calls")" -eq 3 ]] || exit 1
  for state in Running unknown; do
    : > "$calls"; started=true
    run_aca_job_execution mig 5 2>/dev/null && [[ "$ACA_JOB_STATUS" == Running && "$(starts)" -eq 1 ]] && ! grep -q stop "$calls" || exit 1
  done
) || fail "start a job again only while its container has never started"
! grep -n 'az containerapp job start' "$SD"/{deploy-console-azure,update-console-azure,expand-enterprise-topology,console-installation-licensing}.sh || fail "start jobs through run_aca_job_execution"

echo "[test] a Console app without an address is created once more, and never gets sign-in settings for an empty one"
(
  eval "$(sed -n '/^ensure_console_address() {/,/^}/p' "$SD/deploy-console-azure.sh")"
  calls="$(mktemp)"; trap 'rm -f "$calls"' EXIT
  RG=rg; CA_CONSOLE_NAME=web; fqdn_after=1
  cleanup_failed_containerapp() { echo cleanup >> "$calls"; }; put_console_app() { echo put >> "$calls"; }
  require_containerapps_ready() { echo "ERROR: no ready revision" >&2; return 1; }
  az() { [[ "$(grep -c put "$calls")" -lt "$fqdn_after" ]] || echo web.example; }
  ensure_console_address 2>/dev/null && [[ "$CONSOLE_FQDN" == web.example && "$(tr '\n' ' ' < "$calls")" == "cleanup put " ]] || exit 1
  ensure_console_address 2>/dev/null && [[ "$(grep -c . "$calls")" -eq 2 ]] || exit 1
  fqdn_after=9
  ! ensure_console_address 2>/dev/null || exit 1
) || fail "a Console app that did not start must be created again or stop the installation with its own error"

echo "[test] a registry this run opened is waited for again after a later refusal"
for owner in deploy-console-azure deploy-lifecycle-hub-azure; do
  (
    eval "$(sed -n '/^temporarily_allow_acr_public_for_ops() {/,/^}/p' "$SD/$owner.sh")"
    log_info() { :; }
    probes="$(mktemp)"; trap 'rm -f "$probes"' EXIT
    az() {
      case "$*" in
        "acr repository list"*) echo x >> "$probes"; [[ "$(wc -l < "$probes")" -ge 4 ]] ;;
        "acr show"*) echo Enabled ;;
        *) return 9 ;;
      esac
    }
    RG=rg ACR_RG=rg ACR_NAME=acr NETWORK_MODE=private-backends ACR_WAIT_SLEEP=0
    RESTORE_ACR_PRIVATE_ON_EXIT=1
    temporarily_allow_acr_public_for_ops
    [[ "$ACR_DATA_PLANE_UNREACHABLE" == 0 ]] || exit 1
    # A registry that someone else keeps closed is not waited for.
    : > "$probes"; RESTORE_ACR_PRIVATE_ON_EXIT=0
    temporarily_allow_acr_public_for_ops
    [[ "$ACR_DATA_PLANE_UNREACHABLE" == 1 && "$(wc -l < "$probes")" -eq 1 ]]
  ) || fail "$owner must wait again for a registry it opened, and only for that one"
done

echo "[test] the installer opens a closed private registry only to push an image from this machine"
(
  eval "$(sed -n '/^acr_ops_need_data_plane() {/,/^}/p; /^temporarily_allow_acr_public_for_ops() {/,/^}/p' "$SD/deploy-console-azure.sh")"
  calls="$(mktemp)"; trap 'rm -f "$calls"' EXIT
  az() {
    echo "$*" >> "$calls"
    case "$*" in
      "acr repository list"*) return 1 ;;
      "acr show"*) echo Disabled ;;
      "acr update"*) return 0 ;;
      *) return 9 ;;
    esac
  }
  opened() { grep -q -- '--public-network-enabled true' "$calls"; }
  run() {
    : > "$calls"; ACR_DATA_PLANE_UNREACHABLE=0 RESTORE_ACR_PRIVATE_ON_EXIT=0
    temporarily_allow_acr_public_for_ops "$@" >/dev/null
  }
  ACR_RG=rg ACR_NAME=acr NETWORK_MODE=private-backends ACR_WAIT_SLEEP=0 ACR_WAIT_TRIES=1
  BUILD_FROM_SOURCE=0 PUBLISH_RELEASE_HUB=0 IMAGE_TAG_EXPLICIT=0 _ACR_EXISTED_BEFORE=1
  RELEASE_HUB_URL=https://hub.example RELEASE_VERSION=1.2.3 SOURCE_ACR="" SOURCE_REGISTRY=""
  run; ! opened && [[ "$ACR_DATA_PLANE_UNREACHABLE" == 1 && "$RESTORE_ACR_PRIVATE_ON_EXIT" == 0 ]] || exit 1
  run push; opened && [[ "$RESTORE_ACR_PRIVATE_ON_EXIT" == 1 ]] || exit 1
  BUILD_FROM_SOURCE=1; run; opened || exit 1
  # Without a version, a first installation imports the latest release; a rerun must find the installed one.
  BUILD_FROM_SOURCE=0 RELEASE_VERSION="" _ACR_EXISTED_BEFORE=0; run; ! opened || exit 1
  _ACR_EXISTED_BEFORE=1; run; opened || exit 1
  RELEASE_HUB_URL="" SOURCE_REGISTRY=source.example.io; run; ! opened
) || fail "a private registry must stay closed while Azure copies published images into it"
grep -qF 'temporarily_allow_acr_public_for_ops push' "$SD/deploy-console-azure.sh" || fail "a migrator built here must be able to reach the private registry"

echo "[test] the updater prints a backup command that reaches a database inside the installation"
(
  eval "$(sed -n '/^self_hosted_backup_command() {/,/^}/p' "$SD/update-console-azure.sh")"
  RG=rg K8S_NAMESPACE=fdai RUNTIME=aca
  dsn="postgresql://admin1:p%40ss@db-app:5432/fdai?sslmode=verify-full"
  out="$(self_hosted_backup_command "$dsn" db-app)"
  [[ "$out" == *'az containerapp exec -g rg -n db-app --command "pg_dump -U admin1 -d fdai -Fc -f /var/lib/postgresql/data/'* && "$out" != *p%40ss* ]] || exit 1
  [[ -z "$(self_hosted_backup_command "$dsn" db.corp.example)" ]] || exit 1
  [[ -z "$(self_hosted_backup_command 'postgresql://a;b:x@db-app/fdai' db-app)" ]] || exit 1
  RUNTIME=aks
  [[ "$(self_hosted_backup_command "$dsn" fdai-postgres)" == *"kubectl -n fdai exec fdai-postgres-0 -- pg_dump -U admin1"* ]]
) || fail "the backup command must name the database container and never contain the password"

echo "[test] a strict umask on the build machine does not reach the image files"
grep -qF 'chmod -R a+rX "$WORK"/*' "$SD/deploy-console-azure.sh" || fail "the unprivileged image user must be able to read and run the copied files"

echo "[test] no az command depends on an option that current Azure CLI versions reject"
_old_az="$(grep -rnE 'az network (route-table list|firewall )|flexible-server firewall-rule .*--rule-name' "$SD" --include='*.sh' --exclude-dir=tests | grep -vE ':[0-9]+: *#|route-table list -g ' || true)"
[[ -z "$_old_az" ]] || fail "use az rest or the current option: ${_old_az}"

echo "[test] a missing database stops the installation with the reason"
_pg="$(bash -c 'source "$1"; az() { [[ "$*" == *"db create"* ]] && { echo "unrecognized arguments: -n fdai" >&2; return 2; }; return 3; }; fdai_pg_ensure_db rg srv fdai && echo created' _ "$SD/lib/az-common.sh" 2>&1 || true)"
[[ "$_pg" == *"did not create the database 'fdai'"*"unrecognized arguments"* && "$_pg" != *created* ]] || fail "missing database: ${_pg}"
bash -c 'source "$1"; az() { [[ "$*" != *"db create"* ]]; }; fdai_pg_ensure_db rg srv fdai' _ "$SD/lib/az-common.sh" || fail "a database that exists must pass"

echo "[test] database settings wait for the standby, and missing extensions stop the installation"
# MODE=ha refuses the first two changes, MODE=denied refuses every one.
_pg_settings() { # <mode> <current settings json>
  local d; d="$(mktemp -d)"
  MODE="$1" LIST="$2" D="$d" FDAI_PG_SETTING_INTERVAL=0 FDAI_PG_SETTING_POLLS=4 bash -c '
    set -euo pipefail
    source "$1"
    az() {
      if [[ "$*" == *"parameter list"* ]]; then printf "%s" "$LIST"; return 0; fi
      echo "$*" >>"$D/calls"
      if [[ "$MODE" == denied ]]; then echo "(AuthorizationFailed) no write access" >&2; return 1; fi
      if [[ "$MODE" == ha && "$(wc -l <"$D/calls")" -le 2 ]]; then
        echo "(ServerParameterValueUpdateUnAllowedDuringHA) Update of the value of a server parameter is not allowed" >&2; return 1
      fi
    }
    fdai_pg_apply_settings rg srv && echo applied' _ "$SD/lib/az-common.sh" 2>&1 || true
  sed "s/^.*--name \([^ ]*\) --value \([^ ]*\).*/set \1=\2/" "$d/calls" 2>/dev/null || true
  rm -rf "$d"
}
_new='[{"name":"azure.extensions","value":"","source":"system-default"},{"name":"ssl_min_protocol_version","value":"TLSv1.2","source":"system-default"},{"name":"log_connections","value":"off","source":"user-override"}]'
_pg="$(_pg_settings ha "$_new")"
[[ "$_pg" == *"Waiting until Azure finishes the standby"*applied* && "$(grep -c 'set azure.extensions=VECTOR,PG_TRGM,PGCRYPTO,UUID-OSSP,PGAUDIT' <<<"$_pg")" -eq 3 ]] || fail "settings must be tried again until the standby exists: ${_pg}"
[[ "$_pg" == *"set pgaudit.log=DDL,ROLE,WRITE"* && "$_pg" != *"set log_connections"* && "$_pg" != *"set ssl_min"* ]] || fail "only settings that nobody chose may change: ${_pg}"
_pg="$(_pg_settings denied "$_new")"
[[ "$_pg" == *"did not allow the database extensions"*"no write access"* && "$_pg" != *applied* ]] || fail "missing extensions must stop with the reason: ${_pg}"
_pg="$(_pg_settings denied '[{"name":"azure.extensions","value":"vector,pg_trgm,pgcrypto,uuid-ossp,pgaudit","source":"user-override"}]')"
[[ "$_pg" == *"WARNING: The setting 'pgaudit.log'"*applied* ]] || fail "an audit setting must not stop the installation: ${_pg}"
_pg="$(_pg_settings ok '[{"name":"azure.extensions","value":"HSTORE,VECTOR","source":"user-override"}]')"
[[ "$_pg" == *"set azure.extensions=HSTORE,VECTOR,PG_TRGM,PGCRYPTO,UUID-OSSP,PGAUDIT"* ]] || fail "extensions of the operator must stay: ${_pg}"
[[ "$(grep -c 'apply_managed_pg_settings || exit 1' "$SD/deploy-console-azure.sh")" -eq 2 ]] || fail "both runtimes must apply the settings before the migrations"

echo "[test] the database disk grows by itself, unless the operator said no"
_pg_growth() { # <server json> [refuse]
  INFO="$1" REFUSE="${2:-}" bash -c '
    set -euo pipefail
    source "$1"
    az() {
      if [[ "$*" == *"flexible-server show"* ]]; then [[ -n "$INFO" ]] || return 3; printf "%s" "$INFO"; return 0; fi
      if [[ -n "$REFUSE" ]]; then echo "(AuthorizationFailed) no write access" >&2; return 1; fi
      echo "az $*" >&9
    }
    fdai_pg_enable_storage_growth rg srv 9>&1 && echo continued' _ "$SD/lib/az-common.sh" 2>&1 || true
}
_pg="$(_pg_growth '{"storage":{"autoGrow":"Disabled"},"tags":null}')"
[[ "$_pg" == *"--storage-auto-grow Enabled"*continued* ]] || fail "an existing server must get disk growth: ${_pg}"
[[ "$(_pg_growth '{"storage":{"autoGrow":"Enabled"}}')" == continued ]] || fail "a server that grows already must stay untouched"
[[ "$(_pg_growth '{"storage":{"autoGrow":"Disabled"},"tags":{"fdai:storage-auto-grow":"off"}}')" == continued ]] || fail "the tag of the operator must win"
_pg="$(_pg_growth '{"storage":{"autoGrow":"Disabled"}}' refuse)"
[[ "$_pg" == *"WARNING: Automatic disk growth"*"no write access"*continued* ]] || fail "a refusal must not stop the installation: ${_pg}"
[[ "$(_pg_growth '')" == *WARNING*continued* ]] || fail "an unreadable server must not stop the installation"
grep -q 'fdai_pg_enable_storage_growth "$RG"' "$SD/lib/update-database-job.sh" || fail "an update must turn on disk growth"

_hidden="$(grep -rnE 'parameter set.*\|\| true' "$SD" --include='*.sh' --exclude-dir=tests || true)"
[[ -z "$_hidden" ]] || fail "a refused database setting must not be hidden: ${_hidden}"

echo "[test] PASS: all lib/az-common, deploy hardening, verify-azure-context, and infra-down checks passed."
