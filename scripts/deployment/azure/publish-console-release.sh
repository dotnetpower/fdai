#!/usr/bin/env bash
# Generic, customer-agnostic Release Hub publisher for the Pure-Rust FDAI Console 3-service stack
# (fdai-console-v4 + fdai-operator-service + fdai-core-control-plane).
#
# Resolves immutable sha256 image digests from ACR (optionally building & pushing first and/or
# mirroring into a target installation ACR), uploads OCI manifests, registers a signed
# `fdai.application-release.v1` release on Release Hub, publishes to DEV, and optionally promotes
# to RELEASE_CANDIDATE / RELEASE.
#
# Usage:
#   scripts/deployment/azure/publish-console-release.sh \
#     --release-hub-url <https://...> \
#     --acr <source-acr-name> \
#     --version <semver|auto> \
#     [--image-tag <tag>] \
#     [--mirror-acr <target-acr-name>] \
#     [--schema-target <int>] \
#     [--label <text>] \
#     [--reason <text>] \
#     [--promote <RELEASE_CANDIDATE|RELEASE>] \
#     [--skip-build] \
#     [--dry-run]

set -euo pipefail
set +x
umask 077

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
RELEASE_HUB_URL=""
ACR_NAME=""
MIRROR_ACR=""
VERSION=""
IMAGE_TAG=""
SCHEMA_TARGET="1"
LABEL=""
REASON="Automated signed release publication for FDAI Console stack"
PROMOTE_CHANNELS=()
SKIP_BUILD=0
DRY_RUN=0

while [[ $# -gt 0 ]]; do
  case "$1" in
    --release-hub-url) RELEASE_HUB_URL="${2%/}"; shift 2 ;;
    --acr) ACR_NAME="$2"; shift 2 ;;
    --mirror-acr) MIRROR_ACR="$2"; shift 2 ;;
    --version) VERSION="$2"; shift 2 ;;
    --image-tag) IMAGE_TAG="$2"; shift 2 ;;
    --schema-target) SCHEMA_TARGET="$2"; shift 2 ;;
    --label) LABEL="$2"; shift 2 ;;
    --reason) REASON="$2"; shift 2 ;;
    --promote) PROMOTE_CHANNELS+=("$2"); shift 2 ;;
    --skip-build) SKIP_BUILD=1; shift ;;
    --dry-run) DRY_RUN=1; shift ;;
    -h|--help)
      sed -n '2,24p' "$0"
      exit 0
      ;;
    *) echo "ERROR: unknown argument '$1'" >&2; exit 2 ;;
  esac
done

if [[ -z "$RELEASE_HUB_URL" || -z "$ACR_NAME" || -z "$VERSION" ]]; then
  echo "ERROR: --release-hub-url, --acr, and --version are required" >&2
  exit 2
fi
if [[ ! "$SCHEMA_TARGET" =~ ^[0-9]+$ ]]; then
  echo "ERROR: --schema-target must be a non-negative integer" >&2
  exit 2
fi

for cmd in az jq curl; do
  command -v "$cmd" >/dev/null 2>&1 || { echo "ERROR: required command '$cmd' not found" >&2; exit 1; }
done

# Acquire Entra Bearer token up front when Release Hub is in remote-auth mode (used for both auto-version and API calls).
AUTH_CFG="$(curl --proto '=https' --tlsv1.2 -fsS -m 15 "${RELEASE_HUB_URL}/auth/config" 2>/dev/null || echo '{}')"
RH_PROFILE="$(printf '%s' "$AUTH_CFG" | jq -r '.profile // "local-development"')"
RH_AUDIENCE="$(printf '%s' "$AUTH_CFG" | jq -r '.audience // empty')"
AUTH_HEADER=()
if [[ -n "${FDAI_RELEASE_HUB_BEARER_TOKEN:-}" ]]; then
  AUTH_HEADER=(-H "Authorization: Bearer ${FDAI_RELEASE_HUB_BEARER_TOKEN}")
elif [[ "$RH_PROFILE" != "local-development" && -n "$RH_AUDIENCE" ]]; then
  ACCOUNT_TYPE="$(az account show --query user.type -o tsv 2>/dev/null || echo 'user')"
  if [[ "$ACCOUNT_TYPE" == "servicePrincipal" ]]; then
    RH_TOKEN="$(az account get-access-token --scope "api://${RH_AUDIENCE}/.default" --query accessToken -o tsv 2>/dev/null \
      || az account get-access-token --resource "api://${RH_AUDIENCE}" --query accessToken -o tsv)"
  else
    RH_TOKEN="$(az account get-access-token --scope "api://${RH_AUDIENCE}/Hub.Access" --query accessToken -o tsv 2>/dev/null \
      || az account get-access-token --scope "api://${RH_AUDIENCE}/.default" --query accessToken -o tsv 2>/dev/null \
      || az account get-access-token --resource "api://${RH_AUDIENCE}" --query accessToken -o tsv)"
  fi
  AUTH_HEADER=(-H "Authorization: Bearer ${RH_TOKEN}")
fi

rh_api() {
  local method="$1" path="$2" body="${3:-}"
  if [[ -n "$body" ]]; then
    curl --proto '=https' --tlsv1.2 -fsS -m 30 -X "$method" \
      "${AUTH_HEADER[@]}" \
      -H "Content-Type: application/json" \
      -H "Origin: ${RELEASE_HUB_URL}" \
      --data-binary "$body" \
      "${RELEASE_HUB_URL}${path}"
  else
    curl --proto '=https' --tlsv1.2 -fsS -m 30 -X "$method" \
      "${AUTH_HEADER[@]}" \
      -H "Accept: application/json" \
      "${RELEASE_HUB_URL}${path}"
  fi
}

if [[ "$VERSION" == "auto" ]]; then
  CAT_PROBE="$(rh_api GET "/v1/catalog" 2>/dev/null || curl --proto '=https' --tlsv1.2 -fsS -m 15 "${RELEASE_HUB_URL}/v1/catalog/export")"
  NEXT_VER="$(printf '%s' "$CAT_PROBE" | jq -r '
    [.releases[]?.id | select(test("^[0-9]+\\.[0-9]+\\.[0-9]+$")) | split(".") | map(tonumber)]
    | if length == 0 then "0.1.0"
      else (max | "\(.[0]).\(.[1]).\(.[2] + 1)")
      end
  ')"
  if [[ -z "$NEXT_VER" || ! "$NEXT_VER" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
    echo "ERROR: unable to compute next patch version from Release Hub catalog" >&2
    exit 1
  fi
  VERSION="$NEXT_VER"
  echo "[publish-console-release] Auto-selected next patch version: ${VERSION}"
fi

if [[ ! "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+([+-][0-9A-Za-z.-]+)?$ ]]; then
  echo "ERROR: --version must be canonical SemVer or 'auto' (got '$VERSION')" >&2
  exit 2
fi
IMAGE_TAG="${IMAGE_TAG:-$VERSION}"
LABEL="${LABEL:-FDAI Console Stack ${VERSION}}"

ACR_LOGIN="$(az acr show -n "$ACR_NAME" --query loginServer -o tsv)"
if [[ -z "$ACR_LOGIN" ]]; then
  echo "ERROR: unable to resolve loginServer for ACR '$ACR_NAME'" >&2
  exit 1
fi

if [[ "$SKIP_BUILD" -eq 0 ]]; then
  echo "[publish-console-release] Building and pushing 3-service stack to ${ACR_LOGIN} (tag=${IMAGE_TAG})..."
  if [[ "$DRY_RUN" -eq 0 ]]; then
    az acr login -n "$ACR_NAME" >/dev/null
    for pair in "console:fdai-console-v4" "operator:fdai-operator-service" "core:fdai-core-control-plane"; do
      target="${pair%%:*}"
      repo="${pair##*:}"
      docker build -f "$ROOT/deploy_rs/Dockerfile.distroless" \
        --target "$target" \
        -t "${ACR_LOGIN}/${repo}:${IMAGE_TAG}" \
        "$ROOT"
      docker push "${ACR_LOGIN}/${repo}:${IMAGE_TAG}"
    done
  fi
fi

declare -A COMP_DIGESTS=()
declare -A COMP_REPOS=(
  ["console-v4"]="fdai-console-v4"
  ["operator-service"]="fdai-operator-service"
  ["core-control-plane"]="fdai-core-control-plane"
)

for comp in core-control-plane operator-service console-v4; do
  repo="${COMP_REPOS[$comp]}"
  dg="$(az acr manifest list-metadata -r "$ACR_NAME" -n "$repo" \
    --query "[?tags != null && contains(tags, '${IMAGE_TAG}')].digest | [0]" -o tsv 2>/dev/null || true)"
  if [[ ! "$dg" =~ ^sha256:[0-9a-f]{64}$ ]]; then
    echo "ERROR: failed to resolve immutable sha256 digest for ${ACR_LOGIN}/${repo}:${IMAGE_TAG} (got '${dg}')" >&2
    exit 1
  fi
  COMP_DIGESTS["$comp"]="$dg"
  echo "[publish-console-release] Resolved ${comp} -> ${ACR_LOGIN}/${repo}@${dg}"
done

if [[ -n "$MIRROR_ACR" && "$MIRROR_ACR" != "$ACR_NAME" ]]; then
  echo "[publish-console-release] Mirroring digest-pinned images into target ACR '${MIRROR_ACR}'..."
  for comp in core-control-plane operator-service console-v4; do
    repo="${COMP_REPOS[$comp]}"
    dg="${COMP_DIGESTS[$comp]}"
    if [[ "$DRY_RUN" -eq 0 ]]; then
      az acr import -n "$MIRROR_ACR" \
        --source "${ACR_LOGIN}/${repo}@${dg}" \
        -t "${repo}:${IMAGE_TAG}" \
        --force -o none
    fi
    echo "[publish-console-release] Mirrored ${repo}@${dg} -> ${MIRROR_ACR}"
  done
fi

MANIFEST_JSON="$(jq -cn \
  --arg ver "$VERSION" \
  --arg reg "$ACR_LOGIN" \
  --arg dg_console "${COMP_DIGESTS[console-v4]}" \
  --arg dg_operator "${COMP_DIGESTS[operator-service]}" \
  --arg dg_core "${COMP_DIGESTS[core-control-plane]}" \
  --argjson schema_rev "$SCHEMA_TARGET" \
  '{
    schema_version: "fdai.application-release.v1",
    product: "fdai-console",
    release_id: $ver,
    schema_target: $schema_rev,
    distributions: {
      oci: {
        registry: $reg
      }
    },
    images: [
      { component: "core-control-plane", repository: "fdai-core-control-plane", image_digest: $dg_core },
      { component: "operator-service", repository: "fdai-operator-service", image_digest: $dg_operator },
      { component: "console-v4", repository: "fdai-console-v4", image_digest: $dg_console }
    ]
  }')"

if [[ "$DRY_RUN" -eq 1 ]]; then
  echo "[publish-console-release] DRY-RUN manifest:"
  echo "$MANIFEST_JSON" | jq .
  exit 0
fi

# 1. Upload OCI manifest pointers for each component.
for comp in core-control-plane operator-service console-v4; do
  repo="${COMP_REPOS[$comp]}"
  dg="${COMP_DIGESTS[$comp]}"
  oci_body="$(jq -cn \
    --arg dg "$dg" \
    --arg comp "$comp" \
    --arg ver "$VERSION" \
    --arg ref "${ACR_LOGIN}/${repo}@${dg}" \
    '{schemaVersion:2,mediaType:"application/vnd.oci.image.manifest.v1+json",config:{mediaType:"application/vnd.oci.image.config.v1+json",digest:$dg,size:1024},layers:[{mediaType:"application/vnd.oci.image.layer.v1.tar+gzip",digest:$dg,size:4096}],annotations:{"org.opencontainers.image.title":("fdai/"+$comp),"org.opencontainers.image.version":$ver,"org.opencontainers.image.ref.name":$ref}}')"
  rh_api PUT "/v2/fdai/${comp}/manifests/${VERSION}" "$oci_body" >/dev/null
  echo "[publish-console-release] Uploaded OCI manifest fdai/${comp}:${VERSION} (${dg})"
done

# 2. Register release (idempotent if already registered at same version).
CAT_JSON="$(rh_api GET "/v1/catalog")"
REV="$(printf '%s' "$CAT_JSON" | jq -r '.revision // 0')"
EXISTING="$(printf '%s' "$CAT_JSON" | jq -r --arg v "$VERSION" '[.releases[] | select(.id == $v)] | length')"

if [[ "$EXISTING" -eq 0 ]]; then
  REG_BODY="$(jq -cn \
    --argjson rev "$REV" \
    --arg ver "$VERSION" \
    --arg lbl "$LABEL" \
    --arg reason "$REASON" \
    --arg manifest "$MANIFEST_JSON" \
    '{"revision": $rev, "confirmation": $ver, "reason": $reason, "label": $lbl, "manifest": $manifest}')"
  rh_api POST "/v1/releases/${VERSION}/register" "$REG_BODY" >/dev/null
  echo "[publish-console-release] Registered release ${VERSION}"
  CAT_JSON="$(rh_api GET "/v1/catalog")"
  REV="$(printf '%s' "$CAT_JSON" | jq -r '.revision // 0')"
else
  echo "[publish-console-release] Release ${VERSION} already registered; checking publish state..."
fi

# 3. Publish (Ed25519 sign + DEV channel).
PUBLISHED="$(printf '%s' "$CAT_JSON" | jq -r --arg v "$VERSION" '[.releases[] | select(.id == $v and .published_at != null)] | length')"
if [[ "$PUBLISHED" -eq 0 ]]; then
  PUB_BODY="$(jq -cn \
    --argjson rev "$REV" \
    --arg ver "$VERSION" \
    --arg reason "$REASON" \
    '{revision: $rev, confirmation: $ver, reason: $reason}')"
  rh_api POST "/v1/releases/${VERSION}/publish" "$PUB_BODY" >/dev/null
  echo "[publish-console-release] Published and signed release ${VERSION} on DEV"
fi

# 4. Promote to requested channels sequentially (DEV -> RELEASE_CANDIDATE -> RELEASE).
PREV_CH="DEV"
for ch in "${PROMOTE_CHANNELS[@]}"; do
  CAT_JSON="$(rh_api GET "/v1/catalog")"
  REV="$(printf '%s' "$CAT_JSON" | jq -r '.revision // 0')"
  ALREADY_IN_CH="$(printf '%s' "$CAT_JSON" | jq -r --arg v "$VERSION" --arg ch "$ch" \
    '[.releases[] | select(.id == $v and ((.channels // []) | index($ch) != null))] | length')"
  if [[ "$ALREADY_IN_CH" -eq 0 ]]; then
    PROM_BODY="$(jq -cn \
      --argjson rev "$REV" \
      --arg ver "$VERSION" \
      --arg src "$PREV_CH" \
      --arg tgt "$ch" \
      --arg reason "$REASON" \
      '{"revision": $rev, "confirmation": $ver, "source_channel": $src, "target_channel": $tgt, "reason": $reason}')"
    rh_api POST "/v1/releases/${VERSION}/promote" "$PROM_BODY" >/dev/null
    echo "[publish-console-release] Promoted release ${VERSION}: ${PREV_CH} -> ${ch}"
  else
    echo "[publish-console-release] Release ${VERSION} already present on ${ch}"
  fi
  PREV_CH="$ch"
done

# 5. Independent readback verification from signed export.
EXPORT_JSON="$(curl --proto '=https' --tlsv1.2 -fsS -m 15 "${RELEASE_HUB_URL}/v1/catalog/export")"
VERIFIED="$(printf '%s' "$EXPORT_JSON" | jq -c --arg v "$VERSION" '[.releases[] | select(.id == $v)] | first // empty')"
if [[ -z "$VERIFIED" ]]; then
  echo "ERROR: release ${VERSION} not visible in ${RELEASE_HUB_URL}/v1/catalog/export readback" >&2
  exit 1
fi
echo "[publish-console-release] Verified in signed export: $(printf '%s' "$VERIFIED" | jq -c '{id, channels, digest, has_signature: (.signature != null)}')"
