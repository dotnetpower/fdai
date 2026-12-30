#!/usr/bin/env bash
#
# infra-down.sh - tear the fdai Azure inventory down.
#
# Usage: scripts/deployment/azure/infra-down.sh [--var-file <path.tfvars>]
#        (or FDAI_INFRA_TFVARS=<path>; default infra/envs/dev.tfvars)
#
# Guardrails: refuses to run unless
#   1. AZURE_CONFIG_DIR is unset (default profile), AND
#   2. `az account show` returns the subscription id in
#      $FDAI_EXPECTED_SUBSCRIPTION_ID (required env var), AND
#   3. ARM_SUBSCRIPTION_ID (when set, used by the azurerm provider/backend) matches it.
# It then renders `terraform plan -destroy` to a saved plan, shows the resource count,
# offers a PostgreSQL export when a database is in the plan, and applies exactly that
# saved plan only after the operator types the confirmation phrase.
#
# The expected subscription id is NOT hardcoded here so this script stays
# customer-agnostic per generic-scope.instructions.md; every operator
# exports the id for their own deployment.
#
# This script is destructive. Every resource created by `terraform apply` in
# infra/ is destroyed. A destroyed Postgres loses the in-DB state.
#
# Optional PostgreSQL export (offered when the plan destroys a PG server):
#   FDAI_INFRA_PG_HOST, FDAI_INFRA_PG_USER, FDAI_INFRA_PG_PASSFILE (0600), FDAI_INFRA_PG_DB (fdai)
# Non-interactive runs must set FDAI_INFRA_DOWN_CONFIRM=destroy-fdai and
# FDAI_INFRA_DOWN_PG_BACKUP=export|skip when a database is in the plan.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail
umask 077

TFVARS_ARG="${FDAI_INFRA_TFVARS:-}"
while [[ $# -gt 0 ]]; do
  case "$1" in
    --var-file|--tfvars)
      [[ $# -ge 2 ]] || { echo "infra-down: $1 requires a value." >&2; exit 2; }
      TFVARS_ARG="$2"; shift 2 ;;
    -h|--help) sed -n '2,27p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "infra-down: unknown argument '$1'" >&2; exit 2 ;;
  esac
done

if [[ -z "${FDAI_EXPECTED_SUBSCRIPTION_ID:-}" ]]; then
  echo "infra-down: FDAI_EXPECTED_SUBSCRIPTION_ID is not set." >&2
  echo "            Export the subscription id you expect to tear down, e.g.:" >&2
  echo "              export FDAI_EXPECTED_SUBSCRIPTION_ID='<your-sub-guid>'" >&2
  exit 1
fi

EXPECTED_SUB="$(printf '%s' "${FDAI_EXPECTED_SUBSCRIPTION_ID}" | tr '[:upper:]' '[:lower:]')"
readonly EXPECTED_SUB
REPO_ROOT="${FDAI_REPO_ROOT:-$(git rev-parse --show-toplevel)}"
readonly REPO_ROOT
if [[ -z "$TFVARS_ARG" ]]; then
  TFVARS_ARG="${REPO_ROOT}/infra/envs/dev.tfvars"
elif [[ "$TFVARS_ARG" != /* ]]; then
  TFVARS_ARG="$(pwd)/${TFVARS_ARG}"
fi
readonly TFVARS="$TFVARS_ARG"

if [[ -n "${AZURE_CONFIG_DIR:-}" ]]; then
  echo "infra-down: refusing to run with AZURE_CONFIG_DIR set (\"${AZURE_CONFIG_DIR}\")." >&2
  echo "            fdai lives in the default profile; unset first." >&2
  exit 2
fi

active_sub="$(az account show --query id -o tsv 2>/dev/null | tr '[:upper:]' '[:lower:]' || true)"
if [[ "${active_sub}" != "${EXPECTED_SUB}" ]]; then
  echo "infra-down: active subscription is ${active_sub:-<unknown>}, expected ${EXPECTED_SUB}." >&2
  echo "            Run 'az login' or 'az account set' to switch." >&2
  exit 3
fi
if [[ -n "${ARM_SUBSCRIPTION_ID:-}" ]]; then
  arm_sub="$(printf '%s' "$ARM_SUBSCRIPTION_ID" | tr '[:upper:]' '[:lower:]')"
  if [[ "$arm_sub" != "$EXPECTED_SUB" ]]; then
    echo "infra-down: ARM_SUBSCRIPTION_ID (${arm_sub}) does not match the expected subscription ${EXPECTED_SUB}; Terraform would target a different subscription." >&2
    exit 3
  fi
fi

if [[ ! -f "${TFVARS}" ]]; then
  echo "infra-down: ${TFVARS} not found - nothing to tear down (or wrong repo)." >&2
  exit 4
fi

if [[ -z "${TF_VAR_postgres_admin_password:-}" ]]; then
  echo "infra-down: TF_VAR_postgres_admin_password is empty." >&2
  echo "            Terraform still needs the variable for the destroy plan." >&2
  echo "            Set it to any non-empty string, e.g.:" >&2
  echo "              export TF_VAR_postgres_admin_password=placeholder-for-destroy" >&2
  exit 5
fi

command -v terraform >/dev/null 2>&1 || { echo "infra-down: terraform is not installed." >&2; exit 2; }
command -v jq >/dev/null 2>&1 || { echo "infra-down: jq is not installed." >&2; exit 2; }

INFRA_DIR="${REPO_ROOT}/infra"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
PLAN_FILE="${WORK}/destroy.tfplan"

echo "infra-down: terraform workspace: $(terraform -chdir="$INFRA_DIR" workspace show 2>/dev/null || echo unknown); var-file: ${TFVARS}"
echo "infra-down: rendering destroy plan (no changes yet)..."
terraform -chdir="$INFRA_DIR" plan -destroy -input=false -lock=true -var-file="$TFVARS" -out="$PLAN_FILE" >"${WORK}/plan.log" 2>&1 || {
  tail -n 40 "${WORK}/plan.log" >&2
  echo "infra-down: terraform plan -destroy failed; nothing was destroyed." >&2
  exit 7
}
PLAN_JSON="${WORK}/plan.json"
terraform -chdir="$INFRA_DIR" show -json "$PLAN_FILE" > "$PLAN_JSON"
destroy_count="$(jq '[.resource_changes[]? | select(.change.actions | index("delete"))] | length' "$PLAN_JSON")"
pg_servers="$(jq -r '[.resource_changes[]? | select((.change.actions | index("delete")) and (.type | test("postgresql_flexible_server$"))) | .address] | join(", ")' "$PLAN_JSON")"
if [[ "$destroy_count" -eq 0 ]]; then
  echo "infra-down: destroy plan is empty; nothing to do."
  exit 0
fi
echo "infra-down: plan destroys ${destroy_count} resource(s) on subscription ${EXPECTED_SUB}:"
jq -r '.resource_changes[]? | select(.change.actions | index("delete")) | "  - \(.address)"' "$PLAN_JSON" | head -n 60
[[ "$destroy_count" -gt 60 ]] && echo "  ... ($((destroy_count - 60)) more)"

if [[ -n "$pg_servers" ]]; then
  echo "infra-down: the plan destroys PostgreSQL (${pg_servers}); in-DB state (audit log, ontology, licensing) is lost."
  backup_choice="${FDAI_INFRA_DOWN_PG_BACKUP:-}"
  if [[ -z "$backup_choice" ]]; then
    if [[ -t 0 ]]; then
      read -r -p "infra-down: export the database first? [export/skip/abort]: " backup_choice
    else
      echo "infra-down: non-interactive run requires FDAI_INFRA_DOWN_PG_BACKUP=export|skip." >&2
      exit 6
    fi
  fi
  case "$backup_choice" in
    export)
      if [[ -z "${FDAI_INFRA_PG_HOST:-}" || -z "${FDAI_INFRA_PG_USER:-}" || ! -r "${FDAI_INFRA_PG_PASSFILE:-/nonexistent}" ]]; then
        echo "infra-down: export requires FDAI_INFRA_PG_HOST, FDAI_INFRA_PG_USER and a 0600 FDAI_INFRA_PG_PASSFILE." >&2
        exit 6
      fi
      command -v pg_dump >/dev/null 2>&1 || { echo "infra-down: pg_dump is not installed." >&2; exit 6; }
      backup_dir="${FDAI_STATE_HOME:-${HOME}/.fdai}/infra-down"
      mkdir -p "$backup_dir"
      chmod 700 "$backup_dir"
      dump="${backup_dir}/$(date -u +%Y%m%dT%H%M%SZ).dump"
      PGPASSFILE="$FDAI_INFRA_PG_PASSFILE" PGHOST="$FDAI_INFRA_PG_HOST" PGUSER="$FDAI_INFRA_PG_USER" \
        PGDATABASE="${FDAI_INFRA_PG_DB:-fdai}" PGSSLMODE="${FDAI_INFRA_PG_SSLMODE:-require}" \
        pg_dump --format=custom --no-owner --no-privileges --file="$dump" || {
          echo "infra-down: pg_dump failed; aborting before destroy." >&2
          exit 6
        }
      chmod 600 "$dump"
      echo "infra-down: database exported to ${dump} (0600)."
      ;;
    skip) echo "infra-down: WARNING: proceeding without a database export." >&2 ;;
    *) echo "infra-down: aborted." >&2; exit 6 ;;
  esac
fi

confirm="${FDAI_INFRA_DOWN_CONFIRM:-}"
if [[ -z "$confirm" ]]; then
  if [[ -t 0 ]]; then
    read -r -p "infra-down: type 'destroy-fdai' to destroy these ${destroy_count} resource(s): " confirm
  else
    echo "infra-down: non-interactive run requires FDAI_INFRA_DOWN_CONFIRM=destroy-fdai." >&2
    exit 6
  fi
fi
if [[ "${confirm}" != "destroy-fdai" ]]; then
  echo "infra-down: aborted." >&2
  exit 6
fi

# Apply exactly the reviewed saved plan (no fresh, unreviewed -auto-approve destroy).
terraform -chdir="$INFRA_DIR" apply -input=false "$PLAN_FILE"
echo "infra-down: destroy complete (${destroy_count} resource(s))."
