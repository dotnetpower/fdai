#!/usr/bin/env bash
# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

# Unit & behavioral tests for state-driven 3-way reconcile (Skip / Repair / Fail-closed)
# in deploy-console-azure.sh and deploy-lifecycle-hub-azure.sh using a mock `az` binary.

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)"
CONSOLE_SCRIPT="$ROOT/scripts/deployment/azure/deploy-console-azure.sh"
HUB_SCRIPT="$ROOT/scripts/deployment/azure/deploy-lifecycle-hub-azure.sh"

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

fail() {
  echo "FAIL: $*" >&2
  exit 1
}

assert_eq() {
  local expected="$1" actual="$2" msg="$3"
  if [[ "$expected" != "$actual" ]]; then
    fail "${msg} (expected='${expected}', actual='${actual}')"
  fi
}

assert_contains() {
  local haystack="$1" needle="$2" msg="$3"
  if ! grep -Fq "$needle" <<<"$haystack"; then
    fail "${msg} (missing '${needle}')"
  fi
}

# 1. Syntax check both scripts
bash -n "$CONSOLE_SCRIPT" || fail "deploy-console-azure.sh syntax check failed"
bash -n "$HUB_SCRIPT" || fail "deploy-lifecycle-hub-azure.sh syntax check failed"
echo "PASS: syntax checks for deploy-console-azure.sh and deploy-lifecycle-hub-azure.sh"

# Extract pure helper definitions from deploy-console-azure.sh into a testable harness.
HARNESS="$TMP_DIR/harness.sh"
cat > "$HARNESS" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
RG="rg-test"
SUB_ID="00000000-0000-0000-0000-000000000001"
SUB_HASH="abcd1234"
REGION="westus3"
PRIVATE_DNS_MODE="auto"
PRIVATE_DNS_RG=""
FORCE_RECONCILE=0
RESUME_FROM_INDEX=0
STAGE_DRIFT_REASON=""
RESOURCE_TAGS=()
AZ_AAZ_TAG_CLI_ARGS=()
AZ_COMP_AAZ_TAG_CLI_ARGS=()
AZ_COMP_TAG_CLI_ARGS=()
DEPLOY_STAGE_ORDER=(providers_rg acr_images identities_rbac database entra_app runtime_infra db_migrations workloads_verify)
az_tag_args_for_component() { AZ_COMP_TAG_CLI_ARGS=(); AZ_COMP_AAZ_TAG_CLI_ARGS=(); }
EOF
printf 'source %q\n' "$ROOT/scripts/deployment/azure/lib/az-common.sh" >> "$HARNESS"
printf 'source %q\n' "$ROOT/scripts/deployment/azure/lib/private-endpoint.sh" >> "$HARNESS"

# Extract function definitions directly from deploy-console-azure.sh
awk '
  /^deploy_stage_index\(\)/,/^}/ { print }
  /^should_skip_stage\(\)/,/^}/ { print }
  /^can_auto_skip_stage\(\)/,/^}/ { print }
  /^normalize_azure_region\(\)/,/^}/ { print }
  /^fail_immutable_drift\(\)/,/^}/ { print }
  /^resource_has_required_tags\(\)/,/^}/ { print }
  /^cleanup_failed_containerapp\(\)/,/^}/ { print }
  /^validate_entra_client_secret\(\)/,/^}/ { print }
' "$CONSOLE_SCRIPT" >> "$HARNESS"

# Create mock az CLI
MOCK_BIN="$TMP_DIR/bin"
mkdir -p "$MOCK_BIN"
AZ_LOG="$TMP_DIR/az.log"
cat > "$MOCK_BIN/az" <<'AZ_EOF'
#!/usr/bin/env bash
echo "$*" >> "${AZ_LOG}"
case "$*" in
  *"network private-dns zone show"*"--query id"*)
    echo "/subscriptions/s/resourceGroups/rg-test/providers/Microsoft.Network/privateDnsZones/privatelink.azurecr.io"
    exit 0
    ;;
  *"network private-dns zone show"*)
    exit 0
    ;;
  *"network vnet show"*"--query id"*)
    echo "/subscriptions/s/resourceGroups/rg-test/providers/Microsoft.Network/virtualNetworks/vnet-test"
    exit 0
    ;;
  *"network private-dns link vnet list"*)
    echo "/subscriptions/s/resourceGroups/rg-test/providers/Microsoft.Network/virtualNetworks/vnet-test"
    exit 0
    ;;
  *"network private-endpoint show"*"--query customDnsConfigs[].fqdn"*)
    echo '["myacr.azurecr.io","myacr.koreacentral.data.azurecr.io"]'
    exit 0
    ;;
  *"network private-endpoint show"*"--query provisioningState"*)
    echo "Succeeded"
    exit 0
    ;;
  *"network private-endpoint show"*)
    if [[ -f "${TMP_STATE_FILE}" && "$(cat "${TMP_STATE_FILE}")" == "DELETED" ]]; then
      exit 1
    fi
    if [[ "${MOCK_PE_STATE:-Succeeded}" == "DELETED" ]]; then
      exit 1
    fi
    cat <<JSON
{"provisioningState":"${MOCK_PE_STATE:-Succeeded}","privateLinkServiceConnections":[{"privateLinkServiceId":"${MOCK_PE_TARGET:-/subscriptions/s/acr}","groupIds":["${MOCK_PE_GROUP:-registry}"]}]}
JSON
    exit 0
    ;;
  *"network private-endpoint delete"*)
    echo "DELETED" > "${TMP_STATE_FILE}"
    exit 0
    ;;
  *"network private-endpoint create"*)
    rm -f "${TMP_STATE_FILE}"
    exit 0
    ;;
  *"network private-endpoint dns-zone-group list"*"privateDnsZoneId"*)
    echo "${MOCK_DZG_ZONE:-/subscriptions/s/resourceGroups/rg-test/providers/Microsoft.Network/privateDnsZones/privatelink.azurecr.io}"
    exit 0
    ;;
  *"network private-endpoint dns-zone-group list"*"-o json"*)
    cat <<JSON
[{"id":"${MOCK_DZG_ID:-/subscriptions/s/pe/dnsZoneGroups/default}","name":"default","privateDnsZoneConfigs":[{"privateDnsZoneId":"${MOCK_DZG_ZONE:-/subscriptions/s/resourceGroups/rg-test/providers/Microsoft.Network/privateDnsZones/privatelink.azurecr.io}"}]}]
JSON
    exit 0
    ;;
  *"network private-endpoint dns-zone-group list"*)
    echo "${MOCK_DZG_ID:-/subscriptions/s/pe/dnsZoneGroups/default}"
    exit 0
    ;;
  *"network private-endpoint dns-zone-group delete"*|*"network private-endpoint dns-zone-group create"*)
    exit 0
    ;;
  *"network private-dns link vnet show"*"virtualNetworkLinkState"*)
    echo "Completed"
    exit 0
    ;;
  *"network private-dns record-set a list"*)
    echo '["myacr","myacr.koreacentral.data"]'
    exit 0
    ;;
  *"containerapp show"*"ca-failed"*"provisioningState"*)
    if [[ -f "${TMP_STATE_FILE}.ca" ]]; then
      exit 1
    fi
    echo "Failed"
    exit 0
    ;;
  *"containerapp show"*"ca-failed"*"--query id"*)
    if [[ -f "${TMP_STATE_FILE}.ca" ]]; then
      exit 1
    fi
    echo "/subscriptions/s/ca-failed"
    exit 0
    ;;
  *"containerapp show"*"ca-healthy"*"provisioningState"*)
    echo "Succeeded"
    exit 0
    ;;
  *"containerapp delete"*)
    echo "DELETED" > "${TMP_STATE_FILE}.ca"
    exit 0
    ;;
esac
exit 0
AZ_EOF
chmod +x "$MOCK_BIN/az"

export PATH="$MOCK_BIN:$PATH"
export AZ_LOG
export TMP_STATE_FILE="$TMP_DIR/pe_deleted"

# 2. Test resource_has_required_tags
bash -c "
  source '$HARNESS'
  RESOURCE_TAGS=('env=prod' 'service=fdai')
  resource_has_required_tags '{\"env\":\"prod\",\"service\":\"fdai\",\"extra\":\"1\"}' || exit 1
  if resource_has_required_tags '{\"env\":\"dev\",\"service\":\"fdai\"}'; then exit 2; fi
  [[ \"\$STAGE_DRIFT_REASON\" == *\"env\"* ]] || exit 3
" || fail "resource_has_required_tags check failed"
echo "PASS: resource_has_required_tags detects matching vs missing/mismatched tags"

# 3. Test fail_immutable_drift exits 2 with structured marker
set +e
IMM_OUT="$(bash -c "source '$HARNESS'; fail_immutable_drift 'ACA Environment cae-1' 'cannot be converted to --network-mode full-private in place'" 2>&1)"
IMM_RC=$?
set -e
assert_eq "2" "$IMM_RC" "fail_immutable_drift exit code"
assert_contains "$IMM_OUT" "ERROR: FDAI_IMMUTABLE_DRIFT: ACA Environment cae-1" "fail_immutable_drift marker"
echo "PASS: fail_immutable_drift fails closed with exit=2 and FDAI_IMMUTABLE_DRIFT marker"

# 4. Test verify_private_endpoint_and_dns: healthy passes, Failed PE rejected, wrong DNS zone rejected
bash -c "
  source '$HARNESS'
  MOCK_PE_STATE=Succeeded MOCK_PE_TARGET=/subscriptions/s/acr MOCK_PE_GROUP=registry \
    verify_private_endpoint_and_dns privatelink.azurecr.io registry /subscriptions/s/acr pe-acr vnet-test
" || fail "healthy PE should pass verify_private_endpoint_and_dns"

bash -c "
  source '$HARNESS'
  if MOCK_PE_STATE=Failed MOCK_PE_TARGET=/subscriptions/s/acr MOCK_PE_GROUP=registry \
    verify_private_endpoint_and_dns privatelink.azurecr.io registry /subscriptions/s/acr pe-acr vnet-test; then
    exit 1
  fi
  [[ \"\$STAGE_DRIFT_REASON\" == *\"Failed\"* ]]
" || fail "Failed PE must be rejected by verify_private_endpoint_and_dns"

bash -c "
  source '$HARNESS'
  if MOCK_PE_STATE=Succeeded MOCK_PE_TARGET=/subscriptions/s/acr MOCK_PE_GROUP=registry \
    MOCK_DZG_ZONE=/subscriptions/s/resourceGroups/wrong-rg/providers/Microsoft.Network/privateDnsZones/privatelink.azurecr.io \
    verify_private_endpoint_and_dns privatelink.azurecr.io registry /subscriptions/s/acr pe-acr vnet-test; then
    exit 1
  fi
  [[ \"\$STAGE_DRIFT_REASON\" == *\"DNS zone group\"* ]]
" || fail "Mismatched DNS zone group must be rejected by verify_private_endpoint_and_dns"
echo "PASS: verify_private_endpoint_and_dns validates Succeeded state, target/group, and DNS zone group"

# 5. Test ensure_private_endpoint_and_dns repairs Failed PE and mismatched DNS zone group
: > "$AZ_LOG"
bash -c "
  source '$HARNESS'
  MOCK_PE_STATE=Failed MOCK_PE_TARGET=/subscriptions/s/acr MOCK_PE_GROUP=registry \
  MOCK_DZG_ZONE=/subscriptions/s/resourceGroups/wrong-rg/providers/Microsoft.Network/privateDnsZones/privatelink.azurecr.io \
    ensure_private_endpoint_and_dns privatelink.azurecr.io registry /subscriptions/s/acr pe-acr psc-acr link-acr vnet-test snet-pe >/dev/null
"
AZ_CALLS="$(cat "$AZ_LOG")"
assert_contains "$AZ_CALLS" "network private-endpoint delete -g rg-test -n pe-acr" "Failed PE must be deleted before recreate"
assert_contains "$AZ_CALLS" "network private-endpoint dns-zone-group delete -g rg-test --endpoint-name pe-acr -n default" "Mismatched DNS zone group must be deleted before recreate"
assert_contains "$AZ_CALLS" "network private-endpoint dns-zone-group create -g rg-test --endpoint-name pe-acr -n default" "DNS zone group must be recreated"
echo "PASS: ensure_private_endpoint_and_dns repairs Failed PE and mismatched DNS zone group"

# 6. Test cleanup_failed_containerapp deletes Failed app and keeps Succeeded app untouched
: > "$AZ_LOG"
bash -c "
  source '$HARNESS'
  cleanup_failed_containerapp ca-failed >/dev/null
  ! cleanup_failed_containerapp ca-healthy >/dev/null
"
AZ_CALLS="$(cat "$AZ_LOG")"
assert_contains "$AZ_CALLS" "containerapp delete -g rg-test -n ca-failed --yes" "Failed container app must be deleted"
if grep -Fq "containerapp delete -g rg-test -n ca-healthy" <<<"$AZ_CALLS"; then
  fail "Healthy container app must NOT be deleted"
fi
echo "PASS: cleanup_failed_containerapp heals Failed Container Apps and preserves Succeeded apps"

# 7. Test --force-reconcile disables auto-skip
bash -c "
  source '$HARNESS'
  FORCE_RECONCILE=0
  can_auto_skip_stage || exit 1
  FORCE_RECONCILE=1
  if can_auto_skip_stage; then exit 2; fi
  RESUME_FROM_INDEX=5
  if should_skip_stage providers_rg; then exit 3; fi
" || fail "--force-reconcile toggle failed"
echo "PASS: --force-reconcile disables both auto-skip and checkpoint skip"

# 8. Test P0-07, P0-08, P1-13, P1-18 hardening invariants on console & hub deploy scripts
if bash "$CONSOLE_SCRIPT" --resource-group rg-fdai-test --network-mode full-private --console-allowed-cidrs 203.0.113.10/32 --dry-run 2>/dev/null; then
  fail "deploy-console-azure.sh must reject --console-allowed-cidrs with --network-mode full-private"
fi
if bash "$HUB_SCRIPT" --resource-group rg-fdai-test --network-mode full-private --allowed-cidrs 203.0.113.10/32 --dry-run 2>/dev/null; then
  fail "deploy-lifecycle-hub-azure.sh must reject --allowed-cidrs with --network-mode full-private"
fi
if bash "$CONSOLE_SCRIPT" --resource-group rg-fdai-test --runtime aks --mode production --aks-service-type LoadBalancer --dry-run 2>/dev/null; then
  fail "deploy-console-azure.sh must block production AKS LoadBalancer without --allow-insecure-aks-lb"
fi
bash "$CONSOLE_SCRIPT" --resource-group rg-fdai-test --runtime aks --mode production --aks-service-type LoadBalancer --allow-insecure-aks-lb --dry-run >/dev/null \
  || fail "deploy-console-azure.sh should allow AKS LoadBalancer when --allow-insecure-aks-lb is passed"
! grep -Fq "Storage File Data Privileged Contributor" "$CONSOLE_SCRIPT" || fail "old SMB role must be removed from deploy-console-azure.sh"
! grep -Fq "Storage File Data Privileged Contributor" "$HUB_SCRIPT" || fail "old SMB role must be removed from deploy-lifecycle-hub-azure.sh"
grep -Fq "Storage File Data SMB MI Admin" "$CONSOLE_SCRIPT" || fail "Storage File Data SMB MI Admin missing in deploy-console-azure.sh"
grep -Fq "Storage File Data SMB MI Admin" "$HUB_SCRIPT" || fail "Storage File Data SMB MI Admin missing in deploy-lifecycle-hub-azure.sh"
grep -Fq "a235d3ee-5935-4cfb-8cc5-a3303ad5995e" "$CONSOLE_SCRIPT" || fail "SMB MI Admin GUID missing in deploy-console-azure.sh"
grep -Fq "a235d3ee-5935-4cfb-8cc5-a3303ad5995e" "$HUB_SCRIPT" || fail "SMB MI Admin GUID missing in deploy-lifecycle-hub-azure.sh"
echo "PASS: P0-07, P0-08, P1-13, and P1-18 deployment hardening invariants verified"

# 9. Test validate_entra_client_secret passes secret via stdin (never argv) and distinguishes network (2) vs invalid (1)
cat > "$MOCK_BIN/curl" <<'CURL_EOF'
#!/usr/bin/env bash
if [[ "$*" == *"s3cr3t"* ]]; then
  echo "LEAKED_SECRET_IN_ARGV" >&2
  exit 99
fi
cat >/dev/null
case "${MOCK_CURL_MODE:-ok}" in
  neterr) exit 0 ;;
  invalid) echo '{"error":"invalid_client","error_codes":[7000215]}' ;;
  ok) echo '{"access_token":"tok"}' ;;
esac
CURL_EOF
chmod +x "$MOCK_BIN/curl"
bash -c "
  source '$HARNESS'
  MOCK_CURL_MODE=ok validate_entra_client_secret app1 ten1 s3cr3t || exit 10
  set +e
  MOCK_CURL_MODE=invalid validate_entra_client_secret app1 ten1 s3cr3t
  rc_inv=\$?
  MOCK_CURL_MODE=neterr validate_entra_client_secret app1 ten1 s3cr3t
  rc_net=\$?
  set -e
  [[ \"\$rc_inv\" -eq 1 ]] || exit 11
  [[ \"\$rc_net\" -eq 2 ]] || exit 12
" || fail "validate_entra_client_secret stdin/exit-code check failed"
echo "PASS: validate_entra_client_secret passes secret via stdin and distinguishes invalid(1) vs network(2)"

# 10. An upgrade runs the migrations of the new release even when the local migration files did not change.
digest() (
  ROOT="$1" IMAGE_TAG="$2" DATABASE_MODE=self-hosted REGISTERED_INSTALLATION="" release_commit=""
  eval "$(awk '/^list_migration_files\(\)/,/^}/ { print } /^build_migration_sql\(\)/,/^}/ { print } /^compute_migrations_digest\(\)/,/^}/ { print }' "$CONSOLE_SCRIPT")"
  compute_migrations_digest
)
assert_eq "$(digest "$ROOT" 1.0.0)" "$(digest "$ROOT" 1.0.0)" "the same release keeps its migration digest"
[[ "$(digest "$ROOT" 1.0.0)" != "$(digest "$ROOT" 1.0.1)" ]] || fail "an upgrade keeps the old migration digest and skips the migrations"
[[ "$(digest "$TMP_DIR" 1.0.0)" != "$(digest "$TMP_DIR" 1.0.1)" ]] || fail "an upgrade without local migration files skips the migrations"

# 11. A migration file that is missing stops the installation instead of being left out silently.
mkdir -p "$TMP_DIR/partial/migrations"
echo '{"files":["0001_baseline.sql","services/0002_x.sql"]}' > "$TMP_DIR/partial/migrations/0000_execution_order.json"
echo 'SELECT 1;' > "$TMP_DIR/partial/migrations/0001_baseline.sql"
bundle_err="$( (
  ROOT="$TMP_DIR/partial" REGISTERED_INSTALLATION=""
  eval "$(awk '/^list_migration_files\(\)/,/^}/ { print } /^build_migration_sql\(\)/,/^}/ { print }' "$CONSOLE_SCRIPT")"
  build_migration_sql
) 2>&1 >/dev/null)" && fail "a missing migration file must stop the bundle"
assert_contains "$bundle_err" "services/0002_x.sql" "the missing migration file is named"
echo "PASS: migrations follow the installed release and never leave a file out"

echo "ALL RECONCILE TESTS PASSED"
