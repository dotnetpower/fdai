#!/usr/bin/env bash
# Generate the private local environment consumed by the independent Operator Service.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

usage() {
  echo "Usage: $0 [--auth-mode browser-entra|azure-cli]" >&2
  exit 2
}

auth_mode="browser-entra"
if [[ $# -gt 2 ]]; then
  usage
fi
if [[ $# -gt 0 ]]; then
  if [[ "$1" != "--auth-mode" || $# -ne 2 ]]; then
    usage
  fi
  auth_mode="$2"
fi
case "$auth_mode" in
  browser-entra)
    local_azure_cli_auth=0
    ;;
  azure-cli)
    local_azure_cli_auth=1
    ;;
  *)
    usage
    ;;
esac

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
runtime_env="$repo_root/.fdai/local-runtime.env"
console_env="$repo_root/console/.env.local"
output_env="$repo_root/.fdai/local-operator-service.env"
auth_mode_file="$repo_root/.fdai/local-console-auth-mode"

if [[ ! -f "$runtime_env" ]]; then
  echo "missing prepared local runtime environment: $runtime_env" >&2
  exit 1
fi
if [[ ! -f "$console_env" ]]; then
  echo "missing local console environment: $console_env" >&2
  exit 1
fi

set -a
# Both files are private workspace-generated environments.
# shellcheck disable=SC1090
source "$runtime_env"
# shellcheck disable=SC1090
source "$console_env"
set +a

: "${AZURE_TENANT_ID:?AZURE_TENANT_ID MUST be configured}"
: "${VITE_MSAL_TENANT_ID:?VITE_MSAL_TENANT_ID MUST be configured}"
: "${VITE_MSAL_API_SCOPE:?VITE_MSAL_API_SCOPE MUST be configured}"
: "${FDAI_DATABASE_URL:?FDAI_DATABASE_URL MUST be configured}"

if [[ "$AZURE_TENANT_ID" != "$VITE_MSAL_TENANT_ID" ]]; then
  echo "browser Entra tenant MUST match the prepared Azure tenant" >&2
  exit 1
fi
if [[ ! "$VITE_MSAL_API_SCOPE" =~ ^api://([^/]+)/[^/]+$ ]]; then
  echo "VITE_MSAL_API_SCOPE MUST use api://<audience>/<scope>" >&2
  exit 1
fi

api_audience="${BASH_REMATCH[1]}"
operator_database_url="$FDAI_DATABASE_URL"
if [[ "$operator_database_url" == *\?* ]]; then
  operator_database_url+="&options=-c%20role%3Dfdai_operator"
else
  operator_database_url+="?options=-c%20role%3Dfdai_operator"
fi
semantic_bootstrap="${FDAI_KAFKA_BOOTSTRAP_SERVERS:-}"
semantic_request_topic="${FDAI_SEMANTIC_TURN_REQUEST_TOPIC:-}"
semantic_projection_topic="${FDAI_SEMANTIC_TURN_PROJECTION_TOPIC:-}"
semantic_physical_topic="${FDAI_SEMANTIC_TURN_PHYSICAL_TOPIC:-}"
semantic_outbox_namespace="local-$(printf '%s' "$repo_root" | sha256sum | cut -c1-16)"
read_investigation_topic="${FDAI_READ_INVESTIGATION_REQUEST_TOPIC:-}"
hil_decision_topic="${FDAI_HIL_DECISION_TOPIC:-}"
if [[ -n "$semantic_request_topic" || -n "$semantic_projection_topic" || -n "$semantic_physical_topic" || -n "$read_investigation_topic" ]]; then
  if [[ -z "$semantic_bootstrap" || -z "$semantic_request_topic" || -z "$semantic_projection_topic" || -z "$semantic_physical_topic" || -z "$read_investigation_topic" ]]; then
    echo "local semantic Kafka values MUST already be configured together" >&2
    exit 1
  fi
fi

mkdir -p "$(dirname "$output_env")"
umask 077
pseudonym_key_file="$repo_root/.fdai/local-cost-pseudonym-key"
if [[ ! -e "$pseudonym_key_file" ]]; then
  python3 - "$pseudonym_key_file" <<'PY'
import os
import secrets
import sys

path = sys.argv[1]
descriptor = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
with os.fdopen(descriptor, "w", encoding="ascii") as handle:
    handle.write(secrets.token_hex(32) + "\n")
PY
fi
if [[ "$(stat -c '%a' "$pseudonym_key_file")" != "600" ]]; then
  echo "local Cost Governance pseudonym key MUST have mode 600" >&2
  exit 1
fi
pseudonym_key="$(<"$pseudonym_key_file")"
if [[ ! "$pseudonym_key" =~ ^[0-9a-f]{64}$ ]]; then
  echo "local Cost Governance pseudonym key MUST be 64 lowercase hexadecimal characters" >&2
  exit 1
fi
temp_env="$(mktemp "${output_env}.XXXXXX")"
temp_auth_mode="$(mktemp "${auth_mode_file}.XXXXXX")"
trap 'rm -f "$temp_env" "$temp_auth_mode"' EXIT

existing_alert_scopes_line=""
if [[ -f "$output_env" ]]; then
  existing_alert_scopes_line="$(grep -E '^FDAI_ALERT_NOISE_PRINCIPAL_SCOPES_JSON=' "$output_env" | tail -n 1 || true)"
fi
if [[ -z "$existing_alert_scopes_line" ]]; then
  existing_alert_scopes_line="$(grep -E '^FDAI_ALERT_NOISE_PRINCIPAL_SCOPES_JSON=' "$runtime_env" | tail -n 1 || true)"
fi
if grep -qE '^FDAI_ALERT_NOISE_PRINCIPAL_SCOPES_JSON=' "$runtime_env" \
  && ! grep -qE '^FDAI_ALERT_NOISE_SCOPE_BINDINGS_JSON=' "$runtime_env"; then
  temp_runtime_env="$(mktemp "${runtime_env}.XXXXXX")"
  grep -vE '^FDAI_ALERT_NOISE_PRINCIPAL_SCOPES_JSON=' "$runtime_env" > "$temp_runtime_env" || true
  chmod 600 "$temp_runtime_env"
  mv "$temp_runtime_env" "$runtime_env"
fi

grep -vE '^(FDAI_DATABASE_URL|FDAI_DATABASE_ROLE|FDAI_STATE_STORE_DSN|FDAI_ENTRA_TENANT_ID|FDAI_API_AUDIENCE|FDAI_ALERT_NOISE_PRINCIPAL_SCOPES_JSON|FDAI_COST_GOVERNANCE_(AUTHENTICATED|OWNER)_REVIEW_ACCESS|FDAI_COST_PSEUDONYM_KEY|FDAI_KAFKA_BOOTSTRAP_SERVERS|FDAI_SEMANTIC_TURN_(OUTBOX_NAMESPACE|(REQUEST|PROJECTION|PHYSICAL)_TOPIC)|FDAI_HIL_DECISION_TOPIC|FDAI_RBAC_(READERS|CONTRIBUTORS|APPROVERS|OWNERS|BREAK_GLASS)_GROUP_ID|FDAI_OPERATOR_SERVICE_(HOST|PORT|LOCAL_AZURE_NARRATOR)|FDAI_OPERATOR_API_(LOCAL_AZURE_CLI|LOCAL_AZURE_CLI_CONFIRM|CORS_ALLOW_ORIGINS)|FDAI_OPERATOR_REQUEST_(CORE_SIGNING_SEED|OPERATOR_TRUST_SEED|CORE_PRODUCER_ID|OPERATOR_PRODUCER_ID|RECEIPT_PRODUCER_ID|OPERATOR_SIGNING_SEED))=' \
  "$runtime_env" > "$temp_env" || true
if [[ -n "$existing_alert_scopes_line" ]]; then
  printf '%s\n' "$existing_alert_scopes_line" >> "$temp_env"
fi
{
  printf 'FDAI_DATABASE_URL=%s\n' "$operator_database_url"
  printf 'FDAI_DATABASE_ROLE=fdai_operator\n'
  printf 'FDAI_ENTRA_TENANT_ID=%s\n' "$VITE_MSAL_TENANT_ID"
  printf 'FDAI_API_AUDIENCE=%s\n' "$api_audience"
  # Browser App Roles are authoritative. Unmatchable, unique fallback slots keep
  # raw group claims from granting a local role when no App Role is present.
  printf 'FDAI_RBAC_READERS_GROUP_ID=local-app-role-reader\n'
  printf 'FDAI_RBAC_CONTRIBUTORS_GROUP_ID=local-app-role-contributor\n'
  printf 'FDAI_RBAC_APPROVERS_GROUP_ID=local-app-role-approver\n'
  printf 'FDAI_RBAC_OWNERS_GROUP_ID=local-app-role-owner\n'
  printf 'FDAI_RBAC_BREAK_GLASS_GROUP_ID=local-app-role-break-glass\n'
  printf 'FDAI_OPERATOR_SERVICE_HOST=127.0.0.1\n'
  printf 'FDAI_OPERATOR_SERVICE_PORT=8010\n'
  printf 'FDAI_OPERATOR_API_LOCAL_AZURE_CLI=%s\n' "$local_azure_cli_auth"
  printf 'FDAI_OPERATOR_API_LOCAL_AZURE_CLI_CONFIRM=%s\n' "$local_azure_cli_auth"
  printf 'FDAI_COST_GOVERNANCE_AUTHENTICATED_REVIEW_ACCESS=1\n'
  printf 'FDAI_COST_PSEUDONYM_KEY=%s\n' "$pseudonym_key"
  printf 'FDAI_OPERATOR_REQUEST_OPERATOR_SIGNING_SEED=%s\n' "$FDAI_OPERATOR_REQUEST_OPERATOR_TRUST_SEED"
  printf 'FDAI_OPERATOR_REQUEST_RECEIPT_PRODUCER_ID=operator-service\n'
  if [[ -n "$semantic_request_topic" && -n "$semantic_projection_topic" ]]; then
    printf 'FDAI_KAFKA_BOOTSTRAP_SERVERS=%s\n' "$semantic_bootstrap"
    printf 'FDAI_SEMANTIC_TURN_REQUEST_TOPIC=%s\n' "$semantic_request_topic"
    printf 'FDAI_SEMANTIC_TURN_PROJECTION_TOPIC=%s\n' "$semantic_projection_topic"
    printf 'FDAI_SEMANTIC_TURN_PHYSICAL_TOPIC=%s\n' "$semantic_physical_topic"
    printf 'FDAI_SEMANTIC_TURN_OUTBOX_NAMESPACE=%s\n' "$semantic_outbox_namespace"
    printf 'FDAI_READ_INVESTIGATION_REQUEST_TOPIC=%s\n' "$read_investigation_topic"
    printf 'FDAI_HIL_DECISION_TOPIC=%s\n' "${hil_decision_topic:-fdai.hil.decisions}"
  else
    printf 'FDAI_OPERATOR_SERVICE_LOCAL_AZURE_NARRATOR=1\n'
  fi
  printf 'FDAI_OPERATOR_API_CORS_ALLOW_ORIGINS=http://localhost:5273,http://127.0.0.1:5273\n'
} >> "$temp_env"

printf '%s\n' "$auth_mode" > "$temp_auth_mode"
mv "$temp_env" "$output_env"
mv "$temp_auth_mode" "$auth_mode_file"
trap - EXIT
echo "prepared local independent Operator Service environment"
