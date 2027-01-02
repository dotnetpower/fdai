#!/usr/bin/env bash
# Generic, customer-agnostic Release Hub publisher for the Pure-Rust FDAI Console stack
# (fdai-console-v1 + fdai-operator-service + fdai-core-control-plane + fdai-isolated-executor + fdai-pg-migrator
#  + fdai-lifecycle-agent, built from deploy_rs/Dockerfile.hubs.rust target `lifecycle-agent`).
#
# Resolves immutable sha256 image digests from ACR (optionally building & pushing first,
# ensuring anonymous pull on Standard/Premium ACR, and/or mirroring into a target ACR),
# uploads OCI manifests, registers a signed `fdai.application-release.v1` release on
# Release Hub, publishes to DEV, and optionally promotes to RELEASE_CANDIDATE / RELEASE.
#
# Usage:
#   scripts/deployment/azure/publish-console-release.sh \
#     --release-hub-url <https://...> \
#     --acr <source-acr-name> \
#     --version <semver|auto> \
#     [--version-track <major.minor>] \
#     [--source-commit <40-hex-sha>] \
#     [--image-tag <tag>] \
#     [--mirror-acr <target-acr-name>] \
#     [--schema-target <int|auto>] \
#     [--label <text>] \
#     [--reason <text>] \
#     [--promote <RELEASE_CANDIDATE|RELEASE>] \
#     [--min-soak-seconds <int>] \
#     [--min-healthy-canaries <int>] \
#     [--canary-observations-json <json-array>] \
#     [--trivy-scan] \
#     [--sign-images] \
#     [--buildx-cache-ref <oci-ref>] \
#     [--buildx-cache-scope <scope>] \
#     [--no-anonymous-pull] \
#     [--skip-build] \
#     [--reuse-tagged-images] \
#     [--only-stack | --only-agent | --print-agent-hash] \
#     [--digest-output-file <path>] \
#     [--component-digest <component=sha256:...>] \
#     [--dry-run]

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail
set +x
umask 077

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
RELEASE_HUB_URL=""
ACR_NAME=""
MIRROR_ACR=""
VERSION=""
VERSION_TRACK=""
SOURCE_COMMIT=""
IMAGE_TAG=""
SCHEMA_TARGET="auto"
LABEL=""
REASON="Automated signed release publication for FDAI Console stack"
PROMOTE_CHANNELS=()
MIN_SOAK_SECONDS=""
MIN_HEALTHY_CANARIES=""
CANARY_OBSERVATIONS_JSON=""
TRIVY_SCAN=0
SIGN_IMAGES=0
BUILDX_CACHE_REF=""
BUILDX_CACHE_SCOPE=""
ENABLE_ANONYMOUS_PULL=1
SKIP_BUILD=0
REUSE_TAGGED_IMAGES=0
ONLY_STACK=0
ONLY_AGENT=0
PRINT_AGENT_HASH=0
DIGEST_OUTPUT_FILE=""
COMPONENT_DIGEST_ARGS=()
DRY_RUN=0
PGVECTOR_PINNED_IMAGE="pgvector/pgvector:pg16@sha256:e838cd233b5941791bc946b55c6bfc7daa2eaab344941e33345e734908a940d5"
ALPINE_PINNED_IMAGE="alpine:3.23@sha256:469c9ea410b9215eaee7976ba6c0639039b444be8e5d638f7abbada189971eb2"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --release-hub-url) RELEASE_HUB_URL="${2%/}"; shift 2 ;;
    --acr) ACR_NAME="$2"; shift 2 ;;
    --mirror-acr) MIRROR_ACR="$2"; shift 2 ;;
    --version) VERSION="$2"; shift 2 ;;
    --version-track) VERSION_TRACK="$2"; shift 2 ;;
    --source-commit) SOURCE_COMMIT="$2"; shift 2 ;;
    --image-tag) IMAGE_TAG="$2"; shift 2 ;;
    --schema-target) SCHEMA_TARGET="$2"; shift 2 ;;
    --label) LABEL="$2"; shift 2 ;;
    --reason) REASON="$2"; shift 2 ;;
    --promote) PROMOTE_CHANNELS+=("$2"); shift 2 ;;
    --min-soak-seconds) MIN_SOAK_SECONDS="$2"; shift 2 ;;
    --min-healthy-canaries) MIN_HEALTHY_CANARIES="$2"; shift 2 ;;
    --canary-observations-json) CANARY_OBSERVATIONS_JSON="$2"; shift 2 ;;
    --trivy-scan) TRIVY_SCAN=1; shift ;;
    --sign-images) SIGN_IMAGES=1; shift ;;
    --buildx-cache-ref) BUILDX_CACHE_REF="$2"; shift 2 ;;
    --buildx-cache-scope) BUILDX_CACHE_SCOPE="$2"; shift 2 ;;
    --no-anonymous-pull) ENABLE_ANONYMOUS_PULL=0; shift ;;
    --reuse-tagged-images) REUSE_TAGGED_IMAGES=1; shift ;;
    --skip-build) SKIP_BUILD=1; shift ;;
    --only-stack) ONLY_STACK=1; shift ;;
    --only-agent) ONLY_AGENT=1; shift ;;
    --print-agent-hash) PRINT_AGENT_HASH=1; shift ;;
    --digest-output-file) DIGEST_OUTPUT_FILE="$2"; shift 2 ;;
    --component-digest) COMPONENT_DIGEST_ARGS+=("$2"); shift 2 ;;
    --dry-run) DRY_RUN=1; shift ;;
    -h|--help)
      sed -n '2,38p' "$0"
      exit 0
      ;;
    *) echo "ERROR: unknown argument '$1'" >&2; exit 2 ;;
  esac
done

mode_count=$((ONLY_STACK + ONLY_AGENT + PRINT_AGENT_HASH))
if [[ "$mode_count" -gt 1 ]]; then
  echo "ERROR: --only-stack, --only-agent, and --print-agent-hash are mutually exclusive" >&2
  exit 2
fi
if [[ "$SKIP_BUILD" -eq 1 && "$mode_count" -gt 0 ]]; then
  echo "ERROR: --skip-build cannot be combined with --only-stack, --only-agent, or --print-agent-hash" >&2
  exit 2
fi
if [[ "${#COMPONENT_DIGEST_ARGS[@]}" -gt 0 && "$SKIP_BUILD" -eq 0 ]]; then
  echo "ERROR: --component-digest requires --skip-build" >&2
  exit 2
fi

# codegen-units=1 serialises LLVM codegen of the three large leaf crates onto ~3 cores
# (~9 of ~10.5 build minutes on an 8-vCPU runner). 16 units use all cores; override with
# FDAI_RELEASE_CODEGEN_UNITS=1 for a maximally optimised build.
release_codegen_units="${FDAI_RELEASE_CODEGEN_UNITS:-16}"
if [[ ! "$release_codegen_units" =~ ^[1-9][0-9]*$ ]]; then
  echo "ERROR: FDAI_RELEASE_CODEGEN_UNITS must be a positive integer (got '${release_codegen_units}')" >&2
  exit 1
fi
# Cross-crate thin LTO runs uncacheable LLVM optimization on final binary links (~4m14s on
# the 3-binary stack even at 100% sccache hit). Default to off (keeps opt-level=3 and strip);
# override with FDAI_RELEASE_LTO=thin for maximally optimised binaries.
release_lto="${FDAI_RELEASE_LTO:-off}"
if [[ ! "$release_lto" =~ ^(off|false|true|thin|fat)$ ]]; then
  echo "ERROR: FDAI_RELEASE_LTO must be one of off, false, true, thin, fat (got '${release_lto}')" >&2
  exit 1
fi

compute_agent_content_hash() {
  (
    cd "$ROOT"
    printf 'cgu=%s\nlto=%s\n' "${release_codegen_units}" "${release_lto}"
    {
      for p in \
        Cargo.toml Cargo.lock deny.toml deploy_rs/Dockerfile.hubs.rust \
        scripts/deployment/azure/deploy-console-azure.sh \
        scripts/deployment/azure/deploy-lifecycle-hub-azure.sh \
        scripts/deployment/azure/console-installation-licensing.sh \
        scripts/deployment/azure/update-console-azure.sh \
        deploy_rs/k8s-postgres-statefulset.yaml \
        deploy_rs/k8s-core-deployment.yaml \
        deploy_rs/k8s-operator-deployment.yaml \
        deploy_rs/k8s-console-v1-deployment.yaml; do
        [[ -f "$p" ]] && printf '%s\0' "$p"
      done
      for d in crates config lifecycle_rs scripts/deployment/azure/lib migrations; do
        [[ -d "$d" ]] && find "$d" \( -name node_modules -o -name target \) -prune -o -type f -print0
      done
    } | LC_ALL=C sort -z -u | xargs -0 -r sha256sum
  ) | sha256sum | cut -c1-12
}

if [[ "$PRINT_AGENT_HASH" -eq 1 ]]; then
  compute_agent_content_hash
  exit 0
fi

BUILD_ONLY=0
if [[ "$ONLY_STACK" -eq 1 || "$ONLY_AGENT" -eq 1 ]]; then
  BUILD_ONLY=1
fi

if [[ "$BUILD_ONLY" -eq 0 ]]; then
  if [[ -z "$RELEASE_HUB_URL" || -z "$ACR_NAME" || -z "$VERSION" ]]; then
    echo "ERROR: --release-hub-url, --acr, and --version are required" >&2
    exit 2
  fi
else
  if [[ -z "$ACR_NAME" ]]; then
    echo "ERROR: --acr is required" >&2
    exit 2
  fi
  if [[ "$ONLY_STACK" -eq 1 && -z "$IMAGE_TAG" ]]; then
    echo "ERROR: --only-stack requires --image-tag (or --version)" >&2
    [[ -n "$VERSION" ]] || exit 2
  fi
  # CI builds before the version is known. The publication writes it into the images.
  VERSION="${VERSION:-0.0.0-ci}"
fi
if [[ -n "$VERSION_TRACK" && ! "$VERSION_TRACK" =~ ^[0-9]+\.[0-9]+$ ]]; then
  echo "ERROR: --version-track must be <major>.<minor> (got '$VERSION_TRACK')" >&2
  exit 2
fi
if [[ "$SCHEMA_TARGET" == "auto" ]]; then
  MIGRATIONS_ORDER="$ROOT/migrations/0000_execution_order.json"
  if [[ -f "$MIGRATIONS_ORDER" ]]; then
    SCHEMA_TARGET="$(jq -r '.total_files // (.files | length) // 1' "$MIGRATIONS_ORDER")"
  else
    SCHEMA_TARGET="1"
  fi
fi
if [[ ! "$SCHEMA_TARGET" =~ ^[0-9]+$ ]]; then
  echo "ERROR: --schema-target must be a non-negative integer or 'auto' (got '$SCHEMA_TARGET')" >&2
  exit 2
fi
if [[ -z "$SOURCE_COMMIT" ]]; then
  SOURCE_COMMIT="$(git -C "$ROOT" rev-parse --verify HEAD 2>/dev/null || true)"
fi
if [[ ! "$SOURCE_COMMIT" =~ ^[0-9a-f]{40}$ ]]; then
  echo "ERROR: --source-commit must be a 40-char lowercase git SHA (got '$SOURCE_COMMIT')" >&2
  exit 2
fi
if [[ -n "$MIN_SOAK_SECONDS" && ! "$MIN_SOAK_SECONDS" =~ ^[0-9]+$ ]]; then
  echo "ERROR: --min-soak-seconds must be a non-negative integer" >&2
  exit 2
fi
if [[ -n "$MIN_HEALTHY_CANARIES" && ! "$MIN_HEALTHY_CANARIES" =~ ^[0-9]+$ ]]; then
  echo "ERROR: --min-healthy-canaries must be a non-negative integer" >&2
  exit 2
fi
if [[ -n "$CANARY_OBSERVATIONS_JSON" ]]; then
  jq -e 'type == "array"' <<<"$CANARY_OBSERVATIONS_JSON" >/dev/null || {
    echo "ERROR: --canary-observations-json must be a JSON array" >&2
    exit 2
  }
fi

if [[ "$SIGN_IMAGES" -eq 1 ]]; then
  if [[ "$BUILD_ONLY" -eq 1 ]]; then
    echo "ERROR: --sign-images works on a release, not with --only-stack or --only-agent" >&2
    exit 2
  fi
  # Cosign signs as the GitHub workflow that runs this script, so there is no signing key to keep.
  if [[ -z "${GITHUB_WORKFLOW_REF:-}" || -z "${ACTIONS_ID_TOKEN_REQUEST_URL:-}" ]]; then
    echo "ERROR: --sign-images needs a GitHub Actions job with 'id-token: write'" >&2
    exit 1
  fi
  for cmd in cosign docker; do
    command -v "$cmd" >/dev/null 2>&1 || { echo "ERROR: --sign-images requires '$cmd' on PATH" >&2; exit 1; }
  done
fi
for cmd in az jq curl; do
  command -v "$cmd" >/dev/null 2>&1 || { echo "ERROR: required command '$cmd' not found" >&2; exit 1; }
done

# Titles of the commits since the newest older release, so the Release Hub can show what a build
# contains. Prints `null` when the range is unknown (first release, shallow history, or a commit that
# does not descend from the older release); a missing record never blocks a publication.
MAX_CHANGE_TITLES=40
release_changes_json() {
  local previous since_release since_commit
  previous="$(printf '%s' "$CAT_PREFLIGHT" | jq -r --arg v "$VERSION" '
    def core: split("-")[0] | split("+")[0] | split(".") | map(tonumber);
    ($v | core) as $current
    | [.releases[]? | select(.id | test("^[0-9]+\\.[0-9]+\\.[0-9]+$")) | select((.id | core) < $current)]
    | if length == 0 then empty
      else max_by(.id | core) | "\(.id) \((.manifest | fromjson? | .source_commit?) // "")"
      end' 2>/dev/null || true)"
  read -r since_release since_commit <<<"$previous" || true
  if [[ ! "${since_commit:-}" =~ ^[0-9a-f]{40}$ ]] \
    || ! git -C "$ROOT" merge-base --is-ancestor "$since_commit" "$SOURCE_COMMIT" 2>/dev/null; then
    echo null
    return 0
  fi
  git -C "$ROOT" log --no-merges --format=%s "${since_commit}..${SOURCE_COMMIT}" \
    | jq -Rn --arg release "$since_release" --arg commit "$since_commit" --argjson max "$MAX_CHANGE_TITLES" '
        [inputs | select(length > 0) | .[0:200]] as $titles
        | {since_release: $release, since_commit: $commit, total: ($titles | length), titles: $titles[0:$max]}'
}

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

AUTH_HEADER=()
ALREADY_REGISTERED=0
if [[ "$BUILD_ONLY" -eq 0 ]]; then
  # Acquire Entra Bearer token up front when Release Hub is in remote-auth mode (used for both auto-version and API calls).
  AUTH_CFG="$(curl --proto '=https' --tlsv1.2 -fsS -m 15 "${RELEASE_HUB_URL}/auth/config" 2>/dev/null || echo '{}')"
  RH_PROFILE="$(printf '%s' "$AUTH_CFG" | jq -r '.profile // "local-development"')"
  RH_AUDIENCE="$(printf '%s' "$AUTH_CFG" | jq -r '.audience // empty')"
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

  if [[ "$VERSION" == "auto" ]]; then
    CAT_PROBE="$(rh_api GET "/v1/catalog" 2>/dev/null || curl --proto '=https' --tlsv1.2 -fsS -m 15 "${RELEASE_HUB_URL}/v1/catalog/export")"
    NEXT_VER="$(printf '%s' "$CAT_PROBE" | jq -r --arg track "$VERSION_TRACK" '
      [.releases[]?.id | select(test("^[0-9]+\\.[0-9]+\\.[0-9]+$")) | split(".") | map(tonumber)]
      | if ($track != "") then
          ($track | split(".") | map(tonumber)) as $t
          | map(select(.[0] == $t[0] and .[1] == $t[1]))
          | if length == 0 then "\($t[0]).\($t[1]).0"
            else (max | "\(.[0]).\(.[1]).\(.[2] + 1)")
            end
        else
          if length == 0 then "0.1.0"
          else (max | "\(.[0]).\(.[1]).\(.[2] + 1)")
          end
        end
    ')"
    if [[ -z "$NEXT_VER" || ! "$NEXT_VER" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
      echo "ERROR: unable to compute next patch version from Release Hub catalog" >&2
      exit 1
    fi
    VERSION="$NEXT_VER"
    echo "[publish-console-release] Auto-selected next patch version: ${VERSION} (track=${VERSION_TRACK:-latest})"
  fi

  if [[ ! "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+([+-][0-9A-Za-z.-]+)?$ ]]; then
    echo "ERROR: --version must be canonical SemVer or 'auto' (got '$VERSION')" >&2
    exit 2
  fi
  if [[ "$VERSION" == 0.0.0* ]]; then
    echo "ERROR: ${VERSION} stands for a build without a version and cannot be published" >&2
    exit 2
  fi
  IMAGE_TAG="${IMAGE_TAG:-$VERSION}"
  LABEL="${LABEL:-FDAI Console Stack ${VERSION}}"

  # Check whether this release already exists on Release Hub (supports Build Once, Promote Many).
  CAT_PREFLIGHT="$(rh_api GET "/v1/catalog" 2>/dev/null || echo '{"releases":[]}')"
  ALREADY_REGISTERED="$(printf '%s' "$CAT_PREFLIGHT" | jq -r --arg v "$VERSION" '[.releases[] | select(.id == $v)] | length')"
else
  IMAGE_TAG="${IMAGE_TAG:-$VERSION}"
  LABEL="${LABEL:-FDAI Console Stack ${VERSION}}"
fi

ACR_LOGIN="$(az acr show -n "$ACR_NAME" --query loginServer -o tsv)"
if [[ -z "$ACR_LOGIN" ]]; then
  echo "ERROR: unable to resolve loginServer for ACR '$ACR_NAME'" >&2
  exit 1
fi

ensure_acr_anonymous_pull() {
  local acr="$1"
  [[ "$ENABLE_ANONYMOUS_PULL" -eq 1 && "$DRY_RUN" -eq 0 ]] || return 0
  local info sku anon
  info="$(az acr show -n "$acr" --query '{sku:sku.name,anon:anonymousPullEnabled}' -o json 2>/dev/null || echo '{}')"
  sku="$(jq -r '.sku // empty' <<<"$info")"
  anon="$(jq -r '.anon // false' <<<"$info")"
  if [[ "$anon" == "true" ]]; then
    echo "[publish-console-release] ACR '${acr}' already has anonymous pull enabled."
    return 0
  fi
  if [[ "$sku" == "Standard" || "$sku" == "Premium" ]]; then
    if az acr update -n "$acr" --anonymous-pull-enabled true -o none 2>/dev/null; then
      echo "[publish-console-release] Enabled anonymous pull on ACR '${acr}' (sku=${sku})."
    else
      echo "[publish-console-release] WARNING: could not enable anonymous pull on ACR '${acr}' (check RBAC); cross-tenant anonymous import may require manual enablement." >&2
    fi
  else
    echo "[publish-console-release] WARNING: ACR '${acr}' SKU '${sku:-unknown}' does not support anonymous pull (requires Standard or Premium)." >&2
  fi
}

build_migrator_sql() {
  local mdir="$ROOT/migrations"
  printf 'CREATE EXTENSION IF NOT EXISTS pgcrypto;\nCREATE EXTENSION IF NOT EXISTS "uuid-ossp";\nCREATE EXTENSION IF NOT EXISTS vector;\n'
  local ordered rel
  ordered="$({
    jq -r '.files[]' "$mdir/0000_execution_order.json"
    find "$mdir" -maxdepth 1 -type f -name '00[0-9][0-9]_*.sql' ! -name '0000_*' ! -name '0001_*' -printf '%f\n' | sort
  } | awk '!seen[$0]++')"
  while IFS= read -r rel; do
    [[ -n "$rel" && -f "$mdir/$rel" ]] || continue
    printf '\n-- %s\n' "$rel"
    cat "$mdir/$rel"
    printf '\n'
  done <<<"$ordered"
}

ensure_acr_anonymous_pull "$ACR_NAME"

declare -A COMP_DIGESTS=()
declare -A COMP_REPOS=(
  ["console-v1"]="fdai-console-v1"
  ["operator-service"]="fdai-operator-service"
  ["core-control-plane"]="fdai-core-control-plane"
  ["isolated-executor"]="fdai-isolated-executor"
  ["pg-migrator"]="fdai-pg-migrator"
  ["lifecycle-agent"]="fdai-lifecycle-agent"
)

# Resolve the sha256 digest of ${ACR_LOGIN}/<repo>:<tag>. ARM metadata can lag
# a fresh push (geo-replicated Premium registries), so retry, then ask the registry
# directly with the push credentials. Prints the digest, or nothing.
resolve_tag_digest() {
  local repo="$1" max="${2:-6}" tag="${3:-$IMAGE_TAG}" dg="" attempt
  for ((attempt = 1; attempt <= max; attempt++)); do
    dg="$(az acr manifest list-metadata -r "$ACR_NAME" -n "$repo" \
      --query "[?tags != null && contains(tags, '${tag}')].digest | [0]" -o tsv 2>/dev/null || true)"
    [[ "$dg" =~ ^sha256:[0-9a-f]{64}$ ]] && { printf '%s' "$dg"; return 0; }
    if [[ "$DRY_RUN" -eq 0 ]]; then
      dg="$(docker buildx imagetools inspect "${ACR_LOGIN}/${repo}:${tag}" \
        --format '{{.Manifest.Digest}}' 2>/dev/null || true)"
      [[ "$dg" =~ ^sha256:[0-9a-f]{64}$ ]] && { printf '%s' "$dg"; return 0; }
    else
      return 0
    fi
    [[ "$attempt" -lt "$max" ]] || break
    echo "[publish-console-release] digest for ${repo}:${tag} not visible yet (attempt ${attempt}/${max}); retrying..." >&2
    sleep $((attempt * 5))
  done
  return 0
}

# shellcheck source=../../build/sign-image.sh
source "$ROOT/scripts/build/sign-image.sh"

# Installations check the signatures with FDAI's own code and the Sigstore keys that it contains. The Lifecycle
# Agent image has that code, so a new Sigstore key or format stops the release here and not at a customer.
check_signatures_as_customers_do() {
  local agent="${COMP_DIGESTS[lifecycle-agent]:-}" comp
  local -a images=() run=(timeout 180 docker run --rm)
  [[ -n "$agent" ]] || return 0
  # A publisher with its own workflow tells its installations the same name.
  if [[ "${GITHUB_REPOSITORY:-dotnetpower/fdai}" != "dotnetpower/fdai" ]]; then
    run+=(-e "FDAI_IMAGE_SIGNER_IDENTITY=${GITHUB_SERVER_URL:-https://github.com}/${GITHUB_WORKFLOW_REF}")
  fi
  run+=(--entrypoint /usr/local/bin/fdai-agent "${ACR_LOGIN}/${COMP_REPOS[lifecycle-agent]}@${agent}")
  if [[ "$("${run[@]}" --help 2>/dev/null)" != *verify-image-signatures* ]]; then
    echo "[publish-console-release] The Lifecycle Agent of this release is too old to check image signatures; skipping that check."
    return 0
  fi
  for comp in "${!COMP_DIGESTS[@]}"; do
    [[ -z "${COMP_DIGESTS[$comp]}" ]] || images+=("${COMP_REPOS[$comp]}@${COMP_DIGESTS[$comp]}")
  done
  images+=("fdai-pgvector@${PGVECTOR_PINNED_IMAGE##*@}")
  "${run[@]}" verify-image-signatures "$VERSION" "$ACR_LOGIN" "${images[@]}" >/dev/null || return 1
  echo "[publish-console-release] The installation check accepts the signatures of ${#images[@]} images."
}

mirror_single_image() {
  local repo="$1" dg="$2" tag="${3:-$IMAGE_TAG}"
  [[ -n "$MIRROR_ACR" && "$MIRROR_ACR" != "$ACR_NAME" && -n "$dg" ]] || return 0
  if [[ "$DRY_RUN" -eq 1 ]]; then
    echo "[publish-console-release] (dry-run) Would mirror ${repo}@${dg} -> ${MIRROR_ACR}"
    return 0
  fi
  if az acr manifest show-metadata --registry "$MIRROR_ACR" --name "${repo}@${dg}" -o none 2>/dev/null; then
    echo "[publish-console-release] Mirror ${MIRROR_ACR} already contains ${repo}@${dg}; skipping import."
    return 0
  fi
  az acr import -n "$MIRROR_ACR" \
    --source "${ACR_LOGIN}/${repo}@${dg}" \
    -t "${repo}:${tag}" \
    --force -o none
  echo "[publish-console-release] Mirrored ${repo}@${dg} -> ${MIRROR_ACR}"
}

# The version that a component states about itself: its variable and its label, one per line.
image_versions() { # <component>
  docker buildx imagetools inspect "${ACR_LOGIN}/${COMP_REPOS[$1]}@${COMP_DIGESTS[$1]}" --format '{{json .Image}}' \
    | jq -r '.config | ([.Env[]? | select(startswith("FDAI_PRODUCT_VERSION=")) | ltrimstr("FDAI_PRODUCT_VERSION=")] | last // "none"),
        (.Labels["org.opencontainers.image.version"] // "none")'
}

# CI builds the images before the release has a version, so the Console would state 0.0.0-ci in its health
# check, its status code and its diagnostic file. This writes the version into the settings of the scanned
# image and keeps its layers. The new digest goes to the mirror, the signature and the release.
VERSIONED_COMPS=(core-control-plane operator-service console-v1)
write_release_version() {
  local comp image dg
  for comp in "${VERSIONED_COMPS[@]}"; do
    [[ "$(image_versions "$comp")" != "${VERSION}"$'\n'"${VERSION}" ]] || continue
    image="${ACR_LOGIN}/${COMP_REPOS[$comp]}"
    docker buildx build --push --provenance=false --metadata-file "$WORK_TMP/version-${comp}.json" \
      -t "${image}:${IMAGE_TAG}" - >/dev/null <<DOCKERFILE || return 1
FROM ${image}@${COMP_DIGESTS[$comp]}
ENV FDAI_PRODUCT_VERSION=${VERSION}
LABEL org.opencontainers.image.version=${VERSION}
DOCKERFILE
    dg="$(jq -r '."containerimage.digest" // empty' "$WORK_TMP/version-${comp}.json")" || return 1
    [[ "$dg" =~ ^sha256:[0-9a-f]{64}$ ]] || { echo "ERROR: no digest for ${comp} with version ${VERSION}" >&2; return 1; }
    COMP_DIGESTS["$comp"]="$dg"
    echo "[publish-console-release] Wrote version ${VERSION} into ${comp} -> ${image}@${dg}"
  done
}

# Reads the images back from the registry. An empty version, 0.0.0 or another version stops the release.
check_release_version() {
  local comp found failed=0
  for comp in "${VERSIONED_COMPS[@]}"; do
    found="$(image_versions "$comp")" || found="unreadable"
    [[ "$found" == "${VERSION}"$'\n'"${VERSION}" ]] && continue
    echo "${comp} states version '${found//$'\n'/ / }' instead of '${VERSION}'" >&2
    failed=1
  done
  return "$failed"
}

WORK_TMP="$(mktemp -d /tmp/fdai-publish-work-XXXXXX)"
trap 'rm -rf "${WORK_TMP:-}" "${mig_work:-}"' EXIT

if [[ "$SKIP_BUILD" -eq 0 ]]; then
  if [[ "$ALREADY_REGISTERED" -gt 0 ]]; then
    echo "ERROR: release '${VERSION}' is already registered on Release Hub (releases are immutable). Use --skip-build to promote an existing release or choose a new SemVer." >&2
    exit 1
  fi
  if [[ "$TRIVY_SCAN" -eq 1 ]]; then
    command -v trivy >/dev/null 2>&1 || { echo "ERROR: --trivy-scan requires 'trivy' on PATH" >&2; exit 1; }
  fi
  if [[ "$ONLY_AGENT" -eq 1 ]]; then
    echo "[publish-console-release] Building/verifying fdai-lifecycle-agent in ${ACR_LOGIN} (commit=${SOURCE_COMMIT:0:10}, cgu=${release_codegen_units}, lto=${release_lto})..."
  else
    echo "[publish-console-release] Building and pushing stack to ${ACR_LOGIN} (tag=${IMAGE_TAG}, commit=${SOURCE_COMMIT:0:10}, schema=${SCHEMA_TARGET}, cgu=${release_codegen_units}, lto=${release_lto})..."
  fi
  if [[ "$DRY_RUN" -eq 0 ]]; then
    az acr login -n "$ACR_NAME" >/dev/null
    rust_base_image="rust:1-bookworm"
    debian_base_image="debian:bookworm-slim"
    migrator_base_image="${ALPINE_PINNED_IMAGE}"
    if [[ "$ONLY_AGENT" -eq 0 ]]; then
      (
        if az acr repository show-tags -n "$ACR_NAME" --repository docker-hub/library/rust --query "contains(@, '1-bookworm')" -o tsv 2>/dev/null | grep -qx 'true' \
          || az acr cache show -r "$ACR_NAME" -n cache-rust -o none 2>/dev/null; then
          printf '%s' "${ACR_LOGIN}/docker-hub/library/rust:1-bookworm" > "$WORK_TMP/base-rust"
        fi
      ) &
      probe_rust_pid=$!
      (
        if az acr repository show-tags -n "$ACR_NAME" --repository docker-hub/library/debian --query "contains(@, 'bookworm-slim')" -o tsv 2>/dev/null | grep -qx 'true' \
          || az acr cache show -r "$ACR_NAME" -n cache-debian -o none 2>/dev/null; then
          printf '%s' "${ACR_LOGIN}/docker-hub/library/debian:bookworm-slim" > "$WORK_TMP/base-debian"
        fi
      ) &
      probe_debian_pid=$!
      (
        if az acr repository show-tags -n "$ACR_NAME" --repository docker-hub/library/alpine --query "contains(@, '3.23')" -o tsv 2>/dev/null | grep -qx 'true' \
          || az acr cache show -r "$ACR_NAME" -n cache-alpine -o none 2>/dev/null; then
          printf '%s' "${ACR_LOGIN}/docker-hub/library/alpine:3.23" > "$WORK_TMP/base-alpine"
        fi
      ) &
      probe_alpine_pid=$!
      wait "$probe_rust_pid" "$probe_debian_pid" "$probe_alpine_pid"
      [[ -s "$WORK_TMP/base-rust" ]] && rust_base_image="$(cat "$WORK_TMP/base-rust")"
      [[ -s "$WORK_TMP/base-debian" ]] && debian_base_image="$(cat "$WORK_TMP/base-debian")"
      [[ -s "$WORK_TMP/base-alpine" ]] && migrator_base_image="$(cat "$WORK_TMP/base-alpine")"
    fi

    # Persistent BuildKit cache mount for the Cargo target dir: reuses unchanged workspace
    # crates across runs on persistent (keep-state) builders. Set FDAI_TARGET_CACHE=0 to disable.
    target_cache="${FDAI_TARGET_CACHE:-1}"
    # Optional shared Azure Blob sccache (passwordless Workload Identity via BuildKit secret).
    sccache_build_args=()
    if [[ -n "${SCCACHE_AZURE_STORAGE_ACCOUNT:-}" && -n "${SCCACHE_AZURE_FEDERATED_TOKEN_FILE:-}" && -s "${SCCACHE_AZURE_FEDERATED_TOKEN_FILE}" ]]; then
      sccache_build_args=(
        --build-arg "SCCACHE_AZURE_STORAGE_ACCOUNT=${SCCACHE_AZURE_STORAGE_ACCOUNT}"
        --build-arg "SCCACHE_AZURE_BLOB_CONTAINER=${SCCACHE_AZURE_BLOB_CONTAINER:-sccache}"
        --build-arg "AZURE_TENANT_ID=${AZURE_TENANT_ID:-}"
        --build-arg "AZURE_CLIENT_ID=${AZURE_CLIENT_ID:-}"
        --secret "id=azure_federated_token,src=${SCCACHE_AZURE_FEDERATED_TOKEN_FILE}"
      )
    fi
    trivy_db_args=()
    # Fail closed on any fixable MEDIUM/HIGH/CRITICAL vulnerability or secret while ignoring
    # upstream OS will_not_fix/fix_deferred entries (for example Debian bookworm-slim).
    # The in-memory scan cache lets the parallel scans below run together: the default file
    # cache is locked by one process, and the others fail with a timeout.
    scan_image() {
      local img="$1"
      shift
      echo "[publish-console-release] Running Trivy vulnerability scan on ${img}..."
      trivy image --exit-code 1 --severity MEDIUM,HIGH,CRITICAL \
        --ignore-unfixed \
        --skip-version-check \
        --cache-backend memory \
        "${trivy_db_args[@]}" \
        "$@" \
        --ignorefile "$ROOT/.trivyignore.yaml" \
        "$img" || return 1
      # The first scan refreshed the vulnerability DB; later images in this run reuse it.
      trivy_db_args=(--skip-db-update --skip-java-db-update)
    }

    early_mirror_pids=()
    early_mirror_names=()
    if [[ -n "$MIRROR_ACR" && "$MIRROR_ACR" != "$ACR_NAME" ]]; then
      ensure_acr_anonymous_pull "$MIRROR_ACR"
    fi

    if [[ "$ONLY_AGENT" -eq 0 ]]; then
      # Check/build/scan/push fdai-pg-migrator FIRST: it takes only seconds, refreshes the
      # Trivy DB once upfront for all parallel scans below, and fails fast on base-image
      # CVEs before spending minutes compiling Rust services.
      mig_work="$(mktemp -d /tmp/fdai-publish-migrator-XXXXXX)"
      build_migrator_sql > "$mig_work/migrations.sql"
      # Ledger runner: applies each migration file at most once (public.fdai_schema_migrations).
      # shellcheck source=lib/az-common.sh
      source "$ROOT/scripts/deployment/azure/lib/az-common.sh"
      fdai_ledger_migrator_script > "$mig_work/run-migrations.sh"
      chmod 0755 "$mig_work/run-migrations.sh"
      chmod 0644 "$mig_work/migrations.sql"
      mig_content_hash="$({ printf 'alpine-3.23-apk-upgrade-non-root-v2\n'; cat "$mig_work/migrations.sql" "$mig_work/run-migrations.sh"; } | sha256sum | cut -c1-12)"
      mig_cache_tag="mig-${mig_content_hash}"
      mig_tag="${ACR_LOGIN}/fdai-pg-migrator:${IMAGE_TAG}"
      mig_cache_full_tag="${ACR_LOGIN}/fdai-pg-migrator:${mig_cache_tag}"
      mig_reused=0
      # Always bypass local Docker layer cache on fresh migrator builds (~2-3s) so
      # `apk upgrade --no-cache` never reuses a weeks-old runner layer when migrations change.
      mig_build_args=(--no-cache)
      if az acr repository show-tags -n "$ACR_NAME" --repository fdai-pg-migrator --query "contains(@, '${mig_cache_tag}')" -o tsv 2>/dev/null | grep -qx 'true'; then
        # A cached image can predate a newly fixable vulnerability: rescan it before reuse and
        # rebuild without layer cache when it no longer passes.
        # Retag registry-side with the push credentials already in use. `az acr import`
        # needs the importImage RBAC action, which the CI publisher identity lacks.
        if [[ "$TRIVY_SCAN" -eq 1 ]] && ! scan_image "$mig_cache_full_tag"; then
          echo "[publish-console-release] WARN: cached fdai-pg-migrator:${mig_cache_tag} failed its Trivy scan; rebuilding." >&2
          trivy_db_args=(--skip-db-update --skip-java-db-update)
          mig_build_args=(--no-cache)
        elif docker buildx imagetools create -t "$mig_tag" "$mig_cache_full_tag"; then
          echo "[publish-console-release] Reused cached fdai-pg-migrator:${mig_cache_tag} -> ${IMAGE_TAG} (migrations unchanged)."
          mig_reused=1
        else
          echo "[publish-console-release] WARN: could not retag cached fdai-pg-migrator:${mig_cache_tag}; rebuilding." >&2
        fi
      fi
      if [[ "$mig_reused" -eq 0 ]]; then
        cat > "$mig_work/Dockerfile" <<MIG_DOCKER_EOF
FROM ${migrator_base_image}
RUN apk upgrade --no-cache && apk add --no-cache postgresql16-client
COPY migrations.sql /tmp/fdai-migrations.sql
COPY run-migrations.sh /usr/local/bin/fdai-run-migrations.sh
USER 65532:65532
ENTRYPOINT ["/usr/local/bin/fdai-run-migrations.sh"]
MIG_DOCKER_EOF
        docker build "${mig_build_args[@]}" -f "$mig_work/Dockerfile" \
          --label "org.opencontainers.image.revision=${SOURCE_COMMIT}" \
          --label "org.opencontainers.image.version=${VERSION}" \
          -t "$mig_tag" -t "$mig_cache_full_tag" "$mig_work"
        if [[ "$TRIVY_SCAN" -eq 1 ]]; then
          scan_image "$mig_tag"
        fi
        docker push "$mig_tag"
        docker push "$mig_cache_full_tag"
      fi
      rm -rf "$mig_work"
      mig_work=""

      if [[ -n "$MIRROR_ACR" && "$MIRROR_ACR" != "$ACR_NAME" ]]; then
        (
          dg="$(resolve_tag_digest "fdai-pg-migrator")"
          if [[ "$dg" =~ ^sha256:[0-9a-f]{64}$ ]]; then
            printf '%s' "$dg" > "$WORK_TMP/digest-pg-migrator"
            mirror_single_image "fdai-pg-migrator" "$dg" "$IMAGE_TAG"
          fi
        ) &
        early_mirror_pids+=("$!")
        early_mirror_names+=("fdai-pg-migrator")
      fi

      console_stack_bin_args="-p fdai-console-v1 --bin fdai-console-v1 -p fdai-operator-service --bin fdai-operator-service -p fdai-core-control-plane --bin fdai-core-control-plane --bin fdai-aks-observer -p fdai-isolated-executor --bin fdai-isolated-executor"
      common_build_args=(
        -f "$ROOT/deploy_rs/Dockerfile.distroless"
        --build-arg "RUST_BASE_IMAGE=${rust_base_image}"
        --build-arg "DEBIAN_BASE_IMAGE=${debian_base_image}"
        --build-arg "FDAI_BUILD_BIN_ARGS=${console_stack_bin_args}"
        --build-arg "CARGO_PROFILE_RELEASE_CODEGEN_UNITS=${release_codegen_units}"
        --build-arg "CARGO_PROFILE_RELEASE_LTO=${release_lto}"
        --build-arg "FDAI_TARGET_CACHE=${target_cache}"
        --build-arg "FDAI_PRODUCT_VERSION=${VERSION}"
        "${sccache_build_args[@]}"
        --label "org.opencontainers.image.revision=${SOURCE_COMMIT}"
        --label "org.opencontainers.image.version=${VERSION}"
      )
      build_stack_target() {
        local target="$1" full_tag="$2"
        shift 2
        local extra_build_args=("$@")
        if [[ -n "$BUILDX_CACHE_REF" ]]; then
          local buildx_args=(
            "${common_build_args[@]}"
            ${extra_build_args[@]+"${extra_build_args[@]}"}
            --target "$target"
            --cache-from "type=registry,ref=${BUILDX_CACHE_REF}"
            --load
            -t "$full_tag"
          )
          docker buildx build "${buildx_args[@]}" "$ROOT"
        elif [[ -n "$BUILDX_CACHE_SCOPE" ]]; then
          local buildx_args=(
            "${common_build_args[@]}"
            ${extra_build_args[@]+"${extra_build_args[@]}"}
            --target "$target"
            --cache-from "type=gha,scope=${BUILDX_CACHE_SCOPE}"
            --load
            -t "$full_tag"
          )
          docker buildx build "${buildx_args[@]}" "$ROOT"
        else
          docker build "${common_build_args[@]}" \
            ${extra_build_args[@]+"${extra_build_args[@]}"} \
            --target "$target" \
            -t "$full_tag" \
            "$ROOT"
        fi
      }

      console_tag="${ACR_LOGIN}/fdai-console-v1:${IMAGE_TAG}"
      operator_tag="${ACR_LOGIN}/fdai-operator-service:${IMAGE_TAG}"
      core_tag="${ACR_LOGIN}/fdai-core-control-plane:${IMAGE_TAG}"
      executor_tag="${ACR_LOGIN}/fdai-isolated-executor:${IMAGE_TAG}"

      scan_console_with_cache_retry() {
        if scan_image "$console_tag"; then
          return 0
        fi
        echo "[publish-console-release] WARN: fdai-console-v1 failed Trivy scan; rebuilding console-runtime-base without layer cache to pick up fresh Debian security patches..." >&2
        trivy_db_args=(--skip-db-update --skip-java-db-update)
        if [[ -n "$BUILDX_CACHE_REF" || -n "$BUILDX_CACHE_SCOPE" ]]; then
          build_stack_target "console" "$console_tag" --no-cache-filter console-runtime-base
        else
          build_stack_target "console" "$console_tag" --no-cache
        fi
        scan_image "$console_tag"
      }

      # The remote BuildKit cache takes about a minute to upload, and no image needs it, so it goes up
      # beside the pushes. The next build only starts slower when the upload fails.
      export_stack_cache() {
        local cache_from cache_to
        if [[ -n "$BUILDX_CACHE_REF" ]]; then
          cache_from="type=registry,ref=${BUILDX_CACHE_REF}"
          cache_to="type=registry,ref=${BUILDX_CACHE_REF},mode=max,image-manifest=true,oci-mediatypes=true"
        elif [[ -n "$BUILDX_CACHE_SCOPE" ]]; then
          cache_from="type=gha,scope=${BUILDX_CACHE_SCOPE}"
          cache_to="type=gha,mode=max,scope=${BUILDX_CACHE_SCOPE}"
        else
          return 0
        fi
        docker buildx build "${common_build_args[@]}" --target console \
          --cache-from "$cache_from" --cache-to "$cache_to" "$ROOT" \
          || echo "[publish-console-release] WARN: could not upload the build cache; the next build starts without it." >&2
      }

      # True when all four images of this commit are in the registry and still pass the scan. The
      # workflow pushes them at merge time, while CI runs, and only after they passed a scan.
      stack_images_are_ready() {
        local tag revision
        for tag in "$console_tag" "$operator_tag" "$core_tag" "$executor_tag"; do
          revision="$(docker buildx imagetools inspect "$tag" --format '{{json .Image}}' 2>/dev/null \
            | jq -r '.config.Labels["org.opencontainers.image.revision"] // empty' 2>/dev/null || true)"
          [[ -n "$SOURCE_COMMIT" && "$revision" == "$SOURCE_COMMIT" ]] || return 1
        done
        if [[ "$TRIVY_SCAN" -eq 1 ]]; then
          for tag in "$console_tag" "$operator_tag" "$core_tag" "$executor_tag"; do
            scan_image "$tag" || return 1
          done
        fi
      }

      stack_reused=0
      if [[ "$REUSE_TAGGED_IMAGES" -eq 1 ]] && stack_images_are_ready; then
        echo "[publish-console-release] Reusing the console stack images of ${SOURCE_COMMIT:0:10} that are already in ${ACR_LOGIN}."
        stack_reused=1
      fi

      # Build console first so the shared builder stage runs once; then overlap console's
      # scan+push(+mirror) with parallel operator/core/executor builds+scans+pushes(+mirrors).
      if [[ "$stack_reused" -eq 0 ]]; then
        build_stack_target "console" "$console_tag"
      fi

      # When --trivy-scan is active and pg-migrator was skipped/missing db refresh, ensure
      # the DB is warm before launching parallel scans.
      if [[ "$stack_reused" -eq 0 && "$TRIVY_SCAN" -eq 1 && "${#trivy_db_args[@]}" -eq 0 ]]; then
        scan_console_with_cache_retry
        console_already_scanned=1
      else
        console_already_scanned=0
      fi

      stack_job_pids=()
      (
        cache_pid=""
        if [[ "$stack_reused" -eq 0 ]]; then
          if [[ "$TRIVY_SCAN" -eq 1 && "$console_already_scanned" -eq 0 ]]; then
            scan_console_with_cache_retry
          fi
          export_stack_cache &
          cache_pid=$!
          docker push "$console_tag"
        fi
        if [[ -n "$MIRROR_ACR" && "$MIRROR_ACR" != "$ACR_NAME" ]]; then
          dg="$(resolve_tag_digest "fdai-console-v1")"
          if [[ "$dg" =~ ^sha256:[0-9a-f]{64}$ ]]; then
            printf '%s' "$dg" > "$WORK_TMP/digest-console-v1"
            mirror_single_image "fdai-console-v1" "$dg" "$IMAGE_TAG"
          fi
        fi
        [[ -z "$cache_pid" ]] || wait "$cache_pid"
      ) &
      stack_job_pids+=("$!")

      for pair in "operator:fdai-operator-service:${operator_tag}" "core:fdai-core-control-plane:${core_tag}" \
        "isolated-executor:fdai-isolated-executor:${executor_tag}"; do
        IFS=: read -r target repo full_tag <<<"$pair"
        (
          if [[ "$stack_reused" -eq 0 ]]; then
            build_stack_target "$target" "$full_tag"
            if [[ "$TRIVY_SCAN" -eq 1 ]]; then
              scan_image "$full_tag"
            fi
            docker push "$full_tag"
          fi
          if [[ -n "$MIRROR_ACR" && "$MIRROR_ACR" != "$ACR_NAME" ]]; then
            comp_name="${repo#fdai-}"
            dg="$(resolve_tag_digest "$repo")"
            if [[ "$dg" =~ ^sha256:[0-9a-f]{64}$ ]]; then
              printf '%s' "$dg" > "$WORK_TMP/digest-${comp_name}"
              mirror_single_image "$repo" "$dg" "$IMAGE_TAG"
            fi
          fi
        ) &
        stack_job_pids+=("$!")
      done

      stack_failed=0
      for pid in "${stack_job_pids[@]}"; do
        wait "$pid" || stack_failed=1
      done
      if [[ "$stack_failed" -ne 0 ]]; then
        echo "ERROR: one or more console stack build/scan/push/mirror jobs failed" >&2
        exit 1
      fi
    fi

    if [[ "$ONLY_STACK" -eq 0 ]]; then
      # Build and push the Lifecycle Agent so installers deploy it by signed digest
      # (manifest component `lifecycle-agent`) instead of guessing a mutable tag.
      # Reuse a content-hashed ACR tag (`agent-<sha256[:12]>`) when none of the
      # agent's Dockerfile/Rust/bootstrap inputs changed (same pattern as fdai-pg-migrator).
      agent_content_hash="$(compute_agent_content_hash)"
      agent_cache_tag="agent-${agent_content_hash}"
      agent_tag_name="${IMAGE_TAG}"
      if [[ "$ONLY_AGENT" -eq 1 ]]; then
        agent_tag_name="$agent_cache_tag"
      fi
      agent_tag="${ACR_LOGIN}/fdai-lifecycle-agent:${agent_tag_name}"
      agent_cache_full_tag="${ACR_LOGIN}/fdai-lifecycle-agent:${agent_cache_tag}"
      agent_reused=0
      agent_no_cache_args=()
      if az acr repository show-tags -n "$ACR_NAME" --repository fdai-lifecycle-agent --query "contains(@, '${agent_cache_tag}')" -o tsv 2>/dev/null | grep -qx 'true'; then
        # Same rule as fdai-pg-migrator: a cached image must pass the current scan to be reused.
        if [[ "$TRIVY_SCAN" -eq 1 ]] && ! scan_image "$agent_cache_full_tag"; then
          echo "[publish-console-release] WARN: cached fdai-lifecycle-agent:${agent_cache_tag} failed its Trivy scan; rebuilding." >&2
          trivy_db_args=(--skip-db-update --skip-java-db-update)
          agent_no_cache_args=(--no-cache)
        elif [[ "$ONLY_AGENT" -eq 1 ]]; then
          echo "[publish-console-release] Reused cached fdai-lifecycle-agent:${agent_cache_tag} (agent inputs unchanged)."
          agent_reused=1
        elif docker buildx imagetools create -t "$agent_tag" "$agent_cache_full_tag"; then
          echo "[publish-console-release] Reused cached fdai-lifecycle-agent:${agent_cache_tag} -> ${IMAGE_TAG} (agent inputs unchanged)."
          agent_reused=1
        else
          echo "[publish-console-release] WARN: could not retag cached fdai-lifecycle-agent:${agent_cache_tag}; rebuilding." >&2
        fi
      fi
      if [[ "$agent_reused" -eq 0 ]]; then
        echo "[publish-console-release] Building fdai-lifecycle-agent (Dockerfile.hubs.rust target lifecycle-agent)..."
        agent_build_args=(
          "${agent_no_cache_args[@]}"
          -f "$ROOT/deploy_rs/Dockerfile.hubs.rust"
          --target lifecycle-agent
          --build-arg "FDAI_BUILD_SHA=${SOURCE_COMMIT}"
          --build-arg "CARGO_PROFILE_RELEASE_CODEGEN_UNITS=${release_codegen_units}"
          --build-arg "CARGO_PROFILE_RELEASE_LTO=${release_lto}"
          "${sccache_build_args[@]}"
          --label "org.opencontainers.image.revision=${SOURCE_COMMIT}"
          --label "org.opencontainers.image.version=${VERSION}"
        )
        agent_tag_flags=(-t "$agent_tag")
        if [[ "$agent_tag" != "$agent_cache_full_tag" ]]; then
          agent_tag_flags+=(-t "$agent_cache_full_tag")
        fi
        if [[ -n "$BUILDX_CACHE_REF" ]]; then
          agent_cache_ref="${BUILDX_CACHE_REF}-lifecycle-agent"
          docker buildx build "${agent_build_args[@]}" \
            --cache-from "type=registry,ref=${agent_cache_ref}" \
            --cache-to "type=registry,ref=${agent_cache_ref},mode=max,image-manifest=true,oci-mediatypes=true" \
            --load \
            "${agent_tag_flags[@]}" "$ROOT"
        elif [[ -n "$BUILDX_CACHE_SCOPE" ]]; then
          agent_cache_scope="${BUILDX_CACHE_SCOPE}-lifecycle-agent"
          docker buildx build "${agent_build_args[@]}" \
            --cache-from "type=gha,scope=${agent_cache_scope}" \
            --cache-to "type=gha,mode=max,scope=${agent_cache_scope}" \
            --load \
            "${agent_tag_flags[@]}" "$ROOT"
        else
          docker build "${agent_build_args[@]}" \
            "${agent_tag_flags[@]}" "$ROOT"
        fi
        if [[ "$TRIVY_SCAN" -eq 1 ]]; then
          scan_image "$agent_tag"
        fi
        docker push "$agent_tag"
        if [[ "$agent_tag" != "$agent_cache_full_tag" ]]; then
          docker push "$agent_cache_full_tag"
        fi
      fi
      if [[ -n "$MIRROR_ACR" && "$MIRROR_ACR" != "$ACR_NAME" ]]; then
        (
          dg="$(resolve_tag_digest "fdai-lifecycle-agent" 6 "$agent_tag_name")"
          if [[ "$dg" =~ ^sha256:[0-9a-f]{64}$ ]]; then
            printf '%s' "$dg" > "$WORK_TMP/digest-lifecycle-agent"
            mirror_single_image "fdai-lifecycle-agent" "$dg" "$agent_tag_name"
          fi
        ) &
        early_mirror_pids+=("$!")
        early_mirror_names+=("fdai-lifecycle-agent")
      fi
    fi

    early_mirror_failed=0
    for idx in "${!early_mirror_pids[@]}"; do
      if ! wait "${early_mirror_pids[$idx]}"; then
        echo "ERROR: failed to mirror ${early_mirror_names[$idx]} -> ${MIRROR_ACR}" >&2
        early_mirror_failed=1
      fi
    done
    if [[ "$early_mirror_failed" -ne 0 ]]; then
      exit 1
    fi
  fi
fi

# Resolve digests in parallel (or validate explicitly provided --component-digest entries).
RESOLVE_COMPS=(core-control-plane operator-service console-v1 isolated-executor pg-migrator lifecycle-agent)
if [[ "$ONLY_STACK" -eq 1 ]]; then
  RESOLVE_COMPS=(core-control-plane operator-service console-v1 isolated-executor pg-migrator)
elif [[ "$ONLY_AGENT" -eq 1 ]]; then
  RESOLVE_COMPS=(lifecycle-agent)
fi

if [[ "${#COMPONENT_DIGEST_ARGS[@]}" -gt 0 ]]; then
  if [[ "$ALREADY_REGISTERED" -gt 0 ]]; then
    echo "ERROR: release '${VERSION}' is already registered on Release Hub (releases are immutable). Use --skip-build without --component-digest to promote an existing release or choose a new SemVer." >&2
    exit 1
  fi
  for entry in "${COMPONENT_DIGEST_ARGS[@]}"; do
    comp="${entry%%=*}"
    dg="${entry#*=}"
    if [[ "$entry" != *=* || -z "${COMP_REPOS[$comp]:-}" ]]; then
      echo "ERROR: invalid --component-digest '${entry}' (expected <component>=sha256:<64 hex>)" >&2
      exit 2
    fi
    if [[ ! "$dg" =~ ^sha256:[0-9a-f]{64}$ ]]; then
      echo "ERROR: invalid digest for '${comp}': '${dg}'" >&2
      exit 2
    fi
    COMP_DIGESTS["$comp"]="$dg"
  done
  for req in core-control-plane operator-service console-v1 isolated-executor pg-migrator lifecycle-agent; do
    if [[ -z "${COMP_DIGESTS[$req]:-}" ]]; then
      echo "ERROR: --component-digest missing required component '${req}'" >&2
      exit 2
    fi
  done
  if [[ "$DRY_RUN" -eq 0 ]]; then
    verify_pids=()
    verify_names=()
    for comp in "${RESOLVE_COMPS[@]}"; do
      repo="${COMP_REPOS[$comp]}"
      dg="${COMP_DIGESTS[$comp]}"
      (
        az acr manifest show-metadata --registry "$ACR_NAME" --name "${repo}@${dg}" -o none 2>/dev/null
      ) &
      verify_pids+=("$!")
      verify_names+=("${repo}@${dg}")
    done
    verify_failed=0
    for idx in "${!verify_pids[@]}"; do
      if ! wait "${verify_pids[$idx]}"; then
        echo "ERROR: ${verify_names[$idx]} is not present in source ACR '${ACR_NAME}'" >&2
        verify_failed=1
      fi
    done
    if [[ "$verify_failed" -ne 0 ]]; then
      exit 1
    fi
    # Attach canonical SemVer tags in the source ACR so installers and operators referencing
    # :<version> alongside @sha256:... find the exact verified digests.
    if [[ -n "$IMAGE_TAG" ]] && command -v docker >/dev/null 2>&1; then
      az acr login -n "$ACR_NAME" >/dev/null
      retag_pids=()
      retag_names=()
      for comp in "${RESOLVE_COMPS[@]}"; do
        repo="${COMP_REPOS[$comp]}"
        dg="${COMP_DIGESTS[$comp]}"
        (
          docker buildx imagetools create -t "${ACR_LOGIN}/${repo}:${IMAGE_TAG}" "${ACR_LOGIN}/${repo}@${dg}" >/dev/null
        ) &
        retag_pids+=("$!")
        retag_names+=("${repo}:${IMAGE_TAG}")
      done
      retag_failed=0
      for idx in "${!retag_pids[@]}"; do
        if ! wait "${retag_pids[$idx]}"; then
          echo "ERROR: failed to attach canonical tag ${retag_names[$idx]} in ACR '${ACR_NAME}'" >&2
          retag_failed=1
        fi
      done
      if [[ "$retag_failed" -ne 0 ]]; then
        exit 1
      fi
    fi
  fi
  for comp in "${RESOLVE_COMPS[@]}"; do
    echo "[publish-console-release] Verified ${comp} -> ${ACR_LOGIN}/${COMP_REPOS[$comp]}@${COMP_DIGESTS[$comp]}"
  done
elif [[ "$SKIP_BUILD" -eq 1 && "$ALREADY_REGISTERED" -gt 0 ]]; then
  echo "[publish-console-release] Release ${VERSION} already registered (--skip-build); reusing existing signed digests for promotion..."
  EXISTING_MANIFEST="$(printf '%s' "$CAT_PREFLIGHT" | jq -r --arg v "$VERSION" '.releases[] | select(.id == $v) | .manifest')"
  for comp in core-control-plane operator-service console-v1 isolated-executor pg-migrator lifecycle-agent; do
    dg="$(printf '%s' "$EXISTING_MANIFEST" | jq -r --arg c "$comp" '.images[]?, .optional_images[]? | select(.component == $c) | .image_digest' | head -n 1)"
    if [[ "$dg" =~ ^sha256:[0-9a-f]{64}$ ]]; then
      COMP_DIGESTS["$comp"]="$dg"
    fi
  done
else
  resolve_pids=()
  for comp in "${RESOLVE_COMPS[@]}"; do
    if [[ -s "$WORK_TMP/digest-${comp}" ]]; then
      continue
    fi
    repo="${COMP_REPOS[$comp]}"
    tag_for_comp="$IMAGE_TAG"
    if [[ "$comp" == "lifecycle-agent" && "$ONLY_AGENT" -eq 1 ]]; then
      tag_for_comp="agent-$(compute_agent_content_hash)"
    fi
    max_attempts=6
    if [[ "$comp" == "pg-migrator" && "$SKIP_BUILD" -eq 1 ]]; then
      max_attempts=1
    fi
    (
      dg="$(resolve_tag_digest "$repo" "$max_attempts" "$tag_for_comp")"
      [[ -n "$dg" ]] && printf '%s' "$dg" > "$WORK_TMP/digest-${comp}"
    ) &
    resolve_pids+=("$!")
  done
  for pid in "${resolve_pids[@]}"; do
    wait "$pid" || true
  done
  for comp in "${RESOLVE_COMPS[@]}"; do
    repo="${COMP_REPOS[$comp]}"
    dg=""
    [[ -f "$WORK_TMP/digest-${comp}" ]] && dg="$(cat "$WORK_TMP/digest-${comp}")"
    if [[ "$dg" =~ ^sha256:[0-9a-f]{64}$ ]]; then
      COMP_DIGESTS["$comp"]="$dg"
      echo "[publish-console-release] Resolved ${comp} -> ${ACR_LOGIN}/${repo}@${dg}"
    elif [[ "$DRY_RUN" -eq 1 ]]; then
      COMP_DIGESTS["$comp"]="sha256:0000000000000000000000000000000000000000000000000000000000000000"
    elif [[ "$SKIP_BUILD" -eq 0 || ( "$comp" != "isolated-executor" && "$comp" != "pg-migrator" && "$comp" != "lifecycle-agent" ) ]]; then
      echo "ERROR: failed to resolve immutable sha256 digest for ${ACR_LOGIN}/${repo}:${IMAGE_TAG} (got '${dg}')" >&2
      exit 1
    fi
  done
fi

if [[ "$BUILD_ONLY" -eq 0 && "$DRY_RUN" -eq 0 ]]; then
  az acr login -n "$ACR_NAME" >/dev/null
  if [[ "$ALREADY_REGISTERED" -eq 0 ]]; then
    if ! write_release_version || ! check_release_version; then
      echo "ERROR: release ${VERSION} is not published, because its images do not state its version" >&2
      exit 1
    fi
  elif ! check_release_version; then
    # The digests of a registered release cannot change, so a promotion only says so.
    echo "[publish-console-release] WARNING: the images of the registered release ${VERSION} do not state its version. Its status code shows no version." >&2
  fi
fi

if [[ -n "$MIRROR_ACR" && "$MIRROR_ACR" != "$ACR_NAME" ]]; then
  if [[ "$SKIP_BUILD" -eq 1 ]]; then
    ensure_acr_anonymous_pull "$MIRROR_ACR"
  fi
  echo "[publish-console-release] Ensuring digest-pinned images are mirrored into target ACR '${MIRROR_ACR}'..."
  mirror_pids=()
  mirror_names=()
  for comp in "${RESOLVE_COMPS[@]}"; do
    repo="${COMP_REPOS[$comp]}"
    dg="${COMP_DIGESTS[$comp]:-}"
    if [[ -z "$dg" ]]; then continue; fi
    if [[ "$DRY_RUN" -eq 0 && "$SKIP_BUILD" -eq 0 && -s "$WORK_TMP/digest-${comp}" && "$BUILD_ONLY" -eq 1 ]]; then
      # Already mirrored in parallel inside build-only mode.
      continue
    fi
    (
      mirror_single_image "$repo" "$dg" "$IMAGE_TAG"
    ) &
    mirror_pids+=("$!")
    mirror_names+=("${repo}@${dg}")
  done
  mirror_failed=0
  for idx in "${!mirror_pids[@]}"; do
    if ! wait "${mirror_pids[$idx]}"; then
      echo "ERROR: failed to mirror ${mirror_names[$idx]} -> ${MIRROR_ACR}" >&2
      mirror_failed=1
    fi
  done
  if [[ "$mirror_failed" -ne 0 ]]; then
    exit 1
  fi
fi

if [[ "$BUILD_ONLY" -eq 1 ]]; then
  if [[ -n "$DIGEST_OUTPUT_FILE" ]]; then
    : > "$DIGEST_OUTPUT_FILE"
    for comp in "${RESOLVE_COMPS[@]}"; do
      printf '%s=%s\n' "$comp" "${COMP_DIGESTS[$comp]}" >> "$DIGEST_OUTPUT_FILE"
    done
  fi
  for comp in "${RESOLVE_COMPS[@]}"; do
    printf '%s=%s\n' "$comp" "${COMP_DIGESTS[$comp]}"
  done
  exit 0
fi

CHANGES_JSON="$(release_changes_json)"
if [[ "$CHANGES_JSON" == "null" ]]; then
  echo "[publish-console-release] No change titles recorded: the commit range since the previous release is not available here."
fi

# Only some installations have the executor. Lifecycle Agents refuse a plan with an app that they do not have, and
# the Hub puts all of `images` into a plan, so the executor stands in a field of its own.
MANIFEST_JSON="$(jq -cn \
  --arg ver "$VERSION" \
  --arg commit "$SOURCE_COMMIT" \
  --arg ptag "v${VERSION}" \
  --arg reg "$ACR_LOGIN" \
  --arg dg_console "${COMP_DIGESTS[console-v1]:-}" \
  --arg dg_operator "${COMP_DIGESTS[operator-service]:-}" \
  --arg dg_core "${COMP_DIGESTS[core-control-plane]:-}" \
  --arg dg_executor "${COMP_DIGESTS[isolated-executor]:-}" \
  --arg dg_migrator "${COMP_DIGESTS[pg-migrator]:-}" \
  --arg dg_agent "${COMP_DIGESTS[lifecycle-agent]:-}" \
  --argjson anon_pull "$([[ "$ENABLE_ANONYMOUS_PULL" -eq 1 ]] && echo true || echo false)" \
  --argjson schema_rev "$SCHEMA_TARGET" \
  --argjson changes "$CHANGES_JSON" \
  '{
    schema_version: "fdai.application-release.v1",
    product: "fdai-console",
    release_id: $ver,
    source_commit: $commit,
    platform_tag: $ptag,
    schema_target: $schema_rev,
    distributions: {
      oci: {
        registry: $reg,
        anonymous_pull: $anon_pull,
        workloads: ["core-control-plane", "operator-service", "console-v1"]
      }
    },
    images: ([
      { component: "core-control-plane", repository: "fdai-core-control-plane", image_digest: $dg_core, image_ref: ($reg + "/fdai-core-control-plane@" + $dg_core) },
      { component: "operator-service", repository: "fdai-operator-service", image_digest: $dg_operator, image_ref: ($reg + "/fdai-operator-service@" + $dg_operator) },
      { component: "console-v1", repository: "fdai-console-v1", image_digest: $dg_console, image_ref: ($reg + "/fdai-console-v1@" + $dg_console) }
    ] + (if $dg_migrator != "" then [
      { component: "pg-migrator", repository: "fdai-pg-migrator", image_digest: $dg_migrator, image_ref: ($reg + "/fdai-pg-migrator@" + $dg_migrator) }
    ] else [] end)
    + (if $dg_agent != "" then [
      { component: "lifecycle-agent", repository: "fdai-lifecycle-agent", image_digest: $dg_agent, image_ref: ($reg + "/fdai-lifecycle-agent@" + $dg_agent) }
    ] else [] end))
  } + (if $dg_executor != "" then { optional_images: [
      { component: "isolated-executor", repository: "fdai-isolated-executor", image_digest: $dg_executor, image_ref: ($reg + "/fdai-isolated-executor@" + $dg_executor) }
    ] } else {} end)
  + (if $changes != null then { changes: $changes } else {} end)')"

if [[ "$DRY_RUN" -eq 1 ]]; then
  echo "[publish-console-release] DRY-RUN manifest:"
  echo "$MANIFEST_JSON" | jq .
  exit 0
fi

# The release names the image itself; its version tag can point to a list that holds the image. Both get a
# signature, so a check by digest and a check by tag succeed.
if [[ "$SIGN_IMAGES" -eq 1 ]]; then
  az acr login -n "$ACR_NAME" >/dev/null
  # Installations also copy the database image from this registry. It isn't part of the release, so they pin
  # the same digest themselves.
  db_image="fdai-pgvector@${PGVECTOR_PINNED_IMAGE##*@}"
  if ! az acr manifest show-metadata --registry "$ACR_NAME" --name "$db_image" -o none 2>/dev/null; then
    az acr import -n "$ACR_NAME" --source "docker.io/pgvector/pgvector@${PGVECTOR_PINNED_IMAGE##*@}" \
      -t fdai-pgvector:pg16 --force -o none
    echo "[publish-console-release] Copied the database image ${db_image} to ${ACR_NAME}."
  fi
  sign_pids=()
  sign_image publish-console-release "${ACR_LOGIN}/${db_image}" &
  sign_pids+=("$!")
  for comp in core-control-plane operator-service console-v1 isolated-executor pg-migrator lifecycle-agent; do
    dg="${COMP_DIGESTS[$comp]:-}"
    [[ -n "$dg" ]] || continue
    (
      image="${ACR_LOGIN}/${COMP_REPOS[$comp]}"
      sign_image publish-console-release "${image}@${dg}" || exit 1
      tag_dg="$(docker buildx imagetools inspect "${image}:${IMAGE_TAG}" --format '{{.Manifest.Digest}}' 2>/dev/null || true)"
      if [[ "$tag_dg" =~ ^sha256:[0-9a-f]{64}$ && "$tag_dg" != "$dg" ]]; then
        sign_image publish-console-release "${image}@${tag_dg}" || exit 1
      fi
    ) &
    sign_pids+=("$!")
  done
  sign_failed=0
  for pid in "${sign_pids[@]}"; do
    wait "$pid" || sign_failed=1
  done
  if [[ "$sign_failed" -ne 0 ]]; then
    echo "ERROR: release ${VERSION} is not published, because an image has no valid signature" >&2
    exit 1
  fi
  check_signatures_as_customers_do || {
    echo "ERROR: release ${VERSION} is not published, because installations would refuse its signatures" >&2
    exit 1
  }
fi

# 1. Upload OCI manifest pointers for each component (skip when promoting an already-registered release).
if [[ "$ALREADY_REGISTERED" -eq 0 ]]; then
  for comp in core-control-plane operator-service console-v1 isolated-executor pg-migrator lifecycle-agent; do
    repo="${COMP_REPOS[$comp]}"
    dg="${COMP_DIGESTS[$comp]:-}"
    [[ -n "$dg" ]] || continue
    oci_body="$(jq -cn \
      --arg dg "$dg" \
      --arg comp "$comp" \
      --arg ver "$VERSION" \
      --arg ref "${ACR_LOGIN}/${repo}@${dg}" \
      '{schemaVersion:2,mediaType:"application/vnd.oci.image.manifest.v1+json",config:{mediaType:"application/vnd.oci.image.config.v1+json",digest:$dg,size:1024},layers:[{mediaType:"application/vnd.oci.image.layer.v1.tar+gzip",digest:$dg,size:4096}],annotations:{"org.opencontainers.image.title":("fdai/"+$comp),"org.opencontainers.image.version":$ver,"org.opencontainers.image.ref.name":$ref}}')"
    rh_api PUT "/v2/fdai/${comp}/manifests/${VERSION}" "$oci_body" >/dev/null
    echo "[publish-console-release] Uploaded OCI manifest fdai/${comp}:${VERSION} (${dg})"
  done
fi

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
      --arg soak "${MIN_SOAK_SECONDS:-}" \
      --arg canaries "${MIN_HEALTHY_CANARIES:-}" \
      --arg obs "${CANARY_OBSERVATIONS_JSON:-}" \
      '{"revision": $rev, "confirmation": $ver, "source_channel": $src, "target_channel": $tgt, "reason": $reason}
      + (if ($tgt == "RELEASE" and $soak != "") then {min_soak_seconds: ($soak | tonumber)} else {} end)
      + (if ($tgt == "RELEASE" and $canaries != "") then {min_healthy_canaries: ($canaries | tonumber)} else {} end)
      + (if ($tgt == "RELEASE" and $obs != "") then {canary_observations: ($obs | fromjson)} else {} end)')"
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
