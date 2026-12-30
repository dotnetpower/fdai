#!/usr/bin/env bash
# Build tools/fdai-code-analyzer only when its build inputs changed.
#
# Cargo already skips an unchanged build inside one checkout, but every new worktree starts with
# an empty target directory. This script keys the finished binary by the content of its build
# inputs and shares it between checkouts, so identical source is compiled once per machine.
#
# Usage: build-code-analyzer.sh [--profile debug|release|fast-release] [--features full|minimal|<csv>]
#                               [--force] [--print-path]
#   --force       Ignore a cached binary, build again, and replace the cache entry.
#   --print-path  Print only the binary path on stdout.
#
# Environment:
#   CARGO_FLAGS              Extra cargo flags (default: --locked).
#   FDAI_ANALYZER_CACHE_DIR  Cache root (default: ${XDG_CACHE_HOME:-~/.cache}/fdai-code-analyzer/bin).
#   FDAI_ANALYZER_CACHE_KEEP Entries to keep, most recently used first (default: 8).

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
CRATE_DIR="${ROOT}/tools/fdai-code-analyzer"
CACHE_DIR="${FDAI_ANALYZER_CACHE_DIR:-${XDG_CACHE_HOME:-${HOME}/.cache}/fdai-code-analyzer/bin}"
CACHE_KEEP="${FDAI_ANALYZER_CACHE_KEEP:-8}"
BIN_NAME="fdai-code-analyzer"
PROFILE="release"
FEATURES="full"
FORCE=0
PRINT_PATH=0

die() {
  echo "error: $*" >&2
  exit 2
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --profile) PROFILE="${2:?--profile needs a value}"; shift 2 ;;
    --features) FEATURES="${2:?--features needs a value}"; shift 2 ;;
    --force) FORCE=1; shift ;;
    --print-path) PRINT_PATH=1; shift ;;
    -h|--help) sed -n '2,17s/^# \{0,1\}//p' "${BASH_SOURCE[0]}"; exit 0 ;;
    *) die "unknown option '$1'" ;;
  esac
done
[[ "${CACHE_KEEP}" =~ ^[1-9][0-9]*$ ]] || die "FDAI_ANALYZER_CACHE_KEEP must be a positive integer"

profile_args=()
case "${PROFILE}" in
  debug) ;;
  release) profile_args=(--release) ;;
  fast-release) profile_args=(--profile fast-release) ;;
  *) die "unsupported profile '${PROFILE}'" ;;
esac
feature_args=()
case "${FEATURES}" in
  full|all|default) FEATURES="full" ;;
  minimal|none|lite) FEATURES="minimal"; feature_args=(--no-default-features) ;;
  *) feature_args=(--no-default-features --features "${FEATURES}") ;;
esac
read -r -a cargo_flags <<< "${CARGO_FLAGS:---locked}"

# The binary must land where Console v1 and the benchmark scripts look for it.
unset CARGO_BUILD_TARGET
BIN="${CRATE_DIR}/target/${PROFILE}/${BIN_NAME}"

if command -v sha256sum >/dev/null 2>&1; then SHA_CMD=(sha256sum); else SHA_CMD=(shasum -a 256); fi
file_hash() { "${SHA_CMD[@]}" "$1" | cut -d' ' -f1; }

# Hash everything that can change the binary: sources, lockfile, toolchain, flags, and options.
input_key() {
  {
    # An unreadable input must stop the script instead of producing a key that ignores it.
    set -e
    printf 'v1\nprofile=%s\nfeatures=%s\n' "${PROFILE}" "${FEATURES}"
    local flag
    for flag in "${cargo_flags[@]}"; do
      # These choose where dependencies come from; Cargo.lock already pins their content.
      case "${flag}" in --locked|--offline|--frozen) ;; *) printf 'flag=%s\n' "${flag}" ;; esac
    done
    (cd "${CRATE_DIR}" && rustc -vV && cargo -V)
    { "${CC:-cc}" --version 2>/dev/null || true; } | sed -n 1p
    env | grep -E '^(CARGO_(PROFILE|BUILD|TARGET|ENCODED)_|RUSTFLAGS=|RUSTC|(HOST_|TARGET_)?(CC|CXX|CFLAGS|CXXFLAGS|AR)[=_])' | LC_ALL=C sort || true
    local config
    for config in "${CARGO_HOME:-${HOME}/.cargo}"/config{.toml,} "${ROOT}"/.cargo/config{.toml,}; do
      if [[ -f "${config}" ]]; then file_hash "${config}"; fi
    done
    cd "${CRATE_DIR}"
    find Cargo.toml Cargo.lock crates -type f -print0 | LC_ALL=C sort -z | xargs -0 "${SHA_CMD[@]}"
  } | "${SHA_CMD[@]}" | cut -d' ' -f1
}

report() { echo "[code-analyzer] $*" >&2; }
finish() {
  if [[ "${PRINT_PATH}" == 1 ]]; then printf '%s\n' "${BIN}"; fi
  exit 0
}

# Replace by rename: a running analyzer keeps its old file, and readers never see a partial one.
install_file() {
  local tmp
  mkdir -p "$(dirname "$2")"
  tmp="$(mktemp "$(dirname "$2")/.${BIN_NAME}.XXXXXX")"
  cp "$1" "${tmp}" && chmod 755 "${tmp}" && mv -f "${tmp}" "$2"
}

KEY="$(input_key)"
ENTRY="${CACHE_DIR}/${KEY}"

if [[ "${FORCE}" == 0 && -f "${ENTRY}/${BIN_NAME}" && -f "${ENTRY}/sha256" ]]; then
  expected="$(cat "${ENTRY}/sha256")"
  if [[ "$(file_hash "${ENTRY}/${BIN_NAME}")" == "${expected}" ]]; then
    if [[ ! -f "${BIN}" || -L "${BIN}" || "$(file_hash "${BIN}")" != "${expected}" ]]; then
      install_file "${ENTRY}/${BIN_NAME}" "${BIN}"
    fi
    touch "${ENTRY}"
    report "inputs unchanged (${KEY:0:12}, ${PROFILE}, ${FEATURES}); build skipped"
    finish
  fi
  report "cached binary ${KEY:0:12} is damaged; building again"
fi

report "building (${KEY:0:12}, ${PROFILE}, ${FEATURES})"
cargo build --manifest-path "${CRATE_DIR}/Cargo.toml" --target-dir "${CRATE_DIR}/target" \
  -p analyzer-cli --bin "${BIN_NAME}" \
  "${cargo_flags[@]}" ${profile_args[@]+"${profile_args[@]}"} ${feature_args[@]+"${feature_args[@]}"} >&2
[[ -x "${BIN}" ]] || die "cargo finished without producing ${BIN}"

# A source edit during the build would file the binary under the wrong key.
KEY_AFTER="$(input_key)"
if [[ "${KEY_AFTER}" != "${KEY}" ]]; then
  report "inputs changed during the build; result not cached"
  finish
fi

# The cache only saves time, so a full or read-only cache must not fail a good build.
store() {
  mkdir -p "${ENTRY}" && chmod 700 "${CACHE_DIR}" &&
    install_file "${BIN}" "${ENTRY}/${BIN_NAME}" &&
    file_hash "${BIN}" > "${ENTRY}/sha256.tmp.$$" && mv -f "${ENTRY}/sha256.tmp.$$" "${ENTRY}/sha256" &&
    touch "${ENTRY}"
}
if store; then
  # Names are checked so that only this script's own entries are ever removed.
  # shellcheck disable=SC2012
  ls -1t "${CACHE_DIR}" | { grep -E '^[0-9a-f]{64}$' || true; } | tail -n "+$((CACHE_KEEP + 1))" |
    while IFS= read -r old; do rm -rf -- "${CACHE_DIR:?}/${old}"; done
else
  report "could not write ${CACHE_DIR}; result not cached"
fi
finish
