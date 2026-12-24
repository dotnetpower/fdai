#!/usr/bin/env bash
# Generic, customer-agnostic Release Hub publisher for the Pure-Rust FDAI Console stack
# (fdai-console-v1 + fdai-operator-service + fdai-core-control-plane + fdai-pg-migrator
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
#     [--buildx-cache-ref <oci-ref>] \
#     [--buildx-cache-scope <scope>] \
#     [--no-anonymous-pull] \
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
BUILDX_CACHE_REF=""
BUILDX_CACHE_SCOPE=""
ENABLE_ANONYMOUS_PULL=1
SKIP_BUILD=0
DRY_RUN=0
PGVECTOR_PINNED_IMAGE="pgvector/pgvector:pg16@sha256:e838cd233b5941791bc946b55c6bfc7daa2eaab344941e33345e734908a940d5"
ALPINE_PINNED_IMAGE="alpine:3.21@sha256:bc21487101ae47172509130ee1092cc273a831968d64b617776d1f69c81e42ab"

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
    --buildx-cache-ref) BUILDX_CACHE_REF="$2"; shift 2 ;;
    --buildx-cache-scope) BUILDX_CACHE_SCOPE="$2"; shift 2 ;;
    --no-anonymous-pull) ENABLE_ANONYMOUS_PULL=0; shift ;;
    --skip-build) SKIP_BUILD=1; shift ;;
    --dry-run) DRY_RUN=1; shift ;;
    -h|--help)
      sed -n '2,32p' "$0"
      exit 0
      ;;
    *) echo "ERROR: unknown argument '$1'" >&2; exit 2 ;;
  esac
done

if [[ -z "$RELEASE_HUB_URL" || -z "$ACR_NAME" || -z "$VERSION" ]]; then
  echo "ERROR: --release-hub-url, --acr, and --version are required" >&2
  exit 2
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
IMAGE_TAG="${IMAGE_TAG:-$VERSION}"
LABEL="${LABEL:-FDAI Console Stack ${VERSION}}"

# Check whether this release already exists on Release Hub (supports Build Once, Promote Many).
CAT_PREFLIGHT="$(rh_api GET "/v1/catalog" 2>/dev/null || echo '{"releases":[]}')"
ALREADY_REGISTERED="$(printf '%s' "$CAT_PREFLIGHT" | jq -r --arg v "$VERSION" '[.releases[] | select(.id == $v)] | length')"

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

if [[ "$SKIP_BUILD" -eq 0 ]]; then
  if [[ "$ALREADY_REGISTERED" -gt 0 ]]; then
    echo "ERROR: release '${VERSION}' is already registered on Release Hub (releases are immutable). Use --skip-build to promote an existing release or choose a new SemVer." >&2
    exit 1
  fi
  if [[ "$TRIVY_SCAN" -eq 1 ]]; then
    command -v trivy >/dev/null 2>&1 || { echo "ERROR: --trivy-scan requires 'trivy' on PATH" >&2; exit 1; }
  fi
  echo "[publish-console-release] Building and pushing 3-service stack to ${ACR_LOGIN} (tag=${IMAGE_TAG}, commit=${SOURCE_COMMIT:0:10}, schema=${SCHEMA_TARGET})..."
  if [[ "$DRY_RUN" -eq 0 ]]; then
    az acr login -n "$ACR_NAME" >/dev/null
    rust_base_image="rust:1-bookworm"
    debian_base_image="debian:bookworm-slim"
    migrator_base_image="${ALPINE_PINNED_IMAGE}"
    if az acr repository show-tags -n "$ACR_NAME" --repository docker-hub/library/rust --query "contains(@, '1-bookworm')" -o tsv 2>/dev/null | grep -qx 'true' \
      || az acr cache show -r "$ACR_NAME" -n cache-rust -o none 2>/dev/null; then
      rust_base_image="${ACR_LOGIN}/docker-hub/library/rust:1-bookworm"
    fi
    if az acr repository show-tags -n "$ACR_NAME" --repository docker-hub/library/debian --query "contains(@, 'bookworm-slim')" -o tsv 2>/dev/null | grep -qx 'true' \
      || az acr cache show -r "$ACR_NAME" -n cache-debian -o none 2>/dev/null; then
      debian_base_image="${ACR_LOGIN}/docker-hub/library/debian:bookworm-slim"
    fi
    if az acr repository show-tags -n "$ACR_NAME" --repository docker-hub/library/alpine --query "contains(@, '3.21')" -o tsv 2>/dev/null | grep -qx 'true' \
      || az acr cache show -r "$ACR_NAME" -n cache-alpine -o none 2>/dev/null; then
      migrator_base_image="${ACR_LOGIN}/docker-hub/library/alpine:3.21"
    fi
    console_stack_bin_args="-p fdai-console-v1 --bin fdai-console-v1 -p fdai-operator-service --bin fdai-operator-service -p fdai-core-control-plane --bin fdai-core-control-plane"
    # codegen-units=1 serialises LLVM codegen of the three large leaf crates onto ~3 cores
    # (~9 of ~10.5 build minutes on an 8-vCPU runner). 16 units keep thin LTO while using all
    # cores; override with FDAI_RELEASE_CODEGEN_UNITS=1 for a maximally optimised build.
    release_codegen_units="${FDAI_RELEASE_CODEGEN_UNITS:-16}"
    if [[ ! "$release_codegen_units" =~ ^[1-9][0-9]*$ ]]; then
      echo "ERROR: FDAI_RELEASE_CODEGEN_UNITS must be a positive integer (got '${release_codegen_units}')" >&2
      exit 1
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
    common_build_args=(
      -f "$ROOT/deploy_rs/Dockerfile.distroless"
      --build-arg "RUST_BASE_IMAGE=${rust_base_image}"
      --build-arg "DEBIAN_BASE_IMAGE=${debian_base_image}"
      --build-arg "FDAI_BUILD_BIN_ARGS=${console_stack_bin_args}"
      --build-arg "CARGO_PROFILE_RELEASE_CODEGEN_UNITS=${release_codegen_units}"
      --build-arg "FDAI_TARGET_CACHE=${target_cache}"
      "${sccache_build_args[@]}"
      --label "org.opencontainers.image.revision=${SOURCE_COMMIT}"
      --label "org.opencontainers.image.version=${VERSION}"
    )
    trivy_db_args=()
    # Fail closed on any fixable MEDIUM/HIGH/CRITICAL vulnerability or secret while ignoring
    # upstream OS will_not_fix/fix_deferred entries (for example Debian bookworm-slim).
    scan_image() {
      echo "[publish-console-release] Running Trivy vulnerability scan on $1..."
      trivy image --exit-code 1 --severity MEDIUM,HIGH,CRITICAL \
        --ignore-unfixed \
        --skip-version-check \
        "${trivy_db_args[@]}" \
        --ignorefile "$ROOT/.trivyignore.yaml" \
        "$1" || return 1
      # The first scan refreshed the vulnerability DB; later images in this run reuse it.
      trivy_db_args=(--skip-db-update --skip-java-db-update)
    }
    cache_exported=0
    stack_tags=()
    for pair in "console:fdai-console-v1" "operator:fdai-operator-service" "core:fdai-core-control-plane"; do
      target="${pair%%:*}"
      repo="${pair##*:}"
      full_tag="${ACR_LOGIN}/${repo}:${IMAGE_TAG}"
      stack_tags+=("$full_tag")
      if [[ -n "$BUILDX_CACHE_REF" ]]; then
        buildx_args=(
          "${common_build_args[@]}"
          --target "$target"
          --cache-from "type=registry,ref=${BUILDX_CACHE_REF}"
          --load
          -t "$full_tag"
        )
        # All 3 services share the exact same builder stage (same FDAI_BUILD_BIN_ARGS),
        # so exporting the remote BuildKit cache once avoids 3x redundant registry uploads.
        if [[ "$cache_exported" -eq 0 ]]; then
          buildx_args+=(--cache-to "type=registry,ref=${BUILDX_CACHE_REF},mode=max,image-manifest=true,oci-mediatypes=true")
          cache_exported=1
        fi
        docker buildx build "${buildx_args[@]}" "$ROOT"
      elif [[ -n "$BUILDX_CACHE_SCOPE" ]]; then
        buildx_args=(
          "${common_build_args[@]}"
          --target "$target"
          --cache-from "type=gha,scope=${BUILDX_CACHE_SCOPE}"
          --load
          -t "$full_tag"
        )
        if [[ "$cache_exported" -eq 0 ]]; then
          buildx_args+=(--cache-to "type=gha,mode=max,scope=${BUILDX_CACHE_SCOPE}")
          cache_exported=1
        fi
        docker buildx build "${buildx_args[@]}" "$ROOT"
      else
        docker build "${common_build_args[@]}" \
          --target "$target" \
          -t "$full_tag" \
          "$ROOT"
      fi
    done
    if [[ "$TRIVY_SCAN" -eq 1 ]]; then
      # Scan the first image serially to refresh the vulnerability DB once, then scan the
      # remaining images in parallel with --skip-db-update so Trivy never serializes DB downloads.
      scan_image "${stack_tags[0]}"
      scan_pids=()
      for full_tag in "${stack_tags[@]:1}"; do
        scan_image "$full_tag" &
        scan_pids+=("$!")
      done
      scan_failed=0
      for pid in "${scan_pids[@]}"; do
        wait "$pid" || scan_failed=1
      done
      if [[ "$scan_failed" -ne 0 ]]; then
        echo "ERROR: one or more parallel Trivy scans failed" >&2
        exit 1
      fi
    fi
    push_pids=()
    for full_tag in "${stack_tags[@]}"; do
      docker push "$full_tag" &
      push_pids+=("$!")
    done
    push_failed=0
    for pid in "${push_pids[@]}"; do
      wait "$pid" || push_failed=1
    done
    if [[ "$push_failed" -ne 0 ]]; then
      echo "ERROR: one or more parallel docker push calls failed" >&2
      exit 1
    fi

    # Build and push fdai-pg-migrator so remote updates work without a local git checkout
    mig_work="$(mktemp -d /tmp/fdai-publish-migrator-XXXXXX)"
    trap 'rm -rf "${mig_work:-}"' EXIT
    build_migrator_sql > "$mig_work/migrations.sql"
    # Ledger runner: applies each migration file at most once (public.fdai_schema_migrations).
    # shellcheck source=lib/az-common.sh
    source "$ROOT/scripts/deployment/azure/lib/az-common.sh"
    fdai_ledger_migrator_script > "$mig_work/run-migrations.sh"
    chmod 0755 "$mig_work/run-migrations.sh"
    mig_content_hash="$({ printf 'apk-upgrade-v1\n'; cat "$mig_work/migrations.sql" "$mig_work/run-migrations.sh"; } | sha256sum | cut -c1-12)"
    mig_cache_tag="mig-${mig_content_hash}"
    mig_tag="${ACR_LOGIN}/fdai-pg-migrator:${IMAGE_TAG}"
    mig_cache_full_tag="${ACR_LOGIN}/fdai-pg-migrator:${mig_cache_tag}"
    mig_reused=0
    mig_build_args=()
    if az acr repository show-tags -n "$ACR_NAME" --repository fdai-pg-migrator --query "contains(@, '${mig_cache_tag}')" -o tsv 2>/dev/null | grep -qx 'true'; then
      # A cached image can predate a newly fixable vulnerability: rescan it before reuse and
      # rebuild without layer cache when it no longer passes.
      # Retag registry-side with the push credentials already in use. `az acr import`
      # needs the importImage RBAC action, which the CI publisher identity lacks.
      if [[ "$TRIVY_SCAN" -eq 1 ]] && ! scan_image "$mig_cache_full_tag"; then
        echo "[publish-console-release] WARN: cached fdai-pg-migrator:${mig_cache_tag} failed its Trivy scan; rebuilding." >&2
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

    # Build and push the Lifecycle Agent so installers deploy it by signed digest
    # (manifest component `lifecycle-agent`) instead of guessing a mutable tag.
    # Reuse a content-hashed ACR tag (`agent-<sha256[:12]>`) when none of the
    # agent's Dockerfile/Rust/bootstrap inputs changed (same pattern as fdai-pg-migrator).
    agent_tag="${ACR_LOGIN}/fdai-lifecycle-agent:${IMAGE_TAG}"
    agent_content_hash="$(
      (
        cd "$ROOT"
        printf 'cgu=%s\n' "${release_codegen_units}"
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
    )"
    agent_cache_tag="agent-${agent_content_hash}"
    agent_cache_full_tag="${ACR_LOGIN}/fdai-lifecycle-agent:${agent_cache_tag}"
    agent_reused=0
    agent_no_cache_args=()
    if az acr repository show-tags -n "$ACR_NAME" --repository fdai-lifecycle-agent --query "contains(@, '${agent_cache_tag}')" -o tsv 2>/dev/null | grep -qx 'true'; then
      # Same rule as fdai-pg-migrator: a cached image must pass the current scan to be reused.
      if [[ "$TRIVY_SCAN" -eq 1 ]] && ! scan_image "$agent_cache_full_tag"; then
        echo "[publish-console-release] WARN: cached fdai-lifecycle-agent:${agent_cache_tag} failed its Trivy scan; rebuilding." >&2
        agent_no_cache_args=(--no-cache)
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
        "${sccache_build_args[@]}"
        --label "org.opencontainers.image.revision=${SOURCE_COMMIT}"
        --label "org.opencontainers.image.version=${VERSION}"
      )
      if [[ -n "$BUILDX_CACHE_REF" ]]; then
        agent_cache_ref="${BUILDX_CACHE_REF}-lifecycle-agent"
        docker buildx build "${agent_build_args[@]}" \
          --cache-from "type=registry,ref=${agent_cache_ref}" \
          --cache-to "type=registry,ref=${agent_cache_ref},mode=max,image-manifest=true,oci-mediatypes=true" \
          --load \
          -t "$agent_tag" -t "$agent_cache_full_tag" "$ROOT"
      elif [[ -n "$BUILDX_CACHE_SCOPE" ]]; then
        agent_cache_scope="${BUILDX_CACHE_SCOPE}-lifecycle-agent"
        docker buildx build "${agent_build_args[@]}" \
          --cache-from "type=gha,scope=${agent_cache_scope}" \
          --cache-to "type=gha,mode=max,scope=${agent_cache_scope}" \
          --load \
          -t "$agent_tag" -t "$agent_cache_full_tag" "$ROOT"
      else
        docker build "${agent_build_args[@]}" \
          -t "$agent_tag" -t "$agent_cache_full_tag" "$ROOT"
      fi
      if [[ "$TRIVY_SCAN" -eq 1 ]]; then
        scan_image "$agent_tag"
      fi
      docker push "$agent_tag"
      docker push "$agent_cache_full_tag"
    fi
  fi
fi

# Resolve the sha256 digest of ${ACR_LOGIN}/<repo>:${IMAGE_TAG}. ARM metadata can lag
# a fresh push (geo-replicated Premium registries), so retry, then ask the registry
# directly with the push credentials. Prints the digest, or nothing.
resolve_tag_digest() {
  local repo="$1" max="${2:-6}" dg="" attempt
  for ((attempt = 1; attempt <= max; attempt++)); do
    dg="$(az acr manifest list-metadata -r "$ACR_NAME" -n "$repo" \
      --query "[?tags != null && contains(tags, '${IMAGE_TAG}')].digest | [0]" -o tsv 2>/dev/null || true)"
    [[ "$dg" =~ ^sha256:[0-9a-f]{64}$ ]] && { printf '%s' "$dg"; return 0; }
    if [[ "$DRY_RUN" -eq 0 ]]; then
      dg="$(docker buildx imagetools inspect "${ACR_LOGIN}/${repo}:${IMAGE_TAG}" \
        --format '{{.Manifest.Digest}}' 2>/dev/null || true)"
      [[ "$dg" =~ ^sha256:[0-9a-f]{64}$ ]] && { printf '%s' "$dg"; return 0; }
    else
      return 0
    fi
    [[ "$attempt" -lt "$max" ]] || break
    echo "[publish-console-release] digest for ${repo}:${IMAGE_TAG} not visible yet (attempt ${attempt}/${max}); retrying..." >&2
    sleep $((attempt * 5))
  done
  return 0
}

declare -A COMP_DIGESTS=()
declare -A COMP_REPOS=(
  ["console-v1"]="fdai-console-v1"
  ["operator-service"]="fdai-operator-service"
  ["core-control-plane"]="fdai-core-control-plane"
  ["pg-migrator"]="fdai-pg-migrator"
  ["lifecycle-agent"]="fdai-lifecycle-agent"
)

if [[ "$SKIP_BUILD" -eq 1 && "$ALREADY_REGISTERED" -gt 0 ]]; then
  echo "[publish-console-release] Release ${VERSION} already registered (--skip-build); reusing existing signed digests for promotion..."
  EXISTING_MANIFEST="$(printf '%s' "$CAT_PREFLIGHT" | jq -r --arg v "$VERSION" '.releases[] | select(.id == $v) | .manifest')"
  for comp in core-control-plane operator-service console-v1 pg-migrator lifecycle-agent; do
    dg="$(printf '%s' "$EXISTING_MANIFEST" | jq -r --arg c "$comp" '.images[]? | select(.component == $c) | .image_digest' | head -n 1)"
    if [[ "$dg" =~ ^sha256:[0-9a-f]{64}$ ]]; then
      COMP_DIGESTS["$comp"]="$dg"
    fi
  done
else
  for comp in core-control-plane operator-service console-v1; do
    repo="${COMP_REPOS[$comp]}"
    dg="$(resolve_tag_digest "$repo")"
    if [[ ! "$dg" =~ ^sha256:[0-9a-f]{64}$ ]]; then
      if [[ "$DRY_RUN" -eq 1 ]]; then
        dg="sha256:0000000000000000000000000000000000000000000000000000000000000000"
      else
        echo "ERROR: failed to resolve immutable sha256 digest for ${ACR_LOGIN}/${repo}:${IMAGE_TAG} (got '${dg}')" >&2
        exit 1
      fi
    fi
    COMP_DIGESTS["$comp"]="$dg"
    echo "[publish-console-release] Resolved ${comp} -> ${ACR_LOGIN}/${repo}@${dg}"
  done
  # The migrator is only guaranteed to exist when this run built or retagged it.
  mig_dg="$(resolve_tag_digest "fdai-pg-migrator" "$([[ "$SKIP_BUILD" -eq 0 ]] && echo 6 || echo 1)")"
  if [[ "$mig_dg" =~ ^sha256:[0-9a-f]{64}$ ]]; then
    COMP_DIGESTS["pg-migrator"]="$mig_dg"
    echo "[publish-console-release] Resolved pg-migrator -> ${ACR_LOGIN}/fdai-pg-migrator@${mig_dg}"
  elif [[ "$DRY_RUN" -eq 1 ]]; then
    COMP_DIGESTS["pg-migrator"]="sha256:0000000000000000000000000000000000000000000000000000000000000000"
  elif [[ "$SKIP_BUILD" -eq 0 ]]; then
    echo "ERROR: failed to resolve immutable sha256 digest for ${ACR_LOGIN}/fdai-pg-migrator:${IMAGE_TAG} (got '${mig_dg}')" >&2
    exit 1
  fi
  agent_dg="$(az acr manifest list-metadata -r "$ACR_NAME" -n "fdai-lifecycle-agent" \
    --query "[?tags != null && contains(tags, '${IMAGE_TAG}')].digest | [0]" -o tsv 2>/dev/null || true)"
  if [[ "$agent_dg" =~ ^sha256:[0-9a-f]{64}$ ]]; then
    COMP_DIGESTS["lifecycle-agent"]="$agent_dg"
    echo "[publish-console-release] Resolved lifecycle-agent -> ${ACR_LOGIN}/fdai-lifecycle-agent@${agent_dg}"
  elif [[ "$DRY_RUN" -eq 1 ]]; then
    COMP_DIGESTS["lifecycle-agent"]="sha256:0000000000000000000000000000000000000000000000000000000000000000"
  elif [[ "$SKIP_BUILD" -eq 0 ]]; then
    echo "ERROR: failed to resolve immutable sha256 digest for ${ACR_LOGIN}/fdai-lifecycle-agent:${IMAGE_TAG} (got '${agent_dg}')" >&2
    exit 1
  fi
fi

if [[ -n "$MIRROR_ACR" && "$MIRROR_ACR" != "$ACR_NAME" ]]; then
  ensure_acr_anonymous_pull "$MIRROR_ACR"
  echo "[publish-console-release] Mirroring digest-pinned images in parallel into target ACR '${MIRROR_ACR}'..."
  mirror_pids=()
  mirror_names=()
  for comp in core-control-plane operator-service console-v1 pg-migrator lifecycle-agent; do
    repo="${COMP_REPOS[$comp]}"
    dg="${COMP_DIGESTS[$comp]:-}"
    if [[ -z "$dg" ]]; then continue; fi
    if [[ "$DRY_RUN" -eq 0 ]]; then
      (
        az acr import -n "$MIRROR_ACR" \
          --source "${ACR_LOGIN}/${repo}@${dg}" \
          -t "${repo}:${IMAGE_TAG}" \
          --force -o none
        echo "[publish-console-release] Mirrored ${repo}@${dg} -> ${MIRROR_ACR}"
      ) &
      mirror_pids+=("$!")
      mirror_names+=("${repo}@${dg}")
    else
      echo "[publish-console-release] (dry-run) Would mirror ${repo}@${dg} -> ${MIRROR_ACR}"
    fi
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

MANIFEST_JSON="$(jq -cn \
  --arg ver "$VERSION" \
  --arg commit "$SOURCE_COMMIT" \
  --arg ptag "v${VERSION}" \
  --arg reg "$ACR_LOGIN" \
  --arg dg_console "${COMP_DIGESTS[console-v1]:-}" \
  --arg dg_operator "${COMP_DIGESTS[operator-service]:-}" \
  --arg dg_core "${COMP_DIGESTS[core-control-plane]:-}" \
  --arg dg_migrator "${COMP_DIGESTS[pg-migrator]:-}" \
  --arg dg_agent "${COMP_DIGESTS[lifecycle-agent]:-}" \
  --argjson anon_pull "$([[ "$ENABLE_ANONYMOUS_PULL" -eq 1 ]] && echo true || echo false)" \
  --argjson schema_rev "$SCHEMA_TARGET" \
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
  }')"

if [[ "$DRY_RUN" -eq 1 ]]; then
  echo "[publish-console-release] DRY-RUN manifest:"
  echo "$MANIFEST_JSON" | jq .
  exit 0
fi

# 1. Upload OCI manifest pointers for each component (skip when promoting an already-registered release).
if [[ "$ALREADY_REGISTERED" -eq 0 ]]; then
  for comp in core-control-plane operator-service console-v1 pg-migrator lifecycle-agent; do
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
