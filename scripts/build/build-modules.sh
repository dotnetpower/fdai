#!/usr/bin/env bash
# Selective Pure-Rust module build/check/test runner for FDAI.
#
# Lets developers compile, check, or test only the module groups or Cargo packages
# they need instead of building the full workspace or the heavy vulnerability
# analyzer (`tools/fdai-code-analyzer`) on every iteration.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
MODE="build"
PROFILE="debug"
DRY_RUN=0
ANALYZER_FEATURES="${ANALYZER_FEATURES:-full}"
read -r -a COMMON_FLAGS <<< "${CARGO_FLAGS:---locked}"
OFFLINE="${FDAI_CARGO_OFFLINE:-0}"
SELECTORS=()

GROUPS_IN_ORDER=(default foundation core services console hubs extensions security benchmarks tools)

# The only definition of each group. Lowercase words without the fdai- prefix are other groups.
group_members() {
  case "$1" in
    default) echo "core console" ;;
    foundation) echo "fdai-contracts fdai-diagnostics fdai-domain-core fdai-vulnerability-package fdai-ports fdai-adapter-postgres" \
      "fdai-adapter-kafka fdai-adapter-cloud fdai-pdf-extract fdai-table-vision fdai-xlsx-export" \
      "fdai-report-studio" \
      "fdai-http-runtime" ;;
    core) echo "foundation fdai-core-control-plane fdai-operator-service" ;;
    services) echo "fdai-core-control-plane fdai-operator-service fdai-document-ingestion-api" \
      "fdai-document-processing-worker fdai-isolated-executor fdai-system-knowledge-service" ;;
    console|console-v1) echo "fdai-console-v1" ;;
    hubs) echo "fdai-release-hub fdai-hub fdai-agent fdai-manager" ;;
    extensions) echo "fdai-cost-governance fdai-code-assurance" ;;
    security|vuln-core) echo "fdai-code-assurance fdai-cybergym" ;;
    benchmarks) echo "fdai-leaderboard-kit fdai-cybergym fdai-sregym fdai-evaluation-sdk" ;;
    tools) echo "fdai-deployment-cli fdai-xtask" ;;
    *) return 1 ;;
  esac
}

print_module_list() {
  local group
  echo "Available FDAI build module groups:"
  for group in "${GROUPS_IN_ORDER[@]}"; do
    printf '  %-18s -> %s\n' "${group}" "$(group_members "${group}")"
  done
  printf '  %-18s -> %s\n' \
    analyzer "standalone tools/fdai-code-analyzer (supports --analyzer-features)" \
    all "full root Cargo workspace (without the standalone analyzer)" \
    all-with-analyzer "full root Cargo workspace + standalone analyzer"
}

print_usage() {
  cat <<'USAGE'
Usage: scripts/build/build-modules.sh [OPTIONS] [MODULE...]

Build, check, or test only the selected FDAI module groups or Cargo packages.
MODULE is a group from --list or a Cargo package name, separated by spaces or commas
(default: default).

Options:
  --list                     List available module groups and exit.
  --mode <build|check|test>  Cargo subcommand to execute (default: build).
  --release                  Same as --profile release.
  --profile <name>           debug, release, or fast-release (default: debug).
  --offline                  Pass --offline to cargo (also FDAI_CARGO_OFFLINE=1).
  --analyzer-features <csv>  Features for `analyzer` (`full`, `minimal`, or a comma list:
                             lang-python,lang-typescript,lang-java,lang-csharp,lang-go,
                             lang-cpp,image-scan).
  --dry-run                  Print the exact commands without running them.
  -h, --help                 Show this help message.

Examples:
  scripts/build/build-modules.sh console
  scripts/build/build-modules.sh --mode check core console
  scripts/build/build-modules.sh --release --analyzer-features minimal analyzer
  scripts/build/build-modules.sh fdai-operator-service fdai-console-v1
USAGE
}

die() {
  echo "error: $*" >&2
  exit 2
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --list) print_module_list; exit 0 ;;
    --mode) MODE="${2:?--mode needs a value}"; shift 2 ;;
    --release) PROFILE="release"; shift ;;
    --profile) PROFILE="${2:?--profile needs a value}"; shift 2 ;;
    --offline) OFFLINE=1; shift ;;
    --analyzer-features) ANALYZER_FEATURES="${2:?--analyzer-features needs a value}"; shift 2 ;;
    --dry-run) DRY_RUN=1; shift ;;
    -h|--help) print_usage; exit 0 ;;
    -*) die "unknown option '$1'" ;;
    *) SELECTORS+=("$1"); shift ;;
  esac
done

case "${MODE}" in
  build|check|test) ;;
  *) die "unsupported --mode '${MODE}' (expected build, check, or test)" ;;
esac
profile_args=()
case "${PROFILE}" in
  debug) ;;
  release) profile_args=(--release) ;;
  fast-release) profile_args=(--profile fast-release) ;;
  *) die "unsupported --profile '${PROFILE}' (expected debug, release, or fast-release)" ;;
esac
if [[ "${OFFLINE}" == 1 && " ${COMMON_FLAGS[*]} " != *" --offline "* ]]; then
  COMMON_FLAGS+=(--offline)
fi
target_args=()
if [[ "${MODE}" == test ]]; then target_args=(--lib --bins --tests); fi

WORKSPACE=0
ROOT_PKGS=()
ANALYZER_PKGS=()

add_root_package() {
  local existing
  for existing in ${ROOT_PKGS[@]+"${ROOT_PKGS[@]}"}; do
    if [[ "${existing}" == "$1" ]]; then return 0; fi
  done
  ROOT_PKGS+=("$1")
}

select_module() {
  local members member
  case "$1" in
    all|workspace) WORKSPACE=1; return 0 ;;
    all-with-analyzer) WORKSPACE=1; ANALYZER_PKGS+=(analyzer-cli); return 0 ;;
    analyzer|code-analyzer|vuln|vulnerability) ANALYZER_PKGS+=(analyzer-cli); return 0 ;;
    analyzer-*) ANALYZER_PKGS+=("$1"); return 0 ;;
    fdai-*) add_root_package "$1"; return 0 ;;
  esac
  members="$(group_members "$1")" || die "unknown module or package '$1'. Run '$0 --list' for valid options."
  for member in ${members}; do select_module "${member}"; done
}

if [[ ${#SELECTORS[@]} -eq 0 ]]; then SELECTORS=(default); fi
IFS=', ' read -r -a MODULES <<< "${SELECTORS[*]}"
if [[ ${#MODULES[@]} -eq 0 ]]; then MODULES=(default); fi
for module in "${MODULES[@]}"; do
  if [[ -n "${module}" ]]; then select_module "${module}"; fi
done

run_cmd() {
  echo "+ $*"
  if [[ "${DRY_RUN}" == 0 ]]; then "$@"; fi
}

cargo_run() { # <manifest> [args...]
  local manifest="$1"
  shift
  run_cmd cargo "${MODE}" --manifest-path "${manifest}" "${COMMON_FLAGS[@]}" \
    ${profile_args[@]+"${profile_args[@]}"} ${target_args[@]+"${target_args[@]}"} "$@"
}

if [[ "${WORKSPACE}" == 1 ]]; then
  cargo_run "${ROOT}/Cargo.toml" --workspace
elif [[ ${#ROOT_PKGS[@]} -gt 0 ]]; then
  package_args=()
  for package in "${ROOT_PKGS[@]}"; do package_args+=(-p "${package}"); done
  cargo_run "${ROOT}/Cargo.toml" "${package_args[@]}"
fi

if [[ ${#ANALYZER_PKGS[@]} -gt 0 ]]; then
  if [[ "${MODE}" == build && "${ANALYZER_PKGS[*]}" == analyzer-cli ]]; then
    # Skips the build when no analyzer input changed.
    run_cmd env CARGO_FLAGS="${COMMON_FLAGS[*]}" bash "${ROOT}/scripts/security/build-code-analyzer.sh" \
      --profile "${PROFILE}" --features "${ANALYZER_FEATURES}"
  else
    package_args=()
    for package in "${ANALYZER_PKGS[@]}"; do package_args+=(-p "${package}"); done
    case "${ANALYZER_FEATURES}" in
      full|all|default) ;;
      minimal|none|lite) package_args+=(--no-default-features) ;;
      *) package_args+=(--no-default-features --features "${ANALYZER_FEATURES}") ;;
    esac
    cargo_run "${ROOT}/tools/fdai-code-analyzer/Cargo.toml" "${package_args[@]}"
  fi
fi
