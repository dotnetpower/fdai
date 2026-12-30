#!/usr/bin/env bash
# Atomically increment (or inspect/set) the patch version of tools_rs/fdai-log-win
# in both tools_rs/fdai-log-win/Cargo.toml and workspace Cargo.lock so `--locked`
# builds continue to succeed offline.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
CARGO_TOML="${REPO_ROOT}/tools_rs/fdai-log-win/Cargo.toml"
CARGO_LOCK="${REPO_ROOT}/Cargo.lock"

MODE="bump"
SET_VERSION=""

while [[ $# -gt 0 ]]; do
  case "$1" in
    --current) MODE="current"; shift ;;
    --dry-run) MODE="dry-run"; shift ;;
    --set)
      if [[ $# -lt 2 ]]; then
        echo "ERROR: --set requires <major.minor.patch>" >&2
        exit 2
      fi
      MODE="set"
      SET_VERSION="$2"
      shift 2
      ;;
    -h|--help)
      cat <<'EOF'
Usage: bump-fdai-log-win-version.sh [--current | --dry-run | --set <X.Y.Z>]

Default (no flags): increment the patch number in tools_rs/fdai-log-win/Cargo.toml
and sync Cargo.lock, then print the new version to stdout.
EOF
      exit 0
      ;;
    *)
      echo "Unknown option: $1" >&2
      exit 2
      ;;
  esac
done

if [[ ! -f "$CARGO_TOML" ]]; then
  echo "ERROR: missing ${CARGO_TOML}" >&2
  exit 1
fi

read_current_version() {
  awk '
    /^\[package\][[:space:]]*$/ { in_pkg = 1; next }
    /^\[/ { in_pkg = 0 }
    in_pkg && /^version[[:space:]]*=[[:space:]]*"[^"]+"/ {
      line = $0
      sub(/^version[[:space:]]*=[[:space:]]*"/, "", line)
      sub(/".*$/, "", line)
      print line
      exit 0
    }
  ' "$CARGO_TOML"
}

validate_semver() {
  local ver="$1"
  if [[ ! "$ver" =~ ^([0-9]+)\.([0-9]+)\.([0-9]+)$ ]]; then
    echo "ERROR: invalid semantic version '${ver}' (expected MAJOR.MINOR.PATCH)" >&2
    exit 1
  fi
}

CURRENT_VERSION="$(read_current_version)"
if [[ -z "$CURRENT_VERSION" ]]; then
  echo "ERROR: could not read [package].version from ${CARGO_TOML}" >&2
  exit 1
fi
validate_semver "$CURRENT_VERSION"

if [[ "$MODE" == "current" ]]; then
  printf '%s\n' "$CURRENT_VERSION"
  exit 0
fi

if [[ "$MODE" == "set" ]]; then
  validate_semver "$SET_VERSION"
  NEXT_VERSION="$SET_VERSION"
else
  IFS='.' read -r major minor patch <<< "$CURRENT_VERSION"
  next_patch=$((10#$patch + 1))
  NEXT_VERSION="${major}.${minor}.${next_patch}"
fi

if [[ "$MODE" == "dry-run" ]]; then
  printf '%s\n' "$NEXT_VERSION"
  exit 0
fi

tmp_toml="$(mktemp "${CARGO_TOML}.tmp.XXXXXX")"
trap 'rm -f "${tmp_toml:-}" "${tmp_lock:-}"' EXIT

awk -v next_ver="$NEXT_VERSION" '
  BEGIN { in_pkg = 0; replaced = 0 }
  /^\[package\][[:space:]]*$/ { in_pkg = 1; print; next }
  /^\[/ { in_pkg = 0; print; next }
  in_pkg && !replaced && /^version[[:space:]]*=[[:space:]]*"[^"]+"/ {
    print "version = \"" next_ver "\""
    replaced = 1
    next
  }
  { print }
  END {
    if (!replaced) {
      exit 1
    }
  }
' "$CARGO_TOML" > "$tmp_toml"
mv -f "$tmp_toml" "$CARGO_TOML"

if [[ -f "$CARGO_LOCK" ]]; then
  tmp_lock="$(mktemp "${CARGO_LOCK}.tmp.XXXXXX")"
  awk -v next_ver="$NEXT_VERSION" '
    BEGIN { in_pkg = 0; replaced = 0 }
    /^\[\[package\]\][[:space:]]*$/ { in_pkg = 0; print; next }
    /^name[[:space:]]*=[[:space:]]*"fdai-log-win"[[:space:]]*$/ { in_pkg = 1; print; next }
    in_pkg && !replaced && /^version[[:space:]]*=[[:space:]]*"[^"]+"/ {
      print "version = \"" next_ver "\""
      replaced = 1
      in_pkg = 0
      next
    }
    { print }
    END {
      if (!replaced) {
        exit 1
      }
    }
  ' "$CARGO_LOCK" > "$tmp_lock"
  mv -f "$tmp_lock" "$CARGO_LOCK"
fi

echo "[fdai-log-win] Version bumped: ${CURRENT_VERSION} -> ${NEXT_VERSION}" >&2
printf '%s\n' "$NEXT_VERSION"
