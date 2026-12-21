#!/usr/bin/env bash
# Build standalone release binaries for fdai-log-win (Linux + Windows x86_64)
# with automatic patch-version increment on every local build (0.1.0 -> 0.1.1 -> ...).
# Pass --no-bump (or set CI=true / FDAI_NO_VERSION_BUMP=1) to keep the current version.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
OUT_DIR="${FDAI_RELEASE_HUB_BIN_DIR:-${REPO_ROOT}/.fdai/release-hub-downloads}"
BUILD_LINUX=1
BUILD_WINDOWS=1
OFFLINE_FLAG=""
BUMP_VERSION=1

if [[ "${CI:-}" == "true" || "${CI:-}" == "1" || "${FDAI_NO_VERSION_BUMP:-0}" == "1" ]]; then
  BUMP_VERSION=0
fi

while [[ $# -gt 0 ]]; do
  case "$1" in
    --out-dir) OUT_DIR="$2"; shift 2 ;;
    --linux-only) BUILD_WINDOWS=0; shift ;;
    --windows-only) BUILD_LINUX=0; shift ;;
    --offline) OFFLINE_FLAG="--offline"; shift ;;
    --bump) BUMP_VERSION=1; shift ;;
    --no-bump) BUMP_VERSION=0; shift ;;
    -h|--help)
      cat <<'EOF'
Usage: build-fdai-log-win.sh [options]

Options:
  --out-dir <dir>  Output directory (default: $FDAI_RELEASE_HUB_BIN_DIR or .fdai/release-hub-downloads)
  --linux-only     Build only the Linux native binary
  --windows-only   Build only the Windows x86_64 (.exe) binary
  --offline        Pass --offline to cargo
  --bump           Force patch version bump even when CI=true
  --no-bump        Skip automatic patch version bump
EOF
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

if [[ "$BUMP_VERSION" -eq 1 ]]; then
  VERSION="$(bash "${REPO_ROOT}/scripts/deployment/bump-fdai-log-win-version.sh")"
else
  VERSION="$(bash "${REPO_ROOT}/scripts/deployment/bump-fdai-log-win-version.sh" --current)"
  echo "[fdai-log-win] Keeping current version: ${VERSION} (--no-bump / CI)"
fi

if [[ "$BUILD_LINUX" -eq 1 ]]; then
  echo "[fdai-log-win] Building release Linux (${LINUX_ARCH}) binary v${VERSION}..."
  cargo build --release --locked ${OFFLINE_FLAG} -p fdai-log-win --bin fdai-log-win
  src="${TARGET_DIR}/release/fdai-log-win"
  rm -f "${OUT_DIR}/fdai-log-win-linux-${LINUX_ARCH}" "${OUT_DIR}"/fdai-log-win-*-linux-"${LINUX_ARCH}"
  dst="${OUT_DIR}/fdai-log-win-${VERSION}-linux-${LINUX_ARCH}"
  cp -f "$src" "$dst"
  if command -v strip >/dev/null 2>&1; then
    strip "$dst" || true
  fi
  chmod 0755 "$dst"
  actual_ver="$("$dst" --version)"
  if [[ "$actual_ver" != "fdai-log-win ${VERSION}" ]]; then
    echo "[fdai-log-win] ERROR: built binary reported '${actual_ver}', expected 'fdai-log-win ${VERSION}'" >&2
    exit 1
  fi
  echo "[fdai-log-win] Verified Linux binary: ${actual_ver}"
  bash "${REPO_ROOT}/scripts/quality/check-fdai-log-win-binary-strings.sh" "$dst"
fi

if [[ "$BUILD_WINDOWS" -eq 1 ]]; then
  if ! command -v x86_64-w64-mingw32-gcc >/dev/null 2>&1; then
    echo "[fdai-log-win] ERROR: x86_64-w64-mingw32-gcc not found. Install mingw-w64 or pass --linux-only." >&2
    exit 1
  fi
  echo "[fdai-log-win] Building release Windows (x86_64-pc-windows-gnu) binary v${VERSION}..."
  CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc \
  CC_x86_64_pc_windows_gnu=x86_64-w64-mingw32-gcc \
  AR_x86_64_pc_windows_gnu=x86_64-w64-mingw32-ar \
  cargo build --release --locked ${OFFLINE_FLAG} --target x86_64-pc-windows-gnu \
    -p fdai-log-win --bin fdai-log-win

  src="${TARGET_DIR}/x86_64-pc-windows-gnu/release/fdai-log-win.exe"
  rm -f "${OUT_DIR}/fdai-log-win-windows-x86_64.exe" "${OUT_DIR}"/fdai-log-win-*-windows-x86_64.exe
  dst="${OUT_DIR}/fdai-log-win-${VERSION}-windows-x86_64.exe"
  cp -f "$src" "$dst"
  if command -v x86_64-w64-mingw32-strip >/dev/null 2>&1; then
    x86_64-w64-mingw32-strip "$dst" || true
  fi
  chmod 0644 "$dst"
  bash "${REPO_ROOT}/scripts/quality/check-fdai-log-win-binary-strings.sh" "$dst"
fi

printf '%s\n' "$VERSION" > "${OUT_DIR}/fdai-log-win.version"

(
  cd "$OUT_DIR"
  rm -f SHA256SUMS.txt
  shopt -s nullglob
  files=(fdaictl-* fdai-log-*)
  if [[ ${#files[@]} -gt 0 ]]; then
    sha256sum "${files[@]}" > SHA256SUMS.txt
  fi
)

echo "[fdai-log-win] Staged v${VERSION} release artifacts under ${OUT_DIR}:"
ls -lh "$OUT_DIR"/fdai-log-win* "$OUT_DIR"/SHA256SUMS.txt 2>/dev/null || ls -lh "$OUT_DIR"
