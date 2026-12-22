#!/usr/bin/env bash
# Synthetic mock regression suite for Lite-to-Enterprise upgrade, DB migration,
# and Track B topology expansion shell scripts (zero live Azure calls).
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)"
SCRIPTS_DIR="$ROOT/scripts/deployment/azure"
TMPDIR_TEST="$(mktemp -d)"
trap 'rm -rf "$TMPDIR_TEST"' EXIT

echo "[test] 1. Syntax check (bash -n) on all 4 Azure scripts"
bash -n "$SCRIPTS_DIR/console-installation-licensing.sh"
bash -n "$SCRIPTS_DIR/deploy-console-azure.sh"
bash -n "$SCRIPTS_DIR/migrate-db-to-managed.sh"
bash -n "$SCRIPTS_DIR/expand-enterprise-topology.sh"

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
grep -q "ca-fdai-operator" "$MOCK_LOG"

echo "[test] PASS: all synthetic Azure edition-upgrade script checks passed."
