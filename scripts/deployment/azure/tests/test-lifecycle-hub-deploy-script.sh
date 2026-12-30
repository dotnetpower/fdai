#!/usr/bin/env bash
# Offline regression suite for Lifecycle Hub / Lifecycle Agent infrastructure scripts
# (PATH-shimmed fake `az`/`kubectl`; zero live Azure or network calls).
#
# Covers: single replica in managed-PG mode, no --admin-password argv, Key Vault secrets
# created only when absent (never overwritten, fail closed on read errors), PKCS#8 v2
# signing key format, ARM probes, no `latest` image default, digest-pinned deploys, Agent
# /state persistence + probes + narrowed RBAC, and the release manifest agent digest.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)"
AZ_DIR="$ROOT/scripts/deployment/azure"
HUB_SH="$AZ_DIR/deploy-lifecycle-hub-azure.sh"
LIC_SH="$AZ_DIR/console-installation-licensing.sh"
PUB_SH="$AZ_DIR/publish-console-release.sh"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

PASS=0
fail() { echo "FAIL: $*" >&2; exit 1; }
ok() { PASS=$((PASS + 1)); echo "PASS: $*"; }

# Extract top-level function definitions from a script without executing it.
extract_fn() {
  local file="$1" name="$2"
  awk -v n="$name" '
    $0 ~ "^" n "\\(\\) \\{" { on = 1 }
    on { print }
    on && /^}/ { exit }
  ' "$file"
}

# --------------------------------------------------------------------------
echo "[test] 1. Syntax"
bash -n "$HUB_SH" && bash -n "$LIC_SH" && bash -n "$PUB_SH" || fail "bash -n"
ok "bash -n clean for hub, licensing, and publish scripts"

# --------------------------------------------------------------------------
echo "[test] 2. Static invariants (hub script)"
code_only="$(grep -v '^[[:space:]]*#' "$HUB_SH")"
grep -Fq 'MAX_REPLICAS="2"' <<<"$code_only" && fail "managed-PG must not scale to 2 replicas before CAS"
[[ "$(grep -c 'MAX_REPLICAS="1"' <<<"$code_only")" -ge 3 ]] || fail "MAX_REPLICAS=1 expected in default + both PG paths"
grep -Fq 'compare-and-swap (CAS)' "$HUB_SH" || fail "MAX_REPLICAS comment must reference CAS work"
ok "managed-PG mode pinned to one replica with CAS reference"

grep -Eq -- '--admin-password' <<<"$code_only" && fail "--admin-password must never appear in argv"
grep -Eq -- 'flexible-server (create|update)[^|]*admin' <<<"$code_only" && fail "PG admin secret passed to az CLI"
ok "no PostgreSQL admin password in az argv"

grep -Fq 'FDAI_RELEASE_VERSION:-latest' "$HUB_SH" && fail "IMAGE_TAG must not default to latest"
grep -Fq 'IMAGE_TAG="${FDAI_RELEASE_VERSION:-}"' "$HUB_SH" || fail "IMAGE_TAG default must be empty (git SHA)"
grep -Fq 'HUB_TAG_REUSABLE" -eq 1 ]] && acr_has_tag' "$HUB_SH" || fail "tag reuse must be gated on HEAD SHA"
grep -Fq 'resolve_hub_image_digest_ref "$ACR_LOGIN" "fdai-lifecycle-hub"' "$HUB_SH" || fail "hub must deploy by digest"
ok "no latest default; tag reuse gated; digest deploy"

grep -Fq 'secrets: ($secrets + $kvSecrets)' "$HUB_SH" || fail "ARM body must merge Key Vault secret refs"
grep -Fq 'probes: $probes' "$HUB_SH" || fail "ARM body must include probes"
grep -Fq 'FDAI_LIFECYCLE_HUB_SIGNING_KEY_PKCS8_B64=secretref:fdai-hub-signing-key' "$HUB_SH" || fail "signing key secretref missing"
grep -Fq 'FDAI_METRICS_BEARER=secretref:fdai-hub-metrics-bearer' "$HUB_SH" || fail "metrics bearer secretref missing"
grep -Fq -- '--enable-delete-retention true' "$HUB_SH" || fail "Azure Files share soft delete missing"
grep -Fq 'sslmode=verify-full' "$HUB_SH" || fail "PG DSN must use verify-full"
grep -Fq '?sslmode=require' <<<"$code_only" && fail "new PG DSNs must not use sslmode=require"
ok "ARM body wiring: KV secret refs, probes, metrics bearer, soft delete, verify-full"

# --------------------------------------------------------------------------
echo "[test] 3. ARM probes JSON"
probes="$(bash -c "$(extract_fn "$HUB_SH" hub_probes_json); hub_probes_json")"
jq -e '
  (map(.type) | sort) == ["Liveness","Readiness","Startup"] and
  (.[] | select(.type=="Startup")   | .httpGet.path == "/readyz" and .failureThreshold == 10 and .httpGet.port == 8080) and
  (.[] | select(.type=="Readiness") | .httpGet.path == "/readyz") and
  (.[] | select(.type=="Liveness")  | .httpGet.path == "/healthz") and
  all(.[]; .failureThreshold <= 10)' <<<"$probes" >/dev/null || fail "probe JSON invalid: $probes"
grep -q '"/healthz"' "$ROOT/lifecycle_rs/hub/src/hub_routes.rs" || fail "hub must serve /healthz"
grep -q '"/readyz"' "$ROOT/lifecycle_rs/hub/src/hub_routes.rs" || fail "hub must serve /readyz"
ok "startup/readiness on /readyz, liveness on /healthz (ACA limits respected)"

# --------------------------------------------------------------------------
echo "[test] 4. Fake az harness for Key Vault / PG helpers"
BIN="$WORK/bin"; mkdir -p "$BIN"
cat >"$BIN/az" <<'AZ'
#!/usr/bin/env bash
# Fake az: logs argv (one line per call) and stdin of `az rest` writes; behaviour via env.
printf '%s\n' "$*" >>"$FAKE_AZ_LOG"
args="$*"
case "$args" in
  "rest --method get --uri "*"/secrets/"*)
    case "${FAKE_KV_SECRET:-absent}" in
      exists) exit 0 ;;
      absent) echo "ERROR: Not Found({\"error\":{\"code\":\"SecretNotFound\"}})" >&2; exit 1 ;;
      *) echo "ERROR: (AuthorizationFailed) transient" >&2; exit 1 ;;
    esac ;;
  "rest --method put "*|"rest --method patch "*)
    cat >>"$FAKE_AZ_STDIN"; printf '\n' >>"$FAKE_AZ_STDIN"; exit 0 ;;
  "containerapp show "*)
    case "${FAKE_APP:-exists}" in
      exists) echo "/subscriptions/x/ca"; exit 0 ;;
      missing) echo "ERROR: (ResourceNotFound) The Resource was not found." >&2; exit 3 ;;
      *) echo "ERROR: connection reset" >&2; exit 1 ;;
    esac ;;
  "rest --method post "*"/listSecrets"*)
    case "${FAKE_LIST:-ok}" in
      ok) echo '{"value":[{"name":"fdai-hub-database-url","value":"postgresql://u:p@h:5432/d?sslmode=require"}]}'; exit 0 ;;
      empty) echo '{"value":[]}'; exit 0 ;;
      *) echo "ERROR: 500" >&2; exit 1 ;;
    esac ;;
esac
exit 0
AZ
chmod +x "$BIN/az"
export PATH="$BIN:$PATH" FAKE_AZ_LOG="$WORK/az.log" FAKE_AZ_STDIN="$WORK/az.stdin"

HELPERS="$WORK/helpers.sh"
{
  echo 'set -euo pipefail'
  echo 'die() { echo "DIE: $*" >&2; exit 42; }'
  echo 'log_info() { :; }'
  echo 'log_warn() { :; }'
  echo 'sleep() { :; }'
  echo 'TEMP_FILES=()'
  echo 'SUBSCRIPTION_ID=00000000-0000-0000-0000-000000000000 RG=rg-t KEY_VAULT_NAME=kv-t HUB_APP_NAME=ca-t PG_SERVER=psql-t'
  echo 'PG_ADMIN=fdaihubadmin PG_HOST=psql-t.postgres.database.azure.com PG_DB=fdai_hub'
  for fn in hub_kv_secret_arm_url hub_kv_secret_state ensure_hub_kv_secret_from_file \
            generate_hub_signing_key_b64_file read_hub_dsn_secret normalize_hub_dsn_tls \
            hub_pg_arm_url set_hub_pg_admin_password_arm new_hub_pg_password_file \
            hub_dsn_from_password_file resolve_hub_image_tag; do
    extract_fn "$HUB_SH" "$fn"
  done
} >"$HELPERS"

secret_val="SUPERSECRETVALUE-$$"
printf '%s' "$secret_val" >"$WORK/val"; chmod 600 "$WORK/val"

: >"$FAKE_AZ_LOG"; : >"$FAKE_AZ_STDIN"
FAKE_KV_SECRET=exists bash -c "source '$HELPERS'; ensure_hub_kv_secret_from_file s1 '$WORK/val' text/plain"
grep -q -- '--method put' "$FAKE_AZ_LOG" && fail "existing KV secret must not be overwritten"
ok "existing Key Vault secret is never overwritten"

: >"$FAKE_AZ_LOG"; : >"$FAKE_AZ_STDIN"
FAKE_KV_SECRET=absent bash -c "source '$HELPERS'; ensure_hub_kv_secret_from_file s1 '$WORK/val' text/plain"
grep -q -- '--method put .*/secrets/s1' "$FAKE_AZ_LOG" || fail "absent KV secret must be created"
grep -Fq "$secret_val" "$FAKE_AZ_LOG" && fail "secret value leaked into az argv"
jq -e --arg v "$secret_val" '.properties.value == $v' "$FAKE_AZ_STDIN" >/dev/null || fail "secret body not sent via stdin"
ok "absent Key Vault secret created via stdin body (value never in argv)"

: >"$FAKE_AZ_LOG"
set +e
FAKE_KV_SECRET=error bash -c "source '$HELPERS'; ensure_hub_kv_secret_from_file s1 '$WORK/val' text/plain" 2>/dev/null
rc=$?
set -e
[[ "$rc" -eq 42 ]] || fail "KV read failure must fail closed (rc=$rc)"
grep -q -- '--method put' "$FAKE_AZ_LOG" && fail "KV read failure must not write"
ok "Key Vault read failure fails closed without writing"

# --------------------------------------------------------------------------
echo "[test] 5. Signing key: base64 Ed25519 PKCS#8 v2 (ring-compatible)"
bash -c "source '$HELPERS'; generate_hub_signing_key_b64_file '$WORK/sk.b64'"
[[ "$(stat -c '%a' "$WORK/sk.b64" 2>/dev/null || stat -f '%Lp' "$WORK/sk.b64")" == "600" ]] || fail "key file must be 0600"
base64 -d <"$WORK/sk.b64" >"$WORK/sk.der"
[[ "$(wc -c <"$WORK/sk.der" | tr -d ' ')" == "83" ]] || fail "PKCS#8 v2 must be 83 bytes"
[[ "$(od -An -tx1 -N16 "$WORK/sk.der" | tr -d ' \n')" == "3051020101300506032b657004220420" ]] || fail "PKCS#8 v2 header mismatch"
embedded_pub="$(tail -c 32 "$WORK/sk.der" | od -An -tx1 | tr -d ' \n')"
[[ "$(od -An -tx1 -j48 -N3 "$WORK/sk.der" | tr -d ' \n')" == "812100" ]] || fail "PKCS#8 v2 [1] publicKey tag mismatch (ring layout)"
# OpenSSL 3.0 cannot parse v2 Ed25519 documents, so rebuild a v1 document from the seed
# and let OpenSSL derive the public key for comparison.
{ printf '\x30\x2e\x02\x01\x00\x30\x05\x06\x03\x2b\x65\x70\x04\x22\x04\x20'; dd if="$WORK/sk.der" bs=1 skip=16 count=32 2>/dev/null; } >"$WORK/sk-v1.der"
derived_pub="$(openssl pkey -inform DER -in "$WORK/sk-v1.der" -pubout -outform DER 2>/dev/null | tail -c 32 | od -An -tx1 | tr -d ' \n')"
[[ -n "$derived_pub" && "$embedded_pub" == "$derived_pub" ]] || fail "embedded public key does not match private seed"
ok "generated signing key is 0600 base64 PKCS#8 v2 with a consistent public key"

# --------------------------------------------------------------------------
echo "[test] 6. PostgreSQL secret hygiene"
: >"$FAKE_AZ_LOG"; : >"$FAKE_AZ_STDIN"
bash -c "source '$HELPERS'; new_hub_pg_password_file; cp \"\$HUB_PG_PW_FILE\" '$WORK/pw'; set_hub_pg_admin_password_arm \"\$HUB_PG_PW_FILE\""
pw="$(cat "$WORK/pw")"
[[ "${#pw}" -ge 20 ]] || fail "generated PG password too short"
grep -Fq "$pw" "$FAKE_AZ_LOG" && fail "PG password leaked into az argv"
jq -e --arg p "$pw" '.properties.administratorLoginPassword == $p' "$FAKE_AZ_STDIN" >/dev/null || fail "PG password must be sent via ARM PATCH stdin"
dsn="$(bash -c "source '$HELPERS'; hub_dsn_from_password_file '$WORK/pw'")"
[[ "$dsn" == *"sslmode=verify-full" ]] || fail "new DSN must use verify-full"
ok "PG admin password rotated via ARM PATCH stdin; DSN uses verify-full"

out="$(FAKE_APP=exists FAKE_LIST=ok bash -c "source '$HELPERS'; read_hub_dsn_secret")" || fail "DSN read should succeed"
[[ "$out" == postgresql://* ]] || fail "DSN value not returned"
[[ "$(bash -c "source '$HELPERS'; normalize_hub_dsn_tls '$out'")" == *"sslmode=verify-full" ]] || fail "retained DSN must be upgraded to verify-full"
set +e
FAKE_APP=missing bash -c "source '$HELPERS'; read_hub_dsn_secret" >/dev/null 2>&1; rc_missing=$?
FAKE_APP=exists FAKE_LIST=empty bash -c "source '$HELPERS'; read_hub_dsn_secret" >/dev/null 2>&1; rc_empty=$?
FAKE_APP=exists FAKE_LIST=error bash -c "source '$HELPERS'; read_hub_dsn_secret" >/dev/null 2>&1; rc_err=$?
FAKE_APP=error FAKE_LIST=error bash -c "source '$HELPERS'; read_hub_dsn_secret" >/dev/null 2>&1; rc_err2=$?
set -e
[[ "$rc_missing" -eq 3 && "$rc_empty" -eq 3 ]] || fail "missing app/secret must report 3 (got $rc_missing/$rc_empty)"
[[ "$rc_err" -eq 1 && "$rc_err2" -eq 1 ]] || fail "read failure must report 1 (got $rc_err/$rc_err2)"
grep -Fq 'refusing to rotate the PostgreSQL admin password' "$HUB_SH" || fail "read failure must abort before rotation"
ok "DSN secret: missing (3) vs read failure (1) distinguished; rotation only when missing"

grep -Fq 'PG_SKU_CANDIDATES+=("Burstable|Standard_B1ms")' "$HUB_SH" || fail "Burstable fallback must be opt-in"
grep -Fq 'pass --allow-pg-downgrade' "$HUB_SH" || fail "production must fail closed without --allow-pg-downgrade"
ok "production PostgreSQL never silently downgrades SKU/HA"

# --------------------------------------------------------------------------
echo "[test] 7. Image tag resolution (git SHA, dirty refusal, no latest)"
REPO="$WORK/repo"; mkdir -p "$REPO"
git -c init.templateDir= -C "$REPO" init -q
git -C "$REPO" -c user.email=t@t -c user.name=t commit -q --allow-empty -m init
printf 'x\n' >"$REPO/f"; git -C "$REPO" add f
git -C "$REPO" -c user.email=t@t -c user.name=t commit -q -m f
sha="$(git -C "$REPO" rev-parse --short=8 HEAD)"
tag_env() { printf 'ROOT=%q BUILD_FROM_SOURCE=%s ALLOW_DIRTY=%s IMAGE_TAG=%q HUB_TAG_REUSABLE=0' "$REPO" "$1" "$2" "$3"; }
res="$(bash -c "source '$HELPERS'; $(tag_env 1 0 ''); resolve_hub_image_tag; echo \"\$IMAGE_TAG \$HUB_TAG_REUSABLE\"")"
[[ "$res" == "$sha 1" ]] || fail "clean tree must default to git SHA and be reusable (got '$res')"
res="$(bash -c "source '$HELPERS'; $(tag_env 1 0 1.2.3); resolve_hub_image_tag; echo \"\$IMAGE_TAG \$HUB_TAG_REUSABLE\"")"
[[ "$res" == "1.2.3 0" ]] || fail "non-SHA explicit tag must not be reusable (got '$res')"
set +e
bash -c "source '$HELPERS'; $(tag_env 1 0 latest); resolve_hub_image_tag" >/dev/null 2>&1; rc_latest=$?
printf 'y\n' >>"$REPO/f"
bash -c "source '$HELPERS'; $(tag_env 1 0 ''); resolve_hub_image_tag" >/dev/null 2>&1; rc_dirty=$?
set -e
[[ "$rc_latest" -eq 42 ]] || fail "latest tag must be refused"
[[ "$rc_dirty" -eq 42 ]] || fail "dirty tree must be refused without --allow-dirty"
res="$(bash -c "source '$HELPERS'; $(tag_env 1 1 ''); resolve_hub_image_tag; echo \"\$IMAGE_TAG \$HUB_TAG_REUSABLE\"")"
[[ "$res" == "${sha}-dirty-"*" 0" ]] || fail "--allow-dirty must yield a unique non-reusable tag (got '$res')"
ok "IMAGE_TAG defaults to git SHA; latest and unapproved dirty builds refused"

out="$(bash "$HUB_SH" --region koreacentral --database managed --build-from-source --dry-run 2>&1)" || fail "hub dry-run failed: $out"
grep -q 'Key Vault       : kv-fdai-hub-krc-' <<<"$out" || fail "dry-run must show Key Vault plan"
grep -q 'fdai-lifecycle-hub:<git-short-sha>' <<<"$out" || fail "dry-run must show git-SHA tag default"
set +e
bash "$HUB_SH" --region koreacentral --image-tag latest --dry-run >/dev/null 2>&1; rc=$?
set -e
[[ "$rc" -ne 0 ]] || fail "--image-tag latest must be rejected"
ok "hub dry-run plan shows Key Vault and git-SHA default; --image-tag latest rejected"

# --------------------------------------------------------------------------
echo "[test] 8. Lifecycle Agent AKS manifest (PVC, fsGroup, probes, RBAC)"
cat >"$BIN/kubectl" <<'KC'
#!/usr/bin/env bash
printf '%s\n' "$*" >>"$FAKE_KUBECTL_LOG"
if [[ "$*" == *" apply -f -"* ]]; then cat >"$FAKE_KUBECTL_MANIFEST"; fi
exit 0
KC
chmod +x "$BIN/kubectl"
export FAKE_KUBECTL_LOG="$WORK/kubectl.log" FAKE_KUBECTL_MANIFEST="$WORK/agent.yaml"
agent_common='WITH_LIFECYCLE_AGENT=1 INSTALLATION_BINDING=0123456789abcdef0123 LIFECYCLE_HUB_URL=https://hub.example
  LIFECYCLE_HUB_KEY_ID=k1 LIFECYCLE_HUB_PUBLIC_KEY_B64=AAAA ACR_LOGIN=cr.example.io IMAGE_TAG=1.2.3
  UAMI_CORE_ID=/subs/x/uami UAMI_CORE_CLIENT_ID=cid SUB_ID=00000000-0000-0000-0000-000000000000 RG=rg-t
  ENV_NAME=cae-t REGION=koreacentral K8S_NAMESPACE=fdai VERIFIED_INSTALL_RELEASE='
dg="sha256:$(printf 'a%.0s' $(seq 1 64))"
bash -c "set -euo pipefail; source '$LIC_SH'; $agent_common
  VERIFIED_INSTALL_RELEASE='{\"images\":{\"lifecycle-agent\":\"$dg\"}}'; RUNTIME=aks; deploy_lifecycle_agent" >/dev/null 2>"$WORK/aks.err" \
  || fail "AKS agent deploy failed: $(cat "$WORK/aks.err")"
grep -q 'command not found' "$WORK/aks.err" && fail "heredoc manifest executed a command substitution: $(cat "$WORK/aks.err")"
m="$FAKE_KUBECTL_MANIFEST"
grep -q 'kind: PersistentVolumeClaim' "$m" || fail "PVC missing"
grep -q 'claimName: fdai-lifecycle-agent-state' "$m" || fail "PVC not mounted"
grep -q 'mountPath: /state' "$m" && grep -q 'mountPath: /tmp' "$m" || fail "/state and /tmp mounts missing"
grep -q 'readOnlyRootFilesystem: true' "$m" || fail "readOnlyRootFilesystem must stay true"
grep -q 'fsGroup: 65532' "$m" || fail "fsGroup missing"
grep -q 'type: Recreate' "$m" || fail "RWO PVC requires Recreate strategy"
grep -q 'automountServiceAccountToken: true' "$m" || fail "SA token must be automounted"
grep -q 'livenessProbe:' "$m" && grep -q 'path: /healthz' "$m" || fail "agent probes missing"
grep -q 'FDAI_AGENT_HEALTH_ADDR, value: "0.0.0.0:8086"' "$m" || fail "health addr env missing"
grep -q "image: \"cr.example.io/fdai-lifecycle-agent@${dg}\"" "$m" || fail "agent must deploy by signed digest"
grep -q 'kind: Secret' "$m" && grep -q 'name: fdai-staged-entitlement' "$m" || fail "staged entitlement Secret must be pre-created"
grep -Eq '^[[:space:]]*(data|stringData):' < <(awk '/kind: Secret/,/^---$/' "$m") && fail "pre-created Secret must omit data/stringData so re-applies preserve staged carriers"
grep -q 'resourceNames: \["fdai-staged-entitlement"\]' "$m" || fail "secret access must be resourceName-scoped"
grep -q '"create"' < <(awk '/kind: Role/,/^---$/' "$m") && fail "agent Role must not grant unnamed secrets create verb"
grep -q 'configmaps' "$m" && fail "configmaps access must be removed"
grep -q '"jobs"' "$m" && fail "jobs access must be removed"
for v in '"deployments"' '"replicasets"' '"pods"'; do grep -q "$v" "$m" || fail "RBAC missing $v"; done
ok "AKS agent: PVC /state, emptyDir /tmp, fsGroup, probes, digest image, narrowed RBAC"

echo "[test] 9. Lifecycle Agent ACA ARM body (Azure Files /state, probes)"
: >"$FAKE_AZ_LOG"
cat >"$BIN/az" <<'AZ2'
#!/usr/bin/env bash
printf '%s\n' "$*" >>"$FAKE_AZ_LOG"
case "$*" in
  "containerapp env show "*) echo '{"id":"/subs/x/env","location":"koreacentral"}' ;;
  "storage account show "*"--query id"*) echo "/subs/x/sa" ;;
  "storage account show "*"allowSharedKeyAccess"*) echo "false" ;;
  "identity show "*) echo "principal-1" ;;
  "rest --verbose --method PUT "*)
    echo x >>"$FAKE_ACA_BODY.puts"
    if [[ "$(wc -l <"$FAKE_ACA_BODY.puts")" -lt 2 ]]; then echo "ERROR: unable to pull image using Managed identity id" >&2; exit 1; fi
    for a in "$@"; do [[ "$a" == @* ]] && cp "${a#@}" "$FAKE_ACA_BODY"; done ;;
esac
exit 0
AZ2
chmod +x "$BIN/az"
export FAKE_ACA_BODY="$WORK/aca.json"
bash -c "set -euo pipefail; source '$AZ_DIR/lib/az-common.sh'; source '$AZ_DIR/lib/key-vault.sh'; source '$LIC_SH'
  $(extract_fn "$AZ_DIR/deploy-console-azure.sh" put_aca_resource_with_acr_retry); sleep() { :; }
  $agent_common; RUNTIME=aca; deploy_lifecycle_agent" >/dev/null 2>&1 \
  || fail "ACA agent deploy failed"
jq -e '
  .properties.template.scale.maxReplicas == 1 and
  (.properties.template.volumes[] | select(.name=="agentstate") | .storageType == "AzureFile") and
  (.properties.template.containers[0].volumeMounts[] | select(.volumeName=="agentstate") | .mountPath == "/state") and
  ([.properties.template.containers[0].probes[].type] | sort) == ["Liveness","Readiness","Startup"] and
  any(.properties.template.containers[0].env[]; .name=="FDAI_AGENT_HEALTH_ADDR" and .value=="0.0.0.0:8086")' \
  "$FAKE_ACA_BODY" >/dev/null || fail "ACA agent body invalid: $(cat "$FAKE_ACA_BODY")"
[[ "$(wc -l <"$FAKE_ACA_BODY.puts")" -eq 2 ]] || fail "a refused image pull of the Agent must be repeated"
grep -q 'containerapp env storage set .*--storage-name agentstate' "$FAKE_AZ_LOG" || fail "ACA env storage not registered"
grep -q 'enable-delete-retention true' "$FAKE_AZ_LOG" || fail "agent share soft delete missing"
ok "ACA agent: Azure Files /state, probes, single replica"

# --------------------------------------------------------------------------
echo "[test] 10. Release manifest includes lifecycle-agent digest"
grep -Fq '["lifecycle-agent"]="fdai-lifecycle-agent"' "$PUB_SH" || fail "publish: agent repo mapping missing"
grep -Fq 'component: "lifecycle-agent", repository: "fdai-lifecycle-agent", image_digest: $dg_agent' "$PUB_SH" || fail "publish: manifest agent entry missing"
grep -Fq -- '--target lifecycle-agent' "$PUB_SH" || fail "publish: agent build target missing"
grep -q '^FROM scratch AS lifecycle-agent' "$ROOT/deploy_rs/Dockerfile.hubs.rust" || fail "Dockerfile agent stage renamed or not static (FROM scratch)"
ok "release manifest carries lifecycle-agent digest (component lifecycle-agent)"

echo "[test] 11. Dockerfile pins + .dockerignore"
grep -Eq '^ARG (NODE|RUST)_BASE_IMAGE=.*@sha256:[0-9a-f]{64}$' "$ROOT/deploy_rs/Dockerfile.hubs.rust" || fail "base images must be digest-pinned"
[[ "$(grep -Ec '^ARG (NODE|RUST)_BASE_IMAGE=.*@sha256:' "$ROOT/deploy_rs/Dockerfile.hubs.rust")" -eq 2 ]] || fail "both builder base images must be pinned"
[[ "$(grep -c '^FROM scratch AS ' "$ROOT/deploy_rs/Dockerfile.hubs.rust")" -eq 3 ]] || fail "all 3 runtime stages must be FROM scratch"
[[ "$(awk '/AS lifecycle-agent/{on=1} on && /\/out-state \/state/' "$ROOT/deploy_rs/Dockerfile.hubs.rust" | wc -l | tr -d ' ')" -eq 1 ]] || fail "duplicate /state COPY in agent stage"
grep -qx '\*\*/node_modules/' "$ROOT/.dockerignore" || fail ".dockerignore must exclude **/node_modules/"
ok "Dockerfile.hubs.rust digest-pinned, agent stage de-duplicated, node_modules ignored"

echo "[test] 12. Trivy Debian base-layer security hardening"
awk '/AS console-runtime-base/{on=1} on && /^FROM /{if(seen++) exit} on' "$ROOT/deploy_rs/Dockerfile.distroless" \
  | grep -Fq 'apt-get upgrade -y --no-install-recommends' \
  || fail "console-runtime-base must run apt-get upgrade -y --no-install-recommends"
grep -Fq 'apt-get upgrade -y --no-install-recommends' "$ROOT/deploy_rs/Dockerfile.easm-visual-probe" \
  || fail "Dockerfile.easm-visual-probe must run apt-get upgrade -y --no-install-recommends"
grep -Fq -- '--no-cache-filter console-runtime-base' "$PUB_SH" \
  || fail "publish-console-release.sh must retry stale console-runtime-base layer on Trivy failure"
ok "Debian runtime images run apt-get upgrade and publish retries stale console-runtime-base on Trivy failure"

echo "[test] 13. Application Insights on the Hub workspace"
for fn in ensure_hub_app_insights az_tag_args_for_component az_tags_json_for_component az_tags_json_from_pairs; do extract_fn "$HUB_SH" "$fn"; done > "$WORK/appi.sh"
# run_appi <existing conn string> <create output> <create rc> <workspace id> [private]
run_appi() {
  EXISTING="$1" CREATED="$2" CREATE_RC="$3" LAW_ID_OUT="$4" PRIVATE_LAW_ACCESS="${5:-0}" APPI_LOG="$WORK/appi.log" bash -euo pipefail -c '
    : > "$APPI_LOG"
    RG=rg-hub REGION=koreacentral LAW_NAME=log-hub APPI_NAME=appi-hub RESOURCE_TAGS=("fdai:managed=true")
    log_info() { echo "$*"; }
    az() {
      echo "$*" >> "$APPI_LOG"
      case "$*" in
        *"app-insights component show"*) [[ -n "$EXISTING" ]] && echo "$EXISTING" || return 3 ;;
        *"workspace show"*) echo "$LAW_ID_OUT" ;;
        *"app-insights component create"*) printf "%s\n" "$CREATED"; return "$CREATE_RC" ;;
      esac
    }
    source "$0"
    ensure_hub_app_insights
    echo "conn=${HUB_APPI_CONN_STR}"
  ' "$WORK/appi.sh"
}
out="$(run_appi "InstrumentationKey=old" "" 0 /law/id)"
[[ "$out" == "conn=InstrumentationKey=old" ]] && ! grep -q "component create" "$WORK/appi.log" || fail "an existing component must be reused: $out"
out="$(run_appi "" $'WARNING: extension installed\nInstrumentationKey=new;IngestionEndpoint=https://x/' 0 /law/id)"
grep -Fxq "conn=InstrumentationKey=new;IngestionEndpoint=https://x/" <<<"$out" || fail "connection string must exclude CLI notices: $out"
grep -q -- "component create .*--app appi-hub .*--workspace /law/id .*--tags fdai:managed=true fdai:component=observability" "$WORK/appi.log" || fail "component must be workspace-based and tagged"
grep -q -- "--ingestion-access" "$WORK/appi.log" && fail "public access flags must not appear by default"
out="$(run_appi "" "InstrumentationKey=new" 0 /law/id 1)"
grep -q -- "--ingestion-access Disabled --query-access Disabled" "$WORK/appi.log" || fail "private workspace access must apply to the component"
out="$(run_appi "" "ERROR: RequestDisallowedByPolicy" 1 /law/id)"
grep -Fxq "conn=" <<<"$out" && grep -q "WARN: .*RequestDisallowedByPolicy.*continuing without it" <<<"$out" || fail "a denied component must warn and continue: $out"
out="$(run_appi "" "" 0 "")"
grep -Fxq "conn=" <<<"$out" && ! grep -q "component create" "$WORK/appi.log" || fail "no component without a workspace: $out"
[[ "$(grep -c '^ensure_hub_app_insights$' "$HUB_SH")" -eq 1 ]] || fail "component must be ensured outside the skippable stage"
grep -Fq 'APP_ENV_VARS+=("APPLICATIONINSIGHTS_CONNECTION_STRING=${HUB_APPI_CONN_STR}")' "$HUB_SH" || fail "Hub must receive the connection string"
ok "Application Insights is created once, tagged, workspace-based, and never blocks the installation"

echo "ALL ${PASS} LIFECYCLE HUB INFRA CHECKS PASSED"
