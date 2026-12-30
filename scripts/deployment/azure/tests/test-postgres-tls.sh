#!/usr/bin/env bash
# TLS of the self-hosted PostgreSQL: certificate helpers, CA mounts, and the real server start commands.
#
# The live checks start the database the way Container Apps and AKS start it, in throwaway containers.
# They need Docker; set FDAI_SKIP_PG_MIGRATION_TEST=1 to skip them.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)"
SD="$ROOT/scripts/deployment/azure"
DEPLOY="$SD/deploy-console-azure.sh"
WORK="$(mktemp -d)"
export TMPDIR="$WORK/tmp"
mkdir -p "$TMPDIR" "$WORK/bin"
PREFIX="fdai-pg-tls-test-$$"
# shellcheck disable=SC2329
cleanup() {
  if [[ "${LIVE:-0}" -eq 1 ]]; then
    docker rm -f -v "$PREFIX-aca" "$PREFIX-aks" "$PREFIX-old" "$PREFIX-plain" >/dev/null 2>&1 || true
    docker volume rm "$PREFIX-data" >/dev/null 2>&1 || true
    docker network rm "$PREFIX" >/dev/null 2>&1 || true
  fi
  rm -rf "$WORK"
}
trap cleanup EXIT
fail() { echo "FAIL: $*" >&2; exit 1; }
# shellcheck source=../lib/az-common.sh
source "$SD/lib/az-common.sh"
# shellcheck source=../lib/key-vault.sh
source "$SD/lib/key-vault.sh"
# The text of one function of a script
function_of() { sed -n "/^$2() {/,/^}/p" "$1"; }

# --- 1. certificate -----------------------------------------------------------------------------
HOST="ca-fdai-postgres"
PEM="$(fdai_pg_tls_generate "$HOST")"
OTHER="$(fdai_pg_tls_generate "$HOST")"
CA="$(fdai_pg_tls_ca "$PEM")"
[[ "$(grep -c 'PRIVATE KEY-----' <<<"$PEM")" -eq 2 ]] || fail "the bundle must hold exactly one key"
[[ "$(grep -c 'BEGIN CERT' <<<"$CA")" -eq 1 && "$CA" != *"PRIVATE KEY"* ]] || fail "clients must get one certificate and no key"
fdai_pg_tls_usable "$PEM" "$HOST" || fail "a new bundle must be usable"
! fdai_pg_tls_usable "$PEM" other-host || fail "wrong host"
! fdai_pg_tls_usable "" "$HOST" || fail "empty bundle"
! fdai_pg_tls_usable "$CA" "$HOST" || fail "CA only"
! fdai_pg_tls_usable "$(sed '/BEGIN CERT/,$d' <<<"$OTHER"; sed -n '/BEGIN CERT/,$p' <<<"$PEM")" "$HOST" || fail "key of another certificate"
! fdai_pg_tls_usable "$(sed '/END CERT/q' <<<"$PEM"; fdai_pg_tls_ca "$OTHER")" "$HOST" || fail "certificate of another CA"
expiring="$(eval "$(declare -f fdai_pg_tls_generate | sed 's/3650/80/; s/3649/79/')"; fdai_pg_tls_generate "$HOST")"
! fdai_pg_tls_usable "$expiring" "$HOST" || fail "a certificate that ends soon must be replaced"
[[ -z "$(ls -A "$TMPDIR")" ]] || fail "key files stay in the temporary directory"
[[ "$(fdai_pg_tls_dsn u p "$HOST" d)" == "postgresql://u:p@$HOST:5432/d?sslmode=verify-full&sslrootcert=/etc/fdai/pg-ca/ca.crt" ]] || fail "database URL"

# --- 2. scripts ---------------------------------------------------------------------------------
if grep -nE 'sslmode=(disable|allow|prefer)' "$SD"/*.sh "$SD"/lib/*.sh "$ROOT"/deploy_rs/*.yaml; then
  fail "a deployment script connects to PostgreSQL without TLS"
fi

# --- 3. CA mounts -------------------------------------------------------------------------------
app='{"properties":{"configuration":{"secrets":[{"name":"x","value":"1"}]},"template":{"containers":[{"name":"a","env":[{"name":"Z","value":"1"}]},{"name":"sidecar"}]}}}'
once="$(fdai_pg_tls_aca_mount "$CA" <<<"$app")"
[[ "$(fdai_pg_tls_aca_mount "$CA" <<<"$once")" == "$once" ]] || fail "a second mount changes the app"
[[ "$(fdai_pg_tls_aca_mount "" <<<"$app")" == "$app" ]] || fail "a managed database needs no CA"
jq -e --arg ca "$CA" '.properties.configuration.secrets == [{name:"x",value:"1"},{name:"fdai-postgres-ca",value:$ca}]
  and (.properties.template.containers[1] | has("volumeMounts") | not)' <<<"$once" >/dev/null || fail "ACA mount"
fdai_pg_tls_aca_has_ca "$CA" "$once" || fail "current CA"
! fdai_pg_tls_aca_has_ca "$(fdai_pg_tls_ca "$OTHER")" "$once" || fail "old CA"
! fdai_pg_tls_aca_has_ca "$CA" "$app" || fail "no CA"

# --- 4. Apps of expand-enterprise-topology.sh get the CA before the database URL changes -----------
cat > "$WORK/bin/az" <<'MOCK'
#!/usr/bin/env bash
uri=""; while [[ $# -gt 0 ]]; do [[ "$1" == --uri ]] && uri="$2"; [[ "$1" == --body ]] && body="${2#@}"; [[ "$1" == --method ]] && method="$2"; shift; done
[[ "$uri" == *caj-fdai-canary* || "$uri" == *ca-fdai-executor* ]] || { echo '(ResourceNotFound) was not found' >&2; exit 3; }
if [[ "$uri" == *listSecrets* ]]; then echo '[{"name":"kv","keyVaultUrl":"https://v/secrets/kv","identity":"i","value":"leak"},{"name":"plain","value":"keep"}]'
elif [[ "$method" == PATCH ]]; then n="${uri##*/}"; cp "$body" "$MOCK_OUT/${n%%\?*}.json"
else cat "$MOCK_OUT/${uri##*/}.get" 2>/dev/null || echo '{"properties":{"configuration":{"secrets":[{"name":"kv"}]},"template":{"revisionSuffix":"r1","containers":[{"name":"a","image":"i","env":[]}]}}}'; fi
MOCK
cat > "$WORK/bin/kubectl" <<'MOCK'
#!/usr/bin/env bash
case "$*" in
  *"get deployment/fdai-isolated-executor"*) echo '{"kind":"Deployment","metadata":{"resourceVersion":"7"},"spec":{"template":{"spec":{"containers":[{"name":"a"}]}}}}' ;;
  *"get cronjob/fdai-canary"*) echo '{"kind":"CronJob","spec":{"jobTemplate":{"spec":{"template":{"spec":{"containers":[{"name":"a"}]}}}}}}' ;;
  *" get "*) ;;
  *"replace -f -") cat >> "$MOCK_OUT/replaced" ;;
  *) echo "unexpected kubectl $*" >&2; exit 1 ;;
esac
MOCK
chmod +x "$WORK/bin/az" "$WORK/bin/kubectl"
mkdir -p "$WORK/out"
(
  export PATH="$WORK/bin:$PATH" MOCK_OUT="$WORK/out" FDAI_AZ_RETRY_ATTEMPTS=1
  # shellcheck disable=SC2034
  SUB_ID=s RG=rg ARM_ENDPOINT=https://arm K8S_NAMESPACE=fdai PG_CA_PEM="$CA"
  eval "$(grep -E '^ENTERPRISE_A(CA|KS)_WORKLOADS=' "$DEPLOY")"
  eval "$(function_of "$DEPLOY" mount_pg_ca_on_enterprise_aca)"
  eval "$(function_of "$DEPLOY" mount_pg_ca_on_enterprise_aks)"
  mount_pg_ca_on_enterprise_aca && mount_pg_ca_on_enterprise_aks
) > "$WORK/log" 2>&1 || fail "enterprise workloads: $(cat "$WORK/log")"
for n in ca-fdai-executor caj-fdai-canary; do
  jq -e '(.properties.configuration.secrets | map(.name) == ["kv","plain","fdai-postgres-ca"] and (.[0] | has("value") | not) and .[1].value == "keep")
    and (.properties.template | has("revisionSuffix") | not) and .properties.template.containers[0].image == "i"
    and .properties.template.containers[0].volumeMounts[0].mountPath == "/etc/fdai/pg-ca"' "$WORK/out/$n.json" >/dev/null || fail "ACA $n"
done
[[ "$(jq -s '[.[] | .. | objects | select(.mountPath? == "/etc/fdai/pg-ca")] | length' "$WORK/out/replaced")" -eq 2 ]] || fail "AKS workloads"

# After the URL is stored, every enterprise workload starts once more, and only once.
jq -c '.' "$WORK/out/ca-fdai-executor.json" > "$WORK/out/ca-fdai-executor?api-version=2025-01-01.get"
rm -f "$WORK/out/ca-fdai-executor.json" "$WORK/out/caj-fdai-canary.json" "$WORK/out/replaced"
cat > "$WORK/enterprise.sh" <<'RUN'
set -euo pipefail
source "$SD/lib/az-common.sh"; source "$SD/lib/key-vault.sh"
SUB_ID=s RG=rg ARM_ENDPOINT=https://arm K8S_NAMESPACE=fdai PG_CA_PEM="$CA"
eval "$(grep -E '^ENTERPRISE_A(CA|KS)_WORKLOADS=' "$DEPLOY")"
for f in mount_pg_ca_on_enterprise_aca refresh_enterprise_aks_pg_clients; do eval "$(sed -n "/^$f() {/,/^}/p" "$DEPLOY")"; done
fdai_kv_aks_drop_stale_secret() { echo "stale-check $2"; }
fdai_kv_aks_rollout() { echo "rollout $2"; }
"$@"
RUN
export SD DEPLOY CA
PATH="$WORK/bin:$PATH" MOCK_OUT="$WORK/out" FDAI_AZ_RETRY_ATTEMPTS=1 bash "$WORK/enterprise.sh" mount_pg_ca_on_enterprise_aca >/dev/null
[[ ! -f "$WORK/out/ca-fdai-executor.json" ]] || fail "an app with the CA is changed again before the URL is stored"
PATH="$WORK/bin:$PATH" MOCK_OUT="$WORK/out" FDAI_AZ_RETRY_ATTEMPTS=1 bash "$WORK/enterprise.sh" mount_pg_ca_on_enterprise_aca mark >/dev/null
fdai_pg_tls_aca_client_marked "$(cat "$WORK/out/ca-fdai-executor.json")" || fail "ACA client mark"
mv "$WORK/out/ca-fdai-executor.json" "$WORK/out/ca-fdai-executor?api-version=2025-01-01.get"
PATH="$WORK/bin:$PATH" MOCK_OUT="$WORK/out" FDAI_AZ_RETRY_ATTEMPTS=1 bash "$WORK/enterprise.sh" mount_pg_ca_on_enterprise_aca mark >/dev/null
[[ ! -f "$WORK/out/ca-fdai-executor.json" ]] || fail "a marked ACA client starts again"
out="$(PATH="$WORK/bin:$PATH" MOCK_OUT="$WORK/out" bash "$WORK/enterprise.sh" refresh_enterprise_aks_pg_clients KEY value)"
[[ "$out" == *"stale-check fdai-kv-executor"*"stale-check fdai-kv-ingestion"*"rollout deployment/fdai-isolated-executor"* && "$out" != *"rollout cronjob"* ]] || fail "AKS client restart: $out"
[[ "$(jq -s '[.[] | .. | objects | select(."fdai.io/pg-client"? == "verify-full")] | length' "$WORK/out/replaced")" -eq 2 ]] || fail "AKS client mark"

# The database refuses connections without TLS only after the clients have the TLS URL, on every path that ends well.
awk '/^ *mount_pg_ca_on_enterprise_aca mark$/ || /^refresh_enterprise_aks_pg_clients / { ready++ } /^ *require_pg_tls_a(ca|ks) \|\| exit 1$/ { if (!ready) exit 1; n++ }
  /^ *emit_deploy_complete / { ends++; if (n < ends) exit 1 } END { exit !(n == 3 && ends == 3) }' "$DEPLOY" || fail "an installation can end without the TLS requirement"

# The CA has to be in place before the new URL is stored. Azure Container Apps and AKS each do it once.
awk '/^ *mount_pg_ca_on_enterprise_a(ca|ks)$/ { ready = 1 } /fdai_kv_put_secret fdai-database-url/ { if (!ready) exit 1; ready = 0; n++ } END { exit n != 2 }' "$DEPLOY" \
  || fail "the database URL is stored before the enterprise workloads have the CA"

# --- 5. The updater gives its migration job the CA -------------------------------------------------
cat > "$WORK/bin/kubectl" <<'MOCK'
#!/usr/bin/env bash
case "$*" in
  *"get configmap fdai-postgres-ca"*) [[ -z "${MOCK_CA:-}" ]] || jq -cn --arg ca "$MOCK_CA" '{data:{"ca.crt":$ca}}' ;;
  *"get job"*) [[ ! -f "$MOCK_OUT/job.yaml" ]] || echo '{"status":{"succeeded":1}}' ;;
  *"apply -f -") cat > "$MOCK_OUT/job.yaml" ;;
esac
MOCK
if command -v kubectl >/dev/null 2>&1; then REAL_KUBECTL="$(command -v kubectl)"; else REAL_KUBECTL=""; fi
for ca in "" "$CA"; do
  rm -f "$WORK/out/job.yaml"
  (
    export PATH="$WORK/bin:$PATH" MOCK_OUT="$WORK/out" MOCK_CA="$ca"
    # shellcheck disable=SC2034
    K8S_NAMESPACE=fdai FDAI_MIGRATION_POLL_INTERVAL=0
    aks_db_secret_name() { printf fdai-kv-core; }
    ACCEPT_DATABASE_CHANGES=0 WITHOUT_DATABASE_BACKUP=0
    # shellcheck source=/dev/null
    source "$SD/lib/database-guard.sh"
    # shellcheck source=/dev/null
    source "$SD/lib/database-update.sh"
    finish_database_job() { :; }
    eval "$(function_of "$SD/update-console-azure.sh" run_aks_migration_job)"
    run_aks_migration_job image:1 update
  ) > "$WORK/log" 2>&1 || fail "AKS migration job: $(cat "$WORK/log")"
  [[ -n "$ca" ]] && want=1 || want=0
  [[ "$(grep -c 'mountPath: /etc/fdai/pg-ca' "$WORK/out/job.yaml" || true)" -eq "$want" ]] || fail "AKS migration job CA mount (want $want)"
  if [[ -n "$REAL_KUBECTL" ]]; then
    "$REAL_KUBECTL" set image --local -f "$WORK/out/job.yaml" pg-migrator=x -o json \
      | jq -e --argjson want "$want" '(.spec.template.spec.volumes // [] | length) == $want
          and (.spec.template.spec.containers[0].volumeMounts // [] | length) == $want' >/dev/null || fail "AKS migration job manifest"
  fi
done

if [[ "${FDAI_SKIP_PG_MIGRATION_TEST:-0}" == "1" ]] || ! docker info >/dev/null 2>&1; then
  echo "SKIP: live PostgreSQL TLS checks (Docker is not available)"
  echo "PASS: self-hosted PostgreSQL TLS (static)"
  exit 0
fi

# --- 6. The real server start commands -----------------------------------------------------------
LIVE=1
IMG="$FDAI_PGVECTOR_PINNED_IMAGE"
docker image inspect "$IMG" >/dev/null 2>&1 || docker pull -q "$IMG" >/dev/null
docker network create "$PREFIX" >/dev/null
printf '%s\n' "$CA" > "$WORK/ca.crt"
fdai_pg_tls_ca "$OTHER" > "$WORK/other-ca.crt"
chmod 755 "$WORK"; chmod 644 "$WORK"/*.crt

# query <host> <CA file> [<sslmode>] : prints t when the connection is encrypted
query() {
  docker run --rm --network "$PREFIX" -v "$WORK/$2:/etc/fdai/pg-ca/ca.crt:ro" --entrypoint psql "$IMG" \
    "postgresql://fdaiadmin:pw-test@$1:5432/fdai?sslmode=${3:-verify-full}&sslrootcert=/etc/fdai/pg-ca/ca.crt" \
    -tAc 'SELECT ssl FROM pg_stat_ssl WHERE pid = pg_backend_pid()' 2>&1
}
# The first start of the image runs a temporary server that listens only on its socket.
wait_ready() {
  for _ in $(seq 1 60); do
    docker exec "$1" pg_isready -h 127.0.0.1 -q -U fdaiadmin 2>/dev/null && return 0
    sleep 0.5
  done
  docker logs "$1" >&2; fail "$1 did not start"
}

# 6a. A data directory from before TLS, then the Container Apps command on the same data (upgrade).
docker volume create "$PREFIX-data" >/dev/null
aca_env=(-e POSTGRES_USER=fdaiadmin -e POSTGRES_PASSWORD=pw-test -e POSTGRES_DB=fdai -e PGDATA=/var/lib/postgresql/data/pgdata -v "$PREFIX-data:/var/lib/postgresql/data")
docker run -d --name "$PREFIX-old" "${aca_env[@]}" "$IMG" >/dev/null
wait_ready "$PREFIX-old"
docker stop "$PREFIX-old" >/dev/null
eval "$(sed -n 's/^ *\(PG_STARTUP_WRAPPER=\)/\1/p' "$DEPLOY")"
docker run -d --name "$PREFIX-aca" --network "$PREFIX" --network-alias "$HOST" --network-alias wrong-name "${aca_env[@]}" \
  -e FDAI_PG_SERVER_TLS="$PEM" --entrypoint /bin/sh "$IMG" -c "$PG_STARTUP_WRAPPER" >/dev/null

# 6b. The AKS command: no root, read-only root file system, new data directory.
if [[ -n "$REAL_KUBECTL" ]]; then
  awk '/^---$/ { doc = ""; next } { doc = doc $0 "\n" } END { printf "%s", doc }' "$ROOT/deploy_rs/k8s-postgres-statefulset.yaml" > "$WORK/sts.yaml"
  # Only a changed image makes kubectl print the manifest.
  "$REAL_KUBECTL" set image --local -f "$WORK/sts.yaml" postgres=x -o json > "$WORK/sts.json"
  mapfile -d '' -t aks_cmd < <(jq -j '.spec.template.spec.containers[0] | (.command[1:] + .args)[] | . + "\u0000"' "$WORK/sts.json")
  [[ "${#aks_cmd[@]}" -gt 3 ]] || fail "no start command in the AKS manifest"
  docker run -d --name "$PREFIX-aks" --network "$PREFIX" --network-alias "$HOST-aks" --user 999:999 --read-only --cap-drop ALL \
    --tmpfs /tmp:uid=999,gid=999 --tmpfs /var/run/postgresql:uid=999,gid=999 --tmpfs /var/lib/postgresql/data:uid=999,gid=999 \
    -e POSTGRES_USER=fdaiadmin -e POSTGRES_PASSWORD=pw-test -e POSTGRES_DB=fdai -e PGDATA=/var/lib/postgresql/data/pgdata \
    -e FDAI_PG_SERVER_TLS="$(fdai_pg_tls_generate "$HOST-aks" | tee "$WORK/aks.pem")" \
    --entrypoint /bin/sh "$IMG" "${aks_cmd[@]}" >/dev/null
  fdai_pg_tls_ca "$(cat "$WORK/aks.pem")" > "$WORK/aks-ca.crt"; chmod 644 "$WORK/aks-ca.crt"
  wait_ready "$PREFIX-aks"
  [[ "$(query "$HOST-aks" aks-ca.crt)" == t ]] || fail "AKS: $(query "$HOST-aks" aks-ca.crt)"
fi

wait_ready "$PREFIX-aca"
[[ "$(query "$HOST" ca.crt)" == t ]] || fail "ACA: $(query "$HOST" ca.crt)"
out="$(query "$HOST" other-ca.crt)" && fail "a server with another CA was accepted"
[[ "$out" == *"certificate verify failed"* ]] || fail "other CA: $out"
out="$(query wrong-name ca.crt)" && fail "a server with another name was accepted"
[[ "$out" == *"does not match host name"* ]] || fail "other name: $out"
key_files() { docker exec "$1" sh -c 'stat -c "%a %U" /tmp/fdai-pg-tls.*/server.pem'; }
[[ "$(key_files "$PREFIX-aca")" == "600 postgres" ]] || fail "the key file is readable by others"
server_env="$(docker exec "$PREFIX-aca" psql -U fdaiadmin -d fdai -qtA \
  -c 'CREATE TEMP TABLE e (l text)' -c "COPY e FROM PROGRAM 'env | cut -d= -f1'" -c 'SELECT l FROM e')"
grep -qx PGDATA <<<"$server_env" || fail "could not read the server environment"
! grep -qx FDAI_PG_SERVER_TLS <<<"$server_env" || fail "the key stays in the server environment"
# --- 7. The database refuses connections without TLS once no client uses them ------------------------
fdai_pg_tls_require_script > "$WORK/require.sh"; chmod 644 "$WORK/require.sh"
# require_aca <tries> : what the Container Apps job does
require_aca() {
  docker run --rm --network "$PREFIX" -v "$WORK/ca.crt:/etc/fdai/pg-ca/ca.crt:ro" -v "$WORK/require.sh:/require.sh:ro" \
    -e PGHOST="$HOST" -e FDAI_PG_CHECK_HOST="$HOST" -e PGUSER=fdaiadmin -e PGDATABASE=fdai -e PGPASSWORD=pw-test \
    -e PGSSLMODE=verify-full -e PGSSLROOTCERT=/etc/fdai/pg-ca/ca.crt -e FDAI_PG_WAIT_TRIES="$1" --entrypoint /bin/sh "$IMG" /require.sh 2>&1
}
rules() { docker exec "$1" sh -c 'grep -vE "^[[:space:]]*(#|$)" "$PGDATA/pg_hba.conf"'; }
[[ "$(query "$HOST" ca.crt disable)" == f ]] || fail "an upgrade must accept clients without TLS first"
before="$(rules "$PREFIX-aca")"
docker run -d --name "$PREFIX-plain" --network "$PREFIX" --entrypoint psql "$IMG" \
  "postgresql://fdaiadmin:pw-test@$HOST:5432/fdai?sslmode=disable&application_name=old-app" -c 'SELECT pg_sleep(600)' >/dev/null
for _ in $(seq 1 40); do
  [[ "$(docker exec "$PREFIX-aca" psql -U fdaiadmin -d fdai -tAc "SELECT count(*) FROM pg_stat_activity WHERE application_name = 'old-app'")" == 1 ]] && break
  sleep 0.25
done
rc=0; out="$(require_aca 1)" || rc=$?
[[ "$rc" -eq 10 && "$out" == "FDAI_PG_TLS=waiting old-app(fdaiadmin)" ]] || fail "an old client must stop the change (rc=$rc): $out"
[[ "$(rules "$PREFIX-aca")" == "$before" ]] || fail "the rules changed while an old client was connected"
docker rm -f "$PREFIX-plain" >/dev/null
docker exec "$PREFIX-aca" psql -U fdaiadmin -d fdai -qtAc "SELECT pg_terminate_backend(pid, 5000) FROM pg_stat_activity WHERE application_name = 'old-app'" >/dev/null
for i in 1 2; do
  rc=0; out="$(require_aca 2)" || rc=$?
  [[ "$rc" -eq 0 && "$out" == "FDAI_PG_TLS=required" ]] || fail "TLS requirement, run $i (rc=$rc): $out"
done
[[ "$(rules "$PREFIX-aca")" == "$(sed -E '/127\.0\.0\.1|::1/! s/^host /hostssl /' <<<"$before")" ]] || fail "unexpected rules: $(rules "$PREFIX-aca")"
out="$(query "$HOST" ca.crt disable)" && fail "a connection without TLS was accepted"
[[ "$out" == *"no encryption"* ]] || fail "refusal without TLS: $out"
if [[ -n "$REAL_KUBECTL" ]]; then
  # A rule that an operator added, and the command line that require_pg_tls_aks sends to the pod.
  docker exec "$PREFIX-aks" sh -c 'printf "hostnossl all all 10.0.0.0/8 trust\nhost fdai reader samenet md5\n" >> "$PGDATA/pg_hba.conf"'
  mkdir -p "$WORK/kbin"
  printf '#!/usr/bin/env bash\nwhile [[ "$1" != -- ]]; do shift; done; shift\nexec docker exec -i "%s" "$@"\n' "$PREFIX-aks" > "$WORK/kbin/kubectl"; chmod +x "$WORK/kbin/kubectl"
  for i in 1 2; do
    (
      # shellcheck disable=SC2034
      PATH="$WORK/kbin:$PATH" K8S_NAMESPACE=fdai PG_USER=fdaiadmin PG_DB=fdai PG_CA_PEM="$CA"
      eval "$(function_of "$DEPLOY" report_pg_tls_required)"; eval "$(function_of "$DEPLOY" require_pg_tls_aks)"
      require_pg_tls_aks
    ) > "$WORK/log" 2>&1 || fail "AKS TLS requirement, run $i: $(cat "$WORK/log")"
    grep -q 'refuses connections without TLS (verified)' "$WORK/log" || fail "AKS TLS requirement, run $i: $(cat "$WORK/log")"
  done
  [[ "$(rules "$PREFIX-aks")" == *"hostssl fdai reader samenet md5"* && "$(rules "$PREFIX-aks")" != *hostnossl* ]] || fail "operator rules: $(rules "$PREFIX-aks")"
  out="$(query "$HOST-aks" aks-ca.crt disable)" && fail "AKS: a connection without TLS was accepted"
  [[ "$(query "$HOST-aks" aks-ca.crt)" == t ]] || fail "AKS: TLS after the change"
  # Rules that PostgreSQL cannot read are never activated.
  docker exec "$PREFIX-aks" sh -c 'sed -i "s/^hostssl /host /" "$PGDATA/pg_hba.conf"; echo "host all all not-a-rule" >> "$PGDATA/pg_hba.conf"'
  before="$(rules "$PREFIX-aks")"
  rc=0; docker exec -i -e PGUSER=fdaiadmin -e PGDATABASE=fdai -e FDAI_PG_CHECK_HOST=127.0.0.1 "$PREFIX-aks" /bin/sh -s < "$WORK/require.sh" >"$WORK/log" 2>&1 || rc=$?
  [[ "$rc" -eq 1 && "$(rules "$PREFIX-aks")" == "$before" ]] || fail "an unreadable file was changed (rc=$rc): $(cat "$WORK/log")"
fi

# Container Apps restarts a container with the same command.
docker restart -t 5 "$PREFIX-aca" >/dev/null
wait_ready "$PREFIX-aca"
[[ "$(query "$HOST" ca.crt)" == t ]] || fail "TLS after a restart"
out="$(query "$HOST" ca.crt disable)" && fail "a restart accepts connections without TLS again"
[[ "$(key_files "$PREFIX-aca" | wc -l)" -eq 1 ]] || fail "a restart leaves the old key file"

echo "PASS: self-hosted PostgreSQL TLS"
