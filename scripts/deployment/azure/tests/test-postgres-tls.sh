#!/usr/bin/env bash
# TLS of the self-hosted PostgreSQL: certificate helpers, CA mounts, and the real server start commands.
#
# The live checks start the database the way Container Apps and AKS start it, in throwaway containers.
# They need Docker; set FDAI_SKIP_PG_MIGRATION_TEST=1 to skip them.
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
    docker rm -f -v "$PREFIX-aca" "$PREFIX-aks" "$PREFIX-old" >/dev/null 2>&1 || true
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
    eval "$(function_of "$SD/update-console-azure.sh" run_aks_migration_job)"
    run_aks_migration_job image:1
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
IMG="$(sed -nE 's/^PGVECTOR_PINNED_IMAGE="([^"]+)"/\1/p' "$DEPLOY")"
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
# Container Apps restarts a container with the same command.
docker restart -t 5 "$PREFIX-aca" >/dev/null
wait_ready "$PREFIX-aca"
[[ "$(query "$HOST" ca.crt)" == t ]] || fail "TLS after a restart"
[[ "$(key_files "$PREFIX-aca" | wc -l)" -eq 1 ]] || fail "a restart leaves the old key file"

echo "PASS: self-hosted PostgreSQL TLS"
