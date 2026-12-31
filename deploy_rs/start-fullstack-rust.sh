#!/usr/bin/env bash
# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PID_FILE="$ROOT/.fdai/rust-fullstack.pids"
LOG_DIR="$ROOT/.fdai/logs"
mkdir -p "$LOG_DIR"

SELECTED_MODULES="${FDAI_MODULES:-all}"
BUILD_PROFILE="${FDAI_BUILD_PROFILE:-debug}"
while [[ $# -gt 0 ]]; do
  case "$1" in
    --modules)
      SELECTED_MODULES="${2:-all}"
      shift 2
      ;;
    --modules=*)
      SELECTED_MODULES="${1#--modules=}"
      shift
      ;;
    --release)
      BUILD_PROFILE="release"
      shift
      ;;
    --debug)
      BUILD_PROFILE="debug"
      shift
      ;;
    -h|--help)
      echo "Usage: deploy_rs/start-fullstack-rust.sh [--release|--debug] [--modules all|core|services|hubs|console|operator|ingestion|worker|executor|knowledge|release-hub|lifecycle-hub]"
      echo "Or set FDAI_MODULES (comma-separated, default: all) and FDAI_BUILD_PROFILE=debug|release."
      exit 0
      ;;
    *)
      echo "error: unknown argument '$1'" >&2
      exit 2
      ;;
  esac
done

declare -A ENABLE_SVC=(
  [operator]=0
  [ingestion]=0
  [worker]=0
  [executor]=0
  [core]=0
  [knowledge]=0
  [release-hub]=0
  [lifecycle-hub]=0
  [console]=0
)

IFS=', ' read -r -a _MOD_TOKS <<< "$SELECTED_MODULES"
for tok in "${_MOD_TOKS[@]}"; do
  case "$tok" in
    "" ) ;;
    all)
      for k in "${!ENABLE_SVC[@]}"; do ENABLE_SVC[$k]=1; done
      ;;
    services)
      ENABLE_SVC[operator]=1; ENABLE_SVC[ingestion]=1; ENABLE_SVC[worker]=1
      ENABLE_SVC[executor]=1; ENABLE_SVC[core]=1; ENABLE_SVC[knowledge]=1
      ;;
    hubs)
      ENABLE_SVC[release-hub]=1; ENABLE_SVC[lifecycle-hub]=1
      ;;
    operator|operator-service) ENABLE_SVC[operator]=1 ;;
    ingestion|document-ingestion-api) ENABLE_SVC[ingestion]=1 ;;
    worker|document-processing-worker) ENABLE_SVC[worker]=1 ;;
    executor|isolated-executor) ENABLE_SVC[executor]=1 ;;
    core|core-control-plane) ENABLE_SVC[core]=1 ;;
    knowledge|system-knowledge-service) ENABLE_SVC[knowledge]=1 ;;
    release-hub) ENABLE_SVC[release-hub]=1 ;;
    lifecycle-hub|hub) ENABLE_SVC[lifecycle-hub]=1 ;;
    console|console-v1) ENABLE_SVC[console]=1 ;;
    *)
      echo "error: unknown service module '$tok' in FDAI_MODULES='$SELECTED_MODULES'" >&2
      exit 2
      ;;
  esac
done

if [[ -f "$PID_FILE" ]]; then
  while read -r pid; do
    if [[ "$pid" =~ ^[0-9]+$ ]] && kill -0 "$pid" 2>/dev/null; then
      kill "$pid" 2>/dev/null || true
    fi
  done < "$PID_FILE"
  rm -f "$PID_FILE"
  sleep 0.5
fi

CARGO_BUILD_ARGS=(--manifest-path "$ROOT/Cargo.toml" --locked)
if [[ "$BUILD_PROFILE" == "release" ]]; then
  CARGO_BUILD_ARGS+=(--release)
fi
if [[ "${FDAI_CARGO_OFFLINE:-0}" == "1" ]]; then
  CARGO_BUILD_ARGS+=(--offline)
fi

BUILD_PKGS=()
[[ "${ENABLE_SVC[operator]}" == "1" ]] && BUILD_PKGS+=(-p fdai-operator-service --bin fdai-operator-service)
[[ "${ENABLE_SVC[ingestion]}" == "1" ]] && BUILD_PKGS+=(-p fdai-document-ingestion-api --bin fdai-document-ingestion-api)
[[ "${ENABLE_SVC[worker]}" == "1" ]] && BUILD_PKGS+=(-p fdai-document-processing-worker --bin fdai-document-processing-worker)
[[ "${ENABLE_SVC[executor]}" == "1" ]] && BUILD_PKGS+=(-p fdai-isolated-executor --bin fdai-isolated-executor)
[[ "${ENABLE_SVC[core]}" == "1" ]] && BUILD_PKGS+=(-p fdai-core-control-plane --bin fdai-core-control-plane)
[[ "${ENABLE_SVC[knowledge]}" == "1" ]] && BUILD_PKGS+=(-p fdai-system-knowledge-service --bin fdai-system-knowledge-service)
[[ "${ENABLE_SVC[release-hub]}" == "1" ]] && BUILD_PKGS+=(-p fdai-release-hub --bin fdai-release-hub)
[[ "${ENABLE_SVC[lifecycle-hub]}" == "1" ]] && BUILD_PKGS+=(-p fdai-hub --bin fdai-hub)
[[ "${ENABLE_SVC[console]}" == "1" ]] && BUILD_PKGS+=(-p fdai-console-v1 --bin fdai-console-v1)

if [[ ${#BUILD_PKGS[@]} -eq 0 ]]; then
  echo "error: no services selected by FDAI_MODULES='$SELECTED_MODULES'" >&2
  exit 2
fi

echo "[fullstack] Building selected Pure-Rust services (modules=$SELECTED_MODULES)..."
cargo build "${CARGO_BUILD_ARGS[@]}" "${BUILD_PKGS[@]}"

# Resolve local DB / Kafka runtime env safely (honor explicit caller env; never echo secret values)
load_env_key() {
  local file="$1" key="$2"
  [[ -f "$file" ]] || return 0
  if [[ -n "${!key:-}" ]]; then
    return 0
  fi
  local val
  val="$(grep -E "^${key}=" "$file" | tail -n 1 | cut -d= -f2- | tr -d '\r' || true)"
  if [[ -n "$val" ]]; then
    export "${key}=${val}"
  fi
}

LOCAL_OP_ENV="$ROOT/.fdai/local-operator-service.env"
LOCAL_RUNTIME_ENV="$ROOT/.fdai/local-runtime.env"
if [[ -f "$LOCAL_OP_ENV" ]]; then
  for k in \
    RUNTIME_ENV \
    FDAI_DATABASE_URL \
    FDAI_DATABASE_ROLE \
    FDAI_KAFKA_BOOTSTRAP_SERVERS \
    KAFKA_BOOTSTRAP_SERVERS \
    FDAI_STAGE_TOPIC \
    KAFKA_TOPIC_EVENTS \
    FDAI_START_CONSUMER \
    FDAI_RUNTIME_LOCAL_AZURE_CLI \
    FDAI_OPERATOR_API_LOCAL_ENTRA \
    FDAI_OPERATOR_API_CORS_ALLOW_ORIGINS; do
    load_env_key "$LOCAL_OP_ENV" "$k"
  done
fi
if [[ -f "$LOCAL_RUNTIME_ENV" ]]; then
  for k in \
    RUNTIME_ENV \
    FDAI_DATABASE_URL \
    FDAI_STATE_STORE_DSN \
    FDAI_RUNTIME_LOCAL_AZURE_CLI \
    FDAI_AZURE_SUBSCRIPTION_ID \
    FDAI_AZURE_SUBSCRIPTION_IDS \
    FDAI_AZURE_INVENTORY_OBSERVER_ENABLED \
    FDAI_AZURE_FAST_OBSERVE_INTERVAL_SECS \
    FDAI_AZURE_STATE_OBSERVE_INTERVAL_SECS \
    FDAI_AZURE_INVENTORY_SYNC_INTERVAL_SECS \
    FDAI_MONITOR_WORKSPACE_ID \
    FDAI_LOG_OBSERVER_ENABLED \
    FDAI_LOG_OBSERVER_INTERVAL_SECS \
    FDAI_CONSOLE_PUBLIC_URL \
    FDAI_ALERT_WEBHOOK_URL \
    FDAI_SLACK_OPS_WEBHOOK_URL \
    FDAI_SLACK_WEBHOOK_URL \
    FDAI_TEAMS_OPS_ENDPOINT \
    FDAI_TEAMS_WEBHOOK_URL \
    FDAI_TELEGRAM_BOT_TOKEN \
    FDAI_TELEGRAM_CHAT_ID \
    FDAI_TELEGRAM_FORMAT \
    FDAI_ALERT_CONSOLE_REACH \
    FDAI_EMAIL_WEBHOOK_URL \
    FDAI_ALERT_EMAIL_TO \
    FDAI_GRAPH_MAIL_SENDER \
    FDAI_GRAPH_MAIL_TENANT_ID \
    FDAI_GRAPH_MAIL_CLIENT_ID \
    FDAI_LLM_ENDPOINT \
    LLM_MODE \
    LLM_RESOLVED_MODELS_PATH \
    AZURE_OPENAI_ENDPOINT \
    AZURE_OPENAI_DEPLOYMENT_NAME \
    AZURE_OPENAI_API_VERSION; do
    load_env_key "$LOCAL_RUNTIME_ENV" "$k"
  done
fi

# In local dev (loopback only), prefer Local Azure CLI auth whenever `az login` has an enabled
# interactive user session and the caller did not force Entra JWT / static E2E bearer mode.
RUNTIME_ENV_LC="$(printf '%s' "${RUNTIME_ENV:-dev}" | tr '[:upper:]' '[:lower:]')"
if [[ "$RUNTIME_ENV_LC" == "dev" \
   && -z "${FDAI_OPERATOR_API_DEV_MODE:-}" \
   && -z "${FDAI_E2E_BEARER:-}" \
   && "${FDAI_OPERATOR_API_LOCAL_ENTRA:-0}" != "1" \
   && "${FDAI_OPERATOR_API_LOCAL_ENTRA:-false}" != "true" \
   && "${FDAI_OPERATOR_API_LOCAL_AZURE_CLI:-}" != "false" ]]; then
  if command -v az >/dev/null 2>&1; then
    AZ_STATE="$(az account show --query state -o tsv 2>/dev/null | tr -d '\r' || true)"
    AZ_USER_TYPE="$(az account show --query user.type -o tsv 2>/dev/null | tr -d '\r' || true)"
    if [[ "$AZ_STATE" == "Enabled" && "$AZ_USER_TYPE" == "user" ]]; then
      export RUNTIME_ENV="dev"
      export FDAI_OPERATOR_API_LOCAL_AZURE_CLI="true"
      export FDAI_OPERATOR_API_LOCAL_AZURE_CLI_CONFIRM="true"
      export FDAI_RUNTIME_LOCAL_AZURE_CLI="1"
      unset FDAI_OPERATOR_API_DEV_MODE FDAI_OPERATOR_API_LOCAL_ENTRA
      if [[ -z "${FDAI_OPERATOR_CONTROL_TOKEN:-}" ]]; then
        FDAI_OPERATOR_CONTROL_TOKEN="$(od -An -N32 -tx1 /dev/urandom | tr -d ' \n')"
        export FDAI_OPERATOR_CONTROL_TOKEN
      fi
      echo "[fullstack] Local dev auth: enabled Local Azure CLI session (az login verified, loopback only)"
    fi
  fi
fi

if [[ -z "${DEV_MODE:-}" && -z "${FDAI_E2E_BEARER:-}" && -z "${FDAI_ENTRA_TENANT_ID:-}" && "${FDAI_OPERATOR_API_LOCAL_AZURE_CLI:-}" != "true" ]]; then
  if [[ -f "$LOCAL_OP_ENV" ]]; then
    for k in \
      FDAI_ENTRA_TENANT_ID \
      FDAI_API_AUDIENCE \
      FDAI_ENTRA_ISSUER \
      FDAI_ENTRA_JWKS_URI \
      FDAI_RBAC_READERS_GROUP_ID \
      FDAI_RBAC_CONTRIBUTORS_GROUP_ID \
      FDAI_RBAC_APPROVERS_GROUP_ID \
      FDAI_RBAC_OWNERS_GROUP_ID \
      FDAI_RBAC_BREAK_GLASS_GROUP_ID \
      FDAI_OPERATOR_API_CORS_ALLOW_ORIGINS; do
      load_env_key "$LOCAL_OP_ENV" "$k"
    done
  elif [[ -f "$ROOT/console/.env.local" ]]; then
    TENANT_ID="$(grep -E '^VITE_MSAL_TENANT_ID=' "$ROOT/console/.env.local" | cut -d= -f2- | tr -d '\r' || true)"
    API_SCOPE="$(grep -E '^VITE_MSAL_API_SCOPE=' "$ROOT/console/.env.local" | cut -d= -f2- | tr -d '\r' || true)"
    if [[ -n "$TENANT_ID" && -n "$API_SCOPE" ]]; then
      export FDAI_ENTRA_TENANT_ID="$TENANT_ID"
      AUD_CLEAN="${API_SCOPE%/access}"
      export FDAI_API_AUDIENCE="${AUD_CLEAN#api://}"
    fi
  fi
fi

if [[ "$BUILD_PROFILE" == "release" ]]; then
  BIN="$ROOT/target/release"
else
  BIN="$ROOT/target/debug"
fi
MAX_LOG_BYTES="${FDAI_MAX_SERVICE_LOG_BYTES:-10485760}"
rotate_log_if_large() {
  local log_file="$1"
  if [[ -f "$log_file" ]]; then
    local sz
    sz="$(stat -c%s "$log_file" 2>/dev/null || echo 0)"
    if [[ "$sz" =~ ^[0-9]+$ ]] && (( sz > MAX_LOG_BYTES )); then
      mv -f "$log_file" "${log_file}.prev"
    fi
  fi
}
start_bg() {
  local name="$1"; shift
  rotate_log_if_large "$LOG_DIR/${name}.log"
  nohup "$@" >"$LOG_DIR/${name}.log" 2>&1 < /dev/null &
  echo "$!" >> "$PID_FILE"
}

# The executor refuses every change without this token. Core and the executor inherit the same one.
if [[ "${ENABLE_SVC[executor]}" == "1" && -z "${FDAI_EXECUTOR_DISPATCH_TOKEN:-}" ]]; then
  FDAI_EXECUTOR_DISPATCH_TOKEN="$(od -An -N32 -tx1 /dev/urandom | tr -d ' \n')"
  export FDAI_EXECUTOR_DISPATCH_TOKEN
fi

[[ "${ENABLE_SVC[operator]}" == "1" ]] && start_bg operator-service "$BIN/fdai-operator-service" --host 127.0.0.1 --port 8010
[[ "${ENABLE_SVC[ingestion]}" == "1" ]] && start_bg document-ingestion-api "$BIN/fdai-document-ingestion-api" --host 127.0.0.1 --port 8011
[[ "${ENABLE_SVC[worker]}" == "1" ]] && start_bg document-processing-worker "$BIN/fdai-document-processing-worker" --host 127.0.0.1 --port 8012
[[ "${ENABLE_SVC[executor]}" == "1" ]] && start_bg isolated-executor "$BIN/fdai-isolated-executor" --host 127.0.0.1 --port 8013
[[ "${ENABLE_SVC[core]}" == "1" ]] && start_bg core-control-plane "$BIN/fdai-core-control-plane" --host 127.0.0.1 --port 8014
[[ "${ENABLE_SVC[knowledge]}" == "1" ]] && start_bg system-knowledge-service "$BIN/fdai-system-knowledge-service" --host 127.0.0.1 --port 8016
[[ "${ENABLE_SVC[release-hub]}" == "1" ]] && start_bg release-hub "$BIN/fdai-release-hub" --host 127.0.0.1 --port "${FDAI_RELEASE_HUB_PORT:-8022}" --static-dir "$ROOT/lifecycle_rs/release-hub/ui/dist"
if [[ "${ENABLE_SVC[lifecycle-hub]}" == "1" ]]; then
  FDAI_RELEASE_HUB_ENDPOINT="${FDAI_RELEASE_HUB_ENDPOINT:-http://127.0.0.1:${FDAI_RELEASE_HUB_PORT:-8022}}" \
    start_bg lifecycle-hub "$BIN/fdai-hub" --host 127.0.0.1 --port "${FDAI_LIFECYCLE_HUB_PORT:-8021}" --static-dir "$ROOT/lifecycle_rs/hub/ui/dist"
fi
if [[ "${ENABLE_SVC[console]}" == "1" ]]; then
  FDAI_CONSOLE_V1_ALLOW_DB_WRITES="${FDAI_CONSOLE_V1_ALLOW_DB_WRITES:-1}" \
  FDAI_ALLOW_RUNTIME_5432_MUTATION="${FDAI_ALLOW_RUNTIME_5432_MUTATION:-1}" \
  FDAI_CONSOLE_DEV_RELOAD="${FDAI_CONSOLE_DEV_RELOAD:-1}" \
    start_bg console-v1 "$BIN/fdai-console-v1" --host 127.0.0.1 --port "${FDAI_CONSOLE_PORT:-5290}"
fi

wait_url() {
  local label="$1" url="$2"
  for _ in $(seq 1 60); do
    if curl -fsS "$url" >/dev/null 2>&1; then
      echo "  [OK] $label -> $url"
      return 0
    fi
    sleep 0.25
  done
  echo "  [FAIL] $label -> $url" >&2
  return 1
}

echo "[fullstack] Verifying selected Pure-Rust endpoints (modules=$SELECTED_MODULES)..."
[[ "${ENABLE_SVC[operator]}" == "1" ]] && wait_url "Operator API"               "http://127.0.0.1:8010/healthz"
[[ "${ENABLE_SVC[ingestion]}" == "1" ]] && wait_url "Document Ingestion API"     "http://127.0.0.1:8011/healthz"
[[ "${ENABLE_SVC[worker]}" == "1" ]] && wait_url "Document Processing Worker" "http://127.0.0.1:8012/healthz"
[[ "${ENABLE_SVC[executor]}" == "1" ]] && wait_url "Isolated Executor"          "http://127.0.0.1:8013/healthz"
[[ "${ENABLE_SVC[core]}" == "1" ]] && wait_url "Core Control Plane"         "http://127.0.0.1:8014/healthz"
[[ "${ENABLE_SVC[knowledge]}" == "1" ]] && wait_url "System Knowledge Service"   "http://127.0.0.1:8016/healthz"
[[ "${ENABLE_SVC[release-hub]}" == "1" ]] && wait_url "Release Hub (Axum)"         "http://127.0.0.1:${FDAI_RELEASE_HUB_PORT:-8022}/healthz"
[[ "${ENABLE_SVC[lifecycle-hub]}" == "1" ]] && wait_url "Lifecycle Hub (Axum)"       "http://127.0.0.1:${FDAI_LIFECYCLE_HUB_PORT:-8021}/healthz"
[[ "${ENABLE_SVC[console]}" == "1" ]] && wait_url "Console v1 (Pure-Rust)"     "http://127.0.0.1:${FDAI_CONSOLE_PORT:-5290}/api/v1/meta"
echo "[fullstack] SELECTED PURE-RUST SERVICES READY (PIDs in $PID_FILE)"
[[ "${ENABLE_SVC[console]}" == "1" ]] && echo "  Console Web (v4): http://127.0.0.1:${FDAI_CONSOLE_PORT:-5290}"
[[ "${ENABLE_SVC[release-hub]}" == "1" ]] && echo "  Release Hub:      http://127.0.0.1:${FDAI_RELEASE_HUB_PORT:-8022}"
[[ "${ENABLE_SVC[lifecycle-hub]}" == "1" ]] && echo "  Lifecycle Hub:    http://127.0.0.1:${FDAI_LIFECYCLE_HUB_PORT:-8021}"
[[ "${ENABLE_SVC[operator]}" == "1" ]] && echo "  Operator API:     http://127.0.0.1:8010/healthz"
