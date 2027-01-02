#!/usr/bin/env bash
# Synthetic mock regression suite for Lite-to-Enterprise upgrade, DB migration,
# and Track B topology expansion shell scripts (zero live Azure calls).

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)"
SCRIPTS_DIR="$ROOT/scripts/deployment/azure"
TMPDIR_TEST="$(mktemp -d)"
trap 'rm -rf "$TMPDIR_TEST"' EXIT

echo "[test] 1. Syntax check (bash -n) on Azure deployment & contributor scripts"
bash -n "$SCRIPTS_DIR/console-installation-licensing.sh"
bash -n "$SCRIPTS_DIR/deploy-console-azure.sh"
bash -n "$SCRIPTS_DIR/deploy-lifecycle-hub-azure.sh"
bash -n "$SCRIPTS_DIR/migrate-db-to-managed.sh"
bash -n "$SCRIPTS_DIR/expand-enterprise-topology.sh"
bash -n "$SCRIPTS_DIR/contributor-plan.sh"
bash -n "$SCRIPTS_DIR/contributor-target.sh"
bash -n "$SCRIPTS_DIR/contributor-terraform.sh"

echo "[test] 2. Dry-run checks (ACA + AKS + fail-closed lifecycle-agent validation)"
out_up="$(bash "$SCRIPTS_DIR/deploy-console-azure.sh" --upgrade-edition full-enterprise --attach-upgrade-profile \
  --resource-group rg-fdai-test --runtime aca --dry-run)"
grep -q "target_edition   : full-enterprise" <<<"$out_up"
out_mig="$(bash "$SCRIPTS_DIR/migrate-db-to-managed.sh" --resource-group rg-fdai-test --runtime aca --dry-run)"
grep -q "PGPASSFILE" <<<"$out_mig"
out_exp="$(bash "$SCRIPTS_DIR/expand-enterprise-topology.sh" --resource-group rg-fdai-test --edition full-enterprise --runtime aks --dry-run)"
grep -q "ClamAV" <<<"$out_exp"

if bash "$SCRIPTS_DIR/deploy-console-azure.sh" --resource-group rg-fdai-test --with-lifecycle-agent --dry-run 2>/dev/null; then
  echo "FAIL: --with-lifecycle-agent without pinned hub key should fail closed" >&2
  exit 1
fi

echo "[test] 3. Mock az/jq execution of apply_in_place_edition_upgrade (verifies listSecrets merge)"
MOCK_BIN="$TMPDIR_TEST/bin"
MOCK_LOG="$TMPDIR_TEST/mock-az.log"
mkdir -p "$MOCK_BIN"
cat > "$MOCK_BIN/az" <<'MOCK_AZ'
#!/usr/bin/env bash
set -euo pipefail
echo "AZ: $*" >> "${MOCK_LOG}"
case "$*" in
  *"group exists"*) echo "true" ;;
  *"listSecrets"*) echo '[{"name":"fdai-database-url","value":"pg-secret"},{"name":"operator-control-token","value":"tok-secret"}]' ;;
  *"rest --method patch"*)
    body="$(cat)"
    echo "PATCH_BODY: $body" >> "${MOCK_LOG}"
    echo "$body" | jq -e '.properties.configuration.secrets | map(.name) | index("fdai-database-url") != null and index("installation-credential") != null' >/dev/null
    ;;
  *"properties.provisioningState"*) echo "Succeeded" ;;
  *"properties.latestRevisionName"*) echo "rev-002" ;;
  *"properties.latestReadyRevisionName"*) echo "rev-002" ;;
  *"properties.configuration.ingress.fqdn"*) echo "" ;;
  *) exit 0 ;;
esac
MOCK_AZ
chmod +x "$MOCK_BIN/az"

CRED_FILE="$TMPDIR_TEST/cred"
KEY_FILE="$TMPDIR_TEST/key.pem"
printf '%s' "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef" > "$CRED_FILE"
printf '%s\n' "-----BEGIN PRIVATE KEY-----" "mockkey" "-----END PRIVATE KEY-----" > "$KEY_FILE"
chmod 600 "$CRED_FILE" "$KEY_FILE"

(
  export PATH="$MOCK_BIN:$PATH"
  export MOCK_LOG="$MOCK_LOG"
  # shellcheck source=/dev/null
  source "$SCRIPTS_DIR/lib/az-common.sh"
  # shellcheck source=/dev/null
  source "$SCRIPTS_DIR/lib/key-vault.sh"
  # shellcheck source=/dev/null
  source "$SCRIPTS_DIR/console-installation-licensing.sh"
  prepare_installation_licensing() {
    LICENSING_CREDENTIAL="$CRED_FILE"
    LICENSING_RECIPIENT_KEY="$KEY_FILE"
    CORE_LICENSING_ENV=("FDAI_INSTALLATION_TRIAL_ELIGIBLE=1")
  }
  EDITION="full-enterprise"
  RUNTIME="aca"
  RG="rg-fdai-mock"
  SUB_ID="11111111-2222-3333-4444-555555555555"
  DRY_RUN=0
  VERIFY_LIVE=0
  ATTACH_UPGRADE_PROFILE=1
  apply_in_place_edition_upgrade
)
grep -q "listSecrets" "$MOCK_LOG"
grep -q "ca-fdai-console-v1" "$MOCK_LOG"
grep -q "ca-fdai-operator-api" "$MOCK_LOG"
# Verify ca-fdai-core was included in convergence polling when ATTACH_UPGRADE_PROFILE=1
grep -q "containerapp show -g rg-fdai-mock -n ca-fdai-core" "$MOCK_LOG"

echo "[test] 3a. A new installation gets its Trial also in a group that only holds the network"
# trial <resource types as JSON>: prints the number of Trial receipts that the installation wrote.
trial() (
  umask 077
  export PATH="$MOCK_BIN:$PATH" MOCK_LOG="$MOCK_LOG" FDAI_INSTALLATION_PROFILES_DIR="$TMPDIR_TEST/profiles-$RANDOM$RANDOM"
  # shellcheck source=/dev/null
  source "$SCRIPTS_DIR/lib/az-common.sh"
  # shellcheck source=/dev/null
  source "$SCRIPTS_DIR/console-installation-licensing.sh"
  types="$1"
  az() { case "$*" in "group exists"*) echo true ;; "resource list"*) [[ -n "$types" ]] && printf '%s\n' "$types" ;; esac; }
  EDITION="full-enterprise" RUNTIME="aca" RG="rg-fdai-mock" SUB_ID="11111111-2222-3333-4444-555555555555"
  TENANT_ID="$SUB_ID" ACTIVATE_EXISTING=0 ENROLLMENT_TENANT="" EXISTING_PG_SERVER="" RELEASE_HUB_URL=""
  CORE_LICENSING_ENV=()
  prepare_installation_licensing 2>/dev/null || return 1
  grep -c '^FDAI_TRIAL_COMMISSIONING_RECEIPT_JSON=' <<<"$(printf '%s\n' "${CORE_LICENSING_ENV[@]}")" || true
)
[[ "$(trial '["Microsoft.Network/virtualNetworks","Microsoft.Network/privateDnsZones"]')" == 1 ]] || { echo "FAIL: no Trial in a group with only a network" >&2; exit 1; }
for types in '["Microsoft.App/containerApps"]' '["microsoft.dbforpostgresql/flexibleservers"]' '["Microsoft.ContainerService/managedClusters"]' ''; do
  [[ "$(trial "$types")" == 0 ]] || { echo "FAIL: an earlier installation must not get a new Trial: ${types:-no answer}" >&2; exit 1; }
done

echo "[test] 4. apply_in_place_edition_upgrade preserves FDAI_STENCIL_ENABLED_PANELS when STENCIL_PROFILE is set"
: > "$MOCK_LOG"
(
  export PATH="$MOCK_BIN:$PATH"
  export MOCK_LOG="$MOCK_LOG"
  # shellcheck source=/dev/null
  source "$SCRIPTS_DIR/lib/az-common.sh"
  # shellcheck source=/dev/null
  source "$SCRIPTS_DIR/lib/key-vault.sh"
  # shellcheck source=/dev/null
  source "$SCRIPTS_DIR/console-installation-licensing.sh"
  EDITION="custom"
  STENCIL_PROFILE="/tmp/custom.json"
  STENCIL_ID_PARSED="custom-stencil"
  STENCIL_PANELS_CSV="overview,alerts"
  RUNTIME="aca"
  RG="rg-fdai-mock"
  SUB_ID="11111111-2222-3333-4444-555555555555"
  DRY_RUN=0
  VERIFY_LIVE=0
  ATTACH_UPGRADE_PROFILE=0
  apply_in_place_edition_upgrade
)
if grep -q -- "--remove-env-vars FDAI_STENCIL_ENABLED_PANELS" "$MOCK_LOG"; then
  echo "FAIL: --remove-env-vars FDAI_STENCIL_ENABLED_PANELS must NOT be passed when STENCIL_PROFILE is set" >&2
  exit 1
fi
grep -q "FDAI_STENCIL_ENABLED_PANELS=overview,alerts" "$MOCK_LOG"

echo "[test] 5. deploy_lifecycle_agent on AKS creates least-privilege Role + RoleBinding"
KUBECTL_YAML="$TMPDIR_TEST/agent-k8s.yaml"
cat > "$MOCK_BIN/kubectl" <<'MOCK_KUBECTL'
#!/usr/bin/env bash
set -euo pipefail
case "$*" in
  *"apply -f -"*) cat > "${KUBECTL_YAML}" ;;
  *"rollout status"*) exit 0 ;;
esac
MOCK_KUBECTL
chmod +x "$MOCK_BIN/kubectl"
(
  export PATH="$MOCK_BIN:$PATH"
  export KUBECTL_YAML="$KUBECTL_YAML"
  # shellcheck source=/dev/null
  source "$SCRIPTS_DIR/lib/az-common.sh"
  # shellcheck source=/dev/null
  source "$SCRIPTS_DIR/lib/key-vault.sh"
  # shellcheck source=/dev/null
  source "$SCRIPTS_DIR/console-installation-licensing.sh"
  WITH_LIFECYCLE_AGENT=1
  RUNTIME="aks"
  K8S_NAMESPACE="fdai"
  ACR_LOGIN="crtest.azurecr.io"
  IMAGE_TAG="1.10.0"
  INSTALLATION_BINDING="0123456789abcdef0123456789abcdef"
  UAMI_AGENT_CLIENT_ID="11111111-2222-3333-4444-555555555555"
  UAMI_CORE_ID="/uami/core"
  UAMI_CORE_CLIENT_ID="11111111-2222-3333-4444-555555555555"
  LIFECYCLE_HUB_URL="https://hub.example.invalid"
  LIFECYCLE_HUB_KEY_ID="k1"
  LIFECYCLE_HUB_PUBLIC_KEY_B64="AAAA"
  deploy_lifecycle_agent >/dev/null
)
grep -q "kind: Role$" "$KUBECTL_YAML"
grep -q "name: fdai-lifecycle-agent-role" "$KUBECTL_YAML"
grep -q "kind: RoleBinding$" "$KUBECTL_YAML"
grep -q "name: fdai-lifecycle-agent-rb" "$KUBECTL_YAML"

echo "[test] 6. Static hardening guards on migrate-db-to-managed.sh and expand-enterprise-topology.sh"
grep -q "column_name IN ('seq', 'previous_hash', 'entry_hash')" "$SCRIPTS_DIR/migrate-db-to-managed.sh"
! grep -qw 'prev_hash' "$SCRIPTS_DIR/migrate-db-to-managed.sh"
grep -q -- '--force-overwrite-target' "$SCRIPTS_DIR/migrate-db-to-managed.sh"
grep -q 'fdai-database-url' "$SCRIPTS_DIR/expand-enterprise-topology.sh"
grep -q 'verify_db_secret_consistency' "$SCRIPTS_DIR/expand-enterprise-topology.sh"
for f in deploy-console-azure.sh update-console-azure.sh migrate-db-to-managed.sh expand-enterprise-topology.sh; do
  ! grep -q -- '--admin-password' "$SCRIPTS_DIR/$f" || { echo "FAIL: $f passes a PG admin password in argv" >&2; exit 1; }
done
grep -q 'flexible-server db create.* -n "\$PG_DB"' "$SCRIPTS_DIR/migrate-db-to-managed.sh"
grep -q 'firewall-rule create -g "\$TARGET_PG_RG" -s "\$TARGET_PG_SERVER"' "$SCRIPTS_DIR/migrate-db-to-managed.sh"
! grep -q -- "--query 'value' -o json 2>/dev/null || echo '\[\]'" "$SCRIPTS_DIR/migrate-db-to-managed.sh"
grep -q 'allowInsecure: false' "$SCRIPTS_DIR/expand-enterprise-topology.sh"
grep -q 'kind: NetworkPolicy' "$SCRIPTS_DIR/expand-enterprise-topology.sh"

echo "[test] PASS: all synthetic Azure edition-upgrade script checks passed."
