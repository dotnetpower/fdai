#!/usr/bin/env bash
# Build stripped Pure-Rust standalone CLI binaries (fdaictl, fdai-log) for Linux and Windows
# and stage them in Release Hub's FDAI_RELEASE_HUB_BIN_DIR naming layout:
#   <out_dir>/fdaictl-linux-<arch>
#   <out_dir>/fdai-log-linux-<arch>
#   <out_dir>/fdaictl-windows-x86_64.exe
#   <out_dir>/fdai-log-windows-x86_64.exe
#   <out_dir>/SHA256SUMS.txt

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
OUT_DIR="${FDAI_RELEASE_HUB_BIN_DIR:-${REPO_ROOT}/.fdai/release-hub-downloads}"
BUILD_LINUX=1
BUILD_WINDOWS=1
OFFLINE_FLAG=""
BUMP_LOG_WIN=1

if [[ "${CI:-}" == "true" || "${CI:-}" == "1" || "${FDAI_NO_VERSION_BUMP:-0}" == "1" ]]; then
  BUMP_LOG_WIN=0
fi

while [[ $# -gt 0 ]]; do
  case "$1" in
    --out-dir) OUT_DIR="$2"; shift 2 ;;
    --linux-only) BUILD_WINDOWS=0; shift ;;
    --windows-only) BUILD_LINUX=0; shift ;;
    --offline) OFFLINE_FLAG="--offline"; shift ;;
    --bump) BUMP_LOG_WIN=1; shift ;;
    --no-bump) BUMP_LOG_WIN=0; shift ;;
    -h|--help)
      echo "Usage: $0 [--out-dir <dir>] [--linux-only|--windows-only] [--offline] [--bump|--no-bump]"
      exit 0
      ;;
    *) echo "Unknown option: $1" >&2; exit 2 ;;
  esac
done

mkdir -p "$OUT_DIR"
TARGET_DIR="${CARGO_TARGET_DIR:-${REPO_ROOT}/target}"

host_arch="$(uname -m)"
case "$host_arch" in
  x86_64|amd64) LINUX_ARCH="x86_64" ;;
  aarch64|arm64) LINUX_ARCH="aarch64" ;;
  *) echo "Unsupported host arch: $host_arch" >&2; exit 1 ;;
esac

cd "$REPO_ROOT"

if [[ "$BUMP_LOG_WIN" -eq 1 && -f "${REPO_ROOT}/scripts/deployment/bump-fdai-log-win-version.sh" ]]; then
  LOG_WIN_VERSION="$(bash "${REPO_ROOT}/scripts/deployment/bump-fdai-log-win-version.sh")"
elif [[ -f "${REPO_ROOT}/scripts/deployment/bump-fdai-log-win-version.sh" ]]; then
  LOG_WIN_VERSION="$(bash "${REPO_ROOT}/scripts/deployment/bump-fdai-log-win-version.sh" --current)"
else
  LOG_WIN_VERSION=""
fi
if [[ -n "$LOG_WIN_VERSION" ]]; then
  printf '%s\n' "$LOG_WIN_VERSION" > "${OUT_DIR}/fdai-log-win.version"
fi

if [[ "$BUILD_LINUX" -eq 1 ]]; then
  echo "[cli-dist] Building release Linux (${LINUX_ARCH}) binaries: fdaictl, fdai-log, fdai-log-win..."
  cargo build --release --locked ${OFFLINE_FLAG} \
    -p fdai-deployment-cli --bin fdaictl \
    -p fdai-log --bin fdai-log \
    -p fdai-log-win --bin fdai-log-win

  for bin in fdaictl fdai-log fdai-log-win; do
    src="${TARGET_DIR}/release/${bin}"
    if [[ "$bin" == "fdai-log-win" && -n "$LOG_WIN_VERSION" ]]; then
      rm -f "${OUT_DIR}/fdai-log-win-linux-${LINUX_ARCH}" "${OUT_DIR}"/fdai-log-win-*-linux-"${LINUX_ARCH}"
      dst="${OUT_DIR}/fdai-log-win-${LOG_WIN_VERSION}-linux-${LINUX_ARCH}"
    else
      dst="${OUT_DIR}/${bin}-linux-${LINUX_ARCH}"
    fi
    cp -f "$src" "$dst"
    if command -v strip >/dev/null 2>&1; then
      strip "$dst" || true
    fi
    chmod 0755 "$dst"
  done
fi

if [[ "$BUILD_WINDOWS" -eq 1 ]]; then
  if ! command -v x86_64-w64-mingw32-gcc >/dev/null 2>&1; then
    echo "[cli-dist] ERROR: x86_64-w64-mingw32-gcc not found. Install mingw-w64 or pass --linux-only." >&2
    exit 1
  fi
  echo "[cli-dist] Building release Windows (x86_64-pc-windows-gnu) binaries: fdaictl.exe, fdai-log.exe, fdai-log-win.exe..."
  CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc \
  CC_x86_64_pc_windows_gnu=x86_64-w64-mingw32-gcc \
  AR_x86_64_pc_windows_gnu=x86_64-w64-mingw32-ar \
  cargo build --release --locked ${OFFLINE_FLAG} --target x86_64-pc-windows-gnu \
    -p fdai-deployment-cli --bin fdaictl \
    -p fdai-log --bin fdai-log \
    -p fdai-log-win --bin fdai-log-win

  for bin in fdaictl fdai-log fdai-log-win; do
    src="${TARGET_DIR}/x86_64-pc-windows-gnu/release/${bin}.exe"
    if [[ "$bin" == "fdai-log-win" && -n "$LOG_WIN_VERSION" ]]; then
      rm -f "${OUT_DIR}/fdai-log-win-windows-x86_64.exe" "${OUT_DIR}"/fdai-log-win-*-windows-x86_64.exe
      dst="${OUT_DIR}/fdai-log-win-${LOG_WIN_VERSION}-windows-x86_64.exe"
    else
      dst="${OUT_DIR}/${bin}-windows-x86_64.exe"
    fi
    cp -f "$src" "$dst"
    if command -v x86_64-w64-mingw32-strip >/dev/null 2>&1; then
      x86_64-w64-mingw32-strip "$dst" || true
    fi
    chmod 0644 "$dst"
  done
fi

(
  cd "$OUT_DIR"
  rm -f SHA256SUMS.txt
  shopt -s nullglob
  files=(fdaictl-* fdai-log-*)
  if [[ ${#files[@]} -gt 0 ]]; then
    sha256sum "${files[@]}" > SHA256SUMS.txt
  fi
)

echo "[cli-dist] Staged release binaries under ${OUT_DIR}:"
ls -lh "$OUT_DIR"
