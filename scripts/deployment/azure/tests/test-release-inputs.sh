#!/usr/bin/env bash
# Regression test for the automatic DEV release: a change of anything that is built into one of the
# five release images has to start a release, or a merged fix never reaches an installation.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)"
WORKFLOW="$ROOT/.github/workflows/release-hub-publish.yml"
fail() { echo "FAIL: $*" >&2; exit 1; }

pattern="$(sed -n "s/^.*if grep -Eq '\(.*\)' <<<\"\$changed\"; then\$/\1/p" "$WORKFLOW")"
[[ -n "$pattern" ]] || fail "the list of release inputs was not found in ${WORKFLOW#"$ROOT/"}"
starts_release() { grep -Eq "$pattern" <<<"$1"; }

inputs=(
  Cargo.lock
  console_rs/src/main.rs
  crates/adapters/fdai-http-runtime/src/lib.rs
  services_rs/core-control-plane/src/main.rs
  services_rs/operator-service/src/main.rs
  migrations/0000_execution_order.json
  lifecycle_rs/agent/src/aca_executor.rs
  tools/fdai-code-analyzer/Cargo.lock
  security/integrity/upstream-signing-key.pub
  deploy_rs/Dockerfile.distroless
  deploy_rs/Dockerfile.hubs.rust
  scripts/deployment/azure/publish-console-release.sh
  .github/workflows/release-hub-publish.yml
)
for path in "${inputs[@]}"; do
  [[ -e "$ROOT/$path" ]] || fail "$path is gone; update this test and the workflow"
  starts_release "$path" || fail "a change of $path does not start a release"
done
echo "  ok: each input of the release images starts a release"

# Everything the Console, Core and Operator API images copy from the repository. Left out on purpose:
# other services and the documents, which change often and have no code of these three images.
while read -r source; do
  case "$source" in
    services_rs|docs/roadmap|*/Cargo.toml) continue ;;
  esac
  [[ -d "$ROOT/$source" ]] && source="$source/file"
  starts_release "$source" || fail "Dockerfile.distroless copies $source, but its change starts no release"
done < <(sed -e ':a' -e '/\\$/{N;s/\\\n//;ba' -e '}' "$ROOT/deploy_rs/Dockerfile.distroless" \
  | awk '$1 == "COPY" && $2 !~ /^--from/ { for (i = 2; i < NF; i++) if ($i !~ /^--/) print $i }' | sort -u)
echo "  ok: each source that Dockerfile.distroless copies starts a release"

for path in lifecycle_rs/hub/src/main.rs docs/user-guide/azure-console-deployment.md README.md; do
  ! starts_release "$path" || fail "a change of $path starts a release without a new image"
done
echo "  ok: Hub and document changes start no release"
# CI has to run this test when one of the two files that it compares changes.
ci_filter="$(sed -n "s/^.*grep -Eq '\(\^(scripts\/deployment\/azure\/|.*\)' <<<\"\$changed\"; then\$/\1/p" "$ROOT/.github/workflows/ci.yml")"
[[ -n "$ci_filter" ]] || fail "the change filter of the script tests was not found in ci.yml"
for path in deploy_rs/Dockerfile.distroless .github/workflows/release-hub-publish.yml; do
  grep -Eq "$ci_filter" <<<"$path" || fail "CI does not run this test when $path changes"
done
echo "  ok: CI runs this test when the image or the list changes"
# With pipefail, `... | grep -q` fails at random on a long list: grep stops at the first match and the writer dies.
if grep -nE '^ *if .*\| *grep -[A-Za-z]*q' "$ROOT"/.github/workflows/*.yml | grep -E 'changed|git diff'; then
  fail "a workflow pipes the list of changed files into grep -q; use <<< instead"
fi
echo "  ok: no workflow loses a long list of changed files"
echo "PASS: release inputs"
