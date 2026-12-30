#!/usr/bin/env bash
# Mocked live-path regression suite for migrate-db-to-managed.sh (PATH-shimmed az/kubectl/psql/
# pg_dump/pg_restore/curl; zero Azure or database calls).

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)"
SCRIPT="$ROOT/scripts/deployment/azure/migrate-db-to-managed.sh"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
MOCK_BIN="$T/bin"
export STATE="$T/state"
export MOCK_LOG="$T/mock.log"
mkdir -p "$MOCK_BIN" "$STATE"

fail() { echo "FAIL: $*" >&2; exit 1; }

cat > "$MOCK_BIN/az" <<'MOCK_AZ'
#!/usr/bin/env bash
set -euo pipefail
echo "AZ: $*" >> "$MOCK_LOG"
arg_after() { local k="$1"; shift; while [[ $# -gt 0 ]]; do [[ "$1" == "$k" ]] && { echo "${2:-}"; return; }; shift; done; }
name="$(arg_after -n "$@")"
case "$*" in
  "version"*) echo '{"azure-cli":"2.89.1"}' ;;
  "account show"*) echo "11111111-2222-3333-4444-555555555555" ;;
  "cloud show"*) echo '{"name":"AzureCloud","endpoints":{"resourceManager":"https://management.azure.com/"},"suffixes":{"postgresqlServerEndpoint":".postgres.database.azure.com"}}' ;;
  "group show"*) echo "koreacentral" ;;
  "keyvault show "*)
    jq -cn '{name:"kv-mig", id:"/subscriptions/1111/resourceGroups/rg-mig/providers/Microsoft.KeyVault/vaults/kv-mig", properties:{vaultUri:"https://kv-mig.vault.azure.net/", enableRbacAuthorization:true}}' ;;
  "rest --method put "*"/vaults/kv-mig/secrets/fdai-database-url"*)
    jq -r .properties.value | sed 's/:[^:@]*@/:***@/' >> "$STATE/vault_writes" ;;
  "rest --verbose --method PATCH "*)
    uri="$(arg_after --uri "$@")"; body="$(arg_after --body "$@")"
    printf '%s\t%s\n' "${uri%%\?*}" "$(cat "${body#@}")" >> "$STATE/kv_patches.tsv"
    if [[ -n "${MOCK_KV_PATCH_FAIL:-}" && "$uri" == *"/${MOCK_KV_PATCH_FAIL}?"* && ! -f "$STATE/patch_failed" ]]; then
      touch "$STATE/patch_failed"; echo "(BadRequest) mock" >&2; exit 1
    fi ;;
  "containerapp list "*)
    jq -cn '[
      {name:"ca-fdai-core-krc", properties:{configuration:{secrets:[{name:"fdai-database-url"},{name:"operator-control-token"}]}}},
      {name:"ca-fdai-executor", properties:{configuration:{secrets:[{name:"fdai-database-url"}]}}},
      {name:"ca-fdai-unrelated", properties:{configuration:{secrets:[{name:"other"}]}}}
    ]' ;;
  "containerapp job list "*)
    jq -cn '[{name:"caj-fdai-canary", properties:{configuration:{secrets:[{name:"fdai-database-url"}]}}}]' ;;
  "containerapp job show "*)
    jq -cn '{properties:{configuration:{triggerType:"Schedule", scheduleTriggerConfig:{cronExpression:"*/15 * * * *"}}}}' ;;
  "containerapp job update "*) : ;;
  "containerapp job execution list "*) echo "" ;;
  "containerapp revision list "*)
    if [[ -f "$STATE/deactivated_${name}" && ! -f "$STATE/activated_${name}" ]]; then echo ""; else echo "${name}--rev1"; fi ;;
  "containerapp revision deactivate "*) touch "$STATE/deactivated_${name}" ;;
  "containerapp revision activate "*) touch "$STATE/activated_${name}" ;;
  "containerapp revision restart "*) : ;;
  "rest --method post "*"listSecrets"*)
    jq -cn --arg host "${MOCK_DSN_HOST:-ca-fdai-postgres}" --arg kv "${MOCK_KV:-0}" '[{name:"fdai-database-url", value:("postgresql://fdai:old@" + $host + ":5432/fdai")},{name:"operator-control-token", value:"tok"}]
      | if $kv == "1" then map(. + {keyVaultUrl:("https://kv-mig.vault.azure.net/secrets/" + .name), identity:"/ids/core"}) else . end' ;;
  "rest --method put "*)
    cat > "$STATE/put_body.json"
    touch "$STATE/pg_created" ;;
  "rest --method patch "*)
    uri="$(arg_after --uri "$@")"
    body="$(cat)"
    printf '%s\t%s\n' "${uri%%\?*}" "$body" >> "$STATE/patches.tsv" ;;
  "postgres flexible-server show "*)
    if [[ "${MOCK_PG_EXISTS:-0}" == "1" || -f "$STATE/pg_created" ]]; then
      case "$*" in
        *"--query state"*) echo "Ready" ;;
        *"--query network.publicNetworkAccess"*) if [[ "${MOCK_PRIVATE:-0}" == "1" ]]; then echo Disabled; else echo Enabled; fi ;;
        *"--query id"*) echo "/subscriptions/1111/resourceGroups/rg-mig/providers/Microsoft.DBforPostgreSQL/flexibleServers/psql-rg-mig-managed" ;;
        *) jq -cn --arg tag "${MOCK_PG_TAG:-}" '{state:"Ready", tags:(if $tag == "" then {} else {"fdai:migration-cutover-at":$tag} end)}' ;;
      esac
    else
      echo "ERROR: (ResourceNotFound) The Resource 'Microsoft.DBforPostgreSQL/flexibleServers/psql-rg-mig-managed' was not found." >&2
      exit 3
    fi ;;
  "network private-endpoint list "*)
    if [[ "${MOCK_PRIVATE:-0}" == "1" ]]; then
      case "$*" in *"subnet.id"*) echo "/subscriptions/1111/resourceGroups/rg-mig/providers/Microsoft.Network/virtualNetworks/vnet-fdai/subnets/snet-pe" ;; *) echo 1 ;; esac
    else
      echo 0
    fi ;;
  "network private-dns zone show "*)
    if [[ -f "$STATE/zone" ]]; then echo "/zones/privatelink.postgres.database.azure.com"; else echo "ERROR: (ResourceNotFound) zone not found" >&2; exit 3; fi ;;
  "network private-dns zone create "*) touch "$STATE/zone" ;;
  "aks list "*) echo "aks-fdai-mock" ;;
  "network private-endpoint show "*) echo "ERROR: (ResourceNotFound) pe not found" >&2; exit 3 ;;
  "network private-endpoint dns-zone-group list "*) echo "[]" ;;
  "network private-dns link vnet list "*) echo "" ;;
  *) : ;;
esac
MOCK_AZ

cat > "$MOCK_BIN/psql" <<'MOCK_PSQL'
#!/usr/bin/env bash
set -euo pipefail
if [[ "${1:-}" == "--version" ]]; then echo "psql (PostgreSQL) 16.4"; exit 0; fi
q=""
while [[ $# -gt 0 ]]; do [[ "$1" == "-c" ]] && { q="$2"; shift; }; shift; done
side="target"; [[ "${PGHOST:-}" == "src-pg" ]] && side="source"
printf '%s\t%s\tsslmode=%s\n' "$side" "$q" "${PGSSLMODE:-}" >> "$STATE/psql.log"
case "$q" in
  *"server_version_num"*) echo 160004 ;;
  *"information_schema.tables"*) echo "${MOCK_TARGET_TABLES:-0}" ;;
  *"missing_table"*)
    if [[ "$side" == "target" ]]; then echo "${MOCK_AUDIT_SCHEMA:-ok}"; else echo ok; fi ;;
  *"lag(entry_hash)"*)
    if [[ "$side" == "target" ]]; then echo "${MOCK_DST_CHAIN:-0|d41d8}"; else echo "0|d41d8"; fi ;;
  *"count(*) FROM public."*) echo 7 ;;
  *) : ;;
esac
MOCK_PSQL

cat > "$MOCK_BIN/pg_dump" <<'MOCK_DUMP'
#!/usr/bin/env bash
if [[ "${1:-}" == "--version" ]]; then echo "pg_dump (PostgreSQL) 16.4"; exit 0; fi
for a in "$@"; do [[ "$a" == --file=* ]] && : > "${a#--file=}"; done
echo "PG_DUMP host=${PGHOST:-} $*" >> "$MOCK_LOG"
MOCK_DUMP
cat > "$MOCK_BIN/pg_restore" <<'MOCK_RESTORE'
#!/usr/bin/env bash
if [[ "${1:-}" == "--version" ]]; then echo "pg_restore (PostgreSQL) 16.4"; exit 0; fi
echo "PG_RESTORE host=${PGHOST:-} $*" >> "$MOCK_LOG"
MOCK_RESTORE
cat > "$MOCK_BIN/curl" <<'MOCK_CURL'
#!/usr/bin/env bash
echo "203.0.113.7"
MOCK_CURL
cat > "$MOCK_BIN/kubectl" <<'MOCK_KUBECTL'
#!/usr/bin/env bash
set -euo pipefail
echo "KUBECTL: $*" >> "$MOCK_LOG"
if [[ "${1:-}" == "version" ]]; then echo '{"clientVersion":{"gitVersion":"v1.30.1"}}'; exit 0; fi
if [[ "${MOCK_KV:-0}" == "1" ]]; then
  ref='[{name:"FDAI_DATABASE_URL", valueFrom:{secretKeyRef:{name:$s, key:"FDAI_DATABASE_URL"}}}]'
  case "$*" in
    *"get deployments -o json"*)
      jq -cn --arg s fdai-kv-core "{items:[{metadata:{name:\"fdai-core-control-plane\"}, spec:{replicas:2, template:{spec:{containers:[{env:$ref}]}}}}]}"; exit 0 ;;
    *"get cronjobs -o json"*)
      jq -cn --arg s fdai-kv-executor "{items:[{metadata:{name:\"fdai-canary\"}, spec:{suspend:false, jobTemplate:{spec:{template:{spec:{containers:[{env:$ref}]}}}}}}]}"; exit 0 ;;
    *"get secretproviderclass -o json"*) echo '{"items":[{"metadata":{"name":"fdai-kv-core"},"spec":{"parameters":{"keyvaultName":"kv-mig"}}}]}'; exit 0 ;;
    *"get secret fdai-kv-core -o json"*)
      # The driver fills the Secret again from the vault after it was deleted.
      if [[ -f "$STATE/synced_deleted" ]]; then v="$(cat "$FDAI_STATE_HOME/migrations/psql-rg-mig-managed.admin.pw")"; v="postgresql://fdaiadmin:${v}@psql-rg-mig-managed.postgres.database.azure.com:5432/fdai?sslmode=require"
      else v="postgresql://fdai:old@fdai-postgres:5432/fdai"; fi
      jq -cn --arg v "$v" '{data:{FDAI_DATABASE_URL:($v|@base64)}}'; exit 0 ;;
    *"delete secret fdai-kv-core"*) touch "$STATE/synced_deleted"; exit 0 ;;
  esac
fi
case "$*" in
  *"get deployments -o json"*)
    jq -cn '{items:[
      {metadata:{name:"fdai-core-control-plane"}, spec:{replicas:2, template:{spec:{containers:[{envFrom:[{secretRef:{name:"fdai-db-secret"}}]}]}}}},
      {metadata:{name:"fdai-document-ingestion-api"}, spec:{replicas:0, template:{spec:{containers:[{env:[{name:"X", valueFrom:{secretKeyRef:{name:"fdai-db-secret", key:"FDAI_DATABASE_URL"}}}]}]}}}},
      {metadata:{name:"fdai-unrelated"}, spec:{replicas:1, template:{spec:{containers:[{}]}}}}
    ]}' ;;
  *"get cronjobs -o json"*)
    jq -cn '{items:[{metadata:{name:"fdai-canary"}, spec:{suspend:false, jobTemplate:{spec:{template:{spec:{containers:[{envFrom:[{secretRef:{name:"fdai-db-secret"}}]}]}}}}}}]}' ;;
  *"get jobs -o json"*) echo '{"items":[]}' ;;
  *"get secret fdai-db-secret"*) jq -cn '{data:{FDAI_DATABASE_URL:("postgresql://fdai:old@fdai-postgres:5432/fdai"|@base64)}}' ;;
  *"jsonpath={.status.replicas}"*) echo "" ;;
  *"create secret generic"*) echo "apiVersion: v1" ;;
  *"apply "*) cat >/dev/null; echo "SECRET_APPLIED" >> "$MOCK_LOG" ;;
  *) : ;;
esac
MOCK_KUBECTL
chmod +x "$MOCK_BIN"/*

export PATH="$MOCK_BIN:$PATH"
export FDAI_STATE_HOME="$T/home"
export FDAI_SOURCE_PG_HOST="src-pg" FDAI_SOURCE_PG_USER="fdai"
export FDAI_SOURCE_PG_PASSFILE="$T/src.pgpass"
printf 'src-pg:5432:fdai:fdai:srcpw\n' > "$FDAI_SOURCE_PG_PASSFILE"
chmod 600 "$FDAI_SOURCE_PG_PASSFILE"
export FDAI_AZ_RETRY_BASE_DELAY=0 FDAI_FREEZE_INTERVAL=0 FDAI_PG_READY_INTERVAL=0

reset_state() {
  rm -rf "$STATE" "$FDAI_STATE_HOME"
  mkdir -p "$STATE"
  : > "$MOCK_LOG"
}

run_mig() {
  set +e
  bash "$SCRIPT" --resource-group rg-mig --yes "$@" </dev/null >"$T/out.log" 2>&1
  MIG_RC=$?
  set -e
}

echo "[test] 1. bash -n and dry-run"
bash -n "$SCRIPT"
dry="$(bash "$SCRIPT" --resource-group rg-mig --dry-run)"
grep -q "previous_hash" <<<"$dry"
grep -q "PGPASSFILE" <<<"$dry"

echo "[test] 2. Non-interactive live run without --yes fails closed"
reset_state
set +e
bash "$SCRIPT" --resource-group rg-mig </dev/null >/dev/null 2>&1
rc=$?
set -e
[[ "$rc" -eq 2 ]] || fail "non-TTY without --yes must exit 2 (got $rc)"

echo "[test] 3. ACA happy path: all DB-secret holders frozen, cut over, restored; previous_hash verified"
reset_state
run_mig
[[ "$MIG_RC" -eq 0 ]] || { cat "$T/out.log" >&2; fail "happy path exit $MIG_RC"; }
# password never in argv; ARM PUT body via stdin carries it
pw_file="$FDAI_STATE_HOME/migrations/psql-rg-mig-managed.admin.pw"
[[ -f "$pw_file" && "$(stat -c '%a' "$pw_file")" == "600" ]] || fail "generated password must persist 0600 under ~/.fdai/migrations"
pw="$(cat "$pw_file")"
! grep -qF "$pw" "$MOCK_LOG" || fail "admin password leaked into az/pg argv"
jq -e --arg pw "$pw" '.properties.administratorLoginPassword == $pw and .properties.network.publicNetworkAccess == "Enabled"' "$STATE/put_body.json" >/dev/null || fail "PUT body"
! grep -q "AllowAzureServices" "$MOCK_LOG" || fail "AllowAzureServices must be opt-in"
# every holder frozen + restored
for app in ca-fdai-core-krc ca-fdai-executor; do
  grep -q "containerapp revision deactivate -g rg-mig -n ${app} --revision ${app}--rev1" "$MOCK_LOG" || fail "freeze ${app}"
  grep -q "containerapp revision activate -g rg-mig -n ${app} --revision ${app}--rev1" "$MOCK_LOG" || fail "restore ${app}"
done
! grep -q "ca-fdai-unrelated" <(grep "revision deactivate" "$MOCK_LOG") || fail "unrelated app must not be frozen"
grep -q "containerapp job update -g rg-mig -n caj-fdai-canary --cron-expression 0 0 31 2 \*" "$MOCK_LOG" || fail "job freeze"
grep -q "containerapp job update -g rg-mig -n caj-fdai-canary --cron-expression \*/15 \* \* \* \*" "$MOCK_LOG" || fail "job restore"
! grep -q -- "--max-replicas 0" "$MOCK_LOG" || fail "ACA rejects maxReplicas=0; must not be used"
# secrets patched on all holders with the new host
for target in containerApps/ca-fdai-core-krc containerApps/ca-fdai-executor jobs/caj-fdai-canary; do
  grep -F "$target" "$STATE/patches.tsv" | grep -q "psql-rg-mig-managed.postgres.database.azure.com" || fail "cutover ${target}"
done
grep -q "previous_hash" "$STATE/psql.log" || fail "hash-chain query must use previous_hash"
! grep -q "prev_hash" "$STATE/psql.log" || fail "hash-chain query must not use prev_hash"
grep "^source" "$STATE/psql.log" | grep -q "sslmode=require" || fail "source PGSSLMODE default must be require"
marker="$FDAI_STATE_HOME/migrations/rg-mig.psql-rg-mig-managed.cutover.json"
[[ -f "$marker" && "$(stat -c '%a' "$marker")" == "600" ]] || fail "cutover marker"
grep -q "tag update --resource-id .* --tags fdai:migration-cutover-at=" "$MOCK_LOG" || fail "cutover tag"
! grep -q -- "--clean" <(grep PG_RESTORE "$MOCK_LOG") || fail "empty target must not use --clean"

echo "[test] 4. Rerun after cutover is refused (marker) unless --force; DSN host == target also refused"
: > "$MOCK_LOG"
run_mig
[[ "$MIG_RC" -eq 5 ]] || fail "rerun with marker must exit 5 (got $MIG_RC)"
grep -q "already cut over" "$T/out.log"
reset_state
MOCK_DSN_HOST="psql-rg-mig-managed.postgres.database.azure.com" run_mig
[[ "$MIG_RC" -eq 5 ]] || fail "DSN already on target must exit 5 (got $MIG_RC)"
! grep -q "revision deactivate" "$MOCK_LOG" || fail "refused rerun must not freeze workloads"
reset_state
MOCK_PG_EXISTS=1 MOCK_PG_TAG="2026-12-01T00:00:00Z" FDAI_TARGET_PG_PASSWORD_FILE="$FDAI_SOURCE_PG_PASSFILE" run_mig
[[ "$MIG_RC" -eq 5 ]] || fail "target cutover tag must exit 5 (got $MIG_RC)"

echo "[test] 5. Non-empty target requires --force-overwrite-target; pre-restore dump taken first"
reset_state
MOCK_TARGET_TABLES=12 run_mig
[[ "$MIG_RC" -eq 2 ]] || fail "non-empty target without flag must exit 2 (got $MIG_RC)"
! grep -q "PG_RESTORE" "$MOCK_LOG" || fail "must not restore over non-empty target"
reset_state
MOCK_TARGET_TABLES=12 run_mig --force-overwrite-target
[[ "$MIG_RC" -eq 0 ]] || { cat "$T/out.log" >&2; fail "force-overwrite exit $MIG_RC"; }
ls "$FDAI_STATE_HOME"/migrations/psql-rg-mig-managed.pre-restore.*.dump >/dev/null 2>&1 || fail "pre-restore dump"
grep PG_RESTORE "$MOCK_LOG" | grep -q -- "--clean --if-exists" || fail "forced overwrite uses --clean"
jq -e '.pitr_restore_point | test("^[0-9]{4}-")' "$FDAI_STATE_HOME"/migrations/rg-mig.psql-rg-mig-managed.*.journal.json >/dev/null || fail "PITR journal"

echo "[test] 6. Missing audit_log columns fails (not 'verified') and restores all frozen holders"
reset_state
MOCK_AUDIT_SCHEMA=missing_columns run_mig
[[ "$MIG_RC" -eq 1 ]] || fail "missing columns must exit 1 (got $MIG_RC)"
grep -q "missing_columns" "$T/out.log"
grep -q "revision activate -g rg-mig -n ca-fdai-core-krc" "$MOCK_LOG" || fail "restore after failure"
[[ ! -f "$STATE/patches.tsv" ]] || fail "no secret cutover after failed verification"

echo "[test] 7. Broken hash chain on target aborts cutover"
reset_state
MOCK_DST_CHAIN="3|beef" run_mig
[[ "$MIG_RC" -eq 1 ]] || fail "chain break must exit 1 (got $MIG_RC)"
grep -q "3 broken link" "$T/out.log"

echo "[test] 8. Private network mode: publicNetworkAccess Disabled + Private Endpoint, no temp firewall"
reset_state
MOCK_PRIVATE=1 run_mig
[[ "$MIG_RC" -eq 0 ]] || { cat "$T/out.log" >&2; fail "private exit $MIG_RC"; }
jq -e '.properties.network.publicNetworkAccess == "Disabled"' "$STATE/put_body.json" >/dev/null || fail "private PG must disable public access"
grep -q "network private-endpoint create -g rg-mig -n pep-psql-rg-mig-managed-pg" "$MOCK_LOG" || fail "private endpoint"
grep -q "privatelink.postgres.database.azure.com" "$MOCK_LOG" || fail "private DNS zone"
! grep -q "temp-migrate" "$MOCK_LOG" || fail "no public temp firewall in private mode"

echo "[test] 9. AKS: every Deployment/CronJob consuming fdai-db-secret is frozen, cut over, and restored"
reset_state
set +e
bash "$SCRIPT" --resource-group rg-mig --runtime aks --yes </dev/null >"$T/out.log" 2>&1
rc=$?
set -e
[[ "$rc" -eq 0 ]] || { cat "$T/out.log" >&2; fail "aks exit $rc"; }
grep -q "aks list -g rg-mig" "$MOCK_LOG" || fail "AKS cluster auto-detect"
grep -q "KUBECTL: -n fdai scale deployment/fdai-core-control-plane --replicas=0" "$MOCK_LOG" || fail "freeze core"
grep -q "KUBECTL: -n fdai scale deployment/fdai-document-ingestion-api --replicas=0" "$MOCK_LOG" || fail "freeze ingestion"
grep -q "KUBECTL: -n fdai scale deployment/fdai-core-control-plane --replicas=2" "$MOCK_LOG" || fail "restore core replicas"
grep -q "KUBECTL: -n fdai scale deployment/fdai-document-ingestion-api --replicas=0" "$MOCK_LOG" || fail "minReplicas 0 preserved"
grep -q 'patch cronjob/fdai-canary --type merge -p {"spec":{"suspend":true}}' "$MOCK_LOG" || fail "suspend cronjob"
grep -q 'patch cronjob/fdai-canary --type merge -p {"spec":{"suspend":false}}' "$MOCK_LOG" || fail "unsuspend cronjob"
! grep -q "fdai-unrelated" "$MOCK_LOG" || fail "unrelated deployment touched"
grep -q "SECRET_APPLIED" "$MOCK_LOG" || fail "secret cutover"

echo "[test] 10. ACA with Key Vault: the vault gets the new URL and every app keeps its reference"
reset_state
MOCK_KV=1 run_mig
[[ "$MIG_RC" -eq 0 ]] || { cat "$T/out.log" >&2; fail "key vault aca exit $MIG_RC"; }
[[ "$(cat "$STATE/vault_writes")" == "postgresql://fdaiadmin:***@psql-rg-mig-managed.postgres.database.azure.com:5432/fdai?sslmode=require" ]] || fail "vault value"
[[ "$(wc -l < "$STATE/kv_patches.tsv")" -eq 3 && ! -f "$STATE/patches.tsv" ]] || fail "2 apps and 1 job are updated by reference"
cut -f2 "$STATE/kv_patches.tsv" | jq -es 'all(.[].properties.configuration.secrets[]; .keyVaultUrl != null and (has("value") | not))' >/dev/null || fail "a reference became a stored value"
! grep -q "fdai:old@" "$MOCK_LOG" || fail "database URL in arguments"

echo "[test] 11. ACA with Key Vault: a failed cutover puts the old URL back"
reset_state
MOCK_KV=1 MOCK_KV_PATCH_FAIL=ca-fdai-executor run_mig
[[ "$MIG_RC" -eq 1 ]] || fail "failed cutover must exit 1 (got $MIG_RC)"
[[ "$(tail -n 1 "$STATE/vault_writes")" == "postgresql://fdai:***@ca-fdai-postgres:5432/fdai" ]] || fail "old URL is not back in the vault"
[[ "$(grep -c 'containerApps/ca-fdai-core-krc' "$STATE/kv_patches.tsv")" -eq 2 ]] || fail "the first app must read the old URL again"
grep -q "revision activate -g rg-mig -n ca-fdai-core-krc" "$MOCK_LOG" || fail "apps restored"

echo "[test] 12. AKS with Key Vault: the vault gets the new URL and the filled Secrets are refreshed"
reset_state
MOCK_KV=1 run_mig --runtime aks
[[ "$MIG_RC" -eq 0 ]] || { cat "$T/out.log" >&2; fail "key vault aks exit $MIG_RC"; }
grep -q "@psql-rg-mig-managed" "$STATE/vault_writes" || fail "vault value"
grep -q "delete secret fdai-kv-core" "$MOCK_LOG" && grep -q "delete secret fdai-kv-executor" "$MOCK_LOG" || fail "filled Secrets are refreshed"
! grep -q "SECRET_APPLIED" "$MOCK_LOG" || fail "fdai-db-secret must not come back"

echo "[test] PASS: all migrate-db-to-managed mocked live-path checks passed."
