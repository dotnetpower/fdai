#!/usr/bin/env bash
# Synthetic mock regression suite for publish-console-release.sh. Continues the numbers of
# test-update-console-azure.sh and runs beside it.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)"
SCRIPTS_DIR="$ROOT/scripts/deployment/azure"
TMPDIR_TEST="$(mktemp -d)"
trap 'rm -rf "$TMPDIR_TEST"' EXIT
# shellcheck source=update-console-mocks.sh
source "$(dirname "${BASH_SOURCE[0]}")/update-console-mocks.sh"
write_catalog "2099-01-01T00:00:00Z" "$MOCK_CATALOG_FILE"
export FDAI_ALLOW_UNSIGNED_UPDATE_CATALOG=1
export FDAI_SKIP_M365_MAIL_APP=1
export FDAI_SKIP_MAIL_LOGIC_APP=1

# --- Test 13: publish-console-release.sh --dry-run includes pg-migrator & anonymous_pull ---
echo "[test] 13. publish-console-release.sh --dry-run emits pg-migrator and anonymous_pull=true"
pub_out="$(bash "$SCRIPTS_DIR/publish-console-release.sh" \
  --release-hub-url https://hub.msfdai.com \
  --acr pubfdai \
  --version 1.11.0 \
  --source-commit aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa \
  --dry-run)"
grep -q '"component": "pg-migrator"' <<<"$pub_out"
grep -q '"anonymous_pull": true' <<<"$pub_out"
# An installation without the executor refuses a plan that names it, so the executor isn't one of the `images`.
sed -n '/^{/,/^}/p' <<<"$pub_out" | jq -e '([.images[].component] | index("isolated-executor") == null)
  and (.optional_images | length == 1 and .[0].component == "isolated-executor")' >/dev/null \
  || { echo "FAIL: the executor must stand in optional_images and not in images" >&2; exit 1; }

# --- Test 13b: change titles since the previous release are recorded, and an unknown range is not ---
echo "[test] 13b. publish-console-release.sh records change titles since the newest older release"
CHANGES_REPO="$TMPDIR_TEST/changes-repo"
git init -q "$CHANGES_REPO"
changes_commit() {
  git -C "$CHANGES_REPO" -c user.name=test -c user.email=test@example.invalid -c commit.gpgsign=false \
    -c core.hooksPath=/dev/null commit -q --allow-empty -m "$1"
  git -C "$CHANGES_REPO" rev-parse HEAD
}
c_base="$(changes_commit "chore: base")"
c_prev="$(changes_commit "feat(console): previous release")"
c_fix="$(changes_commit 'fix(hub): keep "quotes" and $(symbols)')"
c_head="$(changes_commit "feat(hub): newest change")"
recorded_changes() (
  # $1 version, $2 commit to publish, $3 JSON array of {id, commit} already registered
  ROOT="$CHANGES_REPO" VERSION="$1" SOURCE_COMMIT="$2"
  CAT_PREFLIGHT="$(jq -cn --argjson known "$3" \
    '{releases: [$known[] | {id, manifest: ({source_commit: .commit} | tojson)}]}')"
  eval "$(sed -n '/^MAX_CHANGE_TITLES=/,/^}/p' "$SCRIPTS_DIR/publish-console-release.sh")"
  release_changes_json
)
known="$(jq -cn --arg base "$c_base" --arg prev "$c_prev" --arg head "$c_head" \
  '[{id:"0.6.9",commit:$base},{id:"0.6.10",commit:$prev},{id:"0.7.0",commit:$head}]')"
changes="$(recorded_changes 0.6.11 "$c_head" "$known")"
jq -e --arg prev "$c_prev" '.since_release == "0.6.10" and .since_commit == $prev and .total == 2
  and .titles == ["feat(hub): newest change", "fix(hub): keep \"quotes\" and $(symbols)"]' <<<"$changes" >/dev/null \
  || { echo "FAIL: change titles must cover the commits since 0.6.10, got: $changes" >&2; exit 1; }
jq -e '.total == 0 and .titles == []' <<<"$(recorded_changes 0.6.11 "$c_prev" "$known")" >/dev/null \
  || { echo "FAIL: a rebuild of the same commit must record zero changes" >&2; exit 1; }
[[ "$(recorded_changes 0.6.11 "$c_base" "$known")" == "null" ]] \
  || { echo "FAIL: a commit older than the previous release must record nothing" >&2; exit 1; }
[[ "$(recorded_changes 0.1.0 "$c_head" "$known")" == "null" ]] \
  || { echo "FAIL: the first release has no range to record" >&2; exit 1; }
missing="$(jq -cn '[{id:"0.6.10",commit:("d"*40)}]')"
[[ "$(recorded_changes 0.6.11 "$c_head" "$missing")" == "null" ]] \
  || { echo "FAIL: a commit missing from a shallow checkout must record nothing" >&2; exit 1; }
[[ "$(recorded_changes 0.6.11 "$c_fix" "$known" | jq '.total')" == "1" ]]
! grep -q '"changes"' <<<"$pub_out" \
  || { echo "FAIL: a manifest without a known range must not claim changes" >&2; exit 1; }

# --- Test 18: publish-console-release.sh --buildx-cache-ref uses registry cache and exports once per stack ---
echo "[test] 18. publish-console-release.sh --buildx-cache-ref reads 4x and exports 1x for console stack + 1x for lifecycle-agent"
cat > "$MOCK_BIN/docker" <<'MOCK_DOCKER'
#!/usr/bin/env bash
set -euo pipefail
echo "DOCKER: $*" >> "$MOCK_LOG"
# A full build knows its version, so the images state it.
case "$*" in
  "buildx build "*FDAI_PRODUCT_VERSION=*|"build "*FDAI_PRODUCT_VERSION=*) sed -E 's/.*FDAI_PRODUCT_VERSION=([^ ]+).*/\1/' <<<"$*" > "$MOCK_LOG.version" ;;
  "buildx imagetools inspect "*"{{json .Image}}"*)
    printf '{"config":{"Env":["FDAI_PRODUCT_VERSION=%s"],"Labels":{"org.opencontainers.image.version":"%s"}}}\n' "$(cat "$MOCK_LOG.version")" "$(cat "$MOCK_LOG.version")" ;;
esac
MOCK_DOCKER
chmod +x "$MOCK_BIN/docker"
: > "$MOCK_LOG"
MOCK_PUBLISH_DIGEST="$DG_CORE" MOCK_PUBLISH_VERSION="1.12.0" \
  bash "$SCRIPTS_DIR/publish-console-release.sh" \
    --release-hub-url https://hub.msfdai.com \
    --acr pubfdai \
    --version 1.12.0 \
    --source-commit aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa \
    --buildx-cache-ref ghcr.io/dotnetpower/fdai/buildcache:release-console-stack >/dev/null
buildx_calls="$(grep -c '^DOCKER: buildx build ' "$MOCK_LOG")"
cache_from_calls="$(grep -c ' --cache-from type=registry,ref=ghcr.io/dotnetpower/fdai/buildcache:release-console-stack ' "$MOCK_LOG")"
cache_to_calls="$(grep -c ' --cache-to type=registry,ref=ghcr.io/dotnetpower/fdai/buildcache:release-console-stack,mode=max,image-manifest=true,oci-mediatypes=true ' "$MOCK_LOG")"
agent_cache_from_calls="$(grep -c ' --cache-from type=registry,ref=ghcr.io/dotnetpower/fdai/buildcache:release-console-stack-lifecycle-agent ' "$MOCK_LOG")"
agent_cache_to_calls="$(grep -c ' --cache-to type=registry,ref=ghcr.io/dotnetpower/fdai/buildcache:release-console-stack-lifecycle-agent,mode=max,image-manifest=true,oci-mediatypes=true ' "$MOCK_LOG")"
[[ "$buildx_calls" -eq 6 ]] || { echo "FAIL: expected 6 docker buildx build calls (4 stack images + 1 cache upload + 1 lifecycle-agent), got $buildx_calls" >&2; exit 1; }
[[ "$cache_from_calls" -eq 5 ]] || { echo "FAIL: expected 5 console registry --cache-from calls, got $cache_from_calls" >&2; exit 1; }
[[ "$cache_to_calls" -eq 1 ]] || { echo "FAIL: expected exactly 1 console registry --cache-to export, got $cache_to_calls" >&2; exit 1; }
[[ "$agent_cache_from_calls" -eq 1 ]] || { echo "FAIL: expected 1 lifecycle-agent registry --cache-from call, got $agent_cache_from_calls" >&2; exit 1; }
[[ "$agent_cache_to_calls" -eq 1 ]] || { echo "FAIL: expected 1 lifecycle-agent registry --cache-to export, got $agent_cache_to_calls" >&2; exit 1; }
grep -q -- '--target lifecycle-agent .*CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16' "$MOCK_LOG" || { echo "FAIL: lifecycle-agent buildx call missing CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16" >&2; exit 1; }

# --- Test 34: publish-console-release.sh reuses cached fdai-lifecycle-agent via imagetools create ---
echo "[test] 34. publish-console-release.sh reuses content-hashed fdai-lifecycle-agent without rebuilding"
: > "$MOCK_LOG"
MOCK_AGENT_CACHE_HIT=1 MOCK_PUBLISH_DIGEST="$DG_CORE" MOCK_PUBLISH_VERSION="1.13.0" \
  bash "$SCRIPTS_DIR/publish-console-release.sh" \
    --release-hub-url https://hub.msfdai.com \
    --acr pubfdai \
    --version 1.13.0 \
    --source-commit aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa \
    --buildx-cache-ref ghcr.io/dotnetpower/fdai/buildcache:release-console-stack >/dev/null
reused_buildx_calls="$(grep -c '^DOCKER: buildx build ' "$MOCK_LOG")"
[[ "$reused_buildx_calls" -eq 5 ]] || { echo "FAIL: expected 5 console docker buildx build calls (4 images + 1 cache upload) when lifecycle-agent is reused, got $reused_buildx_calls" >&2; exit 1; }
grep -q '^DOCKER: buildx imagetools create -t pubfdai.azurecr.io/fdai-lifecycle-agent:1.13.0 pubfdai.azurecr.io/fdai-lifecycle-agent:agent-' "$MOCK_LOG" || {
  echo "FAIL: expected docker buildx imagetools create reuse for fdai-lifecycle-agent" >&2
  exit 1
}

# --- Test 41: every released image, including pg-migrator, is scanned before it reaches the ACR ---
echo "[test] 41. publish-console-release.sh scans fdai-pg-migrator before push and before cached retag"
cat > "$MOCK_BIN/trivy" <<'MOCK_TRIVY'
#!/usr/bin/env bash
echo "TRIVY: $*" >> "$MOCK_LOG"
if [[ -n "${MOCK_TRIVY_FAIL:-}" && "${*: -1}" == *"$MOCK_TRIVY_FAIL"* ]]; then exit 1; fi
MOCK_TRIVY
chmod +x "$MOCK_BIN/trivy"
publish_scanned() {
  : > "$MOCK_LOG"
  MOCK_PUBLISH_DIGEST="$DG_CORE" MOCK_PUBLISH_VERSION="1.12.0" \
    bash "$SCRIPTS_DIR/publish-console-release.sh" --release-hub-url https://hub.msfdai.com --acr pubfdai \
    --version 1.12.0 --source-commit aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa "$@" >"$TMPDIR_TEST/publish.out" 2>&1
}
line_of() { grep -nE -m1 -- "$1" "$MOCK_LOG" | cut -d: -f1; }
publish_scanned --trivy-scan || { cat "$TMPDIR_TEST/publish.out" >&2; echo "FAIL: scanned publish failed" >&2; exit 1; }
for repo in fdai-core-control-plane fdai-operator-service fdai-console-v1 fdai-isolated-executor fdai-pg-migrator fdai-lifecycle-agent; do
  scan_at="$(line_of "^TRIVY: image --exit-code 1 .*/${repo}:")"
  push_at="$(line_of "^DOCKER: (push .*/${repo}:|buildx imagetools create .*/${repo}:)")"
  [[ -n "$scan_at" && -n "$push_at" && "$scan_at" -lt "$push_at" ]] \
    || { echo "FAIL: ${repo} is not scanned before push (scan=${scan_at:-none} push=${push_at:-none})" >&2; exit 1; }
done
# The stack images are scanned in parallel, and the default file cache allows one process at a time.
! grep '^TRIVY: image ' "$MOCK_LOG" | grep -qv -- ' --cache-backend memory ' \
  || { echo "FAIL: parallel Trivy scans must not share the locked file cache" >&2; exit 1; }
if MOCK_TRIVY_FAIL=fdai-pg-migrator publish_scanned --trivy-scan; then
  echo "FAIL: a vulnerable fdai-pg-migrator image must fail the release" >&2; exit 1
fi
! grep -qE '^DOCKER: (push|buildx imagetools create) .*fdai-pg-migrator' "$MOCK_LOG" \
  || { echo "FAIL: a vulnerable fdai-pg-migrator image reached the ACR" >&2; exit 1; }
# Both content-hashed images may be reused only after the cached copy passes the current scan.
for cached in "fdai-pg-migrator mig" "fdai-lifecycle-agent agent"; do
  read -r repo prefix <<<"$cached"
  MOCK_MIG_CACHED=true MOCK_AGENT_CACHE_HIT=1 publish_scanned --trivy-scan \
    || { cat "$TMPDIR_TEST/publish.out" >&2; echo "FAIL: cached publish failed" >&2; exit 1; }
  scan_at="$(line_of "^TRIVY: image .*/${repo}:${prefix}-")"
  retag_at="$(line_of "^DOCKER: buildx imagetools create .*/${repo}:${prefix}-")"
  [[ -n "$scan_at" && -n "$retag_at" && "$scan_at" -lt "$retag_at" ]] \
    || { echo "FAIL: cached ${repo} is not scanned before retag (scan=${scan_at:-none} retag=${retag_at:-none})" >&2; exit 1; }
  if MOCK_MIG_CACHED=true MOCK_AGENT_CACHE_HIT=1 MOCK_TRIVY_FAIL="$repo" publish_scanned --trivy-scan; then
    echo "FAIL: a vulnerable cached ${repo} image must fail the release" >&2; exit 1
  fi
  ! grep -qE "^DOCKER: (push|buildx imagetools create) .*${repo}" "$MOCK_LOG" \
    || { echo "FAIL: a vulnerable cached ${repo} image reached the ACR" >&2; exit 1; }
  grep -qE "^DOCKER: (buildx )?build --no-cache .*${repo}" "$MOCK_LOG" \
    || { echo "FAIL: a rejected cached ${repo} image must be rebuilt without layer cache" >&2; exit 1; }
done

# --- Test 42: split CI modes (--print-agent-hash, --only-stack, --only-agent, --skip-build --component-digest) ---
echo "[test] 42. publish-console-release.sh split modes enforce fail-fast migrator, digest verification, and idempotent mirroring"
cat > "$MOCK_BIN/az_split" <<'MOCK_AZ_SPLIT'
#!/usr/bin/env bash
set -euo pipefail
echo "AZ: $*" >> "$MOCK_LOG"
case "$*" in
  "acr manifest show-metadata "*"--registry mirroracr"*)
    if [[ "${MOCK_MIRROR_HAS_DIGEST:-0}" == "1" ]]; then exit 0; else exit 1; fi
    ;;
  "acr manifest show-metadata "*"--registry pubfdai"*)
    if [[ "${MOCK_SRC_MISSING_DIGEST:-0}" == "1" ]]; then exit 1; else exit 0; fi
    ;;
  "acr show -n "*" --query loginServer"*) echo "pubfdai.azurecr.io" ;;
  "acr show -n "*" --query {sku:sku.name"*) echo '{"sku":"Standard","anon":true}' ;;
  "acr repository show-tags "*"--repository fdai-pg-migrator"*) echo "${MOCK_MIG_CACHED:-false}" ;;
  "acr repository show-tags "*"--repository fdai-lifecycle-agent"*)
    [[ "${MOCK_AGENT_CACHE_HIT:-0}" == "1" ]] && echo "true" || echo "false"
    ;;
  "acr manifest list-metadata "*) echo "${MOCK_PUBLISH_DIGEST:-$DG_CORE}" ;;
  "acr import "*) exit 0 ;;
  *) exit 0 ;;
esac
MOCK_AZ_SPLIT
chmod +x "$MOCK_BIN/az_split"
SPLIT_BIN="$TMPDIR_TEST/split_bin"
mkdir -p "$SPLIT_BIN"
ln -sf "$MOCK_BIN/az_split" "$SPLIT_BIN/az"
for tool in trivy curl; do ln -sf "$MOCK_BIN/$tool" "$SPLIT_BIN/$tool"; done
# A registry that remembers the version of each image. CI images state 0.0.0-ci, and the image that gets
# version V has the digest sha256(repository:V).
export VERSIONS_DIR="$TMPDIR_TEST/image-versions"
cat > "$MOCK_BIN/docker_versions" <<'MOCK_DOCKER_VERSIONS'
#!/usr/bin/env bash
set -euo pipefail
echo "DOCKER: $*" >> "$MOCK_LOG"
mkdir -p "$VERSIONS_DIR"
case "$*" in
  "buildx build --push "*" -")
    [[ "${MOCK_VERSION_BUILD_FAIL:-0}" == 0 ]] || exit 1
    while [[ $# -gt 0 ]]; do case "$1" in --metadata-file) meta="$2" ;; -t) tag="$2" ;; esac; shift; done
    input="$(cat)"
    version="$(sed -n 's/^ENV FDAI_PRODUCT_VERSION=//p' <<<"$input")"
    echo "VERSION-FROM: $(sed -n 's/^FROM //p' <<<"$input") $version" >> "$MOCK_LOG"
    repo="${tag##*/}"; repo="${repo%%:*}"
    digest="$(printf '%s:%s' "$repo" "$version" | sha256sum | cut -d' ' -f1)"
    printf '%s' "${MOCK_WRITTEN_VERSION-$version}" > "$VERSIONS_DIR/$digest"
    printf '{"containerimage.digest":"sha256:%s"}' "$digest" > "$meta" ;;
  "buildx imagetools inspect "*"{{json .Image}}"*)
    version="$(cat "$VERSIONS_DIR/${4##*@sha256:}" 2>/dev/null || echo 0.0.0-ci)"
    printf '{"config":{"Env":["PATH=/bin","FDAI_PRODUCT_VERSION=%s"],"Labels":{"org.opencontainers.image.version":"%s"}}}\n' "$version" "$version" ;;
  "buildx imagetools inspect "*"{{.Manifest.Digest}}"*) echo "${MOCK_TAG_DIGEST:-}" ;;
  "run "*" --help") echo "fdai-agent ${MOCK_AGENT_VERBS-verify-image-signatures}" ;;
  "run "*" verify-image-signatures "*) exit "${MOCK_CUSTOMER_CHECK:-0}" ;;
esac
MOCK_DOCKER_VERSIONS
chmod +x "$MOCK_BIN/docker_versions"
ln -sf "$MOCK_BIN/docker_versions" "$SPLIT_BIN/docker"
versioned_digest() { printf 'sha256:%s' "$(printf '%s:%s' "$1" "$2" | sha256sum | cut -d' ' -f1)"; } # <repository> <version>

hash_off="$(FDAI_RELEASE_LTO=off bash "$SCRIPTS_DIR/publish-console-release.sh" --print-agent-hash)"
hash_thin="$(FDAI_RELEASE_LTO=thin bash "$SCRIPTS_DIR/publish-console-release.sh" --print-agent-hash)"
[[ "$hash_off" =~ ^[0-9a-f]{12}$ && "$hash_thin" =~ ^[0-9a-f]{12}$ && "$hash_off" != "$hash_thin" ]] \
  || { echo "FAIL: agent content hash must be 12-hex and change with FDAI_RELEASE_LTO (off=$hash_off thin=$hash_thin)" >&2; exit 1; }

# --only-stack builds/scans migrator BEFORE console stack and writes 4 digests without calling Release Hub API
: > "$MOCK_LOG"
stack_dg_file="$TMPDIR_TEST/stack.digests"
PATH="$SPLIT_BIN:$PATH" MOCK_PUBLISH_DIGEST="$DG_CORE" \
  bash "$SCRIPTS_DIR/publish-console-release.sh" \
    --only-stack --acr pubfdai --mirror-acr mirroracr --image-tag ci-aaaaaaaaaa \
    --source-commit aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa \
    --trivy-scan --buildx-cache-ref pubfdai.azurecr.io/buildcache:release-console-stack \
    --digest-output-file "$stack_dg_file" >/dev/null
mig_scan_line="$(line_of "^TRIVY: image .*fdai-pg-migrator:ci-aaaaaaaaaa")"
con_build_line="$(line_of "^DOCKER: buildx build .*--target console ")"
[[ -n "$mig_scan_line" && -n "$con_build_line" && "$mig_scan_line" -lt "$con_build_line" ]] \
  || { echo "FAIL: fdai-pg-migrator scan must run before console build (mig=$mig_scan_line con=$con_build_line)" >&2; exit 1; }
for comp in core-control-plane operator-service console-v1 isolated-executor pg-migrator; do
  grep -qx "${comp}=${DG_CORE}" "$stack_dg_file" || { echo "FAIL: missing ${comp} in stack digest output" >&2; exit 1; }
done
! grep -q "fdai-lifecycle-agent" "$MOCK_LOG" || { echo "FAIL: --only-stack must not build lifecycle-agent" >&2; exit 1; }

# --reuse-tagged-images takes the stack of the same commit from the registry, but only after a fresh scan,
# and builds when a tag belongs to another commit or no longer passes.
mv "$SPLIT_BIN/docker" "$SPLIT_BIN/docker.plain"
cat > "$SPLIT_BIN/docker" <<'MOCK_DOCKER_REVISION'
#!/usr/bin/env bash
echo "DOCKER: $*" >> "$MOCK_LOG"
case "$*" in
  "buildx imagetools inspect "*"{{json .Image}}"*)
    printf '{"config":{"Labels":{"org.opencontainers.image.revision":"%s"}}}\n' "$MOCK_REVISION" ;;
esac
MOCK_DOCKER_REVISION
chmod +x "$SPLIT_BIN/docker"
publish_reused() { # <revision in the registry> [image that fails its scan]
  : > "$MOCK_LOG"
  PATH="$SPLIT_BIN:$PATH" MOCK_REVISION="$1" MOCK_TRIVY_FAIL="${2:-}" MOCK_PUBLISH_DIGEST="$DG_CORE" \
    bash "$SCRIPTS_DIR/publish-console-release.sh" \
      --only-stack --reuse-tagged-images --acr pubfdai --mirror-acr mirroracr --image-tag ci-aaaaaaaaaa \
      --source-commit aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa \
      --trivy-scan --buildx-cache-ref pubfdai.azurecr.io/buildcache:release-console-stack \
      --digest-output-file "$stack_dg_file" >/dev/null 2>&1
}
publish_reused aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa || { echo "FAIL: reuse of tagged images failed" >&2; exit 1; }
! grep -qE '^DOCKER: (buildx build |push .*fdai-(console-v1|operator-service|core-control-plane|isolated-executor):)' "$MOCK_LOG" \
  || { echo "FAIL: images of the same commit must be reused without a build" >&2; exit 1; }
for repo in fdai-console-v1 fdai-operator-service fdai-core-control-plane fdai-isolated-executor; do
  grep -q "^TRIVY: image .*/${repo}:ci-aaaaaaaaaa" "$MOCK_LOG" || { echo "FAIL: reused ${repo} was not scanned" >&2; exit 1; }
  grep -q "^AZ: acr import .*/${repo}@${DG_CORE}" "$MOCK_LOG" || { echo "FAIL: reused ${repo} was not mirrored" >&2; exit 1; }
  grep -qx "${repo#fdai-}=${DG_CORE}" "$stack_dg_file" || { echo "FAIL: missing digest of reused ${repo}" >&2; exit 1; }
done
publish_reused bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb || { echo "FAIL: build after a foreign tag failed" >&2; exit 1; }
grep -q '^DOCKER: buildx build .*--target console ' "$MOCK_LOG" || { echo "FAIL: a tag of another commit must not be reused" >&2; exit 1; }
if publish_reused aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa fdai-operator-service; then
  echo "FAIL: a vulnerable reused image must fail the release" >&2; exit 1
fi
grep -q '^DOCKER: buildx build .*--target operator ' "$MOCK_LOG" || { echo "FAIL: a rejected reused image must be rebuilt" >&2; exit 1; }
! grep -q '^AZ: acr import .*fdai-operator-service' "$MOCK_LOG" || { echo "FAIL: a vulnerable reused image reached the mirror" >&2; exit 1; }
mv "$SPLIT_BIN/docker.plain" "$SPLIT_BIN/docker"

# --only-agent writes lifecycle-agent digest and reuses cache when present + clean
: > "$MOCK_LOG"
agent_dg_file="$TMPDIR_TEST/agent.digests"
PATH="$SPLIT_BIN:$PATH" MOCK_AGENT_CACHE_HIT=1 MOCK_PUBLISH_DIGEST="$DG_OP" \
  bash "$SCRIPTS_DIR/publish-console-release.sh" \
    --only-agent --acr pubfdai --mirror-acr mirroracr \
    --source-commit aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa \
    --trivy-scan --buildx-cache-ref pubfdai.azurecr.io/buildcache:release-console-stack \
    --digest-output-file "$agent_dg_file" >/dev/null
grep -qx "lifecycle-agent=${DG_OP}" "$agent_dg_file" || { echo "FAIL: missing lifecycle-agent digest" >&2; exit 1; }
! grep -q '^DOCKER: buildx build ' "$MOCK_LOG" || { echo "FAIL: --only-agent cache hit must not rebuild" >&2; exit 1; }
grep -q "^TRIVY: image .*fdai-lifecycle-agent:agent-${hash_off}" "$MOCK_LOG" \
  || { echo "FAIL: --only-agent cache hit must rescan with Trivy" >&2; exit 1; }

# --skip-build --component-digest skips redundant acr import when mirror already holds digests,
# attaches canonical SemVer tags in source ACR, fails when source lacks digest, and rejects already-registered versions.
: > "$MOCK_LOG"
PATH="$SPLIT_BIN:$PATH" MOCK_MIRROR_HAS_DIGEST=1 MOCK_PUBLISH_VERSION="1.20.0" \
  bash "$SCRIPTS_DIR/publish-console-release.sh" \
    --release-hub-url https://hub.msfdai.com --acr pubfdai --mirror-acr mirroracr \
    --version 1.20.0 --source-commit aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa \
    --skip-build \
    --component-digest "core-control-plane=${DG_CORE}" \
    --component-digest "operator-service=${DG_OP}" --component-digest "isolated-executor=${DG_OP}" \
    --component-digest "console-v1=${DG_WEB}" \
    --component-digest "pg-migrator=${DG_MIG}" \
    --component-digest "lifecycle-agent=${DG_OLD}" >/dev/null
! grep -q '^AZ: acr import ' "$MOCK_LOG" || { echo "FAIL: must skip acr import when mirror already contains digest" >&2; exit 1; }
for repo_pair in "fdai-core-control-plane:${DG_CORE}" "fdai-operator-service:${DG_OP}" "fdai-isolated-executor:${DG_OP}" "fdai-console-v1:${DG_WEB}" "fdai-pg-migrator:${DG_MIG}" "fdai-lifecycle-agent:${DG_OLD}"; do
  r="${repo_pair%%:*}"
  d="${repo_pair#*:}"
  grep -q "^DOCKER: buildx imagetools create -t pubfdai\.azurecr\.io/${r}:1\.20\.0 pubfdai\.azurecr\.io/${r}@${d}$" "$MOCK_LOG" \
    || { echo "FAIL: missing canonical SemVer retag for ${r}:1.20.0" >&2; exit 1; }
done

# CI images state 0.0.0-ci. The publication writes the version into the same scanned images, and mirrors and
# registers what it wrote. An image that still states another version stops the release.
publish_version() { # <version> [argument...]
  local version="$1"
  shift
  : > "$MOCK_LOG"
  PATH="$SPLIT_BIN:$PATH" MOCK_PUBLISH_VERSION="$version" bash "$SCRIPTS_DIR/publish-console-release.sh" \
    --release-hub-url https://hub.msfdai.com --acr pubfdai --mirror-acr mirroracr \
    --version "$version" --source-commit aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa --skip-build "$@" \
    > "$TMPDIR_TEST/version.out" 2>&1
}
CI_DIGESTS=(--component-digest "core-control-plane=${DG_CORE}" --component-digest "operator-service=${DG_OP}" --component-digest "isolated-executor=${DG_OP}"
  --component-digest "console-v1=${DG_WEB}" --component-digest "pg-migrator=${DG_MIG}" --component-digest "lifecycle-agent=${DG_OLD}")
publish_version 1.20.1 "${CI_DIGESTS[@]}" || { cat "$TMPDIR_TEST/version.out" >&2; echo "FAIL: publication with a version failed" >&2; exit 1; }
for repo_pair in "fdai-core-control-plane:${DG_CORE}" "fdai-operator-service:${DG_OP}" "fdai-console-v1:${DG_WEB}"; do
  r="${repo_pair%%:*}"
  new_dg="$(versioned_digest "$r" 1.20.1)"
  grep -qx "VERSION-FROM: pubfdai.azurecr.io/${r}@${repo_pair#*:} 1.20.1" "$MOCK_LOG" || { echo "FAIL: ${r} must get its version on top of the scanned image" >&2; exit 1; }
  grep -q "^AZ: acr import .*/${r}@${new_dg}" "$MOCK_LOG" || { echo "FAIL: the mirror must get ${r} with its version" >&2; exit 1; }
  ! grep -q "^AZ: acr import .*/${r}@${repo_pair#*:}" "$MOCK_LOG" || { echo "FAIL: the mirror got ${r} without a version" >&2; exit 1; }
  grep -q "Uploaded OCI manifest fdai/.* (${new_dg})" "$TMPDIR_TEST/version.out" || { echo "FAIL: the release must name ${r} with its version" >&2; exit 1; }
done
for broken in "MOCK_WRITTEN_VERSION=0.0.0-ci" "MOCK_WRITTEN_VERSION=" "MOCK_VERSION_BUILD_FAIL=1"; do
  if (export "${broken?}"; publish_version 1.20.2 "${CI_DIGESTS[@]}") || grep -q 'Uploaded OCI manifest' "$TMPDIR_TEST/version.out"; then
    echo "FAIL: a release whose images do not state its version must not be published (${broken})" >&2; exit 1
  fi
  grep -q 'do not state its version' "$TMPDIR_TEST/version.out" || { echo "FAIL: the reason is missing (${broken})" >&2; exit 1; }
done
if publish_version 0.0.0 "${CI_DIGESTS[@]}" || publish_version 0.0.0-ci "${CI_DIGESTS[@]}"; then
  echo "FAIL: 0.0.0 must not be published" >&2; exit 1
fi
MOCK_CATALOG_ALREADY_REGISTERED=1.3.0 publish_version 1.3.0 || { cat "$TMPDIR_TEST/version.out" >&2; echo "FAIL: a registered release must stay promotable" >&2; exit 1; }
grep -q 'WARNING: the images of the registered release 1.3.0' "$TMPDIR_TEST/version.out" && ! grep -q '^DOCKER: buildx build' "$MOCK_LOG" \
  || { echo "FAIL: a registered release must be reported and left unchanged" >&2; exit 1; }
if PATH="$SPLIT_BIN:$PATH" MOCK_SRC_MISSING_DIGEST=1 MOCK_PUBLISH_VERSION="1.21.0" \
  bash "$SCRIPTS_DIR/publish-console-release.sh" \
    --release-hub-url https://hub.msfdai.com --acr pubfdai \
    --version 1.21.0 --source-commit aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa \
    --skip-build \
    --component-digest "core-control-plane=${DG_CORE}" \
    --component-digest "operator-service=${DG_OP}" --component-digest "isolated-executor=${DG_OP}" \
    --component-digest "console-v1=${DG_WEB}" \
    --component-digest "pg-migrator=${DG_MIG}" \
    --component-digest "lifecycle-agent=${DG_OLD}" >/dev/null 2>&1; then
  echo "FAIL: --component-digest missing from source ACR must fail closed" >&2
  exit 1
fi
if PATH="$SPLIT_BIN:$PATH" MOCK_CATALOG_ALREADY_REGISTERED="1.3.0" MOCK_PUBLISH_VERSION="1.3.0" \
  bash "$SCRIPTS_DIR/publish-console-release.sh" \
    --release-hub-url https://hub.msfdai.com --acr pubfdai \
    --version 1.3.0 --source-commit aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa \
    --skip-build \
    --component-digest "core-control-plane=${DG_CORE}" \
    --component-digest "operator-service=${DG_OP}" --component-digest "isolated-executor=${DG_OP}" \
    --component-digest "console-v1=${DG_WEB}" \
    --component-digest "pg-migrator=${DG_MIG}" \
    --component-digest "lifecycle-agent=${DG_OLD}" >/dev/null 2>&1; then
  echo "FAIL: --component-digest against an already-registered release must fail closed" >&2
  exit 1
fi

# --sign-images signs every image and the list behind its version tag before the release is registered,
# leaves a signed image alone, and publishes nothing when signing fails.
cat > "$SPLIT_BIN/cosign" <<'MOCK_COSIGN'
#!/usr/bin/env bash
echo "COSIGN: $*" >> "$MOCK_LOG"
ref="${!#}"
case "$1" in
  verify) grep -qxF "$ref" "$MOCK_SIGNED" ;;
  sign) [[ "$ref" != *"${MOCK_SIGN_FAIL:-none}"* ]] && echo "$ref" >> "$MOCK_SIGNED" ;;
esac
MOCK_COSIGN
printf '#!/bin/sh\nexit 0\n' > "$SPLIT_BIN/sleep"
MOCK_TAG_DIGEST="sha256:$(printf 'e%.0s' {1..64})"
export MOCK_TAG_DIGEST
chmod +x "$SPLIT_BIN/cosign" "$SPLIT_BIN/sleep"
export MOCK_SIGNED="$TMPDIR_TEST/signed-images"
: > "$MOCK_SIGNED"
publish_signed() { # <version>
  : > "$MOCK_LOG"
  PATH="$SPLIT_BIN:$PATH" MOCK_PUBLISH_VERSION="$1" GITHUB_SERVER_URL=https://github.com GITHUB_REPOSITORY=example/repo \
    GITHUB_WORKFLOW_REF=example/repo/.github/workflows/release.yml@refs/heads/main ACTIONS_ID_TOKEN_REQUEST_URL=https://token.example \
    bash "$SCRIPTS_DIR/publish-console-release.sh" \
      --release-hub-url https://hub.msfdai.com --acr pubfdai \
      --version "$1" --source-commit aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa \
      --skip-build --sign-images \
      --component-digest "core-control-plane=${DG_CORE}" \
      --component-digest "operator-service=${DG_OP}" --component-digest "isolated-executor=${DG_OP}" \
      --component-digest "console-v1=${DG_WEB}" \
      --component-digest "pg-migrator=${DG_MIG}" \
      --component-digest "lifecycle-agent=${DG_OLD}" > "$TMPDIR_TEST/sign.out" 2>&1
}
if MOCK_SIGN_FAIL=fdai-pg-migrator publish_signed 1.24.0; then
  echo "FAIL: a release with an unsigned image must not be published" >&2
  exit 1
fi
! grep -q 'Uploaded OCI manifest' "$TMPDIR_TEST/sign.out" || { echo "FAIL: registered a release with an unsigned image" >&2; exit 1; }
: > "$MOCK_SIGNED"
if MOCK_SIGN_FAIL=fdai-pgvector publish_signed 1.24.0 || grep -q 'Uploaded OCI manifest' "$TMPDIR_TEST/sign.out"; then
  echo "FAIL: a release without a signed database image must not be published" >&2
  exit 1
fi
if MOCK_CUSTOMER_CHECK=1 publish_signed 1.24.0 || grep -q 'Uploaded OCI manifest' "$TMPDIR_TEST/sign.out"; then
  echo "FAIL: a release that installations would refuse must not be published" >&2
  exit 1
fi
grep -q "^DOCKER: run .*FDAI_IMAGE_SIGNER_IDENTITY=https://github.com/example/repo/.* verify-image-signatures 1.24.0 pubfdai.azurecr.io .*fdai-pg-migrator@${DG_MIG}" "$MOCK_LOG" \
  || { echo "FAIL: the release must be checked as installations check it" >&2; exit 1; }
MOCK_AGENT_VERBS= publish_signed 1.23.0 || { echo "FAIL: a release with an older agent must be published" >&2; exit 1; }
: > "$MOCK_SIGNED"
publish_signed 1.24.0 || { cat "$TMPDIR_TEST/sign.out" >&2; echo "FAIL: signed publish failed" >&2; exit 1; }
[[ "$(sort -u "$MOCK_SIGNED" | wc -l)" == 13 && "$(wc -l < "$MOCK_SIGNED")" == 13 ]] \
  || { echo "FAIL: each of the 6 images, its version tag and the database image must be signed exactly once" >&2; exit 1; }
grep -q '/fdai-pgvector@sha256:' "$MOCK_SIGNED" && grep -q '^DOCKER: run .* verify-image-signatures .*fdai-pgvector@sha256:' "$MOCK_LOG" \
  || { echo "FAIL: the database image must be signed and checked with the release" >&2; exit 1; }
grep -q -- '^COSIGN: verify --certificate-identity https://github.com/example/repo/.github/workflows/release.yml@refs/heads/main ' "$MOCK_LOG" \
  || { echo "FAIL: a signature must be checked against this workflow" >&2; exit 1; }
last_sign="$(grep -n '] Signed ' "$TMPDIR_TEST/sign.out" | tail -1 | cut -d: -f1)"
first_upload="$(grep -n -m1 'Uploaded OCI manifest' "$TMPDIR_TEST/sign.out" | cut -d: -f1)"
[[ -n "$last_sign" && -n "$first_upload" && "$last_sign" -lt "$first_upload" ]] || { echo "FAIL: images must be signed before the release is registered" >&2; exit 1; }
publish_signed 1.24.0 && ! grep -q '^COSIGN: sign ' "$MOCK_LOG" || { echo "FAIL: a signed image must not be signed again" >&2; exit 1; }
if PATH="$SPLIT_BIN:$PATH" env -u GITHUB_WORKFLOW_REF bash "$SCRIPTS_DIR/publish-console-release.sh" \
  --release-hub-url https://hub.msfdai.com --acr pubfdai --version 1.26.0 --skip-build --sign-images >/dev/null 2>&1; then
  echo "FAIL: --sign-images must refuse to run outside a GitHub workflow" >&2
  exit 1
fi

# --- Test 43: FDAI_RELEASE_LTO defaults to off, honors thin override, and rejects invalid values ---
echo "[test] 43. publish-console-release.sh passes CARGO_PROFILE_RELEASE_LTO=off by default and validates overrides"
: > "$MOCK_LOG"
MOCK_PUBLISH_DIGEST="$DG_CORE" MOCK_PUBLISH_VERSION="1.22.0" \
  bash "$SCRIPTS_DIR/publish-console-release.sh" \
    --release-hub-url https://hub.msfdai.com --acr pubfdai \
    --version 1.22.0 --source-commit aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa \
    --buildx-cache-ref pubfdai.azurecr.io/buildcache:release-console-stack >/dev/null
grep -q -- 'CARGO_PROFILE_RELEASE_LTO=off .*--target console ' "$MOCK_LOG" || { echo "FAIL: console build missing CARGO_PROFILE_RELEASE_LTO=off" >&2; exit 1; }
grep -q -- '--target lifecycle-agent .*CARGO_PROFILE_RELEASE_LTO=off' "$MOCK_LOG" || { echo "FAIL: lifecycle-agent build missing CARGO_PROFILE_RELEASE_LTO=off" >&2; exit 1; }
grep -qE '^DOCKER: build --no-cache .*fdai-pg-migrator:1\.22\.0' "$MOCK_LOG" || { echo "FAIL: fresh fdai-pg-migrator build must pass --no-cache so apk upgrade never uses a stale runner layer" >&2; exit 1; }
: > "$MOCK_LOG"
FDAI_RELEASE_LTO=thin MOCK_PUBLISH_DIGEST="$DG_CORE" MOCK_PUBLISH_VERSION="1.23.0" \
  bash "$SCRIPTS_DIR/publish-console-release.sh" \
    --release-hub-url https://hub.msfdai.com --acr pubfdai \
    --version 1.23.0 --source-commit aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa \
    --buildx-cache-ref pubfdai.azurecr.io/buildcache:release-console-stack >/dev/null
grep -q -- 'CARGO_PROFILE_RELEASE_LTO=thin .*--target console ' "$MOCK_LOG" || { echo "FAIL: console build did not honor FDAI_RELEASE_LTO=thin" >&2; exit 1; }
if FDAI_RELEASE_LTO=bogus bash "$SCRIPTS_DIR/publish-console-release.sh" --print-agent-hash >/dev/null 2>&1; then
  echo "FAIL: invalid FDAI_RELEASE_LTO must fail closed" >&2
  exit 1
fi

grep -q 'RUN apk upgrade --no-cache && apk add --no-cache postgresql16-client' "$SCRIPTS_DIR/publish-console-release.sh" \
  || { echo "FAIL: fdai-pg-migrator Dockerfile must run apk upgrade --no-cache before installing postgresql16-client" >&2; exit 1; }
for f in publish-console-release.sh:1 deploy-console-azure.sh:2; do
  [[ "$(grep -A1 -x 'USER 65532:65532' "$SCRIPTS_DIR/${f%:*}" | grep -c 'ENTRYPOINT.*fdai-run-migrations.sh')" == "${f#*:}" ]] \
    || { echo "FAIL: every fdai-pg-migrator Dockerfile in ${f%:*} must run as a non-root user" >&2; exit 1; }
done
grep -q '^ALPINE_PINNED_IMAGE="alpine:3\.23@sha256:' "$SCRIPTS_DIR/publish-console-release.sh" \
  || { echo "FAIL: fdai-pg-migrator must pin supported Alpine 3.23 instead of EOL 3.21" >&2; exit 1; }
! grep -q 'alpine:3\.21' "$SCRIPTS_DIR/publish-console-release.sh" \
  || { echo "FAIL: publish-console-release.sh must not reference EOL alpine:3.21" >&2; exit 1; }

echo "[test] PASS: the publishing checks passed."
